mod api;
mod app;
mod auth;
#[cfg(target_os = "macos")]
mod capture;
mod cats;
mod cats3d;
mod clipboard;
mod config;
mod explore;
mod history;
mod hostproc;
mod i18n;
mod lyrics;
#[cfg(target_os = "macos")]
mod macmedia;
mod oauth;
mod playback;
mod player;
mod queue;
mod tap;
mod theme;
#[cfg(target_os = "macos")]
mod touchbar;
mod transcript;
mod ui;
mod update;
mod visualizer;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod webhost;
mod webplayer;

use anyhow::{Result, bail};
use api::{Api, TimeRange, fmt_ms};
use app::{App, Msg};
use auth::Auth;
use clap::{Parser, Subcommand};
use config::{Config, Paths};
use crossterm::event::EventStream;
use crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use futures::StreamExt;
use std::sync::Arc;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "irie", version, about = "A Spotify client for your terminal", long_about = None)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Log in to Spotify in your browser
    Login,
    /// Forget the saved login
    Logout,
    /// Show what's playing
    Status,
    /// Resume playback, or search for a track and play it
    Play { query: Vec<String> },
    /// Pause playback
    Pause,
    /// Show the volume, or set it: 37, +5 or -3
    Volume {
        #[arg(allow_hyphen_values = true)]
        level: Option<String>,
    },
    /// Skip to the next track
    Next,
    /// Go back to the previous track
    Prev,
    /// Show the queue, or add a track to it
    Queue {
        #[command(subcommand)]
        action: Option<QueueCmd>,
    },
    /// Show your profile and top artists/tracks
    Me,
    /// List your playlists
    Playlists,
    /// List Spotify Connect devices
    Devices,
    /// Show the songs you played (default: today), or save them as a playlist
    History {
        #[command(subcommand)]
        action: Option<HistoryCmd>,
        #[command(flatten)]
        range: RangeArgs,
    },
}

#[derive(clap::Args)]
struct RangeArgs {
    /// Start: 14:00, "yesterday 20:00", 3h, 2026-12-10 or "2026-12-10 20:00"
    #[arg(long, default_value = "today")]
    from: String,
    /// End, in the same forms
    #[arg(long, default_value = "now")]
    to: String,
}

#[derive(Subcommand)]
enum HistoryCmd {
    /// Save the songs as a playlist: adds to yours with this name, or creates it
    Save {
        name: String,
        #[command(flatten)]
        range: RangeArgs,
    },
    /// Record new plays now (irie does this by itself while it runs)
    Sync,
    /// Delete the recorded history
    Clear,
}

#[derive(Subcommand)]
enum QueueCmd {
    /// Search for a track and add the best match to the queue
    Add { query: Vec<String> },
}

fn main() {
    // The web player host owns the main thread (the macOS UI event loop must
    // run there), so dispatch it before starting the async runtime.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("player-host") {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        webhost::run(
            args.get(2)
                .map(String::as_str)
                .unwrap_or("https://irie.frandika.com/player"),
            webhost::Extras {
                touch_bar: !args.iter().any(|a| a == "--no-touch-bar"),
                menu_bar: !args.iter().any(|a| a == "--no-menu-bar"),
                now_playing: !args.iter().any(|a| a == "--no-now-playing"),
            },
        );
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            println!(
                r#"{{"type":"error","kind":"host","message":"the web player isn't available on this platform"}}"#
            );
            std::process::exit(1);
        }
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    if let Err(e) = rt.block_on(run()) {
        eprintln!("irie: {e:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let paths = Paths::new()?;
    let mut cfg = Config::load(&paths)?;
    let lang = std::env::var("IRIE_LANG").ok();
    i18n::set(i18n::Lang::choose(lang.as_deref().or(Some(&cfg.language))));
    if let Ok(name) = std::env::var("IRIE_DEVICE_NAME") {
        cfg.device_name = name;
    }
    theme::set(cfg.theme);
    init_logging(&paths, cli.cmd.is_some());

    match cli.cmd {
        Some(Cmd::Login) => {
            auth::login(&cfg, &paths).await?;
            return Ok(());
        }
        Some(Cmd::Logout) => {
            auth::logout(&paths)?;
            println!("Logged out.");
            return Ok(());
        }
        Some(Cmd::History {
            action: Some(HistoryCmd::Clear),
            ..
        }) => {
            match std::fs::remove_file(paths.history_file()) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => println!("Deleted the recorded history."),
            }
            return Ok(());
        }
        _ => {}
    }

    let auth = Arc::new(Auth::init(&cfg, &paths).await?);
    let api = Api::new(auth.clone());

    match cli.cmd {
        None => tui(cfg, paths, api).await,
        Some(Cmd::History { action, range }) => {
            history_cmd(action, range, &cfg, &paths, &api).await
        }
        Some(cmd) => command(cmd, &api, &cfg, &paths).await,
    }
}

