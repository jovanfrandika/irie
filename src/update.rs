//! Is there a newer irie? Asked at most once a day, and only of the place
//! this copy would be updated from: the Homebrew formula on macOS (it follows
//! a release once every build is ready), GitHub's releases elsewhere.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FORMULA: &str =
    "https://raw.githubusercontent.com/jovanfrandika/homebrew-tap/main/Formula/irie.rb";
const LATEST: &str = "https://api.github.com/repos/jovanfrandika/irie/releases/latest";
const DAY: u64 = 24 * 60 * 60;

/// `update.json` in the cache directory.
#[derive(Serialize, Deserialize)]
struct Checked {
    at: u64,
    latest: String,
}

/// The newer version, if there is one.
pub async fn check(file: &Path) -> Result<Option<String>> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let known = std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice::<Checked>(&b).ok())
        .filter(|c| now.abs_diff(c.at) < DAY);
    let latest = match known {
        Some(c) => c.latest,
        None => {
            let latest = fetch().await?;
            let seen = Checked {
                at: now,
                latest: latest.clone(),
            };
            std::fs::write(file, serde_json::to_vec(&seen)?)?;
            latest
        }
    };
    Ok(newer(&latest, VERSION).then_some(latest))
}

async fn fetch() -> Result<String> {
    let mac = cfg!(target_os = "macos");
    let body = crate::lyrics::client()
        .get(if mac { FORMULA } else { LATEST })
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let found = if mac {
        formula_version(&body)
    } else {
        serde_json::from_str::<serde_json::Value>(&body)?["tag_name"]
            .as_str()
            .map(|t| t.trim_start_matches('v').to_string())
    };
    found
        .filter(|v| parts(v).is_some())
        .context("no version found")
}

fn formula_version(formula: &str) -> Option<String> {
    let rest = formula.split("/releases/download/v").nth(1)?;
    rest.split('/').next().map(String::from)
}

fn parts(v: &str) -> Option<(u32, u32, u32)> {
    let mut n = v.split('.').map(|p| p.parse().ok());
    let v = (n.next()??, n.next()??, n.next()??);
    n.next().is_none().then_some(v)
}

fn newer(a: &str, b: &str) -> bool {
    matches!((parts(a), parts(b)), (Some(a), Some(b)) if a > b)
}

/// How to get it: Homebrew's command for a copy Homebrew installed.
pub fn how() -> &'static str {
    let brewed = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .is_ok_and(|p| p.components().any(|c| c.as_os_str() == "Cellar"));
    if brewed {
        "brew upgrade irie"
    } else {
        "github.com/jovanfrandika/irie/releases"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0.0", "0.99.0"));
        assert!(!newer("0.10.0", "0.10.0"));
        assert!(!newer("0.9.0", "0.10.0"));
        assert!(!newer("nonsense", "0.1.0"));
    }

    #[test]
    fn reads_the_formula() {
        let f = "url \"https://github.com/x/irie/releases/download/v0.12.3/irie-v0.12.3-a.tar.gz\"";
        assert_eq!(formula_version(f).as_deref(), Some("0.12.3"));
        assert_eq!(formula_version("class Irie"), None);
    }

    /// `cargo test update_live -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn update_live() {
        println!("latest: {}", fetch().await.unwrap());
    }
}
