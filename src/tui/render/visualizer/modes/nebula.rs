//! Nebula Drift: feedback in the MilkDrop tradition. Each frame the last one is zoomed,
//! turned and faded, then the waveform is drawn on top as a glowing ring, so the music
//! leaves trails of smoke that spiral outward.
//! bass → zoom pulse and ring size · mids → swirl and wobble · beat → shock ring · treble → sparks

use super::{Ctx, Mode, warp};
use crate::tui::render::visualizer::gfx::{Pix, TAU, noise};

pub struct Nebula {
    a: Pix,
    b: Pix,
    hue: f32,
}

impl Nebula {
    pub fn new(c: &mut Ctx) -> Self {
        Nebula { a: c.pix(), b: c.pix(), hue: c.rnd() }
    }
}

impl Mode for Nebula {
    fn render(&mut self, c: &mut Ctx) {
        let (w, h) = (self.a.w as f32, self.a.h as f32);
        let (cx, cy, t, k) = (w / 2.0, h / 2.0, c.t, c.dt * 60.0);
        let (bass, mid, pulse, energy, treble) = (c.a.bass, c.a.mid, c.a.pulse, c.a.energy, c.a.treble);
        let zoom = 1.0 - (0.01 + bass * 0.025 + pulse * 0.02) * k;
        let rot = (0.004 + mid * 0.018 * (t * 0.21).sin()) * k;
        let (cs, sn, wob) = (rot.cos(), rot.sin(), (0.5 + mid * 1.4) * k);
        warp(
            &mut self.b,
            &self.a,
            |x, y| {
                let (xf, yf) = (x as f32, y as f32);
                let (dx, dy) = (xf - cx, yf - cy);
                (
                    cx + (dx * cs - dy * sn) * zoom + noise(xf * 0.04, yf * 0.04, t * 0.25) * wob,
                    cy + (dx * sn + dy * cs) * zoom + noise(xf * 0.04 + 9.1, yf * 0.04, t * 0.25) * wob,
                )
            },
            0.9_f32.powf(k),
        );
        self.hue += c.dt * (0.025 + energy * 0.08);
        let n = 200;
        let r0 = w.min(h) * (0.14 + bass * 0.12);
        let (mut px, mut py) = (0.0, 0.0);
        for i in 0..=n {
            let u = i as f32 / n as f32;
            let th = u * TAU;
            let wi = ((if u < 0.5 { u * 2.0 } else { 2.0 - u * 2.0 }) * 1500.0) as usize;
            let r = r0 * (1.0 + c.a.wave_n[wi] * 0.7);
            let (x, y) = (cx + th.cos() * r, cy + th.sin() * r);
            if i > 0 {
                self.b.line(px, py, x, y, c.palc(self.hue + u), 0.22 + energy * 0.3);
            }
            (px, py) = (x, y);
        }
        if c.a.beat {
            let col = c.palc(self.hue + 0.5);
            for i in 0..120 {
                let th = i as f32 / 120.0 * TAU;
                self.b.plot(cx + th.cos() * r0 * 1.7, cy + th.sin() * r0 * 1.7, col, 0.8);
            }
        }
        for _ in 0..(treble * 30.0) as usize {
            let (x, y) = (c.rnd() * w, c.rnd() * h);
            self.b.plot(x, y, 0xffffff, 0.5);
        }
        c.blit(&self.b, 0, 0);
        std::mem::swap(&mut self.a, &mut self.b);
    }
}
