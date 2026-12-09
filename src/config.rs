//! `~/.config/sctui/config.toml`: `[theme]`, `[settings]`, `[eq]` and `[keys]`. Read
//! once at startup, rewritten by the in-app key editor, theme picker, settings page
//! and equaliser page.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::keymap::Keymap;
use crate::theme::{self, Overrides, Theme};

pub fn path() -> PathBuf {
    crate::auth::config_dir().join("config.toml")
}

pub struct Loaded {
    pub keymap: Keymap,
    pub theme_name: String,
    pub theme_overrides: Overrides,
    pub settings: Settings,
    pub eq: Equalizer,
    pub warnings: Vec<String>,
    /// The file exists but could not be read in full, so what is in memory is
    /// partly defaults. `save` refuses while this is set, or it would overwrite
    /// the user's file with them.
    pub load_failed: bool,
    /// There was no config file at all: a fresh install, which gets the setup wizard.
    pub fresh: bool,
}

/// Per-band equaliser gains in dB, edited from the EQ page of the `?` overlay.
/// The length has to match `player::eq::BANDS`; `player::eq::set` won't compile
/// if it drifts.
#[derive(Deserialize, Serialize, Default, Clone, Copy)]
#[serde(default)]
pub struct Equalizer {
    pub gains: [i8; 6],
}

impl Equalizer {
    /// Pull hand-edited gains back into the range the audio path accepts. Without
    /// this a `gains = [-100, ...]` in the file would be clamped for playback but
    /// still drawn (and saved) as -100.
    fn clamped(mut self) -> Self {
        let max = crate::player::eq::MAX_GAIN_DB;
        for gain in &mut self.gains {
            *gain = (*gain).clamp(-max, max);
        }
        self
    }
}

/// How the main screen is arranged. Every layout draws the same panes and player
/// from the same state; `render::layouts` has one function for each.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    #[default]
    Classic,
    Tighten,
    Columns,
    PlayerPanel,
}

impl Layout {
    pub const ALL: [Layout; 4] = [Layout::Classic, Layout::Tighten, Layout::Columns, Layout::PlayerPanel];

    /// The name in the config file and on the settings page.
    pub fn label(self) -> &'static str {
        match self {
            Layout::Classic => "classic",
            Layout::Tighten => "tighten",
            Layout::Columns => "columns",
            Layout::PlayerPanel => "player-panel",
        }
    }

    /// `sidebar` was a layout once; a config that still names it gets Columns.
    fn from_label(label: &str) -> Option<Layout> {
        if label == "sidebar" {
            return Some(Layout::Columns);
        }
        Self::ALL.into_iter().find(|l| l.label() == label)
    }
}

/// Colours the visualiser draws with: each mode's own palette, the theme's gradient,
/// colours taken from the playing track's artwork, or one named palette for every mode.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum VisPalette {
    #[default]
    Auto,
    Theme,
    Cover,
    Ember,
    Aurora,
    Vapor,
    Ocean,
    Dusk,
    Phosphor,
    Mono,
}

impl VisPalette {
    pub const ALL: [VisPalette; 10] = [
        VisPalette::Auto,
        VisPalette::Theme,
        VisPalette::Cover,
        VisPalette::Ember,
        VisPalette::Aurora,
        VisPalette::Vapor,
        VisPalette::Ocean,
        VisPalette::Dusk,
        VisPalette::Phosphor,
        VisPalette::Mono,
    ];

    /// The name in the config file, on the settings page and in the `p` toast.
    pub fn label(self) -> &'static str {
        match self {
            VisPalette::Auto => "auto",
            VisPalette::Theme => "theme",
            VisPalette::Cover => "cover",
            VisPalette::Ember => "ember",
            VisPalette::Aurora => "aurora",
            VisPalette::Vapor => "vapor",
            VisPalette::Ocean => "ocean",
            VisPalette::Dusk => "dusk",
            VisPalette::Phosphor => "phosphor",
            VisPalette::Mono => "mono",
        }
    }
}

/// How one visualiser mode gives way to the next.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Transition {
    #[default]
    Wipe,
    Cut,
}

impl Transition {
    pub const ALL: [Transition; 2] = [Transition::Wipe, Transition::Cut];

