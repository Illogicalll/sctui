//! Prism Bloom: white flowers traced by the spectrum bloom outward from the centre one after
//! another, and as each one grows its light splits into three coloured outlines, like a ray
//! through a prism, trailing soft rainbow smears.
//! spectrum → each flower's outline · bass → bloom speed · treble → how far the colours split ·
//! mids → turn · beat → an extra, brighter flower
//!
//! The buffer's three channels hold three separate lights, later coloured with three palette
//! stops. Each light flows outward at its own speed and turn (the dispersion), so a white shape,
//! equal in all three, splits into coloured fringes as it grows.

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, TAU, blue, expose, green, mix, red};

const RGB1: [u32; 3] = [0xff0000, 0x00ff00, 0x0000ff];

struct Flower {
    /// Outline offsets from the centre, x y pairs.
    pts: Vec<f32>,
    /// Per light: log of its scale, and its turn.
    ls: [f32; 3],
    rot: [f32; 3],
    age: f32,
    a: f32,
}

pub struct Prism {
    a: Pix,
    b: Pix,
    o: Pix,
    rings: Vec<Flower>,
    /// The live outline, rebuilt each frame.
    live: Vec<f32>,
    turn: f32,
    acc: f32,
    disp: f32,
}

impl Prism {
    pub fn new(c: &mut Ctx) -> Self {
        Prism { a: c.pix(), b: c.pix(), o: c.pix(), rings: Vec::new(), live: Vec::new(), turn: c.rnd() * TAU, acc: 0.0, disp: 0.15 }
    }
}

/// Bilinear read of channel `ch` of a `w`×`h` Pix buffer; black outside.
#[inline]
fn tap(d: &[f32], w: usize, h: usize, x: f32, y: f32, ch: usize) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0, wi, hi) = (x0 as isize, y0 as isize, w as isize, h as isize);
    if x0 < -1 || y0 < -1 || x0 >= wi || y0 >= hi {
        return 0.0;
    }
    let at = |xx: isize, yy: isize| {
        if xx >= 0 && yy >= 0 && xx < wi && yy < hi { d[(yy as usize * w + xx as usize) * 3 + ch] } else { 0.0 }
    };
    let (p, q, r, u) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
    let top = p + (q - p) * fx;
    top + (r + (u - r) * fx - top) * fy
}

