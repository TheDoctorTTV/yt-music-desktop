//! MPRIS desktop media controls (Linux): org.mpris.MediaPlayer2.ytmusicdesktop
//! on the session bus. State comes from the 500 ms page poll; commands run
//! JavaScript in the page. Artwork is downloaded and cached as local PNGs.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tauri::{Manager, Url, WebviewWindow};
use tokio::sync::mpsc;
use zbus::names::InterfaceName;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{interface, Connection};

use crate::player::{self, allowed_image_url, PlayerState};

const BUS_NAME: &str = "org.mpris.MediaPlayer2.ytmusicdesktop";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const APP_ID: &str = "net.thedoctorttv.ytmusicdesktop";
const CACHE_FILES: usize = 128;
const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
struct Metadata {
    track_id: String,
    length: i64,
    title: String,
    artist: String,
    album: String,
    url: String,
    art_url: Option<String>,
}

impl Metadata {
    fn to_dbus(&self) -> HashMap<String, OwnedValue> {
        let mut map = HashMap::new();
        if self.track_id.is_empty() {
            return map;
        }
        let mut put = |key: &str, value: Value<'_>| {
            if let Ok(owned) = value.try_into_owned() {
                map.insert(key.to_string(), owned);
            }
        };
        if let Ok(path) = ObjectPath::try_from(self.track_id.as_str()) {
            put("mpris:trackid", Value::from(path));
        }
        put("mpris:length", Value::from(self.length));
        put("xesam:title", Value::from(self.title.as_str()));
        put("xesam:artist", Value::from(vec![self.artist.as_str()]));
        put("xesam:album", Value::from(self.album.as_str()));
        put("xesam:url", Value::from(self.url.as_str()));
        if let Some(art) = &self.art_url {
            put("mpris:artUrl", Value::from(art.as_str()));
        }
        map
    }
}

struct Shared {
    status: String,
    metadata: Metadata,
    track: String,
    artwork_key: String,
    position: i64,
    duration: i64,
    volume: f64,
    available: bool,
    stopped_by_user: bool,
    /// Bumped on every track/artwork change, so a late download can't
    /// overwrite the current track's artwork.
    generation: u64,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            status: "Stopped".into(),
            metadata: Metadata::default(),
            track: String::new(),
            artwork_key: String::new(),
            position: 0,
            duration: 0,
            volume: 1.0,
            available: false,
            stopped_by_user: false,
            generation: 0,
        }
    }
}

struct Context {
    conn: Connection,
    shared: Arc<Mutex<Shared>>,
    cache: PathBuf,
    http: reqwest::Client,
}

pub struct Mpris {
    tx: mpsc::UnboundedSender<PlayerState>,
}

impl Mpris {
    /// `engine` plays the music; `main` is the window Raise and Quit act on.
    pub fn start(engine: WebviewWindow, main: WebviewWindow, cache: PathBuf) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = run(engine, main, cache, rx).await {
                crate::warn!("Could not register MPRIS on the session bus: {e}");
            }
        });
        Self { tx }
    }

    pub fn update(&self, state: PlayerState) {
        let _ = self.tx.send(state);
    }
}

async fn run(
    engine: WebviewWindow,
    main: WebviewWindow,
    cache: PathBuf,
    mut rx: mpsc::UnboundedReceiver<PlayerState>,
) -> zbus::Result<()> {
    trim_cache(&cache);
    let shared = Arc::new(Mutex::new(Shared::default()));
    let conn = zbus::connection::Builder::session()?
        .name(BUS_NAME)?
        .serve_at(PATH, Root { window: main })?
        .serve_at(PATH, Player { shared: shared.clone(), window: engine })?
        .build()
        .await?;
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_default();
    let ctx = Arc::new(Context { conn, shared, cache, http });
    crate::note!("MPRIS registered as {BUS_NAME}");
    while let Some(state) = rx.recv().await {
        update(&ctx, state).await;
    }
    Ok(())
}

