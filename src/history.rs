//! A local log of the songs you play, for turning a stretch of time into a
//! playlist.
//!
//! Spotify only tells apps about the last 50 plays, so irie copies them into
//! `history.jsonl` next to the config, one play per line. It never leaves this
//! machine.

use crate::api::{Api, Playlist};
use crate::i18n::{tr, trf};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Days, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Play {
    /// When Spotify says it was played (Unix milliseconds).
    pub at: i64,
    pub uri: String,
    pub name: String,
    pub artist: String,
    #[serde(default)]
    pub ms: u64,
}

/// Every recorded play, oldest first. Lines that don't parse are skipped, so
/// one torn write can't lose the rest.
pub fn load(file: &Path) -> Result<Vec<Play>> {
    let raw = match std::fs::read_to_string(file) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
    };
    let mut plays: Vec<Play> = raw
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    plays.sort_by(|a, b| (a.at, &a.uri).cmp(&(b.at, &b.uri)));
    plays.dedup_by(|a, b| a.at == b.at && a.uri == b.uri);
    Ok(plays)
}

fn append(file: &Path, plays: &[Play]) -> Result<()> {
    let mut text = String::new();
    for p in plays {
        text.push_str(&serde_json::to_string(p)?);
        text.push('\n');
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    // One write, so two running iries can't interleave lines.
    opts.open(file)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .with_context(|| format!("writing {}", file.display()))
}

/// Copy new plays from Spotify. Returns how many were new.
pub async fn sync(api: &Api, file: &Path) -> Result<usize> {
    let known = load(file)?;
    let recent = api.recent_plays(known.last().map(|p| p.at)).await?;
    let new = unseen(&known, recent);
    if !new.is_empty() {
        append(file, &new)?;
    }
    Ok(new.len())
}

fn unseen(known: &[Play], recent: Vec<Play>) -> Vec<Play> {
    let mut seen: HashSet<(i64, String)> = known.iter().map(|p| (p.at, p.uri.clone())).collect();
    let mut new: Vec<Play> = recent
        .into_iter()
        .filter(|p| !p.uri.is_empty() && seen.insert((p.at, p.uri.clone())))
        .collect();
    new.sort_by_key(|p| p.at);
    new
}

// ----- time ranges -----

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub from: DateTime<Local>,
    pub to: DateTime<Local>,
}

impl Range {
    pub fn parse(from: &str, to: &str, now: DateTime<Local>) -> Result<Self> {
        let from = match bare_time(from) {
            // "21:00" in the morning means last night.
            Some(t) => {
                let today = local(now.date_naive().and_time(t))?;
                if today > now {
                    local((now.date_naive() - Days::new(1)).and_time(t))?
                } else {
                    today
                }
            }
            None => parse_when(from, now, false)?,
        };
        let to = match bare_time(to) {
            // The first such time after the start, so ranges can cross midnight.
            Some(t) => {
                let same = local(from.date_naive().and_time(t))?;
                if same <= from {
                    local((from.date_naive() + Days::new(1)).and_time(t))?
                } else {
                    same
                }
            }
            None => parse_when(to, now, true)?,
        };
        if to <= from {
            bail!("the end is before the start");
        }
        Ok(Self { from, to })
    }

    pub fn label(&self) -> String {
        let to = if self.from.date_naive() == self.to.date_naive() {
            "%H:%M"
        } else {
            "%-d %b %H:%M"
        };
        format!(
            "{} – {}",
            self.from.format("%-d %b %H:%M"),
            self.to.format(to)
        )
    }

    pub fn pick(&self, plays: &[Play]) -> Vec<Play> {
        let (from, to) = (self.from.timestamp_millis(), self.to.timestamp_millis());
        plays
            .iter()
            .filter(|p| p.at >= from && p.at < to)
            .cloned()
            .collect()
    }
}

fn bare_time(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s.trim(), "%H:%M").ok()
}

fn local(t: NaiveDateTime) -> Result<DateTime<Local>> {
    // Clock changes: take the earlier of two, or an hour on if it was skipped.
    Local
        .from_local_datetime(&t)
        .earliest()
        .or_else(|| {
            Local
                .from_local_datetime(&(t + Duration::hours(1)))
                .earliest()
        })
        .ok_or_else(|| anyhow!("no such time: {t}"))
}

/// `now`, `3h`, `45m`, `2d`, `today`, `yesterday 20:00`, `2026-12-10 20:00`.
/// A day on its own means its start, or its end when used as the end.
fn parse_when(s: &str, now: DateTime<Local>, end: bool) -> Result<DateTime<Local>> {
    let s = s.trim().to_lowercase();
    if s == "now" {
        return Ok(now);
    }
    let rel = s.strip_suffix("ago").unwrap_or(&s).trim();
    for (unit, secs) in [("m", 60), ("h", 3600), ("d", 86_400)] {
        if let Some(n) = rel
            .strip_suffix(unit)
            .and_then(|n| n.trim().parse::<i64>().ok())
            && (0..=100_000).contains(&n)
        {
            return Ok(now - Duration::seconds(n * secs));
        }
    }
    let (day, time) = match s
        .rsplit_once([' ', 't'])
        .filter(|(_, t)| bare_time(t).is_some())
    {
        Some((d, t)) => (d.to_string(), bare_time(t)),
        None => (s.clone(), None),
    };
    let today = now.date_naive();
    let date = match day.as_str() {
        "today" => today,
        "yesterday" => today - Days::new(1),
        d => NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| {
            anyhow!(
                "can't read the time \"{s}\"; try 14:00, yesterday 20:00, 3h or 2026-12-10 20:00"
            )
        })?,
    };
    match time {
        Some(t) => local(date.and_time(t)),
        None if end => local((date + Days::new(1)).and_time(NaiveTime::MIN)),
        None => local(date.and_time(NaiveTime::MIN)),
    }
}

