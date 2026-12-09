//! Echo Chamber: the waveform runs round the edge of the screen as a glowing frame, and every
//! tenth of a second a copy of it shrinks away into the middle and turns, so you look down a
//! twisting tunnel of older and older echoes of the sound.
//! waveform → each echo's outline · bass → how fast the echoes recede · mids → twist speed ·
//! beat → new tint · every eighth beat → the twist reverses

use super::{Ctx, Mode, warp};
use crate::tui::render::visualizer::gfx::{Pix, TAU, expose, mix, noise, trigger};

pub struct Echo {
    a: Pix,
    b: Pix,
    o: Pix,
    /// A faint dimming in the middle, so the oldest echoes sink away.
    fog: Vec<f32>,
    hue: f32,
    spin: f32,
    dir: f32,
    beats: u32,
    acc: f32,
}

impl Echo {
    pub fn new(c: &mut Ctx) -> Self {
        let a = c.pix();
        let (w, h) = (a.w as f32, a.h as f32);
        let r0 = (w.min(h * 1.6) * 0.5).max(4.0);
        let mut fog = Vec::with_capacity(a.w * a.h);
        for y in 0..a.h {
            for x in 0..a.w {
                let r = (x as f32 + 0.5 - w / 2.0).hypot((y as f32 + 0.5 - h / 2.0) * 1.6) / r0;
                fog.push(1.0 - 0.1 * (-r * r * 12.0).exp());
            }
        }
        Echo { b: c.pix(), o: c.pix(), a, fog, hue: c.rnd(), spin: 1.0, dir: 1.0, beats: 0, acc: 0.0 }
    }
}

impl Mode for Echo {
    fn render(&mut self, c: &mut Ctx) {
        let (w, h) = (self.a.w as f32, self.a.h as f32);
        let (cx, cy, t, k) = (w / 2.0, h / 2.0, c.t, c.dt * 60.0);
        let (bass, mid, pulse) = (c.a.bass, c.a.mid, c.a.pulse);
        if c.a.beat {
            self.beats += 1;
            self.hue += 0.11;
            if self.beats.is_multiple_of(8) {
                self.dir = -self.dir;
            }
        }
        self.spin += (self.dir - self.spin) * (1.0 - 0.965_f32.powf(k));
        let z = 1.0 + (0.011 + bass * 0.02 + pulse * 0.014) * k;
        let rot = self.spin * (0.008 + mid * 0.03) * k;
        let (cs, sn) = (rot.cos() * z, rot.sin() * z);
        let (wob, nt) = ((0.03 + mid * 0.08) * k, t * 0.2);
        warp(
            &mut self.b,
            &self.a,
            |x, y| {
                let (xf, yf) = (x as f32, y as f32);
                let (dx, dy) = (xf - cx, yf - cy);
                (
                    cx + dx * cs - dy * sn + noise(xf * 0.05, yf * 0.05, nt) * wob,
                    cy + dx * sn + dy * cs + noise(xf * 0.05 + 7.3, yf * 0.05, nt) * wob,
                )
            },
            0.979_f32.powf(k),
        );
        for (px, f) in self.b.d.chunks_exact_mut(3).zip(&self.fog) {
            px.iter_mut().for_each(|v| *v *= f);
        }
        // The newest echo: the waveform wrapped round a rounded frame that fills the screen
        // (mirrored top to bottom so it closes), pushed out along the radius. A copy is stamped
        // into the feedback every ~0.1 s so the echoes stay apart as they shrink; the live frame
        // is drawn on the display only.
        let wave = &c.a.wave_n;
        let st = trigger(wave, 900);
        let n = ((self.a.w + self.a.h) * 3).clamp(24, 420);
        let (ra, rb, amp) = (w * 0.47, h * 0.43, w.min(h) * 0.09);
        let lvl = 0.45 + 0.3 * (c.a.level * 4.0).min(1.0);
        let trace = |p: &mut Pix, col: u32, a: f32| {
            let (mut px, mut py) = (0.0, 0.0);
            for j in 0..=n {
                let u = j as f32 / n as f32;
                let th = u * TAU;
                let (su, cu) = th.sin_cos();
                let (dx, dy) = (cu.signum() * cu.abs().sqrt() * ra, su.signum() * su.abs().sqrt() * rb);
                let len = match dx.hypot(dy) {
                    0.0 => 1.0,
                    l => l,
                };
                let m = if u < 0.5 { u * 2.0 } else { 2.0 - u * 2.0 };
                let v = wave.get(st + (m * 1000.0) as usize).copied().unwrap_or(0.0) + (th * 3.0 + t * 0.7).sin() * 0.08;
                let (x, y) = (cx + dx + dx / len * v * amp, cy + dy + dy / len * v * amp);
                if j > 0 {
                    p.line(px, py, x, y, col, a);
                }
                (px, py) = (x, y);
            }
        };
        self.acc += c.dt;
        if self.acc > 0.1 {
            self.acc = 0.0;
            self.hue += 0.055;
            trace(&mut self.b, c.palc(self.hue), lvl * 1.5);
        }
        expose(&mut self.b, 220.0);
        self.o.copy_from(&self.b);
        trace(&mut self.o, mix(c.palc(self.hue + 0.05), 0xffffff, 0.2), lvl * 0.8);
        expose(&mut self.o, 240.0);
        c.blit(&self.o, 0, 0);
        std::mem::swap(&mut self.a, &mut self.b);
    }
}
