use crate::api::{Activity, Album, Artist, List, Playlist, Track};
use crate::api::Lyrics;
use crate::keymap::Keymap;
use super::nav::PaneId;
use crate::theme::{Overrides, Theme};
use chrono::{DateTime, Local};
use ratatui::widgets::TableState;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackSource {
    #[default]
    Likes,
    Playlist,
    Album,
    FollowingPublished,
    FollowingLikes,
    Feed,
    /// Related-track chain started by Shift+Enter or by a list running out.
    Radio,
}

/// Lyrics for the track that is playing.
#[derive(Clone, Default)]
pub enum LyricsStatus {
    #[default]
    Idle,
    Loading,
    NotFound,
    /// The lyrics service could not be reached; nothing is known either way.
    Unavailable,
    Found(Lyrics),
}

/// What the lower part of the Player panel layout's panel shows.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum PanelPage {
    #[default]
    UpNext,
    Lyrics,
    Spectrum,
    History,
}

impl PanelPage {
    pub const ALL: [Self; 4] = [Self::UpNext, Self::Lyrics, Self::Spectrum, Self::History];

    pub fn label(self) -> &'static str {
        match self {
            Self::UpNext => "Up next",
            Self::Lyrics => "Lyrics",
            Self::Spectrum => "Spectrum",
            Self::History => "History",
        }
    }

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum VisualizerMode {
    #[default]
    Kaleidoscope,
    Nebula,
    Wormhole,
    Plasma,
    Reaction,
    Echo,
    Prism,
    Supernova,
    Ink,
    Silk,
    RainyCity,
    Galaxy,
    FlowField,
    NowPlaying,
    Lyrics,
}

impl VisualizerMode {
    /// Tab order.
    pub const ALL: [Self; 15] = [
        Self::Kaleidoscope,
        Self::Nebula,
        Self::Wormhole,
        Self::Plasma,
        Self::Reaction,
        Self::Echo,
        Self::Prism,
        Self::Supernova,
        Self::Ink,
        Self::Silk,
        Self::RainyCity,
        Self::Galaxy,
        Self::FlowField,
        Self::NowPlaying,
        Self::Lyrics,
    ];

    pub fn next(self) -> Self {
        crate::config::stepped(&Self::ALL, self, 1)
    }

    pub fn prev(self) -> Self {
        crate::config::stepped(&Self::ALL, self, -1)
    }
}

#[derive(Clone)]
pub struct QueuedTrack {
    pub source: PlaybackSource,
    pub index: usize,
    pub track: Track,
    pub tracks_snapshot: Option<Vec<Track>>,
    pub playlist_uri: Option<String>,
    pub album_uri: Option<String>,
    pub following_user_urn: Option<String>,
    pub user_added: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum FollowingTracksFocus {
    Published,
    Likes,
    /// The artist name list itself, not either track pane.
    #[default]
    Artists,
}

/// A like/follow request; the same value comes back once the server accepted it
/// and `apply` folds it into the local lists.
#[derive(Clone)]
pub enum Engagement {
    LikeTrack { track: Track, track_id: u64 },
    UnlikeTrack { track_urn: String, track_id: u64 },
    LikePlaylist { playlist: Playlist, playlist_id: u64 },
    UnlikePlaylist { tracks_uri: String, playlist_id: u64 },
    LikeAlbum { album: Album, playlist_id: u64 },
    UnlikeAlbum { tracks_uri: String, playlist_id: u64 },
    FollowUser { artist: Artist, user_id: u64 },
    UnfollowUser { urn: String, user_id: u64 },
}

/// A destructive playlist action awaiting Yes/No in the confirm popup. The playlist
/// is named by its `tracks_uri`, not its row: the list can shift while the popup is open.
#[derive(Clone)]
pub enum ConfirmAction {
    RemoveTrack { tracks_uri: String, track: Track },
    DeletePlaylist { tracks_uri: String },
}

impl ConfirmAction {
    pub fn message(&self, data: &AppData) -> String {
        let playlist_title = |tracks_uri: &str| {
            data.playlists
                .iter()
                .find(|p| p.tracks_uri == tracks_uri)
                .map(|p| p.title.as_str())
                .unwrap_or("this playlist")
        };
        match self {
            ConfirmAction::RemoveTrack { tracks_uri, track } => format!(
                "Remove \"{}\" from \"{}\"?",
                track.title,
                playlist_title(tracks_uri)
            ),
            ConfirmAction::DeletePlaylist { tracks_uri } => format!(
                "Delete playlist \"{}\"? This cannot be undone.",
                playlist_title(tracks_uri)
            ),
        }
    }
}

/// A playlist write waiting to be sent. The UI has already been updated.
pub enum PlaylistEdit {
    Add { playlist_id: u64, tracks_uri: String, track_urn: String },
    Remove { playlist_id: u64, tracks_uri: String, track_urn: String },
    Create { title: String, track_urn: Option<String>, public: bool },
    Delete { playlist_id: u64 },
}

/// Clamp a list's cursor after rows were removed from it.
pub(crate) fn clamp_row(row: &mut usize, table: &mut TableState, len: usize) {
    if len == 0 {
        *row = 0;
    } else if *row >= len {
        *row = len - 1;
    } else {
        return;
    }
    table.select(Some(*row));
}

impl Engagement {
    /// The server refused this request: take the optimistic change back out of the
    /// liked / followed set and say so. Nothing else was touched yet (`apply` only
    /// runs on success), and if the user has since toggled the item back the set
    /// already reads as it should.
    pub fn failed(&self, why: &str, state: &mut AppState, data: &mut AppData) {
        let (set, key, added, what) = match self {
            Engagement::LikeTrack { track, .. } => (&mut data.liked_track_urns, &track.track_urn, true, "Like"),
            Engagement::UnlikeTrack { track_urn, .. } => (&mut data.liked_track_urns, track_urn, false, "Unlike"),
            Engagement::LikePlaylist { playlist, .. } => (&mut data.liked_playlist_uris, &playlist.tracks_uri, true, "Like"),
            Engagement::UnlikePlaylist { tracks_uri, .. } => (&mut data.liked_playlist_uris, tracks_uri, false, "Unlike"),
            Engagement::LikeAlbum { album, .. } => (&mut data.liked_album_uris, &album.tracks_uri, true, "Like"),
            Engagement::UnlikeAlbum { tracks_uri, .. } => (&mut data.liked_album_uris, tracks_uri, false, "Unlike"),
            Engagement::FollowUser { artist, .. } => (&mut data.followed_user_urns, &artist.urn, true, "Follow"),
            Engagement::UnfollowUser { urn, .. } => (&mut data.followed_user_urns, urn, false, "Unfollow"),
        };
        if added {
            set.remove(key);
        } else {
            set.insert(key.clone());
        }
        state.toast_err(format!("{what} failed: {why}"));
    }

