//! Podcast transcripts, from the show's own public feed.
//!
//! Spotify's API has no transcripts. Some podcasts publish them in their RSS
//! feed (`<podcast:transcript>`), so irie looks the show up by name in Apple's
//! podcast directory, finds the episode in its feed and reads the published
//! transcript. Without one, the episode notes from Spotify are shown instead.

use crate::api::Track;
use crate::lyrics::{Lyrics, client};
use anyhow::{Context, Result, bail};
use quick_xml::events::Event;
use serde::Deserialize;

/// Feeds with hundreds of episodes run to many megabytes; stop somewhere.
const MAX_BYTES: usize = 40 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
struct Link {
    url: String,
    kind: String,
}

#[derive(Debug, Clone, Default)]
struct FeedItem {
    title: String,
    links: Vec<Link>,
}

/// The episode's published transcript, or its notes if there isn't one.
pub async fn fetch(episode: &Track) -> Result<Lyrics> {
    // Books have no transcripts, so don't send their names anywhere.
    if episode.is_chapter() {
        return Ok(notes(episode));
    }
    match published(episode).await {
        Ok(Some(t)) => return Ok(t),
        Ok(None) => {}
        // The notes are already here, so a failed lookup isn't an error.
        Err(e) => log::warn!("transcript lookup for {} failed: {e:#}", episode.uri),
    }
    Ok(notes(episode))
}

fn notes(episode: &Track) -> Lyrics {
    let lines: Vec<String> = episode
        .description
        .as_deref()
        .filter(|d| !d.trim().is_empty())
        .or_else(|| {
            // Chapters rarely have their own description; show the book's.
            let book = episode.show.as_ref().filter(|_| episode.is_chapter())?;
            book.description.as_deref()
        })
        .unwrap_or_default()
        .lines()
        .map(clean)
        .collect();
    if lines.iter().all(String::is_empty) {
        Lyrics::NotFound
    } else {
        Lyrics::Notes(lines)
    }
}

async fn published(episode: &Track) -> Result<Option<Lyrics>> {
    let Some(show) = episode.show.as_ref().filter(|s| !s.name.is_empty()) else {
        return Ok(None);
    };
    let Some(feed) = find_feed(&show.name).await? else {
        return Ok(None);
    };
    let xml = get(&feed).await.context("podcast feed")?;
    let Some(item) = find_episode(&xml, &episode.name)? else {
        return Ok(None);
    };
    for link in best_first(item.links) {
        match get(&link.url).await {
            Ok(body) => {
                if let Some(t) = parse(&String::from_utf8_lossy(&body), &link.kind) {
                    return Ok(Some(t));
                }
            }
            Err(e) => log::warn!("transcript {}: {e:#}", link.kind),
        }
    }
    Ok(None)
}

/// The feed of the podcast with exactly this name, from Apple's directory.
async fn find_feed(show: &str) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct Found {
        #[serde(default)]
        results: Vec<Podcast>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Podcast {
        #[serde(default)]
        collection_name: String,
        feed_url: Option<String>,
    }
    let found: Found = client()
        .get("https://itunes.apple.com/search")
        .query(&[("term", show), ("entity", "podcast"), ("limit", "20")])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let want = normalize(show);
    Ok(found
        .results
        .into_iter()
        .find(|p| normalize(&p.collection_name) == want && p.feed_url.is_some())
        .and_then(|p| p.feed_url))
}

async fn get(url: &str) -> Result<Vec<u8>> {
    let mut resp = client().get(url).send().await?.error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_BYTES {
            bail!("larger than {} MB", MAX_BYTES / 1024 / 1024);
        }
    }
    Ok(body)
}

/// Compare names by letters and digits only (any script), ignoring case.
fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn find_episode(xml: &[u8], title: &str) -> Result<Option<FeedItem>> {
    let want = normalize(title);
    if want.is_empty() {
        return Ok(None);
    }
    let mut reader = quick_xml::Reader::from_reader(xml);
    reader.config_mut().check_end_names = false;
    let mut buf = Vec::new();
    let mut item: Option<FeedItem> = None;
    let mut in_title = false;
    loop {
        let event = reader.read_event_into(&mut buf)?;
        match &event {
            Event::Start(e) | Event::Empty(e) => match e.name().as_ref() {
                b"item" => item = Some(FeedItem::default()),
                b"title" => in_title = matches!(event, Event::Start(_)),
                b"podcast:transcript" => {
                    if let Some(it) = item.as_mut() {
                        let mut link = Link::default();
                        for a in e.attributes().flatten() {
                            let raw = String::from_utf8_lossy(&a.value);
                            let v = unescape(&raw);
                            match a.key.as_ref() {
                                b"url" => link.url = v.trim().to_string(),
                                b"type" => link.kind = v.trim().to_lowercase(),
                                _ => {}
                            }
                        }
                        if link.url.starts_with("http") {
                            it.links.push(link);
                        }
                    }
                }
                _ => {}
            },
            Event::Text(t) if in_title => {
                if let Some(it) = item.as_mut() {
                    it.title.push_str(&unescape(&String::from_utf8_lossy(t)));
                }
            }
            Event::CData(t) if in_title => {
                if let Some(it) = item.as_mut() {
                    it.title.push_str(&String::from_utf8_lossy(t));
                }
            }
            // Entities in titles ("&amp;") only matter for symbols, which
            // the comparison ignores anyway.
            Event::End(e) => match e.name().as_ref() {
                b"title" => in_title = false,
                b"item" => {
                    if let Some(it) = item.take()
                        && normalize(&it.title) == want
                    {
                        return Ok(Some(it));
                    }
                }
                _ => {}
            },
            Event::Eof => return Ok(None),
            _ => {}
        }
        buf.clear();
    }
}

