//! What's playing, settled from three sources that disagree for a while after
//! every change: Spotify's reports (which can be old, and jump back and forth
//! between the old state and the new one), what the user just chose, and
//! irie's own player, which is right about itself.
//!
//! - What the user chose is shown until Spotify catches up (`Choice`, `Seek`).
//! - While irie is the one playing, a report can't bring back a song its
//!   player has left, or undo a pause its player has made.
//! - On other devices, reports are all there is.

use crate::api::PlaybackState;
use std::time::{Duration, Instant};

/// Spotify can take about 15 seconds to catch up.
const CATCH_UP: Duration = Duration::from_secs(20);
/// Reports this soon after a change may be older than it.
const HOLD: Duration = Duration::from_secs(4);

pub struct Playback {
    /// What to show. `None` when nothing is active.
    pub now: Option<PlaybackState>,
    /// When `now`'s position was right.
    pub at: Instant,
    /// Spotify has answered at least once.
    pub loaded: bool,
    pub volume: Choice<u8>,
    pub repeat: Choice<&'static str>,
    pub shuffle: Choice<bool>,
    pub seek: Seek,
    playing: Choice<bool>,
    /// What irie's own player last said: the song, whether it's playing, when.
    heard: Option<(String, bool, Instant)>,
    /// Songs irie's player went on from, and when.
    left: Vec<(String, Instant)>,
    /// Spotify's last report was still about one of those.
    behind: bool,
    /// The last song that came up, for the queue.
    last_up: String,
}

/// What a report changed.
#[derive(Debug, Default, PartialEq)]
pub struct Reported {
    pub new_song: bool,
    /// Something Spotify accepted and then didn't do.
    pub ignored: Option<&'static str>,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            now: None,
            at: Instant::now(),
            loaded: false,
            volume: Choice::default(),
            repeat: Choice::default(),
            shuffle: Choice::default(),
            seek: Seek::default(),
            playing: Choice::default(),
            heard: None,
            left: vec![],
            behind: false,
            last_up: String::new(),
        }
    }
}

fn uri_of(pb: &Option<PlaybackState>) -> Option<String> {
    Some(pb.as_ref()?.item.as_ref()?.uri.clone())
}

impl Playback {
    /// The URI of the song shown.
    pub fn uri(&self) -> Option<String> {
        uri_of(&self.now)
    }

    pub fn is_playing(&self) -> bool {
        self.now.as_ref().is_some_and(|p| p.is_playing)
    }

    pub fn progress_ms(&self) -> u64 {
        let Some(pb) = &self.now else { return 0 };
        let dur = pb.item.as_ref().map(|t| t.duration_ms).unwrap_or(u64::MAX);
        if let Some(ms) = self.seek.expected(pb.is_playing) {
            return ms.min(dur);
        }
        let base = pb.progress_ms.unwrap_or(0);
        if pb.is_playing {
            (base + self.at.elapsed().as_millis() as u64).min(dur)
        } else {
            base
        }
    }

    /// Whether Spotify still has to catch up, so it's worth asking often.
    pub fn waiting(&self) -> bool {
        self.behind
            || self.playing.chosen.is_some()
            || self.repeat.chosen.is_some()
            || self.shuffle.chosen.is_some()
    }

    /// The user pressed play or pause.
    pub fn toggle(&mut self) {
        let progress = self.progress_ms();
        let song = self.uri();
        if let Some(pb) = &mut self.now {
            pb.progress_ms = Some(progress);
            pb.is_playing = !pb.is_playing;
            self.at = Instant::now();
            self.playing.of = song;
            self.playing.choose(pb.is_playing);
        }
    }

    /// True the first time a song comes up.
    pub fn came_up(&mut self, uri: &str) -> bool {
        let new = !uri.is_empty() && uri != self.last_up;
        if new {
            self.last_up = uri.to_string();
        }
        new
    }

    /// irie's own player changed song, paused or started.
    pub fn heard(&mut self, uri: &str, playing: bool) {
        let before = self.heard.take().map(|(u, ..)| u);
        if uri.is_empty() {
            return;
        }
        if before.as_deref() != Some(uri) {
            let now = Instant::now();
            for old in [before, self.uri()].into_iter().flatten() {
                self.left.retain(|(u, _)| *u != old);
                self.left.push((old, now));
            }
        }
        self.left
            .retain(|(u, at)| u != uri && at.elapsed() < CATCH_UP);
        self.heard = Some((uri.to_string(), playing, Instant::now()));
    }

    /// irie's own player is gone.
    pub fn forget_player(&mut self) {
        self.heard = None;
        self.left.clear();
        self.behind = false;
    }

