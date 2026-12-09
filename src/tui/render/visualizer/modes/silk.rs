//! Silk Ribbons: a sheet of fine glowing threads sweeps through a slow harmonograph
//! figure, bunching into bright folds where it turns. Each pass is left behind in a
//! softly fading, slowly zooming haze, so the light layers up like silk.
//! strongest bands → the loop ratio of the figure · bass → sheet width and zoom · mids → figure rotation · beat → new ratio (at most every 3 s) · energy → speed and brightness

use super::{Ctx, Mode, warp};
use crate::tui::render::visualizer::gfx::{Pix, TAU, bloom, tone};

pub struct Silk {
    a: Pix,
    b: Pix,
    o: Pix,
    q: Pix,
    tau: f32,
    fx: f32,
    fy: f32,
    tx: f32,
    ty: f32,
    ph: f32,
    hue: f32,
    wait: f32,
    bs: f32,
}

impl Silk {
    pub fn new(c: &mut Ctx) -> Self {
        let (ph, hue) = (c.rnd() * TAU, c.rnd());
        Silk { a: c.pix(), b: c.pix(), o: c.pix(), q: c.pix(), tau: 0.0, fx: 3.0, fy: 2.0, tx: 3.0, ty: 2.0, ph, hue, wait: 0.0, bs: 0.0 }
    }
}

impl Mode for Silk {
    fn render(&mut self, c: &mut Ctx) {
        let (dt, k) = (c.dt, c.dt * 60.0);
        let (w, h) = (self.a.w as f32, self.a.h as f32);
        let (cx, cy) = (w / 2.0, h / 2.0);
        if w < 4.0 || h < 4.0 {
            return;
        }
        let (bass, mid, energy, pulse) = (c.a.bass, c.a.mid, c.a.energy, c.a.pulse);
        self.bs += (bass - self.bs) * (1.0 - 0.9_f32.powf(k));
        let z = 1.0 - (0.0015 + self.bs * 0.004) * k;
        let ro = (0.001 + 0.003 * mid) * k;
        let (cs, sn) = (ro.cos(), ro.sin());
        warp(
            &mut self.b,
            &self.a,
            |x, y| {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                (cx + (dx * cs - dy * sn) * z, cy + (dx * sn + dy * cs) * z)
            },
            0.95_f32.powf(k),
        );
        // Retarget the frequency ratio from the two strongest bands on a beat (at most every 3 s).
        self.wait -= dt;
        if (c.a.beat && self.wait <= 0.0) || self.wait < -8.0 {
            let bands = c.a.bands(10);
            let i1 = (0..10).fold(0, |b, i| if bands[i] > bands[b] { i } else { b });
            let i2 = (0..10).fold(usize::from(i1 == 0), |b, i| if i != i1 && bands[i] > bands[b] { i } else { b });
            self.tx = (1 + i1 % 5) as f32;
            self.ty = (1 + i2 % 5) as f32;
            if self.ty == self.tx {
                self.ty = self.tx + 1.0;
            }
            self.wait = 3.0;
        }
        let e = 1.0 - 0.985_f32.powf(k);
        self.fx += (self.tx - self.fx) * e;
        self.fy += (self.ty - self.fy) * e;
        let speed = 0.35 + 1.4 * energy + 0.4 * pulse;
        self.tau += dt * speed;
        self.ph += dt * (0.05 + 0.25 * mid);
        self.hue += dt * (0.01 + 0.03 * energy);
        // A family of K harmonograph curves, each a little out of phase with the next. They spread into
        // a sheet where the curve is fast and bunch up where it turns, and the bunching reads as folds.
        let (rx, ry, fx, fy, ph, tau) = (w * 0.4, h * 0.4, self.fx, self.fy, self.ph, self.tau);
        let kk = 8;
        let segs = ((w + h) * 0.6).round().clamp(40.0, 140.0) as usize;
        let (l, sp) = (TAU * 0.55, 0.25 + 0.4 * self.bs);
        let al0 = 0.034 * speed.min(1.6) * (0.6 + 0.5 * energy) * (w.min(h) / 60.0).clamp(0.5, 1.2);
        for j in 0..kk {
            let f = j as f32 / (kk - 1) as f32;
            let (dx, dy) = ((f - 0.5) * sp, (f - 0.5) * sp * -0.6);
            let col = c.palc(self.hue + f * 0.45);
            let edge = if j == 0 || j == kk - 1 { 1.4 } else { 1.0 };
            let (mut px, mut py) = (0.0, 0.0);
            for i in 0..=segs {
                let u = tau - l + l * i as f32 / segs as f32;
                let x = cx + rx * (0.8 * (fx * u + ph + dx).sin() + 0.2 * (fy * u + ph * 1.3 + 1.0).sin());
                let y = cy + ry * (0.8 * (fy * u + dy).sin() + 0.2 * (fx * u + 2.0 + dx).sin());
                if i > 0 {
                    let a = al0 * edge * (std::f32::consts::PI * i as f32 / segs as f32).sin();
                    self.b.line(px, py, x, y, col, a);
                }
                (px, py) = (x, y);
            }
        }
        bloom(&mut self.o, &self.b, 0.6);
        tone(&mut self.q, &self.o, 150.0, 235.0);
        c.blit(&self.q, 0, 0);
        std::mem::swap(&mut self.a, &mut self.b);
    }
}
