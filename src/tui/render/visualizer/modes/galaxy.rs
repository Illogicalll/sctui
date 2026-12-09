//! Spiral Galaxy: a tilted two-armed galaxy turning slowly, with dark dust lanes along
//! its arms and a glowing core. The spectrum runs outward along the arms: bass lights
//! the centre, treble the rim.
//! bands → brightness from core (bass) to rim (treble) · mids → rotation · bass → core glow · drop → supernova

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, TAU, mix};

use std::f32::consts::PI;

struct Star {
    r: f32,
    th: f32,
    b: f32,
    knot: bool,
}

pub struct Galaxy {
    p: Pix,
    stars: Vec<Star>,
    /// (r, th) of each dust mote.
    dust: Vec<(f32, f32)>,
    /// Background stars: x, y, brightness.
    bg: Vec<(f32, f32, f32)>,
    rot: f32,
    /// Index of the star going supernova and its remaining life (1 → 0).
    nova: Option<(usize, f32)>,
}

impl Galaxy {
    pub fn new(c: &mut Ctx) -> Self {
        let p = c.pix();
        let n = ((p.w * p.h) as f32 * 0.3).clamp(200.0, 4500.0) as usize;
        // Log-spiral arm angle at radius r, scattered by g (a gaussian draw) × sp.
        let arm = |r: f32, g: f32, sp: f32| (r + 0.06).ln() * 2.3 + g * sp;
        let side = |i: usize| (i & 1) as f32 * PI;
        let mut stars = Vec::with_capacity(n);
        for i in 0..n {
            let knot = c.rnd() < 0.025;
            let r = if knot { c.range(0.25, 0.85) } else { 0.05 + 0.95 * c.rnd().powf(1.15) };
            let bulge = !knot && r < 0.24 && c.rnd() < 0.85;
            let th = if bulge {
                c.rnd() * TAU
            } else {
                side(i) + arm(r, c.rng.gauss(), if knot { 0.08 } else { 0.28 } * (0.3 + r))
            };
            let b = c.range(0.4, 1.0) * if knot { 2.2 } else if bulge { 0.6 } else { 1.0 };
            stars.push(Star { r, th, b, knot });
        }
        let dust = (0..n.div_ceil(4))
            .map(|i| {
                let r = c.range(0.15, 0.9);
                (r, side(i) + arm(r, c.rng.gauss(), 0.05) - 0.3)
            })
            .collect();
        let (w, h) = (p.w as f32, p.h as f32);
        let bg = (0..(p.w * p.h).div_ceil(120)).map(|_| (c.rnd() * w, c.rnd() * h, c.rnd())).collect();
        Galaxy { p, stars, dust, bg, rot: 0.0, nova: None }
    }
}

impl Mode for Galaxy {
    fn render(&mut self, c: &mut Ctx) {
        let p = &mut self.p;
        p.clear();
        let (wu, hu) = (p.w, p.h);
        if wu < 6 || hu < 6 {
            return;
        }
        let (w, h) = (wu as f32, hu as f32);
        let (cx, cy) = (w / 2.0, h / 2.0);
        let bands = c.a.bands(12);
        let (bass, pulse) = (c.a.bass, c.a.pulse);
        let rr = (w * 0.44).min(h * 0.84);
        let tilt = 0.48;
        let (sp, cp) = 0.32_f32.sin_cos();
        self.rot += c.dt * (0.03 + c.a.mid * 0.22);
        let rot = self.rot;
        let place = |r: f32, th: f32| {
            let (s, co) = (th + rot).sin_cos();
            let (x, y) = (co * r * rr, s * r * rr * tilt);
            (cx + x * cp - y * sp, cy + x * sp + y * cp)
        };
        for &(x, y, b) in &self.bg {
            p.add(x, y, 0xcfd8ff, 0.12 + 0.1 * b);
        }
        let knot_col = mix(c.pal(0.5), 0xffffff, 0.3);
        for st in &self.stars {
            let (x, y) = place(st.r, st.th);
            let e = bands[((st.r * 12.0) as usize).min(11)];
            let col = if st.knot { knot_col } else { c.pal(0.95 - st.r * 0.9) };
            p.plot(x, y, col, st.b * 0.4 * (st.r * 2.2).min(1.0) * (0.55 + 0.9 * e + pulse * 0.2));
        }
        let core = mix(c.pal(0.95), 0xfff0d0, 0.6);
        p.glow(cx, cy, rr * (0.2 + bass * 0.06), core, 0.35 + bass * 0.6);
        p.glow(cx, cy, rr * 0.06, 0xffffff, 0.5 + bass * 0.5);
        for &(r, th) in &self.dust {
            let (x, y) = place(r, th);
            // JS Math.round: halves go up.
            let (x, y) = ((x + 0.5).floor(), (y + 0.5).floor());
            if x < 0.0 || y < 0.0 || x >= w || y >= h {
                continue;
            }
            let i = p.idx(x as usize, y as usize);
            p.d[i] *= 0.45;
            p.d[i + 1] *= 0.42;
            p.d[i + 2] *= 0.5;
        }
        if c.a.drop && self.nova.is_none() {
            self.nova = Some(((c.rnd() * self.stars.len() as f32) as usize % self.stars.len(), 1.0));
        }
        if let Some((i, life)) = self.nova {
            let (x, y) = place(self.stars[i].r, self.stars[i].th);
            p.glow(x, y, 2.0 + 6.0 * life, 0xffffff, 1.4 * life);
            let life = life - c.dt * 0.6;
            self.nova = (life > 0.0).then_some((i, life));
        }
        c.blit(&self.p, 0, 0);
    }
}