    /// Spotify's report. `ours`: it's about irie's own player.
    pub fn report(&mut self, mut pb: Option<PlaybackState>, ours: bool) -> Reported {
        let shown = self.uri();
        self.left.retain(|(_, at)| at.elapsed() < CATCH_UP);
        let reported = uri_of(&pb);
        let gone = |uri: &Option<String>| {
            uri.as_ref()
                .is_some_and(|u| self.left.iter().any(|(l, _)| l == u))
        };
        self.behind = ours && gone(&reported);
        // It would bring back a song that's over. Keep the one shown, unless
        // that's an old one too and there's nothing better yet.
        if self.behind && !gone(&shown) {
            let progress = self.progress_ms();
            if let (Some(pb), Some(now)) = (&mut pb, self.now.take())
                && now.item.is_some()
            {
                pb.item = now.item;
                pb.context = now.context;
                pb.actions = now.actions;
                pb.is_playing = now.is_playing;
                pb.progress_ms = Some(progress);
            }
        }
        self.now = pb;
        self.at = Instant::now();
        self.loaded = true;
        self.keep_volume();
        self.keep_playing(ours);
        let ignored = self.keep_modes();
        self.keep_seek();
        Reported {
            new_song: self.uri() != shown,
            ignored,
        }
    }

    fn keep_volume(&mut self) {
        let Some(d) = self.now.as_mut().and_then(|p| p.device.as_mut()) else {
            return;
        };
        if d.id == self.volume.of
            && let Some(v) = self.volume.held()
        {
            d.volume_percent = Some(v as u32);
        }
    }

    fn keep_playing(&mut self, ours: bool) {
        let song = self.uri();
        let heard = self
            .heard
            .as_ref()
            .filter(|(.., at)| ours && at.elapsed() < CATCH_UP)
            .map(|&(_, playing, _)| playing);
        let held = self.playing.held().filter(|_| self.playing.of == song);
        // Nothing left to wait for once the player itself agrees.
        if held.is_none() || held == heard {
            self.playing = Choice::default();
        }
        if let (Some(pb), Some(playing)) = (&mut self.now, held.or(heard)) {
            pb.is_playing = playing;
        }
    }

    fn keep_modes(&mut self) -> Option<&'static str> {
        let pb = self.now.as_mut()?;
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
        ignored
    }

    fn keep_seek(&mut self) {
        let Some(pb) = &self.now else { return };
        let uri = pb.item.as_ref().map(|t| t.uri.as_str()).unwrap_or_default();
        if uri != self.seek.uri {
            self.seek.target = None;
            return;
        }
        let Some(want) = self.seek.expected(pb.is_playing) else {
            return;
        };
        let got = pb.progress_ms.unwrap_or(0);
        if !self.seek.sending && got.abs_diff(want) <= Seek::CLOSE_MS {
            self.seek.target = None;
        }
    }
}

/// Where the user last seeked to, and whether Spotify has been told.
#[derive(Default)]
pub struct Seek {
    /// The position chosen, and when.
    pub target: Option<(u64, Instant)>,
    pub sending: bool,
    /// Seeked again while a request was out.
    pub again: bool,
    /// The track it was for.
    pub uri: String,
}

impl Seek {
    /// A report this close to where we expect to be means the seek landed.
    const CLOSE_MS: u64 = 1_500;

    /// Where playback should be now, while that's still fresher than what
    /// Spotify reports.
    fn expected(&self, playing: bool) -> Option<u64> {
        let (ms, at) = self
            .target
            .filter(|(_, at)| self.sending || at.elapsed() < HOLD)?;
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
/// shuffle, playing or not), and whether Spotify has been told.
pub struct Choice<T> {
    /// What it was for: the volume's device, or the song paused.
    pub of: Option<String>,
    pub chosen: Option<(T, Instant)>,
    pub sending: Option<T>,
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
            of: None,
            chosen: None,
            sending: None,
        }
    }
}

impl<T: Copy + PartialEq> Choice<T> {
    /// Returns true if a request should start now.
    pub fn choose(&mut self, v: T) -> bool {
        self.chosen = Some((v, Instant::now()));
        self.sending.is_none()
    }

    pub fn start(&mut self) -> Option<T> {
        self.sending = self.chosen.map(|(v, _)| v);
        self.sending
    }

    /// Returns true if it changed again while sending.
    pub fn finish(&mut self) -> bool {
        let sent = self.sending.take();
        self.chosen.is_some_and(|(v, _)| Some(v) != sent)
    }