/// The spectrum as a closed, mirror-symmetric flower, written into `pts`.
fn shape(pts: &mut Vec<f32>, n: usize, bands: &[f32], turn: f32, r0: f32, t: f32) {
    pts.clear();
    for j in 0..=n {
        let u = j as f32 / n as f32;
        let th = u * TAU + turn;
        let fi = (if u < 0.5 { u * 2.0 } else { 2.0 - u * 2.0 }) * 22.99;
        let i0 = fi as usize;
        let bv = bands[i0] + (bands[i0 + 1] - bands[i0]) * (fi - i0 as f32);
        let r = r0 * (0.1 + 0.26 * bv + 0.025 * (u * TAU * 5.0 + t * 1.3).sin());
        pts.extend([th.cos() * r, th.sin() * r]);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(p: &mut Pix, pts: &[f32], cx: f32, cy: f32, sc: f32, rot: f32, col: u32, al: f32) {
    let (cs, sn) = (rot.cos() * sc, rot.sin() * sc);
    let (mut px, mut py) = (0.0, 0.0);
    for (j, q) in pts.chunks_exact(2).enumerate() {
        let (x, y) = (cx + q[0] * cs - q[1] * sn, cy + q[0] * sn + q[1] * cs);
        if j > 0 {
            p.line(px, py, x, y, col, al);
        }
        (px, py) = (x, y);
    }
}

impl Mode for Prism {
    fn render(&mut self, c: &mut Ctx) {
        let (wu, hu) = (self.a.w, self.a.h);
        let (w, h) = (wu as f32, hu as f32);
        let (cx, cy, t, dt, k) = (w / 2.0, h / 2.0, c.t, c.dt, c.dt * 60.0);
        let r0 = (w / 2.0).min(h * 0.62).max(3.0);
        let diag = w.hypot(h) / 2.0;
        self.disp += (0.1 + c.a.treble * 0.45 - self.disp) * (1.0 - 0.95_f32.powf(k));
        let v = 0.6 + c.a.bass * 0.9 + c.a.pulse * 0.5;
        let wt = (0.12 + c.a.mid * 0.45) * (t * 0.07 + 1.0).sin();
        let f = [1.0 - self.disp, 1.0, 1.0 + self.disp];
        // Feedback: each light drifts outward at half the flowers' speed, so they leave smeared trails.
        let (mut cc, mut sc) = ([0.0; 3], [0.0; 3]);
        for ch in 0..3 {
            let (z, r) = ((-v * 0.5 * f[ch] * dt).exp(), wt * 0.5 * f[ch] * dt);
            (cc[ch], sc[ch]) = (r.cos() * z, r.sin() * z);
        }
        let dec = 0.72_f32.powf(k);
        let (sd, dd) = (&self.a.d, &mut self.b.d);
        for y in 0..hu {
            let dy = y as f32 - cy;
            for x in 0..wu {
                let (dx, i) = (x as f32 - cx, (y * wu + x) * 3);
                for ch in 0..3 {
                    let (sx, sy) = (cx + dx * cc[ch] - dy * sc[ch], cy + dx * sc[ch] + dy * cc[ch]);
                    dd[i + ch] = tap(sd, wu, hu, sx, sy, ch) * dec;
                }
            }
        }
        let bands = c.a.bands(24);
        let n = ((w + h) * 1.2).round().clamp(40.0, 200.0) as usize;
        self.turn += dt * 0.05;
        self.acc += dt;
        if self.acc > 0.24 || c.a.beat {
            self.acc = 0.0;
            let mut pts = Vec::with_capacity((n + 1) * 2);
            shape(&mut pts, n, &bands, self.turn, r0, t);
            let a = if c.a.beat { 0.9 } else { 0.4 + c.a.energy * 0.3 };
            self.rings.push(Flower { pts, ls: [0.0; 3], rot: [0.0; 3], age: 0.0, a });
        }
        let gs = (r0 / 50.0).clamp(0.45, 1.0);
        let b = &mut self.b;
        self.rings.retain_mut(|g| {
            g.age += dt;
            let al = g.a * (-g.age * 1.8).exp() * gs;
            for ch in 0..3 {
                g.ls[ch] += v * f[ch] * dt;
                g.rot[ch] += wt * f[ch] * dt;
                draw(b, &g.pts, cx, cy, g.ls[ch].exp(), g.rot[ch], RGB1[ch], al);
            }
            al >= 0.03 && g.ls[0].exp() * r0 * 0.1 <= diag
        });
        if self.rings.len() > 40 {
            self.rings.drain(..self.rings.len() - 40);
        }
        // Display: light j takes palette stop j; where all three overlap they add up to a palette white.
        let ks: [[f32; 3]; 3] = std::array::from_fn(|j| {
            let p = c.pal(j as f32 / 2.0);
            [red(p) / 255.0, green(p) / 255.0, blue(p) / 255.0]
        });
        let gn = 0.75 * 255.0;
        for (o, s) in self.o.d.chunks_exact_mut(3).zip(self.b.d.chunks_exact_mut(3)) {
            let mut e = [0.0; 3];
            for ch in 0..3 {
                s[ch] = s[ch].min(400.0);
                e[ch] = gn * (1.0 - (-s[ch] / 110.0).exp());
            }
            for ch in 0..3 {
                o[ch] = ks[0][ch] * e[0] + ks[1][ch] * e[1] + ks[2][ch] * e[2];
            }
        }
        shape(&mut self.live, n, &bands, self.turn, r0, t);
        let col = mix(c.pal(0.5), 0xffffff, 0.7);
        draw(&mut self.o, &self.live, cx, cy, 1.0, 0.0, col, 0.3 + 0.3 * c.a.energy);
        expose(&mut self.o, 240.0);
        c.blit(&self.o, 0, 0);
        std::mem::swap(&mut self.a, &mut self.b);
    }
}
