//! Visualiser palettes: the curated ones, the theme gradient, and colours taken
//! from the playing track's cover art. Each resolves to two 256-entry lookups.

use image::DynamicImage;

use super::gfx::{blue, green, hsv, mix, red, scale};
use crate::config::VisPalette;

pub const EMBER: &[u32] = &[0xff2d00, 0xff8a00, 0xffd35c];
pub const AURORA: &[u32] = &[0x16ffa0, 0x18c8ff, 0x8b5cff];
pub const VAPOR: &[u32] = &[0xff4fd8, 0x8a5cff, 0x22e4ff];
pub const OCEAN: &[u32] = &[0x0b5cff, 0x00b4ff, 0x9af0ff];
pub const DUSK: &[u32] = &[0x6a4cff, 0xff5f8f, 0xffc45c];
pub const PHOSPHOR: &[u32] = &[0x1aff6a, 0xc2ff9e];
pub const MONO: &[u32] = &[0x8a93a3, 0xffffff];

/// The colour stops for `choice`, given the mode's own default and the cover's colours.
pub fn stops(choice: VisPalette, mode_default: &'static [u32], cover: Option<[u32; 3]>) -> Vec<u32> {
    let theme = || {
        let [(r0, g0, b0), (r1, g1, b1)] = crate::theme::current().gradient;
        vec![(r0 as u32) << 16 | (g0 as u32) << 8 | b0 as u32, (r1 as u32) << 16 | (g1 as u32) << 8 | b1 as u32]
    };
    match choice {
        VisPalette::Auto => mode_default.to_vec(),
        VisPalette::Theme => theme(),
        VisPalette::Cover => cover.map(|c| c.to_vec()).unwrap_or_else(theme),
        VisPalette::Ember => EMBER.to_vec(),
        VisPalette::Aurora => AURORA.to_vec(),
        VisPalette::Vapor => VAPOR.to_vec(),
        VisPalette::Ocean => OCEAN.to_vec(),
        VisPalette::Dusk => DUSK.to_vec(),
        VisPalette::Phosphor => PHOSPHOR.to_vec(),
        VisPalette::Mono => MONO.to_vec(),
    }
}

fn lut(stops: &[u32]) -> [u32; 256] {
    std::array::from_fn(|i| {
        if stops.len() == 1 {
            return stops[0];
        }
        let u = i as f32 / 255.0 * (stops.len() - 1) as f32;
        let k = (u as usize).min(stops.len() - 2);
        mix(stops[k], stops[k + 1], u - k as f32)
    })
}

pub struct Palette {
    pub stops: Vec<u32>,
    /// Along the stops.
    pub lut: [u32; 256],
}

impl Palette {
    pub fn new(stops: Vec<u32>) -> Self {
        Palette { lut: lut(&stops), stops }
    }
}

/// Three colours from cover art, darkest first, bright enough to glow; `None` for
/// art with no colour to speak of (greyscale, near black).
pub fn cover_colours(image: &DynamicImage) -> Option<[u32; 3]> {
    const BUCKETS: usize = 12;
    let small = image.thumbnail(32, 32).to_rgb8();
    // Per hue bucket: weight, and weighted RGB sums.
    let mut acc = [(0.0_f32, [0.0_f32; 3]); BUCKETS];
    for p in small.pixels() {
        let [r, g, b] = p.0.map(|v| v as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let (s, v) = (if max > 0.0 { (max - min) / max } else { 0.0 }, max);
        if s < 0.2 || v < 0.15 {
            continue;
        }
        let h = if max == min {
            0.0
        } else if max == r {
            ((g - b) / (max - min)).rem_euclid(6.0) / 6.0
        } else if max == g {
            ((b - r) / (max - min) + 2.0) / 6.0
        } else {
            ((r - g) / (max - min) + 4.0) / 6.0
        };
        let bucket = &mut acc[((h * BUCKETS as f32) as usize).min(BUCKETS - 1)];
        let w = s * v;
        bucket.0 += w;
        bucket.1[0] += r * w;
        bucket.1[1] += g * w;
        bucket.1[2] += b * w;
    }
    let total: f32 = acc.iter().map(|b| b.0).sum();
    if total < 2.0 {
        return None;
    }
    let mut order: Vec<usize> = (0..BUCKETS).filter(|&i| acc[i].0 > total * 0.04).collect();
    order.sort_by(|a, b| acc[*b].0.total_cmp(&acc[*a].0));
    // A colour per bucket, lifted so it reads as light on a dark terminal.
    let colour = |i: usize| {
        let (w, s) = acc[i];
        let c = [s[0] / w, s[1] / w, s[2] / w];
        let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let h = super::gfx::rgb(c[0] * 255.0, c[1] * 255.0, c[2] * 255.0);
        let (sat, val) = ((max - min) / max.max(1e-6), max);
        let lift = |c: u32, v: f32| {
            let k = v / val.max(1e-6);
            let c = scale(c, k.min(4.0));
            // Keep some saturation: wash toward the hue, not toward grey.
            if sat < 0.45 { mix(c, hsv(hue(c), 0.6, v), 0.5) } else { c }
        };
        lift(h, val.max(0.75))
    };
    let mut cols: Vec<u32> = order.iter().take(3).map(|&i| colour(i)).collect();
    // One or two hues: fill in with darker and lighter shades of the strongest.
    while cols.len() < 3 {
        let base = cols[0];
        cols.push(if cols.len() == 1 { scale(base, 0.55) } else { mix(base, 0xffffff, 0.55) });
    }
    cols.sort_by(|a, b| luma(*a).total_cmp(&luma(*b)));
    Some([cols[0], cols[1], cols[2]])
}

fn luma(c: u32) -> f32 {
    0.2126 * red(c) + 0.7152 * green(c) + 0.0722 * blue(c)
}

fn hue(c: u32) -> f32 {
    let (r, g, b) = (red(c), green(c), blue(c));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max == min {
        0.0
    } else if max == r {
        ((g - b) / (max - min)).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / (max - min) + 2.0) / 6.0
    } else {
        ((r - g) / (max - min) + 4.0) / 6.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn luts_run_from_first_to_last_stop() {
        let p = Palette::new(EMBER.to_vec());
        assert_eq!((p.lut[0], p.lut[255]), (EMBER[0], EMBER[2]));
        assert_eq!(Palette::new(vec![0x123456]).lut[200], 0x123456);
    }

    #[test]
    fn cover_colours_follow_the_art() {
        // Half deep red, half blue: two hues, lifted to glow, darkest first.
        let img = RgbImage::from_fn(40, 40, |x, _| if x < 20 { Rgb([140, 10, 10]) } else { Rgb([20, 40, 160]) });
        let cols = cover_colours(&DynamicImage::ImageRgb8(img)).expect("colourful art");
        assert!(cols.iter().any(|&c| red(c) > 150.0 && blue(c) < 80.0), "{cols:x?}");
        assert!(cols.iter().any(|&c| blue(c) > 150.0), "{cols:x?}");
        assert!(luma(cols[0]) <= luma(cols[1]) && luma(cols[1]) <= luma(cols[2]));
        let grey = RgbImage::from_pixel(40, 40, Rgb([120, 120, 120]));
        assert_eq!(cover_colours(&DynamicImage::ImageRgb8(grey)), None);
    }
}