/// Timed formats first, then readable text.
fn best_first(mut links: Vec<Link>) -> Vec<Link> {
    links.sort_by_key(|l| match l.kind.as_str() {
        "text/vtt" => 0,
        "application/srt" | "application/x-subrip" | "text/srt" => 1,
        "application/json" => 2,
        "text/html" => 3,
        _ => 4,
    });
    links
}

fn parse(body: &str, kind: &str) -> Option<Lyrics> {
    let cues = if kind.contains("json") {
        parse_json(body)
    } else if body.contains("-->") {
        parse_cues(body)
    } else {
        vec![]
    };
    if !cues.is_empty() {
        return Some(Lyrics::Synced(merge(cues)));
    }
    if kind.contains("json") {
        return None;
    }
    let text = if kind.contains("html") {
        strip_html(body)
    } else {
        body.to_string()
    };
    let lines: Vec<String> = text.lines().map(clean).filter(|l| !l.is_empty()).collect();
    (!lines.is_empty()).then_some(Lyrics::Plain(lines))
}

/// SRT and WebVTT: a `start --> end` line, then text up to a blank line.
fn parse_cues(body: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut cue: Option<(u64, String)> = None;
    for line in body.lines().map(str::trim).chain([""]) {
        if let Some((start, _)) = line.split_once("-->") {
            out.extend(cue.take().filter(|(_, t)| !t.is_empty()));
            cue = cue_time(start).map(|ms| (ms, String::new()));
        } else if line.is_empty() {
            out.extend(cue.take().filter(|(_, t)| !t.is_empty()));
        } else if let Some((_, text)) = cue.as_mut() {
            let line = clean(&strip_tags(line));
            join(text, &line);
        }
    }
    out
}