async fn command(cmd: Cmd, api: &Api, cfg: &Config, paths: &config::Paths) -> Result<()> {
    let print_track = |t: &api::Track| println!("{} — {}", t.name, t.artist_line());
    match cmd {
        Cmd::Status => match api.playback().await? {
            Some(pb) => {
                let state = if pb.is_playing { "▶" } else { "⏸" };
                match &pb.item {
                    Some(t) => println!(
                        "{state} {} — {}  [{} / {}]",
                        t.name,
                        t.artist_line(),
                        fmt_ms(pb.progress_ms.unwrap_or(0)),
                        fmt_ms(t.duration_ms)
                    ),
                    None => println!("{state} (nothing loaded)"),
                }
                if let Some(d) = pb.device {
                    println!(
                        "  on {} ({}), volume {}%",
                        d.name,
                        d.kind.to_lowercase(),
                        d.volume_percent.unwrap_or(0)
                    );
                }
            }
            None => println!("Nothing playing."),
        },
        Cmd::Play { query } if query.is_empty() => {
            play_on(paths, async |dev| api.resume(dev).await).await?
        }
        Cmd::Play { query } => {
            let q = query.join(" ");
            let tracks = api.search_tracks(&q).await?;
            let Some(t) = tracks.first() else {
                bail!("no tracks found for \"{q}\"")
            };
            let album = t
                .album
                .as_ref()
                .map(|a| a.uri.as_str())
                .filter(|u| !u.is_empty());
            play_on(paths, async |dev| match album {
                Some(album) => api.play_context(dev, album, Some(&t.uri)).await,
                None => api.play_uris(dev, std::slice::from_ref(&t.uri), 0).await,
            })
            .await?;
            print!("▶ ");
            print_track(t);
        }
        Cmd::Pause => api.pause().await.map_err(no_device_hint)?,
        Cmd::Volume { level } => {
            let device = api.playback().await?.and_then(|p| p.device);
            let device = device.ok_or_else(|| {
                anyhow::anyhow!("nothing is playing; start irie or Spotify first")
            })?;
            let now = device
                .volume_percent
                .ok_or_else(|| anyhow::anyhow!("this device doesn't let apps change its volume"))?;
            match level {
                None => println!("{now}%"),
                Some(l) => {
                    let v = parse_volume(&l, now)?;
                    api.volume(v).await.map_err(no_device_hint)?;
                    println!("{v}%");
                    // irie's own player starts here next time.
                    if device.name == cfg.device_name {
                        Config::save_volume(&paths.config_file(), v)?;
                    }
                }
            }
        }
        Cmd::Next => api.next().await.map_err(no_device_hint)?,
        Cmd::Prev => api.previous().await.map_err(no_device_hint)?,
        Cmd::Queue { action: None } => {
            let q = api.queue().await?;
            match &q.currently_playing {
                Some(t) => {
                    print!("Now: ");
                    print_track(t);
                }
                None => println!("Nothing playing."),
            }
            for (i, t) in q.queue.iter().enumerate() {
                print!("{:>3}. ", i + 1);
                print_track(t);
            }
        }
        Cmd::Queue {
            action: Some(QueueCmd::Add { query }),
        } => {
            let q = query.join(" ");
            let tracks = api.search_tracks(&q).await?;
            let Some(t) = tracks.first() else {
                bail!("no tracks found for \"{q}\"")
            };
            api.add_to_queue(&t.uri, None)
                .await
                .map_err(no_device_hint)?;
            print!("Queued: ");
            print_track(t);
        }
        Cmd::Me => {
            let me = api.me().await?;
            println!("{} ({})", me.name(), me.id);
            if let Some(p) = &me.product {
                println!("  plan:      {p}");
            }
            if let Some(c) = &me.country {
                println!("  country:   {c}");
            }
            if let Some(f) = &me.followers {
                println!("  followers: {}", f.total);
            }
            let (artists, tracks) = tokio::join!(
                api.top_artists(TimeRange::Short),
                api.top_tracks(TimeRange::Short)
            );
            println!("\nTop artists (last 4 weeks):");
            for (i, a) in artists?.iter().take(10).enumerate() {
                println!("{:>3}. {}", i + 1, a.name);
            }
            println!("\nTop tracks (last 4 weeks):");
            for (i, t) in tracks?.iter().take(10).enumerate() {
                print!("{:>3}. ", i + 1);
                print_track(t);
            }
        }
        Cmd::Playlists => {
            for p in api.playlists().await? {
                println!("{:<50} {:>5} tracks  {}", p.name, p.total(), p.uri);
            }
        }
        Cmd::Devices => {
            let ds = api.devices().await?;
            if ds.is_empty() {
                println!("No devices. Run `irie` to start the player.");
            }
            for d in ds {
                println!(
                    "{} {} ({})",
                    if d.is_active { "●" } else { " " },
                    d.name,
                    d.kind.to_lowercase()
                );
            }
        }
        Cmd::Login | Cmd::Logout | Cmd::History { .. } => unreachable!(),
    }
    Ok(())
}

