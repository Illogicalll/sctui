//! Supernova: a blazing star whose rays, one per frequency band, stream outward in long
//! zoom-blurred streaks. Every beat throws off a glowing shell, and a drop sets off a big burst
//! that shifts the colours.
//! spectrum → length and brightness of the rays · bass → core size and outflow speed · mids →
//! slow turn · beat → shock shell · drop (or a heavy beat after a lull) → burst of sparks and a
//! colour shift

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, TAU, expose, mix};

struct Spark {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
}

pub struct Supernova {
    a: Pix,
    b: Pix,
    hue: f32,
    spin: f32,
    flash: f32,
    sparks: Vec<Spark>,
    last_burst: f32,
}

impl Supernova {
    pub fn new(c: &mut Ctx) -> Self {
        Supernova { a: c.pix(), b: c.pix(), hue: 0.0, spin: c.rnd() * TAU, flash: 0.0, sparks: Vec::new(), last_burst: c.t }
    }
}

/// A dotted circle of radius `r` round (`cx`, `cy`).
fn ring(p: &mut Pix, cx: f32, cy: f32, r: f32, col: u32, a: f32) {
    let m = ((r * 6.3).ceil() as usize).max(24);
    for i in 0..m {
        let th = i as f32 / m as f32 * TAU;
        p.plot(cx + th.cos() * r, cy + th.sin() * r, col, a);
    }
}

impl Mode for Supernova {
    fn render(&mut self, c: &mut Ctx) {
        let (wu, hu) = (self.a.w, self.a.h);
        let (w, h) = (wu as f32, hu as f32);
        let (cx, cy, dt, k) = (w / 2.0, h / 2.0, c.dt, c.dt * 60.0);
        let (bass, mid, pulse, beat) = (c.a.bass, c.a.mid, c.a.pulse, c.a.beat);
        let rm = (w / 2.0).min(h * 0.62).max(3.0);
        let diag = w.hypot(h) / 2.0;
        // Radial zoom blur: each pixel averages two points nearer the centre, so light streams outward.
        let zs = (0.013 + bass * 0.018 + pulse * 0.015 + self.flash * 0.02) * k;
        let (z1, z2, dec) = (1.0 - zs, 1.0 - zs * 2.6, 0.86_f32.powf(k) * 0.5);
        let (src, dd) = (&self.a, &mut self.b.d);
        for y in 0..hu {
            let dy = y as f32 - cy;
            for x in 0..wu {
                let (dx, i) = (x as f32 - cx, (y * wu + x) * 3);
                let p = src.sample(cx + dx * z1, cy + dy * z1);
                let q = src.sample(cx + dx * z2, cy + dy * z2);
                for ch in 0..3 {
                    dd[i + ch] = (p[ch] + q[ch]) * dec;
                }
            }
        }
        // Drops are rare, so a heavy beat after a long gap also counts.
        let burst = c.a.drop || (beat && bass > 0.72 && c.t - self.last_burst > 6.0);
        if burst {
            self.last_burst = c.t;
            self.hue += 0.3 + c.rnd() * 0.3;
            self.flash = 1.0;
            for _ in 0..90 {
                let th = c.rnd() * TAU;
                let v = rm * (0.6 + c.rnd() * 1.6);
                self.sparks.push(Spark { x: cx, y: cy, vx: th.cos() * v, vy: th.sin() * v, life: 1.0 });
            }
        }
        self.flash *= 0.94_f32.powf(k);
        self.spin += dt * (0.03 + mid * 0.15);
        self.hue += dt * 0.004;
        // Rays: one per band, mirrored left/right, from the rim of the core.
        const NB: usize = 40;
        let bands = c.a.bands(NB);
        let r0 = rm * (0.06 + bass * 0.05 + self.flash * 0.05);
        let gs = (rm / 50.0).clamp(0.35, 1.0);
        let b = &mut self.b;
        for i in 0..NB * 2 {
            let s = (i as f32 + 0.5) / (NB * 2) as f32;
            let u = s * 3.0;
            let bi = (((2.0 * u.fract() - 1.0).abs() * NB as f32) as usize).min(NB - 1);
            let v = bands[bi];
            let (sn, cs) = (s * TAU + self.spin).sin_cos();
            let len = rm * (0.04 + 0.55 * v * v);
            let col = c.palc(self.hue + 0.05 + bi as f32 / NB as f32 * 0.45);
            b.line(cx + cs * r0, cy + sn * r0, cx + cs * (r0 + len), cy + sn * (r0 + len), col, (0.04 + 0.6 * v) * gs);
        }
        let hot = mix(c.palc(self.hue + 0.5), 0xffffff, 0.45);
        b.glow(cx, cy, r0 * 1.5 + 1.0, hot, 0.22 + bass * 0.3 + self.flash * 0.8);
        if beat {
            ring(b, cx, cy, r0 * 1.5 + 1.0, mix(c.palc(self.hue + 0.35), 0xffffff, 0.3), 0.8 * gs + 0.3);
        }
        if burst {
            ring(b, cx, cy, r0 * 2.2 + 2.0, 0xffffff, 1.3);
        }
        let col = c.palc(self.hue + 0.45);
        self.sparks.retain_mut(|q| {
            q.x += q.vx * dt;
            q.y += q.vy * dt;
            q.life -= dt * 0.8;
            b.plot(q.x, q.y, col, q.life);
            q.life > 0.0 && (q.x - cx).hypot(q.y - cy) < diag
        });
        expose(b, 235.0);
        c.blit(b, 0, 0);
        std::mem::swap(&mut self.a, &mut self.b);
    }
}
