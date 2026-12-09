use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use crate::theme;

use image::DynamicImage;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui_image::thread::ThreadProtocol;

use crate::api::Track;
use crate::config::{Transition, VisPalette};
use crate::tui::logic::state::{LyricsStatus, VisualizerMode};
use crate::tui::render::widgets::{SOUNDCLOUD_GLYPH, put};

mod analysis;
mod common;
mod cover;
mod gfx;
pub mod lyrics;
mod modes;
mod palette;
pub mod spectrum;
#[cfg(test)]
mod shots;

use analysis::Analysis;
use gfx::{Pix, Rng, hash};
use modes::{Ctx, Mode};
use palette::Palette;

/// Settings and player state the visualiser draws with.
#[derive(Clone, Copy)]
pub struct Opts {
    /// False while paused or stopped: the modes then hear silence and drift.
    pub playing: bool,
    pub palette: VisPalette,
    pub transition: Transition,
}

/// How long one mode takes to give way to the next.
const TRANSITION_SECS: f32 = 0.9;

/// A pixel mode running at one size.
struct Inst {
    mode: VisualizerMode,
    m: Box<dyn Mode>,
    /// What it drew last, `w` × `2h` pixels for the area's cells.
    out: Pix,
    pal: Palette,
    t: f32,
}

/// Everything that outlives a frame: the audio analysis, the running mode, the one it
/// is replacing while a transition runs, and the cover art's colours.
struct Runtime {
    an: Analysis,
    cur: Option<Inst>,
    prev: Option<Inst>,
    trans_t: f32,
    last: Option<Instant>,
    cover: Option<[u32; 3]>,
    rng: Rng,
}

fn runtime() -> &'static Mutex<Runtime> {
    static RT: OnceLock<Mutex<Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Mutex::new(Runtime {
            an: Analysis::new(),
            cur: None,
            prev: None,
            trans_t: 0.0,
            last: None,
            cover: None,
            rng: Rng::new(seed),
        })
    })
}

/// The playing track's cover art changed (`None`: it has none, or not yet). Its colours
/// become the `cover` palette.
pub fn set_cover_art(image: Option<&DynamicImage>) {
    let cover = image.and_then(palette::cover_colours);
    runtime().lock().unwrap_or_else(|e| e.into_inner()).cover = cover;
}

#[allow(clippy::too_many_arguments)]
pub fn render_visualizer(
    frame: &mut Frame,
    area: Rect,
    wave_buffer: &Arc<Mutex<VecDeque<f32>>>,
    mode: VisualizerMode,
    track: &Track,
    progress_ms: u64,
    cover_art: Option<&mut ThreadProtocol>,
    lyrics: &LyricsStatus,
    opts: Opts,
) {
    match mode {
        VisualizerMode::Lyrics => {
            drop_pixel_modes();
            lyrics::render_lyrics(frame, area, lyrics, progress_ms, track.duration_ms);
        }
        VisualizerMode::NowPlaying => {
            drop_pixel_modes();
            // Shows title/artist itself; the border overlay would be redundant.
            return cover::render_now_playing(frame, area, track, progress_ms, cover_art);
        }
        _ => {
            let samples: Vec<f32> = if opts.playing {
                let buffer = wave_buffer.lock().unwrap_or_else(|e| e.into_inner());
                let skip = buffer.len().saturating_sub(analysis::N * 2) & !1;
                buffer.iter().skip(skip).copied().collect()
            } else {
                Vec::new()
            };
            let block = common::frame_block();
            let inner = block.inner(area);
            frame.render_widget(block, area);
            let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
            rt.frame(frame, inner, mode, &samples, opts, Instant::now());
        }
    }

    render_now_playing_overlay(frame, area, track);
}

/// Now playing and lyrics are drawn by widgets, not pixels: cut to and from them.
fn drop_pixel_modes() {
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    (rt.cur, rt.prev, rt.last) = (None, None, None);
}