// ----- saving -----

/// Each song once, in the order first played.
pub fn unique(plays: &[Play]) -> Vec<Play> {
    let mut seen = HashSet::new();
    plays
        .iter()
        .filter(|p| seen.insert(p.uri.clone()))
        .cloned()
        .collect()
}

/// The playlist of yours with this name, if there is one.
pub fn find_own<'a>(playlists: &'a [Playlist], me: &str, name: &str) -> Option<&'a Playlist> {
    playlists.iter().find(|p| {
        p.owner.as_ref().is_some_and(|o| o.id == me)
            && p.name.trim().to_lowercase() == name.trim().to_lowercase()
    })
}

/// Add the plays to your playlist called `name`, creating it (private) if
/// there isn't one. Returns a sentence about what happened.
pub async fn save(api: &Api, plays: &[Play], name: &str, range: &Range) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("the playlist needs a name");
    }
    let songs = unique(plays);
    if songs.is_empty() {
        bail!("no songs recorded in {}", range.label());
    }
    let count = |n: usize| match n {
        1 => tr("1 song").to_string(),
        n => trf("{} songs", &[&n]),
    };
    let me = api.me().await?;
    let playlists = api.playlists().await?;
    if let Some(p) = find_own(&playlists, &me.id, name) {
        let have: HashSet<String> = api
            .playlist_tracks(&p.id)
            .await?
            .into_iter()
            .map(|t| t.uri)
            .collect();
        let new: Vec<String> = songs
            .into_iter()
            .map(|s| s.uri)
            .filter(|u| !have.contains(u))
            .collect();
        if new.is_empty() {
            return Ok(trf("\"{}\" already has all of those songs", &[&p.name]));
        }
        api.add_to_playlist(&p.id, &new).await?;
        return Ok(trf("Added {} to \"{}\"", &[&count(new.len()), &p.name]));
    }
    let p = api
        .create_playlist(name, &format!("Played {}. Saved by irie.", range.label()))
        .await?;
    let uris: Vec<String> = songs.into_iter().map(|s| s.uri).collect();
    api.add_to_playlist(&p.id, &uris).await.with_context(|| {
        format!("created \"{name}\", but couldn't add the songs; save again to retry")
    })?;
    Ok(trf("Created \"{}\" with {}", &[&name, &count(uris.len())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Local> {
        local(NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()).unwrap()
    }
    fn range(from: &str, to: &str) -> (String, String) {
        let r = Range::parse(from, to, at("2026-12-16 10:00")).unwrap();
        let f = |t: DateTime<Local>| t.format("%m-%d %H:%M").to_string();
        (f(r.from), f(r.to))
    }
    fn play(at: i64, uri: &str) -> Play {
        Play {
            at,
            uri: uri.into(),
            name: uri.into(),
            artist: "x".into(),
            ms: 1000,
        }
    }

    #[test]
    fn reads_ranges() {
        let is =
            |a: (String, String), f: &str, t: &str| assert_eq!(a, (f.to_string(), t.to_string()));
        is(range("08:00", "09:30"), "12-16 08:00", "12-16 09:30");
        is(range("21:00", "02:00"), "12-15 21:00", "12-16 02:00");
        is(
            range("yesterday 20:00", "23:00"),
            "12-15 20:00",
            "12-15 23:00",
        );
        is(
            range("yesterday", "yesterday"),
            "12-15 00:00",
            "12-16 00:00",
        );
        is(range("today", "now"), "12-16 00:00", "12-16 10:00");
        is(range("3h", "now"), "12-16 07:00", "12-16 10:00");
        is(
            range("2026-12-10 20:00", "2026-12-11"),
            "12-10 20:00",
            "12-12 00:00",
        );
        let now = at("2026-12-16 10:00");
        assert!(Range::parse("now", "yesterday", now).is_err());
        assert!(Range::parse("teatime", "now", now).is_err());
        assert!(Range::parse("99999999999d", "now", now).is_err());
    }

    #[test]
    fn records_each_play_once_and_survives_bad_lines() {
        let dir = std::env::temp_dir().join(format!("irie-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("history.jsonl");
        let _ = std::fs::remove_file(&file);
        assert_eq!(load(&file).unwrap(), vec![]);
        append(&file, &[play(2, "b"), play(1, "a")]).unwrap();
        std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap()
            .write_all(b"{\"at\":3,\n")
            .unwrap();
        append(&file, &[play(2, "b"), play(4, "a")]).unwrap();
        let known = load(&file).unwrap();
        assert_eq!(known, vec![play(1, "a"), play(2, "b"), play(4, "a")]);
        assert_eq!(
            unseen(&known, vec![play(5, "c"), play(4, "a"), play(5, "c")]),
            vec![play(5, "c")]
        );
        assert_eq!(unique(&known), vec![play(1, "a"), play(2, "b")]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_matches_your_own_playlists() {
        let p = |name: &str, owner: &str| Playlist {
            name: name.into(),
            owner: Some(crate::api::User {
                id: owner.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let all = [p("Work", "someone"), p("work ", "me")];
        assert_eq!(find_own(&all, "me", "Work").unwrap().name, "work ");
        assert!(find_own(&all, "me", "Wor").is_none());
    }
}
