//! The pixel modes. Each is a struct built once for an area size (again after a
//! resize) and asked to draw once per frame through a [`Ctx`].

use super::analysis::Analysis;
use super::gfx::{Pix, Rng, clamp01};
use super::palette::{self, Palette};
use crate::tui::logic::state::VisualizerMode;

mod city;
mod echo;
mod flowfield;
mod galaxy;
mod ink;
mod kaleido;
mod nebula;
mod plasma;
mod prism;
mod reaction;
mod silk;
mod supernova;
mod tunnel;

pub trait Mode: Send {
    fn render(&mut self, c: &mut Ctx);
}

/// What a mode gets each frame (and once when it is built).
pub struct Ctx<'a> {
    /// Size in cells. Pixel buffers from [`Ctx::pix`] are `w` × `2h`.
    pub w: usize,
    pub h: usize,
    /// Seconds since this mode started, and since the last frame (at most 0.05).
    pub t: f32,
    pub dt: f32,
    pub a: &'a mut Analysis,
    pub palette: &'a Palette,
    pub rng: &'a mut Rng,
    /// What is on screen: cleared before each frame, filled by [`Ctx::blit`].
    pub out: &'a mut Pix,
}

impl Ctx<'_> {
    /// Palette colour at `t` (clamped to 0..1).
    pub fn pal(&self, t: f32) -> u32 {
        self.palette.lut[(clamp01(t) * 255.0) as usize]
    }
    /// Palette colour at `t`, ping-ponging so any `t` is valid (for cycling hues).
    pub fn palc(&self, t: f32) -> u32 {
        let t = t.rem_euclid(1.0);
        self.palette.lut[(if t < 0.5 { t * 2.0 } else { 2.0 - t * 2.0 } * 255.0).min(255.0) as usize]
    }
    /// A pixel buffer the size of the area.
    pub fn pix(&self) -> Pix {
        Pix::new(self.w, self.h * 2)
    }
    /// 0..1.
    pub fn rnd(&mut self) -> f32 {
        self.rng.f()
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        self.rng.range(a, b)
    }
    /// Put `p` on screen with its top-left at cell (`ox`, `oy`). Cells where either pixel
    /// is lit replace what is there; unlit cells leave it.
    pub fn blit(&mut self, p: &Pix, ox: i32, oy: i32) {
        let out = &mut *self.out;
        let lit = |d: &[f32], i: usize| d[i] >= 4.0 || d[i + 1] >= 4.0 || d[i + 2] >= 4.0;
        for y in 0..p.h / 2 {
            let ty = y as i32 + oy;
            if ty < 0 || ty as usize * 2 + 1 >= out.h {
                continue;
            }
            for x in 0..p.w {
                let tx = x as i32 + ox;
                if tx < 0 || tx as usize >= out.w {
                    continue;
                }
                let (i1, i2) = (p.idx(x, 2 * y), p.idx(x, 2 * y + 1));
                if !lit(&p.d, i1) && !lit(&p.d, i2) {
                    continue;
                }
                let (o1, o2) = (out.idx(tx as usize, ty as usize * 2), out.idx(tx as usize, ty as usize * 2 + 1));
                out.d[o1..o1 + 3].copy_from_slice(&p.d[i1..i1 + 3]);
                out.d[o2..o2 + 3].copy_from_slice(&p.d[i2..i2 + 3]);
            }
        }
    }
}

/// Feedback: `dst(x, y) = src(f(x, y)) × decay`, sampled bilinearly (black outside).
pub fn warp(dst: &mut Pix, src: &Pix, f: impl Fn(usize, usize) -> (f32, f32), decay: f32) {
    for y in 0..dst.h {
        for x in 0..dst.w {
            let (sx, sy) = f(x, y);
            let s = src.sample(sx, sy);
            let i = (y * dst.w + x) * 3;
            dst.d[i] = s[0] * decay;
            dst.d[i + 1] = s[1] * decay;
            dst.d[i + 2] = s[2] * decay;
        }
    }
}

/// A fresh instance of `mode` for the area in `c`; `None` for the modes that are not
/// pixel modes (now playing, lyrics).
pub fn spawn(mode: VisualizerMode, c: &mut Ctx) -> Option<Box<dyn Mode>> {
    use VisualizerMode as V;
    Some(match mode {
        V::Nebula => Box::new(nebula::Nebula::new(c)),
        V::Wormhole => Box::new(tunnel::Tunnel::new(c)),
        V::Plasma => Box::new(plasma::Plasma::new(c)),
        V::Kaleidoscope => Box::new(kaleido::Kaleido::new(c)),
        V::Reaction => Box::new(reaction::Reaction::new(c)),
        V::Echo => Box::new(echo::Echo::new(c)),
        V::Prism => Box::new(prism::Prism::new(c)),
        V::Supernova => Box::new(supernova::Supernova::new(c)),
        V::Ink => Box::new(ink::Ink::new(c)),
        V::Silk => Box::new(silk::Silk::new(c)),
        V::RainyCity => Box::new(city::City::new(c)),
        V::Galaxy => Box::new(galaxy::Galaxy::new(c)),
        V::FlowField => Box::new(flowfield::FlowField::new(c)),
        V::NowPlaying | V::Lyrics => return None,
    })
}

/// The palette a mode uses when the setting is `auto`.
pub fn default_palette(mode: VisualizerMode) -> &'static [u32] {
    use VisualizerMode as V;
    match mode {
        V::Nebula | V::Plasma | V::Ink | V::RainyCity => palette::VAPOR,
        V::Wormhole | V::Reaction => palette::OCEAN,
        V::Kaleidoscope | V::Echo | V::Silk | V::FlowField => palette::AURORA,
        V::Prism | V::Galaxy => palette::DUSK,
        V::Supernova => palette::EMBER,
        V::NowPlaying | V::Lyrics => palette::AURORA,
    }
}
