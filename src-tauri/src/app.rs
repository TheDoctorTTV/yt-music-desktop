//! The windows and the 500 ms engine poll.
//!
//!   main    the custom UI (ui/), visible
//!   engine  music.youtube.com, always hidden: sign-in cookies and playback
//!   signin  Google's sign-in page, only while signing in (account.rs)
//!
//! The poll runs js/player.js in the engine and hands each snapshot to the
//! UI (the "player-state" event), MPRIS, lyrics and Discord. Pages and the
//! account come from YouTube Music's API, called from Rust (api.rs).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::webview::{Color, NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use tauri_plugin_window_state::StateFlags;

use crate::api::Api;
use crate::discord::Discord;
use crate::lyrics::Lyrics;
use crate::player::{self, PlayerState};
use crate::plugins::{self, css_script, Plugins};
use crate::{commands, debug, desktop, info, settings, warn};

const PLAYER_JS: &str = include_str!("../js/player.js");
const QUEUE_JS: &str = include_str!("../js/queue.js");
const VOLUME_LOG_JS: &str = include_str!("../js/volume-log.js");
const SKIP_AD_JS: &str = include_str!("../js/skip-ad.js");
const POLL: Duration = Duration::from_millis(500);
/// For a few seconds after a player action or a song change: the UI sees
/// the new song (and that it started) sooner.
const FAST_POLL: Duration = Duration::from_millis(150);
const FAST_FOR: Duration = Duration::from_secs(3);

/// Off until setup() has registered everything the commands use. The UI waits
/// for it (`wait_ready`) before its first request: on Windows its page
/// already runs, and its commands are answered, while setup() is still
/// creating the engine window.
pub struct Ready(tokio::sync::watch::Sender<bool>);

impl Ready {
    fn new() -> Self {
        Self(tokio::sync::watch::Sender::new(false))
    }

    fn set(&self) {
        self.0.send_replace(true);
    }

    /// Returns at once if it's already on.
    pub async fn wait(&self) {
        let mut ready = self.0.subscribe();
        let _ = ready.wait_for(|on| *on).await;
    }
}

pub fn run() {
    tauri::Builder::default()
        // One running copy: opening the app again shows this window instead.
        // Must be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // Not for a start at login while it's already running.
            if !args.iter().any(|arg| arg == crate::autostart::ARG) {
                desktop::show(app);
            }
        }))
        // Remembers the main window's position, maximized and fullscreen.
        // Not whether it was visible: it may have been in the tray.
        // Not its size: window_size.rs keeps that in logical pixels (the
        // plugin's physical size comes back too big on scaled Wayland). The
        // engine and sign-in windows are left out: the engine must stay hidden.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::all().difference(StateFlags::SIZE | StateFlags::VISIBLE))
                .with_denylist(&["engine", "signin"])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::wait_ready,
            commands::app_info,
            commands::engine_status,
            commands::player_command,
            commands::browse,
            commands::browse_more,
            commands::search,
            commands::search_more,
            commands::search_suggestions,
            commands::lyrics_panel,
            commands::comments,
            commands::comments_more,
            commands::menu_action,
            commands::play,
            commands::get_queue,
            commands::get_settings,
            commands::set_settings,
            commands::yt_settings,
            commands::set_yt_setting,
            commands::startup,
            commands::set_autostart,
            commands::list_plugins,
            commands::set_plugin,
            commands::open_plugins,
            commands::sign_in,
            commands::sign_out,
            commands::switch_account,
            commands::open_external,
            commands::update_channel,
            commands::set_update_channel,
            commands::check_updates,
            commands::install_update,
            commands::quit,
            commands::debug_logs,
            commands::set_debug_page,
            commands::save_log,
            commands::debug_log,
            commands::debug_engine,
            commands::log_file,
            commands::open_logs,
        ])
        // The hidden engine would keep the app running: closing the main
        // window quits, or only hides it with Close to tray. The engine is never destroyed: playback and the
        // API depend on it, so its close button (when Debug shows it) only
        // hides it again, and "Show engine window" reopens the same one.
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                crate::window_size::save(window);
                if crate::tray::close_hides(window.app_handle()) {
                    api.prevent_close();
                    let _ = window.hide();
                    crate::note!("Window closed to the tray");
                }
            }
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
                // Quitting with Ctrl+Q skips CloseRequested: save here too.
                // A window in the tray was saved when it was hidden.
                if let Some(main) = app.get_webview_window("main").filter(|w| w.is_visible().unwrap_or(true)) {
                    crate::window_size::save(&main.as_ref().window());
                }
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

/// `--safe-mode`: no plugins for this run, in case one hides the Plugins page.
fn safe_mode() -> bool {
    std::env::args().skip(1).any(|arg| arg == "--safe-mode")
}

/// The custom UI's own pages: tauri://localhost on Linux, http(s)://tauri.localhost on Windows.
fn is_app_url(url: &Url) -> bool {
    url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost")
}

