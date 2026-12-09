//! Ink in Water: coloured ink pours from a few drifting wells and billows through slowly
//! turning water, curling into plumes and fading as it spreads. Each well belongs to part
//! of the spectrum, so the louder a band, the more of its colour clouds the water. The dye
//! (three float channels on a coarse grid) is advected (MacCormack) through curl noise plus
//! vortex-pair jets and beat puffs.
//! band group per well → ink flow · bass → jet force · mids → current speed and turning · loudness → brightness · beat → a puff that rolls into a mushroom

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, TAU, blue, green, noise, red, tame};

/// Sim grid nodes per velocity node.
const S: usize = 2;
const WELLS: usize = 5;

/// Bilinear RGB tap of a w×h×3 grid at (sx, sy), zero outside: the value, then the min
/// and max of the four taps per channel (the min is 0 unless all four are inside).
fn tap4(f: &[f32], w: usize, h: usize, sx: f32, sy: f32) -> [[f32; 3]; 3] {
    let (x0, y0) = (sx.floor(), sy.floor());
    let (fx, fy) = (sx - x0, sy - y0);
    let (x0, y0, w_, h_) = (x0 as isize, y0 as isize, w as isize, h as isize);
    let (in0, in1) = (x0 >= 0 && x0 < w_, x0 + 1 >= 0 && x0 + 1 < w_);
    let (row_a, row_b) = (y0 >= 0 && y0 < h_, y0 + 1 >= 0 && y0 + 1 < h_);
    let all = in0 && in1 && row_a && row_b;
    let at = |ok: bool, x: isize, y: isize| if ok { Some((y * w_ + x) as usize * 3) } else { None };
    let taps = [
        (at(row_a && in0, x0, y0), (1.0 - fx) * (1.0 - fy)),
        (at(row_a && in1, x0 + 1, y0), fx * (1.0 - fy)),
        (at(row_b && in0, x0, y0 + 1), (1.0 - fx) * fy),
        (at(row_b && in1, x0 + 1, y0 + 1), fx * fy),
    ];
    let mut out = [[0.0; 3]; 3];
    for ch in 0..3 {
        let (mut v, mut lo, mut hi) = (0.0, f32::MAX, f32::MIN);
        for (i, k) in taps {
            let s = i.map_or(0.0, |i| f[i + ch]);
            v += s * k;
            lo = lo.min(s);
            hi = hi.max(s);
        }
        out[0][ch] = v;
        out[1][ch] = if all { lo } else { 0.0 };
        out[2][ch] = hi;
    }
    out
}

/// The flow at (x, y) of a vortex pair at (cx, cy) whose jet points along (dx, dy):
/// speed ≈ v along the axis, radius r.
#[allow(clippy::too_many_arguments)]
fn dipole(x: f32, y: f32, cx: f32, cy: f32, dx: f32, dy: f32, r: f32, v: f32) -> (f32, f32) {
    let (px, py, g, r2) = (-dy * r * 0.6, dx * r * 0.6, v / (0.43 * r), 1.0 / (r * r));
    let mut o = (0.0, 0.0);
    for sg in [-1.0, 1.0] {
        let (rx, ry) = (x - cx - sg * px, y - cy - sg * py);
        let d2 = (rx * rx + ry * ry) * r2;
        if d2 < 9.0 {
            let w = sg * g * (-d2).exp();
            o.0 -= ry * w;
            o.1 += rx * w;
        }
    }
    o
}

