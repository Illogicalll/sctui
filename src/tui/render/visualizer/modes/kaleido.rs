//! Kaleidoscope: a mandala made from the live waveform. The trace and bursts of sparks
//! flow outward and are mirrored into a turning ring of wedges. The number of wedges
//! changes when the track drops.
//! waveform → the shapes in each wedge · bass → outward flow · mids → rotation · beat → spark burst · drop or big beat → new wedge count

use super::{Ctx, Mode, warp};
use crate::tui::render::visualizer::gfx::{Pix, TAU, polar};

const FOLDS: [u32; 8] = [3, 4, 5, 6, 7, 8, 10, 12];

struct Spark {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    col: u32,
}

pub struct Kaleido {
    /// Feedback pair (last frame, this frame): a square as wide as the screen's
    /// diagonal, so the wedge has content out to the corners whichever way it points.
    a: Pix,
    b: Pix,
    /// The folded image shown, screen-sized.
    o: Pix,
    r: Vec<f32>,
    th: Vec<f32>,
    n: u32,
    rot: f32,
    pick: f32,
    hue: f32,
    parts: Vec<Spark>,
    last_fold: f32,
}

impl Kaleido {
    pub fn new(c: &mut Ctx) -> Self {
        let o = c.pix();
        let (r, th) = polar(o.w, o.h);
        let side = (o.w as f32).hypot(o.h as f32).ceil() as usize + 2;
        Kaleido {
            a: Pix::new(side, side),
            b: Pix::new(side, side),
            o,
            r,
            th,
            n: 6,
            rot: 0.0,
            pick: 0.0,
            hue: c.rnd(),
            parts: Vec::with_capacity(320),
            last_fold: -9.0,
        }
    }
}

impl Mode for Kaleido {
    fn render(&mut self, c: &mut Ctx) {
        if self.o.d.is_empty() {
            return;
        }
        let (k, dt) = (c.dt * 60.0, c.dt);
        let (w, h) = (self.o.w as f32, self.o.h as f32);
        let r0 = w.hypot(h) / 2.0;
        // The centre of the square feedback buffer; the fold maps the screen's centre onto it.
        let (cx, cy) = (self.a.w as f32 / 2.0, self.a.h as f32 / 2.0);
        let (bass, mid, energy, pulse, beat) = (c.a.bass, c.a.mid, c.a.energy, c.a.pulse, c.a.beat);

        // Feedback: last frame drifts outward, turning slightly, and fades.
        let z = 1.0 - (0.012 + bass * 0.03 + pulse * 0.015) * k;
        let (sn, cs) = (0.006 * k).sin_cos();
        warp(
            &mut self.b,
            &self.a,
            |x, y| {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                (cx + (dx * cs - dy * sn) * z, cy + (dx * sn + dy * cs) * z)
            },
            0.87_f32.powf(k),
        );
        self.b.d.iter_mut().for_each(|v| *v = v.min(230.0));

        self.rot += dt * (0.04 + mid * 0.25);
        self.pick += dt * 0.03;
        self.hue += dt * (0.02 + energy * 0.05);
        if c.a.drop || (beat && bass > 0.7 && c.t - self.last_fold > 6.0) {
            let cur = self.n;
            let pick = (c.rnd() * (FOLDS.len() - 1) as f32) as usize;
            self.n = FOLDS.into_iter().filter(|&n| n != cur).nth(pick).unwrap_or(cur);
            self.last_fold = c.t;
        }
        let seg = TAU / self.n as f32;
        let half = seg / 2.0;

        // Inject the waveform as a radial trace inside the wedge the fold samples from.
        let ang = self.pick + half * 0.5;
        let gain = (r0 / 90.0).clamp(0.3, 1.0);
        let (uy, ux) = ang.sin_cos();
        let amp = r0 * (0.05 + energy * 0.12);
        let (mut px, mut py) = (0.0, 0.0);
        for i in 0..=90 {
            let r = r0 * (0.04 + 0.92 * i as f32 / 90.0);
            let off = c.a.wave_n[i * 16] * amp;
            let (x, y) = (cx + ux * r - uy * off, cy + uy * r + ux * off);
            if i > 0 {
                self.b.line(px, py, x, y, c.palc(self.hue + i as f32 / 180.0), (0.12 + energy * 0.2) * gain);
            }
            (px, py) = (x, y);
        }
        if beat {
            for _ in 0..14 {
                let a2 = self.pick + c.rnd() * half;
                let v = r0 * (0.5 + c.rnd() * 0.9);
                let tint = c.rnd() * 0.2;
                let col = c.palc(self.hue + 0.5 + tint);
                self.parts.push(Spark { x: cx, y: cy, vx: a2.cos() * v, vy: a2.sin() * v, col });
            }
        }
        for q in &mut self.parts {
            q.x += q.vx * dt;
            q.y += q.vy * dt;
            self.b.plot(q.x, q.y, q.col, 0.9 * gain);
        }
        self.parts.retain(|q| (q.x - cx).hypot(q.y - cy) < r0);
        if self.parts.len() > 300 {
            self.parts.drain(..self.parts.len() - 300);
        }

        // Fold: every pixel reads from the single wedge [pick, pick + half].
        let (rr, th, rot, pick, wu) = (&self.r, &self.th, self.rot, self.pick, self.o.w);
        warp(
            &mut self.o,
            &self.b,
            |x, y| {
                let i = y * wu + x;
                let mut t = (th[i] - rot).rem_euclid(seg);
                if t > half {
                    t = seg - t;
                }
                let (s, co) = (t + pick).sin_cos();
                (cx + co * rr[i], cy + s * rr[i])
            },
            1.0,
        );
        c.blit(&self.o, 0, 0);
        std::mem::swap(&mut self.a, &mut self.b);
    }
}
