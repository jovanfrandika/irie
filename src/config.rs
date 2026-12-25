//! User configuration and on-disk locations.

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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
    /// Show irie in the menu bar: what's playing, controls and volume (macOS).
    pub menu_bar: bool,
    /// Show irie in the system's Now Playing and answer the media keys,
    /// AirPods and headphone buttons (macOS).
    pub now_playing: bool,
    /// Look for a newer irie once a day, and say so when there is one.
    pub update_check: bool,
    /// Color theme: see `ThemeName` ("dark", "ocean", "auto", ...).
    /// irie keeps it up to date when you change it.
    pub theme: crate::theme::ThemeName,
    /// Visualizer style: "spectrum", "mirror", "oscilloscope" or "cats".
    /// Kept up to date like the theme.
    pub visualizer: crate::visualizer::Mode,
    /// Language of irie's own words: "auto" (the system's), "en", "ja",
    /// "zh-Hant" or "zh-Hans".
    pub language: String,
    /// Volume irie's own player starts at, 0 to 100. irie keeps it up to
    /// date: changing the volume of irie's player saves it here.
    pub volume: Option<u8>,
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
            visualizer: Default::default(),
            history: true,
            touch_bar: true,
            menu_bar: true,
            now_playing: true,
            update_check: true,
            language: "auto".into(),
            volume: None,
        }
    }
}

/// `raw` with its top-level `key` set to `value` (as TOML): the line changed
/// if there is one, keeping its comment, otherwise added before the first
/// table with `note` as its comment.
fn with_key(raw: &str, key: &str, value: &str, note: &str) -> String {
    let mut lines: Vec<String> = raw.lines().map(String::from).collect();
    let tables = lines
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .unwrap_or(lines.len());
    let sets_key = |l: &String| {
        l.trim_start()
            .strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    };
    let at = lines[..tables].iter().position(sets_key);
    // None of the values irie saves can contain a #.
    let comment = at
        .and_then(|i| lines[i].split_once('#'))
        .map_or(note, |(_, c)| c.trim());
    let line = format!("{:<24} # {comment}", format!("{key} = {value}"));
    match at {
        Some(i) => lines[i] = line,
        None => lines.insert(tables, line),
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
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

    /// Which device the running irie's player is, for the CLI.
    pub fn player_file(&self) -> PathBuf {
        self.config_dir.join("player.json")
    }

    pub fn update_file(&self) -> PathBuf {
        self.cache_dir.join("update.json")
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

    pub fn save_volume(path: &Path, volume: u8) -> Result<()> {
        let note = "irie's own player; saved when you change it";
        Self::save(path, "volume", &volume.to_string(), note)
    }

    pub fn save_theme(path: &Path, theme: crate::theme::ThemeName) -> Result<()> {
        let value = format!("\"{}\"", theme.label());
        Self::save(path, "theme", &value, "saved when you change it (T)")
    }

    pub fn save_visualizer(path: &Path, mode: crate::visualizer::Mode) -> Result<()> {
        let value = format!("\"{}\"", mode.label());
        Self::save(path, "visualizer", &value, "saved when you change it (v)")
    }

    /// Save one setting into the config file at `path`, changing only that
    /// line so comments and everything else stay as they are.
    fn save(path: &Path, key: &str, value: &str, note: &str) -> Result<()> {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
        };
        let text = with_key(&raw, key, value, note);
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        if let Ok(meta) = std::fs::metadata(path) {
            std::fs::set_permissions(&tmp, meta.permissions())?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn redirect_uri(&self) -> String {
        match &self.redirect_uri {
            Some(uri) => uri.clone(),
            None => format!("http://127.0.0.1:{}/login", self.oauth_port),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_a_setting_keeping_the_rest() {
        let raw = "# mine\nclient_id = \"x\"   # keep\nvolume = 80\n";
        assert_eq!(
            with_key(raw, "volume", "35", "new"),
            "# mine\nclient_id = \"x\"   # keep\nvolume = 35              # new\n"
        );
        // Its own comment stays.
        assert_eq!(
            with_key(
                "theme = \"dark\" # I like it\n",
                "theme",
                "\"ocean\"",
                "new"
            ),
            "theme = \"ocean\"          # I like it\n"
        );
        // Before any table, so it stays a top-level key.
        let out = with_key("a = 1\n[extra]\nvolume_x = 2\n", "volume", "50", "");
        assert!(out.starts_with("a = 1\nvolume = 50 "));
        assert!(out.ends_with("[extra]\nvolume_x = 2\n"));
    }

    #[test]
    fn every_look_loads_again() {
        use crate::{theme::ThemeName, visualizer::Mode};
        let dir = std::env::temp_dir().join(format!("irie-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = Paths {
            config_dir: dir.clone(),
            cache_dir: dir.clone(),
        };
        let file = paths.config_file();
        std::fs::write(&file, "client_id = \"x\"\n").unwrap();
        let mut mode = Mode::default();
        for theme in ThemeName::ALL {
            Config::save_theme(&file, theme).unwrap();
            Config::save_visualizer(&file, mode).unwrap();
            Config::save_volume(&file, 12).unwrap();
            let cfg = Config::load(&paths).unwrap();
            assert_eq!((cfg.theme, cfg.visualizer), (theme, mode));
            assert_eq!((cfg.volume, cfg.client_id.as_str()), (Some(12), "x"));
            mode = mode.next();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