/// `hh:mm:ss,mmm`, `hh:mm:ss.mmm` or `mm:ss.mmm`.
fn cue_time(s: &str) -> Option<u64> {
    let s = s.trim().replace(',', ".");
    let mut secs = 0.0;
    for part in s.split(':') {
        secs = secs * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    (secs.is_finite() && secs >= 0.0).then(|| (secs * 1000.0).round() as u64)
}

fn parse_json(body: &str) -> Vec<(u64, String)> {
    #[derive(Deserialize)]
    struct Doc {
        #[serde(default)]
        segments: Vec<Segment>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Segment {
        #[serde(default)]
        start_time: f64,
        #[serde(default)]
        body: String,
    }
    serde_json::from_str::<Doc>(body)
        .map(|d| {
            d.segments
                .into_iter()
                .map(|s| ((s.start_time.max(0.0) * 1000.0) as u64, clean(&s.body)))
                .filter(|(_, t)| !t.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Captions come in fragments (even single words); join them into sentences.
fn merge(mut cues: Vec<(u64, String)>) -> Vec<(u64, String)> {
    const MAX_CHARS: usize = 140;
    const MAX_MS: u64 = 12_000;
    cues.sort_by_key(|(t, _)| *t);
    let mut out: Vec<(u64, String)> = Vec::new();
    for (t, text) in cues {
        match out.last_mut() {
            Some((start, line))
                if !line.ends_with(['.', '?', '!', '。', '？', '！', '…'])
                    && line.chars().count() + text.chars().count() < MAX_CHARS
                    && t.saturating_sub(*start) < MAX_MS =>
            {
                join(line, &text)
            }
            _ => out.push((t, text)),
        }
    }
    out
}

/// Append with a space, except in scripts that don't use them.
fn join(line: &mut String, text: &str) {
    let spaceless = |c: char| matches!(c, '\u{3000}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}');
    let tight =
        line.chars().last().is_some_and(spaceless) || text.chars().next().is_some_and(spaceless);
    if !line.is_empty() && !tight {
        line.push(' ');
    }
    line.push_str(text);
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    unescape(&out)
}

fn strip_html(s: &str) -> String {
    let mut s = s.to_string();
    for (open, close) in [("<style", "</style>"), ("<script", "</script>")] {
        while let Some(i) = s.find(open) {
            let end = s[i..].find(close).map_or(s.len(), |j| i + j + close.len());
            s.replace_range(i..end, "");
        }
    }
    for tag in [
        "</p>", "<br>", "<br/>", "<br />", "</div>", "</cite>", "</li>",
    ] {
        s = s.replace(tag, "\n");
    }
    strip_tags(&s)
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Feed text goes to the terminal: drop control characters.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_srt_and_vtt() {
        let srt = "1\n00:00:01,500 --> 00:00:03,000\nHello there,\n\n2\n00:00:03,000 --> 00:00:05,000\nfriend.\n\n3\n01:00:00,000 --> 01:00:02,000\nBye.";
        let Some(Lyrics::Synced(l)) = parse(srt, "application/srt") else {
            panic!("not timed")
        };
        assert_eq!(
            l,
            vec![
                (1500, "Hello there, friend.".into()),
                (3_600_000, "Bye.".into())
            ]
        );

        let vtt = "WEBVTT\n\nNOTE made by hand\n\n00:02.000 --> 00:04.000 align:start\n<v Ann>Fish &amp; chips.</v>\n";
        let Some(Lyrics::Synced(l)) = parse(vtt, "text/vtt") else {
            panic!("not timed")
        };
        assert_eq!(l, vec![(2000, "Fish & chips.".into())]);
    }

    #[test]
    fn joins_japanese_without_spaces() {
        let srt = "1\n00:00:01,000 --> 00:00:02,000\nみなさん\n\n2\n00:00:02,000 --> 00:00:03,000\nこんにちは。\n";
        let Some(Lyrics::Synced(l)) = parse(srt, "application/srt") else {
            panic!("not timed")
        };
        assert_eq!(l, vec![(1000, "みなさんこんにちは。".into())]);
    }

    #[test]
    fn parses_json_words_and_html() {
        let j = r#"{"version":"1.0.0","segments":[{"startTime":0.5,"body":"One"},{"startTime":0.9,"body":"two."},{"startTime":2,"body":"Three."}]}"#;
        let Some(Lyrics::Synced(l)) = parse(j, "application/json") else {
            panic!("not timed")
        };
        assert_eq!(l, vec![(500, "One two.".into()), (2000, "Three.".into())]);
        let h = "<style>p{}</style><cite>Ann:</cite><p>Hi\u{1b}[31m there</p>";
        assert_eq!(
            parse(h, "text/html"),
            Some(Lyrics::Plain(vec!["Ann:".into(), "Hi[31m there".into()]))
        );
    }

    #[test]
    fn finds_only_the_matching_episode() {
        let xml = br#"<rss><channel><title>Show</title>
            <item><title>Ep 1: Other</title><podcast:transcript url="https://x/1.vtt" type="text/vtt"/></item>
            <item><title><![CDATA[Ep 2: Tea & Toast]]></title>
              <podcast:transcript url="https://x/2.html?a=1&amp;b=2" type="text/html"/>
              <podcast:transcript url="https://x/2.srt" type="application/srt"></podcast:transcript></item>
            </channel></rss>"#;
        let it = find_episode(xml, "EP 2 - Tea & Toast").unwrap().unwrap();
        let links = best_first(it.links);
        assert_eq!(links[0].url, "https://x/2.srt");
        assert_eq!(links[1].url, "https://x/2.html?a=1&b=2");
        assert!(find_episode(xml, "Ep 3").unwrap().is_none());
    }

    #[test]
    fn falls_back_to_notes() {
        let t = Track {
            description: Some("About tea.\n\nLinks".into()),
            ..Default::default()
        };
        assert_eq!(
            notes(&t),
            Lyrics::Notes(vec!["About tea.".into(), "".into(), "Links".into()])
        );
        assert_eq!(notes(&Track::default()), Lyrics::NotFound);
    }

    /// Live: `cargo test transcript_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn transcript_live() {
        let feed = find_feed("Buzzcast").await.unwrap().expect("feed");
        let xml = get(&feed).await.unwrap();
        let text = String::from_utf8_lossy(&xml);
        // Take a real title from the feed, then look it up the normal way.
        let at = text.find("<podcast:transcript").unwrap();
        let item = &text[text[..at].rfind("<item>").unwrap()..at];
        let title = item
            .split("<title>")
            .nth(1)
            .unwrap()
            .split("</title>")
            .next()
            .unwrap();
        let title = unescape(
            title
                .trim_start_matches("<![CDATA[")
                .trim_end_matches("]]>"),
        );
        let ep = Track {
            name: title.clone(),
            uri: "spotify:episode:x".into(),
            show: Some(crate::api::Named {
                name: "Buzzcast".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        match fetch(&ep).await.unwrap() {
            Lyrics::Synced(l) => {
                println!("{title:?}: {} lines, first {:?}", l.len(), l.first());
                assert!(l.len() > 20);
            }
            other => panic!("expected a timed transcript, got {other:?}"),
        }
    }
}
