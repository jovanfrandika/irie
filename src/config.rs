//! User configuration and on-disk locations.

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Where to read about setting up a Spotify app for irie.
pub const SETUP_URL: &str = "https://github.com/jovanfrandika/irie#set-up-your-spotify-app";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Name of the Spotify Connect device irie registers.
    pub device_name: String,
    /// Client ID of your Spotify developer app (required; see SETUP_URL).
    pub client_id: String,
    /// Local port irie listens on for the login callback.
    pub oauth_port: u16,
    /// OAuth redirect URI registered on your app. Defaults to
    /// http://127.0.0.1:<oauth_port>/login; can be a web page such as
    /// https://irie.frandika.com/callback that forwards to irie.
    pub redirect_uri: Option<String>,
    /// Take over playback on startup when nothing else is playing.
    pub autoconnect: bool,
    /// Page that hosts the web player.
    pub player_url: String,
    /// Keep a local log of played songs, for saving a time range as a playlist.
    pub history: bool,
    /// Show playback controls and a visualizer on the MacBook Touch Bar (macOS).
    pub touch_bar: bool,
    /// Color theme: see `ThemeName` ("dark", "ocean", "auto", ...).
    pub theme: crate::theme::ThemeName,
    /// Language of irie's own words: "auto" (the system's), "en", "ja",
    /// "zh-Hant" or "zh-Hans".
    pub language: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device_name: "irie".into(),
            client_id: String::new(),
            oauth_port: 8989,
            redirect_uri: None,
            autoconnect: true,
            player_url: "https://irie.frandika.com/player".into(),
            theme: crate::theme::ThemeName::Dark,
            history: true,
            touch_bar: true,
            language: "auto".into(),
        }
    }
}

pub struct Paths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl Paths {
    pub fn new() -> Result<Self> {
        let dirs =
            ProjectDirs::from("", "", "irie").context("could not determine home directory")?;
        let config_dir = std::env::var_os("IRIE_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| dirs.config_dir().to_path_buf());
        let cache_dir = dirs.cache_dir().to_path_buf();
        std::fs::create_dir_all(&config_dir)?;
        std::fs::create_dir_all(&cache_dir)?;
        Ok(Self {
            config_dir,
            cache_dir,
        })
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn history_file(&self) -> PathBuf {
        self.config_dir.join("history.jsonl")
    }

    pub fn explore_file(&self) -> PathBuf {
        self.config_dir.join("explore.json")
    }

    pub fn lyrics_file(&self) -> PathBuf {
        self.config_dir.join("lyrics.json")
    }

    pub fn token_file(&self) -> PathBuf {
        self.config_dir.join("token.json")
    }
}

impl Config {
    pub fn load(paths: &Paths) -> Result<Self> {
        let path = paths.config_file();
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(&path)?;
        toml::from_str(&raw).with_context(|| format!("invalid config at {}", path.display()))
    }

    pub fn redirect_uri(&self) -> String {
        match &self.redirect_uri {
            Some(uri) => uri.clone(),
            None => format!("http://127.0.0.1:{}/login", self.oauth_port),
        }
    }
}
