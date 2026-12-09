//! One look at the audio per frame, shared by every mode: an FFT, log-spaced bands
//! (the same curve as `common::spectrum_bands`), a few scalars, and beat and drop
//! signals.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::{Fft, FftPlanner, num_complex::Complex};

use super::gfx::{clamp01, per_frame};

pub const N: usize = 2048;
const HALF: usize = N / 2;

struct BandState {
    off: f32,
    bars: Vec<f32>,
    bounds: Vec<usize>,
}

pub struct Analysis {
    fft: Arc<dyn Fft<f32>>,
    hann: Vec<f32>,
    buf: Vec<Complex<f32>>,
    /// Linear FFT magnitudes |X|/N.
    pub mags: Vec<f32>,
    /// The latest `N` samples, mono (L+R)/2, -1..1, oldest first.
    pub wave: Vec<f32>,
    /// `wave` auto-gained and gently low-passed, for drawing.
    pub wave_n: Vec<f32>,
    band_state: HashMap<usize, BandState>,
    cache: HashMap<usize, Vec<f32>>,
    gain: f32,
    avg_low: f32,
    peak_low: f32,
    prev_low: f32,
    last_beat: f32,
    t: f32,
    fast_e: f32,
    slow_e: f32,
    peak_e: f32,
    last_drop: f32,
    pub dt: f32,
    /// Mean of the lowest 3 of 16 bands, 0..1.
    pub bass: f32,
    /// Bands 3..9 of 16.
    pub mid: f32,
    /// Bands 9..16 of 16.
    pub treble: f32,
    /// All 16 bands.
    pub energy: f32,
    /// Raw RMS of `wave` (not auto-levelled, so it tells quiet from loud).
    pub level: f32,
    /// A kick landed this frame.
    pub beat: bool,
    /// 1 on a beat, decaying toward 0.
    pub pulse: f32,
    /// The track just got much louder than it has been (at most every 8 s).
    pub drop: bool,
}

fn log_bounds(n: usize, min_bin: usize, max_ex: usize) -> Vec<usize> {
    let mut b = vec![min_bin];
    let mut last = min_bin;
    let (lo, hi) = ((min_bin as f32).ln(), (max_ex as f32).ln());
    for i in 1..n {
        let v = (lo + (i as f32 / n as f32) * (hi - lo)).exp().round() as usize;
        let max_allowed = max_ex.saturating_sub(n - i).max(min_bin + 1);
        let v = if max_allowed > last { v.clamp(last + 1, max_allowed) } else { last };
        b.push(v);
        last = v;
    }
    b.push(max_ex);
    b
}

impl Default for Analysis {
    fn default() -> Self {
        Self::new()
    }
}

