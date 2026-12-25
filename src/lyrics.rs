//! Lyrics from LRCLIB (https://lrclib.net): a free, open lyrics database with
//! time-synced (LRC) lyrics. Only the track title, artist, album and duration
//! are sent.

use crate::api::Track;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const BASE: &str = "https://lrclib.net/api";

#[derive(Debug, Clone, PartialEq)]
pub enum Lyrics {
    /// Lines with their start time in milliseconds, sorted.
    Synced(Vec<(u64, String)>),
    Plain(Vec<String>),
    /// A podcast episode's notes, when it has no published transcript.
    Notes(Vec<String>),
    Instrumental,
    NotFound,
}

impl Lyrics {
    /// The words alone, one line each, without times.
    pub fn text(&self) -> Option<String> {
        let lines: Vec<&str> = match self {
            Lyrics::Synced(l) => l.iter().map(|(_, s)| s.trim()).collect(),
            Lyrics::Plain(l) | Lyrics::Notes(l) => l.iter().map(|s| s.trim_end()).collect(),
            Lyrics::Instrumental | Lyrics::NotFound => return None,
        };
        let text = lines.join("\n").trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Record {
    id: i64,
    #[serde(rename = "trackName")]
    track: String,
    #[serde(rename = "artistName")]
    artist: String,
    #[serde(rename = "albumName")]
    album: String,
    duration: Option<f64>,
    instrumental: bool,
    #[serde(rename = "plainLyrics")]
    plain: Option<String>,
    #[serde(rename = "syncedLyrics")]
    synced: Option<String>,
}

impl Record {
    fn into_lyrics(self) -> Lyrics {
        if let Some(s) = self
            .synced
            .as_deref()
            .map(parse_lrc)
            .filter(|l| !l.is_empty())
        {
            return Lyrics::Synced(s);
        }
        if let Some(p) = self.plain.filter(|p| !p.trim().is_empty()) {
            return Lyrics::Plain(p.lines().map(str::to_string).collect());
        }
        if self.instrumental {
            Lyrics::Instrumental
        } else {
            Lyrics::NotFound
        }
    }
}

/// Parse LRC text: `[mm:ss.xx]text`, possibly several timestamps per line.
/// Metadata tags like `[ar:...]` are skipped.
pub fn parse_lrc(text: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            rest = &stripped[end + 1..];
            if let Some(ms) = parse_time(tag) {
                times.push(ms);
            }
        }
        for t in times {
            out.push((t, rest.trim().to_string()));
        }
    }
    out.sort_by_key(|(t, _)| *t);
    out
}

fn parse_time(tag: &str) -> Option<u64> {
    let (m, s) = tag.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let s: f64 = s.trim().parse().ok()?;
    (0.0..60.0)
        .contains(&s)
        .then(|| m * 60_000 + (s * 1000.0).round() as u64)
}

/// Index of the line being sung at `pos_ms` (None before the first line).
pub fn current_line(lines: &[(u64, String)], pos_ms: u64) -> Option<usize> {
    match lines.partition_point(|(t, _)| *t <= pos_ms) {
        0 => None,
        n => Some(n - 1),
    }
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(concat!(
            "irie/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/jovanfrandika/irie)"
        ))
        .build()
        .expect("http client")
}

/// One search result, with its lyrics.
#[derive(Debug, Clone)]
pub struct Found {
    pub id: i64,
    pub track: String,
    pub artist: String,
    pub album: String,
    /// Length in seconds.
    pub secs: Option<f64>,
    pub lyrics: Lyrics,
}