async fn update(ctx: &Arc<Context>, s: PlayerState) {
    let mut changes: Vec<(&'static str, Value<'static>)> = Vec::new();
    let mut seeked = None;
    let mut fetch = None;
    {
        let mut p = ctx.shared.lock().unwrap();
        let mut status = if s.status.is_empty() { "Stopped".to_string() } else { s.status.clone() };
        if s.id != p.track || status == "Playing" {
            p.stopped_by_user = false;
        }
        if p.stopped_by_user && status == "Paused" {
            status = "Stopped".into();
        }
        let old_position = p.position;
        p.position = (s.position * 1e6) as i64;
        p.duration = (s.duration * 1e6) as i64;
        if p.status != status {
            p.status = status.clone();
            changes.push(("PlaybackStatus", Value::from(status)));
        }
        if p.available != s.available {
            p.available = s.available;
            for name in ["CanPlay", "CanPause", "CanSeek", "CanGoNext", "CanGoPrevious"] {
                changes.push((name, Value::from(s.available)));
            }
        }
        if p.volume != s.volume {
            p.volume = s.volume;
            changes.push(("Volume", Value::from(s.volume)));
        }
        let mut next = Metadata::default();
        if !s.id.is_empty() {
            next.track_id = format!("/net/thedoctorttv/track/t{}", hex::encode(s.id.as_bytes()));
            next.length = p.duration;
            next.title = s.title.clone();
            next.artist = s.artist.clone();
            next.album = s.album.clone();
            next.url = format!("https://music.youtube.com/watch?v={}", s.id);
        }
        let key = format!("{}{}", s.id, s.artwork.join("\n"));
        let reload = key != p.artwork_key;
        if !reload {
            next.art_url = p.metadata.art_url.clone();
        }
        if p.metadata != next {
            changes.push(("Metadata", Value::from(next.to_dbus())));
            p.metadata = next;
        }
        if p.track == s.id && (p.position - old_position).abs() > 2_000_000 {
            seeked = Some(p.position);
        }
        p.track = s.id.clone();
        if reload {
            p.artwork_key = key;
            p.generation += 1;
            if !s.id.is_empty() {
                fetch = Some((s.artwork.clone(), p.generation));
            }
        }
    }
    emit_changes(&ctx.conn, changes).await;
    if let Some(position) = seeked {
        if let Ok(emitter) = SignalEmitter::new(&ctx.conn, PATH) {
            let _ = Player::seeked(&emitter, position).await;
        }
    }
    if let Some((urls, generation)) = fetch {
        tauri::async_runtime::spawn(fetch_artwork(ctx.clone(), urls, generation));
    }
}

async fn emit_changes(conn: &Connection, changes: Vec<(&'static str, Value<'static>)>) {
    if changes.is_empty() {
        return;
    }
    let Ok(emitter) = SignalEmitter::new(conn, PATH) else { return };
    let changed: HashMap<&str, Value<'_>> = changes.into_iter().collect();
    let invalidated: &[&str] = &[];
    let _ = zbus::fdo::Properties::properties_changed(
        &emitter,
        InterfaceName::from_static_str_unchecked(PLAYER_INTERFACE),
        changed,
        Cow::Borrowed(invalidated),
    )
    .await;
}

// ------------------------------------------------------------------ artwork

/// Try each artwork URL in order (album art first, then video thumbnails)
/// until one downloads as a real image, then publish it as a local file.
async fn fetch_artwork(ctx: Arc<Context>, urls: Vec<String>, generation: u64) {
    for raw in urls {
        if ctx.shared.lock().unwrap().generation != generation {
            return;
        }
        let Some(url) = allowed_image_url(&raw) else { continue };
        let name = format!("{}.png", hex::encode(Sha256::digest(url.as_str().as_bytes())));
        let path = ctx.cache.join(name);
        if !path.exists() {
            let Some(bytes) = download(&ctx.http, &url).await else { continue };
            let target = path.clone();
            let saved = tokio::task::spawn_blocking(move || save_image(&bytes, &target))
                .await
                .unwrap_or(false);
            if !saved {
                continue;
            }
        }
        publish_artwork(&ctx, generation, &path).await;
        return;
    }
}

async fn download(http: &reqwest::Client, url: &Url) -> Option<Vec<u8>> {
    let mut response = http.get(url.clone()).send().await.ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    if response.content_length().is_some_and(|n| n as usize > MAX_IMAGE_BYTES) {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_IMAGE_BYTES {
            return None;
        }
    }
    Some(body)
}

/// Decode, check the size, and save as PNG. YouTube sometimes answers with a
/// tiny placeholder image and HTTP 200: those are rejected.
fn save_image(bytes: &[u8], path: &Path) -> bool {
    let Ok(reader) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format() else {
        return false;
    };
    let Ok((width, height)) = reader.into_dimensions() else { return false };
    if width > 8192 || height > 8192 || width < 200 || height < 150 {
        return false;
    }
    let Ok(image) = image::load_from_memory(bytes) else { return false };
    let temp = path.with_extension("png.part");
    if image.save_with_format(&temp, image::ImageFormat::Png).is_err() {
        let _ = std::fs::remove_file(&temp);
        return false;
    }
    std::fs::rename(&temp, path).is_ok()
}

