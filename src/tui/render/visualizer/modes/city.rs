//! Rainy City: a city skyline at night in the rain. Each tower is a spectrum bar: its
//! windows light floor by floor with its band. Rain thickens with the music, lightning
//! splits the sky on the biggest hits, and the wet street mirrors everything.
//! spectrum → lit floors per tower · energy → rain density · drops and heavy beats → lightning · treble → sky haze

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, blue, green, hash, mix, red, rgb};

// Buildings and the street are solid night blue rather than black: on a see-through
// terminal black is not drawn at all, and the wallpaper would show through them.
const NEAR: [f32; 3] = [14.0, 16.0, 58.0];
const FAR: [f32; 3] = [30.0, 32.0, 68.0];
const STREET: [f32; 3] = [12.0, 14.0, 56.0];

struct Tower {
    x0: i32,
    x1: i32,
    h: f32,
    /// Which of 24 bands lights it (near towers only).
    band: usize,
    seed: f32,
}

struct Raindrop {
    x: f32,
    y: f32,
    /// Depth 0..1: nearer drops are faster, longer and brighter.
    z: f32,
    /// Where on the street it lands.
    sy: f32,
}

pub struct City {
    p: Pix,
    /// The street line (pixel row).
    ys: usize,
    near: Vec<Tower>,
    far: Vec<Tower>,
    /// Index in `near` of the tallest tower, which carries the antenna.
    tall: usize,
    drops: Vec<Raindrop>,
    flash: f32,
    bolt: Vec<(f32, f32)>,
}

impl City {
    pub fn new(c: &mut Ctx) -> Self {
        let p = c.pix();
        let (w, h) = (p.w as i32, p.h as f32);
        let ys = (h * 0.78).round();
        let (mut near, mut far) = (Vec::new(), Vec::new());
        let mut x = -1;
        while x < w {
            let tw = 3 + (c.rnd() * 6.0) as i32;
            let (th, seed) = (ys * c.range(0.35, 0.77), c.rnd() * 99.0);
            far.push(Tower { x0: x, x1: x + tw, h: th, band: 0, seed });
            x += tw + (c.rnd() * 2.0) as i32;
        }
        x = -2;
        while x < w {
            let tw = 5 + (c.rnd() * 8.0) as i32;
            let th = ys * c.range(0.22, 0.70);
            let band = ((x as f32 + tw as f32 / 2.0) / w as f32 * 24.0).floor().clamp(0.0, 23.0) as usize;
            near.push(Tower { x0: x, x1: x + tw, h: th, band, seed: c.rnd() * 99.0 });
            x += tw + (c.rnd() * 3.0) as i32;
        }
        let tall = near.iter().enumerate().fold(0, |a, (i, b)| if b.h > near[a].h { i } else { a });
        let drops = (0..900)
            .map(|_| Raindrop {
                x: c.rnd() * w as f32 * 1.3,
                y: c.rnd() * h,
                z: c.rnd(),
                sy: ys + c.rnd() * (h - ys),
            })
            .collect();
        City { p, ys: ys as usize, near, far, tall, drops, flash: 0.0, bolt: Vec::new() }
    }
}