    /// Whether Spotify's report agrees with the choice yet.
    fn settle(&mut self, reported: T) -> Settled<T> {
        let Some((v, at)) = self.chosen else {
            return Settled::Done;
        };
        // The report may be older than the request.
        if self.sending.is_some() || at.elapsed() < HOLD {
            return Settled::Waiting(v);
        }
        if v != reported && at.elapsed() < CATCH_UP {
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
            .filter(|(_, at)| self.sending.is_some() || at.elapsed() < HOLD)
            .map(|(v, _)| v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Track;

    fn state(uri: &str, playing: bool, ms: u64) -> Option<PlaybackState> {
        Some(PlaybackState {
            is_playing: playing,
            progress_ms: Some(ms),
            item: Some(Track {
                uri: uri.into(),
                duration_ms: 200_000,
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    fn shown(p: &Playback) -> (String, bool) {
        (p.uri().unwrap(), p.is_playing())
    }

    fn ago(secs: u64) -> Instant {
        Instant::now() - Duration::from_secs(secs)
    }

    #[test]
    fn old_songs_dont_come_back() {
        let mut p = Playback::default();
        p.report(state("a", true, 190_000), true);
        p.heard("a", true);
        p.heard("b", true);
        // Nothing to show for b yet, so ask again soon.
        assert!(!p.report(state("a", true, 199_000), true).new_song);
        assert!(p.waiting());
        assert!(p.report(state("b", true, 1_000), true).new_song);
        assert!(!p.waiting());
        assert!(!p.report(state("a", true, 199_000), true).new_song);
        assert_eq!(shown(&p), ("b".into(), true));
        assert!(p.progress_ms() < 5_000, "b's position, not a's");
        // Skipping on: neither comes back.
        p.heard("c", true);
        p.report(state("c", true, 0), true);
        for old in ["a", "b"] {
            p.report(state(old, true, 9), true);
            assert_eq!(p.uri().unwrap(), "c");
        }
        // Really going back is fine.
        p.heard("b", true);
        p.report(state("b", true, 0), true);
        assert_eq!(p.uri().unwrap(), "b");
    }

    #[test]
    fn reports_win_elsewhere_and_in_the_end() {
        let mut p = Playback::default();
        p.report(state("a", true, 0), true);
        p.heard("a", true);
        p.heard("b", true);
        p.report(state("b", true, 0), true);
        // The phone took over, with the song irie had before.
        p.report(state("a", true, 0), false);
        assert_eq!(p.uri().unwrap(), "a");
        // Spotify may know a song by another URI than the player does.
        p.report(state("b", true, 0), true);
        p.heard("c", true);
        p.report(state("c-relinked", true, 0), true);
        assert_eq!(p.uri().unwrap(), "c-relinked");
        // Too long to be merely late.
        for l in &mut p.left {
            l.1 = ago(21);
        }
        p.report(state("a", true, 0), true);
        assert_eq!(p.uri().unwrap(), "a");
        assert!(!p.waiting());
        p.report(None, false);
        assert!(p.now.is_none());
    }

    #[test]
    fn pausing_holds() {
        // On another device: for a few seconds.
        let mut p = Playback::default();
        p.report(state("a", true, 5_000), false);
        p.toggle();
        p.report(state("a", true, 6_000), false);
        assert_eq!(shown(&p), ("a".into(), false));
        assert!(p.waiting());
        p.playing.chosen = Some((false, ago(5)));
        p.report(state("a", true, 9_000), false);
        assert!(p.is_playing() && !p.waiting(), "it didn't pause after all");
        // Another song is another matter.
        p.toggle();
        p.report(state("b", true, 0), false);
        assert_eq!(shown(&p), ("b".into(), true));

        // On irie: until Spotify agrees with its player.
        let mut p = Playback::default();
        p.report(state("a", true, 5_000), true);
        p.heard("a", true);
        p.toggle();
        p.heard("a", false);
        p.report(state("a", true, 6_000), true);
        assert!(!p.is_playing() && !p.waiting());
        p.report(state("a", true, 7_000), true);
        assert!(!p.is_playing());
        // Paused by the player alone, such as when headphones come off.
        p.heard("a", true);
        p.heard("a", false);
        p.report(state("a", true, 7_000), true);
        assert!(!p.is_playing());
        p.heard.as_mut().unwrap().2 = ago(21);
        p.report(state("a", true, 7_000), true);
        assert!(p.is_playing());
    }

    #[test]
    fn says_when_spotify_ignores_a_choice() {
        let mut p = Playback::default();
        p.report(state("a", true, 0), true);
        p.repeat.choose("track");
        assert_eq!(p.report(state("a", true, 0), true).ignored, None);
        assert_eq!(p.now.as_ref().unwrap().repeat_state, "track");
        p.repeat.chosen = Some(("track", ago(21)));
        assert!(p.report(state("a", true, 0), true).ignored.is_some());
        assert_eq!(p.now.as_ref().unwrap().repeat_state, "");
    }
}
