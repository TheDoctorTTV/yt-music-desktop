//! The windows and the 500 ms engine poll.
//!
//!   main    the custom UI (ui/), visible
//!   engine  music.youtube.com, always hidden: sign-in cookies and playback
//!   signin  Google's sign-in page, only while signing in (account.rs)
//!
//! The poll runs js/player.js in the engine and hands each snapshot to the
//! UI (the "player-state" event), MPRIS, lyrics and Discord. Pages and the
//! account come from YouTube Music's API, called from Rust (api.rs).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::webview::{Color, NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::api::Api;
use crate::discord::Discord;
use crate::lyrics::Lyrics;
use crate::player::{self, PlayerState};
use crate::{commands, debug, desktop, info, settings};

const PLAYER_JS: &str = include_str!("../js/player.js");
const QUEUE_JS: &str = include_str!("../js/queue.js");
const POLL: Duration = Duration::from_millis(500);

pub fn run() {
    tauri::Builder::default()
        // One running copy: opening the app again shows this window instead.
        // Must be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| desktop::show(app)))
        // Remembers the main window's size and position. The engine and
        // sign-in windows are left out: the engine must stay hidden.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_denylist(&["engine", "signin"])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::engine_status,
            commands::player_command,
            commands::browse,
            commands::browse_more,
            commands::search,
            commands::search_more,
            commands::search_suggestions,
            commands::play,
            commands::get_queue,
            commands::get_settings,
            commands::set_settings,
            commands::sign_in,
            commands::sign_out,
            commands::open_external,
            commands::release_notes,
            commands::quit,
            commands::debug_logs,
            commands::debug_log,
            commands::debug_engine,
        ])
        // The hidden engine would keep the app running: closing the main
        // window quits. The engine is never destroyed: playback and the
        // API depend on it, so its close button (when Debug shows it) only
        // hides it again, and "Show engine window" reopens the same one.
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", WindowEvent::Destroyed) => window.app_handle().exit(0),
            ("engine", WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                let _ = window.hide();
                info!("Engine window closed by its close button; hidden instead");
            }
            _ => {}
        })
        .setup(|app| {
            setup(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while starting YouTube Music Desktop")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(hub) = app.try_state::<Arc<Hub>>() {
                    hub.shutdown();
                }
            }
        });
}

/// `--test-page <file>`: load a local fixture in the engine (tests/integration.py).
fn test_page() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    (args.len() == 3 && args[1] == "--test-page")
        .then(|| std::fs::canonicalize(&args[2]).ok())
        .flatten()
}

/// The custom UI's own pages: tauri://localhost on Linux, http(s)://tauri.localhost on Windows.
fn is_app_url(url: &Url) -> bool {
    url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost")
}

