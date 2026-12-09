//! What every visualiser mode draws with: packed colours, gradient noise and a
//! half-block pixel buffer. A `Pix` is `w` cells across and `h` = 2 × rows down;
//! each cell shows two pixels as `▀` (top in the foreground, bottom in the
//! background). Channels are additive floats on a 0..255 scale, black meaning
//! "unlit": unlit pixels leave the terminal background showing.

pub const TAU: f32 = std::f32::consts::TAU;

// ---------------------------------------------------------------- colour (0xRRGGBB)

#[inline]
fn c8(v: f32) -> u32 {
    v.clamp(0.0, 255.0) as u32
}
#[inline]
pub fn rgb(r: f32, g: f32, b: f32) -> u32 {
    (c8(r) << 16) | (c8(g) << 8) | c8(b)
}
#[inline]
pub fn red(c: u32) -> f32 {
    ((c >> 16) & 255) as f32
}
#[inline]
pub fn green(c: u32) -> f32 {
    ((c >> 8) & 255) as f32
}
#[inline]
pub fn blue(c: u32) -> f32 {
    (c & 255) as f32
}
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    rgb(
        red(a) + (red(b) - red(a)) * t,
        green(a) + (green(b) - green(a)) * t,
        blue(a) + (blue(b) - blue(a)) * t,
    )
}
pub fn scale(c: u32, k: f32) -> u32 {
    rgb(red(c) * k, green(c) * k, blue(c) * k)
}
/// h wraps; s and v are 0..1.
pub fn hsv(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = (h as usize).min(5);
    let f = h - i as f32;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = [(v, t, p), (q, v, p), (p, v, t), (p, q, v), (t, p, v), (v, p, q)][i];
    rgb(r * 255.0, g * 255.0, b * 255.0)
}
#[inline]
pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
/// Smoothstep of `v` between `a` and `b`.
#[inline]
pub fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = clamp01((v - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}
/// `1 - (1 - k)^(dt·60)`: a per-frame-at-60-fps blend factor made frame-rate independent.
#[inline]
pub fn per_frame(k: f32, dt: f32) -> f32 {
    1.0 - (1.0 - k).powf(dt * 60.0)
}

// ---------------------------------------------------------------- noise (improved Perlin)

static PERM: std::sync::LazyLock<[u8; 512]> = std::sync::LazyLock::new(|| {
    // The lab's shuffle (Park–Miller, seed 1337), so modes look the same as there.
    let mut p: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut s: u64 = 1337;
    for i in (1..256).rev() {
        s = (s * 16807) % 2_147_483_647;
        p.swap(i, (s % (i as u64 + 1)) as usize);
    }
    std::array::from_fn(|i| p[i & 255])
});

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}
#[inline]
fn grad(h: u8, x: f32, y: f32, z: f32) -> f32 {
    let h = h & 15;
    let u = if h < 8 { x } else { y };
    let v = if h < 4 {
        y
    } else if h == 12 || h == 14 {
        x
    } else {
        z
    };
    (if h & 1 != 0 { -u } else { u }) + (if h & 2 != 0 { -v } else { v })
}

/// 3D gradient noise, about -1..1.
pub fn noise(x: f32, y: f32, z: f32) -> f32 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (xi, yi, zi) = ((fx as i32 & 255) as usize, (fy as i32 & 255) as usize, (fz as i32 & 255) as usize);
    let (x, y, z) = (x - fx, y - fy, z - fz);
    let (u, v, w) = (fade(x), fade(y), fade(z));
    let p = &*PERM;
    let a = p[xi] as usize + yi;
    let (aa, ab) = (p[a] as usize + zi, p[a + 1] as usize + zi);
    let b = p[xi + 1] as usize + yi;
    let (ba, bb) = (p[b] as usize + zi, p[b + 1] as usize + zi);
    lerp(
        lerp(
            lerp(grad(p[aa], x, y, z), grad(p[ba], x - 1.0, y, z), u),
            lerp(grad(p[ab], x, y - 1.0, z), grad(p[bb], x - 1.0, y - 1.0, z), u),
            v,
        ),
        lerp(
            lerp(grad(p[aa + 1], x, y, z - 1.0), grad(p[ba + 1], x - 1.0, y, z - 1.0), u),
            lerp(grad(p[ab + 1], x, y - 1.0, z - 1.0), grad(p[bb + 1], x - 1.0, y - 1.0, z - 1.0), u),
            v,
        ),
        w,
    )
}

/// A stable pseudo-random 0..1 for a point.
pub fn hash(x: f32, y: f32) -> f32 {
    let s = ((x as f64) * 12.9898 + (y as f64) * 78.233).sin() * 43758.5453;
    (s - s.floor()) as f32
}

/// Small fast generator for per-frame randomness (xorshift64*).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    /// 0..1.
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32) / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + self.f() * (b - a)
    }
    /// About normal, sd 1.
    pub fn gauss(&mut self) -> f32 {
        (self.f() + self.f() + self.f() + self.f() - 2.0) * 1.73
    }
}

// ---------------------------------------------------------------- pixels