/// Starts or stops saving the log to `<cache folder>/logs/`.
pub fn set_log_file(app: &AppHandle, on: bool) {
    let dir = app.path().app_cache_dir().ok().map(|d| d.join("logs"));
    match crate::log::save_to(if on { dir.as_deref() } else { None }) {
        Ok(Some(path)) => crate::note!("Log file: {}", path.display()),
        Ok(None) => {}
        Err(e) => warn!("Couldn't save the log: {e}"),
    }
}

fn setup(app: &AppHandle) -> tauri::Result<()> {
    crate::log::attach(app.clone());
    crate::note!(
        "YouTube Music Desktop {} starting ({} build, {})",
        env!("CARGO_PKG_VERSION"),
        if crate::log::DEBUG_BUILD { "debug" } else { "release" },
        std::env::consts::OS
    );
    crate::diag::system(app);
    // Windows: the exe left over from the last update.
    crate::updates::cleanup_after_update(app);
    let config_dir = app.path().app_config_dir()?;

    let (width, height) = crate::window_size::load(&config_dir);
    let plugins = Plugins::new(&config_dir, safe_mode());
    let store = settings::Store::load(config_dir);
    // Release builds: left on, the Debug page keeps the whole log from here.
    crate::log::set_page(store.get().debug_page);
    // With a Debug page: CPU, memory and video memory every 5 s (perf.rs).
    crate::perf::start(app.clone());
    // Debug builds: the log file, if the Debug page's switch is on. Lines
    // from before this point are written first. Release builds only write one
    // when the user saves it (commands::save_log).
    if crate::log::DEBUG_BUILD && store.get().save_log {
        set_log_file(app, true);
    }
    let discord_on = store.get().discord;
    let volume = store.get().volume;
    let saved = store.get();
    let (red, green, blue) = saved.background();
    // Runs before the page is parsed; the script in index.html's <head> uses
    // it. Settings::cleaned only lets known values through, so they need no
    // escaping.
    let look_script = format!("window.__THEME__ = \"{}\"; window.__SIDEBAR__ = \"{}\";", saved.theme, saved.sidebar);
    // The plugins' CSS goes the same way, so it's there from the first frame.
    let found = plugins.list(&store).plugins;
    let plugin_script = css_script(&found);
    let page_scripts = plugins.start_page_scripts(&found);
    app.manage(store);
    app.manage(plugins);
    // Before the main window: its page asks for this first.
    app.manage(Ready::new());

    // Start minimized: only at login, not when the user opens the app.
    let hidden = saved.start_minimized && crate::autostart::at_login();
    crate::autostart::refresh(app);

    let links = app.clone();
    let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        // The web inspector only in development builds (cargo's debug
        // profile, cargo run), opened with Ctrl+Shift+I; never in a release.
        .devtools(cfg!(debug_assertions))
        .title("YouTube Music Desktop")
        // Logical pixels, so the scale doesn't matter (window_size.rs).
        .inner_size(width, height)
        .min_inner_size(crate::window_size::MIN.0, crate::window_size::MIN.1)
        .visible(!hidden)
        .additional_browser_args(desktop::WEBVIEW2_ARGS)
        // The saved theme from the first frame: the window's background
        // until the page is drawn, then the page itself.
        .background_color(Color(red, green, blue, 255))
        .initialization_script(look_script)
        .initialization_script(plugin_script)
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
    if hidden {
        crate::note!("Started with the system, hidden in the tray");
    }
    crate::tray::start(app, hidden);

    let start = match test_page() {
        Some(path) => Url::from_file_path(path).unwrap_or_else(|_| Url::parse(player::HOME).unwrap()),
        None => Url::parse(player::HOME).expect("valid URL"),
    };
    let mut engine = WebviewWindowBuilder::new(app, "engine", WebviewUrl::External(start.clone()))
        .devtools(cfg!(debug_assertions))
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
                    crate::note!("Engine page load started: {}", crate::log::address(payload.url()));
                    crate::diag::page_started();
                    hub.reset();
                    if player::is_player_page(payload.url()) && payload.url().path() == "/" {
                        hub.home_loads.fetch_add(1, Ordering::SeqCst);
                    }
                }
                PageLoadEvent::Finished => {
                    crate::note!("Engine loaded {}", crate::log::address(payload.url()));
                    crate::diag::page_finished(&window);
                    hub.set_status("ready", "page load finished");
                }
            }
        });
    if crate::log::DEBUG_BUILD {
        // Notes who changes the volume, for the log.
        engine = engine.initialization_script(VOLUME_LOG_JS);
    }
    engine = engine.initialization_script(SKIP_AD_JS);
    // Plugins' page scripts, before YouTube Music's own. They can only be
    // added while creating the window, so changes need a restart.
    for script in page_scripts {
        engine = engine.initialization_script(script);
    }
    let engine = engine.build()?;
    #[cfg(target_os = "linux")]
    crate::click::size_page(&engine);
    info!("Engine window created (hidden), loading {start}");
    // The engine is never seen and plays audio only, so its page needn't be
    // drawn on the GPU: without hardware acceleration it keeps no textures
    // or GPU buffers (the app used over 500 MB of video memory with two
    // accelerated web views). The main window keeps the GPU for its
    // animations. WebView2 (Windows) shares its GPU setting between the two
    // windows, so this is Linux only.
    #[cfg(target_os = "linux")]
    {
        let result = engine.with_webview(|webview| {
            use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt, WebViewExt};
            if let Some(settings) = webview.inner().settings() {
                settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
            }
        });
        match result {
            Ok(()) => crate::note!("Engine: hardware acceleration off (hidden, audio only)"),
            Err(e) => warn!("Engine: couldn't turn hardware acceleration off: {e}"),
        }
    }

    // The API config is fetched now, alongside the engine page, so the
    // first page the UI asks for doesn't wait for it.
    let api = Arc::new(Api::new(engine.clone()));
    app.manage(api.clone());

    let cache = app.path().app_cache_dir()?;
    let hub = Arc::new(Hub::new(engine.clone(), main, cache, discord_on, volume, api.clone()));
    app.manage(hub.clone());
    // Every state is registered: the UI can start.
    app.state::<Ready>().set();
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
        // Every 500 ms, or every 150 ms for a moment after a click or a song
        // change (Hub::hurry). A poll still waits for the last one's answer.
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        let mut last = Instant::now() - POLL;
        loop {
            tick.tick().await;
            let every = if Instant::now() < *hub.fast_until.lock().unwrap() { FAST_POLL } else { POLL };
            if last.elapsed() >= every {
                last = Instant::now();
                hub.poll();
            }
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

/// What Hub::keep_playing knows about the song changes.
#[derive(Default)]
struct Resume {
    song: String,
    status: String,
    /// Next or previous was pressed (when).
    skipped: Option<Instant>,
    /// The new song should start; since when it's been waited for.
    waiting: Option<Instant>,
}

impl Resume {
    /// How long a new song may stay paused before play is pressed.
    const GRACE: Duration = Duration::from_millis(1500);
    /// A song change this soon after next/previous comes from it.
    const SKIP_WINDOW: Duration = Duration::from_secs(5);
}

/// What Hub::check_play knows about the last thing asked to play.
#[derive(Default)]
struct Asked {
    /// The song and queue in the engine, as of the last snapshot.
    song: String,
    queue: String,
    waiting: Option<Waiting>,
}

/// Asked to play, nothing started yet.
struct Waiting {
    /// What was asked for, for the log.
    what: String,
    at: Instant,
    /// The song and queue in the engine at the time.
    song: String,
    queue: String,
}

impl Asked {
    /// A slow start takes a few seconds; after this long it isn't coming.
    const GIVE_UP: Duration = Duration::from_secs(10);

    fn play(&mut self, what: String) {
        self.waiting = Some(Waiting { what, at: Instant::now(), song: self.song.clone(), queue: self.queue.clone() });
    }

    /// What was asked for, once, if it still hasn't started.
    fn check(&mut self, state: &PlayerState) -> Option<String> {
        self.song = state.id.clone();
        self.queue = state.queue_key.clone();
        let w = self.waiting.as_ref()?;
        let waited = w.at.elapsed();
        // Another song, or the same one from its beginning or in a new queue
        // (a mix of it). An empty queue's key starts with "|". An ad comes first.
        let new_queue = state.queue_key != w.queue && !state.queue_key.starts_with('|');
        let same_again = state.status == "Playing" && (new_queue || state.position < waited.as_secs_f64() + 1.0);
        if state.ad || (!state.id.is_empty() && (state.id != w.song || same_again)) {
            self.waiting = None;
            return None;
        }
        (waited >= Self::GIVE_UP).then(|| self.waiting.take().map(|w| w.what)).flatten()
    }
}

/// The volume Hub::keep_volume keeps.
struct Volume {
    wanted: f64,
    /// When it was last put back.
    last_applied: Option<Instant>,
    /// Changed since it was last saved (when).
    unsaved: Option<Instant>,
    /// Just chosen: the engine hasn't caught up yet.
    quiet_until: Instant,
}

impl Volume {
    /// Don't send it more often than this while waiting for it to land.
    const RETRY: Duration = Duration::from_millis(600);
    /// Saved once it hasn't changed for this long.
    const SAVE_AFTER: Duration = Duration::from_millis(1500);
    /// After a new choice, snapshots are ignored this long.
    const QUIET: Duration = Duration::from_millis(1200);

    fn new(wanted: f64) -> Self {
        Self { wanted, last_applied: None, unsaved: None, quiet_until: Instant::now() }
    }

    /// Chosen by the user: the slider, the speaker button or MPRIS.
    fn chosen(&mut self, volume: f64) {
        let now = Instant::now();
        if (volume - self.wanted).abs() > f64::EPSILON {
            self.wanted = volume;
            self.unsaved = Some(now);
        }
        // Snapshots taken before the engine got it still show the old one.
        self.quiet_until = now + Self::QUIET;
    }

    /// The engine has the wanted volume. PipeWire and PulseAudio store
    /// volume as 65536 steps of its cube root, so 5% comes back as 5.0002%.
    /// Compared the same way, a small change at a low volume (2% to 1.4%)
    /// still counts.
    fn matches(&self, engine: f64) -> bool {
        (engine.max(0.0).cbrt() - self.wanted.cbrt()).abs() <= 2.0 / 65536.0
    }

    /// From one engine snapshot: the volume to put back, if the engine has
    /// another, and the volume to save, if it's time.
    fn check(&mut self, engine: f64) -> (Option<f64>, Option<f64>) {
        let now = Instant::now();
        let mut apply = None;
        if now >= self.quiet_until
            && !self.matches(engine)
            && self.last_applied.is_none_or(|t| now.duration_since(t) >= Self::RETRY)
        {
            self.last_applied = Some(now);
            apply = Some(self.wanted);
        }
        let save = match self.unsaved {
            Some(t) if now.duration_since(t) >= Self::SAVE_AFTER => {
                self.unsaved = None;
                Some(self.wanted)
            }
            _ => None,
        };
        (apply, save)
    }
}

/// The song hidden by the player bar's ✕ (Hub::dismiss). `id` is filled in
/// from the next engine snapshot.
struct Dismissed {
    id: Option<String>,
    at: Instant,
}

/// The ad that's playing.
#[derive(Default)]
struct AdSeen {
    started: Option<Instant>,
    /// YouTube's skip button was there in the last snapshot.
    skip: bool,
    /// Skip ad was pressed, and what came of it isn't logged yet.
    pressed: Option<Instant>,
}

/// js/skip-ad.js's answer to "where is the skip button?".
#[derive(Default, Deserialize)]
#[serde(default)]
struct SkipTarget {
    x: f64,
    y: f64,
    button: String,
    /// Why it can't be pressed; empty when it can.
    problem: String,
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
    /// Bumped whenever the account changes, so an answer about the last one is dropped.
    account_turn: Arc<AtomicU64>,
    /// An account switch is running (Hub::switch_account).
    switching: AtomicBool,
    /// How often the engine started loading YouTube Music's Home: that's
    /// where a switch ends.
    home_loads: AtomicU64,
    status: Mutex<EngineStatus>,
    /// Debug builds: what was last logged about the engine (URL, track,
    /// play state), so only changes are logged.
    seen: Mutex<Seen>,
    /// The engine's queue (Up next), read again whenever player.js's
    /// queue key changes, and sent to the UI as the "queue" event.
    queue: Arc<Mutex<QueueState>>,
    /// The player bar's ✕ was pressed: YouTube Music empties the queue but
    /// keeps the song in its player (and its server). That song is hidden
    /// from the UI, MPRIS, lyrics and Discord until another plays.
    dismissed: Mutex<Option<Dismissed>>,
    /// The volume to keep (Hub::keep_volume).
    volume: Mutex<Volume>,
    /// When keep_audio_only last sent each fix, so it isn't sent every poll
    /// while the engine catches up.
    audio_fixes: Mutex<HashMap<&'static str, Instant>>,
    /// An ad is playing (the last snapshot said so): seeking and skipping
    /// are refused, as the player bar shows.
    pub ad: AtomicBool,
    /// The ad that's playing, for the log (Hub::trace_ad).
    ad_seen: Mutex<AdSeen>,
    /// A song skipped to while playing that should start (Hub::keep_playing).
    resume: Mutex<Resume>,
    /// The last thing asked to play, until it starts (Hub::check_play).
    asked: Mutex<Asked>,
    /// Poll the engine faster until then (Hub::hurry).
    fast_until: Mutex<Instant>,
    #[cfg(target_os = "linux")]
    mpris: crate::mpris::Mpris,
    /// Windows media controls (the overlay, the lock screen, media keys).
    #[cfg(windows)]
    smtc: crate::smtc::Smtc,
    /// The Lyrics tab's lookups (commands::lyrics_panel opens and closes it).
    pub lyrics: Lyrics,
    discord: Discord,
}

impl Hub {
    fn new(engine: WebviewWindow, main: WebviewWindow, cache: PathBuf, discord_on: bool, volume: f64, api: Arc<Api>) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = &cache;
        Self {
            #[cfg(target_os = "linux")]
            mpris: crate::mpris::Mpris::start(engine.clone(), main.clone(), cache.join("artwork")),
            #[cfg(windows)]
            smtc: crate::smtc::Smtc::start(main.clone(), engine.clone()),
            // Lyrics go to the Now playing view's Lyrics tab ("lyrics" event).
            lyrics: Lyrics::start(main.clone(), api.clone()),
            discord: Discord::start(),
            engine,
            main,
            navigation: AtomicU64::new(0),
            pending: Mutex::new(None),
            discord_on: AtomicBool::new(discord_on),
            api,
            account: Arc::new(Mutex::new(AccountLookup::None)),
            account_turn: Arc::new(AtomicU64::new(0)),
            switching: AtomicBool::new(false),
            home_loads: AtomicU64::new(0),
            status: Mutex::new(EngineStatus { status: "loading".into(), signed_in: None }),
            seen: Mutex::new(Seen::default()),
            queue: Arc::new(Mutex::new(QueueState::default())),
            dismissed: Mutex::new(None),
            volume: Mutex::new(Volume::new(volume)),
            audio_fixes: Mutex::new(HashMap::new()),
            ad: AtomicBool::new(false),
            ad_seen: Mutex::new(AdSeen::default()),
            resume: Mutex::new(Resume::default()),
            asked: Mutex::new(Asked::default()),
            fast_until: Mutex::new(Instant::now()),
        }
    }

    /// The volume chosen in the UI (player_command "volume") or by another
    /// program through MPRIS.
    pub fn set_volume(&self, volume: f64) {
        if volume.is_finite() {
            self.volume.lock().unwrap().chosen(volume.clamp(0.0, 1.0));
        }
    }

    /// Only the user changes the volume (set_volume). YouTube Music starts
    /// every song at 100% and sets its own volume again now and then, so
    /// whenever the engine has another volume, the chosen one is put back.
    /// The choice is saved to settings.json once it has stayed the same for
    /// a moment.
    fn keep_volume(&self, state: &PlayerState) {
        if state.id.is_empty() || !state.volume.is_finite() {
            return;
        }
        let (apply, save) = self.volume.lock().unwrap().check(state.volume);
        if let Some(volume) = apply {
            debug!("Volume: putting back {:.3}% (the engine has {:.3}%)", volume * 100.0, state.volume * 100.0);
            let _ = player::action(&self.engine, "volume", Some(volume));
        }
        if let Some(volume) = save {
            if let Some(store) = self.main.app_handle().try_state::<settings::Store>() {
                let settings = settings::Settings { volume, ..store.get() };
                if let Err(e) = store.set(settings) {
                    warn!("Couldn't save the volume: {e}");
                }
            }
        }
    }

    /// Audio only: no video is ever shown, so none should be fetched or
    /// decoded in the hidden engine. Three of YouTube Music's own settings,
    /// put back whenever a snapshot shows otherwise:
    ///
    /// - its store's audio-only flag (`SET_AUDIO_ONLY`): new songs are asked
    ///   for with `audio_only=1`, as YouTube Music does for plain songs;
    /// - Song mode (`SET_PLAYBACK_CONTENT_MODE` → `ATV_PREFERRED`): playing a
    ///   music video switches it to Video, which this undoes when the video
    ///   has a song version (otherwise it would only stall playback);
    /// - the lowest quality ("tiny") for a video that plays anyway (one with
    ///   no song version). Not during ads: those are left as YouTube sends them.
    fn keep_audio_only(&self, state: &PlayerState) {
        self.ad.store(state.ad, Ordering::SeqCst);
        if !state.available {
            return;
        }
        const STORE: &str = "const store = document.querySelector('ytmusic-player-queue')?.queue?.store;";
        let mut fixes: Vec<(&'static str, String)> = Vec::new();
        if !state.audio_only {
            fixes.push(("audio-only", format!("{STORE} store?.dispatch({{ type: 'SET_AUDIO_ONLY', payload: true }});")));
        }
        // Only where there's a song version: for a video-only upload (most
        // music videos from channels) the switch finds nothing to play and
        // stalls the start of the song for seconds.
        if state.content_mode == "OMV_PREFERRED" && state.has_song_version {
            fixes.push((
                "song mode",
                format!("{STORE} store?.dispatch({{ type: 'SET_PLAYBACK_CONTENT_MODE', payload: 'ATV_PREFERRED' }});"),
            ));
        }
        const VIDEO_QUALITIES: [&str; 8] = ["small", "medium", "large", "hd720", "hd1080", "hd1440", "hd2160", "highres"];
        if !state.ad && VIDEO_QUALITIES.contains(&state.quality.as_str()) {
            fixes.push((
                "lowest quality",
                "p?.setPlaybackQualityRange?.('tiny', 'tiny'); p?.setPlaybackQuality?.('tiny');".to_string(),
            ));
        }
        if fixes.is_empty() {
            return;
        }
        let mut sent = self.audio_fixes.lock().unwrap();
        for (name, js) in fixes {
            if sent.get(name).is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
                continue;
            }
            sent.insert(name, Instant::now());
            debug!(
                "Audio only: setting {name} (audio-only {}, mode {:?}, quality {:?})",
                state.audio_only, state.content_mode, state.quality
            );
            player::command(&self.engine, &js);
        }
    }

    /// Something just happened (a click, a new song): poll faster for a moment.
    pub fn hurry(&self) {
        *self.fast_until.lock().unwrap() = Instant::now() + FAST_FOR;
    }

    /// Next or previous was pressed: the song it lands on should play.
    pub fn skipped(&self) {
        self.resume.lock().unwrap().skipped = Some(Instant::now());
    }

    /// A song reached by next/previous (or by the queue moving on) while
    /// music was playing sometimes stays paused at 0:00 in the engine, most
    /// often right after a start, when the first song had only just begun
    /// loading. If it's still paused after a moment, press play once.
    fn keep_playing(&self, state: &PlayerState) {
        if state.id.is_empty() || state.ad {
            return;
        }
        let now = Instant::now();
        let mut r = self.resume.lock().unwrap();
        if state.id != r.song {
            self.hurry();
            let skipped = r.skipped.is_some_and(|t| now.duration_since(t) < Resume::SKIP_WINDOW);
            let was_playing = r.status == "Playing";
            r.waiting = (!r.song.is_empty() && (skipped || was_playing)).then_some(now);
            r.song = state.id.clone();
            r.skipped = None;
        }
        r.status = state.status.clone();
        let Some(since) = r.waiting else { return };
        if state.status == "Playing" {
            r.waiting = None;
        } else if now.duration_since(since) >= Resume::GRACE {
            r.waiting = None;
            if state.position < 1.0 && state.available {
                crate::note!("Autoplay: {} stayed paused after the song before it; pressing play", crate::log::private("song", &state.id));
                player::command(&self.engine, player::PLAY_JS);
            }
        }
    }

    /// The engine was asked to play something (commands::play).
    pub fn asked_to_play(&self, what: String) {
        self.asked.lock().unwrap().play(what);
    }

    /// YouTube Music doesn't say when it can't play what it was asked for:
    /// nothing happens. The log says so instead.
    fn check_play(&self, state: &PlayerState) {
        if let Some(what) = self.asked.lock().unwrap().check(state) {
            let songs = self.queue.lock().unwrap().queue.items.len();
            crate::warn!("Play: nothing started after {} s ({what}); {songs} songs in the queue", Asked::GIVE_UP.as_secs());
        }
    }

    /// The player bar's ✕: hide the current song until another plays.
    pub fn dismiss(&self) {
        self.asked.lock().unwrap().waiting = None;
        crate::note!("Player closed: hiding the current song until another plays");
        *self.dismissed.lock().unwrap() = Some(Dismissed { id: None, at: Instant::now() });
    }

    /// Whether `state` is the dismissed song, still sitting in the engine.
    /// Playing it again (after a moment, so the pause has landed) or any
    /// other song ends the hiding.
    fn hide_dismissed(&self, state: &PlayerState) -> bool {
        let mut slot = self.dismissed.lock().unwrap();
        let Some(d) = slot.as_mut() else { return false };
        let id = d.id.get_or_insert_with(|| state.id.clone());
        let settled = d.at.elapsed() > Duration::from_secs(2);
        if state.id != *id || (settled && state.status == "Playing") {
            debug!("Player: showing songs again ({})", if state.id != *id { "another song" } else { "playing again" });
            *slot = None;
            return false;
        }
        true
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
        crate::note!("Engine status: {status} ({reason})");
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
        for note in std::mem::take(&mut state.volume_log) {
            debug!("Volume trace: {note}");
            #[cfg(target_os = "linux")]
            if note.contains("by no script") {
                crate::diag::audio_streams("volume changed from outside");
            }
        }
        for (id, kind, text) in std::mem::take(&mut state.plugin_log) {
            plugins::log_note(&id, &kind, &text);
        }
        self.trace_ad(&mut state);
        if on_player {
            // The page answered: it's usable even if its load event is late.
            self.set_status("ready", "page answered the poll");
            // Early in a page load ytcfg is still empty and LOGGED_IN reads
            // as false; only a filled-in ytcfg counts.
            if state.sign_in_known {
                self.set_signed_in(state.signed_in, "engine page");
            }
            self.queue_changed(&state.queue_key);
            self.keep_volume(&state);
            self.keep_audio_only(&state);
            self.keep_playing(&state);
            self.check_play(&state);
            state.links.retain(|l| crate::music::valid_id(&l.browse_id));
        }
        if self.hide_dismissed(&state) {
            // Nothing playing, as far as anything outside the engine knows.
            // Settings that aren't about the song stay.
            state = PlayerState {
                volume: state.volume,
                repeat: state.repeat,
                shuffle: state.shuffle,
                discord_enabled: state.discord_enabled,
                signed_in: state.signed_in,
                sign_in_known: state.sign_in_known,
                queue_key: state.queue_key,
                ..PlayerState::default()
            };
        }
        state.signed_in = self.status.lock().unwrap().signed_in == Some(true);
        state.account = self.account(state.signed_in);
        self.trace(&state);
        self.to_tray(&state);
        let _ = self.main.app_handle().emit_to("main", "player-state", &state);
        #[cfg(target_os = "linux")]
        self.mpris.update(state.clone());
        #[cfg(windows)]
        self.smtc.update(state.clone());
        self.lyrics.update(state.clone());
        self.discord.update(state);
    }

    /// Presses YouTube's own Skip button with a real click (click.rs), if it's
    /// showing one: the page is asked where it is at that moment.
    pub fn skip_ad(self: &Arc<Self>) {
        if !self.engine.url().map(|u| player::is_player_page(&u)).unwrap_or(false) {
            return;
        }
        crate::note!("Ad: Skip ad pressed");
        self.hurry();
        let hub = Arc::clone(self);
        let sent = self.engine.eval_with_callback("globalThis.__ytmdSkipAd?.target()", move |json| {
            let target = serde_json::from_str(&json)
                .unwrap_or_else(|_| SkipTarget { problem: "the page didn't answer".into(), ..SkipTarget::default() });
            if !target.problem.is_empty() {
                warn!("Ad: not clicking: {}", target.problem);
                return;
            }
            crate::note!("Ad: clicking {} at {:.0},{:.0}", target.button, target.x, target.y);
            hub.ad_seen.lock().unwrap().pressed = Some(Instant::now());
            crate::click::send(&hub.engine, target.x, target.y);
        });
        if let Err(e) = sent {
            warn!("Ad: couldn't ask the page for its skip button: {e}");
        }
    }

    /// Follows ads, and logs them: when one starts and ends, YouTube's skip button coming and
    /// going, and whether pressing it worked.
    fn trace_ad(&self, state: &mut PlayerState) {
        let mut seen = self.ad_seen.lock().unwrap();
        if state.ad && seen.started.is_none() {
            crate::note!("Ad: started, {} long", clock(state.duration));
            seen.started = Some(Instant::now());
        }
        for note in std::mem::take(&mut state.ad_log) {
            crate::note!("Ad: {note}");
        }
        if state.ad && state.ad_skip != seen.skip {
            let what = if state.ad_skip { "offers its skip button" } else { "took its skip button away" };
            crate::note!("Ad: YouTube {what} at {}", clock(state.position));
        }
        seen.skip = state.ad && state.ad_skip;
        if let Some(pressed) = seen.pressed {
            let after = pressed.elapsed().as_millis();
            if !state.ad {
                crate::note!("Ad: went away {after} ms after the click");
                seen.pressed = None;
            } else if !state.ad_skip {
                crate::note!("Ad: the skip button went away {after} ms after the click, but an ad is still showing (maybe the next one)");
                seen.pressed = None;
            } else if after > 2000 {
                warn!("Ad: still playing 2 s after the click, so the click didn't work");
                seen.pressed = None;
            }
        }
        if !state.ad {
            if let Some(started) = seen.started.take() {
                crate::note!("Ad: over after {:.1} s", started.elapsed().as_secs_f64());
            }
        }
    }

    /// Logs the track and play state when they change (every build: the
    /// release log has them), and the engine's URL (debug builds).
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
                // The release log says which song it is by number only.
                let song = crate::log::private("song", &state.id);
                let what = if crate::log::DEBUG_BUILD {
                    format!(" \"{}\" by {}, album \"{}\"", state.title, state.artist, state.album)
                } else {
                    String::new()
                };
                crate::note!("Track: {song}{what} ({})", clock(state.duration));
            }
            seen.track = state.id.clone();
        }
        if seen.status != state.status {
            crate::note!("Player: {} at {}, volume {:.0}%", state.status, clock(state.position), state.volume * 100.0);
            #[cfg(target_os = "linux")]
            crate::diag::audio_streams("play state changed");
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
        crate::note!("Signed in: {signed_in} (from {source})");
        if previous.is_some() {
            self.api.invalidate("sign-in changed");
            self.forget_account();
        }
        let _ = self.main.app_handle().emit_to("main", "engine-status", status);
        if signed_in {
            self.account(true);
        }
    }

    fn forget_account(&self) {
        let mut lookup = self.account.lock().unwrap();
        self.account_turn.fetch_add(1, Ordering::SeqCst);
        *lookup = AccountLookup::None;
    }

    /// Switches to another account of the same sign-in (a brand account, or
    /// back to the main one). Only one from the list the UI was given.
    pub async fn switch_account(&self, authuser: &str, page_id: &str) -> Result<(), String> {
        let listed = match &*self.account.lock().unwrap() {
            AccountLookup::Done(account) => {
                account.others.iter().any(|i| i.authuser == authuser && i.page_id == page_id)
            }
            _ => false,
        };
        if !listed {
            return Err("That account isn't available any more".into());
        }
        if self.switching.swap(true, Ordering::SeqCst) {
            return Err("Already switching accounts".into());
        }
        let result = self.switch_to(authuser, page_id).await;
        self.switching.store(false, Ordering::SeqCst);
        result
    }

    /// The engine opens YouTube's switch link, which changes the cookies and
    /// ends on Home. "Signed in" stays true all along, so set_signed_in
    /// doesn't notice: everything about the last account is dropped here.
    async fn switch_to(&self, authuser: &str, page_id: &str) -> Result<(), String> {
        crate::note!("Switching accounts (to a brand account: {})", !page_id.is_empty());
        let before = self.home_loads.load(Ordering::SeqCst);
        let started = Instant::now();
        self.engine.navigate(crate::account::switch_url(authuser, page_id)).map_err(|e| e.to_string())?;
        while self.home_loads.load(Ordering::SeqCst) == before {
            if started.elapsed() > SWITCH_TIMEOUT {
                let at = self.engine.url().map(|url| crate::log::address(&url)).unwrap_or_default();
                warn!("Switching accounts: the engine didn't get back to Home, it's at {at}");
                let _ = self.engine.navigate(Url::parse(player::HOME).expect("valid URL"));
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // YouTube's page says which account the cookies are for now.
        let now = self.api.refresh().await;
        self.forget_account();
        self.account(true);
        let _ = self.main.app_handle().emit_to("main", "account-changed", ());
        let (_, used) = now?;
        if used != page_id {
            warn!("Switching accounts: YouTube still uses another account");
            return Err("YouTube Music didn't switch accounts".into());
        }
        crate::note!("Switched accounts in {} ms", started.elapsed().as_millis());
        Ok(())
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
        let app = self.main.app_handle().clone();
        let slot = self.account.clone();
        let turn = self.account_turn.clone();
        let asked = turn.load(Ordering::SeqCst);
        tauri::async_runtime::spawn(async move {
            let result = api
                .call("account/account_menu", serde_json::json!({}))
                .await
                .and_then(|data| crate::music::account(&data));
            {
                let mut lookup = slot.lock().unwrap();
                // Signed out or switched meanwhile: this answer is stale.
                if turn.load(Ordering::SeqCst) != asked {
                    return;
                }
                *lookup = match result {
                    Ok(mut account) => {
                        info!("Account loaded: {} {}", account.name, account.handle);
                        // The release log says it worked, never who it is.
                        if !crate::log::DEBUG_BUILD {
                            crate::note!("Account loaded");
                        }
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
            }
            // Then the accounts to switch to, so the photo doesn't wait for them.
            let others = match other_accounts(&app, &api).await {
                Ok(others) => others,
                Err(error) => {
                    crate::warn!("Couldn't load the accounts to switch to: {error}");
                    return;
                }
            };
            crate::note!("Accounts to switch to: {}", others.len());
            let mut lookup = slot.lock().unwrap();
            if turn.load(Ordering::SeqCst) != asked {
                return;
            }
            if let AccountLookup::Done(account) = &mut *lookup {
                account.others = others;
            }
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
        self.to_tray(&PlayerState::default());
        let _ = self.main.app_handle().emit_to("main", "player-state", PlayerState::default());
        *self.queue.lock().unwrap() = QueueState::default();
        let _ = self.main.app_handle().emit_to("main", "queue", crate::music::Queue::default());
        #[cfg(target_os = "linux")]
        self.mpris.update(PlayerState::default());
        #[cfg(windows)]
        self.smtc.update(PlayerState::default());
        self.lyrics.reset();
        self.discord.clear();
    }

    fn to_tray(&self, state: &PlayerState) {
        if let Some(tray) = self.main.app_handle().try_state::<crate::tray::Tray>() {
            tray.playing(state);
        }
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

/// How long YouTube gets to switch accounts.
const SWITCH_TIMEOUT: Duration = Duration::from_secs(20);

/// The accounts of this sign-in besides the one in use.
async fn other_accounts(app: &AppHandle, api: &Api) -> Result<Vec<player::Identity>, String> {
    let data = api.account_switcher().await?;
    // Debug builds only, like the other replies.
    crate::diag::save_reply(app, "account-switcher", &data);
    let list = crate::music::identities(&data);
    if list.is_empty() {
        return Err("no accounts in the reply".into());
    }
    let (authuser, page_id) = api.identity().await?;
    Ok(crate::music::other_identities(list, &authuser, &page_id))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_is_put_back_when_the_engine_changes_it() {
        let mut v = Volume::new(0.02);
        // A new song at YouTube Music's 100%: the chosen 2% goes back.
        assert_eq!(v.check(1.0), (Some(0.02), None));
        // Not again straight away while it lands.
        assert_eq!(v.check(1.0), (None, None));
        // Later in the song YouTube's player sets 5%: put back too, and
        // never taken as the new choice.
        v.last_applied = None;
        assert_eq!(v.check(0.05), (Some(0.02), None));
        assert_eq!(v.wanted, 0.02);
        assert!(v.unsaved.is_none());
        // Its lower volume for a loud song.
        v.last_applied = None;
        assert_eq!(v.check(0.0138).0, Some(0.02));
    }

    #[test]
    fn a_volume_rounded_by_the_system_is_left_alone() {
        // As the engine reported 5% and 1%.
        assert_eq!(Volume::new(0.05).check(0.05000205710530281).0, None);
        assert_eq!(Volume::new(0.01).check(0.009999356232583523).0, None);
        assert_eq!(Volume::new(0.0).check(0.0).0, None);
    }

    #[test]
    fn a_slider_change_is_not_undone_by_an_old_snapshot() {
        let mut v = Volume::new(0.3);
        v.chosen(0.8);
        // The engine still shows the old value: left alone.
        assert_eq!(v.check(0.3).0, None);
        assert_eq!(v.wanted, 0.8);
    }
}