impl Runtime {
    /// One frame of `mode` into `inner`.
    fn frame(&mut self, frame: &mut Frame, inner: Rect, mode: VisualizerMode, samples: &[f32], opts: Opts, now: Instant) {
        // Not drawn for a while (the visualiser was closed): carry on as if no time passed.
        let gap = self.last.map(|l| now.duration_since(l).as_secs_f32());
        self.last = Some(now);
        let fresh = gap.is_none_or(|g| g > 0.3);
        let dt = gap.filter(|_| !fresh).unwrap_or(1.0 / 60.0).min(0.05);
        self.step(inner.width as usize, inner.height as usize, mode, samples, opts, dt, fresh);
        self.compose(frame, inner);
    }

    /// Advance the analysis and the running mode(s) by `dt`. `fresh`: the visualiser has
    /// just come up, so a change of mode cuts rather than transitions.
    #[allow(clippy::too_many_arguments)]
    fn step(&mut self, w: usize, h: usize, mode: VisualizerMode, samples: &[f32], opts: Opts, dt: f32, fresh: bool) {
        self.an.update(samples, dt);
        if w < 2 || h < 2 {
            (self.cur, self.prev) = (None, None);
            return;
        }
        let resized = self.cur.as_ref().is_some_and(|i| i.out.w != w || i.out.h != h * 2);
        if resized {
            // Modes are built for one size; a transition can't straddle two.
            self.prev = None;
        }
        if self.cur.as_ref().is_none_or(|i| i.mode != mode || resized) {
            let old = self.cur.take();
            let switching = old.as_ref().is_some_and(|i| i.mode != mode);
            if switching && !fresh && !resized && opts.transition != Transition::Cut {
                self.prev = old;
                self.trans_t = 0.0;
            } else {
                self.prev = None;
            }
            self.cur = self.spawn(mode, w, h, opts);
        }
        if let Some(mut prev) = self.prev.take() {
            self.trans_t += dt;
            if self.trans_t < TRANSITION_SECS {
                self.run(&mut prev, opts, dt);
                self.prev = Some(prev);
            }
        }
        if let Some(mut cur) = self.cur.take() {
            self.run(&mut cur, opts, dt);
            self.cur = Some(cur);
        }
    }

    fn palette(&self, mode: VisualizerMode, choice: VisPalette) -> Vec<u32> {
        palette::stops(choice, modes::default_palette(mode), self.cover)
    }

    fn spawn(&mut self, mode: VisualizerMode, w: usize, h: usize, opts: Opts) -> Option<Inst> {
        let pal = Palette::new(self.palette(mode, opts.palette));
        let mut out = Pix::new(w, h * 2);
        let mut c = Ctx { w, h, t: 0.0, dt: 0.0, a: &mut self.an, palette: &pal, rng: &mut self.rng, out: &mut out };
        let m = modes::spawn(mode, &mut c)?;
        Some(Inst { mode, m, out, pal, t: 0.0 })
    }

    fn run(&mut self, inst: &mut Inst, opts: Opts, dt: f32) {
        let stops = self.palette(inst.mode, opts.palette);
        if stops != inst.pal.stops {
            inst.pal = Palette::new(stops);
        }
        inst.t += dt;
        inst.out.clear();
        let Inst { m, out, pal, t, .. } = inst;
        let (w, h) = (out.w, out.h / 2);
        let mut c = Ctx { w, h, t: *t, dt, a: &mut self.an, palette: pal, rng: &mut self.rng, out };
        m.render(&mut c);
    }