async fn publish_artwork(ctx: &Context, generation: u64, path: &Path) {
    let art_url = Url::from_file_path(path).ok().map(|u| u.to_string());
    let metadata = {
        let mut p = ctx.shared.lock().unwrap();
        if p.generation != generation {
            return;
        }
        p.metadata.art_url = art_url;
        p.metadata.to_dbus()
    };
    emit_changes(&ctx.conn, vec![("Metadata", Value::from(metadata))]).await;
}

/// Keep the newest files only, so the cache can't grow forever.
fn trim_cache(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((meta.modified().ok()?, e.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files.into_iter().skip(CACHE_FILES) {
        let _ = std::fs::remove_file(path);
    }
}

// ------------------------------------------------------------------ D-Bus objects

struct Root {
    window: WebviewWindow,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        let _ = self.window.unminimize();
        let _ = self.window.show();
        let _ = self.window.set_focus();
    }

    fn quit(&self) {
        // Not close(): that may only hide the window (Close to tray).
        self.window.app_handle().exit(0);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> String {
        "YouTube Music Desktop".into()
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        APP_ID.into()
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["https".into()]
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Player {
    shared: Arc<Mutex<Shared>>,
    window: WebviewWindow,
}

impl Player {
    fn command(&self, js: &str) {
        player::command(&self.window, js);
    }

    fn user_action(&self, stopped: bool, js: &str) {
        self.shared.lock().unwrap().stopped_by_user = stopped;
        self.command(js);
    }

    fn seek_to(&self, seconds: f64) {
        let (available, duration) = {
            let p = self.shared.lock().unwrap();
            (p.available, p.duration)
        };
        if !available || !seconds.is_finite() {
            return;
        }
        let seconds = seconds.clamp(0.0, (duration as f64 / 1e6).max(0.0));
        self.command(&format!("if(v) v.currentTime={seconds};"));
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play(&self) {
        self.user_action(false, player::PLAY_JS);
    }

    fn pause(&self) {
        self.user_action(false, player::PAUSE_JS);
    }

    fn play_pause(&self) {
        self.user_action(false, player::TOGGLE_JS);
    }

    fn stop(&self) {
        self.user_action(true, "if(v) { v.pause(); v.currentTime=0; }");
    }

    fn next(&self) {
        self.command("document.querySelector('ytmusic-player-bar .next-button')?.click();");
    }

    fn previous(&self) {
        self.command("document.querySelector('ytmusic-player-bar .previous-button')?.click();");
    }

    fn seek(&self, offset: i64) {
        let position = self.shared.lock().unwrap().position;
        self.seek_to((position + offset) as f64 / 1e6);
    }

    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        let valid = {
            let p = self.shared.lock().unwrap();
            p.metadata.track_id == track_id.as_str() && position >= 0 && position <= p.duration
        };
        // A stale track ID means the request was for a previous song.
        if valid {
            self.seek_to(position as f64 / 1e6);
        }
    }

    fn open_uri(&self, uri: String) {
        if let Ok(url) = Url::parse(&uri) {
            if url.scheme() == "https" && url.host_str() == Some("music.youtube.com") {
                let _ = self.window.navigate(url);
            }
        }
    }

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.shared.lock().unwrap().status.clone()
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn set_rate(&mut self, _rate: f64) {}

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.shared.lock().unwrap().volume
    }

    #[zbus(property)]
    fn set_volume(&mut self, volume: f64) {
        if volume.is_finite() {
            crate::debug!("MPRIS: another program set the volume to {:.3}%", volume * 100.0);
            let volume = volume.clamp(0.0, 1.0);
            // The new choice, or Hub::keep_volume would undo it.
            if let Some(hub) = self.window.try_state::<Arc<crate::app::Hub>>() {
                hub.set_volume(volume);
            }
            let _ = player::action(&self.window, "volume", Some(volume));
        }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        self.shared.lock().unwrap().metadata.to_dbus()
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.shared.lock().unwrap().position
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.shared.lock().unwrap().available
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.shared.lock().unwrap().available
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.shared.lock().unwrap().available
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.shared.lock().unwrap().available
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.shared.lock().unwrap().available
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}
