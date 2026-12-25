//! Windows media controls (SMTC: the media overlay, the lock screen, media
//! keys), doing on Windows what mpris.rs does on Linux: the same player
//! state in, the same commands out, tied to the main window.
//!
//!   engine snapshot ─► Smtc::update ─► title, artist, album, cover,
//!                                      playing/paused and position
//!   media key / overlay button ─► on_event ─► player.rs scripts in the engine
//!
//! Through the `souvlaki` crate, which wraps SystemMediaTransportControls
//! for a window (it needs the main window's HWND). WebView2's own media
//! controls are switched off (desktop::WEBVIEW2_ARGS), so there's only this
//! entry, not a second one for the hidden engine.

use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use tauri::{Manager, WebviewWindow};

use crate::player::{self, PlayerState};
use crate::{debug, warn};

/// A seek without an amount (a media key's fast-forward), in seconds.
const SEEK_STEP: f64 = 10.0;

/// What was last sent, so only changes go to Windows.
#[derive(Default)]
struct Sent {
    metadata: String,
    status: String,
    position: f64,
    at: Option<Instant>,
}

/// What the media key handler needs to know about the song now.
#[derive(Default)]
struct Now {
    position: f64,
    duration: f64,
    ad: bool,
}

pub struct Smtc {
    controls: Arc<Mutex<Option<MediaControls>>>,
    sent: Mutex<Sent>,
    now: Arc<Mutex<Now>>,
}

impl Smtc {
    /// Sets up the controls for the main window, on its own thread (the
    /// window's HWND belongs to it). Media keys then run in the engine.
    pub fn start(main: WebviewWindow, engine: WebviewWindow) -> Self {
        let controls = Arc::new(Mutex::new(None));
        let now = Arc::new(Mutex::new(Now::default()));
        let slot = controls.clone();
        let shared = now.clone();
        let window = main.clone();
        let result = main.run_on_main_thread(move || {
            let hwnd = match window.hwnd() {
                Ok(h) => h.0 as *mut c_void,
                Err(e) => {
                    warn!("Windows media controls: no window handle: {e}");
                    return;
                }
            };
            let config = PlatformConfig { display_name: "YouTube Music Desktop", dbus_name: "ytmusicdesktop", hwnd: Some(hwnd) };
            let mut controls = match MediaControls::new(config) {
                Ok(c) => c,
                Err(e) => {
                    warn!("Windows media controls couldn't start: {e:?}");
                    return;
                }
            };
            let app = window.app_handle().clone();
            if let Err(e) = controls.attach(move |event| on_event(&app, &engine, &shared, event)) {
                warn!("Windows media controls: couldn't listen for buttons: {e:?}");
            }
            *slot.lock().unwrap() = Some(controls);
            crate::note!("Windows media controls (SMTC) ready");
        });
        if let Err(e) = result {
            warn!("Windows media controls: couldn't reach the main window: {e}");
        }
        Self { controls, sent: Mutex::new(Sent::default()), now }
    }

    /// One engine snapshot: what's playing, and whether it plays.
    pub fn update(&self, s: PlayerState) {
        {
            let mut now = self.now.lock().unwrap();
            now.position = s.position;
            now.duration = s.duration;
            now.ad = s.ad;
        }
        let mut guard = self.controls.lock().unwrap();
        let Some(controls) = guard.as_mut() else { return };
        let mut sent = self.sent.lock().unwrap();

        // The song: sent when it (or its cover) changes.
        let cover = cover(&s.artwork);
        let key = format!("{}\n{}\n{}\n{}\n{}\n{}", s.id, s.title, s.artist, s.album, cover.unwrap_or(""), s.duration.round());
        if key != sent.metadata {
            sent.metadata = key;
            let metadata = if s.id.is_empty() {
                MediaMetadata::default()
            } else {
                MediaMetadata {
                    title: Some(&s.title),
                    artist: Some(&s.artist),
                    album: (!s.album.is_empty()).then_some(s.album.as_str()),
                    cover_url: cover,
                    duration: (s.duration > 0.0).then(|| Duration::from_secs_f64(s.duration)),
                }
            };
            if let Err(e) = controls.set_metadata(metadata) {
                debug!("Windows media controls: metadata not set: {e:?}");
            }
        }

        // Playing, paused or stopped, with the position: sent on a change of
        // state, a jump (seek, new song), or every few seconds while playing
        // so the overlay's bar keeps up.
        let status = if s.id.is_empty() { "Stopped" } else { s.status.as_str() };
        let expected = sent.position + sent.at.map_or(0.0, |t| if sent.status == "Playing" { t.elapsed().as_secs_f64() } else { 0.0 });
        let jumped = (s.position - expected).abs() > 2.0;
        let stale = sent.at.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) && status == "Playing";
        if status != sent.status || jumped || stale {
            let progress = Some(MediaPosition(Duration::from_secs_f64(s.position.max(0.0))));
            let playback = match status {
                "Playing" => MediaPlayback::Playing { progress },
                "Paused" => MediaPlayback::Paused { progress },
                _ => MediaPlayback::Stopped,
            };
            if let Err(e) = controls.set_playback(playback) {
                debug!("Windows media controls: state not set: {e:?}");
            }
            sent.status = status.to_string();
            sent.position = s.position;
            sent.at = Some(Instant::now());
        }
    }
}

/// The cover for Windows: the first picture that isn't a guess at the
/// video's largest thumbnail (many videos don't have that one).
fn cover(artwork: &[String]) -> Option<&str> {
    artwork
        .iter()
        .find(|u| !u.contains("maxresdefault"))
        .or_else(|| artwork.first())
        .map(String::as_str)
        .filter(|u| player::allowed_image_url(u).is_some())
}

/// A media key or overlay button, done in the engine as the app's own
/// buttons do. Seeking and skipping wait out an ad, as in the player bar.
fn on_event(app: &tauri::AppHandle, engine: &WebviewWindow, now: &Mutex<Now>, event: MediaControlEvent) {
    let (position, duration, ad) = {
        let n = now.lock().unwrap();
        (n.position, n.duration, n.ad)
    };
    let seek = |to: f64| {
        if !ad {
            let _ = player::action(engine, "seek", Some(to.clamp(0.0, duration.max(0.0))));
        }
    };
    debug!("Windows media controls: {event:?}");
    match event {
        MediaControlEvent::Play => player::command(engine, player::PLAY_JS),
        MediaControlEvent::Pause | MediaControlEvent::Stop => player::command(engine, player::PAUSE_JS),
        MediaControlEvent::Toggle => player::command(engine, player::TOGGLE_JS),
        MediaControlEvent::Next if !ad => {
            let _ = player::action(engine, "next", None);
        }
        MediaControlEvent::Previous if !ad => {
            let _ = player::action(engine, "previous", None);
        }
        MediaControlEvent::Seek(SeekDirection::Forward) => seek(position + SEEK_STEP),
        MediaControlEvent::Seek(SeekDirection::Backward) => seek(position - SEEK_STEP),
        MediaControlEvent::SeekBy(SeekDirection::Forward, by) => seek(position + by.as_secs_f64()),
        MediaControlEvent::SeekBy(SeekDirection::Backward, by) => seek(position - by.as_secs_f64()),
        MediaControlEvent::SetPosition(MediaPosition(at)) => seek(at.as_secs_f64()),
        MediaControlEvent::Raise => crate::desktop::show(app),
        _ => {}
    }
}