/// Adds a soft gaussian disc of `col` × `amt` to the dye.
#[allow(clippy::too_many_arguments)]
fn splat(d: &mut [f32], gw: usize, gh: usize, px: f32, py: f32, rad: f32, col: u32, amt: f32) {
    let r2 = rad * rad;
    let (r0, g0, b0) = (red(col) / 255.0 * amt, green(col) / 255.0 * amt, blue(col) / 255.0 * amt);
    let span = |p: f32, n: usize| ((p - rad * 2.0).floor().max(0.0), (p + rad * 2.0).ceil().min(n as f32 - 1.0));
    let ((x0, x1), (y0, y1)) = (span(px, gw), span(py, gh));
    if x1 < x0 || y1 < y0 {
        return;
    }
    for y in y0 as usize..=y1 as usize {
        for x in x0 as usize..=x1 as usize {
            let w = (-((x as f32 - px).powi(2) + (y as f32 - py).powi(2)) / r2).exp();
            let o = (y * gw + x) * 3;
            d[o] += r0 * w;
            d[o + 1] += g0 * w;
            d[o + 2] += b0 * w;
        }
    }
}

struct Well {
    seed: f32,
    amt: f32,
    peak: f32,
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
}

struct Puff {
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    life: f32,
    /// The well it came from (for its colour).
    well: usize,
}

pub struct Ink {
    p: Pix,
    f: f32,
    gw: usize,
    gh: usize,
    nx: usize,
    ny: usize,
    em: Vec<Well>,
    puffs: Vec<Puff>,
    rot: f32,
    z: f32,
    ring: f32,
    loud: f32,
    boot: bool,
    /// Dye now and next, the semi-Lagrangian guess and its per-cell clamp range.
    a: Vec<f32>,
    b: Vec<f32>,
    hat: Vec<f32>,
    mn: Vec<f32>,
    mx: Vec<f32>,
    /// Per-cell displacement this frame.
    cvx: Vec<f32>,
    cvy: Vec<f32>,
    dens: Vec<f32>,
    col: Vec<f32>,
    /// Stream function (with a ring of extra nodes) and velocity on the coarse grid.
    psi: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
}

impl Ink {
    pub fn new(c: &mut Ctx) -> Self {
        let p = c.pix();
        let f = ((p.w * p.h) as f32 / 9000.0).sqrt().max(1.0);
        let gw = ((p.w as f32 / f).ceil() as usize).max(2);
        let gh = ((p.h as f32 / f).ceil() as usize).max(2);
        let (nx, ny) = (gw.div_ceil(S) + 2, gh.div_ceil(S) + 2);
        let em = (0..WELLS)
            .map(|i| Well { seed: i as f32 * 17.3 + c.rnd() * 50.0, amt: 0.2, peak: 0.3, x: 0.0, y: 0.0, dx: 1.0, dy: 0.0 })
            .collect();
        let (n, n3) = (gw * gh, gw * gh * 3);
        Ink {
            p,
            f,
            gw,
            gh,
            nx,
            ny,
            em,
            puffs: Vec::with_capacity(WELLS + 2),
            rot: c.rnd() * TAU,
            z: c.rnd() * 50.0,
            ring: c.rnd() * TAU,
            loud: 0.0,
            boot: true,
            a: vec![0.0; n3],
            b: vec![0.0; n3],
            hat: vec![0.0; n3],
            mn: vec![0.0; n3],
            mx: vec![0.0; n3],
            cvx: vec![0.0; n],
            cvy: vec![0.0; n],
            dens: vec![0.0; n],
            col: vec![0.0; n3],
            psi: vec![0.0; (nx + 2) * (ny + 2)],
            vx: vec![0.0; nx * ny],
            vy: vec![0.0; nx * ny],
        }
    }