fn setup(app: &AppHandle) -> tauri::Result<()> {
    crate::log::attach(app.clone());
    info!(
        "YouTube Music Desktop {} starting ({} build, {})",
        env!("CARGO_PKG_VERSION"),
        if crate::log::DEBUG_BUILD { "debug" } else { "release" },
        std::env::consts::OS
    );
    crate::diag::system(app);
    let store = settings::Store::load(app.path().app_config_dir()?);
    let discord_on = store.get().discord;
    app.manage(store);

    let links = app.clone();
    let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("YouTube Music Desktop")
        .inner_size(1200.0, 800.0)
        .min_inner_size(760.0, 520.0)
        .additional_browser_args(desktop::WEBVIEW2_ARGS)
        // The Amethyst background, so the window never flashes white.
        .background_color(Color(0x2a, 0x1a, 0x33, 255))
        .on_page_load(|_, payload| match payload.event() {
            PageLoadEvent::Started => debug!("UI page loading {}", payload.url()),
            PageLoadEvent::Finished => info!("UI page loaded"),
        })
        // The UI never navigates away; a stray link opens in the browser.
        .on_navigation(move |url| {
            if is_app_url(url) {
                return true;
            }
            if url.scheme() == "https" || url.scheme() == "http" {
                info!("UI link opened in the browser: {url}");
                desktop::open_url(&links, url.as_str());
            }
            false
        })
        .build()?;
    info!("Main window created");

    let start = match test_page() {
        Some(path) => Url::from_file_path(path).unwrap_or_else(|_| Url::parse(player::HOME).unwrap()),
        None => Url::parse(player::HOME).expect("valid URL"),
    };
    let engine = WebviewWindowBuilder::new(app, "engine", WebviewUrl::External(start.clone()))
        .title("YouTube Music engine")
        .inner_size(1200.0, 800.0)
        .visible(false)
        .additional_browser_args(desktop::WEBVIEW2_ARGS)
        .on_new_window(|url, _| {
            debug!("Engine popup blocked: {url}");
            NewWindowResponse::Deny
        })
        .on_page_load(|window, payload| {
            let Some(hub) = window.try_state::<Arc<Hub>>() else { return };
            match payload.event() {
                PageLoadEvent::Started => {
                    info!("Engine page load started: {}", payload.url());
                    crate::diag::page_started();
                    hub.reset();
                }
                PageLoadEvent::Finished => {
                    info!("Engine loaded {}{}", payload.url().host_str().unwrap_or("(local)"), payload.url().path());
                    crate::diag::page_finished(&window);
                    hub.set_status("ready", "page load finished");
                }
            }
        })
        .build()?;
    info!("Engine window created (hidden), loading {start}");

    // The API config is fetched now, alongside the engine page, so the
    // first page the UI asks for doesn't wait for it.
    let api = Arc::new(Api::new(engine.clone()));
    app.manage(api.clone());

    let cache = app.path().app_cache_dir()?;
    let hub = Arc::new(Hub::new(engine.clone(), main, cache, discord_on, api.clone()));
    app.manage(hub.clone());
    let early = hub.clone();
    tauri::async_runtime::spawn(async move {
        // The config says whether the cookies are signed in, long before
        // the engine page does: the sidebar can show it straight away.
        if let Some(signed_in) = api.warm().await {
            early.set_signed_in(signed_in, "API config");
        }
    });
    info!("Setup done; polling the engine every {} ms", POLL.as_millis());
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(POLL);
        loop {
            tick.tick().await;
            hub.poll();
        }
    });
    Ok(())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    /// "loading" or "ready".
    pub status: String,
    pub signed_in: Option<bool>,
}

/// Fans each engine snapshot out to the UI, MPRIS, lyrics and Discord.
pub struct Hub {
    pub engine: WebviewWindow,
    main: WebviewWindow,
    /// Bumped on every engine page load, so a poll answer from the old page is dropped.
    navigation: AtomicU64,
    /// When the last poll was sent and not yet answered.
    pending: Mutex<Option<Instant>>,
    discord_on: AtomicBool,
    api: Arc<Api>,
    /// The signed-in account's name and photo (account/account_menu).
    account: Arc<Mutex<AccountLookup>>,
    status: Mutex<EngineStatus>,
    /// Debug builds: what was last logged about the engine (URL, track,
    /// play state), so only changes are logged.
    seen: Mutex<Seen>,
    /// The engine's queue (Up next), read again whenever player.js's
    /// queue key changes, and sent to the UI as the "queue" event.
    queue: Arc<Mutex<QueueState>>,
    #[cfg(target_os = "linux")]
    mpris: crate::mpris::Mpris,
    lyrics: Lyrics,
    discord: Discord,
}

