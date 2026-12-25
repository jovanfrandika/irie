//! TUI application state, input handling and background work.

use crate::api::{
    Album, Api, Artist, Audiobook, Device, PlaybackState, Playlist, Queue, Show, TimeRange, Track,
    User,
};
use crate::explore::{self, List};
use crate::history::{self, Play, Range};
use crate::i18n::{tr, trf};
use crate::visualizer::{self, Analyzer, FFT_SIZE};
use crate::webplayer::{SpeakerEvent, WebSpeaker};
use anyhow::Result;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::widgets::TableState;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    Now,
    Explore,
    Library,
    Search,
    Queue,
    Profile,
    Podcasts,
    Audiobooks,
}

impl Tab {
    pub const ALL: [Tab; 8] = [
        Tab::Profile,
        Tab::Now,
        Tab::Explore,
        Tab::Library,
        Tab::Search,
        Tab::Queue,
        Tab::Podcasts,
        Tab::Audiobooks,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Tab::Now => "Now Playing",
            Tab::Explore => "Explore",
            Tab::Library => "Library",
            Tab::Search => "Search",
            Tab::Queue => "Queue",
            Tab::Profile => "Profile",
            Tab::Podcasts => "Podcasts",
            Tab::Audiobooks => "Audiobooks",
        }
    }
    /// For narrow terminals.
    pub fn short_title(self) -> &'static str {
        match self {
            Tab::Now => "Now",
            Tab::Audiobooks => "Books",
            t => t.title(),
        }
    }
    /// The number key that opens it.
    pub fn number(self) -> usize {
        self.index() + 1
    }
    fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
pub enum Item {
    Liked,
    Playlist(Playlist),
    Track(Track),
    Album(Album),
    Artist(Artist),
    Show(Show),
    Book(Audiobook),
}

/// How to start playback from a track list.
#[derive(Debug, Clone)]
pub enum PlayCtx {
    /// A playlist or album URI; tracks play in that context.
    Context(String),
    /// A plain list of tracks.
    Uris,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Liked,
    Playlist,
    Album,
    Artist,
    Show,
    Book,
    /// A list irie put together for the Explore tab.
    Mix,
}

impl PageKind {
    pub fn label(self) -> &'static str {
        match self {
            PageKind::Liked | PageKind::Playlist => "PLAYLIST",
            PageKind::Album => "ALBUM",
            PageKind::Artist => "ARTIST",
            PageKind::Show => "PODCAST",
            PageKind::Book => "AUDIOBOOK",
            PageKind::Mix => "EXPLORE",
        }
    }
}

/// A browsable page: a playlist, an album or an artist.
pub struct Page {
    pub kind: PageKind,
    /// The page's Spotify URI ("liked" for Liked Songs); also its identity.
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub rows: Vec<Item>,
    pub state: TableState,
    pub loading: bool,
}

impl Page {
    fn new(kind: PageKind, key: String, title: String, subtitle: String) -> Self {
        Self {
            kind,
            key,
            title,
            subtitle,
            rows: vec![],
            state: TableState::default(),
            loading: true,
        }
    }

    pub fn selected(&self) -> Option<&Item> {
        self.state.selected().and_then(|i| self.rows.get(i))
    }

    fn tracks(&self) -> Vec<Track> {
        self.rows
            .iter()
            .filter_map(|r| {
                if let Item::Track(t) = r {
                    Some(t.clone())
                } else {
                    None
                }
            })
            .collect()
    }
}

/// The lists on the Profile tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Pane {
    Artists,
    #[default]
    Tracks,
    Recent,
}

impl Pane {
    fn step(self, forward: bool) -> Self {
        match (self, forward) {
            (Pane::Artists, true) | (Pane::Recent, false) => Pane::Tracks,
            (Pane::Tracks, true) | (Pane::Artists, false) => Pane::Recent,
            (Pane::Recent, true) | (Pane::Tracks, false) => Pane::Artists,
        }
    }
}

/// The form for saving a stretch of listening as a playlist.
pub struct SaveForm {
    /// From, to, playlist name.
    pub fields: [String; 3],
    pub focus: usize,
    /// Recorded plays; `None` until they load.
    pub plays: Option<Vec<Play>>,
    pub busy: bool,
}

impl SaveForm {
    pub const LABELS: [&'static str; 3] = ["From", "To", "Playlist"];

    pub fn range(&self) -> Result<Range> {
        Range::parse(&self.fields[0], &self.fields[1], chrono::Local::now())
    }
}

pub enum Msg {
    /// A repeat, shuffle or volume request finished; `Some` says why it failed.
    RepeatSent(Option<String>),
    ShuffleSent(Option<String>),
    VolumeSent(Option<String>),
    /// A seek finished; `Some` says why it failed.
    SeekSent(Option<String>),
    /// Recorded plays, for the open form.
    Plays(Vec<Play>),
    /// A playlist was saved, or it failed (the form stays open).
    Saved(std::result::Result<String, String>),
    Playback(Option<PlaybackState>),
    Me(User),
    Counts(crate::api::LibraryCounts),
    Playlists(Vec<Playlist>),
    Page {
        key: String,
        subtitle: Option<String>,
        rows: Vec<Item>,
    },
    Shows(Vec<Show>),
    Books(Vec<Audiobook>),
    Cover(Option<crate::theme::Palette>),
    Search(Vec<Item>),
    Queue(Queue),
    Top {
        artists: Vec<Artist>,
        tracks: Vec<Track>,
        recent: Vec<Track>,
    },
    Devices(Vec<Device>),
    RefreshSoon,
    /// Whether a song is in Liked Songs; true if the user just changed it.
    Liked(String, bool, bool),
    /// A playlist was created or added to, or why it wasn't.
    PlaylistDone(std::result::Result<String, String>),
    /// A song from irie's list went to Spotify, or why it didn't.
    HandedOver(std::result::Result<(), (Box<Track>, String)>),
    Lyrics {
        uri: String,
        /// The pick it was looked up with, if any.
        bound: Option<i64>,
        lyrics: Option<crate::lyrics::Lyrics>,
    },
    /// Search results for the lyrics picker, for a query.
    LyricsFound(
        String,
        std::result::Result<Vec<crate::lyrics::Found>, String>,
    ),
    Info(String),
    Error(String),
    Speaker(SpeakerEvent),
    /// irie's player was started again.
    PlayerStarted(std::result::Result<Arc<WebSpeaker>, String>),
    /// Whether Spotify still lists irie's player; `None` if it couldn't say.
    PlayerListed(Option<bool>),
    /// A newer irie.
    Update(Option<String>),
}

pub struct App {
    pub api: Api,
    pub speaker: Option<Arc<WebSpeaker>>,
    pub device_id: Option<String>,
    pub device_name: String,
    tx: UnboundedSender<Msg>,
    /// How to start irie's player again, and when to.
    player_spec: Option<crate::webplayer::Spec>,
    watch: crate::player::Watch,
    player_file: Option<std::path::PathBuf>,
    /// Wall-clock time of the last poll: a jump means the computer slept.
    last_wall: SystemTime,
    /// A newer version than this one, and one whose banner was hidden.
    pub update: Option<String>,
    pub update_hidden: Option<String>,
    pub update_file: Option<std::path::PathBuf>,
    update_asked: Option<SystemTime>,
    /// Copy this song's lyrics once they're here.
    copy_when_loaded: Option<String>,
    pub running: bool,
    pub tab: Tab,
    pub help: bool,

    pub playback: Option<PlaybackState>,
    playback_at: Instant,
    seek: SeekControl,

    pub me: Option<User>,
    pub counts: Option<crate::api::LibraryCounts>,
    pub top_range: TimeRange,
    pub top_artists: Vec<Artist>,
    pub top_tracks: Vec<Track>,
    pub recent: Vec<Track>,
    /// The Profile list that keys act on.
    pub pane: Pane,
    pub artists_state: TableState,
    pub profile_state: TableState,
    pub recent_state: TableState,

    pub explore_state: TableState,
    /// Where Explore lists are kept between runs.
    pub explore_file: Option<std::path::PathBuf>,

    pub library: Vec<Item>,
    pub library_state: TableState,
    pub pages: std::collections::HashMap<Tab, Vec<Page>>,

    /// Podcasts you follow; `None` until they load.
    pub shows: Option<Vec<Show>>,
    pub shows_state: TableState,
    shows_requested: bool,
    /// Audiobooks saved in Spotify; `None` until they load.
    pub books: Option<Vec<Audiobook>>,
    pub books_state: TableState,
    books_requested: bool,
    /// The locked chapter last explained; enter again tries it anyway.
    locked_warned: Option<String>,

    pub search_input: String,
    pub search_editing: bool,
    pub search_results: Vec<Item>,
    pub search_state: TableState,
    pub searching: bool,

    pub queue: Option<Queue>,
    pub queue_state: TableState,
    pub up_next: crate::queue::UpNext,
    /// The song that came up last.
    last_up: String,
    /// Waiting for Spotify to line up a song to skip to.
    switching: bool,

    pub devices: Option<(Vec<Device>, TableState)>,
    pub save_form: Option<SaveForm>,
    /// Digits typed so far for an exact volume (`V`).
    pub volume_input: Option<String>,
    volume: Choice<u8>,
    repeat: Choice<&'static str>,
    shuffle: Choice<bool>,
    /// The last frame of 3D cats, and when it was drawn.
    pub cats_cache: std::cell::RefCell<Option<(u64, ratatui::buffer::Buffer)>>,
    /// Where to save the volume of irie's own player, and what to start it at.
    pub config_file: Option<std::path::PathBuf>,
    pub start_volume: Option<u8>,
    /// A volume for irie's own player, to save once it's been sent.
    volume_to_save: Option<u8>,
    /// Where plays are recorded; `None` when history is off.
    pub history_file: Option<std::path::PathBuf>,
    last_history: Option<Instant>,

    pub status: Option<(String, bool, Instant)>,
    pub analyzer: Analyzer,
    pub viz_mode: visualizer::Mode,
    /// When irie started, for animations that follow time.
    started: Instant,
    pub engine_error: Option<String>,
    pub viz_bands: usize,
    autoconnected: bool,
    autoconnect: bool,
    playback_loaded: bool,
    last_poll: Instant,
    profile_loaded: bool,
    /// Why the web player's audio can't be visualized, if it can't.
    pub capture_problem: Option<String>,
    /// Cover whose colors the auto theme last asked for.
    cover_url: Option<String>,
    /// Last state sent to the Touch Bar.
    touch_bar_state: Option<String>,
    /// When the position was last sent along, and what it was: to send it
    /// again only when it drifts (a seek), not every second.
    controls_progress: Option<(Instant, u64, bool)>,
    /// Show lyrics instead of the visualizer on Now Playing.
    pub show_lyrics: bool,
    /// Show the transcript instead of the visualizer during podcasts.
    pub show_transcript: bool,
    /// Scroll position in text that does not follow the audio (notes).
    pub text_scroll: i32,
    /// When the words were last scrolled by hand.
    scrolled_at: Option<Instant>,
    /// Synced lyrics keep the current line in view (`f` turns it off).
    pub lyrics_follow: bool,
    /// The line held in view while not following.
    pub held_line: Option<usize>,
    /// Lyrics the user picked for songs, and where they're kept.
    pub lyrics_bindings: crate::lyrics::Bindings,
    lyrics_file: Option<std::path::PathBuf>,
    /// The "find lyrics" popup (`F`).
    pub picker: Option<LyricsPicker>,
    pub playlist_picker: Option<PlaylistPicker>,
    /// Where the last frame had double-width characters.
    pub wide: Vec<(u16, u16, String)>,
    /// Whether songs are in Liked Songs, as far as irie has asked.
    pub liked: std::collections::HashMap<String, bool>,
    liked_asked: Option<String>,
    /// Last track whose lookup failed (not retried until it changes or L).
    lyrics_failed: Option<String>,
    /// Lyrics per track URI; `None` while loading or after a failed lookup.
    pub lyrics: std::collections::HashMap<String, Option<crate::lyrics::Lyrics>>,
}

/// The "add to a playlist" popup (`m`), also used to create one (`C`).
pub struct PlaylistPicker {
    /// The song to add; `None` just creates a playlist.
    pub track: Option<Track>,
    /// Playlists that take songs from the user.
    pub lists: Vec<Playlist>,
    /// Row 0 is "New playlist…".
    pub state: TableState,
    /// Typing the new playlist's name.
    pub name: Option<String>,
    pub busy: bool,
}

/// Songs and episodes can be saved; chapters and local files can't.
fn can_save(t: &Track) -> bool {
    !t.is_chapter()
        && ["spotify:track:", "spotify:episode:"]
            .iter()
            .any(|p| t.uri.starts_with(p))
}

/// Searching LRCLIB for the right lyrics for a song.
pub struct LyricsPicker {
    pub uri: String,
    /// The song's length, to show how close each result is.
    pub secs: u64,
    pub query: String,
    /// The query the results are for.
    pub searched: String,
    /// `None` while searching.
    pub results: Option<Vec<crate::lyrics::Found>>,
    pub state: TableState,
    /// The song already has lyrics picked: offer to go back to automatic.
    pub bound: bool,
}

impl LyricsPicker {
    /// Rows: the results, then "automatic" if the song has a pick.
    pub fn rows(&self) -> usize {
        self.results.as_ref().map_or(0, Vec::len) + self.bound as usize
    }
}

/// Where the user last seeked to, and whether Spotify has been told.
#[derive(Default)]
struct SeekControl {
    /// The position chosen, and when.
    target: Option<(u64, Instant)>,
    sending: bool,
    /// Seeked again while a request was out.
    again: bool,
    /// The track it was for.
    uri: String,
}

impl SeekControl {
    const HOLD: Duration = Duration::from_secs(4);
    /// A report this close to where we expect to be means the seek landed.
    const CLOSE_MS: u64 = 1_500;

    /// Where playback should be now, while that's still fresher than what
    /// Spotify reports.
    fn expected(&self, playing: bool) -> Option<u64> {
        let (ms, at) = self
            .target
            .filter(|(_, at)| self.sending || at.elapsed() < Self::HOLD)?;
        Some(
            ms + if playing {
                at.elapsed().as_millis() as u64
            } else {
                0
            },
        )
    }
}

/// What the user last chose for something Spotify keeps (volume, repeat,
/// shuffle), and whether Spotify has been told.
struct Choice<T> {
    /// For the volume: whose.
    device: Option<String>,
    chosen: Option<(T, Instant)>,
    sending: Option<T>,
}

enum Settled<T> {
    /// Nothing chosen, or Spotify agrees.
    Done,
    /// Show the choice meanwhile.
    Waiting(T),
    /// Spotify said yes and didn't do it.
    Ignored,
}

impl<T> Default for Choice<T> {
    fn default() -> Self {
        Self {
            device: None,
            chosen: None,
            sending: None,
        }
    }
}

impl<T: Copy + PartialEq> Choice<T> {
    const HOLD: Duration = Duration::from_secs(4);

    /// Returns true if a request should start now.
    fn choose(&mut self, v: T) -> bool {
        self.chosen = Some((v, Instant::now()));
        self.sending.is_none()
    }

    fn start(&mut self) -> Option<T> {
        self.sending = self.chosen.map(|(v, _)| v);
        self.sending
    }

