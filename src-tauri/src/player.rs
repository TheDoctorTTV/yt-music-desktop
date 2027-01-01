//! What js/player.js reports about the page every 500 ms, and how commands
//! are sent back to the page.

use serde::{Deserialize, Serialize};
use tauri::{Url, WebviewWindow};

pub const HOME: &str = "https://music.youtube.com";

/// One snapshot from js/player.js. Missing fields fall back to `Default`.
/// Also sent to the custom UI as the "player-state" event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerState {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Artist and album names with the page each opens (player bar links).
    pub links: Vec<Link>,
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
    /// Meant to play but waiting for data (loading ring in the UI).
    pub buffering: bool,
    pub discord_enabled: bool,
    /// Signed in to YouTube Music (the engine page's ytcfg LOGGED_IN).
    pub signed_in: bool,
    /// ytcfg is filled in, so `signed_in` means something. Early in a page
    /// load it isn't, and LOGGED_IN reads as false even when signed in.
    pub sign_in_known: bool,
    /// YouTube Music's repeat mode: NONE, ALL or ONE.
    pub repeat: String,
    pub shuffle: bool,
    /// The current song's like status: LIKE, DISLIKE or INDIFFERENT.
    pub like: String,
    /// Changes whenever the engine's queue does (app.rs then reads it with js/queue.js).
    pub queue_key: String,
    /// The signed-in account (app.rs, from account/account_menu), once it has loaded.
    pub account: Option<Account>,
    /// YouTube Music's audio-only flag (its store's player.audioOnly).
    pub audio_only: bool,
    /// Its Song/Video switch: "ATV_PREFERRED" (Song), "OMV_PREFERRED" (Video) or "".
    pub content_mode: String,
    /// The playing item has a song version to switch to (not a video-only upload).
    pub has_song_version: bool,
    /// The playing video's quality ("tiny", "medium", "hd1080"…), "" if unknown.
    pub quality: String,
    /// An ad is playing: the player bar says so, seeking and skipping are off.
    pub ad: bool,
    /// YouTube shows its own Skip button for this ad: the player bar does too.
    pub ad_skip: bool,
    /// What js/skip-ad.js noticed since the last snapshot. Logged by app.rs,
    /// not passed on.
    #[serde(skip_serializing)]
    pub ad_log: Vec<String>,
    /// Debug builds: who changed the volume since the last snapshot
    /// (js/volume-log.js). Logged by app.rs, not passed on.
    #[serde(skip_serializing)]
    pub volume_log: Vec<String>,
    /// What plugins' page scripts did since the last snapshot, as (plugin,
    /// kind, text) (js/plugins.js). Logged by app.rs, not passed on.
    #[serde(skip_serializing)]
    pub plugin_log: Vec<(String, String, String)>,
}

/// A name in the player bar that opens a page (artist or album).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Link {
    pub text: String,
    pub browse_id: String,
}

/// Name and photo of the signed-in account, for the sidebar.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub name: String,
    pub handle: String,
    pub photo: String,
    /// The other accounts to switch to. Empty without brand accounts.
    pub others: Vec<Identity>,
    /// Why the lookup failed, if it did (shown in debug builds' log).
    pub error: Option<String>,
}

/// An account to switch to: the main one or a brand account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Identity {
    /// Which Google login it belongs to ("0" for the first).
    pub authuser: String,
    /// The brand account's ID; empty for the main account.
    pub page_id: String,
    pub name: String,
    pub handle: String,
    pub photo: String,
    /// YouTube says it's the one in use.
    #[serde(skip)]
    pub selected: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            links: Vec::new(),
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
            buffering: false,
            discord_enabled: false,
            signed_in: false,
            sign_in_known: false,
            repeat: "NONE".into(),
            shuffle: false,
            like: "INDIFFERENT".into(),
            queue_key: String::new(),
            account: None,
            audio_only: false,
            content_mode: String::new(),
            has_song_version: false,
            quality: String::new(),
            ad: false,
            ad_skip: false,
            ad_log: Vec::new(),
            volume_log: Vec::new(),
            plugin_log: Vec::new(),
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
        || host.ends_with(".ggpht.com")
        // Mix covers drawn by YouTube Music itself.
        || (host == "music.youtube.com" && url.path().starts_with("/image/"))
        // Its own pictures for "Made for you" playlists (seasonal Recaps).
        || (host == "www.gstatic.com" && url.path().starts_with("/music/"));
    (url.scheme() == "https" && allowed).then_some(url)
}

/// The engine's queue items in page order: the same filter as js/player.js
/// and js/queue.js (one item per song/video pair), so an index matches.
const QUEUE_ITEMS_JS: &str = "const seen = new Set(); \
    const items = [...document.querySelectorAll('ytmusic-player-queue-item')].filter((e) => { \
      const w = e.closest('ytmusic-playlist-panel-video-wrapper-renderer'); \
      if (!w) return true; if (seen.has(w)) return false; seen.add(w); return true; });";