impl Hub {
    fn new(engine: WebviewWindow, main: WebviewWindow, cache: PathBuf, discord_on: bool, api: Arc<Api>) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = &cache;
        Self {
            #[cfg(target_os = "linux")]
            mpris: crate::mpris::Mpris::start(engine.clone(), main.clone(), cache.join("artwork")),
            // Lyrics are shown in the UI's side panel (milestone 5).
            lyrics: Lyrics::start(main.clone()),
            discord: Discord::start(),
            engine,
            main,
            navigation: AtomicU64::new(0),
            pending: Mutex::new(None),
            discord_on: AtomicBool::new(discord_on),
            api,
            account: Arc::new(Mutex::new(AccountLookup::None)),
            status: Mutex::new(EngineStatus { status: "loading".into(), signed_in: None }),
            seen: Mutex::new(Seen::default()),
            queue: Arc::new(Mutex::new(QueueState::default())),
        }
    }

    pub fn status(&self) -> EngineStatus {
        self.status.lock().unwrap().clone()
    }

    fn set_status(&self, status: &str, reason: &str) {
        let current = {
            let mut s = self.status.lock().unwrap();
            if s.status == status {
                return;
            }
            s.status = status.into();
            s.clone()
        };
        info!("Engine status: {status} ({reason})");
        let _ = self.main.app_handle().emit_to("main", "engine-status", current);
    }

    pub fn set_discord(&self, on: bool) {
        self.discord_on.store(on, Ordering::SeqCst);
    }

    fn poll(self: &Arc<Self>) {
        {
            let mut pending = self.pending.lock().unwrap();
            // An answer can be lost if the page navigates; give up after 5 s.
            if pending.is_some_and(|sent| sent.elapsed() < Duration::from_secs(5)) {
                return;
            }
            if pending.is_some() {
                debug!("Engine poll unanswered for 5 s; sending a new one");
            }
            *pending = Some(Instant::now());
        }
        let navigation = self.navigation.load(Ordering::SeqCst);
        let hub = Arc::clone(self);
        let sent = self.engine.eval_with_callback(PLAYER_JS, move |json| {
            if let Some(sent) = hub.pending.lock().unwrap().take() {
                if sent.elapsed() > Duration::from_millis(400) {
                    debug!("Engine poll answered after {} ms (page busy)", sent.elapsed().as_millis());
                }
            }
            if navigation != hub.navigation.load(Ordering::SeqCst) {
                return;
            }
            let on_player = hub.engine.url().map(|u| player::is_player_page(&u)).unwrap_or(false);
            let state = if on_player {
                serde_json::from_str(&json).unwrap_or_default()
            } else {
                PlayerState::default()
            };
            hub.update(state, on_player);
        });
        if let Err(e) = sent {
            debug!("Engine poll couldn't be sent: {e}");
            *self.pending.lock().unwrap() = None;
        }
    }

    fn update(&self, mut state: PlayerState, on_player: bool) {
        state.discord_enabled = self.discord_on.load(Ordering::SeqCst);
        if on_player {
            // The page answered: it's usable even if its load event is late.
            self.set_status("ready", "page answered the poll");
            // Early in a page load ytcfg is still empty and LOGGED_IN reads
            // as false; only a filled-in ytcfg counts.
            if state.sign_in_known {
                self.set_signed_in(state.signed_in, "engine page");
            }
            self.queue_changed(&state.queue_key);
            state.links.retain(|l| crate::music::valid_id(&l.browse_id));
        }
        state.signed_in = self.status.lock().unwrap().signed_in == Some(true);
        state.account = self.account(state.signed_in);
        if crate::log::DEBUG_BUILD {
            self.trace(&state);
        }
        let _ = self.main.app_handle().emit_to("main", "player-state", &state);
        #[cfg(target_os = "linux")]
        self.mpris.update(state.clone());
        self.lyrics.update(state.clone());
        self.discord.update(state);
    }

    /// Debug builds: log the engine's URL, track and play state when they change.
    fn trace(&self, state: &PlayerState) {
        let url = self.engine.url().map(|u| u.to_string()).unwrap_or_default();
        let mut seen = self.seen.lock().unwrap();
        if seen.url != url {
            debug!("Engine URL: {url}");
            seen.url = url;
        }
        // Logged once the title is there too (it arrives a poll later).
        if seen.track != state.id && (state.id.is_empty() || !state.title.is_empty()) {
            if !state.id.is_empty() {
                info!(
                    "Track: {} \"{}\" by {} ({}), album \"{}\"",
                    state.id, state.title, state.artist, clock(state.duration), state.album
                );
            }
            seen.track = state.id.clone();
        }
        if seen.status != state.status {
            debug!("Player: {} at {}, volume {:.0}%", state.status, clock(state.position), state.volume * 100.0);
            seen.status = state.status.clone();
        }
    }

    /// Signed in or not, from the API config (early) or the engine page.
    /// A change between two known values means the cookies changed (sign-in
    /// or sign-out): the API config and the account are fetched again.
    pub fn set_signed_in(&self, signed_in: bool, source: &str) {
        let (previous, status) = {
            let mut s = self.status.lock().unwrap();
            if s.signed_in == Some(signed_in) {
                return;
            }
            let previous = s.signed_in.replace(signed_in);
            (previous, s.clone())
        };
        info!("Signed in: {signed_in} (from {source})");
        if previous.is_some() {
            self.api.invalidate("sign-in changed");
            *self.account.lock().unwrap() = AccountLookup::None;
        }
        let _ = self.main.app_handle().emit_to("main", "engine-status", status);
        if signed_in {
            self.account(true);
        }
    }

    /// The account to show, starting the lookup the first time it's needed.
    fn account(&self, signed_in: bool) -> Option<player::Account> {
        if !signed_in {
            return None;
        }
        let mut lookup = self.account.lock().unwrap();
        if let AccountLookup::Done(account) = &*lookup {
            return Some(account.clone());
        }
        if matches!(*lookup, AccountLookup::Loading) {
            return None;
        }
        *lookup = AccountLookup::Loading;
        let api = self.api.clone();
        let slot = self.account.clone();
        tauri::async_runtime::spawn(async move {
            let result = api
                .call("account/account_menu", serde_json::json!({}))
                .await
                .and_then(|data| crate::music::account(&data));
            let mut lookup = slot.lock().unwrap();
            // Signed out (or in again) meanwhile: this answer is stale.
            if !matches!(*lookup, AccountLookup::Loading) {
                return;
            }
            *lookup = match result {
                Ok(mut account) => {
                    info!("Account loaded: {} {}", account.name, account.handle);
                    if player::allowed_image_url(&account.photo).is_none() {
                        account.photo.clear();
                    }
                    AccountLookup::Done(account)
                }
                Err(error) => {
                    crate::warn!("Couldn't load the account name and photo: {error}");
                    AccountLookup::Done(player::Account { error: Some(error), ..Default::default() })
                }
            };
        });
        None
    }

    /// The queue for the UI (get_queue, when the Now playing view opens).
    pub fn queue(&self) -> crate::music::Queue {
        self.queue.lock().unwrap().queue.clone()
    }

    /// Reads the queue with js/queue.js when its key changed, one read at a time.
    fn queue_changed(&self, key: &str) {
        {
            let mut state = self.queue.lock().unwrap();
            if state.key == key || state.busy {
                return;
            }
            state.busy = true;
        }
        let key = key.to_string();
        let shared = self.queue.clone();
        let main = self.main.clone();
        let sent = self.engine.eval_with_callback(QUEUE_JS, move |json| {
            let value: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
            let queue = crate::music::queue(&value);
            debug!(
                "Queue: {} items, playing {:?}, autoplay from {:?}, \"{} {}\", {} chips, related {}",
                queue.items.len(),
                queue.current,
                queue.automix_from,
                queue.title,
                queue.source,
                queue.chips.len(),
                queue.related.is_some()
            );
            {
                let mut state = shared.lock().unwrap();
                state.key = key.clone();
                state.busy = false;
                state.queue = queue.clone();
            }
            let _ = main.app_handle().emit_to("main", "queue", queue);
        });
        if let Err(e) = sent {
            debug!("Queue read couldn't be sent: {e}");
            self.queue.lock().unwrap().busy = false;
        }
    }

    fn reset(&self) {
        self.navigation.fetch_add(1, Ordering::SeqCst);
        *self.pending.lock().unwrap() = None;
        self.set_status("loading", "engine page load started");
        let _ = self.main.app_handle().emit_to("main", "player-state", PlayerState::default());
        *self.queue.lock().unwrap() = QueueState::default();
        let _ = self.main.app_handle().emit_to("main", "queue", crate::music::Queue::default());
        #[cfg(target_os = "linux")]
        self.mpris.update(PlayerState::default());
        self.lyrics.reset();
        self.discord.clear();
    }

    fn shutdown(&self) {
        self.discord.shutdown();
    }
}

#[derive(Default)]
struct QueueState {
    /// player.js's queue key this queue was read for.
    key: String,
    /// A read is running.
    busy: bool,
    queue: crate::music::Queue,
}

enum AccountLookup {
    None,
    Loading,
    Done(player::Account),
}

/// What `Hub::trace` logged last.
#[derive(Default)]
struct Seen {
    url: String,
    track: String,
    status: String,
}

/// 245.3 → "4:05", for the log.
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
