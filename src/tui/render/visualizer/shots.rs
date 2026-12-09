//! Looking at the pixel modes without a terminal. Renders modes over a clip of real
//! music, the way the browser lab's `shoot.mjs` does (analysis from t−10 s, the mode
//! from t−4 s to t), writes `target/vis-shots/<id>.png` and prints the time per frame:
//!
//! ```sh
//! VIS_SHOT=nebula,galaxy cargo test --release vis_shot -- --ignored --nocapture
//! ```
//!
//! `VIS_SHOT` is lab ids or `all`. Optional: `VIS_AUDIO` (a clip from the lab's
//! `export-audio.mjs`, named `t<track>-<from>-<to>-<rate>.f32`; default the synthwave
//! clip), `VIS_T` (seconds into the track, default 30), `VIS_SIZE` (cells, default
//! `170x46`), `VIS_PAL` (a palette name), `VIS_SUFFIX` (added to the file name),
//! `VIS_BG` (an image to stand in for a see-through terminal's wallpaper; default black).

use std::path::PathBuf;
use std::time::Instant;

use super::*;

const IDS: [(&str, VisualizerMode); 13] = [
    ("nebula", VisualizerMode::Nebula),
    ("tunnel", VisualizerMode::Wormhole),
    ("plasma", VisualizerMode::Plasma),
    ("kaleido", VisualizerMode::Kaleidoscope),
    ("reaction", VisualizerMode::Reaction),
    ("echo", VisualizerMode::Echo),
    ("prism", VisualizerMode::Prism),
    ("supernova", VisualizerMode::Supernova),
    ("ink", VisualizerMode::Ink),
    ("silk", VisualizerMode::Silk),
    ("city", VisualizerMode::RainyCity),
    ("galaxy", VisualizerMode::Galaxy),
    ("flowfield", VisualizerMode::FlowField),
];

struct Clip {
    samples: Vec<f32>,
    from: f32,
    rate: f32,
}

impl Clip {
    fn load(path: &PathBuf) -> Clip {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let samples = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let parts: Vec<&str> = name.split('-').collect();
        Clip { samples, from: parts[1].parse().unwrap(), rate: parts[3].parse().unwrap() }
    }

    /// The last `analysis::N` stereo frames before `t` seconds into the track, interleaved.
    fn window(&self, t: f32) -> &[f32] {
        let end = (((t - self.from) * self.rate) as usize * 2).min(self.samples.len());
        &self.samples[end.saturating_sub(analysis::N * 2)..end]
    }
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

#[test]
#[ignore = "writes PNGs; run with VIS_SHOT=…"]
fn vis_shot() {
    let Some(which) = env("VIS_SHOT") else { return };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let audio = env("VIS_AUDIO")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(".superpowers/brainstorm/visualiser-lab/audio/t1-18-32-48000.f32"));
    let clip = Clip::load(&audio);
    let at: f32 = env("VIS_T").map_or(30.0, |v| v.parse().unwrap());
    let (w, h) = env("VIS_SIZE").map_or((170, 46), |v| {
        let (w, h) = v.split_once('x').unwrap();
        (w.parse().unwrap(), h.parse().unwrap())
    });
    let palette = env("VIS_PAL").map_or(VisPalette::Auto, |p| {
        *VisPalette::ALL.iter().find(|v| v.label() == p).unwrap_or_else(|| panic!("no palette {p}"))
    });
    let opts = Opts { playing: true, palette, transition: Transition::Cut };
    let out_dir = root.join("target/vis-shots");
    std::fs::create_dir_all(&out_dir).unwrap();
    let suffix = env("VIS_SUFFIX").unwrap_or_default();

    let picked: Vec<(&str, VisualizerMode)> = if which == "all" {
        IDS.to_vec()
    } else {
        which
            .split(',')
            .map(|id| *IDS.iter().find(|(i, _)| *i == id.trim()).unwrap_or_else(|| panic!("no mode {id}")))
            .collect()
    };
    for (id, mode) in picked {
        let mut rt = Runtime {
            an: Analysis::new(),
            cur: None,
            prev: None,
            trans_t: 0.0,
            last: None,
            cover: None,
            rng: Rng::new(7),
        };
        let dt = 1.0 / 60.0;
        let mut t = (at - 10.0).max(clip.from + 0.05);
        while t < at - 4.0 {
            rt.an.update(clip.window(t), dt);
            t += dt;
        }
        let (mut total, mut max, mut frames) = (0.0_f64, 0.0_f64, 0);
        while t < at {
            let t0 = Instant::now();
            rt.step(w, h, mode, clip.window(t), opts, dt, false);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            (total, max, frames) = (total + ms, max.max(ms), frames + 1);
            t += dt;
        }
        let out = &rt.cur.as_ref().expect("a pixel mode").out;
        let path = out_dir.join(format!("{id}{suffix}.png"));
        png(out, &path);
        println!("{id} · {w}×{h} cells · avg {:.2} ms · max {:.1} ms → {}", total / frames as f64, max, path.display());
    }
}

/// Each pixel as an 8×8 block, as [`shade`] puts it on screen; where it leaves the
/// terminal showing, `VIS_BG` (or black).
fn png(p: &Pix, path: &PathBuf) {
    let (w, h) = (p.w as u32 * 8, p.h as u32 * 8);
    let wallpaper = env("VIS_BG").map(|f| image::open(f).unwrap().resize_exact(w, h, image::imageops::Triangle).to_rgb8());
    let backdrop = theme::current().background;
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let (px, py) = (x as usize / 8, y as usize / 8);
        let i = p.idx(px, py);
        match shade([p.d[i], p.d[i + 1], p.d[i + 2]], px, py, backdrop) {
            Some(c) => image::Rgb(c),
            None => wallpaper.as_ref().map_or(image::Rgb([0, 0, 0]), |bg| *bg.get_pixel(x, y)),
        }
    });
    img.save(path).unwrap();
}