impl Analysis {
    pub fn new() -> Self {
        Analysis {
            fft: FftPlanner::new().plan_fft_forward(N),
            hann: (0..N).map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (N - 1) as f32).cos())).collect(),
            buf: vec![Complex::new(0.0, 0.0); N],
            mags: vec![0.0; HALF],
            wave: vec![0.0; N],
            wave_n: vec![0.0; N],
            band_state: HashMap::new(),
            cache: HashMap::new(),
            gain: 1.0,
            avg_low: 0.0,
            peak_low: 1e-6,
            prev_low: 0.0,
            last_beat: -9.0,
            t: 0.0,
            fast_e: 0.0,
            slow_e: 0.0,
            peak_e: 1e-4,
            last_drop: -99.0,
            dt: 1.0 / 60.0,
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            energy: 0.0,
            level: 0.0,
            beat: false,
            pulse: 0.0,
            drop: false,
        }
    }

    /// Take in the latest samples (interleaved stereo; empty for silence) once per frame.
    pub fn update(&mut self, interleaved: &[f32], dt: f32) {
        self.dt = dt;
        self.t += dt;
        self.cache.clear();
        let frames = (interleaved.len() / 2).min(N);
        let src = &interleaved[interleaved.len() - frames * 2..];
        let off = N - frames;
        self.wave[..off].fill(0.0);
        let mut ss = 0.0;
        for (i, lr) in src.chunks_exact(2).enumerate() {
            let m = (lr[0] + lr[1]) * 0.5;
            self.wave[off + i] = m;
            ss += m * m;
        }
        self.level = (ss / N as f32).sqrt();
        for i in 0..N {
            self.buf[i] = Complex::new(self.wave[i] * self.hann[i], 0.0);
        }
        self.fft.process(&mut self.buf);
        for i in 0..HALF {
            self.mags[i] = self.buf[i].norm() / N as f32;
        }

        // normalize(): smoothed gain + one-pole low-pass.
        let target = (0.9 / self.level.max(0.2)).min(1.2);
        self.gain += (target - self.gain) * per_frame(0.05, dt);
        let mut prev = 0.0;
        for i in 0..N {
            prev += (self.wave[i] - prev) * 0.12;
            self.wave_n[i] = (prev * self.gain * 2.2).clamp(-1.0, 1.0);
        }

        let b = self.bands(16);
        let avg = |a: usize, z: usize| b[a..z].iter().sum::<f32>() / (z - a) as f32;
        (self.bass, self.mid, self.treble, self.energy) = (avg(0, 3), avg(3, 9), avg(9, 16), avg(0, 16));

        // Beat: low-band energy against its recent average.
        let low: f32 = self.mags[1..=6].iter().map(|m| m * m).sum();
        self.avg_low += (low - self.avg_low) * (1.0 - (-dt / 0.5).exp());
        self.peak_low = low.max(self.peak_low * (-dt / 6.0).exp());
        self.beat = low > self.avg_low * 1.45
            && low > self.peak_low * 0.08
            && low > self.prev_low
            && self.t - self.last_beat > 0.27;
        if self.beat {
            self.last_beat = self.t;
            self.pulse = 1.0;
        } else {
            self.pulse *= (-dt * 5.0).exp();
        }
        self.prev_low = low;

        // Drop: short-term loudness well above the long-term average. Raw level, not the
        // bands: those are auto-levelled, so a breakdown and a drop look alike there.
        self.fast_e += (self.level - self.fast_e) * (1.0 - (-dt / 0.3).exp());
        self.slow_e += (self.level - self.slow_e) * (1.0 - (-dt / 5.0).exp());
        self.peak_e = self.fast_e.max(self.peak_e * (-dt / 30.0).exp());
        self.drop = self.t > 5.0
            && self.fast_e > self.slow_e * 1.5
            && self.fast_e > self.peak_e * 0.6
            && self.t - self.last_drop > 8.0;
        if self.drop {
            self.last_drop = self.t;
        }
    }

    /// `n` log-spaced bands, 0..1, auto-levelled and smoothed over time. Index 0 is the
    /// lowest. Each `n` keeps its own smoothing; asking twice in a frame is free.
    pub fn bands(&mut self, n: usize) -> Vec<f32> {
        if n == 0 {
            return Vec::new();
        }
        if let Some(hit) = self.cache.get(&n) {
            return hit.clone();
        }
        let st = self.band_state.entry(n).or_insert_with(|| BandState {
            off: 0.0,
            bars: vec![0.0; n],
            bounds: log_bounds(n, 2, HALF),
        });
        let dt = self.dt;
        let mut db = vec![0.0; n];
        let mut max_db = -60.0_f32;
        for (i, d) in db.iter_mut().enumerate() {
            let start = st.bounds[i].clamp(1, HALF - 1);
            let end = st.bounds[i + 1].clamp(start + 1, HALF);
            let mut mag = self.mags[start..end].iter().copied().fold(0.0, f32::max);
            let t = if n <= 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
            let ratio = ((start + end) as f32 * 0.5 / 2.0).max(1.0);
            mag *= (1.0 + 0.55 * ratio.ln()).clamp(0.85, 3.2) * (0.78 + 0.22 * t).clamp(0.5, 1.2);
            *d = 20.0 * mag.max(1e-9).log10();
            max_db = max_db.max(*d);
        }
        let target = if max_db <= -59.5 { 0.0 } else { (-6.0 - max_db).clamp(-24.0, 24.0) };
        st.off += (target - st.off) * per_frame(0.08, dt);
        let norms: Vec<f32> = (0..n)
            .map(|i| {
                let t = if n <= 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
                let v = clamp01((db[i] + st.off + 60.0) / 54.0);
                let gate = (0.06 * (1.0 - 0.65 * t)).clamp(0.0, 0.25);
                let gamma = (1.8 - 0.75 * t).clamp(1.05, 3.0);
                clamp01((v - gate) / (1.0 - gate)).powf(gamma)
            })
            .collect();
        let (rise, fall) = (per_frame(0.55, dt), per_frame(0.14, dt));
        for i in 0..n {
            let v = clamp01(norms[i] * 0.84 + (norms[i.saturating_sub(1)] + norms[(i + 1).min(n - 1)]) * 0.08);
            let k = if v > st.bars[i] { rise } else { fall };
            st.bars[i] += (v - st.bars[i]) * k;
        }
        let out = st.bars.clone();
        self.cache.insert(n, out.clone());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Interleaved stereo: a 55 Hz kick every half second over a quiet 1 kHz tone.
    fn music(t0: f32, frames: usize) -> Vec<f32> {
        let sr = 48_000.0;
        (0..frames)
            .flat_map(|i| {
                let t = t0 - frames as f32 / sr + i as f32 / sr;
                let ph = t.rem_euclid(0.5);
                let kick = (2.0 * PI * 55.0 * ph).sin() * (-ph * 12.0).exp() * 0.9;
                let v = kick + (2.0 * PI * 1000.0 * t).sin() * 0.05;
                [v, v]
            })
            .collect()
    }

    #[test]
    fn bands_beats_and_silence() {
        let mut a = Analysis::new();
        let mut beats = 0;
        for f in 0..600 {
            a.update(&music(f as f32 / 60.0, 2048), 1.0 / 60.0);
            beats += a.beat as usize;
            let b = a.bands(24);
            assert_eq!(b.len(), 24);
            assert!(b.iter().all(|v| (0.0..=1.0).contains(v)));
        }
        // 10 s of kicks every 0.5 s.
        assert!((15..=22).contains(&beats), "{beats} beats");
        assert!(a.bass > 0.2 && a.level > 0.01);
        for _ in 0..120 {
            a.update(&[], 1.0 / 60.0);
        }
        assert!(a.level == 0.0 && !a.beat && a.pulse < 0.01 && a.energy < 0.01);
    }
}