/// Search LRCLIB for anything matching `q` (title, artist, or both).
pub async fn search(q: &str) -> Result<Vec<Found>> {
    let results: Vec<Record> = client()
        .get(format!("{BASE}/search"))
        .query(&[("q", q)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(results
        .into_iter()
        .filter(|r| r.id > 0)
        .map(|r| Found {
            id: r.id,
            track: r.track.clone(),
            artist: r.artist.clone(),
            album: r.album.clone(),
            secs: r.duration,
            lyrics: r.into_lyrics(),
        })
        .collect())
}

/// Lyrics a song is tied to, chosen by the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    /// The LRCLIB record.
    pub id: i64,
    /// What the user picked, so the file makes sense to a person.
    #[serde(default)]
    pub track: String,
    #[serde(default)]
    pub artist: String,
}

/// Spotify track URI to the lyrics chosen for it, kept in `lyrics.json`.
pub type Bindings = HashMap<String, Binding>;

pub fn load_bindings(file: &Path) -> Bindings {
    std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_bindings(file: &Path, bindings: &Bindings) -> Result<()> {
    use std::io::Write;
    let tmp = file.with_extension("tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(&tmp)?
        .write_all(&serde_json::to_vec_pretty(bindings)?)?;
    std::fs::rename(&tmp, file)?;
    Ok(())
}

/// Look up lyrics for a track: the ones the user chose, else an exact
/// match, else a search.
pub async fn fetch(track: &Track, bound: Option<i64>) -> Result<Lyrics> {
    if track.is_episode() {
        return crate::transcript::fetch(track).await;
    }
    if let Some(id) = bound {
        let r: Record = client()
            .get(format!("{BASE}/get/{id}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        return Ok(r.into_lyrics());
    }
    if track.is_local {
        return Ok(Lyrics::NotFound);
    }
    let artist = track
        .artists
        .first()
        .map(|a| a.name.as_str())
        .unwrap_or_default();
    let secs = track.duration_ms / 1000;
    let http = client();

    let resp = http
        .get(format!("{BASE}/get"))
        .query(&[
            ("track_name", track.name.as_str()),
            ("artist_name", artist),
            ("album_name", track.album_name()),
            ("duration", &secs.to_string()),
        ])
        .send()
        .await?;
    if resp.status().is_success() {
        return Ok(resp.json::<Record>().await?.into_lyrics());
    }
    if resp.status().as_u16() != 404 {
        anyhow::bail!("LRCLIB: {}", resp.status());
    }

    // No exact match (often a different album or edition): search instead and
    // take the closest duration, preferring results with synced lyrics.
    let results: Vec<Record> = http
        .get(format!("{BASE}/search"))
        .query(&[("track_name", track.name.as_str()), ("artist_name", artist)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let best = results
        .into_iter()
        .filter(|r| r.duration.is_none_or(|d| (d - secs as f64).abs() <= 3.0))
        .max_by_key(|r| (r.synced.is_some(), r.plain.is_some()));
    Ok(best.map(Record::into_lyrics).unwrap_or(Lyrics::NotFound))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc() {
        let l = parse_lrc(
            "[ar:Someone]\n[00:13.84] Don't worry\n[00:17.10][01:02.5]about a thing\n\n[bad] x\n[00:20.00]",
        );
        assert_eq!(
            l,
            vec![
                (13_840, "Don't worry".into()),
                (17_100, "about a thing".into()),
                (20_000, String::new()),
                (62_500, "about a thing".into()),
            ]
        );
    }

    #[test]
    fn copies_words_without_times() {
        let l = Lyrics::Synced(parse_lrc(
            "[00:01.00]one\n[00:02.00]\n[00:03.00]two\n[00:09.00]",
        ));
        assert_eq!(l.text().as_deref(), Some("one\n\ntwo"));
        assert_eq!(Lyrics::Instrumental.text(), None);
    }

    #[test]
    fn finds_current_line() {
        let l = parse_lrc("[00:10.00]a\n[00:20.00]b\n[00:30.00]c");
        assert_eq!(current_line(&l, 5_000), None);
        assert_eq!(current_line(&l, 10_000), Some(0));
        assert_eq!(current_line(&l, 25_000), Some(1));
        assert_eq!(current_line(&l, 99_000), Some(2));
    }

    #[test]
    fn record_falls_back_to_plain_then_instrumental() {
        let r = Record {
            plain: Some("one\ntwo".into()),
            ..Default::default()
        };
        assert_eq!(
            r.into_lyrics(),
            Lyrics::Plain(vec!["one".into(), "two".into()])
        );
        let r = Record {
            instrumental: true,
            ..Default::default()
        };
        assert_eq!(r.into_lyrics(), Lyrics::Instrumental);
    }

    /// Live lookup against lrclib.net: `cargo test lyrics_live -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn lyrics_live() {
        use crate::api::{Album, Named};
        let t = Track {
            name: "Three Little Birds".into(),
            uri: "spotify:track:x".into(),
            duration_ms: 180_000,
            artists: vec![Named {
                name: "Bob Marley & The Wailers".into(),
                uri: String::new(),
                ..Default::default()
            }],
            album: Some(Album {
                name: "Exodus (Deluxe Edition)".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let found = search("three little birds bob marley").await.unwrap();
        assert!(!found.is_empty());
        assert!(matches!(
            fetch(&t, Some(found[0].id)).await.unwrap(),
            Lyrics::Synced(_)
        ));
        match fetch(&t, None).await.unwrap() {
            Lyrics::Synced(l) => {
                println!("{} synced lines, first: {:?}", l.len(), l.first());
                assert!(l.len() > 10);
            }
            other => panic!("expected synced lyrics, got {other:?}"),
        }
    }
}