    /// Put the current mode (and, mid-transition, the one it replaces) on screen.
    fn compose(&self, frame: &mut Frame, inner: Rect) {
        let Some(cur) = self.cur.as_ref() else { return };
        let (w, h) = (cur.out.w, cur.out.h / 2);
        let p = self.trans_t / TRANSITION_SECS;
        let prev = self.prev.as_ref();
        let backdrop = theme::current().background;
        let buf = frame.buffer_mut();
        let area = buf.area;
        for y in 0..h {
            for x in 0..w {
                // The wipe: a ragged diagonal edge sweeping from the top left.
                let keep_old = prev.is_some()
                    && (x as f32 + y as f32 * 2.0) / (w as f32 + h as f32 * 2.0) + (hash(x as f32, y as f32) - 0.5) * 0.08 > p;
                let src = if keep_old { &prev.unwrap_or(cur).out } else { &cur.out };
                let px = |py: usize| {
                    let i = src.idx(x, py);
                    shade([src.d[i], src.d[i + 1], src.d[i + 2]], x, py, backdrop).map(|[r, g, b]| Color::Rgb(r, g, b))
                };
                let (top, bot) = (px(2 * y), px(2 * y + 1));
                if top.is_none() && bot.is_none() {
                    continue;
                }
                let (cx, cy) = (inner.x + x as u16, inner.y + y as u16);
                if cx >= area.right() || cy >= area.bottom() {
                    continue;
                }
                let cell = &mut buf[(cx, cy)];
                match (top, bot) {
                    (Some(t), b) => cell.set_char('▀').set_fg(t).set_bg(b.unwrap_or(Color::Reset)),
                    (None, Some(b)) => cell.set_char('▄').set_fg(b).set_bg(Color::Reset),
                    (None, None) => cell,
                };
            }
        }
    }
}

/// Below this brightness (0..255, the brightest channel) a pixel is never drawn.
const FLOOR: f32 = 10.0;
/// From here up a pixel is drawn as it is; between [`FLOOR`] and this it is drawn
/// at this brightness on a share of pixels that grows with its own brightness.
const SOLID: f32 = 40.0;

/// How a pixel goes on screen: a colour, or `None` to leave the terminal showing.
/// Terminal colours are opaque, so a dim glow painted as a dim colour turns into a
/// dark patch on a see-through or wallpapered terminal. Unless the user has said
/// what their (opaque) background is, dim pixels are dithered instead: drawn at
/// [`SOLID`] brightness on a fixed noise pattern, so on average they still fade out.
fn shade(p: [f32; 3], x: usize, y: usize, backdrop: Option<(u8, u8, u8)>) -> Option<[u8; 3]> {
    let m = p[0].max(p[1]).max(p[2]);
    let ch = |v: f32| v.clamp(0.0, 255.0) as u8;
    if let Some((r, g, b)) = backdrop {
        return (m >= 4.0).then(|| [ch(p[0] + r as f32), ch(p[1] + g as f32), ch(p[2] + b as f32)]);
    }
    if m >= SOLID {
        return Some(p.map(ch));
    }
    // Interleaved gradient noise: an even spread of thresholds with no visible grid.
    let noise = (52.982_918 * (0.067_110_56 * x as f32 + 0.005_837_15 * y as f32).fract()).fract();
    ((m - FLOOR) / (SOLID - FLOOR) > noise).then(|| p.map(|v| ch(v * SOLID / m)))
}

/// The SoundCloud credit in the frame's top border, where every mode has `sctui`:
/// the mark in front of `sctui`. The
/// player and the headers that carry it elsewhere are hidden while the visualiser is up.
pub fn render_credit(frame: &mut Frame, area: Rect) {
    if area.width < 4 || area.height == 0 {
        return;
    }
    let t = theme::current();
    let line = Line::from(vec![Span::styled(SOUNDCLOUD_GLYPH, Style::new().fg(t.accent)), Span::raw(" sctui")]);
    // Centred like the block's own title, which is shorter and ends up underneath.
    put(frame, Rect { x: area.x + 1, y: area.y, width: area.width - 2, height: 1 }, line.centered());
}