    pub fn label(self) -> &'static str {
        match self {
            Transition::Wipe => "wipe",
            Transition::Cut => "cut",
        }
    }
}

/// `cur` moved `by` places through `all`, wrapping either way.
pub fn stepped<T: Copy + PartialEq>(all: &[T], cur: T, by: i8) -> T {
    let at = all.iter().position(|v| *v == cur).unwrap_or(0) as isize;
    all[(at + by as isize).rem_euclid(all.len() as isize) as usize]
}

/// A value the enum does not know falls back to its default rather than failing the
/// whole `[settings]` table.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    Ok(T::deserialize(toml::Value::deserialize(deserializer)?).unwrap_or_default())
}

/// An unknown layout name falls back to the default instead of failing the whole
/// `[settings]` table (which would also block saving); `load_from` warns about it.
fn de_layout<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Layout, D::Error> {
    Ok(Layout::from_label(&String::deserialize(deserializer)?).unwrap_or_default())
}

/// Options edited from the settings page of the `?` overlay.
#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(default)]
pub struct Settings {
    #[serde(deserialize_with = "de_layout")]
    pub layout: Layout,
    pub hide_unplayable: bool,
    pub hide_feed_tab: bool,
    pub crossfade: bool,
    #[serde(deserialize_with = "de_secs")]
    pub crossfade_secs: f32,
    pub crossfade_user_skips: bool,
    /// The row of applicable keys along the bottom.
    pub hint_line: bool,
    /// The setup wizard was finished or skipped. Not on the settings page.
    pub onboarded: bool,
    #[serde(deserialize_with = "lenient")]
    pub visualizer_palette: VisPalette,
    #[serde(deserialize_with = "lenient")]
    pub visualizer_transition: Transition,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            layout: Layout::Classic,
            hide_unplayable: false,
            hide_feed_tab: false,
            crossfade: false,
            crossfade_secs: 5.0,
            crossfade_user_skips: true,
            hint_line: true,
            onboarded: false,
            visualizer_palette: VisPalette::Auto,
            visualizer_transition: Transition::Wipe,
        }
    }
}

/// Accepts a whole number as well as a decimal, so a config written before
/// half-second steps existed (`crossfade_secs = 5`) still loads. A type error here
/// would fail the whole `[settings]` table and silently reset every option in it.
fn de_secs<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Secs {
        Decimal(f32),
        Whole(i64),
    }
    Ok(match Secs::deserialize(deserializer)? {
        Secs::Decimal(secs) => secs,
        Secs::Whole(secs) => secs as f32,
    })
}

