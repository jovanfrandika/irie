//! macOS: irie in the menu bar, and in the system's Now Playing (Control
//! Center, the lock screen, the media keys, AirPods and headphone buttons).
//!
//! Lives in the player helper (`irie player-host`), next to the Touch Bar.
//! Clicks and key presses are written to stdout as
//! `{"type":"control","action":...,"value":...}` for irie to act on; irie
//! sends back what's playing (`set_state`).

use crate::i18n::tr;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{AllocAnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSCellImagePosition, NSImage, NSMenu, NSMenuItem, NSSlider, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength, NSView,
};
use objc2_core_foundation::CGSize;
use objc2_foundation::{
    NSData, NSDictionary, NSNumber, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
    MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
    MPMediaItemPropertyTitle, MPNowPlayingInfoCenter, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState, MPRemoteCommandCenter,
    MPRemoteCommandEvent,
};
use std::io::Write;
use std::ptr::NonNull;

/// Tell irie what was clicked or pressed.
fn send(action: &str, value: Option<f64>) {
    debug(&format!("pressed: {action} {value:?}"));
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "{}",
        serde_json::json!({ "type": "control", "action": action, "value": value })
    );
    let _ = out.flush();
}

/// With `IRIE_MEDIA_DEBUG=<file>`, notes on what was shown go to that file.
fn debug(msg: &str) {
    if let Some(path) = std::env::var_os("IRIE_MEDIA_DEBUG") {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{msg}");
        }
    }
}

/// MPRemoteCommandHandlerStatus: done.
const HANDLED: isize = 0;

define_class!(
    /// Receives menu clicks and the system's play / pause / skip / seek.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct IrieMediaTarget;

    impl IrieMediaTarget {
        #[unsafe(method(toggle:))]
        fn toggle(&self, _sender: Option<&AnyObject>) {
            send("toggle", None);
        }

        #[unsafe(method(next:))]
        fn next(&self, _sender: Option<&AnyObject>) {
            send("next", None);
        }

        #[unsafe(method(prev:))]
        fn prev(&self, _sender: Option<&AnyObject>) {
            send("prev", None);
        }

        #[unsafe(method(volume:))]
        fn volume(&self, sender: &NSSlider) {
            send("volume", Some(sender.doubleValue().round()));
        }

        #[unsafe(method(remotePlay:))]
        fn remote_play(&self, _e: &MPRemoteCommandEvent) -> isize {
            send("play", None);
            HANDLED
        }

        #[unsafe(method(remotePause:))]
        fn remote_pause(&self, _e: &MPRemoteCommandEvent) -> isize {
            send("pause", None);
            HANDLED
        }

        #[unsafe(method(remoteToggle:))]
        fn remote_toggle(&self, _e: &MPRemoteCommandEvent) -> isize {
            send("toggle", None);
            HANDLED
        }

        #[unsafe(method(remoteNext:))]
        fn remote_next(&self, _e: &MPRemoteCommandEvent) -> isize {
            send("next", None);
            HANDLED
        }

        #[unsafe(method(remotePrev:))]
        fn remote_prev(&self, _e: &MPRemoteCommandEvent) -> isize {
            send("prev", None);
            HANDLED
        }

        #[unsafe(method(remoteSeek:))]
        fn remote_seek(&self, e: &MPChangePlaybackPositionCommandEvent) -> isize {
            // SAFETY: a plain property.
            let secs = unsafe { e.positionTime() };
            send("seek", Some((secs * 1000.0).round()));
            HANDLED
        }
    }

    unsafe impl NSObjectProtocol for IrieMediaTarget {}
);

/// What irie is playing, as sent with each change.
#[derive(Default, PartialEq)]
pub struct State {
    playing: bool,
    title: String,
    artist: String,
    album: String,
    cover: String,
    device: String,
    duration_ms: f64,
    progress_ms: f64,
    volume: Option<f64>,
}