    /// Velocity on the coarse grid: curl of a turning noise stream function, plus jets and puffs.
    fn flow(&mut self, c: &Ctx, push: f32) {
        let (gw, gh, nx, ny) = (self.gw as f32, self.gh as f32, self.nx, self.ny);
        let fs = 4.2 / gw;
        let (sr, cr) = self.rot.sin_cos();
        let (cx, cy, z, pw) = (gw / 2.0, gh / 2.0, self.z, nx + 2);
        for j in 0..ny + 2 {
            for i in 0..pw {
                let (x, y) = ((i as f32 - 1.0) * S as f32 - cx, (j as f32 - 1.0) * S as f32 - cy);
                let (xx, yy) = ((x * cr - y * sr) * fs, (x * sr + y * cr) * fs);
                self.psi[j * pw + i] = noise(xx, yy, z) + 0.35 * noise(xx * 2.1 + 5.1, yy * 2.1, z * 1.6);
            }
        }
        let a = &c.a;
        let spd = gw * (0.03 + self.loud * 0.03 + a.mid * 0.05 + a.energy * 0.03 + a.pulse * 0.03) / (2.0 * S as f32 * fs);
        let rj = gw.min(gh * 1.6) * 0.06;
        let jet = gw * (0.03 + a.bass * 0.15 + a.pulse * 0.08);
        let rp = gw.min(gh * 1.6) * 0.08;
        let psi = &self.psi;
        for j in 0..ny {
            for i in 0..nx {
                let (pi, n) = ((j + 1) * pw + i + 1, j * nx + i);
                let (x, y) = ((i * S) as f32, (j * S) as f32);
                let mut o = ((psi[pi + pw] - psi[pi - pw]) * spd, -(psi[pi + 1] - psi[pi - 1]) * spd);
                // wells and puffs push with vortex pairs (divergence-free, so the ink never piles up or tears)
                for e in &self.em {
                    let d = dipole(x, y, e.x + e.dx * rj, e.y + e.dy * rj, e.dx, e.dy, rj, jet * (0.25 + e.amt));
                    o = (o.0 + d.0, o.1 + d.1);
                }
                for q in &self.puffs {
                    let d = dipole(x, y, q.x, q.y, q.dx, q.dy, rp, push * q.life);
                    o = (o.0 + d.0, o.1 + d.1);
                }
                (self.vx[n], self.vy[n]) = o;
            }
        }
    }

    /// Advect the dye (MacCormack): pull it back along the flow, push the result forward
    /// again, and correct by half the round-trip error. Clamped to the source taps so it
    /// never rings. Keeps filaments sharp.
    fn advect(&mut self, dt: f32, decay: f32) {
        let (gw, gh, nx) = (self.gw, self.gh, self.nx);
        for y in 0..gh {
            let v = y as f32 / S as f32;
            let (j0, fv) = (v as usize, v.fract());
            for x in 0..gw {
                let u = x as f32 / S as f32;
                let (i0, fu) = (u as usize, u.fract());
                let m = j0 * nx + i0;
                let (w0, w1, w2, w3) = ((1.0 - fu) * (1.0 - fv) * dt, fu * (1.0 - fv) * dt, (1.0 - fu) * fv * dt, fu * fv * dt);
                let n = y * gw + x;
                self.cvx[n] = self.vx[m] * w0 + self.vx[m + 1] * w1 + self.vx[m + nx] * w2 + self.vx[m + nx + 1] * w3;
                self.cvy[n] = self.vy[m] * w0 + self.vy[m + 1] * w1 + self.vy[m + nx] * w2 + self.vy[m + nx + 1] * w3;
            }
        }
        for y in 0..gh {
            for x in 0..gw {
                let n = y * gw + x;
                let [v, lo, hi] = tap4(&self.a, gw, gh, x as f32 - self.cvx[n], y as f32 - self.cvy[n]);
                let o = n * 3;
                self.hat[o..o + 3].copy_from_slice(&v);
                self.mn[o..o + 3].copy_from_slice(&lo);
                self.mx[o..o + 3].copy_from_slice(&hi);
            }
        }
        for y in 0..gh {
            for x in 0..gw {
                let n = y * gw + x;
                let [back, ..] = tap4(&self.hat, gw, gh, x as f32 + self.cvx[n], y as f32 + self.cvy[n]);
                for (ch, bk) in back.iter().enumerate().take(3) {
                    let o = n * 3 + ch;
                    let v = self.hat[o] + 0.5 * (self.a[o] - bk);
                    let (lo, hi) = (self.mn[o], self.mx[o]);
                    self.b[o] = (if v < lo { lo } else if v > hi { hi } else { v }) * decay;
                }
            }
        }
        std::mem::swap(&mut self.a, &mut self.b);
    }