async fn history_cmd(
    action: Option<HistoryCmd>,
    range: RangeArgs,
    cfg: &Config,
    paths: &Paths,
    api: &Api,
) -> Result<()> {
    if !cfg.history {
        bail!("history is off; remove `history = false` from your config to use it");
    }
    let file = paths.history_file();
    let synced = history::sync(api, &file).await;
    if let Some(HistoryCmd::Sync) = action {
        println!("{} new plays recorded.", synced?);
        return Ok(());
    }
    // What's already recorded is still useful.
    if let Err(e) = synced {
        eprintln!("couldn't get the latest plays: {e:#}");
    }
    let (name, range) = match action {
        Some(HistoryCmd::Save { name, range }) => (Some(name), range),
        _ => (None, range),
    };
    let range = history::Range::parse(&range.from, &range.to, chrono::Local::now())?;
    let plays = range.pick(&history::load(&file)?);
    if let Some(name) = name {
        println!("{}.", history::save(api, &plays, &name, &range).await?);
        return Ok(());
    }
    println!("{}: {} plays", range.label(), plays.len());
    for p in &plays {
        let at = chrono::DateTime::from_timestamp_millis(p.at).unwrap_or_default();
        println!(
            "  {}  {} — {}",
            at.with_timezone(&chrono::Local).format("%-d %b %H:%M"),
            p.name,
            p.artist
        );
    }
    Ok(())
}