    /// Skips when the user has since toggled the same item back (its optimistic set no
    /// longer agrees with this result).
    pub fn apply(self, state: &mut AppState, data: &mut AppData) {
        let library = |subtab: usize| state.selected_tab == 0 && state.selected_subtab == subtab;
        match self {
            Engagement::LikeTrack { track, .. } => {
                if !data.liked_track_urns.contains(&track.track_urn) {
                    return;
                }
                if !data.likes.iter().any(|t| t.track_urn == track.track_urn) {
                    data.likes.insert(0, track);
                }
            }
            Engagement::UnlikeTrack { track_urn, .. } => {
                if data.liked_track_urns.contains(&track_urn) {
                    return;
                }
                data.likes.retain(|t| t.track_urn != track_urn);
                if library(0) {
                    clamp_row(&mut state.selected_row, &mut data.likes_state, data.likes.len());
                }
            }
            Engagement::LikePlaylist { playlist, .. } => {
                if !data.liked_playlist_uris.contains(&playlist.tracks_uri) {
                    return;
                }
                let exists = data
                    .playlists
                    .iter()
                    .any(|p| p.tracks_uri == playlist.tracks_uri && !p.is_owned);
                if !exists {
                    data.playlists.insert(0, playlist);
                }
            }
            Engagement::UnlikePlaylist { tracks_uri, .. } => {
                if data.liked_playlist_uris.contains(&tracks_uri) {
                    return;
                }
                data.playlists
                    .retain(|p| !(p.tracks_uri == tracks_uri && !p.is_owned));
                if library(1) {
                    clamp_row(&mut state.selected_row, &mut data.playlists_state, data.playlists.len());
                }
            }
            Engagement::LikeAlbum { album, .. } => {
                if !data.liked_album_uris.contains(&album.tracks_uri) {
                    return;
                }
                if !data.albums.iter().any(|a| a.tracks_uri == album.tracks_uri) {
                    data.albums.insert(0, album);
                }
            }
            Engagement::UnlikeAlbum { tracks_uri, .. } => {
                if data.liked_album_uris.contains(&tracks_uri) {
                    return;
                }
                data.albums.retain(|a| a.tracks_uri != tracks_uri);
                if library(2) {
                    clamp_row(&mut state.selected_row, &mut data.albums_state, data.albums.len());
                }
            }
            Engagement::FollowUser { artist, .. } => {
                if !data.followed_user_urns.contains(&artist.urn) {
                    return;
                }
                if !data.following.iter().any(|a| a.urn == artist.urn) {
                    data.following.insert(0, artist);
                }
            }
            Engagement::UnfollowUser { urn, .. } => {
                if data.followed_user_urns.contains(&urn) {
                    return;
                }
                data.following.retain(|a| a.urn != urn);
                if library(3) {
                    clamp_row(&mut state.selected_row, &mut data.following_state, data.following.len());
                }
            }
        }
    }
}

/// One in-flight fetch: the id that gates its result and the handle used to abort it.
#[derive(Default)]
pub struct FetchTask {
    pub request_id: u64,
    pub task: Option<tokio::task::JoinHandle<()>>,
    /// Cursor to put back once the rows being fetched arrive (see `refetch`).
    pub restore: Option<usize>,
    /// Set by a refresh: the rows are fetched again for the same key, and stay on
    /// show until the new ones replace them.
    pub stale: bool,
}

impl FetchTask {
    /// Aborts the running fetch (if any) so its late result is ignored.
    pub fn cancel(&mut self) {
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
        self.request_id = self.request_id.wrapping_add(1);
    }

    /// Stores a result if it belongs to the current request.
    pub fn accept<T>(
        &self,
        request_id: u64,
        items: Vec<T>,
        dst: &mut Vec<T>,
        table: &mut TableState,
    ) {
        if request_id == self.request_id {
            *dst = items;
            table.select(Some(0));
        }
    }

    /// Fetch-on-select for one tracks pane. `selected` is the key (tracks_uri or user urn)
    /// of the highlighted parent row, `None` when there is none. Refetches when the key
    /// changed, clears the pane when nothing is selected, then clamps `row`.
    /// The pane's cursor is remembered per parent: leaving a key files `row` under
    /// (`pane`, key) in `cursors`, and coming back restores it once the rows are in.
    /// Returns true when the pane was reset (refetched or cleared).
    #[allow(clippy::too_many_arguments)]
    pub fn refetch(
        &mut self,
        pane: PaneId,
        cursors: &mut HashMap<(PaneId, String), usize>,
        tracks: &mut Vec<Track>,
        table: &mut TableState,
        key: &mut Option<String>,
        row: &mut usize,
        selected: Option<String>,
        spawn: impl FnOnce(u64, String) -> tokio::task::JoinHandle<()>,
    ) -> bool {
        let same = selected.is_some() && selected == *key;
        if !same && let Some(old_key) = key.take() {
            // Rows that never arrived leave the cursor they were waiting for on file.
            cursors.insert((pane, old_key), self.restore.take().unwrap_or(*row));
        }
        let reset = match selected {
            Some(key) if same && std::mem::take(&mut self.stale) => {
                self.cancel();
                self.task = Some(spawn(self.request_id, key));
                false
            }
            Some(_) if same => false,
            Some(new_key) => {
                self.cancel();
                self.stale = false;
                self.restore = cursors.get(&(pane, new_key.clone())).copied();
                *key = Some(new_key.clone());
                tracks.clear();
                table.select(Some(0));
                *row = 0;
                self.task = Some(spawn(self.request_id, new_key));
                true
            }
            None => {
                tracks.clear();
                table.select(Some(0));
                *key = None;
                *row = 0;
                true
            }
        };
        if !tracks.is_empty()
            && let Some(saved) = self.restore.take()
        {
            *row = saved;
            table.select(Some(*row));
        }
        if !tracks.is_empty() && *row >= tracks.len() {
            *row = tracks.len() - 1;
            table.select(Some(*row));
        }
        reset
    }
}

/// A movement key still counts as held while its repeats keep arriving this close together;
/// a longer pause is a tap. Terminal key-repeat rates are ~15-30/s, so this is generous.
const HOLD_GAP: Duration = Duration::from_millis(150);
/// Grace period before a hold starts accelerating, so short holds stay one row per repeat.
const RAMP_DELAY: Duration = Duration::from_millis(800);
/// How long the ramp from one row to [`MAX_STEP`] takes once it starts.
const RAMP_SPAN: Duration = Duration::from_millis(1200);
/// Fastest step, matching the Alt+Up/Down page jump.
const MAX_STEP: usize = 10;

/// The current run of same-direction movement keypresses, so a held key scrolls
/// faster the longer it is held.
#[derive(Default)]
pub struct MoveAccel {
    /// Pane, direction, when the run started, and when its last press arrived.
    run: Option<(PaneId, isize, Instant, Instant)>,
}

impl MoveAccel {
    /// Records a movement press in pane `lane` in `dir` at `now` and returns how many rows
    /// it should move. A pause longer than [`HOLD_GAP`], a change of direction, or a change
    /// of pane starts a new run at one row.
    // ponytail: crossterm events carry no arrival timestamp, so `now` is when the press is
    // handled, not when it was typed. A frame that stalls for longer than HOLD_GAP therefore
    // resets the ramp (it falls back to single rows, never overshoots). Upgrade path: stamp
    // each event with `Instant::now()` in the poll loop and pass that in.
    pub fn step_rows(&mut self, lane: PaneId, dir: isize, now: Instant) -> usize {
        let started = match self.run {
            Some((l, d, started, last))
                if l == lane && d == dir && now.duration_since(last) <= HOLD_GAP =>
            {
                started
            }
            _ => now,
        };
        self.run = Some((lane, dir, started, now));
        let ramped = now.duration_since(started).saturating_sub(RAMP_DELAY);
        let progress = (ramped.as_secs_f32() / RAMP_SPAN.as_secs_f32()).min(1.0);
        1 + ((MAX_STEP - 1) as f32 * progress) as usize
    }
}

/// Pages of the `?` overlay, in the order Tab walks them.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum HelpPage {
    #[default]
    Keys,
    Settings,
    Equalizer,
}

