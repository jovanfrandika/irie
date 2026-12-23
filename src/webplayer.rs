//! Parent side of the web player: spawns `irie player-host`, answers its token
//! requests, and turns its events into app messages.

use crate::app::Msg;
use crate::auth::Auth;
use crate::hostproc::{HostProc, Writer};
use crate::tap::Tap;
use anyhow::{Context, Result};
use serde_json::Value;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

pub struct WebSpeaker {
    stdin: Mutex<Writer>,
    proc: Mutex<HostProc>,
    /// Captured audio output, for the visualizer.
    pub tap: Tap,
}

/// Events from the player page that the app cares about.
#[derive(Debug, Clone)]
pub enum SpeakerEvent {
    Ready(String),
    NotReady,
    Changed,
    Error(String),
    /// A Touch Bar button was tapped (prev, toggle, stop, next, repeat, theme, visual).
    /// A button on the Touch Bar, in the menu bar or the media keys:
    /// the action, and a value for some (volume, seek position).
    Control(String, Option<f64>),
    /// `None` when capture works, otherwise why the visualizer can't run.
    Capture(Option<String>),
    Exited,
}

impl WebSpeaker {
    pub async fn spawn(
        url: &str,
        name: &str,
        extras: crate::webhost::Extras,
        auth: Arc<Auth>,
        tx: UnboundedSender<Msg>,
    ) -> Result<Arc<Self>> {
        let exe = std::env::current_exe().context("could not find the irie executable")?;
        let mut full = url::Url::parse(url).context("invalid player_url")?;
        full.query_pairs_mut().append_pair("name", name);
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
                        SpeakerEvent::Error(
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
                        SpeakerEvent::Changed
                    }
                    "touchbar" | "control" => SpeakerEvent::Control(
                        s("action"),
                        v.get("value").and_then(|x| x.as_f64()),
                    ),
                    "diag" => {
                        log::info!("player diag: {line}");
                        continue;
                    }
                    "error" => SpeakerEvent::Error(friendly_error(&s("kind"), &s("message"))),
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
                if tx.send(Msg::Speaker(ev)).is_err() {
                    break;
                }
            }
            let _ = tx.send(Msg::Speaker(SpeakerEvent::Exited));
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
