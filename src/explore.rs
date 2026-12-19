//! Things to listen to that you didn't ask for by name.
//!
//! Spotify keeps its own recommendations (Discover Weekly, Release Radar, the
//! browse pages) away from personal apps. What it does share is your top
//! artists and a search that can be limited to releases from the last two
//! weeks, so irie builds its own lists from those.

use crate::api::{Album, Api, Artist, TimeRange, Track, uri_id};
use crate::i18n::{tr, trf};
use anyhow::{Result, bail};
use chrono::{DateTime, Local};
use futures::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Mix,
    Yours,
    Everyone,
}

impl List {
    pub const ALL: [List; 3] = [List::Mix, List::Yours, List::Everyone];

    pub fn title(self) -> &'static str {
        match self {
            List::Mix => "Weekly mix",
            List::Yours => "New from your artists",
            List::Everyone => "New on Spotify",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            List::Mix => "every Monday",
            List::Yours => "",
            List::Everyone => "popular",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            List::Mix => "explore:mix",
            List::Yours => "explore:yours",
            List::Everyone => "explore:everyone",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.key() == key)
    }
    /// Lists are kept until this changes: weekly for the mix, daily for the rest.
    fn stamp(self, now: DateTime<Local>) -> String {
        let format = if self == List::Mix {
            "%G-W%V"
        } else {
            "%Y-%m-%d"
        };
        now.format(format).to_string()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    stamp: String,
    /// How many times this mix was swapped for another.
    round: u32,
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
}

impl Found {
    pub fn subtitle(&self, list: List) -> String {
        match list {
            List::Mix => trf(
                "{} songs you haven't played lately · new every Monday",
                &[&self.tracks.len()],
            ),
            List::Yours => tr("Last two weeks, up to 3 songs each · B opens the release").into(),
            List::Everyone => trf("{} popular releases, last two weeks", &[&self.albums.len()]),
        }
    }
}

type Saved = HashMap<String, Found>;