/// `artist – title` set into the bottom border, bottom-left. The
/// now-playing bar is hidden while the visualiser is up, so this is the only
/// place the user can see what is playing.
fn render_now_playing_overlay(frame: &mut Frame, area: Rect, track: &Track) {
    if track.track_urn.is_empty() || area.width < 6 || area.height < 3 {
        return;
    }
    let text = format!(" {} – {} ", track.artists, track.title);
    let max = area.width as usize - 4;
    let text: String = if text.chars().count() > max {
        let mut s: String = text.chars().take(max.saturating_sub(2)).collect();
        s.push_str("… ");
        s
    } else {
        text
    };
    let x = area.x + 2;
    let y = area.y + area.height - 1; // bottom border row, like Block::title_bottom
    frame.render_widget(
        Span::styled(
            text,
            Style::default()
                .fg(theme::current().fg)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(x, y, (area.width - 4).min(max as u16), 1),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    const OPTS: Opts = Opts { playing: true, palette: VisPalette::Auto, transition: Transition::Wipe };

    fn synthetic_samples() -> Vec<f32> {
        let sr = 44_100.0_f32;
        (0..4096)
            .flat_map(|i| {
                let t = i as f32 / sr;
                let bass = (2.0 * std::f32::consts::PI * 110.0 * t).sin() * 0.5;
                let mid = (2.0 * std::f32::consts::PI * 1000.0 * t).sin() * 0.2;
                let hi = (2.0 * std::f32::consts::PI * 6000.0 * t).sin() * 0.08;
                [bass + mid + hi, bass * 0.8 + mid + hi * 1.5]
            })
            .collect()
    }

    fn sample_lyrics() -> LyricsStatus {
        LyricsStatus::Found(crate::api::Lyrics {
            synced: vec![
                (5_000, "Intro line".into()),
                (100_000, "Current line".into()),
                (120_000, "Later line".into()),
            ],
            plain: vec![],
        })
    }

    #[test]
    fn lyrics_mode_centres_the_current_line() {
        let wave = Arc::new(Mutex::new(VecDeque::new()));
        let track = track();
        let mut terminal = Terminal::new(TestBackend::new(60, 11)).unwrap();
        let mut proto = empty_protocol();
        terminal
            .draw(|f| {
                render_visualizer(f, f.area(), &wave, VisualizerMode::Lyrics, &track, 102_000, Some(&mut proto), &sample_lyrics(), OPTS)
            })
            .unwrap();
        let buf = terminal.backend().buffer();
        let row = |y: u16| (0..60).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>();
        let screen: Vec<String> = (0..11).map(row).collect();
        let current = screen.iter().position(|r| r.contains("Current line")).expect("current line shown");
        assert_eq!(current, 5, "current line sits in the middle row of the 9-row inner area");
        assert!(screen[current - 1].contains("Intro line"));
        assert!(screen[current + 1].contains("Later line"));
        // Nothing found: the notice.
        terminal
            .draw(|f| {
                render_visualizer(f, f.area(), &wave, VisualizerMode::Lyrics, &track, 0, Some(&mut proto), &LyricsStatus::NotFound, OPTS)
            })
            .unwrap();
        let buf = terminal.backend().buffer();
        let all: String = (0..11).map(|y| (0..60).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect();
        assert!(all.contains("No lyrics found for this track"));
    }

    fn empty_protocol() -> ThreadProtocol {
        let (tx, _rx) = std::sync::mpsc::channel();
        ThreadProtocol::new(tx, None)
    }

    fn track() -> Track {
        Track {
            title: "Track Title".into(),
            artists: "Artist".into(),
            duration: "4:10".into(),
            duration_ms: 250_000,
            playback_count: String::new(),
            artwork_url: String::new(),
            access: String::new(),
            track_urn: "soundcloud:tracks:1".into(),
            permalink_url: String::new(),
        }
    }

    fn render_all(width: u16, height: u16, frames: usize, show: bool) {
        let wave = Arc::new(Mutex::new(VecDeque::from(synthetic_samples())));
        let track = track();
        for mode in VisualizerMode::ALL {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            for _ in 0..frames {
                if show {
                    // Let the history/simulation modes accumulate real time.
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
                let mut proto = empty_protocol();
                terminal
                    .draw(|f| {
                        render_visualizer(f, f.area(), &wave, mode, &track, 102_000, Some(&mut proto), &sample_lyrics(), OPTS)
                    })
                    .unwrap();
            }
            if show {
                let buf = terminal.backend().buffer();
                println!("\n== {:?} ({}x{})", mode, width, height);
                for y in 0..height {
                    let row: String =
                        (0..width).map(|x| buf[(x, y)].symbol().to_string()).collect();
                    println!("{row}");
                }
            }
        }
    }

    #[test]
    fn every_mode_renders_at_every_size() {
        render_all(80, 24, 12, std::env::var("SHOW_VIS").is_ok());
        render_all(200, 60, 3, false);
        render_all(21, 7, 3, false);
        render_all(3, 3, 2, false);
        render_all(0, 0, 1, false);
    }

    #[test]
    fn every_mode_renders_silence() {
        let wave = Arc::new(Mutex::new(VecDeque::new()));
        let track = Track {
            track_urn: String::new(),
            ..track()
        };
        for mode in VisualizerMode::ALL {
            let mut terminal = Terminal::new(TestBackend::new(60, 18)).unwrap();
            let mut proto = empty_protocol();
            terminal
                .draw(|f| render_visualizer(f, f.area(), &wave, mode, &track, 0, Some(&mut proto), &LyricsStatus::NotFound, OPTS))
                .unwrap();
        }
    }

    #[test]
    fn nothing_dark_is_painted_unless_the_background_is_known() {
        let mut drawn = 0;
        for x in 0..64 {
            for y in 0..64 {
                assert_eq!(shade([6.0, 2.0, 9.0], x, y, None), None, "below the floor: the terminal shows");
                if let Some(c) = shade([20.0, 5.0, 10.0], x, y, None) {
                    assert_eq!(c[0], SOLID as u8, "a dim pixel is drawn at full dither brightness, hue kept");
                    drawn += 1;
                }
            }
        }
        assert!((800..1600).contains(&drawn), "about a third of the pixels: {drawn}");
        assert_eq!(shade([200.0, 50.0, 0.0], 0, 0, None), Some([200, 50, 0]));
        assert_eq!(shade([6.0, 2.0, 9.0], 0, 0, Some((10, 20, 30))), Some([16, 22, 39]), "a known backdrop: blended");
        assert_eq!(shade([1.0, 2.0, 3.0], 0, 0, Some((10, 20, 30))), None);
    }

    #[test]
    fn a_new_mode_wipes_in_unless_cut_or_just_opened() {
        let mut rt = Runtime { an: Analysis::new(), cur: None, prev: None, trans_t: 0.0, last: None, cover: None, rng: Rng::new(3) };
        let samples = synthetic_samples();
        let mut opts = OPTS;
        let dt = 1.0 / 60.0;
        rt.step(40, 12, VisualizerMode::Nebula, &samples, opts, dt, true);
        rt.step(40, 12, VisualizerMode::Plasma, &samples, opts, dt, true);
        assert!(rt.prev.is_none(), "the visualiser just came up: cut");
        rt.step(40, 12, VisualizerMode::Nebula, &samples, opts, dt, false);
        assert_eq!(rt.prev.as_ref().map(|i| i.mode), Some(VisualizerMode::Plasma));
        for _ in 0..60 {
            rt.step(40, 12, VisualizerMode::Nebula, &samples, opts, dt, false);
        }
        assert!(rt.prev.is_none(), "over after {TRANSITION_SECS} s");
        opts.transition = Transition::Cut;
        rt.step(40, 12, VisualizerMode::Echo, &samples, opts, dt, false);
        assert!(rt.prev.is_none());
        // A resize rebuilds the mode at the new size, without a transition.
        opts.transition = Transition::Wipe;
        rt.step(50, 12, VisualizerMode::Echo, &samples, opts, dt, false);
        assert!(rt.prev.is_none() && rt.cur.as_ref().is_some_and(|i| i.out.w == 50 && i.out.h == 24));
        // Palettes follow the setting.
        opts.palette = VisPalette::Ember;
        rt.step(50, 12, VisualizerMode::Echo, &samples, opts, dt, false);
        assert_eq!(rt.cur.as_ref().unwrap().pal.stops, palette::EMBER);
    }

    #[test]
    fn tab_cycles_through_all_modes_and_wraps() {
        let mut m = VisualizerMode::default();
        for expected in VisualizerMode::ALL.iter().skip(1) {
            m = m.next();
            assert_eq!(m, *expected);
        }
        assert_eq!(m.next(), VisualizerMode::ALL[0]);
        assert_eq!(VisualizerMode::ALL[0].prev(), m);
    }
}