impl State {
    pub fn from_json(v: &serde_json::Value) -> Self {
        let s = |k: &str| {
            v.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string()
        };
        let n = |k: &str| v.get(k).and_then(|x| x.as_f64());
        Self {
            playing: v.get("playing").and_then(|x| x.as_bool()).unwrap_or(false),
            title: s("title"),
            artist: s("artist"),
            album: s("album"),
            cover: s("cover"),
            device: s("device"),
            duration_ms: n("duration_ms").unwrap_or(0.0),
            progress_ms: n("progress_ms").unwrap_or(0.0),
            volume: n("volume"),
        }
    }
}

/// Shorten to `max` characters, with an ellipsis.
fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    }
}

fn item(
    title: &str,
    action: Option<Sel>,
    target: &IrieMediaTarget,
    mtm: MainThreadMarker,
) -> Retained<NSMenuItem> {
    // SAFETY: a standard menu item; the target outlives it.
    let it = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(""),
        )
    };
    if action.is_some() {
        // SAFETY: the target implements the action.
        unsafe { it.setTarget(Some(target)) };
    }
    it
}

/// The menu bar item: a note, the song's title while playing, and a menu
/// with what's playing, the controls and the volume.
pub struct MenuBar {
    status: Retained<NSStatusItem>,
    song: Retained<NSMenuItem>,
    artist: Retained<NSMenuItem>,
    device: Retained<NSMenuItem>,
    toggle: Retained<NSMenuItem>,
    next: Retained<NSMenuItem>,
    prev: Retained<NSMenuItem>,
    volume_label: Retained<NSMenuItem>,
    volume_item: Retained<NSMenuItem>,
    slider: Retained<NSSlider>,
    _menu: Retained<NSMenu>,
}

impl MenuBar {
    fn new(mtm: MainThreadMarker, target: &IrieMediaTarget) -> Self {
        let status =
            NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = status.button(mtm) {
            let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str("music.note"),
                Some(&NSString::from_str("irie")),
            );
            if let Some(image) = image {
                image.setTemplate(true);
                button.setImage(Some(&image));
                button.setImagePosition(NSCellImagePosition::ImageLeading);
            } else {
                button.setTitle(&NSString::from_str("irie"));
            }
        }
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let song = item("", None, target, mtm);
        let artist = item("", None, target, mtm);
        let device = item("", None, target, mtm);
        for i in [&song, &artist, &device] {
            i.setEnabled(false);
            menu.addItem(i);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let toggle = item("", Some(sel!(toggle:)), target, mtm);
        let next = item("", Some(sel!(next:)), target, mtm);
        let prev = item("", Some(sel!(prev:)), target, mtm);
        for i in [&toggle, &next, &prev] {
            menu.addItem(i);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let volume_label = item("", None, target, mtm);
        volume_label.setEnabled(false);
        menu.addItem(&volume_label);
        // SAFETY: the target implements volume:.
        let slider = unsafe {
            NSSlider::sliderWithValue_minValue_maxValue_target_action(
                50.0,
                0.0,
                100.0,
                Some(target),
                Some(sel!(volume:)),
                mtm,
            )
        };
        slider.setFrame(NSRect::new(
            NSPoint::new(20.0, 4.0),
            NSSize::new(180.0, 22.0),
        ));
        let holder = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(220.0, 30.0)),
        );
        holder.addSubview(&slider);
        let volume_item = item("", None, target, mtm);
        volume_item.setView(Some(&holder));
        menu.addItem(&volume_item);
        status.setMenu(Some(&menu));
        let mut me = Self {
            status,
            song,
            artist,
            device,
            toggle,
            next,
            prev,
            volume_label,
            volume_item,
            slider,
            _menu: menu,
        };
        me.show(&State::default());
        me
    }

    fn show(&mut self, s: &State) {
        let mtm = MainThreadMarker::from(&*self.toggle);
        let set = |i: &NSMenuItem, t: &str| i.setTitle(&NSString::from_str(t));
        let nothing = s.title.is_empty();
        set(
            &self.song,
            if nothing {
                tr("Nothing playing")
            } else {
                &s.title
            },
        );
        self.artist.setHidden(nothing || s.artist.is_empty());
        let by = if s.album.is_empty() {
            s.artist.clone()
        } else {
            format!("{} — {}", s.artist, s.album)
        };
        set(&self.artist, &short(&by, 60));
        self.device.setHidden(s.device.is_empty());
        set(&self.device, &crate::i18n::trf("on {}", &[&s.device]));
        set(&self.toggle, tr(if s.playing { "Pause" } else { "Play" }));
        set(&self.next, tr("Next"));
        set(&self.prev, tr("Previous"));
        for i in [&self.toggle, &self.next, &self.prev] {
            i.setEnabled(!s.device.is_empty());
        }
        set(&self.volume_label, tr("Volume"));
        let can = s.volume.is_some();
        self.volume_label.setHidden(!can);
        self.volume_item.setHidden(!can);
        if let Some(v) = s.volume {
            self.slider.setDoubleValue(v);
        }
        if std::env::var_os("IRIE_MEDIA_DEBUG").is_some() {
            let items: Vec<String> = [
                &self.song,
                &self.artist,
                &self.device,
                &self.toggle,
                &self.next,
                &self.prev,
                &self.volume_label,
            ]
            .iter()
            .filter(|i| !i.isHidden())
            .map(|i| {
                format!(
                    "{}{}",
                    i.title(),
                    if i.isEnabled() { "" } else { " (grey)" }
                )
            })
            .collect();
            debug(&format!(
                "menu: {} | slider {}",
                items.join(" / "),
                self.slider.doubleValue()
            ));
        }
        if let Some(button) = self.status.button(mtm) {
            let title = if s.playing && !s.title.is_empty() {
                format!(" {}", short(&s.title, 28))
            } else {
                String::new()
            };
            button.setTitle(&NSString::from_str(&title));
            debug(&format!("menu bar: title {title:?}"));
        }
    }
}