    /// Returns true if it changed again while sending.
    fn finish(&mut self) -> bool {
        let sent = self.sending.take();
        self.chosen.is_some_and(|(v, _)| Some(v) != sent)
    }

    /// Whether Spotify's report agrees with the choice yet. Its own player
    /// can take 15 seconds to change repeat or shuffle.
    fn settle(&mut self, reported: T) -> Settled<T> {
        let Some((v, at)) = self.chosen else {
            return Settled::Done;
        };
        // The report may be older than the request.
        if self.sending.is_some() || at.elapsed() < Self::HOLD {
            return Settled::Waiting(v);
        }
        if v != reported && at.elapsed() < Duration::from_secs(20) {
            return Settled::Waiting(v);
        }
        self.chosen = None;
        if v == reported {
            Settled::Done
        } else {
            Settled::Ignored
        }
    }

    /// The value to show instead of what Spotify reports, if still fresh.
    fn held(&self) -> Option<T> {
        self.chosen
            .filter(|(_, at)| self.sending.is_some() || at.elapsed() < Self::HOLD)
            .map(|(v, _)| v)
    }
}

/// "67 chapters", and how many of them Spotify won't play for you.
fn chapters_line(chapters: &[Track]) -> String {
    let (n, locked) = (
        chapters.len(),
        chapters.iter().filter(|c| c.is_locked()).count(),
    );
    let total = format!("{n} chapter{}", if n == 1 { "" } else { "s" });
    match locked {
        0 => total,
        _ if locked == n => format!("{total}, all locked until you buy the book in Spotify"),
        _ => format!("{total}, {locked} locked until you buy the book in Spotify"),
    }
}

/// Chapter `idx` and the playable ones after it. Spotify takes about 100.
fn chapters_from(chapters: &[Track], idx: usize) -> Vec<String> {
    chapters
        .iter()
        .enumerate()
        .skip(idx)
        .filter(|(i, c)| *i == idx || !c.is_locked())
        .map(|(_, c)| c.uri.clone())
        .take(100)
        .collect()
}

/// Where to pick a book up: the last chapter you're part-way through, else
/// the one after the last you finished, else the start.
fn continue_at(chapters: &[Track]) -> Option<usize> {
    let open = |c: &Track| !c.is_locked();
    let done = |c: &Track| c.resume_point.as_ref().is_some_and(|r| r.fully_played);
    if let Some(i) = chapters.iter().rposition(|c| open(c) && c.resume_ms() > 0) {
        return Some(i);
    }
    let start = chapters.iter().rposition(done).map_or(0, |i| i + 1);
    (start..chapters.len()).find(|&i| open(&chapters[i]))
}

fn pick<T: Clone>(state: &TableState, list: &[T]) -> Option<T> {
    list.get(state.selected()?).cloned()
}

fn sel(state: &mut TableState, len: usize, delta: isize) {
    if len == 0 {
        state.select(None);
        return;
    }
    let cur = state.selected().unwrap_or(0) as isize;
    state.select(Some((cur + delta).clamp(0, len as isize - 1) as usize));
}

impl App {
    pub fn new(
        api: Api,
        speaker: Option<Arc<WebSpeaker>>,
        device_name: String,
        autoconnect: bool,
        tx: UnboundedSender<Msg>,
    ) -> Self {
        Self {
            api,
            speaker,
            device_id: None,
            device_name,
            tx,
            player_spec: None,
            watch: Default::default(),
            player_file: None,
            last_wall: SystemTime::now(),
            update: None,
            update_hidden: None,
            update_file: None,
            update_asked: None,
            copy_when_loaded: None,
            running: true,
            tab: Tab::Now,
            help: false,
            playback: None,
            playback_at: Instant::now(),
            seek: SeekControl::default(),
            me: None,
            counts: None,
            top_range: TimeRange::Short,
            top_artists: vec![],
            top_tracks: vec![],
            recent: vec![],
            pane: Pane::default(),
            artists_state: TableState::default(),
            profile_state: TableState::default(),
            recent_state: TableState::default(),
            explore_state: TableState::default().with_selected(Some(0)),
            explore_file: None,
            library: vec![Item::Liked],
            library_state: TableState::default().with_selected(Some(0)),
            pages: Default::default(),
            shows: None,
            shows_state: TableState::default(),
            shows_requested: false,
            books: None,
            books_state: TableState::default(),
            books_requested: false,
            locked_warned: None,
            search_input: String::new(),
            search_editing: false,
            search_results: vec![],
            search_state: TableState::default(),
            searching: false,
            queue: None,
            queue_state: TableState::default(),
            up_next: Default::default(),
            last_up: String::new(),
            switching: false,
            devices: None,
            save_form: None,
            volume_input: None,
            volume: Choice::default(),
            repeat: Choice::default(),
            shuffle: Choice::default(),
            cats_cache: Default::default(),
            config_file: None,
            start_volume: None,
            volume_to_save: None,
            history_file: None,
            last_history: None,
            status: None,
            analyzer: Analyzer::default(),
            viz_mode: visualizer::Mode::Bars,
            started: Instant::now(),
            engine_error: None,
            viz_bands: 48,
            autoconnected: false,
            autoconnect,
            playback_loaded: false,
            last_poll: Instant::now(),
            profile_loaded: false,
            capture_problem: None,
            cover_url: None,
            touch_bar_state: None,
            controls_progress: None,
            show_lyrics: false,
            show_transcript: true,
            text_scroll: 0,
            scrolled_at: None,
            lyrics_follow: true,
            held_line: None,
            lyrics_bindings: Default::default(),
            lyrics_file: None,
            picker: None,
            playlist_picker: None,
            wide: vec![],
            liked: Default::default(),
            liked_asked: None,
            lyrics_failed: None,
            lyrics: Default::default(),
        }
    }

    // ---------- background work ----------