    /// Display, worked out per sim cell: hue-keeping tone map, a little extra saturation
    /// (mixed inks stay coloured), lit from the top left by the density gradient. Then
    /// upsampled to the pixel buffer.
    fn shade(&mut self, c: &Ctx) {
        let (gw, gh) = (self.gw, self.gh);
        let (dye, dens, col) = (&self.a, &mut self.dens, &mut self.col);
        for (d, px) in dens.iter_mut().zip(dye.chunks_exact(3)) {
            *d = px[0] + px[1] + px[2];
        }
        let gain = (0.8 + 0.25 * self.loud + 0.15 * c.a.pulse) * 240.0;
        let bg = c.pal(0.0);
        let (br, bgg, bb) = (red(bg) * 0.035, green(bg) * 0.035, blue(bg) * 0.05);
        for y in 0..gh {
            let vg = 0.6 + 0.4 * y as f32 / gh as f32;
            for x in 0..gw {
                let n = y * gw + x;
                let o = n * 3;
                let (r, g, b) = (dye[o], dye[o + 1], dye[o + 2]);
                let m = r.max(g).max(b);
                col[o..o + 3].copy_from_slice(&[br * vg, bgg * vg, bb * vg]);
                if m < 0.002 {
                    continue;
                }
                let dl = if x > 1 && y > 1 && x < gw - 2 && y < gh - 2 { dens[n + 2 * gw + 2] - dens[n - 2 * gw - 2] } else { 0.0 };
                let sh = dl * 1.2;
                let lum = 1.0 - (-2.0 * m).exp();
                let v = gain * (0.8 + 0.55 * sh / (1.0 + sh.abs())) * lum.powf(1.2) / m;
                let mean = (r + g + b) / 3.0;
                col[o] += (mean + (r - mean) * 1.35).max(0.0) * v;
                col[o + 1] += (mean + (g - mean) * 1.35).max(0.0) * v;
                col[o + 2] += (mean + (b - mean) * 1.35).max(0.0) * v;
            }
        }
        let p = &mut self.p;
        if self.f == 1.0 && col.len() == p.d.len() {
            p.d.copy_from_slice(col);
            return;
        }
        let (w, f) = (p.w, self.f);
        let fit = |v: usize, n: usize| ((v as f32 + 0.5) / f - 0.5).clamp(0.0, n as f32 - 1.001);
        for y in 0..p.h {
            let gy = fit(y, gh);
            let (y0, fy) = (gy as usize, gy.fract());
            for x in 0..w {
                let gx = fit(x, gw);
                let (x0, fx) = (gx as usize, gx.fract());
                let (o, i) = ((y0 * gw + x0) * 3, (y * w + x) * 3);
                let o2 = o + gw * 3;
                let (w0, w1, w2, w3) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy);
                for ch in 0..3 {
                    p.d[i + ch] = col[o + ch] * w0 + col[o + 3 + ch] * w1 + col[o2 + ch] * w2 + col[o2 + 3 + ch] * w3;
                }
            }
        }
    }
}

