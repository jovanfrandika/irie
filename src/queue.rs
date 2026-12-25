//! What plays next, the parts irie can change. Spotify lets apps add to its
//! queue but not remove or move anything in it, so irie keeps the songs you
//! add in a list of its own, handing each to Spotify just before it's due,
//! and skips the ones of Spotify's you removed when they come up.

use crate::api::Track;

/// Hand the next song over with this much left of the current one.
const LEAD_MS: u64 = 15_000;
/// Further from the end than this, the current song isn't ending after all
/// (it was rewound, or plays again).
const FAR_MS: u64 = 30_000;

#[derive(Default)]
pub struct UpNext {
    /// Songs added in irie, in order.
    pub mine: Vec<Track>,
    /// Spotify's songs to skip when they come up; one entry each time.
    skip: Vec<String>,
    /// The song during which the last one was handed over.
    handed: Option<String>,
    /// Songs handed over that haven't come up yet: never skip these.
    given: Vec<String>,
}

impl UpNext {
    /// The next song to give Spotify, if it's time to.
    pub fn due(&mut self, current: &str, left_ms: u64) -> Option<Track> {
        if self.handed.as_deref() != Some(current) || left_ms > FAR_MS {
            self.handed = None;
        }
        if self.mine.is_empty() || self.handed.is_some() || left_ms > LEAD_MS {
            return None;
        }
        self.take(current)
    }

    /// The next song to give Spotify because the current one is skipped;
    /// `None` when Spotify already has one, or there's none.
    pub fn take(&mut self, current: &str) -> Option<Track> {
        if self.mine.is_empty() || self.handed.as_deref() == Some(current) {
            return None;
        }
        self.handed = Some(current.to_string());
        self.pull(0)
    }

    /// Take the song at `i` to give it to Spotify.
    pub fn pull(&mut self, i: usize) -> Option<Track> {
        let t = (i < self.mine.len()).then(|| self.mine.remove(i))?;
        self.given.push(t.uri.clone());
        Some(t)
    }

    /// Spotify didn't take it: first in line again.
    pub fn give_back(&mut self, t: Track) {
        if let Some(i) = self.given.iter().rposition(|u| *u == t.uri) {
            self.given.remove(i);
        }
        self.mine.insert(0, t);
        self.handed = None;
    }

    /// Spotify's own upcoming songs, without the removed ones.
    pub fn theirs(&self, queue: &[Track]) -> Vec<Track> {
        let mut skip = self.skip.clone();
        queue
            .iter()
            .filter(|t| match skip.iter().position(|u| *u == t.uri) {
                Some(i) => {
                    skip.remove(i);
                    false
                }
                None => true,
            })
            .cloned()
            .collect()
    }

    /// Remove one of Spotify's songs.
    pub fn skip_later(&mut self, uri: &str) {
        self.skip.push(uri.to_string());
    }

    /// Whether the song that just came up was removed.
    pub fn came_up(&mut self, uri: &str) -> bool {
        if let Some(i) = self.given.iter().position(|u| u == uri) {
            self.given.remove(i);
            return false;
        }
        match self.skip.iter().position(|u| u == uri) {
            Some(i) => {
                self.skip.remove(i);
                true
            }
            None => false,
        }
    }

    /// The user chose to play it, so don't skip it.
    pub fn wanted(&mut self, uri: &str) {
        self.skip.retain(|u| u != uri);
    }

    /// Forget removed songs that aren't coming up anymore.
    pub fn prune(&mut self, queue: &[Track]) {
        if !queue.is_empty() {
            self.skip.retain(|u| queue.iter().any(|t| t.uri == *u));
        }
    }

    /// Move the song at `i` one place; returns where it is now.
    pub fn shift(&mut self, i: usize, down: bool) -> usize {
        let to = if down { i + 1 } else { i.wrapping_sub(1) };
        if i >= self.mine.len() || to >= self.mine.len() {
            return i;
        }
        self.mine.swap(i, to);
        to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(names: &str) -> Vec<Track> {
        names
            .chars()
            .map(|c| Track {
                uri: c.to_string(),
                ..Default::default()
            })
            .collect()
    }

    fn uris(t: &[Track]) -> String {
        t.iter().map(|t| t.uri.as_str()).collect()
    }

    #[test]
    fn hands_over_one_song_at_a_time() {
        let mut q = UpNext {
            mine: songs("abc"),
            ..Default::default()
        };
        assert!(q.due("x", 60_000).is_none());
        assert_eq!(q.due("x", 14_000).unwrap().uri, "a");
        assert!(q.due("x", 10_000).is_none(), "only one for this song");
        assert!(q.take("x").is_none(), "Spotify has the next one already");
        assert_eq!(q.due("a", 9_000).unwrap().uri, "b");
        // Refused: tried again.
        q.give_back(songs("b").remove(0));
        assert_eq!(uris(&q.mine), "bc");
        assert_eq!(q.take("a").unwrap().uri, "b");
        // Rewound: the next one can follow the one Spotify has.
        assert!(q.due("a", 100_000).is_none());
        assert_eq!(q.due("a", 5_000).unwrap().uri, "c");
        assert!(q.due("c", 5_000).is_none());
    }

    #[test]
    fn hides_and_skips_removed_songs() {
        let mut q = UpNext::default();
        let theirs = songs("abcab");
        q.skip_later("a");
        assert_eq!(uris(&q.theirs(&theirs)), "bcab");
        q.skip_later("a");
        assert_eq!(uris(&q.theirs(&theirs)), "bcb");
        assert!(q.came_up("a"));
        assert!(!q.came_up("b"));
        q.wanted("a");
        assert!(!q.came_up("a"));
        q.skip_later("c");
        q.prune(&[]);
        assert_eq!(uris(&q.theirs(&theirs)), "abab");
        q.prune(&songs("ab"));
        assert!(!q.came_up("c"));
    }

    #[test]
    fn plays_a_song_moved_out_of_spotifys_order_once() {
        let mut q = UpNext::default();
        q.skip_later("a");
        q.mine = songs("a");
        assert_eq!(q.take("x").unwrap().uri, "a");
        assert!(!q.came_up("a"), "yours plays");
        assert!(q.came_up("a"), "Spotify's is skipped");
    }

    #[test]
    fn moves_songs() {
        let mut q = UpNext {
            mine: songs("abc"),
            ..Default::default()
        };
        assert_eq!(q.shift(0, true), 1);
        assert_eq!(q.shift(2, false), 1);
        assert_eq!(uris(&q.mine), "bca");
        assert_eq!(q.shift(0, false), 0);
        assert_eq!(q.shift(2, true), 2);
    }
}