impl Drop for MenuBar {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.status);
    }
}

/// irie in the system's Now Playing, and the media keys.
pub struct NowPlaying {
    target: Retained<IrieMediaTarget>,
    art: Option<(String, Retained<NSImage>)>,
}

impl NowPlaying {
    fn new(target: Retained<IrieMediaTarget>) -> Self {
        // SAFETY: the shared command center; our target implements every action.
        unsafe {
            let c = MPRemoteCommandCenter::sharedCommandCenter();
            let add = |cmd: Retained<objc2_media_player::MPRemoteCommand>, s: Sel| {
                cmd.setEnabled(true);
                cmd.addTarget_action(&target, s);
            };
            add(c.playCommand(), sel!(remotePlay:));
            add(c.pauseCommand(), sel!(remotePause:));
            add(c.togglePlayPauseCommand(), sel!(remoteToggle:));
            add(c.nextTrackCommand(), sel!(remoteNext:));
            add(c.previousTrackCommand(), sel!(remotePrev:));
            add(
                Retained::into_super(c.changePlaybackPositionCommand()),
                sel!(remoteSeek:),
            );
        }
        Self { target, art: None }
    }

    fn show(&mut self, s: &State) {
        // SAFETY: the default Now Playing center, with documented keys.
        unsafe {
            let center = MPNowPlayingInfoCenter::defaultCenter();
            if s.title.is_empty() {
                center.setNowPlayingInfo(None);
                center.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
                return;
            }
            let mut keys: Vec<&NSString> = vec![
                MPMediaItemPropertyTitle,
                MPMediaItemPropertyArtist,
                MPMediaItemPropertyAlbumTitle,
                MPMediaItemPropertyPlaybackDuration,
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                MPNowPlayingInfoPropertyPlaybackRate,
            ];
            let text = |t: &str| -> Retained<AnyObject> {
                Retained::into_super(Retained::into_super(NSString::from_str(t)))
            };
            let num = |n: f64| -> Retained<AnyObject> {
                Retained::into_super(Retained::into_super(Retained::into_super(
                    NSNumber::new_f64(n),
                )))
            };
            let mut values = vec![
                text(&s.title),
                text(&s.artist),
                text(&s.album),
                num(s.duration_ms / 1000.0),
                num(s.progress_ms / 1000.0),
                num(if s.playing { 1.0 } else { 0.0 }),
            ];
            if let Some((url, image)) = &self.art
                && *url == s.cover
            {
                let image = image.clone();
                let size = image.size();
                let block = block2::RcBlock::new(move |_: CGSize| -> NonNull<NSImage> {
                    NonNull::from(&*image)
                });
                let art = MPMediaItemArtwork::initWithBoundsSize_requestHandler(
                    MPMediaItemArtwork::alloc(),
                    size,
                    &block,
                );
                keys.push(MPMediaItemPropertyArtwork);
                values.push(Retained::into_super(Retained::into_super(art)));
            }
            let info = NSDictionary::from_retained_objects(&keys, &values);
            center.setNowPlayingInfo(Some(&info));
            center.setPlaybackState(if s.playing {
                MPNowPlayingPlaybackState::Playing
            } else {
                MPNowPlayingPlaybackState::Paused
            });
            debug(&format!(
                "now playing: {} keys, state {}, art {}",
                center.nowPlayingInfo().map(|d| d.count()).unwrap_or(0),
                center.playbackState().0,
                self.art.is_some()
            ));
        }
    }
}