impl HelpPage {
    /// The popup's tab bar, in order.
    pub const TITLES: [&'static str; 3] = ["Keys", "Settings", "Equaliser"];

    pub fn index(self) -> usize {
        match self {
            Self::Keys => 0,
            Self::Settings => 1,
            Self::Equalizer => 2,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Keys => Self::Settings,
            Self::Settings => Self::Equalizer,
            Self::Equalizer => Self::Keys,
        }
    }
}

#[derive(Default)]
pub struct AppState {
    pub selected_tab: usize,
    pub selected_subtab: usize,
    /// Cursor of the first pane of the location on screen. Like every `*_row` field
    /// below it is storage for `nav`; read and write cursors through `nav`.
    pub selected_row: usize,
    /// Focused pane index per location, `[main tab][sub-tab]`. Read through `nav::focus`.
    pub focus: [[usize; 4]; 3],
    /// The navigation column (Columns) has focus instead of a pane. Read it
    /// through `nav::in_nav`, which also checks the layout has one.
    pub nav_focused: bool,
    /// Where each child pane's cursor was for each parent item it has shown (playlist
    /// or album `tracks_uri`, user urn, feed key). Written by `FetchTask::refetch`.
    pub child_cursors: HashMap<(PaneId, String), usize>,
    /// `selected_row` of each location that is not on screen, `[main tab][sub-tab]`.
    pub primary_rows: [[usize; 4]; 3],
    /// Visible rows of the focused pane, written by the renderer; 0 until it has drawn
    /// (`nav::page_rows` then answers 10).
    pub page_rows: usize,
    /// The page the Player panel layout's panel is on. Only `Action::PanelPage` moves it.
    pub panel_page: PanelPage,
    /// A new login was asked for; the event loop passes it to the login thread.
    pub sign_in_requested: bool,
    pub query: String,
    pub selected_searchfilter: usize,
    pub search_needs_fetch: bool,
    /// When the query was last edited: its search waits for [`SEARCH_DEBOUNCE`] of quiet.
    /// `None` (Enter, a change of search type) sends at once.
    pub search_edited_at: Option<Instant>,
    /// Search type and trimmed query of the last search dispatched, so it is not sent twice.
    pub search_last_sent: Option<(usize, String)>,
    pub info_pane_selected: bool,
    pub selected_info_row: usize,
    pub selected_playlist_track_row: usize,
    pub selected_album_track_row: usize,
    pub selected_following_track_row: usize,
    pub selected_following_like_row: usize,
    pub search_selected_playlist_track_row: usize,
    pub search_selected_album_track_row: usize,
    pub search_selected_person_track_row: usize,
    pub search_selected_person_like_row: usize,
    pub search_people_tracks_focus: FollowingTracksFocus,
    pub playlist_tracks_fetch: FetchTask,
    pub album_tracks_fetch: FetchTask,
    pub following_tracks_fetch: FetchTask,
    pub following_likes_fetch: FetchTask,
    pub search_results_fetch: FetchTask,
    pub search_playlist_tracks_fetch: FetchTask,
    pub search_album_tracks_fetch: FetchTask,
    pub search_people_tracks_fetch: FetchTask,
    pub search_people_likes_fetch: FetchTask,
    pub feed_tracks_fetch: FetchTask,
    /// Background walk over later feed items that keeps extending the queue after Enter.
    pub feed_queue_fetch: FetchTask,
    pub radio_fetch: FetchTask,
    /// Seed URN of the last related-tracks fetch, so each seed is fetched once.
    pub radio_fetched_for: Option<String>,
    /// The radio queue ran dry before related tracks arrived; play as soon as they do.
    pub radio_waiting: bool,
    /// Related-tracks fetches in a row that failed or brought nothing new. Fetching stops
    /// at `utils::RADIO_MAX_MISSES`.
    pub radio_misses: u8,
    /// How far back from the end of the chain the next seed is taken; steps back each
    /// time a seed's related tracks were all in the chain already.
    pub radio_seed_back: usize,
    /// Earliest time for the next fetch, after one failed.
    pub radio_retry_at: Option<Instant>,
    /// Set by Shift+Enter on a focused artist row; the loop fetches its station tracks from here.
    pub artist_station_request: Option<Artist>,
    /// Set by the refresh command; the loop refetches the library and feed from here.
    pub refresh_requested: bool,
    /// A refresh is under way; drawn as a notice that stays until it is done.
    pub refreshing: bool,
    pub artist_station_fetch: FetchTask,
    /// Set by Enter in the feed: index of the activity being played; the loop expands from there.
    pub feed_expand_from: Option<usize>,
    pub progress: u64,
    pub tick: f64,
    pub current_playing_index: Option<usize>,
    pub playback_source: PlaybackSource,
    pub shuffle_enabled: bool,
    pub repeat_enabled: bool,
    pub playback_history: Vec<QueuedTrack>,
    pub manual_queue: VecDeque<QueuedTrack>,
    pub auto_queue: VecDeque<usize>,
    pub override_playing: Option<QueuedTrack>,
    pub engagement_queue: VecDeque<Engagement>,
    pub following_tracks_focus: FollowingTracksFocus,
    pub keymap: Keymap,
    pub settings: crate::config::Settings,
    pub theme_name: String,
    pub theme_overrides: Overrides,
    pub theme_picker_visible: bool,
    pub theme_picker_selected: usize,
    /// Theme to restore if the picker is cancelled.
    pub theme_picker_previous: Option<Theme>,
    pub lyrics: LyricsStatus,
    /// Track the lyrics above belong to (or are being fetched for).
    pub lyrics_track_urn: Option<String>,
    /// Key editor (the `?` popup): highlighted action, pending capture, last message.
    pub help_selected: usize,
    /// Which page of the `?` popup is showing (Tab cycles), and the highlighted
    /// row on each of the pages behind the key list.
    pub help_page: HelpPage,
    pub help_settings_selected: usize,
    pub help_eq_selected: usize,
    /// Equaliser gains in dB; `player::eq` holds the copy the audio thread reads.
    pub eq: crate::config::Equalizer,
    /// The action the key editor is capturing a binding for. The keys captured so far
    /// wait in `pending_keys`.
    pub help_capture: Option<crate::keymap::Action>,
    /// Keys of a sequence typed so far (`g` of `g g`) and when the last one arrived.
    /// Fed through `input::helpers::lookup`; the loop drops them after a second.
    pub pending_keys: Vec<crate::keymap::Chord>,
    pub pending_since: Option<Instant>,
    pub help_message: Option<String>,
    /// Notices on screen, oldest first. Added with `toast` / `toast_err`; the loop
    /// drops each when its time is up.
    pub toasts: Vec<super::toast::Toast>,
    /// When SoundCloud's rate limit lifts, while one is in force: the loop copies it in
    /// from `api::rate_limit` on every pass. Nothing is requested before then.
    pub rate_limited_until: Option<DateTime<Local>>,
    /// The track the rate limit kept from starting; it starts when the limit lifts.
    pub held_track: Option<Track>,
    /// `config::Loaded::load_failed`: saving the config is refused while set.
    pub config_load_failed: bool,
    /// Insert mode: keys type into the Search query (Search tab) or the Library
    /// filter (`search_popup_visible`) until Enter/Esc.
    pub search_typing: bool,
    pub queue_visible: bool,
    /// Upcoming tracks scrolled off the top of the queue popup.
    pub queue_scroll: usize,
    pub history_visible: bool,
    pub playlist_picker_visible: bool,
    /// Row in the picker: 0 = "+ New playlist…", then owned playlists in order.
    pub playlist_picker_selected: usize,
    /// `Some` while a new playlist name is being typed.
    pub playlist_picker_title: Option<String>,
    pub playlist_picker_track: Option<Track>,
    /// Visibility chosen in the new-playlist prompt. Private by default.
    pub playlist_picker_public: bool,
    pub confirm: Option<ConfirmAction>,
    /// 0 = Yes, 1 = No.
    pub confirm_selected: usize,
    pub playlist_edit_queue: VecDeque<PlaylistEdit>,
    /// Row in the history popup, 0 = newest.
    pub history_selected: usize,
    pub help_visible: bool,
    /// The command palette, while it is open.
    pub palette: Option<super::palette::PaletteState>,
    /// The setup wizard, while it is running.
    pub wizard: Option<super::wizard::Wizard>,
    /// The one-time "take the tour?" popup for a config that predates the wizard.
    /// Its Yes / No cursor is `confirm_selected`: no other confirm can be open with it.
    pub tour_prompt: bool,
    pub quit_confirm_visible: bool,
    pub quit_confirm_selected: usize,
    /// A Library filter exists (being typed or kept); its box is drawn.
    pub search_popup_visible: bool,
    pub search_query: String,
    pub search_matches: Vec<usize>,
    /// Row and identity (urn / tracks_uri) of the highlighted filtered row as of the last
    /// loop pass, so the highlight can follow that item when the list changes under it.
    pub filter_anchor: Option<(usize, String)>,
    pub visualizer_mode: bool,
    pub visualizer_view: VisualizerMode,
    /// Ramp for held Up/Down, so long lists scroll faster the longer the key is held.
    pub move_accel: MoveAccel,
    pub end_handled_track_urn: Option<String>,
    pub preload_triggered_for_track_urn: Option<String>,
}

/// How many tracks the listening history keeps; the oldest are dropped first.
pub const HISTORY_CAP: usize = 500;
/// How long the Search query must go unedited before its request is sent.
pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(250);

impl AppState {
    /// Whether the main loop should dispatch a search at `now`. Not while the query was
    /// edited less than [`SEARCH_DEBOUNCE`] ago, and never for the search (type and
    /// trimmed query) that was dispatched last.
    pub fn search_due(&mut self, now: Instant) -> bool {
        let typing = self.search_edited_at.is_some_and(|at| now.duration_since(at) < SEARCH_DEBOUNCE);
        if !self.search_needs_fetch || typing {
            return false;
        }
        self.search_needs_fetch = false;
        self.search_edited_at = None;
        let search = (self.selected_searchfilter, self.query.trim().to_string());
        if self.search_last_sent.as_ref() == Some(&search) {
            return false;
        }
        self.search_last_sent = Some(search);
        true
    }

