//! Release notes from GitHub, for the Release notes dialog on About (the
//! same dialog as the SmartHome app's). The notes are the release's
//! Markdown; the UI renders it as text, never as HTML.

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::{info, warn};

const REPO: &str = "TheDoctorTTV/yt-music-desktop";
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    /// Tag without the leading "v".
    pub version: String,
    pub name: String,
    /// ISO date it was published.
    pub date: String,
    /// The release's GitHub page.
    pub url: String,
    /// Markdown, as written on GitHub.
    pub body: String,
    /// The version that is running.
    pub installed: bool,
}

/// The notes of the running version, or of the newest release if this
/// version has none (a local build).
pub async fn notes() -> Result<Release, String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("YouTube-Music-Desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let response = http
        .get(format!("https://api.github.com/repos/{REPO}/releases?per_page=30"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        warn!("Release notes: GitHub answered HTTP {status}");
        return Err(format!("GitHub answered HTTP {status}"));
    }
    let text = response.text().await.map_err(|e| format!("GitHub's answer broke off: {e}"))?;
    let list: Value = serde_json::from_str(&text).map_err(|_| "GitHub sent an unexpected answer".to_string())?;
    let release = pick(&list, VERSION).ok_or("No releases have been published yet")?;
    info!("Release notes: showing {} (installed {})", release.version, release.installed);
    Ok(release)
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string()
}

/// From GitHub's list (newest first): the release of `running`, else the
/// newest that isn't a draft.
fn pick(list: &Value, running: &str) -> Option<Release> {
    let releases: Vec<Release> = list
        .as_array()?
        .iter()
        .filter(|r| !r.get("draft").and_then(Value::as_bool).unwrap_or(false))
        .map(|r| {
            let version = text(r, "tag_name").trim_start_matches(['v', 'V']).to_string();
            Release {
                installed: version == running,
                name: text(r, "name"),
                date: text(r, "published_at"),
                url: text(r, "html_url"),
                body: text(r, "body"),
                version,
            }
        })
        .filter(|r| !r.version.is_empty())
        .collect();
    let installed = releases.iter().position(|r| r.installed);
    releases.into_iter().nth(installed.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list() -> Value {
        json!([
            { "tag_name": "v2.1.0", "name": "2.1", "body": "new", "html_url": "https://github.com/x/2.1.0" },
            { "tag_name": "v2.0.0", "name": " 2.0 ", "body": " notes ", "html_url": "https://github.com/x/2.0.0" },
            { "tag_name": "v1.9.0", "draft": true }
        ])
    }

    #[test]
    fn picks_the_running_version() {
        let r = pick(&list(), "2.0.0").unwrap();
        assert_eq!((r.version.as_str(), r.name.as_str(), r.body.as_str(), r.installed), ("2.0.0", "2.0", "notes", true));
    }

    #[test]
    fn falls_back_to_the_newest_and_skips_drafts() {
        let r = pick(&list(), "9.9.9").unwrap();
        assert_eq!((r.version.as_str(), r.installed), ("2.1.0", false));
        assert!(pick(&json!([{ "tag_name": "v1", "draft": true }]), "1").is_none());
    }
}
