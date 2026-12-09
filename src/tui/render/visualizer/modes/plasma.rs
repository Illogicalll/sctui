//! Plasma Bloom: slow liquid colour, interlocking waves of light separated by dark
//! contours, the palette cycling through them. Bass bends the whole field like heat haze.
//! The lab's treble glitter is left out: on screen it read as stray grey specks.
//! bass → warp of the field · energy → flow speed, palette cycling and brightness · beat → surge

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, blue, green, hash, red};

pub struct Plasma {
    p: Pix,
    ph: f32,
    cyc: f32,
    /// Per column: the vertical heat-haze offset, before scaling by the warp.
    haze: Vec<f32>,
}

impl Plasma {
    pub fn new(c: &mut Ctx) -> Self {
        let p = c.pix();
        let haze = vec![0.0; p.w];
        Plasma { p, ph: c.rnd() * 10.0, cyc: c.rnd(), haze }
    }
}

impl Mode for Plasma {
    fn render(&mut self, c: &mut Ctx) {
        if self.p.d.is_empty() {
            return;
        }
        let (wu, w, h) = (self.p.w, self.p.w as f32, self.p.h as f32);
        let a = &*c.a;
        self.ph += c.dt * (0.35 + a.energy * 1.3 + a.pulse * 0.8);
        self.cyc += c.dt * (0.02 + a.energy * 0.12);
        let (ph, cyc) = (self.ph, self.cyc);
        let warp = 1.5 + a.bass * 12.0;
        let sc = 1.0 / (w.min(h * 1.4) * 0.13).max(6.0);
        let lvl = 0.38 + 0.4 * a.energy + 0.25 * a.pulse;
        let (mx, my) = ((w * 0.5 + (ph * 0.31).sin() * w * 0.25) * sc, (h * 0.5 + (ph * 0.23).cos() * h * 0.3) * sc);
        let grain = (ph * 8.0).floor();
        for (x, hz) in self.haze.iter_mut().enumerate() {
            *hz = (x as f32 * 0.06 + ph).sin() * warp * 0.6;
        }
        for (y, row) in self.p.d.chunks_exact_mut(wu * 3).enumerate() {
            let yf = y as f32;
            let wx = (yf * 0.09 + ph * 1.3).sin() * warp;
            for (x, px) in row.chunks_exact_mut(3).enumerate() {
                let xf = x as f32;
                let (xx, yy) = ((xf + wx) * sc, (yf + self.haze[x]) * sc);
                let v = (xx * 1.7 + ph).sin()
                    + (yy * 2.1 - ph * 0.8).sin()
                    + ((xx + yy) * 1.2 + ph * 0.6).sin()
                    + ((xx - mx).hypot(yy - my) * 2.3 - ph * 1.4).sin();
                let band = 0.5 + 0.5 * (v * 2.3).sin();
                let k = (0.06 + 0.94 * band * band * band) * lvl * (0.93 + 0.14 * hash(xf, yf + grain));
                let col = c.palc(v * 0.1 + cyc);
                px[0] = red(col) * k;
                px[1] = green(col) * k;
                px[2] = blue(col) * k;
            }
        }
        c.blit(&self.p, 0, 0);
    }
}