impl Drop for NowPlaying {
    fn drop(&mut self) {
        // SAFETY: as in new().
        unsafe {
            let c = MPRemoteCommandCenter::sharedCommandCenter();
            for cmd in [
                c.playCommand(),
                c.pauseCommand(),
                c.togglePlayPauseCommand(),
                c.nextTrackCommand(),
                c.previousTrackCommand(),
                Retained::into_super(c.changePlaybackPositionCommand()),
            ] {
                cmd.removeTarget(Some(&self.target));
            }
            MPNowPlayingInfoCenter::defaultCenter().setNowPlayingInfo(None);
        }
    }
}

/// Both, as turned on in the config.
pub struct Media {
    menu: Option<MenuBar>,
    now: Option<NowPlaying>,
    state: State,
}

impl Media {
    pub fn start(mtm: MainThreadMarker, menu_bar: bool, now_playing: bool) -> Self {
        // SAFETY: plain NSObject init.
        let target: Retained<IrieMediaTarget> =
            unsafe { msg_send![IrieMediaTarget::alloc(mtm), init] };
        Self {
            menu: menu_bar.then(|| MenuBar::new(mtm, &target)),
            now: now_playing.then(|| NowPlaying::new(target.clone())),
            state: State::default(),
        }
    }

    /// Show a new state. Returns a cover to fetch, if it's a new one.
    pub fn set_state(&mut self, v: &serde_json::Value) -> Option<String> {
        if let Some(lang) = v
            .get("lang")
            .and_then(|l| l.as_str())
            .and_then(crate::i18n::Lang::parse)
        {
            crate::i18n::set(lang);
        }
        let s = State::from_json(v);
        if s == self.state {
            return None;
        }
        if let Some(m) = self.menu.as_mut() {
            m.show(&s);
        }
        let mut fetch = None;
        if let Some(n) = self.now.as_mut() {
            n.show(&s);
            if !s.cover.is_empty() && n.art.as_ref().is_none_or(|(u, _)| *u != s.cover) {
                fetch = Some(s.cover.clone());
            }
        }
        self.state = s;
        fetch
    }

    /// A cover arrived (fetched off the main thread).
    pub fn set_art(&mut self, url: String, bytes: Vec<u8>) {
        let Some(n) = self.now.as_mut() else { return };
        if url != self.state.cover {
            return;
        }
        let data = NSData::with_bytes(&bytes);
        let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
            return;
        };
        n.art = Some((url, image));
        n.show(&self.state);
    }
}

/// Download a cover; run it off the main thread.
pub fn fetch_cover(url: &str) -> Option<Vec<u8>> {
    let u = NSURL::URLWithString(&NSString::from_str(url))?;
    let data = NSData::dataWithContentsOfURL(&u)?;
    Some(data.to_vec())
}