    /// Record a track that has stopped being the one playing. History replays a track on
    /// its own, never the list it came from, so the entry's copy of that list is dropped
    /// rather than kept once per track heard.
    pub fn push_history(&mut self, mut entry: QueuedTrack) {
        entry.tracks_snapshot = None;
        if self.playback_history.len() >= HISTORY_CAP {
            self.playback_history.remove(0);
        }
        self.playback_history.push(entry);
    }

    /// The user started something else: drop an artist station that is still being
    /// asked for or fetched, so its mix cannot take over when it lands seconds later.
    pub fn cancel_artist_station(&mut self) {
        self.artist_station_request = None;
        self.artist_station_fetch.cancel();
    }

    /// Take in the rate limit as it now stands, with one toast when it starts and one
    /// when it lifts. Returns the track that was waiting on it, once it can start.
    pub fn set_rate_limit(&mut self, until: Option<DateTime<Local>>) -> Option<Track> {
        match (self.rate_limited_until, until) {
            (None, Some(at)) => self.toast_err(format!("Rate limited by SoundCloud until {}", at.format("%H:%M:%S"))),
            (Some(_), None) => self.toast("Rate limit lifted"),
            _ => {}
        }
        self.rate_limited_until = until;
        if until.is_some() { None } else { self.held_track.take() }
    }