fn load(file: &Path) -> Saved {
    std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// The list, from disk if it's still current. `again` asks for a fresh one.
pub async fn get(
    api: &Api,
    list: List,
    file: Option<&Path>,
    played: &HashSet<String>,
    again: bool,
) -> Result<Found> {
    let stamp = list.stamp(Local::now());
    let old = file
        .and_then(|f| load(f).remove(list.key()))
        .filter(|f| f.stamp == stamp);
    let round = match old {
        Some(f) if !again => return Ok(f),
        Some(f) => f.round + 1,
        None => 0,
    };
    let (tracks, albums, complete) = match list {
        List::Mix => {
            let (t, ok) = mix(api, &format!("{stamp}/{round}"), played).await?;
            (t, vec![], ok)
        }
        List::Yours => {
            let (t, ok) = from_your_artists(api).await?;
            (t, vec![], ok)
        }
        List::Everyone => (vec![], distinct(api.new_albums(30).await?), true),
    };
    let found = Found {
        stamp,
        round,
        tracks,
        albums,
    };
    // Don't hold on to a list with holes in it.
    if complete && let Some(f) = file {
        let mut saved = load(f);
        saved.insert(list.key().into(), found.clone());
        if let Err(e) = write(f, &saved) {
            log::warn!("explore: {e:#}");
        }
    }
    Ok(found)
}

fn write(file: &Path, saved: &Saved) -> Result<()> {
    let tmp = file.with_extension("tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(&tmp)?.write_all(&serde_json::to_vec(saved)?)?;
    std::fs::rename(&tmp, file)?;
    Ok(())
}

/// Artists you play, the recent ones first.
async fn your_artists(api: &Api) -> Result<Vec<Artist>> {
    let (short, medium) = tokio::join!(
        api.top_artists(TimeRange::Short),
        api.top_artists(TimeRange::Medium)
    );
    let mut all = short?;
    all.extend(medium?);
    let mut seen = HashSet::new();
    all.retain(|a| !a.uri.is_empty() && seen.insert(a.uri.clone()));
    if all.is_empty() {
        bail!(
            "{}",
            tr("Spotify doesn't know your top artists yet; play some music first")
        );
    }
    Ok(all)
}

/// Run one request per input, a few at a time. The flag is false if any failed.
async fn each<T, R, F>(inputs: Vec<T>, f: impl Fn(T) -> F) -> Result<(Vec<R>, bool)>
where
    F: Future<Output = Result<R>>,
{
    let results: Vec<Result<R>> = stream::iter(inputs).map(f).buffered(4).collect().await;
    let total = results.len();
    let mut out = vec![];
    let mut error = None;
    for r in results {
        match r {
            Ok(v) => out.push(v),
            Err(e) => {
                log::warn!("explore: {e:#}");
                error = Some(e);
            }
        }
    }
    match error {
        Some(e) if out.is_empty() => Err(e),
        _ => {
            let complete = out.len() == total;
            Ok((out, complete))
        }
    }
}

const MIX_ARTISTS: usize = 12;
const MIX_SONGS_EACH: usize = 3;

async fn mix(api: &Api, seed: &str, played: &HashSet<String>) -> Result<(Vec<Track>, bool)> {
    let (artists, top, recent) = tokio::join!(
        your_artists(api),
        api.top_tracks(TimeRange::Short),
        api.recently_played()
    );
    let mut known = played.clone();
    known.extend(top?.into_iter().chain(recent?).map(|t| t.uri));
    let mut artists = artists?;
    artists.sort_by_key(|a| shuffle_key(seed, &a.uri));
    artists.truncate(MIX_ARTISTS);
    let (songs, complete) = each(artists, |a| async move {
        let mut hits = api.search_tracks(&format!("artist:\"{}\"", a.name)).await?;
        // Search also matches similar names.
        hits.retain(|t| t.artists.iter().any(|x| x.uri == a.uri));
        Ok(hits)
    })
    .await?;
    Ok((pick_mix(songs, seed, &known), complete))
}

/// A few unfamiliar songs from each artist, shuffled the same way for a seed.
fn pick_mix(by_artist: Vec<Vec<Track>>, seed: &str, known: &HashSet<String>) -> Vec<Track> {
    let mut seen = HashSet::new();
    let mut out: Vec<Track> = vec![];
    for mut songs in by_artist {
        songs.retain(|t| !known.contains(&t.uri));
        songs.sort_by_key(|t| shuffle_key(seed, &t.uri));
        out.extend(
            songs
                .into_iter()
                // The same song is often on several releases.
                .filter(|t| seen.insert((t.name.to_lowercase(), t.artist_line())))
                .take(MIX_SONGS_EACH),
        );
    }
    out.sort_by_key(|t| shuffle_key(seed, &t.name));
    out
}

/// FNV-1a: a stable order that looks random.
fn shuffle_key(seed: &str, s: &str) -> u64 {
    let mut h = seed
        .bytes()
        .chain(s.bytes())
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
        });
    h ^= h >> 32;
    h.wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

async fn from_your_artists(api: &Api) -> Result<(Vec<Track>, bool)> {
    let mut artists = your_artists(api).await?;
    artists.truncate(25);
    let (found, all_searched) = each(artists, |a| async move {
        let mut albums = api.new_albums_by(&a.name).await?;
        albums.retain(|x| x.artists.iter().any(|y| y.uri == a.uri));
        Ok(albums)
    })
    .await?;
    let mut albums = distinct(found.into_iter().flatten().collect());
    albums.sort_by(|a, b| b.release_date.cmp(&a.release_date));
    albums.truncate(20);
    let (songs, all_opened) = each(albums, |a| async move {
        let (_, mut tracks) = api.album(uri_id(&a.uri)).await?;
        tracks.truncate(3);
        Ok(tracks)
    })
    .await?;
    Ok((
        songs.into_iter().flatten().collect(),
        all_searched && all_opened,
    ))
}

/// Each release once: the same one is often listed twice.
fn distinct(mut albums: Vec<Album>) -> Vec<Album> {
    let mut seen = HashSet::new();
    albums.retain(|a| seen.insert((a.name.to_lowercase(), a.artist_line())));
    albums
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn song(name: &str) -> Track {
        Track {
            name: name.into(),
            uri: format!("spotify:track:{name}"),
            ..Default::default()
        }
    }

    #[test]
    fn mix_skips_known_songs_and_stays_put_for_a_seed() {
        let songs = || {
            vec![
                (0..10).map(|i| song(&format!("a{i}"))).collect::<Vec<_>>(),
                vec![song("b0"), song("b1")],
            ]
        };
        let known = HashSet::from(["spotify:track:b0".to_string()]);
        let names = |seed: &str| {
            pick_mix(songs(), seed, &known)
                .into_iter()
                .map(|t| t.name)
                .collect::<Vec<_>>()
        };
        let week = names("2026-W51/0");
        assert_eq!(week.len(), MIX_SONGS_EACH + 1);
        assert!(!week.contains(&"b0".to_string()));
        assert_eq!(week, names("2026-W51/0"));
        assert_ne!(week, names("2026-W52/0"));
    }

    #[test]
    fn mix_changes_on_monday() {
        let day = |d| Local.with_ymd_and_hms(2026, 12, d, 12, 0, 0).unwrap();
        assert_eq!(List::Mix.stamp(day(14)), List::Mix.stamp(day(20)));
        assert_ne!(List::Mix.stamp(day(20)), List::Mix.stamp(day(21)));
        assert_ne!(List::Yours.stamp(day(14)), List::Yours.stamp(day(15)));
    }

    #[test]
    fn saved_lists_survive_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("irie-explore-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("explore.json");
        assert!(load(&file).is_empty());
        let found = Found {
            stamp: "x".into(),
            tracks: vec![song("a")],
            ..Default::default()
        };
        write(&file, &HashMap::from([("k".to_string(), found)])).unwrap();
        assert_eq!(load(&file)["k"].tracks[0].name, "a");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
