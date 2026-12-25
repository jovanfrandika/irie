//! Parent side of the web player: spawns `irie player-host`, answers its token
//! requests, and turns its events into app messages.

use crate::app::Msg;
use crate::auth::Auth;
use crate::hostproc::{HostProc, Writer};
use crate::tap::Tap;
use anyhow::{Context, Result};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

pub struct WebSpeaker {
    stdin: Mutex<Writer>,
    proc: Mutex<HostProc>,
    /// Being replaced: nothing it still says matters.
    retired: AtomicBool,
    /// Captured audio output, for the visualizer.
    pub tap: Tap,
}

/// Events from the player page that the app cares about.
#[derive(Debug, Clone)]
pub enum SpeakerEvent {
    Ready(String),
    NotReady,
    /// Another track, or paused or started: whether it's playing, and what.
    Changed(bool, String),
    Error(String),
    /// An error that starting the player again won't fix.
    Fatal(String),
    /// A button on the Touch Bar, in the menu bar or the media keys:
    /// the action, and a value for some (volume, seek position).
    Control(String, Option<f64>),
    /// `None` when capture works, otherwise why the visualizer can't run.
    Capture(Option<String>),
    Exited,
}

/// Everything needed to start the player, and to start it again.
#[derive(Clone)]
pub struct Spec {
    pub url: String,
    pub name: String,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub extras: crate::webhost::Extras,
    pub auth: Arc<Auth>,
    pub tx: UnboundedSender<Msg>,
}