    /// Whether a new stream has to wait for the rate limit, saying so if it does. Asked
    /// by the keys that would start one: nothing is sent, and what is playing carries on.
    pub fn stream_held(&mut self) -> bool {
        let Some(at) = self.rate_limited_until else { return false };
        self.toast_err(format!("Rate limited · next track starts {}", at.format("%H:%M:%S")));
        true
    }

    /// What the player says while rate limited, with the time left as of `now`.
    pub fn rate_limit_notice(&self, now: DateTime<Local>) -> Option<String> {
        let until = self.rate_limited_until?;
        let left = (until - now).num_seconds().max(0);
        Some(format!(
            "Rate limited by SoundCloud · resumes {} ({}:{:02})",
            until.format("%H:%M:%S"),
            left / 60,
            left % 60
        ))
    }
}

/// What is known about which playlists and albums have any playable track, and the
/// ones the "hide unplayable tracks" setting has taken out of the Library lists.
#[derive(Default)]
pub struct Containers {
    /// `tracks_uri` of every container found to hold no playable track.
    pub none_playable: HashSet<String>,
    /// `tracks_uri` already checked, or being checked now.
    pub probed: HashSet<String>,
    /// Checks in flight.
    pub probing: usize,
    /// Order each container was first seen in, so restored rows go back in place.
    pub seq: std::collections::HashMap<String, usize>,
    pub hidden_playlists: Vec<Playlist>,
    pub hidden_albums: Vec<Album>,
}

/// The rows "hide unplayable tracks" took out of one pane.
#[derive(Default)]
pub struct HiddenTracks {
    /// Which list they came out of (see `filtering::apply_unplayable_filter`). Once the
    /// pane shows a different list they are dropped, not restored.
    pub list: (u64, bool),
    pub rows: Vec<(usize, Track)>,
}

#[derive(Default)]
pub struct AppData {
    pub likes: Vec<Track>,
    pub likes_state: TableState,
    pub liked_track_urns: HashSet<String>,
    pub playlists: Vec<Playlist>,
    pub playlists_state: TableState,
    pub liked_playlist_uris: HashSet<String>,
    pub playlist_tracks: Vec<Track>,
    pub playlist_tracks_state: TableState,
    pub playlist_tracks_uri: Option<String>,
    pub album_tracks: Vec<Track>,
    pub album_tracks_state: TableState,
    pub album_tracks_uri: Option<String>,
    pub following_tracks: Vec<Track>,
    pub following_tracks_state: TableState,
    pub following_tracks_user_urn: Option<String>,
    pub following_likes_tracks: Vec<Track>,
    pub following_likes_state: TableState,
    pub following_likes_user_urn: Option<String>,
    pub playback_tracks: Vec<Track>,
    pub playback_playlist_uri: Option<String>,
    pub playback_album_uri: Option<String>,
    pub playback_following_user_urn: Option<String>,
    pub albums: Vec<Album>,
    pub albums_state: TableState,
    pub liked_album_uris: HashSet<String>,
    pub following: Vec<Artist>,
    pub following_state: TableState,
    pub followed_user_urns: HashSet<String>,
    pub search_tracks: Vec<Track>,
    pub search_tracks_state: TableState,
    pub search_playlists: Vec<Playlist>,
    pub search_playlists_state: TableState,
    pub search_playlist_tracks: Vec<Track>,
    pub search_playlist_tracks_state: TableState,
    pub search_playlist_tracks_uri: Option<String>,
    pub search_albums: Vec<Album>,
    pub search_albums_state: TableState,
    pub search_album_tracks: Vec<Track>,
    pub search_album_tracks_state: TableState,
    pub search_album_tracks_uri: Option<String>,
    pub search_people: Vec<Artist>,
    pub search_people_state: TableState,
    pub search_people_tracks: Vec<Track>,
    pub search_people_tracks_state: TableState,
    pub search_people_tracks_user_urn: Option<String>,
    pub search_people_likes_tracks: Vec<Track>,
    pub search_people_likes_state: TableState,
    pub search_people_likes_user_urn: Option<String>,
    pub feed: Vec<Activity>,
    pub feed_state: TableState,
    pub feed_tracks: Vec<Track>,
    pub feed_tracks_state: TableState,
    pub feed_tracks_key: Option<String>,
    /// Rows taken out by the "hide unplayable tracks" setting, each with the index it
    /// held in its full list, so switching the setting back off puts them back where
    /// they were. One slot per pane, in the order `filtering::apply_unplayable_filter`
    /// lists them.
    pub hidden_tracks: Vec<HiddenTracks>,
    pub hidden_feed: Vec<(usize, Activity)>,
    /// Playlists and albums with nothing playable in them (see `filtering::apply_container_filter`).
    pub containers: Containers,
    /// Lists whose first page has not arrived yet, by `api::List`: an empty one of
    /// these is not known to be empty.
    pub loading: [bool; 5],
    /// Bumped each time Likes start over, so rows hidden from the old list are dropped.
    pub likes_epoch: u64,
    /// Lists a refresh is refetching, by `api::List`, each with the row count its
    /// fresh copy in `staged` must reach before it is swapped in.
    pub refreshing: [Option<usize>; 5],
    pub staged: Staged,
}

/// Fresh pages of the lists being refreshed, kept off screen until swapped in.
#[derive(Default)]
pub struct Staged {
    pub likes: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub albums: Vec<Album>,
    pub following: Vec<Artist>,
    pub feed: Vec<Activity>,
}

impl AppData {
    /// What the app starts with: nothing, and every list still to be fetched. Launch
    /// makes no request; first pages arrive like any other page.
    pub fn loading() -> Self {
        Self { loading: [true; 5], ..Self::default() }
    }