/// Play and pause press YouTube Music's own play/pause button in its
/// (hidden) player bar, as a person would. After a start the engine has the
/// last song back but not its stream: neither video.play() (it "played" at
/// 0:00 with no sound) nor the player's playVideo() (nothing happened)
/// starts it, but the button does. "play" and "pause" press it only when
/// it would change something. Without the button, YouTube's player, then
/// the <video> tag. Also used by MPRIS.
pub const PLAY_JS: &str = concat!(
    "const b = document.querySelector('ytmusic-player-bar #play-pause-button'); ",
    "if(!v || v.paused) { if(b) b.click(); else if(p?.playVideo) p.playVideo(); else v?.play().catch(()=>{}); }"
);
pub const PAUSE_JS: &str = concat!(
    "const b = document.querySelector('ytmusic-player-bar #play-pause-button'); ",
    "if(v && !v.paused) { if(b) b.click(); else if(p?.pauseVideo) p.pauseVideo(); else v.pause(); }"
);
pub const TOGGLE_JS: &str = concat!(
    "const b = document.querySelector('ytmusic-player-bar #play-pause-button'); ",
    "if(b) b.click(); else if(v) { if(v.paused) { if(p?.playVideo) p.playVideo(); else v.play().catch(()=>{}); } ",
    "else if(p?.pauseVideo) p.pauseVideo(); else v.pause(); }"
);

/// A player control from the custom UI, run in the engine page.
/// `value` is seconds for "seek", 0..1 for "volume", and an index for
/// "queue_play" (Up next item) and "queue_chip" (Up next filter chip).
/// "dismiss" empties the queue and stops, as YouTube Music's own close does.
/// Repeat, shuffle and like press YouTube Music's own buttons, so its
/// player stays in charge of the queue and the like status.
pub fn action(engine: &WebviewWindow, name: &str, value: Option<f64>) -> Result<(), String> {
    let number = || value.filter(|v| v.is_finite()).ok_or_else(|| format!("{name} needs a number"));
    let js = match name {
        "play" => PLAY_JS.to_string(),
        "pause" => PAUSE_JS.to_string(),
        "toggle" => TOGGLE_JS.to_string(),
        "next" => "document.querySelector('ytmusic-player-bar .next-button')?.click();".to_string(),
        "previous" => "document.querySelector('ytmusic-player-bar .previous-button')?.click();".to_string(),
        "seek" => format!(
            "if(v && Number.isFinite(v.duration)) v.currentTime=Math.min(Math.max({},0),v.duration);",
            number()?
        ),
        // Through YouTube's player too, so its own volume setting follows;
        // then the video itself, for the exact value. __ytmdVolumeBy tells
        // js/volume-log.js (debug builds) that the app is asking.
        // Unmuting raises YouTube's volume to at least 5%, and it applies
        // that to the video later on: only when muted, and before setVolume.
        // setVolume takes whole percentages: at least 1, so a very low volume
        // isn't rounded down to silence.
        "volume" => format!(
            "const x={}; globalThis.__ytmdVolumeBy='the app'; \
             try {{ if(p?.setVolume) {{ if(x>0 && p.isMuted?.()) p.unMute?.(); p.setVolume(x>0 ? Math.max(1,Math.round(x*100)) : 0); }} if(v) v.volume=x; }} \
             finally {{ globalThis.__ytmdVolumeBy=''; }}",
            number()?.clamp(0.0, 1.0)
        ),
        "repeat" => "document.querySelector('ytmusic-player-bar .repeat')?.click();".to_string(),
        "shuffle" => "document.querySelector('ytmusic-player-bar .shuffle')?.click();".to_string(),
        "like" | "dislike" => format!(
            "document.querySelector('ytmusic-player-bar ytmusic-like-button-renderer #button-shape-{name} button')?.click();"
        ),
        "queue_play" => format!(
            "{QUEUE_ITEMS_JS} const e = items[{}]; \
             (e?.querySelector('ytmusic-play-button-renderer') || e)?.click();",
            index(number()?)?
        ),
        "queue_chip" => format!(
            "document.querySelectorAll('ytmusic-player-queue ytmusic-chip-cloud-chip-renderer')[{}]?.click();",
            index(number()?)?
        ),
        // The player bar's ✕: YouTube Music's own "dismiss queue" (its
        // dismissQueueCommand, sent as the yt-action its app handles). It
        // empties the queue and closes the player; pausing is a fallback.
        "dismiss" => "document.querySelector('ytmusic-app')?.dispatchEvent(new CustomEvent('yt-action', { \
             bubbles: true, composed: true, detail: { actionName: 'yt-dismiss-queue-command', \
             optionalAction: false, args: [{ dismissQueueCommand: {} }], returnValue: [] } })); \
             v?.pause();"
            .to_string(),
        _ => return Err(format!("Unknown player action: {name}")),
    };
    crate::debug!("Player action {name} {value:?}");
    command(engine, &js);
    Ok(())
}

/// A menu entry's service endpoint (play next, add to queue, feedback,
/// like, subscribe), done by YouTube Music's own app as its menus do it:
/// the "yt-service-request" action on its app element. `endpoint` is
/// checked by commands::menu_action and goes into the script as JSON.
pub fn service(engine: &WebviewWindow, endpoint: &serde_json::Value) {
    let js = format!(
        "const app = document.querySelector('ytmusic-app'); \
         app?.dispatchEvent(new CustomEvent('yt-action', {{ bubbles: true, composed: true, \
         detail: {{ actionName: 'yt-service-request', optionalAction: false, args: [app, {endpoint}], returnValue: [] }} }}));"
    );
    crate::debug!("Menu action {}", endpoint.as_object().and_then(|o| o.keys().next()).map(String::as_str).unwrap_or("?"));
    command(engine, &js);
}

/// A list position from the UI, checked before it goes into a script.
fn index(value: f64) -> Result<usize, String> {
    (value >= 0.0 && value < 10_000.0 && value.fract() == 0.0)
        .then_some(value as usize)
        .ok_or_else(|| "Not a list position".to_string())
}