impl Mode for City {
    fn render(&mut self, c: &mut Ctx) {
        let (w, h) = (self.p.w, self.p.h);
        if w < 6 || h < 6 {
            return;
        }
        let (wf, hf) = (w as f32, h as f32);
        let (t, k, ys) = (c.t, c.dt * 60.0, self.ys);
        let ysf = ys as f32;
        let (bass, treble, energy) = (c.a.bass, c.a.treble, c.a.energy);
        if (c.a.drop || (c.a.beat && bass > 0.5 && c.rnd() < 0.12)) && self.flash < 0.15 {
            self.bolt.clear();
            let (mut x, mut y) = (wf * c.range(0.15, 0.85), 0.0);
            while y < ysf * c.range(0.45, 0.75) {
                self.bolt.push((x, y));
                y += c.range(1.0, 3.5);
                x += (c.rnd() - 0.5) * 3.5;
            }
            self.flash = 1.0;
        }
        self.flash *= 0.82_f32.powf(k);
        let (fl, glow) = (self.flash, c.pal(0.45));
        let p = &mut self.p;

        // sky: a haze rising toward the street, white on a flash
        for (y, row) in p.d.chunks_exact_mut(w * 3).take(ys).enumerate() {
            let u = y as f32 / ysf;
            let (g, f) = (u * u * (0.35 + treble * 0.25), fl * (0.7 - 0.4 * u));
            let col = [
                3.0 + red(glow) * g + 170.0 * f,
                3.0 + green(glow) * g * 0.8 + 180.0 * f,
                9.0 + blue(glow) * g + 220.0 * f,
            ];
            for px in row.chunks_exact_mut(3) {
                px.copy_from_slice(&col);
            }
        }
        if fl > 0.2 {
            for s in self.bolt.windows(2) {
                p.line(s[0].0, s[0].1, s[1].0, s[1].1, 0xeef2ff, fl * 1.6);
            }
        }

        // far towers: hazy silhouettes with a few warm windows
        for b in &self.far {
            let top = (ysf - b.h).floor().max(0.0) as usize;
            for x in b.x0.max(0)..b.x1.min(w as i32) {
                for y in top..ys {
                    let i = (y * w + x as usize) * 3;
                    for (ch, far) in FAR.iter().enumerate() {
                        p.d[i + ch] = far + p.d[i + ch] * 0.3;
                    }
                    if (x - b.x0) % 2 == 1 && (ys - y) % 3 == 0 && hash(x as f32 + b.seed, y as f32) < 0.1 {
                        p.d[i] += 70.0;
                        p.d[i + 1] += 50.0;
                        p.d[i + 2] += 30.0;
                    }
                }
            }
        }

        // near towers: windows fill floor by floor with the tower's band
        let bands = c.a.bands(24);
        let warm = rgb(255.0, 196.0, 130.0);
        for b in &self.near {
            let top = (ysf - b.h).floor().max(0.0) as usize;
            let lvl = bands[b.band] * 1.15;
            for x in b.x0.max(0)..b.x1.min(w as i32) {
                for y in top..ys {
                    let i = (y * w + x as usize) * 3;
                    p.d[i..i + 3].copy_from_slice(&NEAR);
                }
            }
            for wx in (b.x0 + 1..b.x1 - 1).step_by(2).filter(|&x| x >= 0 && x < w as i32) {
                let mut wy = ys as i32 - 2;
                while wy > top as i32 + 1 {
                    let rf = (ys as i32 - wy) as f32 / b.h;
                    let hh = hash(wx as f32 + b.seed, wy as f32);
                    let lit = if rf < lvl {
                        Some((mix(c.pal(0.15 + hh * 0.7), 0xffffff, 0.25), 0.55 + 0.45 * (1.0 - rf / (lvl + 0.01))))
                    } else {
                        (hh < 0.14).then_some((warm, 0.28))
                    };
                    if let Some((col, e)) = lit {
                        p.set_rgb(wx as f32, wy as f32, red(col) * e, green(col) * e, blue(col) * e);
                    }
                    wy -= 3;
                }
            }
        }
        let tb = &self.near[self.tall];
        let (ax, ay) = ((tb.x0 + tb.x1).div_euclid(2) as f32, (ysf - tb.h).floor());
        for j in 1..=4 {
            p.set_rgb(ax, ay - j as f32, NEAR[0], NEAR[1], NEAR[2]);
        }
        if (t * 3.0).sin() > 0.6 {
            p.glow(ax, ay - 4.0, 1.6, 0xff3030, 1.0);
        }

        // wet street: stretched, rippling reflection
        for y in ys..h {
            let e = (y - ys) as f32;
            let sy = ysf - 1.0 - e * 1.8;
            let fade = 0.34 * (1.0 - 0.6 * e / (hf - ysf).max(1.0));
            for x in 0..w {
                let i = (y * w + x) * 3;
                let o = if sy < 0.0 {
                    [0.0; 3]
                } else {
                    let xf = x as f32;
                    p.sample(xf + (y as f32 * 1.4 + t * 5.0 + xf * 0.06).sin() * (0.5 + e * 0.12), sy)
                };
                p.d[i] = STREET[0] + o[0] * fade;
                p.d[i + 1] = STREET[1] + o[1] * fade;
                p.d[i + 2] = STREET[2] + o[2] * fade;
            }
        }

        // rain
        let n = self.drops.len().min((50.0 + energy * 480.0).round() as usize);
        let (wind, rc) = (0.22, mix(0xa8b8d8, c.pal(0.8), 0.25));
        for r in &mut self.drops[..n] {
            let v = hf * (1.1 + r.z * 1.2);
            let len = 1.0 + r.z * 3.0;
            r.y += v * c.dt;
            r.x -= wind * v * c.dt;
            if r.y > r.sy {
                if r.z > 0.5 {
                    p.add(r.x, r.sy, rc, 0.35);
                    p.add(r.x - 1.0, r.sy - 1.0, rc, 0.15);
                    p.add(r.x + 1.0, r.sy - 1.0, rc, 0.15);
                }
                r.y = -c.rnd() * 8.0;
                r.x = c.rnd() * wf * 1.3;
            }
            p.line(r.x, r.y, r.x + wind * len, r.y - len, rc, 0.035 + r.z * 0.11);
        }
        c.blit(&self.p, 0, 0);
    }
}