#[derive(Clone)]
pub struct Pix {
    pub w: usize,
    pub h: usize,
    /// RGB triples, row-major.
    pub d: Vec<f32>,
}

impl Pix {
    pub fn new(w: usize, h: usize) -> Self {
        Pix { w, h, d: vec![0.0; w * h * 3] }
    }
    pub fn clear(&mut self) -> &mut Self {
        self.d.fill(0.0);
        self
    }
    pub fn fade(&mut self, k: f32) -> &mut Self {
        self.d.iter_mut().for_each(|v| *v *= k);
        self
    }
    pub fn copy_from(&mut self, p: &Pix) -> &mut Self {
        self.d.copy_from_slice(&p.d);
        self
    }
    /// Index of the red channel of a pixel that is in bounds.
    #[inline]
    pub fn idx(&self, x: usize, y: usize) -> usize {
        (y * self.w + x) * 3
    }
    #[inline]
    fn at(&self, x: f32, y: f32) -> Option<usize> {
        (x >= 0.0 && y >= 0.0 && x < self.w as f32 && y < self.h as f32)
            .then(|| (y as usize * self.w + x as usize) * 3)
    }
    pub fn set_rgb(&mut self, x: f32, y: f32, r: f32, g: f32, b: f32) {
        if let Some(i) = self.at(x, y) {
            self.d[i] = r;
            self.d[i + 1] = g;
            self.d[i + 2] = b;
        }
    }
    #[inline]
    pub fn add_rgb(&mut self, x: f32, y: f32, r: f32, g: f32, b: f32) {
        if let Some(i) = self.at(x, y) {
            self.d[i] += r;
            self.d[i + 1] += g;
            self.d[i + 2] += b;
        }
    }
    pub fn add(&mut self, x: f32, y: f32, col: u32, a: f32) {
        self.add_rgb(x, y, red(col) * a, green(col) * a, blue(col) * a);
    }
    /// Anti-aliased additive splat at a float position.
    pub fn plot(&mut self, x: f32, y: f32, col: u32, a: f32) {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (r, g, b) = (red(col) * a, green(col) * a, blue(col) * a);
        for (dx, dy, k) in [
            (0.0, 0.0, (1.0 - fx) * (1.0 - fy)),
            (1.0, 0.0, fx * (1.0 - fy)),
            (0.0, 1.0, (1.0 - fx) * fy),
            (1.0, 1.0, fx * fy),
        ] {
            self.add_rgb(x0 + dx, y0 + dy, r * k, g * k, b * k);
        }
    }
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, col: u32, a: f32) {
        let n = (x1 - x0).abs().max((y1 - y0).abs()).ceil() as usize + 1;
        for i in 0..n {
            let t = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
            self.plot(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, col, a);
        }
    }
    /// Soft additive disc: a·(1 − d²/r²)².
    pub fn glow(&mut self, cx: f32, cy: f32, r: f32, col: u32, a: f32) {
        if r <= 0.0 {
            return;
        }
        let r2 = r * r;
        let (cr, cg, cb) = (red(col) * a, green(col) * a, blue(col) * a);
        let y0 = (cy - r).floor().max(0.0) as usize;
        let y1 = ((cy + r).ceil()).min(self.h as f32 - 1.0);
        let x0 = (cx - r).floor().max(0.0) as usize;
        let x1 = ((cx + r).ceil()).min(self.w as f32 - 1.0);
        if y1 < 0.0 || x1 < 0.0 {
            return;
        }
        for y in y0..=y1 as usize {
            for x in x0..=x1 as usize {
                let d2 = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)) / r2;
                if d2 >= 1.0 {
                    continue;
                }
                let k = (1.0 - d2) * (1.0 - d2);
                let i = (y * self.w + x) * 3;
                self.d[i] += cr * k;
                self.d[i + 1] += cg * k;
                self.d[i + 2] += cb * k;
            }
        }
    }
    /// Bilinear sample; black outside.
    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> [f32; 3] {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let (w, h) = (self.w as isize, self.h as isize);
        let mut out = [0.0; 3];
        let mut tap = |xx: isize, yy: isize, k: f32| {
            if xx < 0 || yy < 0 || xx >= w || yy >= h || k == 0.0 {
                return;
            }
            let i = (yy * w + xx) as usize * 3;
            out[0] += self.d[i] * k;
            out[1] += self.d[i + 1] * k;
            out[2] += self.d[i + 2] * k;
        };
        tap(x0, y0, (1.0 - fx) * (1.0 - fy));
        tap(x0 + 1, y0, fx * (1.0 - fy));
        tap(x0, y0 + 1, (1.0 - fx) * fy);
        tap(x0 + 1, y0 + 1, fx * fy);
        out
    }
    /// 3×3 box blur in place.
    pub fn blur(&mut self) -> &mut Self {
        let (w, h) = (self.w, self.h);
        let mut t = vec![0.0; self.d.len()];
        let d = &mut self.d;
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    let i = (y * w + x) * 3 + c;
                    let l = if x > 0 { d[i - 3] } else { d[i] };
                    let r = if x + 1 < w { d[i + 3] } else { d[i] };
                    t[i] = (d[i] + l + r) / 3.0;
                }
            }
        }
        let s = w * 3;
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    let i = (y * w + x) * 3 + c;
                    let u = if y > 0 { t[i - s] } else { t[i] };
                    let dn = if y + 1 < h { t[i + s] } else { t[i] };
                    d[i] = (t[i] + u + dn) / 3.0;
                }
            }
        }
        self
    }
}

