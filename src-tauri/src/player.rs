//! What js/player.js reports about the page every 500 ms, and how commands
//! are sent back to the page.

use serde::Deserialize;
use tauri::{Url, WebviewWindow};

pub const HOME: &str = "https://music.youtube.com";

/// One snapshot from js/player.js. Missing fields fall back to `Default`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerState {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub lyrics_title: String,
    pub lyrics_artist: String,
    pub artwork: Vec<String>,
    pub discord_artwork: Vec<String>,
    pub status: String,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub available: bool,
    pub seeking: bool,
    pub discord_enabled: bool,
    pub lyrics_source: String,
    pub lyrics_open: bool,
    /// Ctrl+Q was pressed (js/shortcuts.js).
    pub quit: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            lyrics_title: String::new(),
            lyrics_artist: String::new(),
            artwork: Vec::new(),
            discord_artwork: Vec::new(),
            status: "Stopped".into(),
            position: 0.0,
            duration: 0.0,
            volume: 1.0,
            available: false,
            seeking: false,
            discord_enabled: false,
            lyrics_source: "auto".into(),
            lyrics_open: false,
            quit: false,
        }
    }
}

/// The YouTube Music site, or a local test page (tests/integration.py).
pub fn is_player_page(url: &Url) -> bool {
    url.host_str() == Some("music.youtube.com") || url.scheme() == "file"
}

/// Run `js` in the page with `v` (the <video>) and `p` (#movie_player) defined.
pub fn command(window: &WebviewWindow, js: &str) {
    if window.url().map(|u| is_player_page(&u)).unwrap_or(false) {
        let _ = window.eval(format!(
            "(() => {{ const v=document.querySelector('video'); \
             const p=document.querySelector('#movie_player'); {js} }})()"
        ));
    }
}

/// Artwork is untrusted page data: only fetch or show images from these hosts.
pub fn allowed_image_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    let allowed = host == "i.ytimg.com"
        || host == "yt3.ggpht.com"
        || host == "lh3.googleusercontent.com"
        || host.ends_with(".googleusercontent.com")
        || host.ends_with(".ggpht.com");
    (url.scheme() == "https" && allowed).then_some(url)
}