impl Mode for Ink {
    fn render(&mut self, c: &mut Ctx) {
        let (gw, gh) = (self.gw as f32, self.gh as f32);
        if self.gw < 6 || self.gh < 6 {
            return;
        }
        let (dt, k, t) = (c.dt, c.dt * 60.0, c.t);
        let bands = c.a.bands(WELLS);
        // Smoothed loudness 0..1 from the raw RMS level (bands are auto-levelled, so they can't tell quiet from loud).
        self.loud += ((c.a.level * 4.5).min(1.0) - self.loud) * (1.0 - 0.96_f32.powf(k));
        let (mid, l) = (c.a.mid, self.loud);
        self.rot += dt * (0.02 + mid * 0.06);
        self.ring += dt * (0.01 + mid * 0.03);
        self.z += dt * (0.025 + l * 0.05);
        // wells wander and swing their nozzles
        for (i, e) in self.em.iter_mut().enumerate() {
            // each well is levelled against its own recent peak, so quiet high bands still pour
            e.peak = bands[i].max(e.peak * 0.997_f32.powf(k)).max(0.15);
            e.amt += (bands[i] / e.peak - e.amt) * (1.0 - 0.8_f32.powf(k));
            // wells sit spread round an oval and aim inwards and a little round it, nozzles swinging, so the colours meet and curl
            let ra = self.ring + i as f32 / WELLS as f32 * TAU + 0.5 * noise(e.seed, t * 0.04, 0.0);
            e.x = gw * (0.5 + 0.33 * ra.cos() + 0.08 * noise(e.seed + 4.0, t * 0.05, 0.0));
            e.y = gh * (0.5 + 0.33 * ra.sin() + 0.08 * noise(e.seed + 31.7, t * 0.05, 0.0));
            let an = ra
                + std::f32::consts::PI * 0.75
                + 1.3 * noise(e.seed + 9.0, t * 0.07, 0.0)
                + 0.9 * (t * 1.6 + e.seed).sin();
            (e.dy, e.dx) = an.sin_cos();
        }
        let first = self.boot;
        if first {
            self.boot = false;
            for (i, e) in self.em.iter().enumerate() {
                self.puffs.push(Puff { x: e.x, y: e.y, dx: e.dx, dy: e.dy, life: 1.0, well: i });
            }
        }
        if c.a.beat {
            let weight = |e: &Well| 0.15 + e.amt * e.amt;
            let mut r = c.rnd() * self.em.iter().map(weight).sum::<f32>();
            let mut best = 0;
            for (i, e) in self.em.iter().enumerate() {
                r -= weight(e);
                if r <= 0.0 {
                    best = i;
                    break;
                }
            }
            let e = &self.em[best];
            self.puffs.push(Puff { x: e.x + e.dx * gw * 0.03, y: e.y + e.dy * gw * 0.03, dx: e.dx, dy: e.dy, life: 1.0, well: best });
            if self.puffs.len() > 6 {
                self.puffs.remove(0);
            }
        }
        let fade = 0.965_f32.powf(k);
        for q in &mut self.puffs {
            q.life *= fade;
        }
        self.puffs.retain(|q| q.life > 0.03);
        let push = gw * (0.25 + c.a.bass * 0.35);
        if !first {
            // the first frame has no ink to move yet
            self.flow(c, push);
            for q in &mut self.puffs {
                let s = push * 0.3 * q.life * dt;
                q.x += q.dx * s;
                q.y += q.dy * s;
            }
            self.advect(dt, 0.994_f32.powf(k));
        }
        // inject: each well a soft disc of its colour; puffs dump a big cloud
        let re = (gw * 0.013).max(0.9);
        let last = (WELLS - 1) as f32;
        for (i, e) in self.em.iter().enumerate() {
            let amt = dt * (0.45 + 3.2 * e.amt * (0.35 + 0.65 * l));
            splat(&mut self.a, self.gw, self.gh, e.x, e.y, re, c.pal(i as f32 / last), amt);
        }
        for q in self.puffs.iter().filter(|q| q.life > 0.8) {
            let amt = dt * (2.5 + c.a.bass * 2.5);
            splat(&mut self.a, self.gw, self.gh, q.x, q.y, re * 2.4, c.pal(q.well as f32 / last), amt);
        }
        self.shade(c);
        tame(&mut self.p, 170.0, 228.0);
        c.blit(&self.p, 0, 0);
    }
}