// ---------------------------------------------------------------- shared effects

/// Distance from the centre and angle of every pixel (row-major), for polar modes.
pub fn polar(w: usize, h: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut r, mut th) = (vec![0.0; w * h], vec![0.0; w * h]);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - w as f32 / 2.0, y as f32 + 0.5 - h as f32 / 2.0);
            r[y * w + x] = dx.hypot(dy);
            th[y * w + x] = dy.atan2(dx);
        }
    }
    (r, th)
}

/// `dst = src + k × blur(blur(src))`: a cheap bloom.
pub fn bloom(dst: &mut Pix, src: &Pix, k: f32) {
    dst.copy_from(src).blur().blur();
    for (o, s) in dst.d.iter_mut().zip(&src.d) {
        *o = s + *o * k;
    }
}

#[inline]
fn max3(d: &[f32], i: usize) -> f32 {
    d[i].max(d[i + 1]).max(d[i + 2])
}

/// `dst = src` with a soft knee on each pixel's brightest channel: linear up to `knee`,
/// then eased toward `cap`, scaling all three channels so hot spots keep their hue.
pub fn tone(dst: &mut Pix, src: &Pix, knee: f32, cap: f32) {
    let room = cap - knee;
    for i in (0..src.d.len()).step_by(3) {
        let m = max3(&src.d, i);
        let f = if m > knee { (knee + room * (1.0 - (-(m - knee) / room).exp())) / m } else { 1.0 };
        dst.d[i] = src.d[i] * f;
        dst.d[i + 1] = src.d[i + 1] * f;
        dst.d[i + 2] = src.d[i + 2] * f;
    }
}

/// [`tone`] in place.
pub fn tame(p: &mut Pix, knee: f32, top: f32) {
    let span = top - knee;
    for i in (0..p.d.len()).step_by(3) {
        let m = max3(&p.d, i);
        if m <= knee {
            continue;
        }
        let k = (knee + span * (1.0 - (-(m - knee) / span).exp())) / m;
        p.d[i] *= k;
        p.d[i + 1] *= k;
        p.d[i + 2] *= k;
    }
}

/// Hue-preserving hard cap: any pixel whose brightest channel exceeds `cap` is scaled down to it.
pub fn expose(p: &mut Pix, cap: f32) {
    for i in (0..p.d.len()).step_by(3) {
        let m = max3(&p.d, i);
        if m > cap {
            let k = cap / m;
            p.d[i] *= k;
            p.d[i + 1] *= k;
            p.d[i + 2] *= k;
        }
    }
}

/// Start of the first rising zero crossing in `w[..span]`, so a drawn waveform holds still.
pub fn trigger(w: &[f32], span: usize) -> usize {
    (1..span.min(w.len())).find(|&i| w[i - 1] < 0.0 && w[i] >= 0.0).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_helpers_round_trip() {
        let c = rgb(300.0, 128.4, -5.0);
        assert_eq!((red(c), green(c), blue(c)), (255.0, 128.0, 0.0));
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x7f7f7f);
        assert_eq!(hsv(0.0, 1.0, 1.0), 0xff0000);
        assert_eq!(hsv(1.0 / 3.0, 1.0, 1.0), 0x00ff00);
    }

    #[test]
    fn noise_is_bounded_and_smooth() {
        for i in 0..500 {
            let (x, y, z) = (i as f32 * 0.37, i as f32 * 0.11, i as f32 * 0.07);
            let n = noise(x, y, z);
            assert!((-1.1..=1.1).contains(&n));
            assert!((noise(x + 0.001, y, z) - n).abs() < 0.02);
        }
        assert_eq!(noise(1.0, 2.0, 3.0), 0.0, "zero on the lattice");
    }

    #[test]
    fn pix_drawing_stays_in_bounds() {
        let mut p = Pix::new(10, 8);
        p.glow(5.0, 4.0, 30.0, 0xffffff, 1.0);
        p.line(-5.0, -5.0, 20.0, 20.0, 0xff0000, 1.0);
        p.plot(9.9, 7.9, 0x00ff00, 1.0);
        p.add(-1.0, 3.0, 0xffffff, 1.0);
        p.blur();
        assert!(p.d.iter().all(|v| v.is_finite()));
        assert!(p.sample(5.0, 4.0)[0] > 0.0);
        assert_eq!(p.sample(-3.0, 4.0), [0.0; 3]);
    }

    #[test]
    fn rng_covers_the_unit_interval() {
        let mut r = Rng::new(42);
        let v: Vec<f32> = (0..10_000).map(|_| r.f()).collect();
        assert!(v.iter().all(|x| (0.0..1.0).contains(x)));
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        assert!((mean - 0.5).abs() < 0.02);
    }
}
