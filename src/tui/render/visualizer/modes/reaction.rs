//! Reaction: a living chemical pattern of spots and worms that grows, splits and fills
//! the screen like coral or cells under a microscope. Beats plant new seeds and a drop
//! clears a hole for fresh growth.
//! bass → feed rate (spots ↔ labyrinths) · mids → kill rate · energy → growth speed · beat → new seed · drop → clears a patch

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, blue, green, red, smooth};

/// Gray-Scott on a grid at half the pixel resolution, wrapping at the edges.
pub struct Reaction {
    p: Pix,
    gw: usize,
    gh: usize,
    u: Vec<f32>,
    v: Vec<f32>,
    u2: Vec<f32>,
    v2: Vec<f32>,
    /// Neighbour columns and row offsets (already × gw), wrapped.
    xm: Vec<usize>,
    xp: Vec<usize>,
    ym: Vec<usize>,
    yp: Vec<usize>,
    carry: f32,
    hue: f32,
}

impl Reaction {
    pub fn new(c: &mut Ctx) -> Self {
        let p = c.pix();
        let (gw, gh) = (p.w.div_ceil(2).max(4), p.h.div_ceil(2).max(4));
        let n = gw * gh;
        let mut s = Reaction {
            p,
            gw,
            gh,
            u: vec![1.0; n],
            v: vec![0.0; n],
            u2: vec![0.0; n],
            v2: vec![0.0; n],
            xm: (0..gw).map(|x| (x + gw - 1) % gw).collect(),
            xp: (0..gw).map(|x| (x + 1) % gw).collect(),
            ym: (0..gh).map(|y| (y + gh - 1) % gh * gw).collect(),
            yp: (0..gh).map(|y| (y + 1) % gh * gw).collect(),
            carry: 0.0,
            hue: c.rnd(),
        };
        for _ in 0..(n as f32 / 120.0).max(4.0).ceil() as usize {
            let (x, y) = (c.rnd() * gw as f32, c.rnd() * gh as f32);
            s.disc(x, y, 2.0, 0.25, 0.9);
        }
        s
    }

    /// Set every cell within `r` of (`cx`, `cy`) to (`u`, `v`), wrapping: a seed is
    /// (0.25, 0.9), a cleared patch (1, 0).
    fn disc(&mut self, cx: f32, cy: f32, r: f32, u: f32, v: f32) {
        let (gw, gh) = (self.gw as i32, self.gh as i32);
        let mut y = (cy - r).floor() as i32;
        while y as f32 <= cy + r {
            let mut x = (cx - r).floor() as i32;
            while x as f32 <= cx + r {
                if (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2) <= r * r {
                    let i = (y.rem_euclid(gh) * gw + x.rem_euclid(gw)) as usize;
                    self.v[i] = v;
                    self.u[i] = u;
                }
                x += 1;
            }
            y += 1;
        }
    }

    /// One Gray-Scott step (Karl Sims weights, Da 1, Db 0.5, dt 1).
    fn step(&mut self, f: f32, k: f32) {
        let (gw, u, v) = (self.gw, &self.u, &self.v);
        for (y, (&up, &dn)) in self.ym.iter().zip(&self.yp).enumerate() {
            let row = y * gw;
            for (x, (&l, &r)) in self.xm.iter().zip(&self.xp).enumerate() {
                let i = row + x;
                let lap = |a: &[f32]| {
                    -a[i] + 0.2 * (a[row + l] + a[row + r] + a[up + x] + a[dn + x])
                        + 0.05 * (a[up + l] + a[up + r] + a[dn + l] + a[dn + r])
                };
                let (uu, vv) = (u[i], v[i]);
                let uvv = uu * vv * vv;
                self.u2[i] = (uu + lap(u) - uvv + f * (1.0 - uu)).clamp(0.0, 1.0);
                self.v2[i] = (vv + 0.5 * lap(v) + uvv - (k + f) * vv).clamp(0.0, 1.0);
            }
        }
        std::mem::swap(&mut self.u, &mut self.u2);
        std::mem::swap(&mut self.v, &mut self.v2);
    }
}

impl Mode for Reaction {
    fn render(&mut self, c: &mut Ctx) {
        let (gw, gh) = (self.gw as f32, self.gh as f32);
        let (bass, mid, energy) = (c.a.bass, c.a.mid, c.a.energy);
        if c.a.beat {
            let (x, y) = (c.rnd() * gw, c.rnd() * gh);
            self.disc(x, y, 1.5 + bass * 2.0, 0.25, 0.9);
        }
        if c.a.drop {
            let (x, y) = (c.rnd() * gw, c.rnd() * gh);
            self.disc(x, y, gw.min(gh) * 0.35, 1.0, 0.0);
        }
        let (f, kk) = (0.029 + bass * 0.008, 0.0565 + mid * 0.0035);
        self.carry += c.dt * 60.0 * (3.0 + energy * 7.0);
        let steps = self.carry.floor().min(16.0);
        self.carry -= steps;
        for _ in 0..steps as usize {
            self.step(f, kk);
        }
        let live: f32 = self.v.iter().step_by(7).sum();
        if live < self.v.len() as f32 / 7.0 * 0.01 {
            let (x, y) = (c.rnd() * gw, c.rnd() * gh);
            self.disc(x, y, 2.0, 0.25, 0.9);
        }
        self.hue += c.dt * 0.01;
        let (w, h, gwi) = (self.p.w, self.p.h, self.gw);
        let glow = 0.75 + 0.35 * energy;
        // Bilinear lookup of the half-resolution grid at a pixel's centre.
        let axis = |p: usize, g: f32| {
            let t = ((p as f32 + 0.5) / 2.0 - 0.5).max(0.0).min(g - 1.001);
            let i = t as usize;
            (i, (i + 1).min(g as usize - 1), t - i as f32)
        };
        for y in 0..h {
            let (y0, y1, fy) = axis(y, gh);
            let (r0, r1) = (&self.v[y0 * gwi..][..gwi], &self.v[y1 * gwi..][..gwi]);
            for x in 0..w {
                let (x0, x1, fx) = axis(x, gw);
                let v = (r0[x0] * (1.0 - fx) + r0[x1] * fx) * (1.0 - fy) + (r1[x0] * (1.0 - fx) + r1[x1] * fx) * fy;
                let q = smooth(0.12, 0.34, v);
                let edge = smooth(0.08, 0.22, v) - smooth(0.25, 0.4, v);
                let kq = (q * 0.7 + edge * 0.5) * glow;
                let col = c.palc(self.hue + q * 0.55);
                let i = (y * w + x) * 3;
                self.p.d[i] = red(col) * kq;
                self.p.d[i + 1] = green(col) * kq;
                self.p.d[i + 2] = blue(col) * kq;
            }
        }
        c.blit(&self.p, 0, 0);
    }
}