    /// A refresh begins: every list in `lists` is fetched again from its first page,
    /// off screen, and takes the place of the one on show once it is as long (or has
    /// ended). Nothing on screen changes until then.
    pub fn start_refresh(&mut self, lists: &[List]) {
        self.staged = Staged::default();
        for &list in lists {
            let shown = match list {
                List::Likes => self.likes.len(),
                List::Playlists => self.playlists.len(),
                List::Albums => self.albums.len(),
                List::Following => self.following.len(),
                List::Feed => self.feed.len(),
            };
            // ponytail: counts the rows on show, not the ones "hide unplayable" took
            // out, so a refreshed list can come back a few rows short of where it was
            // paged to. It pages on as usual once it is on screen.
            self.refreshing[list as usize] = Some(shown);
        }
    }

    /// A page of `list` settled, with `more` to come or not. Mid-refresh, swaps the
    /// fresh rows in if there are enough of them. Returns whether the refresh of
    /// `list` still needs pages.
    pub fn refresh_settled(&mut self, list: List, more: bool) -> bool {
        let Some(target) = self.refreshing[list as usize] else { return false };
        let staged = &mut self.staged;
        let have = match list {
            List::Likes => staged.likes.len(),
            List::Playlists => staged.playlists.len(),
            List::Albums => staged.albums.len(),
            List::Following => staged.following.len(),
            List::Feed => staged.feed.len(),
        };
        if more && have < target {
            return true;
        }
        self.refreshing[list as usize] = None;
        match list {
            List::Likes => {
                self.likes.clear();
                self.liked_track_urns.clear();
                self.likes_epoch += 1;
                let rows = std::mem::take(&mut staged.likes);
                self.add_likes(rows);
            }
            List::Playlists => {
                self.playlists.clear();
                self.liked_playlist_uris.clear();
                self.containers.hidden_playlists.clear();
                let rows = std::mem::take(&mut staged.playlists);
                self.add_playlists(rows);
            }
            List::Albums => {
                self.albums.clear();
                self.liked_album_uris.clear();
                self.containers.hidden_albums.clear();
                let rows = std::mem::take(&mut staged.albums);
                self.add_albums(rows);
            }
            List::Following => {
                self.following.clear();
                self.followed_user_urns.clear();
                let rows = std::mem::take(&mut staged.following);
                self.add_following(rows);
            }
            List::Feed => {
                self.feed.clear();
                self.hidden_feed.clear();
                let rows = std::mem::take(&mut staged.feed);
                self.add_feed(rows);
            }
        }
        false
    }

    /// A page of each list: its rows, and what marks them liked or followed. Mid-refresh
    /// the page is held back instead (see `start_refresh`).
    pub fn add_likes(&mut self, page: Vec<Track>) {
        if self.refreshing[List::Likes as usize].is_some() {
            return self.staged.likes.extend(page);
        }
        self.liked_track_urns.extend(page.iter().map(|t| t.track_urn.clone()));
        self.likes.extend(page);
    }

    pub fn add_playlists(&mut self, page: Vec<Playlist>) {
        if self.refreshing[List::Playlists as usize].is_some() {
            return self.staged.playlists.extend(page);
        }
        self.liked_playlist_uris.extend(page.iter().filter(|p| !p.is_owned).map(|p| p.tracks_uri.clone()));
        self.playlists.extend(page);
    }

    pub fn add_albums(&mut self, page: Vec<Album>) {
        if self.refreshing[List::Albums as usize].is_some() {
            return self.staged.albums.extend(page);
        }
        self.liked_album_uris.extend(page.iter().map(|a| a.tracks_uri.clone()));
        self.albums.extend(page);
    }

    pub fn add_following(&mut self, page: Vec<Artist>) {
        if self.refreshing[List::Following as usize].is_some() {
            return self.staged.following.extend(page);
        }
        self.followed_user_urns.extend(page.iter().map(|a| a.urn.clone()));
        self.following.extend(page);
    }

