//! Wormhole: a flight down an endless tube of light. The walls glow in strips lit by the
//! spectrum, rings rush past on every beat and the tube slowly twists.
//! energy → flight speed · spectrum → wall brightness around the tube · beat → ring rushing past · bass → glow at the far end · mids → spin

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, TAU, blue, green, red, smooth};

pub struct Tunnel {
    p: Pix,
    /// Per pixel: depth down the tube, angle around it (0..1), and the depth fog × fade-in
    /// at the mouth (a function of depth only, so worked out once).
    zt: Vec<f32>,
    at: Vec<f32>,
    fog: Vec<f32>,
    travel: f32,
    spin: f32,
    rings: Vec<f32>,
}

impl Tunnel {
    pub fn new(c: &mut Ctx) -> Self {
        let p = c.pix();
        let (w, h) = (p.w, p.h);
        let k = (w as f32).min(h as f32 * 1.6) * 0.3;
        let (mut zt, mut at) = (Vec::with_capacity(w * h), Vec::with_capacity(w * h));
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 + 0.5 - w as f32 / 2.0, y as f32 + 0.5 - h as f32 / 2.0);
                zt.push((k / dx.hypot(dy).max(0.5)).min(30.0));
                at.push(dy.atan2(dx) / TAU + 0.5);
            }
        }
        let fog = zt.iter().map(|&z| (-z * 0.32).exp() * (0.3 + 0.7 * smooth(0.35, 1.6, z)) * 0.9).collect();
        Tunnel { p, zt, at, fog, travel: 0.0, spin: 0.0, rings: Vec::new() }
    }
}

impl Mode for Tunnel {
    fn render(&mut self, c: &mut Ctx) {
        if self.p.d.is_empty() {
            return;
        }
        let bands = c.a.bands(24);
        let a = &*c.a;
        self.travel += c.dt * (0.3 + a.energy * 2.4 + a.pulse * 0.9);
        self.spin += c.dt * (0.02 + a.mid * 0.07);
        if a.beat {
            self.rings.push(self.travel + 6.0);
        }
        let tr = self.travel;
        self.rings.retain(|&v| v - tr > 0.04);
        let (tw, sp, bass) = ((c.t * 0.11).sin() * 0.05, self.spin, a.bass);
        let d = &mut self.p.d;
        for (i, px) in d.chunks_exact_mut(3).enumerate() {
            let z = self.zt[i];
            let ang = self.at[i] + z * tw + sp;
            let v = z + tr;
            let af = ang - ang.floor();
            let b = bands[((af * 2.0 - 1.0).abs() * 23.99) as usize];
            let ring = (v * TAU).cos();
            let ring = if ring > 0.0 { ring.powi(12) } else { 0.0 };
            let seg = (af * TAU * 8.0).cos();
            let seg = if seg > 0.0 { seg.powi(30) } else { 0.0 };
            let flash: f32 = self
                .rings
                .iter()
                .map(|&r| (v - r).abs())
                .filter(|&dz| dz < 0.1)
                .map(|dz| (1.0 - dz / 0.1) * 1.4)
                .sum();
            let k = (0.07 + 0.4 * b + ring * (0.18 + 0.8 * b) + seg * 0.22 + flash) * self.fog[i];
            let col = c.palc(af * 2.0 + z * 0.03 - tr * 0.015);
            px[0] = red(col) * k;
            px[1] = green(col) * k;
            px[2] = blue(col) * k;
        }
        let (w, h) = (self.p.w as f32, self.p.h as f32);
        self.p.glow(w / 2.0, h / 2.0, w.min(h) * (0.1 + bass * 0.12), c.pal(1.0), 0.15 + bass * 0.45);
        c.blit(&self.p, 0, 0);
    }
}
