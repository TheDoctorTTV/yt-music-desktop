//! The window, the scripts injected into YouTube Music, and the 500 ms poll
//! that feeds MPRIS, lyrics and Discord.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};

use crate::discord::Discord;
use crate::lyrics::Lyrics;
use crate::player::{self, PlayerState};
use crate::{debug, desktop};

const PLAYER_JS: &str = include_str!("../js/player.js");
const LYRICS_JS: &str = include_str!("../js/lyrics.js");
const DISCORD_SETTINGS_JS: &str = include_str!("../js/discord-settings.js");
const SHORTCUTS_JS: &str = include_str!("../js/shortcuts.js");
const POLL: Duration = Duration::from_millis(500);

#[cfg(target_os = "linux")]
const GPU_PAGE: &str = "webkit://gpu";
#[cfg(not(target_os = "linux"))]
const GPU_PAGE: &str = "edge://gpu";

struct Args {
    debug: bool,
    menubar: bool,
    test_page: Option<PathBuf>,
}

fn parse_args() -> Args {
    let args: Vec<String> = std::env::args().collect();
    Args {
        debug: args.iter().any(|a| a == "--debug") || std::env::var_os("YTMD_LYRICS_DEBUG").is_some(),
        menubar: args.iter().any(|a| a == "--menubar" || a == "-menubar"),
        // Local fixture for tests/integration.py.
        test_page: (args.len() == 3 && args[1] == "--test-page")
            .then(|| std::fs::canonicalize(&args[2]).ok())
            .flatten(),
    }
}

pub fn run() {
    let args = parse_args();
    crate::log::set_debug(args.debug);
    debug!("YouTube Music Desktop {} debug logging enabled", env!("CARGO_PKG_VERSION"));

    tauri::Builder::default()
        // One running copy: opening the app again shows this window instead.
        // Must be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| desktop::show(app)))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            build_window(app.handle(), &args)?;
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

/// Runs `script` once the page's DOM exists. Tauri injects scripts before
/// the page loads; the scripts expect a document body.
fn when_ready(script: &str) -> String {
    format!(
        "(() => {{ const run = () => {{\n{script}\n}};\n\
         if (document.readyState === 'loading') \
         document.addEventListener('DOMContentLoaded', run, {{ once: true }}); \
         else run(); }})();"
    )
}

fn build_window(app: &AppHandle, args: &Args) -> tauri::Result<()> {
    let home = Url::parse(player::HOME).expect("valid home URL");
    let start = match &args.test_page {
        Some(path) => Url::from_file_path(path).unwrap_or(home),
        None => home,
    };
    let handle = app.clone();
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(start))
        .title("YouTube Music Desktop")
        .inner_size(1200.0, 800.0)
        // With the menu bar on, its accelerators handle F5, Alt+Left and Ctrl+Q.
        .initialization_script(format!(
            "window.__ytmdNativeShortcuts = {};\n{SHORTCUTS_JS}",
            args.menubar
        ))
        .initialization_script(when_ready(&format!(
            "window.__ytmdLyricsDebug = {};\n{LYRICS_JS}",
            args.debug
        )))
        .initialization_script(when_ready(DISCORD_SETTINGS_JS))
        .on_new_window(move |url, _features| {
            open_popup(&handle, url);
            NewWindowResponse::Deny
        })
        .on_page_load(|window, payload| match payload.event() {
            PageLoadEvent::Started => {
                if let Some(hub) = window.try_state::<Arc<Hub>>() {
                    hub.reset();
                }
            }
            PageLoadEvent::Finished => {
                debug!("Page load finished: {}", payload.url().host_str().unwrap_or("(local)"));
            }
        });
    if args.menubar {
        builder = builder.menu(build_menu(app)?).on_menu_event(|window, event| {
            let Some(webview) = window.get_webview_window("main") else { return };
            match event.id().0.as_str() {
                "home" => {
                    let _ = webview.navigate(Url::parse(player::HOME).expect("valid home URL"));
                }
                "back" => {
                    let _ = webview.eval("history.back()");
                }
                "reload" => {
                    let _ = webview.reload();
                }
                "gpu" => {
                    if let Ok(url) = Url::parse(GPU_PAGE) {
                        let _ = webview.navigate(url);
                    }
                }
                "quit" => {
                    let _ = webview.close();
                }
                _ => {}
            }
        });
    }
    let window = builder.build()?;
    let cache = app.path().app_cache_dir()?;
    let hub = Arc::new(Hub::new(window.clone(), cache));
    app.manage(hub.clone());
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(POLL);
        loop {
            tick.tick().await;
            hub.poll(&window);
        }
    });
    Ok(())
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let home = MenuItemBuilder::with_id("home", "Home").build(app)?;
    let back = MenuItemBuilder::with_id("back", "Back").accelerator("Alt+Left").build(app)?;
    let reload = MenuItemBuilder::with_id("reload", "Reload").accelerator("F5").build(app)?;
    let gpu = MenuItemBuilder::with_id("gpu", "Graphics diagnostics").build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "Quit").accelerator("CmdOrCtrl+Q").build(app)?;
    let submenu = SubmenuBuilder::new(app, "App")
        .items(&[&home, &back, &reload, &gpu])
        .separator()
        .item(&quit)
        .build()?;
    MenuBuilder::new(app).item(&submenu).build()
}