    pub fn add_feed(&mut self, page: Vec<Activity>) {
        if self.refreshing[List::Feed as usize].is_some() {
            return self.staged.feed.extend(page);
        }
        self.feed.extend(page);
    }
}

pub const TAB_TITLES: [&str; 3] = ["Library", "Search", "Feed"];
pub const SUBTAB_TITLES: [&str; 4] = ["Likes", "Playlists", "Albums", "Following"];
pub const SEARCHFILTERS: [&str; 4] = ["Tracks", "Albums", "Playlists", "People"];

/// The tabs the user can reach. Feed is the last one, so hiding it is a shorter slice.
pub fn visible_tabs(state: &AppState) -> &'static [&'static str] {
    if state.settings.hide_feed_tab {
        &TAB_TITLES[..2]
    } else {
        &TAB_TITLES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refresh: the rows on show stay until the fresh list is as long, or has ended.
    #[test]
    fn a_refreshed_list_is_swapped_in_whole() {
        let artist = |urn: &str| Artist { name: String::new(), urn: urn.to_string(), permalink_url: String::new() };
        let urns = |data: &AppData| data.following.iter().map(|a| a.urn.clone()).collect::<Vec<_>>().join(" ");
        let mut data = AppData::default();
        data.add_following(vec![artist("old1"), artist("old2"), artist("old3")]);
        data.start_refresh(&[List::Following]);
        data.add_following(vec![artist("a"), artist("b")]);
        assert!(data.refresh_settled(List::Following, true), "two of three: another page");
        assert_eq!(urns(&data), "old1 old2 old3");
        data.add_following(vec![artist("c"), artist("d")]);
        assert!(!data.refresh_settled(List::Following, true));
        assert_eq!(urns(&data), "a b c d");
        assert!(!data.followed_user_urns.contains("old1") && data.followed_user_urns.contains("d"));
        // Back to normal: pages are appended.
        data.add_following(vec![artist("e")]);
        assert!(!data.refresh_settled(List::Following, true));
        assert_eq!(urns(&data), "a b c d e");
        // A list that got shorter swaps when it ends.
        data.start_refresh(&[List::Following]);
        data.add_following(vec![artist("z")]);
        assert!(!data.refresh_settled(List::Following, false));
        assert_eq!(urns(&data), "z");
    }

    /// #55: one toast when the rate limit starts and one when it lifts, however many
    /// loop passes come between; a key that would start a stream gets a toast and a
    /// refusal; the track the limit held is handed back when it lifts.
    #[test]
    fn the_rate_limit_is_announced_once_each_way_and_holds_new_streams() {
        use chrono::TimeZone;
        let mut state = AppState::default();
        let until = Local.with_ymd_and_hms(2026, 9, 4, 14, 32, 10).unwrap();
        let said = |state: &AppState| state.toasts.iter().map(|t| t.msg.clone()).collect::<Vec<_>>();

        assert!(state.set_rate_limit(None).is_none() && !state.stream_held());
        assert!(state.toasts.is_empty() && state.rate_limit_notice(until).is_none());

        state.held_track = Some(crate::tui::render::testkit::track(7, "Held"));
        for _ in 0..3 {
            assert!(state.set_rate_limit(Some(until)).is_none(), "held for as long as the limit is");
        }
        assert_eq!(said(&state), ["Rate limited by SoundCloud until 14:32:10"]);
        assert!(state.stream_held() && state.stream_held());
        assert_eq!(said(&state)[1..], ["Rate limited · next track starts 14:32:10"], "said once, then renewed");

        let notice = |secs_before| state.rate_limit_notice(until - chrono::Duration::seconds(secs_before)).unwrap();
        assert_eq!(notice(135), "Rate limited by SoundCloud · resumes 14:32:10 (2:15)");
        assert_eq!(notice(3_725), "Rate limited by SoundCloud · resumes 14:32:10 (62:05)");
        assert_eq!(notice(-4), "Rate limited by SoundCloud · resumes 14:32:10 (0:00)");

        assert_eq!(state.set_rate_limit(None).map(|t| t.title), Some("Held".to_string()), "starts at T");
        assert!(state.set_rate_limit(None).is_none() && !state.stream_held());
        assert_eq!(said(&state)[2..], ["Rate limit lifted"]);
    }

    /// T11: a refused like or follow is taken back and reported, not left looking done.
    #[test]
    fn engagement_failure_rolls_back_and_toasts() {
        use crate::tui::logic::toast::ToastKind;
        let mut state = AppState::default();
        let mut data = AppData::default();
        let artist = Artist { name: "Someone".into(), urn: "soundcloud:users:7".into(), permalink_url: String::new() };
        // What the follow key does, then the server saying no.
        data.followed_user_urns.insert(artist.urn.clone());
        Engagement::FollowUser { artist: artist.clone(), user_id: 7 }.failed("403 Forbidden", &mut state, &mut data);
        assert!(data.followed_user_urns.is_empty() && data.following.is_empty());
        let toast = state.toasts.last().unwrap();
        assert_eq!((toast.kind, toast.msg.as_str()), (ToastKind::Err, "Follow failed: 403 Forbidden"));
        // A refused unfollow or unlike puts the item back.
        Engagement::UnfollowUser { urn: artist.urn.clone(), user_id: 7 }.failed("offline", &mut state, &mut data);
        assert!(data.followed_user_urns.contains(&artist.urn));
        Engagement::UnlikeTrack { track_urn: "soundcloud:tracks:1".into(), track_id: 1 }.failed("offline", &mut state, &mut data);
        assert!(data.liked_track_urns.contains("soundcloud:tracks:1"));
        assert_eq!(state.toasts.last().unwrap().msg, "Unlike failed: offline");
    }

    /// S2: first pages arrive like any other page, and mark what is liked and followed
    /// just as the lists fetched before launch used to.
    #[test]
    fn pages_build_the_liked_and_followed_sets() {
        use crate::tui::render::testkit::{albums, people, playlists, tracks};
        let mut data = AppData::loading();
        assert!(data.likes.is_empty() && data.loading.iter().all(|&l| l));

        let (likes, mut lists, records, friends) = (tracks(0, "Song", 3), playlists("List", 3), albums("Album", 2), people("Friend", 2));
        lists[0].is_owned = true;
        lists[1].is_owned = false;
        lists[2].is_owned = false;
        // Two pages of likes, one of everything else.
        data.add_likes(likes[..2].to_vec());
        data.add_likes(likes[2..].to_vec());
        data.add_playlists(lists.clone());
        data.add_albums(records.clone());
        data.add_following(friends.clone());

        let set = |it: Vec<String>| it.into_iter().collect::<HashSet<_>>();
        assert_eq!(data.likes.len(), 3);
        assert_eq!(data.liked_track_urns, set(likes.iter().map(|t| t.track_urn.clone()).collect()));
        assert_eq!(data.playlists.len(), 3);
        assert_eq!(data.liked_playlist_uris, set(lists[1..].iter().map(|p| p.tracks_uri.clone()).collect()), "not the user's own");
        assert_eq!(data.liked_album_uris, set(records.iter().map(|a| a.tracks_uri.clone()).collect()));
        assert_eq!(data.followed_user_urns, set(friends.iter().map(|a| a.urn.clone()).collect()));
    }

    /// T19: history is capped and its entries do not each carry the whole playing list.
    #[test]
    fn history_drops_the_oldest_entries_and_does_not_keep_track_lists() {
        let mut state = AppState::default();
        let list: Vec<Track> = (0..3)
            .map(|i| Track {
                title: String::new(),
                artists: String::new(),
                duration: String::new(),
                duration_ms: 0,
                playback_count: String::new(),
                artwork_url: String::new(),
                access: String::new(),
                track_urn: i.to_string(),
                permalink_url: String::new(),
            })
            .collect();
        for i in 0..HISTORY_CAP + 2 {
            let mut track = list[0].clone();
            track.track_urn = i.to_string();
            state.push_history(QueuedTrack::new(PlaybackSource::Radio, 0, &track, Some(&list), None, None, None, false));
        }
        assert_eq!(state.playback_history.len(), HISTORY_CAP);
        assert_eq!(state.playback_history[0].track.track_urn, "2", "the oldest two went");
        assert_eq!(state.playback_history.last().unwrap().track.track_urn, (HISTORY_CAP + 1).to_string());
        assert!(state.playback_history.iter().all(|e| e.tracks_snapshot.is_none()));
    }

    /// Identity, not position: each parent item has its own cursor in the child pane.
    #[test]
    fn child_cursor_is_remembered_per_parent() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut state = AppState::default();
        let mut data = AppData::default();
        let rows = |n: usize| -> Vec<Track> {
            let track = |i| Track {
                title: format!("t{i}"),
                artists: String::new(),
                duration: String::new(),
                duration_ms: 0,
                playback_count: String::new(),
                artwork_url: String::new(),
                access: String::new(),
                track_urn: format!("soundcloud:tracks:{i}"),
                permalink_url: String::new(),
            };
            (0..n).map(track).collect()
        };
        // One pass of the loop over Library › Playlists with playlist `uri` selected.
        let pass = |state: &mut AppState, data: &mut AppData, uri: Option<&str>| {
            state.playlist_tracks_fetch.refetch(
                PaneId::PlaylistTracks,
                &mut state.child_cursors,
                &mut data.playlist_tracks,
                &mut data.playlist_tracks_state,
                &mut data.playlist_tracks_uri,
                &mut state.selected_playlist_track_row,
                uri.map(str::to_string),
                |_, _| rt.spawn(async {}),
            )
        };

        // Playlist A: its rows arrive, the cursor goes to row 5.
        assert!(pass(&mut state, &mut data, Some("a")));
        data.playlist_tracks = rows(10);
        assert!(!pass(&mut state, &mut data, Some("a")));
        state.selected_playlist_track_row = 5;
        // Playlist B starts at the top, and gets its own cursor.
        assert!(pass(&mut state, &mut data, Some("b")));
        assert_eq!((state.selected_playlist_track_row, data.playlist_tracks.len()), (0, 0));
        data.playlist_tracks = rows(4);
        pass(&mut state, &mut data, Some("b"));
        assert_eq!(state.selected_playlist_track_row, 0);
        state.selected_playlist_track_row = 2;
        // Back to A: row 0 while loading, row 5 once its rows are in.
        assert!(pass(&mut state, &mut data, Some("a")));
        assert_eq!(state.selected_playlist_track_row, 0);
        pass(&mut state, &mut data, Some("a"));
        assert_eq!(state.selected_playlist_track_row, 0, "nothing to restore onto yet");
        data.playlist_tracks = rows(10);
        pass(&mut state, &mut data, Some("a"));
        assert_eq!(state.selected_playlist_track_row, 5);
        assert_eq!(data.playlist_tracks_state.selected(), Some(5));
        // Restored once: the cursor is the user's again afterwards.
        state.selected_playlist_track_row = 7;
        pass(&mut state, &mut data, Some("a"));
        assert_eq!(state.selected_playlist_track_row, 7);

        // Leaving before the rows arrive does not forget where the cursor was.
        pass(&mut state, &mut data, Some("b"));
        pass(&mut state, &mut data, Some("a"));
        pass(&mut state, &mut data, Some("b"));
        data.playlist_tracks = rows(4);
        pass(&mut state, &mut data, Some("b"));
        assert_eq!(state.selected_playlist_track_row, 2);
        pass(&mut state, &mut data, Some("a"));
        data.playlist_tracks = rows(10);
        pass(&mut state, &mut data, Some("a"));
        assert_eq!(state.selected_playlist_track_row, 7);
        // A list that came back shorter clamps the remembered row.
        pass(&mut state, &mut data, Some("b"));
        pass(&mut state, &mut data, Some("a"));
        data.playlist_tracks = rows(3);
        pass(&mut state, &mut data, Some("a"));
        assert_eq!(state.selected_playlist_track_row, 2);
        // Nothing selected clears the pane; the cursor is still on file for later.
        assert!(pass(&mut state, &mut data, None));
        assert_eq!((state.selected_playlist_track_row, data.playlist_tracks_uri.clone()), (0, None));
        assert_eq!(state.child_cursors.get(&(PaneId::PlaylistTracks, "a".to_string())), Some(&2));
        // Another pane's cursor for the same key is its own.
        assert_eq!(state.child_cursors.get(&(PaneId::SearchPlaylistTracks, "a".to_string())), None);
    }

    #[test]
    fn held_movement_key_ramps_then_resets() {
        let mut accel = MoveAccel::default();
        let t0 = Instant::now();
        let press = |accel: &mut MoveAccel, dir, ms: u64| {
            accel.step_rows(PaneId::Likes, dir, t0 + Duration::from_millis(ms))
        };
        // Full speed is reached RAMP_DELAY + RAMP_SPAN after the run starts.
        let to_max = (RAMP_DELAY + RAMP_SPAN).as_millis() as u64;

        // A tap, and the start of a hold, move a single row.
        assert_eq!(press(&mut accel, 1, 0), 1);
        assert_eq!(press(&mut accel, 1, 100), 1);

        // Keep the repeats coming at 50ms: the step ramps up and tops out at MAX_STEP.
        let rows: Vec<usize> = (150..=to_max).step_by(50).map(|ms| press(&mut accel, 1, ms)).collect();
        assert!(rows.windows(2).all(|w| w[0] <= w[1]), "not monotonic: {rows:?}");
        assert!(rows.iter().any(|&r| r > 1 && r < MAX_STEP), "no ramp: {rows:?}");
        assert_eq!(rows.last(), Some(&MAX_STEP));
        // The grace period really is one: a hold shorter than RAMP_DELAY never speeds up.
        let mut grace = MoveAccel::default();
        let grace_rows: Vec<usize> = (0..=RAMP_DELAY.as_millis() as u64)
            .step_by(50)
            .map(|ms| grace.step_rows(PaneId::Likes, 1, t0 + Duration::from_millis(ms)))
            .collect();
        assert!(grace_rows.iter().all(|&r| r == 1), "accelerated too early: {grace_rows:?}");

        // Letting go (a gap longer than HOLD_GAP) drops back to single rows...
        let released = to_max + HOLD_GAP.as_millis() as u64 + 1;
        assert_eq!(press(&mut accel, 1, released), 1);
        // ...and so does reversing direction mid-hold.
        let resumed = released + 50;
        let rows: Vec<usize> = (resumed..=resumed + to_max)
            .step_by(50)
            .map(|ms| press(&mut accel, 1, ms))
            .collect();
        assert_eq!(rows.last(), Some(&MAX_STEP));
        let reversed = resumed + to_max + 50;
        assert_eq!(press(&mut accel, -1, reversed), 1);

        // A different cursor starts its own run, and coming back starts the first one over.
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut lane_ms = reversed;
        for _ in 0..((to_max / 50) + 2) {
            accel.step_rows(PaneId::Playlists, 1, at(lane_ms));
            lane_ms += 50;
        }
        assert_eq!(accel.step_rows(PaneId::Playlists, 1, at(lane_ms)), MAX_STEP);
        assert_eq!(accel.step_rows(PaneId::PlaylistTracks, 1, at(lane_ms + 50)), 1);
        assert_eq!(accel.step_rows(PaneId::Playlists, 1, at(lane_ms + 100)), 1);
    }
}