/// Play on the active device. When Spotify has none (it forgets an idle one,
/// or the computer slept), play on the running irie, waiting for its player
/// if it's just starting again.
async fn play_on(paths: &Paths, play: impl AsyncFn(Option<&str>) -> Result<()>) -> Result<()> {
    let mut err = match play(None).await {
        Err(e) if api::is_status(&e, 404) => e,
        done => return done,
    };
    let file = paths.player_file();
    // Times in a row that Spotify didn't know this device.
    let mut unknown = (String::new(), 0);
    for second in 0..25 {
        let Some(note) = player::Note::read(&file) else {
            break;
        };
        if let Some(id) = note.device_id {
            match play(Some(&id)).await {
                Err(e) if api::is_status(&e, 404) => err = e,
                done => return done,
            }
            if unknown.0 != id {
                unknown = (id, 0);
            }
            unknown.1 += 1;
            // A new player takes a moment to be known; an old one is gone.
            if unknown.1 == 4 {
                player::ask_restart(&file, &unknown.0);
            }
        }
        if second == 1 {
            eprintln!("Waiting for irie's player…");
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(no_device_hint(err))
}

fn no_device_hint(e: anyhow::Error) -> anyhow::Error {
    if api::is_status(&e, 404) {
        anyhow::anyhow!(
            "no active device. Run `irie` to start the player, or open Spotify somewhere"
        )
    } else {
        e
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn webhost_extras(cfg: &Config) -> webhost::Extras {
    webhost::Extras {
        touch_bar: cfg.touch_bar,
        menu_bar: cfg.menu_bar,
        now_playing: cfg.now_playing,
    }
}

async fn tui(cfg: Config, paths: Paths, api: Api) -> Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Msg>();

    let mut speaker = None;
    let spec = webplayer::Spec {
        url: cfg.player_url.clone(),
        name: cfg.device_name.clone(),
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        extras: webhost_extras(&cfg),
        auth: api.auth().clone(),
        tx: tx.clone(),
    };
    // Another irie on this computer may have a player already.
    let mut seat = player::Seat::new(paths.player_file());
    let first = seat.take();
    if first {
        match webplayer::WebSpeaker::spawn(&spec).await {
            Ok(s) => speaker = Some(s),
            Err(e) => {
                eprintln!("warning: {e:#}\nContinuing as a remote control only.");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    // Old librespot caches (credentials, up to 1 GB of audio) are no longer used.
    for dir in ["session", "audio"] {
        let _ = std::fs::remove_dir_all(paths.cache_dir.join(dir));
    }

    let mut app = App::new(
        api,
        speaker,
        cfg.device_name.clone(),
        cfg.autoconnect,
        tx.clone(),
    );
    if first && app.speaker.is_none() {
        app.engine_error = Some("engine offline".into());
    } else {
        app.keep_player(spec, seat);
    }
    app.update_file = cfg.update_check.then(|| paths.update_file());
    app.history_file = cfg.history.then(|| paths.history_file());
    app.explore_file = Some(paths.explore_file());
    app.config_file = Some(paths.config_file());
    app.viz_mode = cfg.visualizer;
    app.start_volume = cfg.volume.map(|v| v.min(100));
    app.use_lyrics_file(paths.lyrics_file());
    app.startup();

    let mut terminal = ratatui::init();
    let result = async {
        let mut input = EventStream::new();
        let mut frame = tokio::time::interval(Duration::from_millis(33));
        let mut poll = tokio::time::interval(Duration::from_secs(1));
        frame.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        while app.running {
            tokio::select! {
                ev = input.next() => match ev {
                    Some(Ok(ev)) => app.on_event(ev),
                    Some(Err(e)) => return Err(e.into()),
                    None => break,
                },
                Some(msg) = rx.recv() => app.on_msg(msg),
                _ = frame.tick() => {
                    let bands = app.viz_bands;
                    app.on_tick(bands);
                    // Shown all at once by terminals that support it, so a
                    // slow one never displays half a frame.
                    crossterm::queue!(std::io::stdout(), BeginSynchronizedUpdate)?;
                    terminal.draw(|f| ui::draw(f, &mut app))?;
                    crossterm::execute!(std::io::stdout(), EndSynchronizedUpdate)?;
                }
                _ = poll.tick() => app.poll(),
            }
        }
        Ok::<(), anyhow::Error>(())
    }
    .await;
    ratatui::restore();
    app.hand_over_rest().await;

    player::Note::remove(&paths.player_file());
    if let Some(s) = app.speaker.take() {
        s.shutdown().await;
    }
    result
}

/// `37` sets the volume; `+5` and `-3` change it from `now`.
fn parse_volume(s: &str, now: u32) -> Result<u8> {
    let t = s.trim().trim_end_matches('%');
    let bad = || anyhow::anyhow!("can't read \"{s}\"; try 37, +5 or -3");
    let n: i64 = t.parse().map_err(|_| bad())?;
    if t.starts_with(['+', '-']) {
        return Ok((now as i64).saturating_add(n).clamp(0, 100) as u8);
    }
    if n > 100 {
        anyhow::bail!("volume goes from 0 to 100");
    }
    Ok(n as u8)
}

/// `IRIE_LOG=debug` (or any env_logger filter) writes logs to irie's cache
/// directory; CLI subcommands log to stderr instead.
fn init_logging(paths: &Paths, to_stderr: bool) {
    // Without IRIE_LOG, the TUI still records irie's own warnings and errors.
    let filter = match std::env::var("IRIE_LOG") {
        Ok(f) => f,
        Err(_) if !to_stderr => "irie=warn".to_string(),
        Err(_) => return,
    };
    let mut b = env_logger::Builder::new();
    b.parse_filters(&filter).format_timestamp_millis();
    if !to_stderr {
        let path = paths.cache_dir.join("irie.log");
        // Keep the log from growing forever.
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
            let _ = std::fs::remove_file(&path);
        }
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            Ok(f) => {
                b.target(env_logger::Target::Pipe(Box::new(f)));
                if std::env::var_os("IRIE_LOG").is_some() {
                    eprintln!("Logging to {}", path.display());
                }
            }
            Err(_) => return,
        }
    }
    let _ = b.try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spotify has no active device: play on the running irie, and ask it to
    /// start its player again when Spotify doesn't know that one either.
    #[tokio::test(start_paused = true)]
    async fn plays_on_the_running_irie() {
        let gone = || {
            Err(anyhow::Error::new(api::ApiError {
                status: 404,
                message: "No active device found".into(),
            }))
        };
        let dir = std::env::temp_dir().join(format!("irie-play-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = Paths {
            config_dir: dir.clone(),
            cache_dir: dir.clone(),
        };
        let note = paths.player_file();
        // No irie running: say so at once.
        assert!(play_on(&paths, async |_| gone()).await.is_err());

        player::Note::write(&note, Some("new"));
        let ok = async |d: Option<&str>| if d == Some("new") { Ok(()) } else { gone() };
        play_on(&paths, ok).await.unwrap();
        assert_eq!(player::restart_asked(&note), None);

        // A dead one: asks for a restart, then plays on the new one.
        player::Note::write(&note, Some("dead"));
        let revive = async |d: Option<&str>| {
            if player::restart_asked(&note).as_deref() == Some("dead") {
                player::Note::write(&note, Some("new"));
            }
            if d == Some("new") { Ok(()) } else { gone() }
        };
        play_on(&paths, revive).await.unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_volumes() {
        assert_eq!(parse_volume("37", 50).unwrap(), 37);
        assert_eq!(parse_volume("37%", 50).unwrap(), 37);
        assert_eq!(parse_volume("+5", 50).unwrap(), 55);
        assert_eq!(parse_volume("-3", 50).unwrap(), 47);
        assert_eq!(parse_volume("+90", 50).unwrap(), 100);
        assert!(parse_volume("101", 50).is_err());
        assert!(parse_volume("loud", 50).is_err());
    }
}