impl WebSpeaker {
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub async fn spawn(_: &Spec) -> Result<Arc<Self>> {
        anyhow::bail!("the web player isn't available on this platform")
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub async fn spawn(spec: &Spec) -> Result<Arc<Self>> {
        let Spec {
            url,
            name,
            extras,
            auth,
            tx,
        } = spec.clone();
        let exe = std::env::current_exe().context("could not find the irie executable")?;
        let mut full = url::Url::parse(&url).context("invalid player_url")?;
        full.query_pairs_mut().append_pair("name", &name);
        let mut args = vec!["player-host", full.as_str()];
        if !extras.touch_bar {
            args.push("--no-touch-bar");
        }
        if !extras.menu_bar {
            args.push("--no-menu-bar");
        }
        if !extras.now_playing {
            args.push("--no-now-playing");
        }
        let mut proc = HostProc::spawn(&exe, &args).context("could not start the web player")?;
        let stdout = proc.stdout.take().context("no stdout")?;
        let stdin = proc.stdin.take().context("no stdin")?;
        let mut stderr = proc.stderr.take().context("no stderr")?;
        let tap = Tap::realtime(48_000);
        let me = Arc::new(Self {
            stdin: Mutex::new(stdin),
            proc: Mutex::new(proc),
            retired: AtomicBool::new(false),
            tap: tap.clone(),
        });

        // stderr carries the captured audio: raw little-endian mono f32.
        tokio::spawn(async move {
            let mut buf = vec![0u8; 16 * 1024];
            let mut rest: Vec<u8> = Vec::new();
            while let Ok(n) = stderr.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                rest.extend_from_slice(&buf[..n]);
                let whole = rest.len() / 4 * 4;
                let mono: Vec<f32> = rest[..whole]
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .collect();
                rest.drain(..whole);
                if !mono.is_empty() {
                    tap.push_mono(mono);
                }
            }
        });

        let weak = Arc::downgrade(&me);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            let mut last_state = String::new();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let s = |k: &str| {
                    v.get(k)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                };
                let ev = match s("type").as_str() {
                    "need_token" => {
                        let Some(me) = weak.upgrade() else { break };
                        match auth.access_token().await {
                            Ok(t) => me.send(serde_json::json!({ "token": t })).await,
                            Err(e) => {
                                let _ =
                                    tx.send(Msg::Speaker(SpeakerEvent::Error(format!("{e:#}"))));
                            }
                        }
                        continue;
                    }
                    "boot" => {
                        let drm = v.get("drm").and_then(Value::as_object);
                        let any =
                            drm.is_some_and(|m| m.values().any(|b| b.as_bool() == Some(true)));
                        if any {
                            continue;
                        }
                        SpeakerEvent::Fatal(
                            "this system's web view can't play protected audio, so irie can only control other devices here".into(),
                        )
                    }
                    "ready" => SpeakerEvent::Ready(s("device_id")),
                    "not_ready" => SpeakerEvent::NotReady,
                    "connected" if v.get("ok").and_then(Value::as_bool) == Some(false) => {
                        SpeakerEvent::Error("the web player could not connect to Spotify".into())
                    }
                    "state" => {
                        // Only refresh when the track or play/pause changes, not on every tick.
                        let key = format!(
                            "{}|{}",
                            s("uri"),
                            v.get("paused").map(|p| p.to_string()).unwrap_or_default()
                        );
                        if key == last_state {
                            continue;
                        }
                        last_state = key;
                        SpeakerEvent::Changed(
                            v.get("paused").and_then(Value::as_bool) == Some(false),
                            s("uri"),
                        )
                    }
                    "touchbar" | "control" => SpeakerEvent::Control(
                        s("action"),
                        v.get("value").and_then(|x| x.as_f64()),
                    ),
                    "diag" => {
                        log::info!("player diag: {line}");
                        continue;
                    }
                    "error" => {
                        let said = friendly_error(&s("kind"), &s("message"));
                        match s("kind").as_str() {
                            "account_error" | "authentication_error" => SpeakerEvent::Fatal(said),
                            _ => SpeakerEvent::Error(said),
                        }
                    }
                    "capture" => match {
                        log::info!("visualizer capture: {v}");
                        s("status")
                    }
                    .as_str()
                    {
                        "started" => {
                            if let (Some(me), Some(rate)) =
                                (weak.upgrade(), v.get("rate").and_then(Value::as_u64))
                            {
                                me.tap.set_rate(rate as u32);
                            }
                            continue;
                        }
                        "requesting" => SpeakerEvent::Capture(Some(
                            "macOS should be asking whether irie may record audio (it only listens to its \
                             own player, for the visualizer). Click Allow to see the visualizer."
                                .into(),
                        )),
                        "ok" => SpeakerEvent::Capture(None),
                        "denied" => SpeakerEvent::Capture(Some(
                            "To see the visualizer, allow irie under System Settings → Privacy & Security → \
                             Screen & System Audio Recording → System Audio Recording Only, then restart irie."
                                .into(),
                        )),
                        "error" => SpeakerEvent::Capture(Some(format!(
                            "The visualizer couldn't capture audio: {}",
                            s("message")
                        ))),
                        _ => continue,
                    },
                    _ => continue,
                };
                if gone(&weak) || tx.send(Msg::Speaker(ev)).is_err() {
                    return;
                }
            }
            if !gone(&weak) {
                let _ = tx.send(Msg::Speaker(SpeakerEvent::Exited));
            }
        });
        Ok(me)
    }

    async fn send(&self, v: Value) {
        let mut stdin = self.stdin.lock().await;
        let _ = stdin.write_all(format!("{v}\n").as_bytes()).await;
        let _ = stdin.flush().await;
    }

    /// Tell the Touch Bar what to show (play state, repeat, theme, visual style).
    pub async fn touch_bar_state(&self, state: Value) {
        self.send(serde_json::json!({ "touchbar": state })).await;
    }

    pub async fn command(&self, cmd: &str, arg: Value) {
        self.send(serde_json::json!({ "cmd": cmd, "arg": arg }))
            .await;
    }

    /// Stop listening to it: another one takes over.
    pub fn retire(&self) {
        self.retired.store(true, Ordering::Relaxed);
    }

    pub async fn shutdown(&self) {
        // Closing stdin tells the host to disconnect and quit.
        let _ = self.stdin.lock().await.shutdown().await;
        self.proc
            .lock()
            .await
            .wait_or_kill(std::time::Duration::from_secs(2))
            .await;
    }
}

fn gone(speaker: &std::sync::Weak<WebSpeaker>) -> bool {
    speaker
        .upgrade()
        .is_none_or(|s| s.retired.load(Ordering::Relaxed))
}

fn friendly_error(kind: &str, message: &str) -> String {
    match kind {
        "account_error" => {
            "Spotify says this account can't use the web player (Premium is required)".into()
        }
        "authentication_error" => format!(
            "Spotify rejected the player login: {message}. Make sure \"Web Playback SDK\" is enabled for your app, then run `irie login`"
        ),
        "autoplay_failed" => "playback was blocked from starting automatically; press space".into(),
        "sdk_load" => "couldn't load Spotify's player (are you offline?)".into(),
        _ => format!("player: {message}"),
    }
}
