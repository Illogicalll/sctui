//! Flow Field: thousands of particles stream along invisible currents, leaving soft
//! trails like silk or smoke. Each particle belongs to a frequency band and glows when
//! its band is loud; the currents slowly re-form.
//! energy → speed · band per particle → brightness · mids → how fast the currents change · beat → surge · drop → new currents

use super::{Ctx, Mode};
use crate::tui::render::visualizer::gfx::{Pix, noise};

struct Part {
    x: f32,
    y: f32,
    b: usize,
    life: f32,
}

pub struct FlowField {
    p: Pix,
    parts: Vec<Part>,
    z: f32,
}

impl FlowField {
    pub fn new(c: &mut Ctx) -> Self {
        let p = c.pix();
        let n = ((p.w * p.h) as f32 * 0.09).clamp(80.0, 1600.0) as usize;
        let (w, h) = (p.w as f32, p.h as f32);
        let parts = (0..n).map(|i| Part { x: c.rnd() * w, y: c.rnd() * h, b: i % 8, life: c.range(1.0, 6.0) }).collect();
        FlowField { p, parts, z: c.rnd() * 10.0 }
    }
}

impl Mode for FlowField {
    fn render(&mut self, c: &mut Ctx) {
        let p = &mut self.p;
        if p.w < 4 || p.h < 4 {
            return;
        }
        let (w, h, dt) = (p.w as f32, p.h as f32, c.dt);
        p.fade(0.9_f32.powf(dt * 60.0));
        let bands = c.a.bands(8);
        self.z += dt * (0.015 + c.a.mid * 0.06) + if c.a.drop { 3.0 } else { 0.0 };
        let (speed, sc, z) = (5.0 + c.a.energy * 36.0 + c.a.pulse * 18.0, 0.022, self.z);
        for q in &mut self.parts {
            let (x, y) = (q.x * sc, q.y * sc);
            // The curl of the noise: particles follow its contour lines.
            let vx = noise(x, y + 0.05, z) - noise(x, y - 0.05, z);
            let vy = noise(x - 0.05, y, z) - noise(x + 0.05, y, z);
            let l = vx.hypot(vy);
            let l = if l == 0.0 { 1.0 } else { l };
            let e = bands[q.b];
            let v = speed * (0.5 + 0.9 * e) * dt;
            let (nx, ny) = (q.x + vx / l * v, q.y + vy / l * v);
            p.line(q.x, q.y, nx, ny, c.pal(q.b as f32 / 7.0), 0.04 + e * 0.14);
            (q.x, q.y) = (nx, ny);
            q.life -= dt;
            if q.life < 0.0 || nx < 0.0 || ny < 0.0 || nx >= w || ny >= h {
                (q.x, q.y, q.life) = (c.rnd() * w, c.rnd() * h, c.range(2.0, 6.0));
            }
        }
        c.blit(&self.p, 0, 0);
    }
}