    fn spawn<F>(&self, fut: F)
    where
        F: Future<Output = Result<Msg>> + Send + 'static,
    {
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let msg = match fut.await {
                Ok(m) => m,
                Err(e) => Msg::Error(format!("{e:#}")),
            };
            let _ = tx.send(msg);
        });
    }

    /// Run a player command, then refresh the playback state.
    fn command<F>(&self, label: &'static str, fut: F)
    where
        F: Future<Output = Result<()>> + Send + 'static,
    {
        self.spawn(async move {
            fut.await.map_err(|e| anyhow::anyhow!("{label}: {e:#}"))?;
            tokio::time::sleep(Duration::from_millis(350)).await;
            Ok(Msg::RefreshSoon)
        });
    }

    pub fn startup(&mut self) {
        let api = self.api.clone();
        self.spawn(async move { Ok(Msg::Me(api.me().await?)) });
        self.load_playlists();
        self.refresh_playback();
        // Profile extras load when the Profile tab is first opened, to
        // keep startup to three requests.
    }

    fn load_profile_once(&mut self) {
        if self.profile_loaded {
            return;
        }
        self.profile_loaded = true;
        let api = self.api.clone();
        self.spawn(async move { Ok(Msg::Counts(api.library_counts().await)) });
        self.load_top();
    }

    /// Record new plays every 20 minutes: well inside the 50 songs Spotify
    /// remembers, and cheap on requests.
    fn record_history(&mut self) {
        let due = self
            .last_history
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(20 * 60));
        let Some(file) = self.history_file.clone().filter(|_| due) else {
            return;
        };
        self.last_history = Some(Instant::now());
        let api = self.api.clone();
        tokio::spawn(async move {
            match history::sync(&api, &file).await {
                Ok(n) => log::info!("history: {n} new plays"),
                // Not urgent: the next round picks them up.
                Err(e) => log::warn!("history: {e:#}"),
            }
        });
    }

    fn open_save_form(&mut self) {
        let Some(file) = self.history_file.clone() else {
            return self.error(tr(
                "History is off: remove history = false from your config",
            ));
        };
        self.save_form = Some(SaveForm {
            fields: [
                "today".into(),
                "now".into(),
                chrono::Local::now().format(tr("Played %-d %b")).to_string(),
            ],
            focus: 0,
            plays: None,
            busy: false,
        });
        let api = self.api.clone();
        self.spawn(async move {
            if let Err(e) = history::sync(&api, &file).await {
                log::warn!("history: {e:#}");
            }
            Ok(Msg::Plays(history::load(&file)?))
        });
    }

    fn on_save_key(&mut self, key: KeyEvent) {
        let Some(form) = &mut self.save_form else {
            return;
        };
        if form.busy {
            return;
        }
        match key.code {
            KeyCode::Esc => self.save_form = None,
            KeyCode::Tab | KeyCode::Down => form.focus = (form.focus + 1) % 3,
            KeyCode::BackTab | KeyCode::Up => form.focus = (form.focus + 2) % 3,
            KeyCode::Backspace => {
                form.fields[form.focus].pop();
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                form.fields[form.focus].clear()
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                form.fields[form.focus].push(c)
            }
            KeyCode::Enter => {
                let (Some(plays), Ok(range)) = (&form.plays, form.range()) else {
                    return;
                };
                let picked = range.pick(plays);
                if picked.is_empty() || form.fields[2].trim().is_empty() {
                    return;
                }
                form.busy = true;
                let name = form.fields[2].clone();
                let api = self.api.clone();
                self.spawn(async move {
                    let saved = history::save(&api, &picked, &name, &range).await;
                    Ok(Msg::Saved(saved.map_err(|e| format!("{e:#}"))))
                });
            }
            _ => {}
        }
    }

    /// Periodic poll: often while playing, rarely otherwise, never while
    /// Spotify has asked irie to pause.
    pub fn poll(&mut self) {
        self.watch_player();
        self.check_update();
        if self.api.rate_limit_remaining().is_some() {
            return;
        }
        self.record_history();
        let playing = self.playback.as_ref().is_some_and(|p| p.is_playing);
        // A local player (web or librespot) pushes changes as they happen,
        // so polling is only a safety net there.
        let pushes = self.is_local() && self.speaker.is_some();
        let waiting = self.repeat.chosen.is_some() || self.shuffle.chosen.is_some();
        let every = match (waiting, playing && !pushes) {
            (true, _) => 3,
            (_, true) => 5,
            _ => 30,
        };
        if self.last_poll.elapsed() >= Duration::from_secs(every) {
            self.last_poll = Instant::now();
            self.refresh_playback();
        }
    }

    /// Keep irie's player running with `spec`, noting its device in `file`.
    pub fn keep_player(&mut self, spec: crate::webplayer::Spec, file: std::path::PathBuf) {
        crate::player::Note::write(&file, None);
        self.player_spec = Some(spec);
        self.player_file = Some(file);
        self.watch.starting();
    }

    fn note_player(&self) {
        if let Some(f) = &self.player_file {
            crate::player::Note::write(f, self.device_id.as_deref());
        }
    }

    /// Every second: notice sleep, and bring back a player that's gone.
    fn watch_player(&mut self) {
        use crate::player::{NAP, Task};
        let now = SystemTime::now();
        let gap = now.duration_since(self.last_wall).unwrap_or_default();
        self.last_wall = now;
        if self.player_spec.is_none() {
            return;
        }
        if gap >= NAP {
            log::warn!("woke up after {}s", gap.as_secs());
            self.watch.woke(gap);
        }
        // `irie play` found that Spotify doesn't know our player anymore.
        if let Some(f) = &self.player_file
            && let Some(id) = crate::player::restart_asked(f)
            && self.device_id.as_deref() == Some(id.as_str())
        {
            self.watch.restart_now();
        }
        match self.watch.take_due() {
            Some(Task::Check) => self.check_player(),
            Some(Task::RestartIfQuiet) if self.player_heard() => {}
            Some(Task::RestartIfQuiet | Task::Restart) => self.restart_player(),
            None => {}
        }
    }

    /// irie's player is making sound, or started playing since waking up.
    fn player_heard(&self) -> bool {
        let mut buf = [0.0; 2048];
        self.watch.started_since_wake()
            || self
                .speaker
                .as_ref()
                .is_some_and(|sp| sp.tap.snapshot(&mut buf) && buf.iter().any(|s| s.abs() > 1e-4))
    }

    fn check_player(&self) {
        let Some(id) = self.device_id.clone() else {
            return;
        };
        let (api, tx) = (self.api.clone(), self.tx.clone());
        tokio::spawn(async move {
            let listed = api
                .devices()
                .await
                .inspect_err(|e| log::warn!("checking the player: {e:#}"))
                .ok()
                .map(|ds| ds.iter().any(|d| d.id.as_deref() == Some(id.as_str())));
            let _ = tx.send(Msg::PlayerListed(listed));
        });
    }

    /// The player is gone: forget its device, but remember whether it was
    /// the one in use.
    fn lose_player(&mut self) {
        let Some(id) = self.device_id.clone() else {
            return;
        };
        self.watch.was_ours = self.is_local() || self.playback.is_none();
        self.watch.old_id = Some(id);
        self.device_id = None;
        self.note_player();
    }

    fn restart_player(&mut self) {
        let Some(spec) = self.player_spec.clone() else {
            return;
        };
        log::warn!("starting the player again");
        self.lose_player();
        self.watch.starting();
        self.engine_error = None;
        self.touch_bar_state = None;
        let old = self.speaker.take();
        if let Some(o) = &old {
            o.retire();
        }
        let tx = self.tx.clone();
        tokio::spawn(async move {
            if let Some(o) = old {
                o.shutdown().await;
            }
            let started = WebSpeaker::spawn(&spec).await.map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::PlayerStarted(started));
        });
    }

    /// Look for a newer irie; the answer is kept for a day.
    fn check_update(&mut self) {
        let recent = |t: SystemTime| t.elapsed().is_ok_and(|e| e < Duration::from_secs(3600));
        let Some(file) = self.update_file.clone() else {
            return;
        };
        if self.update_asked.is_some_and(recent) {
            return;
        }
        self.update_asked = Some(SystemTime::now());
        let tx = self.tx.clone();
        tokio::spawn(async move {
            match crate::update::check(&file).await {
                Ok(v) => {
                    let _ = tx.send(Msg::Update(v));
                }
                // Not worth interrupting anyone over.
                Err(e) => log::info!("update check: {e:#}"),
            }
        });
    }

    /// The newer version to tell the user about.
    pub fn update_banner(&self) -> Option<&str> {
        self.update
            .as_deref()
            .filter(|v| self.update_hidden.as_deref() != Some(v))
    }

    pub fn playing_episode(&self) -> bool {
        self.playback
            .as_ref()
            .and_then(|p| p.item.as_ref())
            .is_some_and(Track::is_episode)
    }

    pub fn playing_chapter(&self) -> bool {
        self.playback
            .as_ref()
            .and_then(|p| p.item.as_ref())
            .is_some_and(Track::is_chapter)
    }

    /// Now Playing shows words (lyrics, or a podcast's transcript or notes)
    /// rather than the visualizer.
    pub fn showing_text(&self) -> bool {
        if self.playing_episode() {
            self.show_transcript
        } else {
            self.show_lyrics
        }
    }

    fn open_explore(&mut self, list: List) {
        self.push_page(Page::new(
            PageKind::Mix,
            list.key().into(),
            tr(list.title()).into(),
            String::new(),
        ));
        self.load_explore(list, false);
    }

    /// `again` asks for a fresh list instead of the one kept on disk.
    fn load_explore(&self, list: List, again: bool) {
        let (api, file) = (self.api.clone(), self.explore_file.clone());
        let history = self.history_file.clone();
        self.spawn(async move {
            let month_ago = chrono::Local::now().timestamp_millis() - 28 * 86_400_000;
            let played = history
                .and_then(|f| history::load(&f).ok())
                .unwrap_or_default()
                .into_iter()
                .filter(|p| p.at >= month_ago)
                .map(|p| p.uri)
                .collect();
            let found = explore::get(&api, list, file.as_deref(), &played, again).await?;
            Ok(Msg::Page {
                key: list.key().into(),
                subtitle: Some(found.subtitle(list)),
                rows: (found.tracks.into_iter().map(Item::Track))
                    .chain(found.albums.into_iter().map(Item::Album))
                    .collect(),
            })
        });
    }

    fn load_shows(&mut self) {
        self.shows_requested = true;
        let api = self.api.clone();
        self.spawn(async move { Ok(Msg::Shows(api.shows().await?)) });
    }

    fn load_books(&mut self) {
        self.books_requested = true;
        let api = self.api.clone();
        self.spawn(async move { Ok(Msg::Books(api.audiobooks().await?)) });
    }

    fn open_book(&mut self, b: Audiobook) {
        if b.uri.is_empty() {
            return;
        }
        let mut sub = vec![];
        if !b.authors.is_empty() {
            sub.push(format!("by {}", b.author_line()));
        }
        if !b.narrators.is_empty() {
            sub.push(format!("read by {}", b.narrator_line()));
        }
        self.push_page(Page::new(
            PageKind::Book,
            b.uri.clone(),
            b.name.clone(),
            sub.join(" · "),
        ));
        let api = self.api.clone();
        self.spawn(async move {
            let chapters = api.chapters(&b).await?;
            // What you can play matters more than who reads it: put it first.
            sub.insert(0, chapters_line(&chapters));
            Ok(Msg::Page {
                key: b.uri,
                subtitle: Some(sub.join(" · ")),
                rows: chapters.into_iter().map(Item::Track).collect(),
            })
        });
    }

    /// Play a book from chapter `idx` on, resuming where you left off in it.
    fn play_chapters(&mut self, chapters: &[Track], idx: usize) {
        let Some(t) = chapters.get(idx).cloned() else {
            return;
        };
        if t.is_locked() && self.locked_warned.as_ref() != Some(&t.uri) {
            self.locked_warned = Some(t.uri.clone());
            return self.error(
                tr("Spotify says you need to buy this book to play this chapter. Press enter again to try anyway."),
            );
        }
        self.locked_warned = None;
        self.play_spoken(&t, chapters_from(chapters, idx));
    }

    fn play_episode(&mut self, t: &Track) {
        if t.is_chapter() {
            return self.play_chapters(std::slice::from_ref(t), 0);
        }
        self.play_spoken(t, vec![t.uri.clone()]);
    }

    /// Play `uris`, whose first is `t`, from where you left off in `t`.
    fn play_spoken(&mut self, t: &Track, uris: Vec<String>) {
        let dev = self.target_device();
        let api = self.api.clone();
        let from = t.resume_ms();
        self.info(if from > 0 {
            trf("Resuming {} at {}", &[&t.name, &crate::api::fmt_ms(from)])
        } else {
            trf("Playing {}", &[&t.name])
        });
        self.command("play", async move {
            api.play_episodes(dev.as_deref(), &uris, from).await
        });
    }

    fn open_show(&mut self, s: Show) {
        if s.uri.is_empty() {
            return;
        }
        let mut sub = vec![s.publisher.clone()];
        if s.total_episodes > 0 {
            sub.push(format!("{} episodes", s.total_episodes));
        }
        sub.retain(|x| !x.is_empty());
        self.push_page(Page::new(
            PageKind::Show,
            s.uri.clone(),
            s.name.clone(),
            sub.join(" · "),
        ));
        let api = self.api.clone();
        self.spawn(async move {
            let rows = api
                .episodes(&s)
                .await?
                .into_iter()
                .map(Item::Track)
                .collect();
            Ok(Msg::Page {
                key: s.uri,
                subtitle: None,
                rows,
            })
        });
    }

    pub fn lyrics_failed_for(&self, uri: &str) -> bool {
        self.lyrics_failed.as_deref() == Some(uri)
    }

    /// Fetch lyrics for the current track once, while lyrics are shown.
    fn load_lyrics(&mut self) {
        if !self.showing_text() {
            return;
        }
        let Some(track) = self.playback.as_ref().and_then(|p| p.item.clone()) else {
            return;
        };
        self.fetch_lyrics(track);
    }

    fn fetch_lyrics(&mut self, track: Track) {
        if track.uri.is_empty()
            || self.lyrics.contains_key(&track.uri)
            || self.lyrics_failed.as_deref() == Some(track.uri.as_str())
        {
            return;
        }
        self.lyrics.insert(track.uri.clone(), None);
        let tx = self.tx.clone();
        let bound = self.lyrics_bindings.get(&track.uri).map(|b| b.id);
        tokio::spawn(async move {
            let lyrics = match crate::lyrics::fetch(&track, bound).await {
                Ok(l) => Some(l),
                Err(e) => {
                    log::warn!("lyrics lookup for {} failed: {e:#}", track.uri);
                    None
                }
            };
            let _ = tx.send(Msg::Lyrics {
                uri: track.uri,
                bound,
                lyrics,
            });
        });
    }

    /// Copy the current song's lyrics, getting them first if needed.
    fn copy_lyrics(&mut self) {
        let Some(t) = self.playback.as_ref().and_then(|p| p.item.clone()) else {
            return self.error(tr("Nothing is playing"));
        };
        if t.is_chapter() {
            return self.error(tr("There are no lyrics to copy"));
        }
        if let Some(Some(l)) = self.lyrics.get(&t.uri) {
            let text = l.text();
            return self.copy_text(text);
        }
        self.copy_when_loaded = Some(t.uri.clone());
        self.lyrics_failed = None;
        self.info(tr("Getting the lyrics…"));
        self.fetch_lyrics(t);
    }

    fn copy_text(&mut self, text: Option<String>) {
        let Some(text) = text else {
            return self.error(tr("There are no lyrics to copy"));
        };
        match crate::clipboard::copy(&text) {
            Ok(()) => self.info(trf("Copied the lyrics: {} lines", &[&text.lines().count()])),
            Err(e) => self.error(trf("Couldn't copy: {}", &[&format!("{e:#}")])),
        }
    }

    pub fn refresh_playback(&self) {
        let api = self.api.clone();
        self.spawn(async move { Ok(Msg::Playback(api.playback().await?)) });
    }

    fn load_playlists(&self) {
        let api = self.api.clone();
        self.spawn(async move { Ok(Msg::Playlists(api.playlists().await?)) });
    }

    fn load_top(&self) {
        let api = self.api.clone();
        let range = self.top_range;
        self.spawn(async move {
            let (artists, tracks, recent) = tokio::join!(
                api.top_artists(range),
                api.top_tracks(range),
                api.recently_played()
            );
            Ok(Msg::Top {
                artists: artists?,
                tracks: tracks?,
                recent: recent.unwrap_or_default(),
            })
        });
    }

    fn load_queue(&self) {
        let api = self.api.clone();
        self.spawn(async move { Ok(Msg::Queue(api.queue().await?)) });
    }

    fn info(&mut self, s: impl Into<String>) {
        let s = s.into();
        log::debug!("status: {s}");
        self.status = Some((s, false, Instant::now()));
    }

    fn error(&mut self, s: impl Into<String>) {
        let s = s.into();
        log::error!("{s}");
        self.status = Some((s, true, Instant::now()));
    }

    // ---------- playback helpers ----------

    pub fn is_local(&self) -> bool {
        match (&self.playback, &self.device_id) {
            (Some(pb), Some(id)) => {
                pb.device.as_ref().and_then(|d| d.id.as_deref()) == Some(id.as_str())
            }
            _ => false,
        }
    }

    /// Device to target when starting new playback.
    fn target_device(&self) -> Option<String> {
        let active = self
            .playback
            .as_ref()
            .and_then(|p| p.device.as_ref())
            .filter(|d| d.is_active)
            // Spotify can go on naming the player irie had before.
            .filter(|d| d.id.is_none() || d.id != self.watch.old_id);
        match active {
            Some(d) => d.id.clone(),
            None => self.device_id.clone(),
        }
    }

    pub fn progress_ms(&self) -> u64 {
        let Some(pb) = &self.playback else { return 0 };
        let dur = pb.item.as_ref().map(|t| t.duration_ms).unwrap_or(u64::MAX);
        if let Some(ms) = self.seek.expected(pb.is_playing) {
            return ms.min(dur);
        }
        let base = pb.progress_ms.unwrap_or(0);
        if pb.is_playing {
            (base + self.playback_at.elapsed().as_millis() as u64).min(dur)
        } else {
            base
        }
    }

    pub fn volume_pct(&self) -> Option<u8> {
        self.playback
            .as_ref()?
            .device
            .as_ref()?
            .volume_percent
            .map(|v| v as u8)
    }

    fn toggle_play(&mut self) {
        let playing = self.playback.as_ref().is_some_and(|p| p.is_playing);
        let progress = self.progress_ms();
        if let Some(pb) = &mut self.playback {
            pb.progress_ms = Some(progress);
            pb.is_playing = !playing;
            self.playback_at = Instant::now();
        }
        if self.speaker_cmd("toggle", serde_json::Value::Null) {
            return;
        }
        let api = self.api.clone();
        if self.playback.is_none() {
            // Nothing active anywhere: wake up our own device.
            if let Some(id) = self.device_id.clone() {
                self.command("play", async move { api.transfer(&id, true).await });
            }
        } else if playing {
            self.command("pause", async move { api.pause().await });
        } else {
            let dev = self.target_device();
            self.command("play", async move { api.resume(dev.as_deref()).await });
        }
    }

    fn skip(&mut self, forward: bool) {
        if forward {
            if self.switching {
                return self.info(tr("Getting the next song ready…"));
            }
            let now = self.playback.as_ref().and_then(|p| p.item.as_ref());
            let uri = now.map(|t| t.uri.clone()).unwrap_or_default();
            if let Some(t) = self.up_next.take(&uri) {
                return self.hand_over(t, true);
            }
        }
        self.skip_in_spotify(forward);
    }

    fn skip_in_spotify(&mut self, forward: bool) {
        if self.speaker_cmd(
            if forward { "next" } else { "prev" },
            serde_json::Value::Null,
        ) {
            return;
        }
        let api = self.api.clone();
        if forward {
            self.command("next", async move { api.next().await });
        } else {
            self.command("previous", async move { api.previous().await });
        }
    }

    fn seek_by(&mut self, delta_ms: i64) {
        let Some(pb) = &self.playback else { return };
        let dur = pb.item.as_ref().map(|t| t.duration_ms).unwrap_or(0);
        let uri = pb.item.as_ref().map(|t| t.uri.clone()).unwrap_or_default();
        let pos = (self.progress_ms() as i64 + delta_ms).clamp(0, dur as i64) as u64;
        self.seek.target = Some((pos, Instant::now()));
        self.seek.uri = uri;
        if self.seek.sending {
            self.seek.again = true;
        } else {
            self.send_seek();
        }
    }

    /// One seek at a time, always to the latest position, so quick presses
    /// can't land out of order.
    fn send_seek(&mut self) {
        let pos = self.progress_ms();
        self.seek.sending = true;
        self.seek.again = false;
        let speaker = self.speaker.clone().filter(|_| self.is_local());
        let api = self.api.clone();
        self.spawn(async move {
            let error = match speaker {
                Some(sp) => {
                    sp.command("seek", serde_json::json!(pos)).await;
                    None
                }
                None => api.seek(pos).await.err().map(|e| format!("seek: {e:#}")),
            };
            Ok(Msg::SeekSent(error))
        });
    }

    fn on_seek_sent(&mut self, error: Option<String>) {
        self.seek.sending = false;
        if let Some(e) = error {
            self.seek = SeekControl::default();
            self.error(e);
            return self.refresh_playback();
        }
        if self.seek.again {
            return self.send_seek();
        }
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let _ = tx.send(Msg::RefreshSoon);
        });
    }

    /// Spotify can report the old position for a moment after a seek; keep
    /// the chosen one until a report agrees with it.
    fn keep_seek(&mut self) {
        let Some(pb) = &self.playback else { return };
        let uri = pb.item.as_ref().map(|t| t.uri.as_str()).unwrap_or_default();
        if uri != self.seek.uri {
            self.seek.target = None;
            return;
        }
        let Some(want) = self.seek.expected(pb.is_playing) else {
            return;
        };
        let got = pb.progress_ms.unwrap_or(0);
        if !self.seek.sending && got.abs_diff(want) <= SeekControl::CLOSE_MS {
            self.seek.target = None;
        }
    }

    /// Hand scrolling in time-synced lyrics lasts a few seconds, then they
    /// follow the song again.
    pub fn synced_scroll(&self) -> i32 {
        if !self.lyrics_follow {
            return self.text_scroll;
        }
        match self.scrolled_at {
            Some(at) if at.elapsed() < Duration::from_secs(5) => self.text_scroll,
            _ => 0,
        }
    }

    /// Synced lyrics stop or start following the song; stopping holds the
    /// current line in view.
    fn toggle_follow(&mut self) {
        self.lyrics_follow = !self.lyrics_follow;
        self.text_scroll = 0;
        self.held_line = None;
        if self.lyrics_follow {
            self.info(tr("Lyrics follow the song"));
        } else {
            self.held_line = self.current_synced_line();
            self.info(tr("Lyrics stay put; ↑ ↓ to scroll, f to follow again"));
        }
    }

    fn current_synced_line(&self) -> Option<usize> {
        let t = self.playback.as_ref()?.item.as_ref()?;
        match self.lyrics.get(&t.uri)? {
            Some(crate::lyrics::Lyrics::Synced(l)) => {
                crate::lyrics::current_line(l, self.progress_ms())
            }
            _ => None,
        }
    }

    pub fn use_lyrics_file(&mut self, file: std::path::PathBuf) {
        self.lyrics_bindings = crate::lyrics::load_bindings(&file);
        self.lyrics_file = Some(file);
    }

    fn open_picker(&mut self) {
        let Some(t) = self.playback.as_ref().and_then(|p| p.item.clone()) else {
            return self.error(tr("Play a song first"));
        };
        if t.is_episode() {
            return self.error(tr("Podcasts and audiobooks don't have lyrics to pick"));
        }
        let artist = t
            .artists
            .first()
            .map(|a| a.name.clone())
            .unwrap_or_default();
        self.picker = Some(LyricsPicker {
            bound: self.lyrics_bindings.contains_key(&t.uri),
            uri: t.uri,
            secs: t.duration_ms / 1000,
            query: format!("{} {artist}", t.name).trim().to_string(),
            searched: String::new(),
            results: None,
            state: TableState::default(),
        });
        self.search_lyrics();
    }

    fn search_lyrics(&mut self) {
        let Some(p) = &mut self.picker else { return };
        let q = p.query.trim().to_string();
        if q.is_empty() {
            return;
        }
        p.searched = q.clone();
        p.results = None;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let found = crate::lyrics::search(&q)
                .await
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::LyricsFound(q, found));
        });
    }

    fn on_picker_key(&mut self, key: KeyEvent) {
        let Some(p) = &mut self.picker else { return };
        match key.code {
            KeyCode::Esc => self.picker = None,
            KeyCode::Up => {
                let n = p.rows();
                sel(&mut p.state, n, -1)
            }
            KeyCode::Down => {
                let n = p.rows();
                sel(&mut p.state, n, 1)
            }
            KeyCode::Backspace => {
                p.query.pop();
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => p.query.clear(),
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => p.query.push(c),
            // A changed query searches; otherwise enter picks.
            KeyCode::Enter if p.query.trim() != p.searched => self.search_lyrics(),
            KeyCode::Enter => self.pick_lyrics(),
            _ => {}
        }
    }

    fn pick_lyrics(&mut self) {
        let Some(p) = self.picker.take() else { return };
        let Some(i) = p.state.selected() else {
            self.picker = Some(p);
            return;
        };
        let found = p.results.as_deref().unwrap_or_default();
        match found.get(i) {
            Some(f) => {
                self.lyrics_bindings.insert(
                    p.uri.clone(),
                    crate::lyrics::Binding {
                        id: f.id,
                        track: f.track.clone(),
                        artist: f.artist.clone(),
                    },
                );
                self.lyrics.insert(p.uri, Some(f.lyrics.clone()));
                self.info(tr("Saved: this song will always use these lyrics"));
            }
            // The row after the results: back to automatic.
            None => {
                self.lyrics_bindings.remove(&p.uri);
                self.lyrics.remove(&p.uri);
                self.info(tr("Back to finding lyrics automatically"));
            }
        }
        if let Some(file) = &self.lyrics_file
            && let Err(e) = crate::lyrics::save_bindings(file, &self.lyrics_bindings)
        {
            self.error(trf(
                "Couldn't save your lyrics choice: {}",
                &[&format!("{e:#}")],
            ));
        }
        self.lyrics_failed = None;
        self.text_scroll = 0;
        self.held_line = None;
        self.show_lyrics = true;
        self.tab = Tab::Now;
        self.load_lyrics();
    }

    /// The words on Now Playing follow the song by themselves.
    fn showing_synced(&self) -> bool {
        let uri = self
            .playback
            .as_ref()
            .and_then(|p| p.item.as_ref())
            .map(|t| &t.uri);
        matches!(
            uri.and_then(|u| self.lyrics.get(u)),
            Some(Some(crate::lyrics::Lyrics::Synced(_)))
        )
    }

    /// For a song with no lyrics to show (none found, or no words at all),
    /// why Now Playing shows the visualizer instead.
    pub fn no_lyrics(&self) -> Option<&'static str> {
        use crate::lyrics::Lyrics;
        let t = self.playback.as_ref()?.item.as_ref()?;
        if t.is_episode() {
            return None;
        }
        match self.lyrics.get(&t.uri)? {
            Some(Lyrics::NotFound) => Some("No lyrics for this song, so here's the visualizer"),
            Some(Lyrics::Instrumental) => Some("♪ Instrumental, so here's the visualizer"),
            _ => None,
        }
    }

    fn change_volume(&mut self, delta: i16) {
        // Without a known volume there's nothing to step from.
        let cur = self.volume_pct().unwrap_or(50) as i16;
        self.set_volume((cur + delta).clamp(0, 100) as u8);
    }

    fn set_volume(&mut self, v: u8) {
        let Some(d) = self.playback.as_mut().and_then(|p| p.device.as_mut()) else {
            return self.error(tr("No active device; play something first"));
        };
        if d.volume_percent.is_none() {
            let name = d.name.clone();
            return self.error(trf("{} doesn't let apps change its volume", &[&name]));
        }
        d.volume_percent = Some(v as u32);
        self.volume.device = d.id.clone();
        if d.id.is_some() && d.id == self.device_id {
            self.volume_to_save = Some(v);
        }
        if self.volume.choose(v) {
            self.send_volume();
        }
    }

    /// One request at a time, always with the latest value, so quick presses
    /// can't overtake each other.
    fn send_volume(&mut self) {
        let Some(v) = self.volume.start() else {
            return;
        };
        let api = self.api.clone();
        self.spawn(async move {
            let error = api.volume(v).await.err().map(|e| format!("volume: {e:#}"));
            if error.is_none() {
                // Leave room for more presses to collect into the next one.
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            Ok(Msg::VolumeSent(error))
        });
    }

    fn on_volume_sent(&mut self, error: Option<String>) {
        if let Some(e) = error {
            self.volume = Choice::default();
            self.error(e);
            return self.refresh_playback();
        }
        if self.volume.finish() {
            return self.send_volume();
        }
        // Settled: remember it for next time.
        if let (Some(v), Some(path)) = (self.volume_to_save.take(), self.config_file.clone()) {
            self.start_volume = Some(v);
            if let Err(e) = crate::config::Config::save_volume(&path, v) {
                self.error(format!("couldn't save the volume: {e:#}"));
            }
        }
    }

    /// Spotify reports the old volume for a moment after a change; keep
    /// showing the chosen one meanwhile.
    fn keep_chosen_volume(&mut self) {
        let Some(d) = self.playback.as_mut().and_then(|p| p.device.as_mut()) else {
            return;
        };
        if d.id == self.volume.device
            && let Some(v) = self.volume.held()
        {
            d.volume_percent = Some(v as u32);
        }
    }

    /// The same for repeat and shuffle.
    fn keep_chosen_modes(&mut self) {
        let Some(pb) = &mut self.playback else { return };
        let reported = match pb.repeat_state.as_str() {
            "context" => "context",
            "track" => "track",
            _ => "off",
        };
        let mut ignored = None;
        match self.repeat.settle(reported) {
            Settled::Waiting(r) => pb.repeat_state = r.into(),
            Settled::Ignored => ignored = Some("Spotify didn't change repeat for this song"),
            Settled::Done => {}
        }
        match self.shuffle.settle(pb.shuffle_state) {
            Settled::Waiting(on) => pb.shuffle_state = on,
            Settled::Ignored => ignored = Some("Spotify didn't change shuffle for this song"),
            Settled::Done => {}
        }
        if let Some(why) = ignored {
            self.error(tr(why));
        }
    }

    fn toggle_shuffle(&mut self) {
        let Some(pb) = &mut self.playback else {
            return self.error(tr("No active device; play something first"));
        };
        if pb.disallows("toggling_shuffle") {
            return self.error(tr("Spotify doesn't allow shuffle for what's playing now"));
        }
        pb.shuffle_state = !pb.shuffle_state;
        let on = pb.shuffle_state;
        self.info(tr(if on { "Shuffle on" } else { "Shuffle off" }));
        if self.shuffle.choose(on) {
            self.send_shuffle();
        }
    }

    fn send_shuffle(&mut self) {
        let Some(on) = self.shuffle.start() else {
            return;
        };
        let api = self.api.clone();
        self.spawn(async move {
            let error = api.shuffle(on).await.err();
            Ok(Msg::ShuffleSent(error.map(|e| format!("shuffle: {e:#}"))))
        });
    }

    fn on_shuffle_sent(&mut self, error: Option<String>) {
        if self.shuffle.finish() && error.is_none() {
            return self.send_shuffle();
        }
        if let Some(e) = error {
            self.shuffle = Choice::default();
            self.error(e);
        }
        self.refresh_shortly();
    }

    fn cycle_repeat(&mut self) {
        let Some(pb) = &mut self.playback else {
            return self.error(tr("No active device; play something first"));
        };
        let next = match pb.repeat_state.as_str() {
            "context" => "track",
            "track" => "off",
            _ => "context",
        };
        let action = match next {
            "track" => "toggling_repeat_track",
            _ => "toggling_repeat_context",
        };
        if pb.disallows(action) {
            return self.error(tr("Spotify doesn't allow repeat for what's playing now"));
        }
        pb.repeat_state = next.to_string();
        self.info(trf("Repeat: {}", &[&tr(next)]));
        if self.repeat.choose(next) {
            self.send_repeat();
        }
    }

    fn send_repeat(&mut self) {
        let Some(mode) = self.repeat.start() else {
            return;
        };
        let api = self.api.clone();
        self.spawn(async move {
            let error = api.repeat(mode).await.err();
            Ok(Msg::RepeatSent(error.map(|e| format!("repeat: {e:#}"))))
        });
    }

    fn on_repeat_sent(&mut self, error: Option<String>) {
        if self.repeat.finish() && error.is_none() {
            return self.send_repeat();
        }
        if let Some(e) = error {
            // Show how it really is again.
            self.repeat = Choice::default();
            self.error(e);
        }
        self.refresh_shortly();
    }

    /// Ask for the playback state once Spotify has had a moment.
    fn refresh_shortly(&self) {
        self.command("refresh", async { Ok(()) });
    }

    fn play_tracks(&mut self, ctx: PlayCtx, tracks: &[Track], idx: usize) {
        let Some(track) = tracks.get(idx) else { return };
        self.up_next.wanted(&track.uri);
        let dev = self.target_device();
        let api = self.api.clone();
        self.info(trf("Playing {}", &[&track.name]));
        match ctx {
            PlayCtx::Context(uri) => {
                let start = track.uri.clone();
                self.command("play", async move {
                    api.play_context(dev.as_deref(), &uri, Some(&start)).await
                });
            }
            PlayCtx::Uris => {
                let uris: Vec<String> = tracks.iter().map(|t| t.uri.clone()).collect();
                self.command("play", async move {
                    api.play_uris(dev.as_deref(), &uris, idx).await
                });
            }
        }
    }

    fn play_track_in_album(&mut self, t: &Track) {
        self.up_next.wanted(&t.uri);
        let dev = self.target_device();
        let api = self.api.clone();
        let uri = t.uri.clone();
        let album = t
            .album
            .as_ref()
            .map(|a| a.uri.clone())
            .filter(|u| !u.is_empty());
        self.info(trf("Playing {}", &[&t.name]));
        self.command("play", async move {
            match album {
                Some(a) => api.play_context(dev.as_deref(), &a, Some(&uri)).await,
                None => api.play_uris(dev.as_deref(), &[uri], 0).await,
            }
        });
    }

    fn play_context(&mut self, uri: String, name: &str) {
        let dev = self.target_device();
        let api = self.api.clone();
        self.info(trf("Playing {}", &[&name]));
        self.command("play", async move {
            api.play_context(dev.as_deref(), &uri, None).await
        });
    }

    fn enqueue(&mut self, t: &Track) {
        self.up_next.mine.push(t.clone());
        self.info(trf("Queued {}", &[&t.name]));
    }

    /// Give Spotify a song from irie's list, to play next; then skip to it
    /// if `skip`.
    fn hand_over(&mut self, t: Track, skip: bool) {
        self.switching |= skip;
        let (api, tx) = (self.api.clone(), self.tx.clone());
        self.spawn(async move {
            if let Err(e) = api.add_to_queue(&t.uri, None).await {
                return Ok(Msg::HandedOver(Err((Box::new(t), format!("queue: {e:#}")))));
            }
            if skip {
                // Skipping before Spotify has it lined up plays another song.
                for _ in 0..8 {
                    tokio::time::sleep(Duration::from_millis(700)).await;
                    let q = api.queue().await.unwrap_or_default();
                    if q.queue.first().is_some_and(|n| n.uri == t.uri) {
                        break;
                    }
                }
                if let Err(e) = api.next().await {
                    let _ = tx.send(Msg::Error(format!("next: {e:#}")));
                }
            }
            Ok(Msg::HandedOver(Ok(())))
        });
    }

    /// Another song started: skip it if it was removed from the queue.
    fn song_came_up(&mut self, uri: String) {
        if uri.is_empty() || uri == self.last_up {
            return;
        }
        self.last_up = uri;
        if self.up_next.came_up(&self.last_up) {
            self.skip(true);
        }
    }

    /// When the current song is about to end, hand over the next one.
    fn feed_queue(&mut self) {
        let Some(pb) = self.playback.as_ref().filter(|p| p.is_playing) else {
            return;
        };
        let Some(t) = pb.item.as_ref().filter(|t| t.duration_ms > 0) else {
            return;
        };
        if pb.repeat_state == "track" {
            return;
        }
        let left = t.duration_ms.saturating_sub(self.progress_ms());
        if let Some(next) = self.up_next.due(&t.uri, left) {
            self.hand_over(next, false);
        }
    }

    /// Quitting: the songs still in irie's list go to Spotify's queue.
    pub async fn hand_over_rest(&mut self) {
        let songs = std::mem::take(&mut self.up_next.mine);
        let all = async {
            for t in &songs {
                self.api.add_to_queue(&t.uri, None).await?;
            }
            Ok::<_, anyhow::Error>(())
        };
        match tokio::time::timeout(Duration::from_secs(8), all).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => eprintln!("irie: couldn't pass your queue on to Spotify: {e:#}"),
            Err(_) => eprintln!("irie: couldn't pass all of your queue on to Spotify in time"),
        }
    }

    /// Spotify's upcoming songs, without the removed ones.
    pub fn spotify_next(&self) -> Vec<Track> {
        self.queue
            .as_ref()
            .map(|q| self.up_next.theirs(&q.queue))
            .unwrap_or_default()
    }

    fn queue_len(&self) -> usize {
        self.up_next.mine.len() + self.spotify_next().len()
    }

    /// The Queue tab's own keys: remove, move and jump.
    fn on_queue_key(&mut self, code: KeyCode) -> bool {
        let i = self.queue_state.selected().unwrap_or(0);
        let mine = self.up_next.mine.len();
        match code {
            KeyCode::Char('x') | KeyCode::Delete if i < mine => {
                let t = self.up_next.mine.remove(i);
                self.info(trf("Removed {}", &[&t.name]));
            }
            KeyCode::Char('x') | KeyCode::Delete => {
                if let Some(t) = self.spotify_next().get(i - mine) {
                    self.up_next.skip_later(&t.uri);
                    self.info(trf(
                        "Removed {}: irie skips it when it comes up",
                        &[&t.name],
                    ));
                }
            }
            KeyCode::Char('J') if i < mine => {
                let to = self.up_next.shift(i, true);
                self.queue_state.select(Some(to));
            }
            KeyCode::Char('K') if i < mine => {
                let to = self.up_next.shift(i, false);
                self.queue_state.select(Some(to));
            }
            KeyCode::Char('K') => {
                // Out of Spotify's order and into yours.
                if let Some(t) = self.spotify_next().get(i - mine).cloned() {
                    self.up_next.skip_later(&t.uri);
                    self.info(trf("{} is now in your queue", &[&t.name]));
                    self.up_next.mine.push(t);
                    self.queue_state.select(Some(mine));
                }
            }
            KeyCode::Char('J') => {
                self.info(tr("Spotify keeps this order; K moves a song to your queue"))
            }
            KeyCode::Char('R') => self.load_queue(),
            KeyCode::Enter if self.switching => {
                self.info(tr("Getting the next song ready…"));
            }
            KeyCode::Enter if i < mine => {
                if let Some(t) = self.up_next.pull(i) {
                    self.info(trf("Playing {}", &[&t.name]));
                    self.hand_over(t, true);
                }
            }
            KeyCode::Enter => {
                // Spotify can't jump inside the queue; skip forward instead.
                for _ in 0..=(i - mine).min(20) {
                    self.skip_in_spotify(true);
                }
            }
            _ => return false,
        }
        let len = self.queue_len();
        sel(&mut self.queue_state, len, 0);
        true
    }

    /// Whether the current song is liked: one question a song.
    fn load_liked(&mut self) {
        let now = self.playback.as_ref().and_then(|p| p.item.as_ref());
        let Some(uri) = now.filter(|t| can_save(t)).map(|t| t.uri.clone()) else {
            return;
        };
        if self.liked.contains_key(&uri) || self.liked_asked.as_ref() == Some(&uri) {
            return;
        }
        self.liked_asked = Some(uri.clone());
        let (api, tx) = (self.api.clone(), self.tx.clone());
        tokio::spawn(async move {
            match api.is_liked(&uri).await {
                Ok(on) => {
                    let _ = tx.send(Msg::Liked(uri, on, false));
                }
                Err(e) => log::warn!("liked: {e:#}"),
            }
        });
    }

    /// The selected song, or else the one that's playing.
    fn chosen_track(&mut self) -> Option<Track> {
        let t = self
            .focused_track()
            .or_else(|| self.playback.as_ref().and_then(|p| p.item.clone()));
        match t {
            Some(t) if can_save(&t) => Some(t),
            Some(_) => {
                self.error(tr("Spotify can't save this one"));
                None
            }
            None => {
                self.error(tr("Select or play a song first"));
                None
            }
        }
    }

    /// Add the song to Liked Songs, or take it out.
    fn toggle_liked(&mut self) {
        let Some(t) = self.chosen_track() else { return };
        let api = self.api.clone();
        self.spawn(async move {
            // Ask first: it may have changed in another app.
            let on = !api.is_liked(&t.uri).await?;
            api.set_liked(&t.uri, on).await?;
            Ok(Msg::Liked(t.uri, on, true))
        });
    }

    fn open_playlist_picker(&mut self) {
        let Some(track) = self.chosen_track() else {
            return;
        };
        let me = self.me.as_ref().map(|m| m.id.clone());
        let lists = self
            .library
            .iter()
            .filter_map(|i| match i {
                Item::Playlist(p) => Some(p.clone()),
                _ => None,
            })
            .filter(|p| {
                p.collaborative || me.is_none() || p.owner.as_ref().map(|o| &o.id) == me.as_ref()
            })
            .collect::<Vec<_>>();
        let first = usize::from(!lists.is_empty());
        self.playlist_picker = Some(PlaylistPicker {
            track: Some(track),
            lists,
            state: TableState::default().with_selected(Some(first)),
            name: None,
            busy: false,
        });
    }

    fn open_new_playlist(&mut self) {
        self.playlist_picker = Some(PlaylistPicker {
            track: None,
            lists: vec![],
            state: TableState::default(),
            name: Some(String::new()),
            busy: false,
        });
    }

    fn on_playlist_key(&mut self, key: KeyEvent) {
        let Some(p) = &mut self.playlist_picker else {
            return;
        };
        if p.busy {
            return;
        }
        if let Some(name) = &mut p.name {
            match key.code {
                // Back to the list, if there is one.
                KeyCode::Esc if p.track.is_some() => p.name = None,
                KeyCode::Esc => self.playlist_picker = None,
                KeyCode::Backspace => {
                    name.pop();
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => name.clear(),
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => name.push(c),
                KeyCode::Enter => self.create_playlist(),
                _ => {}
            }
            return;
        }
        let rows = p.lists.len() + 1;
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('m') => self.playlist_picker = None,
            KeyCode::Up | KeyCode::Char('k') => sel(&mut p.state, rows, -1),
            KeyCode::Down | KeyCode::Char('j') => sel(&mut p.state, rows, 1),
            KeyCode::PageUp => sel(&mut p.state, rows, -10),
            KeyCode::PageDown => sel(&mut p.state, rows, 10),
            KeyCode::Enter => match p.state.selected().unwrap_or(0).checked_sub(1) {
                None => p.name = Some(String::new()),
                Some(i) => {
                    if let (Some(l), Some(t)) = (p.lists.get(i).cloned(), p.track.clone()) {
                        p.busy = true;
                        self.add_to_playlist(l, t);
                    }
                }
            },
            _ => {}
        }
    }

    fn add_to_playlist(&self, list: Playlist, t: Track) {
        let (api, tx) = (self.api.clone(), self.tx.clone());
        tokio::spawn(async move {
            let done = async {
                // Looking through a very long playlist takes too many requests.
                if list.total() <= 500 {
                    let have = api.playlist_tracks(&list.id).await?;
                    if have.iter().any(|h| h.uri == t.uri) {
                        return Ok(trf("{} is already in \"{}\"", &[&t.name, &list.name]));
                    }
                }
                api.add_to_playlist(&list.id, std::slice::from_ref(&t.uri))
                    .await?;
                Ok::<_, anyhow::Error>(trf("Added {} to \"{}\"", &[&t.name, &list.name]))
            };
            let _ = tx.send(Msg::PlaylistDone(done.await.map_err(|e| format!("{e:#}"))));
        });
    }

    /// Create a private playlist with the typed name, with the song if any.
    fn create_playlist(&mut self) {
        let Some(p) = &mut self.playlist_picker else {
            return;
        };
        let name = p.name.clone().unwrap_or_default().trim().to_string();
        if name.is_empty() {
            return self.error(tr("Give the playlist a name"));
        }
        let taken = self.library.iter().any(|i| {
            matches!(i, Item::Playlist(l) if l.name.trim().to_lowercase() == name.to_lowercase())
        });
        if taken {
            return self.error(trf("You already have a playlist called \"{}\"", &[&name]));
        }
        p.busy = true;
        let track = p.track.clone();
        let (api, tx) = (self.api.clone(), self.tx.clone());
        tokio::spawn(async move {
            let done = async {
                let list = api.create_playlist(&name, "").await?;
                let Some(t) = track else {
                    return Ok(trf("Created \"{}\"", &[&name]));
                };
                match api
                    .add_to_playlist(&list.id, std::slice::from_ref(&t.uri))
                    .await
                {
                    Ok(()) => Ok(trf("Created \"{}\" with {}", &[&name, &t.name])),
                    Err(e) => anyhow::bail!(trf(
                        "Created \"{}\", but couldn't add the song: {}",
                        &[&name, &format!("{e:#}")]
                    )),
                }
            };
            let _ = tx.send(Msg::PlaylistDone(done.await.map_err(|e| format!("{e:#}"))));
        });
    }

    fn open_devices(&mut self) {
        let api = self.api.clone();
        self.spawn(async move { Ok(Msg::Devices(api.devices().await?)) });
    }

    /// The page shown on the current tab, if any.
    pub fn page(&self) -> Option<&Page> {
        self.pages.get(&self.tab).and_then(|v| v.last())
    }

    fn page_mut(&mut self) -> Option<&mut Page> {
        self.pages.get_mut(&self.tab).and_then(|v| v.last_mut())
    }

    fn push_page(&mut self, page: Page) {
        self.pages.entry(self.tab).or_default().push(page);
    }

    fn open_item(&mut self, item: Item) {
        match item {
            Item::Liked => {
                self.push_page(Page::new(
                    PageKind::Liked,
                    "liked".into(),
                    tr("Liked Songs").into(),
                    tr("Your liked songs").into(),
                ));
                let api = self.api.clone();
                self.spawn(async move {
                    let rows = api
                        .liked_tracks()
                        .await?
                        .into_iter()
                        .map(Item::Track)
                        .collect();
                    Ok(Msg::Page {
                        key: "liked".into(),
                        subtitle: None,
                        rows,
                    })
                });
            }
            Item::Playlist(p) => {
                let owner = p
                    .owner
                    .as_ref()
                    .map(|o| o.name().to_string())
                    .unwrap_or_default();
                let sub = if owner.is_empty() {
                    format!("{} tracks", p.total())
                } else {
                    format!("by {owner} · {} tracks", p.total())
                };
                self.push_page(Page::new(
                    PageKind::Playlist,
                    p.uri.clone(),
                    p.name.clone(),
                    sub,
                ));
                let api = self.api.clone();
                self.spawn(async move {
                    let rows = api
                        .playlist_tracks(&p.id)
                        .await?
                        .into_iter()
                        .map(Item::Track)
                        .collect();
                    Ok(Msg::Page {
                        key: p.uri.clone(),
                        subtitle: None,
                        rows,
                    })
                });
            }
            Item::Album(a) => self.open_album(&a.uri, &a.name),
            Item::Artist(a) => self.open_artist(&a.uri, &a.name),
            Item::Show(s) => self.open_show(s),
            Item::Book(b) => self.open_book(b),
            Item::Track(t) if t.is_episode() => self.play_episode(&t),
            Item::Track(t) => self.play_track_in_album(&t),
        }
    }

    fn open_album(&mut self, uri: &str, name: &str) {
        if uri.is_empty() {
            return;
        }
        self.push_page(Page::new(
            PageKind::Album,
            uri.into(),
            name.into(),
            String::new(),
        ));
        let (api, key, id) = (
            self.api.clone(),
            uri.to_string(),
            crate::api::uri_id(uri).to_string(),
        );
        self.spawn(async move {
            let (album, tracks) = api.album(&id).await?;
            let mut sub = vec![album.artist_line()];
            for x in [
                album.year().to_string(),
                album.album_type.clone().unwrap_or_default(),
            ] {
                if !x.is_empty() {
                    sub.push(x);
                }
            }
            sub.push(format!("{} tracks", tracks.len()));
            let rows = tracks.into_iter().map(Item::Track).collect();
            Ok(Msg::Page {
                key,
                subtitle: Some(sub.join(" · ")),
                rows,
            })
        });
    }

    fn open_artist(&mut self, uri: &str, name: &str) {
        if uri.is_empty() {
            return;
        }
        self.push_page(Page::new(
            PageKind::Artist,
            uri.into(),
            name.into(),
            String::new(),
        ));
        let (api, key, id, name) = (
            self.api.clone(),
            uri.to_string(),
            crate::api::uri_id(uri).to_string(),
            name.to_string(),
        );
        self.spawn(async move {
            let (artist, top, albums) = tokio::join!(
                api.artist(&id),
                api.artist_top_tracks(&id),
                api.artist_albums(&id)
            );
            // Spotify no longer gives development-mode apps top tracks (403);
            // search ranks by popularity, so use the artist's best search hits.
            let top = match top {
                Ok(t) if !t.is_empty() => t,
                _ => {
                    let q = format!("artist:\"{name}\"");
                    let mut hits = api.search_tracks(&q).await.unwrap_or_default();
                    hits.retain(|t| t.artists.iter().any(|a| a.uri == key));
                    // The same song often appears on several releases.
                    let mut seen = std::collections::HashSet::new();
                    hits.retain(|t| seen.insert(t.name.to_lowercase()));
                    hits
                }
            };
            let albums = albums?;
            let mut sub = vec![];
            if let Ok(a) = &artist {
                if let Some(f) = a.followers.as_ref().filter(|f| f.total > 0) {
                    sub.push(format!("{} followers", f.total));
                }
                if !a.genres.is_empty() {
                    sub.push(
                        a.genres
                            .iter()
                            .take(3)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                }
            }
            sub.push(format!("{} popular tracks", top.len()));
            sub.push(format!("{} albums & singles", albums.len()));
            let mut rows: Vec<Item> = top.into_iter().map(Item::Track).collect();
            rows.extend(albums.into_iter().map(Item::Album));
            Ok(Msg::Page {
                key,
                subtitle: Some(sub.join(" · ")),
                rows,
            })
        });
    }

    /// The track that `A`/`B` act on in the current view.
    fn focused_track(&self) -> Option<Track> {
        if let Some(p) = self.page() {
            return match p.selected() {
                Some(Item::Track(t)) => Some(t.clone()),
                _ => None,
            };
        }
        match self.tab {
            Tab::Now => self.playback.as_ref().and_then(|p| p.item.clone()),
            Tab::Search => match self
                .search_state
                .selected()
                .and_then(|i| self.search_results.get(i))
            {
                Some(Item::Track(t)) => Some(t.clone()),
                _ => None,
            },
            Tab::Queue => self.queue_state.selected().and_then(|i| {
                let all = self.up_next.mine.iter().cloned();
                all.chain(self.spotify_next()).nth(i)
            }),
            Tab::Profile => match self.pane {
                Pane::Artists => None,
                Pane::Tracks => pick(&self.profile_state, &self.top_tracks),
                Pane::Recent => pick(&self.recent_state, &self.recent),
            },
            _ => None,
        }
    }

    fn go_to_artist(&mut self) {
        if self.tab == Tab::Profile && self.pane == Pane::Artists && self.page().is_none() {
            if let Some(a) = pick(&self.artists_state, &self.top_artists) {
                self.open_artist(&a.uri, &a.name);
            }
            return;
        }
        let Some(t) = self.focused_track() else {
            return;
        };
        if let Some(s) = t.show.as_ref().filter(|s| !s.uri.is_empty()) {
            if t.is_chapter() {
                return self.open_book(Audiobook {
                    id: crate::api::uri_id(&s.uri).to_string(),
                    name: s.name.clone(),
                    uri: s.uri.clone(),
                    description: s.description.clone(),
                    ..Default::default()
                });
            }
            return self.open_show(Show {
                id: crate::api::uri_id(&s.uri).to_string(),
                name: s.name.clone(),
                uri: s.uri.clone(),
                ..Default::default()
            });
        }
        match t.artists.first().filter(|a| !a.uri.is_empty()) {
            Some(a) => self.open_artist(&a.uri.clone(), &a.name.clone()),
            None => self.error(tr("This track has no artist page")),
        }
    }

    fn go_to_album(&mut self) {
        let Some(t) = self.focused_track() else {
            return;
        };
        match t.album.as_ref().filter(|a| !a.uri.is_empty()) {
            Some(a) => self.open_album(&a.uri.clone(), &a.name.clone()),
            None => self.error(tr("This track has no album page")),
        }
    }

    /// Keys while a page is open. Returns true if handled.
    fn on_page_key(&mut self, code: KeyCode, delta: isize) -> bool {
        let Some(page) = self.page_mut() else {
            return false;
        };
        if delta != 0 {
            sel(&mut page.state, page.rows.len(), delta);
            return true;
        }
        match code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('h') => {
                if let Some(v) = self.pages.get_mut(&self.tab) {
                    v.pop();
                }
                true
            }
            KeyCode::Enter | KeyCode::Char('l') => {
                let (kind, key, selected) = (page.kind, page.key.clone(), page.selected().cloned());
                let tracks = page.tracks();
                match selected {
                    Some(Item::Track(t)) if kind == PageKind::Book => {
                        let idx = tracks.iter().position(|x| x.uri == t.uri).unwrap_or(0);
                        self.play_chapters(&tracks, idx)
                    }
                    Some(Item::Track(t)) if t.is_episode() && kind == PageKind::Show => {
                        self.play_episode(&t)
                    }
                    Some(Item::Track(t)) => {
                        let idx = tracks.iter().position(|x| x.uri == t.uri).unwrap_or(0);
                        match kind {
                            PageKind::Playlist | PageKind::Album => {
                                self.play_tracks(PlayCtx::Context(key), &tracks, idx)
                            }
                            PageKind::Liked
                            | PageKind::Artist
                            | PageKind::Show
                            | PageKind::Mix
                            | PageKind::Book => self.play_tracks(PlayCtx::Uris, &tracks, idx),
                        }
                    }
                    Some(other) => self.open_item(other),
                    None => {}
                }
                true
            }
            KeyCode::Char('P') => {
                let (kind, key, title, tracks) = (
                    page.kind,
                    page.key.clone(),
                    page.title.clone(),
                    page.tracks(),
                );
                match kind {
                    PageKind::Mix if tracks.is_empty() => {
                        if let Some(Item::Album(a)) = page.selected().cloned() {
                            self.play_context(a.uri, &a.name);
                        }
                    }
                    PageKind::Liked | PageKind::Mix => self.play_tracks(PlayCtx::Uris, &tracks, 0),
                    PageKind::Book => match continue_at(&tracks) {
                        Some(i) => self.play_chapters(&tracks, i),
                        None if tracks.is_empty() => {}
                        None => self.error(tr("No chapters left that you can play")),
                    },
                    // The newest episode, not the whole back catalogue.
                    PageKind::Show => {
                        if let Some(t) = tracks.first() {
                            self.play_episode(t);
                        }
                    }
                    _ => self.play_context(key, &title),
                }
                true
            }
            KeyCode::Char('R') if page.kind == PageKind::Mix => {
                let list = List::from_key(&page.key);
                if let Some(list) = list.filter(|_| !page.loading) {
                    page.loading = true;
                    self.load_explore(list, true);
                }
                true
            }
            KeyCode::Char('a') => {
                if let Some(Item::Track(t)) = page.selected().cloned() {
                    self.enqueue(&t);
                }
                true
            }
            _ => false,
        }
    }

    fn run_search(&mut self) {
        let q = self.search_input.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.searching = true;
        let api = self.api.clone();
        self.spawn(async move {
            let r = api.search(&q).await?;
            use crate::api::flatten as take;
            let mut items: Vec<Item> = take(r.tracks).into_iter().map(Item::Track).collect();
            items.extend(take(r.artists).into_iter().take(5).map(Item::Artist));
            items.extend(take(r.albums).into_iter().take(5).map(Item::Album));
            items.extend(take(r.playlists).into_iter().take(5).map(Item::Playlist));
            items.extend(take(r.shows).into_iter().take(5).map(Item::Show));
            items.extend(take(r.episodes).into_iter().take(5).map(Item::Track));
            items.extend(take(r.audiobooks).into_iter().take(5).map(Item::Book));
            Ok(Msg::Search(items))
        });
    }

    /// Once we know both the playback state and our device ID, take over
    /// playback if nothing else is playing.
    fn maybe_autoconnect(&mut self) {
        if !self.autoconnect || self.autoconnected || !self.playback_loaded {
            return;
        }
        let Some(id) = self.device_id.clone() else {
            return;
        };
        self.autoconnected = true;
        // "Playing" on the player irie had before a restart isn't.
        let idle = self.playback.as_ref().is_none_or(|p| {
            let on = p.device.as_ref().and_then(|d| d.id.as_ref());
            !p.is_playing || (on.is_some() && on == self.watch.old_id.as_ref())
        });
        if !idle {
            return;
        }
        let api = self.api.clone();
        // The device needs a moment to show up in Spotify's device list.
        self.spawn(async move {
            for _ in 0..6 {
                tokio::time::sleep(Duration::from_millis(800)).await;
                if api.transfer(&id, false).await.is_ok() {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    return Ok(Msg::RefreshSoon);
                }
            }
            Ok(Msg::Info(tr("Press d to pick a device").into()))
        });
    }

    /// Send a command straight to the local web player when it's the active
    /// device (instant, no round trip through Spotify). Returns false otherwise.
    fn speaker_cmd(&self, cmd: &'static str, arg: serde_json::Value) -> bool {
        let Some(sp) = self.speaker.clone().filter(|_| self.is_local()) else {
            return false;
        };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            sp.command(cmd, arg).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            let _ = tx.send(Msg::RefreshSoon);
        });
        true
    }

    /// Seconds since irie started, for animations.
    pub fn clock_secs(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    /// What the cats visualizer's cats should do, and what drives their
    /// steps: beats when there's audio to follow, otherwise time.
    pub fn cat_mood(&self) -> (crate::cats::Mood, u64) {
        use crate::cats::Mood;
        let ticks = self.started.elapsed().as_millis() as u64;
        let playing = self.playback.as_ref().is_some_and(|p| p.is_playing);
        let a = &self.analyzer;
        if !playing {
            return (Mood::Sleep, ticks / 1000);
        }
        if self.playing_chapter() {
            return (Mood::Read, ticks / 400);
        }
        if self.playing_episode() {
            return (Mood::Listen, ticks / 400);
        }
        // Music we can't hear (another device): a steady, easy dance.
        if !a.active {
            return (Mood::Groove, ticks / 500);
        }
        if a.tempo >= 1.7 && a.level >= 0.3 {
            (Mood::Party, a.beats)
        } else if a.tempo >= 0.6 {
            (Mood::Groove, a.beats)
        } else {
            (Mood::Sway, ticks / 900)
        }
    }

    /// True when audio comes from irie but there's no PCM to analyse.
    /// Returns a reason when the web player plays locally but its audio
    /// can't be captured for the visualizer.
    pub fn visualizer_unavailable(&self) -> Option<&str> {
        if !self.is_local() {
            return None;
        }
        self.speaker.as_ref()?;
        self.capture_problem.as_deref()
    }

    // ---------- events ----------

    pub fn on_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Playback(pb) => {
                let uri = |p: &Option<PlaybackState>| {
                    p.as_ref()
                        .and_then(|p| p.item.as_ref())
                        .map(|t| t.uri.clone())
                };
                if uri(&pb) != uri(&self.playback) {
                    self.text_scroll = 0;
                    self.held_line = None;
                }
                let now = uri(&pb);
                self.playback = pb;
                // Spotify's reports can jump back to the last song for a
                // while; irie's own player knows better.
                if let Some(u) = now.filter(|_| !self.is_local()) {
                    self.song_came_up(u);
                }
                self.keep_chosen_volume();
                self.keep_chosen_modes();
                self.keep_seek();
                self.playback_at = Instant::now();
                self.playback_loaded = true;
                self.maybe_autoconnect();
                self.load_lyrics();
                self.load_cover();
                self.load_liked();
            }
            Msg::VolumeSent(error) => self.on_volume_sent(error),
            Msg::RepeatSent(error) => self.on_repeat_sent(error),
            Msg::ShuffleSent(error) => self.on_shuffle_sent(error),
            Msg::SeekSent(error) => self.on_seek_sent(error),
            // Picked or unpicked since this lookup started: it's stale.
            Msg::Lyrics { uri, bound, .. }
                if self.lyrics_bindings.get(&uri).map(|b| b.id) != bound => {}
            Msg::Lyrics { uri, lyrics, .. } => {
                if self.copy_when_loaded.as_ref() == Some(&uri) {
                    self.copy_when_loaded = None;
                    match &lyrics {
                        Some(l) => self.copy_text(l.text()),
                        None => self.error(tr("Couldn't get the lyrics; try again")),
                    }
                }
                if lyrics.is_none() {
                    // Failed lookup: forget it so the next track change retries.
                    self.lyrics.remove(&uri);
                    self.lyrics_failed = Some(uri);
                } else {
                    self.lyrics.insert(uri, lyrics);
                }
            }
            Msg::LyricsFound(q, found) => {
                if let Some(p) = self.picker.as_mut().filter(|p| p.searched == q) {
                    match found {
                        Ok(f) => {
                            p.results = Some(f);
                            let n = p.rows();
                            sel(&mut p.state, n, 0);
                        }
                        Err(e) => {
                            p.results = Some(vec![]);
                            self.error(trf("Couldn't search for lyrics: {}", &[&e]));
                        }
                    }
                }
            }
            Msg::Me(u) => self.me = Some(u),
            Msg::Counts(c) => self.counts = Some(c),
            Msg::Playlists(ps) => {
                self.library = std::iter::once(Item::Liked)
                    .chain(ps.into_iter().map(Item::Playlist))
                    .collect();
                sel(&mut self.library_state, self.library.len(), 0);
            }
            Msg::Page {
                key,
                subtitle,
                rows,
            } => {
                for page in self
                    .pages
                    .values_mut()
                    .flatten()
                    .filter(|p| p.key == key && p.loading)
                {
                    page.rows = rows.clone();
                    page.loading = false;
                    if let Some(sub) = subtitle.clone().filter(|s| !s.is_empty()) {
                        page.subtitle = sub;
                    }
                    sel(&mut page.state, page.rows.len(), 0);
                }
            }
            Msg::Plays(plays) => {
                if let Some(f) = &mut self.save_form {
                    f.plays = Some(plays);
                }
            }
            Msg::Saved(Ok(done)) => {
                self.save_form = None;
                self.info(done);
                self.load_playlists();
            }
            Msg::Saved(Err(e)) => {
                if let Some(f) = &mut self.save_form {
                    f.busy = false;
                }
                self.error(e);
            }
            Msg::Cover(palette) => {
                if let Some(p) = palette {
                    crate::theme::set_auto_palette(p);
                }
            }
            Msg::Shows(shows) => {
                sel(&mut self.shows_state, shows.len(), 0);
                self.shows = Some(shows);
            }
            Msg::Books(books) => {
                sel(&mut self.books_state, books.len(), 0);
                self.books = Some(books);
            }
            Msg::Search(items) => {
                self.searching = false;
                self.search_results = items;
                self.search_state = TableState::default();
                sel(&mut self.search_state, self.search_results.len(), 0);
            }
            Msg::Queue(q) => {
                self.up_next.prune(&q.queue);
                self.queue = Some(q);
                let len = self.queue_len();
                sel(&mut self.queue_state, len, 0);
            }
            Msg::Top {
                artists,
                tracks,
                recent,
            } => {
                self.top_artists = artists;
                self.top_tracks = tracks;
                self.recent = recent;
                sel(&mut self.artists_state, self.top_artists.len(), 0);
                sel(&mut self.profile_state, self.top_tracks.len(), 0);
                sel(&mut self.recent_state, self.recent.len(), 0);
            }
            Msg::Devices(ds) => {
                let mut st = TableState::default();
                st.select(ds.iter().position(|d| d.is_active).or(Some(0)));
                if ds.is_empty() {
                    self.error(tr("No devices found"));
                } else {
                    self.devices = Some((ds, st));
                }
            }
            Msg::RefreshSoon => {
                self.refresh_playback();
                if self.tab == Tab::Queue {
                    self.load_queue();
                }
            }
            Msg::Liked(uri, on, changed) => {
                self.liked.insert(uri, on);
                if changed {
                    self.info(tr(if on {
                        "♥ Added to Liked Songs"
                    } else {
                        "Removed from Liked Songs; * adds it back"
                    }));
                }
            }
            Msg::PlaylistDone(done) => {
                self.playlist_picker = None;
                match done {
                    Ok(said) => self.info(said),
                    Err(e) => self.error(e),
                }
                self.load_playlists();
            }
            Msg::HandedOver(Ok(())) => {
                self.switching = false;
                self.refresh_shortly();
            }
            Msg::HandedOver(Err((t, e))) => {
                self.switching = false;
                self.up_next.give_back(*t);
                self.error(e);
            }
            Msg::Info(s) => self.info(s),
            Msg::Error(s) => {
                if self.shows.is_none() {
                    self.shows_requested = false;
                }
                if self.books.is_none() {
                    self.books_requested = false;
                }
                self.searching = false;
                for p in self.pages.values_mut().flatten() {
                    p.loading = false;
                }
                self.error(s);
            }
            Msg::Update(v) => self.update = v,
            Msg::PlayerListed(Some(true)) => {}
            Msg::PlayerListed(Some(false)) => self.watch.restart_now(),
            Msg::PlayerListed(None) => self.watch.check_again(),
            Msg::PlayerStarted(Ok(sp)) => self.speaker = Some(sp),
            Msg::PlayerStarted(Err(e)) => {
                self.engine_error = Some("web player stopped".into());
                self.watch.exited();
                self.error(e);
            }
            Msg::Speaker(ev) => match ev {
                SpeakerEvent::Ready(id) => {
                    self.watch.ready();
                    if self.watch.was_ours {
                        // Started again: pick up where the last one was, once
                        // Spotify has said what's playing now.
                        self.watch.was_ours = false;
                        self.autoconnected = false;
                        self.playback_loaded = false;
                    }
                    self.device_id = Some(id);
                    self.note_player();
                    // Start where it was left.
                    if let (Some(v), Some(sp)) = (self.start_volume, self.speaker.clone()) {
                        tokio::spawn(async move {
                            sp.command("volume", serde_json::json!(v as f64 / 100.0))
                                .await;
                        });
                    }
                    self.engine_error = None;
                    self.info(trf("{} is ready to play", &[&self.device_name]));
                    self.maybe_autoconnect();
                    let tx = self.tx.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(600)).await;
                        let _ = tx.send(Msg::RefreshSoon);
                    });
                }
                SpeakerEvent::NotReady => {
                    self.watch.offline();
                    self.error(tr("Web player went offline; reconnecting…"));
                }
                SpeakerEvent::Changed(playing, uri) => {
                    if self.is_local() {
                        self.song_came_up(uri);
                    }
                    if playing {
                        self.watch.started_at = Some(Instant::now());
                    }
                    let tx = self.tx.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        let _ = tx.send(Msg::RefreshSoon);
                    });
                }
                SpeakerEvent::Error(e) => self.error(e),
                SpeakerEvent::Fatal(e) => {
                    // Once it has worked, an error like this passes.
                    self.watch.hopeless = !self.watch.ever_ready;
                    self.error(e);
                }
                SpeakerEvent::Capture(problem) => self.capture_problem = problem,
                SpeakerEvent::Control(action, value) => match action.as_str() {
                    "toggle" => self.toggle_play(),
                    "play" | "pause" => {
                        let playing = self.playback.as_ref().is_some_and(|p| p.is_playing);
                        if playing != (action == "play") {
                            self.toggle_play();
                        }
                    }
                    "seek" => {
                        if let Some(ms) = value {
                            let delta = ms as i64 - self.progress_ms() as i64;
                            self.seek_by(delta);
                        }
                    }
                    "volume" => {
                        if let Some(v) = value {
                            self.set_volume(v.clamp(0.0, 100.0) as u8);
                        }
                    }
                    "prev" => self.skip(false),
                    "next" => self.skip(true),
                    "stop" => self.stop(),
                    "repeat" => self.cycle_repeat(),
                    "theme" => self.cycle_theme(),
                    "visual" => self.cycle_visual(),
                    _ => {}
                },
                SpeakerEvent::Exited => {
                    self.engine_error = Some("web player stopped".into());
                    self.lose_player();
                    self.watch.exited();
                    self.error(tr("The web player stopped; starting it again…"));
                }
            },
        }
    }

    /// For the auto theme: get the colors of a new cover.
    fn load_cover(&mut self) {
        if crate::theme::th().name != crate::theme::ThemeName::Auto {
            return;
        }
        let url = self
            .playback
            .as_ref()
            .and_then(|p| p.item.as_ref())
            .and_then(Track::cover_url)
            .map(str::to_string);
        if url.is_none() || url == self.cover_url {
            return;
        }
        self.cover_url = url.clone();
        self.spawn(async move {
            let url = url.unwrap_or_default();
            // Not worth interrupting anyone over: keep the previous colors.
            Ok(Msg::Cover(
                crate::theme::palette_from_cover(&url)
                    .await
                    .inspect_err(|e| log::warn!("cover colors: {e:#}"))
                    .ok(),
            ))
        });
    }

    fn cycle_theme(&mut self) {
        let next = crate::theme::th().name.next();
        crate::theme::set(next);
        self.load_cover();
        self.info(trf("Theme: {}", &[&next.label()]));
        self.keep_look(|file| crate::config::Config::save_theme(file, next));
    }

    fn cycle_visual(&mut self) {
        let next = self.viz_mode.next();
        self.viz_mode = next;
        self.keep_look(|file| crate::config::Config::save_visualizer(file, next));
    }

    /// Save a look to the config, to start with it next time.
    fn keep_look(&mut self, save: impl FnOnce(&std::path::Path) -> Result<()>) {
        if let Some(Err(e)) = self.config_file.as_deref().map(save) {
            self.error(trf(
                "Couldn't save to your config: {}",
                &[&format!("{e:#}")],
            ));
        }
    }

    /// Spotify has no stop: pause and go back to the start of the track.
    fn stop(&mut self) {
        if self.playback.as_ref().is_some_and(|p| p.is_playing) {
            self.toggle_play();
        }
        let back = self.progress_ms() as i64;
        self.seek_by(-back);
    }

    /// Keep the Touch Bar, the menu bar and Now Playing showing what the
    /// terminal shows.
    fn sync_touch_bar(&mut self) {
        let Some(sp) = self.speaker.clone() else {
            return;
        };
        let pb = self.playback.as_ref();
        let track = pb.and_then(|p| p.item.as_ref());
        let device = pb.and_then(|p| p.device.as_ref());
        let playing = pb.is_some_and(|p| p.is_playing);
        let mut state = serde_json::json!({
            "playing": playing,
            "repeat": pb.map(|p| p.repeat_state.as_str()).unwrap_or("off"),
            "theme": crate::theme::th().name.label(),
            "visual": self.viz_mode.label(),
            "palette": crate::theme::auto_palette(),
            "lang": crate::i18n::lang().code(),
            "title": track.map(|t| t.name.as_str()).unwrap_or_default(),
            "artist": track.map(|t| t.artist_line()).unwrap_or_default(),
            "album": track.and_then(|t| t.album.as_ref()).map(|a| a.name.as_str()).unwrap_or_default(),
            "cover": track.and_then(Track::cover_url).unwrap_or_default(),
            "duration_ms": track.map(|t| t.duration_ms).unwrap_or(0),
            "device": device.map(|d| d.name.as_str()).unwrap_or_default(),
            "volume": device.and_then(|d| d.volume_percent),
        });
        // The position moves all the time; Now Playing works it out from
        // the last one, so only send it again when it jumps.
        let progress = self.progress_ms();
        let drifted = match self.controls_progress {
            Some((at, p, was_playing)) => {
                let expected = p + if was_playing {
                    at.elapsed().as_millis() as u64
                } else {
                    0
                };
                expected.abs_diff(progress) > 2500
            }
            None => true,
        };
        let key = state.to_string();
        if !drifted && self.touch_bar_state.as_deref() == Some(key.as_str()) {
            return;
        }
        self.touch_bar_state = Some(key);
        self.controls_progress = Some((Instant::now(), progress, playing));
        state["progress_ms"] = progress.into();
        tokio::spawn(async move { sp.touch_bar_state(state).await });
    }

    pub fn on_tick(&mut self, bands: usize) {
        self.sync_touch_bar();
        self.feed_queue();
        let tap = self.speaker.as_ref().map(|sp| sp.tap.clone());
        let has_audio = match tap {
            Some(t) => {
                self.analyzer.sample_rate = t.rate();
                t.snapshot(&mut self.analyzer.samples[..FFT_SIZE])
            }
            None => false,
        };
        self.analyzer.update(bands, has_audio);
        crate::theme::tick(self.analyzer.pulse);
        if let Some((_, _, at)) = &self.status
            && at.elapsed() > Duration::from_secs(5)
        {
            self.status = None;
        }
        // Track finished but no event yet (remote device): refresh.
        if let Some(pb) = &self.playback
            && pb.is_playing
            && let Some(t) = &pb.item
            && self.progress_ms() >= t.duration_ms
            && self.playback_at.elapsed() > Duration::from_secs(1)
        {
            self.playback_at = Instant::now() - Duration::from_millis(500);
            self.refresh_playback();
        }
    }

    pub fn on_event(&mut self, ev: Event) {
        let Event::Key(key) = ev else { return };
        if key.kind != KeyEventKind::Press {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.running = false;
            return;
        }
        if self.search_editing {
            return self.on_search_key(key);
        }
        if self.help {
            self.help = false;
            return;
        }
        if self.save_form.is_some() {
            return self.on_save_key(key);
        }
        if self.devices.is_some() {
            return self.on_devices_key(key);
        }
        if self.volume_input.is_some() {
            return self.on_volume_key(key);
        }
        if self.picker.is_some() {
            return self.on_picker_key(key);
        }
        if self.playlist_picker.is_some() {
            return self.on_playlist_key(key);
        }

        // Tab-specific keys first.
        if self.on_tab_key(key) {
            return;
        }

        match key.code {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Tab => self.set_tab(Tab::ALL[(self.tab.index() + 1) % Tab::ALL.len()]),
            KeyCode::BackTab => {
                self.set_tab(Tab::ALL[(self.tab.index() + Tab::ALL.len() - 1) % Tab::ALL.len()])
            }
            KeyCode::Char(c @ '1'..='8') => self.set_tab(Tab::ALL[c as usize - '1' as usize]),
            KeyCode::Char(' ') => self.toggle_play(),
            KeyCode::Char('n') => self.skip(true),
            KeyCode::Char('p') => self.skip(false),
            KeyCode::Char('.') | KeyCode::Char('>') | KeyCode::Right => self.seek_by(10_000),
            KeyCode::Char(',') | KeyCode::Char('<') | KeyCode::Left => self.seek_by(-10_000),
            KeyCode::Char('+') | KeyCode::Char('=') => self.change_volume(5),
            KeyCode::Char('-') | KeyCode::Char('_') => self.change_volume(-5),
            KeyCode::Char(']') => self.change_volume(1),
            KeyCode::Char('[') => self.change_volume(-1),
            KeyCode::Char('V') => self.volume_input = Some(String::new()),
            KeyCode::Char('s') => self.toggle_shuffle(),
            KeyCode::Char('r') => self.cycle_repeat(),
            KeyCode::Char('d') => self.open_devices(),
            KeyCode::Char('v') => self.cycle_visual(),
            KeyCode::Char('L') => {
                // From another tab, L goes to the words rather than hiding them.
                let show = self.tab != Tab::Now || !self.showing_text();
                if self.playing_episode() {
                    self.show_transcript = show;
                } else {
                    self.show_lyrics = show;
                }
                if show {
                    self.tab = Tab::Now;
                    self.lyrics_failed = None;
                    self.load_lyrics();
                }
            }
            KeyCode::Char('F') => self.open_picker(),
            KeyCode::Char('c') => self.copy_lyrics(),
            KeyCode::Char('*') => self.toggle_liked(),
            KeyCode::Char('m') => self.open_playlist_picker(),
            KeyCode::Char('C') => self.open_new_playlist(),
            KeyCode::Char('U') => self.update_hidden = self.update.clone(),
            KeyCode::Char('f') if self.tab == Tab::Now && self.showing_synced() => {
                self.toggle_follow()
            }
            KeyCode::Char('T') => self.cycle_theme(),
            KeyCode::Char('S') => self.open_save_form(),
            KeyCode::Char('/') => {
                self.set_tab(Tab::Search);
                self.search_editing = true;
            }
            _ => {}
        }
    }

    fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        match tab {
            Tab::Queue => self.load_queue(),
            Tab::Profile => self.load_profile_once(),
            Tab::Podcasts if !self.shows_requested => self.load_shows(),
            Tab::Audiobooks if !self.books_requested => self.load_books(),
            _ => {}
        }
    }

    /// Returns true if the key was handled.
    fn on_tab_key(&mut self, key: KeyEvent) -> bool {
        let code = key.code;
        let (up, down) = (
            matches!(code, KeyCode::Up | KeyCode::Char('k')),
            matches!(code, KeyCode::Down | KeyCode::Char('j')),
        );
        let delta: isize = match code {
            _ if up => -1,
            _ if down => 1,
            KeyCode::PageUp => -10,
            KeyCode::PageDown => 10,
            KeyCode::Char('g') | KeyCode::Home => -100_000,
            KeyCode::Char('G') | KeyCode::End => 100_000,
            _ => 0,
        };

        if self.page().is_some() && self.on_page_key(code, delta) {
            return true;
        }
        match code {
            KeyCode::Char('A') => {
                self.go_to_artist();
                return true;
            }
            KeyCode::Char('B') => {
                self.go_to_album();
                return true;
            }
            _ => {}
        }
        if self.page().is_some() {
            return false;
        }

        match self.tab {
            // Scroll text that doesn't follow the audio by itself.
            Tab::Now if delta != 0 && self.showing_text() => {
                // Synced lyrics scroll from where the song is, not from an
                // old offset.
                if self.showing_synced() && self.lyrics_follow {
                    self.text_scroll = self.synced_scroll();
                }
                let delta = delta.clamp(-5_000, 5_000) as i32;
                self.text_scroll = (self.text_scroll + delta).clamp(-5_000, 5_000);
                self.scrolled_at = Some(Instant::now());
                true
            }
            Tab::Now => false,
            Tab::Explore => {
                if delta != 0 {
                    sel(&mut self.explore_state, List::ALL.len(), delta);
                    return true;
                }
                match code {
                    KeyCode::Enter | KeyCode::Char('l') => {
                        if let Some(list) = pick(&self.explore_state, &List::ALL) {
                            self.open_explore(list);
                        }
                        true
                    }
                    _ => false,
                }
            }
            Tab::Audiobooks => {
                let books = self.books.as_deref().unwrap_or_default();
                if delta != 0 {
                    sel(&mut self.books_state, books.len(), delta);
                    return true;
                }
                match code {
                    KeyCode::Enter | KeyCode::Char('l') => {
                        if let Some(b) = self.books_state.selected().and_then(|i| books.get(i)) {
                            self.open_book(b.clone());
                        }
                        true
                    }
                    KeyCode::Char('R') => {
                        self.load_books();
                        self.info(tr("Refreshing audiobooks"));
                        true
                    }
                    _ => false,
                }
            }
            Tab::Podcasts => {
                let shows = self.shows.as_deref().unwrap_or_default();
                if delta != 0 {
                    sel(&mut self.shows_state, shows.len(), delta);
                    return true;
                }
                match code {
                    KeyCode::Enter | KeyCode::Char('l') => {
                        if let Some(s) = self.shows_state.selected().and_then(|i| shows.get(i)) {
                            self.open_show(s.clone());
                        }
                        true
                    }
                    KeyCode::Char('R') => {
                        self.load_shows();
                        self.info(tr("Refreshing podcasts"));
                        true
                    }
                    _ => false,
                }
            }
            Tab::Library => {
                if delta != 0 {
                    sel(&mut self.library_state, self.library.len(), delta);
                    return true;
                }
                match code {
                    KeyCode::Enter | KeyCode::Char('l') => {
                        if let Some(item) = self
                            .library_state
                            .selected()
                            .and_then(|i| self.library.get(i))
                            .cloned()
                        {
                            self.open_item(item);
                        }
                        true
                    }
                    KeyCode::Char('P') => {
                        if let Some(Item::Playlist(p)) = self
                            .library_state
                            .selected()
                            .and_then(|i| self.library.get(i))
                            .cloned()
                        {
                            self.play_context(p.uri.clone(), &p.name);
                        }
                        true
                    }
                    KeyCode::Char('R') => {
                        self.load_playlists();
                        self.info(tr("Refreshing playlists"));
                        true
                    }
                    _ => false,
                }
            }
            Tab::Search => {
                if delta != 0 {
                    sel(&mut self.search_state, self.search_results.len(), delta);
                    return true;
                }
                match code {
                    KeyCode::Char('i') => {
                        self.search_editing = true;
                        true
                    }
                    KeyCode::Enter => {
                        if let Some(item) = self
                            .search_state
                            .selected()
                            .and_then(|i| self.search_results.get(i))
                            .cloned()
                        {
                            self.open_item(item);
                        }
                        true
                    }
                    KeyCode::Char('P') => {
                        match self
                            .search_state
                            .selected()
                            .and_then(|i| self.search_results.get(i))
                            .cloned()
                        {
                            Some(Item::Album(a)) => self.play_context(a.uri.clone(), &a.name),
                            Some(Item::Artist(a)) => self.play_context(a.uri.clone(), &a.name),
                            Some(Item::Playlist(p)) => self.play_context(p.uri.clone(), &p.name),
                            Some(Item::Track(t)) => self.open_item(Item::Track(t)),
                            _ => {}
                        }
                        true
                    }
                    KeyCode::Char('a') => {
                        if let Some(Item::Track(t)) = self
                            .search_state
                            .selected()
                            .and_then(|i| self.search_results.get(i))
                            .cloned()
                        {
                            self.enqueue(&t);
                        }
                        true
                    }
                    _ => false,
                }
            }
            Tab::Queue => {
                if delta != 0 {
                    let len = self.queue_len();
                    sel(&mut self.queue_state, len, delta);
                    return true;
                }
                self.on_queue_key(code)
            }
            Tab::Profile => {
                if delta != 0 {
                    let (state, len) = match self.pane {
                        Pane::Artists => (&mut self.artists_state, self.top_artists.len()),
                        Pane::Tracks => (&mut self.profile_state, self.top_tracks.len()),
                        Pane::Recent => (&mut self.recent_state, self.recent.len()),
                    };
                    sel(state, len, delta);
                    return true;
                }
                match code {
                    KeyCode::Right | KeyCode::Char('l') => {
                        self.pane = self.pane.step(true);
                        true
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        self.pane = self.pane.step(false);
                        true
                    }
                    KeyCode::Char('t') => {
                        self.top_range = self.top_range.next();
                        self.load_top();
                        true
                    }
                    KeyCode::Enter => {
                        let (tracks, state) = match self.pane {
                            Pane::Artists => {
                                self.go_to_artist();
                                return true;
                            }
                            Pane::Tracks => (self.top_tracks.clone(), &self.profile_state),
                            Pane::Recent => (self.recent.clone(), &self.recent_state),
                        };
                        let at = state.selected().unwrap_or(0);
                        self.play_tracks(PlayCtx::Uris, &tracks, at);
                        true
                    }
                    KeyCode::Char('a') => {
                        if let Some(t) = self.focused_track() {
                            self.enqueue(&t);
                        }
                        true
                    }
                    _ => false,
                }
            }
        }
    }

    fn on_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.search_editing = false,
            KeyCode::Enter => {
                self.search_editing = false;
                self.run_search();
            }
            KeyCode::Backspace => {
                self.search_input.pop();
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.search_input.clear()
            }
            KeyCode::Char(c) => self.search_input.push(c),
            _ => {}
        }
    }

    fn on_volume_key(&mut self, key: KeyEvent) {
        let Some(typed) = &mut self.volume_input else {
            return;
        };
        match key.code {
            KeyCode::Char(c) if c.is_ascii_digit() && typed.len() < 3 => typed.push(c),
            KeyCode::Backspace => {
                typed.pop();
            }
            KeyCode::Enter => {
                let v = typed.parse::<u8>();
                self.volume_input = None;
                match v {
                    Ok(v) if v <= 100 => self.set_volume(v),
                    Ok(_) | Err(_) => self.error(tr("Volume goes from 0 to 100")),
                }
            }
            KeyCode::Esc | KeyCode::Char('q') => self.volume_input = None,
            _ => {}
        }
    }

    fn on_devices_key(&mut self, key: KeyEvent) {
        let Some((devs, st)) = &mut self.devices else {
            return;
        };
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('d') => self.devices = None,
            KeyCode::Up | KeyCode::Char('k') => sel(st, devs.len(), -1),
            KeyCode::Down | KeyCode::Char('j') => sel(st, devs.len(), 1),
            KeyCode::Enter => {
                if let Some(d) = st.selected().and_then(|i| devs.get(i)).cloned() {
                    self.devices = None;
                    if let Some(id) = d.id {
                        let api = self.api.clone();
                        self.info(trf("Switching to {}", &[&d.name]));
                        let play = self.playback.as_ref().is_some_and(|p| p.is_playing);
                        self.command("transfer", async move { api.transfer(&id, play).await });
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ResumePoint;

    fn chapter(uri: &str, playable: bool, at: u64, done: bool) -> Track {
        Track {
            uri: uri.into(),
            chapter: true,
            is_playable: Some(playable),
            resume_point: Some(ResumePoint {
                fully_played: done,
                resume_position_ms: at,
            }),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn picked_lyrics_stick_and_following_can_stop() {
        use crate::lyrics::{Found, Lyrics};
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let dir = std::env::temp_dir().join(format!("irie-lyrics-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lyrics.json");
        app.use_lyrics_file(file.clone());
        let key = |app: &mut App, code| {
            app.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
        };
        app.on_msg(Msg::Playback(Some(PlaybackState {
            progress_ms: Some(25_000),
            item: Some(Track {
                uri: "spotify:track:a".into(),
                duration_ms: 180_000,
                ..Default::default()
            }),
            ..Default::default()
        })));
        let synced = |words: &str| {
            Lyrics::Synced(
                (0..40)
                    .map(|i| (i * 10_000, format!("{words} {i}")))
                    .collect(),
            )
        };
        let found = |id, words: &str| Found {
            id,
            track: "Song".into(),
            artist: "Someone".into(),
            album: String::new(),
            secs: Some(180.0),
            lyrics: synced(words),
        };
        app.picker = Some(LyricsPicker {
            uri: "spotify:track:a".into(),
            secs: 180,
            query: "song".into(),
            searched: "song".into(),
            results: None,
            state: TableState::default(),
            bound: false,
        });
        app.on_msg(Msg::LyricsFound("old".into(), Ok(vec![found(1, "old")])));
        assert!(
            app.picker.as_ref().unwrap().results.is_none(),
            "ignores old searches"
        );
        app.on_msg(Msg::LyricsFound(
            "song".into(),
            Ok(vec![found(1, "x"), found(2, "right")]),
        ));
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        assert!(app.picker.is_none());
        assert_eq!(app.lyrics_bindings["spotify:track:a"].id, 2);
        assert_eq!(
            crate::lyrics::load_bindings(&file)["spotify:track:a"].id,
            2,
            "kept on disk"
        );
        assert_eq!(app.lyrics["spotify:track:a"], Some(synced("right")));
        // A lookup that started before the pick doesn't undo it.
        app.on_msg(Msg::Lyrics {
            uri: "spotify:track:a".into(),
            bound: None,
            lyrics: Some(Lyrics::NotFound),
        });
        assert_eq!(app.lyrics["spotify:track:a"], Some(synced("right")));

        // Not following: the view holds its line and scrolls without snapping back.
        assert!(app.show_lyrics && app.tab == Tab::Now);
        key(&mut app, KeyCode::Char('f'));
        assert!(!app.lyrics_follow);
        assert_eq!(app.held_line, Some(2));
        key(&mut app, KeyCode::Down);
        app.scrolled_at = Some(Instant::now() - Duration::from_secs(60));
        assert_eq!(app.synced_scroll(), 1);
        key(&mut app, KeyCode::Char('f'));
        assert!(app.lyrics_follow && app.held_line.is_none());

        // Going back to automatic forgets the pick.
        app.picker = Some(LyricsPicker {
            uri: "spotify:track:a".into(),
            secs: 180,
            query: "song".into(),
            searched: "song".into(),
            results: Some(vec![]),
            state: TableState::default(),
            bound: true,
        });
        let n = app.picker.as_ref().unwrap().rows();
        sel(&mut app.picker.as_mut().unwrap().state, n, 0);
        key(&mut app, KeyCode::Enter);
        assert!(app.lyrics_bindings.is_empty());
        assert!(crate::lyrics::load_bindings(&file).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn seeking_never_jumps_back_and_lyrics_scroll() {
        use crate::lyrics::Lyrics;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let at = |uri: &str, ms: u64| {
            Msg::Playback(Some(PlaybackState {
                progress_ms: Some(ms),
                item: Some(Track {
                    uri: uri.into(),
                    duration_ms: 300_000,
                    ..Default::default()
                }),
                ..Default::default()
            }))
        };
        let key = |app: &mut App, code| {
            app.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
        };
        app.on_msg(at("a", 60_000));
        for _ in 0..3 {
            key(&mut app, KeyCode::Char('.'));
        }
        assert_eq!(app.progress_ms(), 90_000);
        assert!(app.seek.sending && app.seek.again, "one request at a time");
        app.on_msg(at("a", 60_000));
        assert_eq!(app.progress_ms(), 90_000, "ignores the stale report");
        app.on_msg(Msg::SeekSent(None));
        assert!(app.seek.sending && !app.seek.again, "then the latest");
        app.on_msg(Msg::SeekSent(None));
        app.on_msg(at("a", 70_000));
        assert_eq!(app.progress_ms(), 90_000, "still too far off to be ours");
        app.on_msg(at("a", 90_400));
        assert_eq!(app.progress_ms(), 90_400, "a close report takes over");
        key(&mut app, KeyCode::Char(','));
        app.on_msg(Msg::SeekSent(None));
        app.on_msg(at("b", 1_000));
        assert_eq!(app.progress_ms(), 1_000, "a new track forgets the seek");

        // Synced lyrics scroll both ways, then follow the song again.
        app.tab = Tab::Now;
        app.show_lyrics = true;
        app.lyrics
            .insert("b".into(), Some(Lyrics::Synced(vec![(0, "x".into())])));
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Up);
        assert_eq!(app.synced_scroll(), -2);
        app.scrolled_at = Some(Instant::now() - Duration::from_secs(6));
        assert_eq!(app.synced_scroll(), 0);
        key(&mut app, KeyCode::Down);
        assert_eq!(app.synced_scroll(), 1, "starts again from the song");

        assert_eq!(app.no_lyrics(), None);
        for l in [Lyrics::NotFound, Lyrics::Instrumental] {
            app.lyrics.insert("b".into(), Some(l));
            let why = app.no_lyrics().expect("shows the visualizer");
            assert!(crate::i18n::lookup(crate::i18n::Lang::Ja, why).is_some());
        }
    }

    #[tokio::test]
    async fn repeat_and_shuffle_hold_until_spotify_catches_up() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let press = |app: &mut App, c| {
            app.on_event(Event::Key(KeyEvent::new(
                KeyCode::Char(c),
                KeyModifiers::NONE,
            )));
        };
        // Spotify still answers with how things were before.
        let old = || {
            Msg::Playback(Some(PlaybackState {
                repeat_state: "off".into(),
                ..Default::default()
            }))
        };
        let now = |app: &App| {
            let pb = app.playback.as_ref().unwrap();
            (pb.repeat_state.clone(), pb.shuffle_state)
        };
        app.on_msg(old());
        press(&mut app, 'r');
        press(&mut app, 's');
        app.on_msg(old());
        assert_eq!(now(&app), ("context".into(), true));
        press(&mut app, 'r');
        app.on_msg(old());
        assert_eq!(now(&app), ("track".into(), true));
        press(&mut app, 'r');
        assert_eq!(now(&app).0, "off");
        // One request at a time, then straight to the latest.
        assert_eq!(app.repeat.sending, Some("context"));
        app.on_msg(Msg::RepeatSent(None));
        assert_eq!(app.repeat.sending, Some("off"));
        press(&mut app, 'r');
        // Refused: show what Spotify says.
        app.on_msg(Msg::RepeatSent(Some("repeat: no".into())));
        app.on_msg(old());
        assert_eq!(now(&app), ("off".into(), true));
        assert_eq!(app.repeat.sending, None);
    }

    #[tokio::test]
    async fn picks_or_names_a_playlist_for_a_song() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let press = |app: &mut App, code| {
            app.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
        };
        let user = |id: &str| User {
            id: id.into(),
            ..Default::default()
        };
        let list = |name: &str, owner: &str, collaborative| Playlist {
            name: name.into(),
            owner: Some(user(owner)),
            collaborative,
            ..Default::default()
        };
        press(&mut app, KeyCode::Char('m'));
        assert!(app.playlist_picker.is_none(), "no song to add");
        app.on_msg(Msg::Me(user("me")));
        app.on_msg(Msg::Playlists(vec![
            list("Mine", "me", false),
            list("Theirs", "you", false),
            list("Ours", "you", true),
        ]));
        app.on_msg(Msg::Playback(Some(PlaybackState {
            item: Some(Track {
                uri: "spotify:track:a".into(),
                ..Default::default()
            }),
            ..Default::default()
        })));
        press(&mut app, KeyCode::Char('m'));
        let p = app.playlist_picker.as_ref().unwrap();
        let names: Vec<_> = p.lists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Mine", "Ours"]);
        // "New playlist…", with a name that's taken, then a new one.
        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Enter);
        for c in "mine".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        assert!(!app.playlist_picker.as_ref().unwrap().busy);
        press(&mut app, KeyCode::Char('2'));
        press(&mut app, KeyCode::Enter);
        assert!(app.playlist_picker.as_ref().unwrap().busy);
        app.on_msg(Msg::PlaylistDone(Ok("Created".into())));
        assert!(app.playlist_picker.is_none());
        app.on_msg(Msg::Liked("spotify:track:a".into(), true, true));
        assert_eq!(app.liked.get("spotify:track:a"), Some(&true));
    }

    /// Spotify's reports jump between the old song and the new one for a
    /// while; irie's own player doesn't.
    #[tokio::test]
    async fn removed_songs_are_skipped_once_despite_stale_reports() {
        use crate::api::Device;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        app.device_id = Some("me".into());
        let song = |uri: &str| Track {
            uri: uri.into(),
            duration_ms: 200_000,
            ..Default::default()
        };
        let report = |uri: &str| {
            Msg::Playback(Some(PlaybackState {
                is_playing: true,
                item: Some(song(uri)),
                device: Some(Device {
                    id: Some("me".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }))
        };
        let plays = |uri: &str| Msg::Speaker(SpeakerEvent::Changed(true, uri.into()));
        app.on_msg(report("a"));
        app.on_msg(plays("a"));
        app.tab = Tab::Queue;
        app.on_msg(Msg::Queue(Queue {
            currently_playing: None,
            queue: vec![song("b"), song("c"), song("d")],
        }));
        let press = |app: &mut App, c| {
            app.on_event(Event::Key(KeyEvent::new(
                KeyCode::Char(c),
                KeyModifiers::NONE,
            )));
        };
        // Remove b, and make c yours.
        press(&mut app, 'x');
        press(&mut app, 'K');
        assert_eq!(app.up_next.mine[0].uri, "c");
        assert_eq!(app.spotify_next().len(), 1);
        // Reports flip to b and back without using up its skip.
        app.on_msg(report("b"));
        app.on_msg(report("a"));
        assert!(!app.switching);
        // b really comes up: on to c, once.
        app.on_msg(plays("b"));
        assert!(app.switching && app.up_next.mine.is_empty());
        press(&mut app, 'n');
        app.on_msg(Msg::HandedOver(Ok(())));
        app.on_msg(plays("c"));
        assert!(!app.switching, "yours plays");
    }

    #[tokio::test]
    async fn volume_never_jumps_back_to_an_old_value() {
        use crate::api::Device;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let api = Api::new(Arc::new(crate::auth::Auth::for_test()));
        let mut app = App::new(api, None, "irie".into(), false, tx);
        let reported = |id: &str, v: u32| {
            Msg::Playback(Some(PlaybackState {
                device: Some(Device {
                    id: Some(id.into()),
                    volume_percent: Some(v),
                    ..Default::default()
                }),
                ..Default::default()
            }))
        };
        let press = |app: &mut App, keys: &str| {
            for c in keys.chars() {
                let code = if c == '\n' {
                    KeyCode::Enter
                } else {
                    KeyCode::Char(c)
                };
                app.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
            }
        };
        app.on_msg(reported("a", 50));
        press(&mut app, "+++");
        assert_eq!(app.volume_pct(), Some(65));
        assert_eq!(app.volume.sending, Some(55), "one request at a time");
        app.on_msg(reported("a", 50));
        assert_eq!(app.volume_pct(), Some(65), "ignores the stale report");
        app.on_msg(Msg::VolumeSent(None));
        assert_eq!(app.volume.sending, Some(65), "then straight to the latest");
        app.on_msg(Msg::VolumeSent(None));
        assert_eq!(app.volume.sending, None);
        app.on_msg(reported("a", 55));
        assert_eq!(app.volume_pct(), Some(65));

        press(&mut app, "]]]");
        assert_eq!(app.volume_pct(), Some(68));
        press(&mut app, "[V37\n");
        assert_eq!(app.volume_pct(), Some(37));
        press(&mut app, "V101\n");
        assert_eq!(app.volume_pct(), Some(37), "rejects more than 100");

        // Another device has its own volume, and old choices expire.
        app.on_msg(reported("b", 20));
        assert_eq!(app.volume_pct(), Some(20));
        app.volume.sending = None;
        app.volume.chosen = Some((37, Instant::now() - Duration::from_secs(5)));
        app.on_msg(reported("a", 80));
        assert_eq!(app.volume_pct(), Some(80));
    }

    #[test]
    fn continues_books_where_you_left_off() {
        let c = chapter;
        let fresh = [c("a", false, 0, false), c("b", true, 0, false)];
        assert_eq!(continue_at(&fresh), Some(1), "skips locked chapters");
        let midway = [
            c("a", true, 0, true),
            c("b", true, 5000, false),
            c("c", true, 0, false),
        ];
        assert_eq!(continue_at(&midway), Some(1));
        let between = [c("a", true, 0, true), c("b", true, 0, false)];
        assert_eq!(continue_at(&between), Some(1));
        assert_eq!(continue_at(&[c("a", true, 0, true)]), None);
        assert_eq!(continue_at(&[c("a", false, 0, false)]), None);

        let mixed = [
            c("a", true, 0, false),
            c("b", false, 0, false),
            c("c", true, 0, false),
        ];
        assert_eq!(chapters_from(&mixed, 0), ["a", "c"]);
        assert_eq!(
            chapters_from(&mixed, 1),
            ["b", "c"],
            "keeps the one asked for"
        );
        assert_eq!(
            chapters_line(&mixed),
            "3 chapters, 1 locked until you buy the book in Spotify"
        );
    }
}