/// One row of the settings page: its label and the field it edits.
#[derive(Clone, Copy)]
pub enum SettingRow {
    /// Flipped with Enter or Space.
    Toggle(&'static str, fn(&mut Settings) -> &mut bool),
    /// The same, but only meaningful while crossfading is on: shown dimmed
    /// alongside the duration whenever it is not.
    CrossfadeToggle(&'static str, fn(&mut Settings) -> &mut bool),
    /// A number of seconds in half-second steps, adjusted with left/right.
    Secs(&'static str, fn(&mut Settings) -> &mut f32),
    /// One of a fixed set of values: left/right cycle through them, Enter or Space goes
    /// forward. The function moves the value that many places and names it (0 just names it).
    Choice(&'static str, fn(&mut Settings, i8) -> &'static str),
}

impl Settings {
    /// The settings page, in display order.
    pub const ROWS: [SettingRow; 9] = [
        SettingRow::Choice("Layout", |s, by| {
            s.layout = stepped(&Layout::ALL, s.layout, by);
            s.layout.label()
        }),
        SettingRow::Toggle("Hint line", |s| &mut s.hint_line),
        SettingRow::Toggle("Hide unplayable tracks", |s| &mut s.hide_unplayable),
        SettingRow::Toggle("Hide feed tab", |s| &mut s.hide_feed_tab),
        SettingRow::Toggle("Crossfade between tracks", |s| &mut s.crossfade),
        SettingRow::Secs("Crossfade duration", |s| &mut s.crossfade_secs),
        SettingRow::CrossfadeToggle("Crossfade applies to user-skips", |s| {
            &mut s.crossfade_user_skips
        }),
        SettingRow::Choice("Visualiser palette", |s, by| {
            s.visualizer_palette = stepped(&VisPalette::ALL, s.visualizer_palette, by);
            s.visualizer_palette.label()
        }),
        SettingRow::Choice("Visualiser transition", |s, by| {
            s.visualizer_transition = stepped(&Transition::ALL, s.visualizer_transition, by);
            s.visualizer_transition.label()
        }),
    ];

    pub const CROSSFADE_SECS_MIN: f32 = 0.5;
    pub const CROSSFADE_SECS_MAX: f32 = 12.0;
    /// Left/right moves the duration by this much.
    pub const CROSSFADE_SECS_STEP: f32 = 0.5;

    /// The duration as the settings page treats it: nonsense from a hand-edited file
    /// falls back to the default, and anything off the half-second grid snaps onto it.
    pub fn crossfade_secs_snapped(&self) -> f32 {
        let secs = if self.crossfade_secs.is_finite() {
            self.crossfade_secs
        } else {
            Self::default().crossfade_secs
        };
        let step = Self::CROSSFADE_SECS_STEP;
        ((secs / step).round() * step).clamp(Self::CROSSFADE_SECS_MIN, Self::CROSSFADE_SECS_MAX)
    }

    /// How long one track should overlap the next, or 0 when crossfading is off
    /// (the player then keeps only its own click-avoidance fade).
    pub fn crossfade_ms(&self) -> u64 {
        if self.crossfade {
            (self.crossfade_secs_snapped() * 1000.0).round() as u64
        } else {
            0
        }
    }
}

impl SettingRow {
    pub fn label(&self) -> &'static str {
        match self {
            SettingRow::Toggle(label, _)
            | SettingRow::CrossfadeToggle(label, _)
            | SettingRow::Secs(label, _)
            | SettingRow::Choice(label, _) => label,
        }
    }

    /// The value column, and whether the row is actually in effect: a duration
    /// nothing is using yet is dimmed the way an off toggle is.
    pub fn display(&self, mut settings: Settings) -> (String, bool) {
        match self {
            SettingRow::Toggle(_, field) => {
                let on = *field(&mut settings);
                ((if on { "on" } else { "off" }).to_string(), on)
            }
            SettingRow::CrossfadeToggle(_, field) => {
                let on = *field(&mut settings);
                (
                    (if on { "on" } else { "off" }).to_string(),
                    on && settings.crossfade,
                )
            }
            SettingRow::Secs(_, field) => {
                (format!("{:.1}s", field(&mut settings)), settings.crossfade)
            }
            SettingRow::Choice(_, field) => (format!("‹ {} ›", field(&mut settings, 0)), true),
        }
    }
}

#[derive(Deserialize, Default)]
struct File {
    #[serde(default)]
    theme: ThemeSection,
    #[serde(default)]
    settings: Settings,
    #[serde(default)]
    eq: Equalizer,
}

#[derive(Deserialize, Default)]
struct ThemeSection {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    colors: Overrides,
}

/// Defaults plus whatever the file overrides. Also installs the theme.
pub fn load() -> Loaded {
    let text = match std::fs::read_to_string(path()) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        // There, but unreadable: not a fresh install.
        Err(_) => Some(String::new()),
    };
    load_text(text.as_deref())
}

/// [`load`] given the file's text, or `None` when there is no file.
fn load_text(text: Option<&str>) -> Loaded {
    Loaded { fresh: text.is_none(), ..load_from(text.unwrap_or_default()) }
}

fn load_from(text: &str) -> Loaded {
    let mut warnings = Vec::new();

    let mut keymap = Keymap::default();
    warnings.extend(keymap.apply_toml(text));
    // ponytail: string match on apply_toml's own message; return a flag from it if this grows.
    let mut load_failed = warnings.iter().any(|w| w.contains("could not be parsed"));

    let file: File = match toml::from_str(text) {
        Ok(file) => file,
        Err(e) => {
            // A syntax error was already reported by the keymap parse; a wrong type
            // in one of these tables was not, and resets all three.
            if !load_failed {
                warnings.push(format!(
                    "[theme], [settings] and [eq] could not be read, using defaults for all three: {e}"
                ));
            }
            load_failed = true;
            File::default()
        }
    };
    // `de_layout` let an unknown name through as the default; say so.
    let layout_name = text.parse::<toml::Table>().ok().and_then(|file| {
        file.get("settings")?.get("layout")?.as_str().map(str::to_string)
    });
    if let Some(name) = layout_name.filter(|name| Layout::from_label(name).is_none()) {
        warnings.push(format!(
            "unknown layout '{name}' (have: {}); using {}",
            Layout::ALL.map(Layout::label).join(", "),
            Layout::default().label()
        ));
    }
    if load_failed {
        warnings.push("in-app changes will not be saved until config.toml is fixed and sctui restarted".to_string());
    }
    let theme_name = file.theme.name.unwrap_or_else(|| Theme::DEFAULT.name.to_string());
    let base = Theme::by_name(&theme_name).unwrap_or_else(|| {
        warnings.push(format!(
            "unknown theme '{theme_name}' (have: {}); using default",
            Theme::BUILTIN.iter().map(|t| t.name).collect::<Vec<_>>().join(", ")
        ));
        Theme::DEFAULT
    });
    let (resolved, theme_warnings) = base.with_overrides(&file.theme.colors);
    warnings.extend(theme_warnings);
    theme::set(resolved);

    Loaded {
        keymap,
        theme_name: base.name.to_string(),
        theme_overrides: file.theme.colors,
        settings: file.settings,
        eq: file.eq.clamped(),
        warnings,
        load_failed,
        fresh: false,
    }
}

/// Write the file: theme choice, any colour overrides, the settings toggles, the
/// equaliser gains, and only the key bindings that differ from the defaults.
/// Refused when the file failed to load (`Loaded::load_failed`): memory then holds
/// defaults, not what the user wrote.
pub fn save(
    load_failed: bool,
    keymap: &Keymap,
    theme_name: &str,
    overrides: &Overrides,
    settings: &Settings,
    eq: &Equalizer,
) -> std::io::Result<()> {
    if load_failed {
        return Err(std::io::Error::other("config.toml has errors; fix it and restart sctui"));
    }
    // Tests drive the real input handlers; none of them may write the user's config.
    if cfg!(test) {
        return Ok(());
    }
    let path = path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut out = String::from(
        "# sctui configuration. Edit here or from the app (? for keys, t for themes).\n\n[theme]\n",
    );
    out.push_str(&theme_section(theme_name, overrides));
    out.push_str("\n[settings]\n");
    out.push_str(&settings_section(settings));
    out.push_str("\n[eq]\n");
    out.push_str(&eq_section(eq));
    out.push('\n');
    out.push_str(&keymap.keys_section(true));
    std::fs::write(path, out)
}

/// Full template with every default, for `sctui --dump-config`.
pub fn template() -> String {
    let mut out = String::from(
        "# sctui configuration. Save as ~/.config/sctui/config.toml (or $XDG_CONFIG_HOME/sctui/).\n\n",
    );
    out.push_str("# Colour theme: one of ");
    out.push_str(&Theme::BUILTIN.iter().map(|t| t.name).collect::<Vec<_>>().join(", "));
    out.push_str(".\n# [theme.colors] overrides single roles with \"#rrggbb\" or a colour name: ");
    out.push_str(&theme::ROLES.join(", "));
    out.push_str(".\n[theme]\nname = \"default\"\n# [theme.colors]\n# accent = \"#7aa2f7\"\n\n");
    out.push_str("# Options also editable in the app (? then Tab). layout is one of classic, tighten, columns,\n# player-panel. crossfade_secs is 0.5-12, in half-second steps. visualizer_palette is auto (each\n# mode's own), theme, cover (the track's artwork), ember, aurora, vapor, ocean, dusk, phosphor or\n# mono. visualizer_transition is wipe or cut.\n[settings]\n");
    out.push_str(&settings_section(&Settings::default()));
    out.push_str("\n# Equaliser gains in dB, one per band (60Hz 230Hz 910Hz 3kHz 8kHz 16kHz),\n");
    out.push_str("# -12 to +12. Also editable in the app (? then Tab twice).\n[eq]\n");
    out.push_str(&eq_section(&Equalizer::default()));
    out.push('\n');
    out.push_str(&Keymap::default().keys_section(false));
    out
}

/// The body of `[theme]` and, when there are overrides, `[theme.colors]`.
fn theme_section(theme_name: &str, overrides: &Overrides) -> String {
    let quoted = |s: &str| toml::Value::String(s.to_string()).to_string();
    let mut out = format!("name = {}\n", quoted(theme_name));
    if !overrides.0.is_empty() {
        out.push_str("\n[theme.colors]\n");
        for (role, value) in &overrides.0 {
            let bare = !role.is_empty()
                && role.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            let key = if bare { role.clone() } else { quoted(role) };
            out.push_str(&format!("{key} = {}\n", quoted(value)));
        }
    }
    out
}

/// The body of `[settings]`, one `key = bool` per line.
fn settings_section(settings: &Settings) -> String {
    toml::to_string(settings).unwrap_or_default()
}

/// The body of `[eq]`, one `gains = [...]` line.
fn eq_section(eq: &Equalizer) -> String {
    toml::to_string(eq).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_reloads_as_defaults() {
        let text = template();
        let mut km = Keymap::default();
        assert!(km.apply_toml(&text).is_empty());
        let file: File = toml::from_str(&text).unwrap();
        assert_eq!(file.theme.name.as_deref(), Some("default"));
        assert!(file.theme.colors.0.is_empty());
        assert!(!file.settings.hide_unplayable);
        assert!(!file.settings.hide_feed_tab);
        assert!(!file.settings.crossfade);
        assert_eq!(file.settings.crossfade_secs, Settings::default().crossfade_secs);
        assert!(file.settings.crossfade_user_skips);
        assert!(file.settings.hint_line);
        assert_eq!(file.settings.layout, Layout::Classic);
        assert_eq!(file.eq.gains, [0; 6]);
    }

    #[test]
    fn eq_round_trip() {
        let eq = Equalizer { gains: [-12, -3, 0, 4, 9, 12] };
        let file: File = toml::from_str(&format!("[eq]\n{}", eq_section(&eq))).unwrap();
        assert_eq!(file.eq.gains, eq.gains);

        let wild: File = toml::from_str("[eq]\ngains = [-100, 100, 0, 0, 0, 0]\n").unwrap();
        assert_eq!(wild.eq.clamped().gains, [-12, 12, 0, 0, 0, 0]);
    }

    #[test]
    fn settings_round_trip() {
        let mut settings = Settings::default();
        for row in &Settings::ROWS {
            match row {
                SettingRow::Toggle(_, field) | SettingRow::CrossfadeToggle(_, field) => {
                    *field(&mut settings) = true
                }
                SettingRow::Secs(_, field) => *field(&mut settings) = 9.5,
                SettingRow::Choice(_, field) => {
                    field(&mut settings, 1);
                }
            }
        }
        let text = format!("[settings]\n{}", settings_section(&settings));
        let file: File = toml::from_str(&text).unwrap();
        assert!(file.settings.hide_unplayable);
        assert!(file.settings.hide_feed_tab);
        assert!(file.settings.crossfade);
        assert_eq!(file.settings.crossfade_secs, 9.5);
        assert!(file.settings.crossfade_user_skips);
        assert_eq!(file.settings.layout, Layout::Tighten);
        assert_eq!(file.settings.visualizer_palette, VisPalette::Theme);
        assert_eq!(file.settings.visualizer_transition, Transition::Cut);
    }

    #[test]
    fn unknown_visualiser_values_fall_back() {
        let loaded = load_from("[settings]\nvisualizer_palette = \"plaid\"\nvisualizer_transition = 3\ncrossfade = true\n");
        assert!(loaded.settings.crossfade && !loaded.load_failed);
        assert_eq!(loaded.settings.visualizer_palette, VisPalette::Auto);
        assert_eq!(loaded.settings.visualizer_transition, Transition::Wipe);
        let set = load_from("[settings]\nvisualizer_palette = \"dusk\"\nvisualizer_transition = \"cut\"\n").settings;
        assert_eq!((set.visualizer_palette, set.visualizer_transition), (VisPalette::Dusk, Transition::Cut));
        let retired = load_from("[settings]\nvisualizer_transition = \"dissolve\"\n").settings;
        assert_eq!(retired.visualizer_transition, Transition::Wipe);
    }

    /// A config written while the credit had a text style still loads; the key is ignored.
    #[test]
    fn retired_soundcloud_credit_key_is_ignored() {
        let old = load_from("[settings]\nsoundcloud_credit = \"text\"\ncrossfade = true\n");
        assert!(old.settings.crossfade && !old.load_failed);
    }

    /// A config from when there was a Sidebar layout, with its docked queue: it loads
    /// as Columns, without a warning, and the dock key is ignored.
    #[test]
    fn retired_sidebar_layout_loads_as_columns() {
        let old = load_from("[settings]\nlayout = \"sidebar\"\ndock_queue = true\ncrossfade = true\n");
        assert_eq!(old.settings.layout, Layout::Columns);
        assert!(old.settings.crossfade && !old.load_failed && old.warnings.is_empty(), "{:?}", old.warnings);
        assert!(!settings_section(&old.settings).contains("sidebar"), "and is saved as columns");
    }

    /// A config file written before crossfading existed has neither key, so the
    /// defaults have to fill in; a hand-edited nonsense duration must not reach
    /// the player.
    #[test]
    fn crossfade_duration_defaults_and_clamps() {
        let file: File = toml::from_str("[settings]\nhide_feed_tab = true\n").unwrap();
        assert_eq!(file.settings.crossfade_secs, 5.0);
        assert!(file.settings.crossfade_user_skips, "a skip crossfades once crossfading is on");
        assert_eq!(file.settings.crossfade_ms(), 0, "off means no crossfade");

        let mut settings = file.settings;
        settings.crossfade = true;
        assert_eq!(settings.crossfade_ms(), 5_000);
        settings.crossfade_secs = 200.0;
        assert_eq!(settings.crossfade_ms(), 12_000);
        settings.crossfade_secs = 0.0;
        assert_eq!(settings.crossfade_ms(), 500);
        settings.crossfade_secs = f32::NAN;
        assert_eq!(settings.crossfade_ms(), 5_000, "nonsense falls back to the default");
    }

    /// Half-second steps: the value survives a round trip through the file, an older
    /// whole-number config still loads, and anything off the grid snaps onto it.
    #[test]
    fn crossfade_duration_takes_half_seconds() {
        let mut settings = Settings {
            crossfade: true,
            crossfade_secs: 2.5,
            ..Default::default()
        };
        assert_eq!(settings.crossfade_ms(), 2_500);

        let text = format!("[settings]\n{}", settings_section(&settings));
        let file: File = toml::from_str(&text).unwrap();
        assert_eq!(file.settings.crossfade_secs, 2.5, "a decimal survives the round trip");

        // Written before half-second steps existed: a bare integer must still parse,
        // and must not take the rest of [settings] down with it.
        let older: File =
            toml::from_str("[settings]\ncrossfade = true\ncrossfade_secs = 7\n").unwrap();
        assert_eq!(older.settings.crossfade_secs, 7.0);
        assert_eq!(older.settings.crossfade_ms(), 7_000);
        assert!(older.settings.crossfade, "the rest of the table still loaded");

        settings.crossfade_secs = 3.7;
        assert_eq!(settings.crossfade_secs_snapped(), 3.5, "snapped onto the half-second grid");
    }

    /// The user-skip row says nothing while there is no crossfade to apply, so
    /// it is dimmed with the duration until the toggle above it is on.
    #[test]
    fn the_user_skip_row_is_dimmed_until_crossfading_is_on() {
        let row = Settings::ROWS
            .iter()
            .find(|r| matches!(r, SettingRow::CrossfadeToggle(..)))
            .expect("the user-skip row is on the settings page");
        let mut settings = Settings::default();
        assert_eq!(row.display(settings), ("on".to_string(), false));
        settings.crossfade = true;
        assert_eq!(row.display(settings), ("on".to_string(), true));
        settings.crossfade_user_skips = false;
        assert_eq!(row.display(settings), ("off".to_string(), false));
    }

    #[test]
    fn only_a_missing_file_is_a_fresh_install() {
        assert!(load_text(None).fresh);
        // An empty file, or one written before the wizard existed, is an upgrade.
        assert!(!load_text(Some("")).fresh);
        let old = load_text(Some("[settings]\ncrossfade = true\n"));
        assert!(!old.fresh && !old.settings.onboarded && old.settings.layout == Layout::Classic);
        assert!(load_text(Some("[settings]\nonboarded = true\n")).settings.onboarded);
    }

    #[test]
    fn layout_round_trips_in_toml() {
        for layout in Layout::ALL {
            let settings = Settings { layout, ..Default::default() };
            let text = format!("[settings]\n{}", settings_section(&settings));
            assert!(text.contains(&format!("layout = \"{}\"\n", layout.label())), "{text}");
            let loaded = load_from(&text);
            assert_eq!(loaded.settings.layout, layout);
            assert!(loaded.warnings.is_empty() && !loaded.load_failed, "{:?}", loaded.warnings);
            // The label is the serde name, so the palette and the file agree.
            assert_eq!(toml::Value::try_from(layout).unwrap().as_str(), Some(layout.label()));
        }
        assert_eq!(Layout::PlayerPanel.label(), "player-panel");
        // A config from before layouts existed stays on Classic, hint line on, not onboarded.
        let older = load_from("[settings]\nhide_feed_tab = true\n").settings;
        assert_eq!(older.layout, Layout::Classic);
        assert!(older.hint_line && !older.onboarded);
        // onboarded round-trips without a row on the settings page.
        let text = format!("[settings]\n{}", settings_section(&Settings { onboarded: true, ..Default::default() }));
        assert!(load_from(&text).settings.onboarded);
        assert_eq!(Layout::ALL.map(|l| stepped(&Layout::ALL, l, 1)), [Layout::Tighten, Layout::Columns, Layout::PlayerPanel, Layout::Classic]);
        assert!(Layout::ALL.into_iter().all(|l| stepped(&Layout::ALL, stepped(&Layout::ALL, l, 1), -1) == l));
    }

    #[test]
    fn unknown_layout_warns_and_defaults() {
        let loaded = load_from("[settings]\nlayout = \"mosaic\"\ncrossfade = true\n");
        assert_eq!(loaded.settings.layout, Layout::Classic);
        assert!(loaded.settings.crossfade, "the rest of [settings] still loads");
        assert!(!loaded.load_failed, "and in-app saves are not blocked");
        let warning = loaded.warnings.iter().find(|w| w.contains("mosaic")).expect("a warning naming it");
        assert!(warning.contains("player-panel") && warning.contains("using classic"), "{warning}");
        // The Rust-style name is not the config name.
        assert!(!load_from("[settings]\nlayout = \"PlayerPanel\"\n").warnings.is_empty());
    }

    #[test]
    fn bad_settings_type_is_reported_not_silently_defaulted() {
        let loaded = load_from("[settings]\ncrossfade = \"yes\"\n");
        assert!(loaded.load_failed);
        assert!(loaded.warnings.iter().any(|w| w.contains("settings")), "{:?}", loaded.warnings);
        assert!(!load_from("[settings]\ncrossfade = true\n").load_failed);
        assert!(!load_from("").load_failed, "no file is not a failure");
        assert!(load_from("[keys]\nquit = 5\n").load_failed, "nor may a bad [keys] be overwritten");
        let err = save(true, &Keymap::default(), "default", &Overrides::default(), &Settings::default(), &Equalizer::default());
        assert!(err.is_err(), "save is refused, and before it touches the disk");
    }

    #[test]
    fn theme_section_round_trips_quote_and_backslash() {
        let mut overrides = Overrides::default();
        overrides.0.insert("accent".to_string(), "a\"b\\c".to_string());
        overrides.0.insert("odd \"role\"".to_string(), "red".to_string());
        let text = format!("[theme]\n{}", theme_section("na\"me", &overrides));
        assert!(text.contains("\naccent = "), "plain role names stay bare: {text}");
        let file: File = toml::from_str(&text).unwrap();
        assert_eq!(file.theme.name.as_deref(), Some("na\"me"));
        assert_eq!(file.theme.colors.0, overrides.0);
    }

    #[test]
    fn theme_section_parses_with_overrides() {
        let file: File = toml::from_str("[theme]\nname = \"nord\"\n[theme.colors]\naccent = \"#ff0000\"\n[keys]\nquit = \"q\"\n").unwrap();
        assert_eq!(file.theme.name.as_deref(), Some("nord"));
        assert_eq!(file.theme.colors.0.get("accent").map(String::as_str), Some("#ff0000"));
    }
}