/// Google sign-in and YouTube Music popups open in the main window; other
/// web links open in the user's browser.
fn open_popup(app: &AppHandle, url: Url) {
    let host = url.host_str().unwrap_or("");
    if url.scheme() == "https" && (host == "accounts.google.com" || host == "music.youtube.com") {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.navigate(url);
        }
    } else if url.scheme() == "https" || url.scheme() == "http" {
        desktop::open_url(app, url.as_str());
    }
}

/// Fans each page snapshot out to MPRIS, lyrics and Discord.
pub struct Hub {
    /// Bumped on every page load, so a poll answer from the old page is dropped.
    navigation: AtomicU64,
    /// When the last poll was sent and not yet answered.
    pending: Mutex<Option<Instant>>,
    #[cfg(target_os = "linux")]
    mpris: crate::mpris::Mpris,
    lyrics: Lyrics,
    discord: Discord,
}

impl Hub {
    fn new(window: WebviewWindow, cache: PathBuf) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = &cache;
        Self {
            navigation: AtomicU64::new(0),
            pending: Mutex::new(None),
            #[cfg(target_os = "linux")]
            mpris: crate::mpris::Mpris::start(window.clone(), cache.join("artwork")),
            lyrics: Lyrics::start(window),
            discord: Discord::start(),
        }
    }

    fn poll(self: &Arc<Self>, window: &WebviewWindow) {
        {
            let mut pending = self.pending.lock().unwrap();
            // An answer can be lost if the page navigates; give up after 5 s.
            if pending.is_some_and(|sent| sent.elapsed() < Duration::from_secs(5)) {
                return;
            }
            *pending = Some(Instant::now());
        }
        let navigation = self.navigation.load(Ordering::SeqCst);
        let hub = Arc::clone(self);
        let page = window.clone();
        let sent = window.eval_with_callback(PLAYER_JS, move |json| {
            *hub.pending.lock().unwrap() = None;
            if navigation != hub.navigation.load(Ordering::SeqCst) {
                return;
            }
            let mut state: PlayerState = serde_json::from_str(&json).unwrap_or_default();
            if state.quit {
                let _ = page.close();
                return;
            }
            if !page.url().map(|u| player::is_player_page(&u)).unwrap_or(false) {
                state = PlayerState::default();
            }
            hub.update(state);
        });
        if sent.is_err() {
            *self.pending.lock().unwrap() = None;
        }
    }

    fn update(&self, state: PlayerState) {
        #[cfg(target_os = "linux")]
        self.mpris.update(state.clone());
        self.lyrics.update(state.clone());
        self.discord.update(state);
    }

    fn reset(&self) {
        self.navigation.fetch_add(1, Ordering::SeqCst);
        *self.pending.lock().unwrap() = None;
        #[cfg(target_os = "linux")]
        self.mpris.update(PlayerState::default());
        self.lyrics.reset();
        self.discord.clear();
    }

    fn shutdown(&self) {
        self.discord.shutdown();
    }
}
