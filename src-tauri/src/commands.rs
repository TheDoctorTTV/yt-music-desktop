//! Tauri commands the custom UI calls with `invoke(...)`. Only the main
//! window's local UI can call them (capabilities/default.json); the YouTube
//! pages in the engine and sign-in windows can't.

use std::sync::Arc;

use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, State, Url};

use crate::api::Api;
use crate::app::{EngineStatus, Hub, Ready};
use crate::music::{self, Browse, More, Page, Play, SearchResults, Suggestions};
use crate::plugins::{PluginList, Plugins};
use crate::settings::{Settings, Store};
use crate::yt_settings::{self, Setting};
use crate::{account, desktop, log, player};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    /// Debug build: show the Debug page.
    debug: bool,
    os: &'static str,
    /// How this copy was installed, for About's Platform line: "package"
    /// (Linux), "portable" (Windows exe) or "debug".
    install: &'static str,
}

/// Answers once setup() is done. The UI calls this before anything else: the
/// other commands fail until their state is registered.
#[tauri::command]
pub async fn wait_ready(ready: State<'_, Ready>) -> Result<(), String> {
    ready.wait().await;
    Ok(())
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        debug: log::DEBUG_BUILD,
        os: std::env::consts::OS,
        install: if log::DEBUG_BUILD {
            "debug"
        } else if cfg!(windows) {
            "portable"
        } else {
            "package"
        },
    }
}

#[tauri::command]
pub fn engine_status(hub: State<'_, Arc<Hub>>) -> EngineStatus {
    hub.status()
}

/// play, pause, toggle, next, previous, seek (seconds), volume (0..1), and
/// skip_ad: presses YouTube's own Skip button, when it shows one.
#[tauri::command]
pub fn player_command(hub: State<'_, Arc<Hub>>, action: String, value: Option<f64>) -> Result<(), String> {
    if action == "skip_ad" {
        hub.skip_ad();
        return Ok(());
    }
    // Otherwise ads are played: no seeking or skipping while one plays.
    if hub.ad.load(std::sync::atomic::Ordering::SeqCst) && matches!(action.as_str(), "seek" | "next" | "previous") {
        return Err("Not during an ad".into());
    }
    player::action(&hub.engine, &action, value)?;
    hub.hurry();
    if action == "dismiss" {
        hub.dismiss();
    }
    if action == "next" || action == "previous" {
        hub.skipped();
    }
    if action == "volume" {
        if let Some(volume) = value {
            hub.set_volume(volume);
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ music (api.rs, music.rs)

/// A browse page: Home (FEmusic_home), Explore (FEmusic_explore), a
/// category, an album, a playlist or an artist.
#[tauri::command]
pub async fn browse(
    app: AppHandle,
    api: State<'_, Arc<Api>>,
    browse_id: String,
    params: Option<String>,
) -> Result<Page, String> {
    let target = Browse { kind: music::kind_of_id(&browse_id).into(), browse_id, params };
    if !target.is_valid() {
        return Err("Not a YouTube Music page".into());
    }
    let mut body = json!({ "browseId": target.browse_id });
    if let Some(params) = &target.params {
        body["params"] = params.clone().into();
    }
    let data = api.call("browse", body).await?;
    crate::diag::save_reply(&app, &format!("browse-{}", target.browse_id), &data);
    let parsing = std::time::Instant::now();
    let page = music::page(&data, &target.browse_id);
    crate::debug!(
        "Parsed {} ({}): {} shelves, {} chips, header {}, more {}, in {} µs",
        target.browse_id,
        target.kind,
        page.shelves.len(),
        page.chips.len(),
        page.header.is_some(),
        page.continuation.is_some(),
        parsing.elapsed().as_micros()
    );
    Ok(page)
}

/// The next part of a page (more Home shelves) or of a long track list.
#[tauri::command]
pub async fn browse_more(app: AppHandle, api: State<'_, Arc<Api>>, continuation: String) -> Result<More, String> {
    if !music::valid_id(&continuation) {
        return Err("Not a continuation token".into());
    }
    let data = api.call("browse", json!({ "continuation": continuation })).await?;
    crate::diag::save_reply(&app, "browse-continuation", &data);
    let more = music::more(&data);
    crate::debug!(
        "Parsed continuation: {} shelves, {} items, more {}",
        more.shelves.len(),
        more.items.len(),
        more.continuation.is_some()
    );
    Ok(more)
}

/// Search, as the box in the header does. `params` is a filter chip's
/// (Songs, Albums…); None searches everything.
#[tauri::command]
pub async fn search(
    app: AppHandle,
    api: State<'_, Arc<Api>>,
    query: String,
    params: Option<String>,
) -> Result<SearchResults, String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > music::MAX_QUERY {
        return Err("Type something to search for".into());
    }
    let mut body = json!({ "query": query });
    if let Some(params) = params {
        if !music::valid_id(&params) {
            return Err("Not a search filter".into());
        }
        body["params"] = params.into();
    }
    let data = api.call("search", body).await?;
    crate::diag::save_reply(&app, "search", &data);
    let results = music::search(&data);
    crate::debug!(
        "Parsed search: {} filters, top result {}, {} shelves ({} items), more {}",
        results.filters.len(),
        results.top.is_some(),
        results.shelves.len(),
        results.shelves.iter().map(|s| s.items.len()).sum::<usize>(),
        results.continuation.is_some()
    );
    Ok(results)
}

/// More results of a filtered search (search continuations go to `search`,
/// not `browse`).
#[tauri::command]
pub async fn search_more(app: AppHandle, api: State<'_, Arc<Api>>, continuation: String) -> Result<More, String> {
    if !music::valid_id(&continuation) {
        return Err("Not a continuation token".into());
    }
    let data = api.call("search", json!({ "continuation": continuation })).await?;
    crate::diag::save_reply(&app, "search-continuation", &data);
    Ok(music::more(&data))
}

/// Suggestions while typing in the search box.
#[tauri::command]
pub async fn search_suggestions(api: State<'_, Arc<Api>>, input: String) -> Result<Suggestions, String> {
    if input.trim().is_empty() || input.chars().count() > music::MAX_QUERY {
        return Ok(Suggestions::default());
    }
    let data = api.call("music/get_search_suggestions", json!({ "input": input })).await?;
    Ok(music::suggestions(&data))
}

/// The Lyrics tab opened (true) or closed: lookups only run while it's
/// open. Returns what it shows now; changes come as "lyrics" events.
#[tauri::command]
pub fn lyrics_panel(hub: State<'_, Arc<Hub>>, open: bool) -> crate::lyrics::LyricsView {
    hub.lyrics.set_open(open);
    hub.lyrics.current()
}

/// The Comments tab for a song: the first page, with the count and the
/// Top/Newest choice. The song's `next` reply names the token that loads it.
#[tauri::command]
pub async fn comments(app: AppHandle, api: State<'_, Arc<Api>>, video_id: String) -> Result<music::Comments, String> {
    if !music::valid_id(&video_id) {
        return Err("Not a video ID".into());
    }
    let next = api.call("next", json!({ "videoId": video_id })).await?;
    let Some(token) = music::watch_tabs(&next).comments else {
        crate::debug!("Comments: no Comments tab for {video_id}");
        return Ok(music::Comments::default());
    };
    let data = api.call("next", json!({ "continuation": token })).await?;
    crate::diag::save_reply(&app, "comments", &data);
    let page = music::comments(&data);
    crate::debug!(
        "Parsed comments for {video_id}: {} comments, count \"{}\", {} sorts, more {}",
        page.comments.len(),
        page.count,
        page.sorts.len(),
        page.continuation.is_some()
    );
    Ok(page)
}

/// More comments, another sort (Top/Newest) or a comment's replies: all
/// are tokens from an earlier comments reply.
#[tauri::command]
pub async fn comments_more(app: AppHandle, api: State<'_, Arc<Api>>, continuation: String) -> Result<music::Comments, String> {
    if !music::valid_id(&continuation) {
        return Err("Not a continuation token".into());
    }
    let data = api.call("next", json!({ "continuation": continuation })).await?;
    crate::diag::save_reply(&app, "comments-continuation", &data);
    Ok(music::comments(&data))
}

/// A right-click menu entry that YouTube Music's app does (play next, add
/// to queue, not interested, remove from history, pin, save, like,
/// subscribe). Only one of music::SERVICE_ENDPOINTS, with an object inside,
/// is accepted: the page can't send anything else into the engine.
#[tauri::command]
pub fn menu_action(hub: State<'_, Arc<Hub>>, endpoint: serde_json::Value) -> Result<(), String> {
    let only = endpoint.as_object().filter(|o| o.len() == 1).ok_or("Not a menu action")?;
    let (key, inner) = only.iter().next().ok_or("Not a menu action")?;
    if !music::SERVICE_ENDPOINTS.contains(&key.as_str()) || !inner.is_object() {
        return Err("Not a menu action".into());
    }
    player::service(&hub.engine, &endpoint);
    Ok(())
}

/// The engine's queue, for the Now playing view's Up next tab. Changes
/// arrive as the "queue" event.
#[tauri::command]
pub fn get_queue(hub: State<'_, Arc<Hub>>) -> music::Queue {
    hub.queue()
}

/// Play a song, an album or a playlist in the engine's player.
#[tauri::command]
pub fn play(hub: State<'_, Arc<Hub>>, what: Play) -> Result<(), String> {
    hub.hurry();
    crate::api::play(&hub.engine, &what)?;
    hub.asked_to_play(what.describe());
    Ok(())
}

#[tauri::command]
pub fn get_settings(store: State<'_, Store>) -> Settings {
    store.get()
}

#[tauri::command]
pub fn set_settings(app: AppHandle, store: State<'_, Store>, hub: State<'_, Arc<Hub>>, settings: Settings) -> Result<Settings, String> {
    // The volume is the player's (Hub::keep_volume saves it); the UI's copy
    // may be old. Plugins and the Debug page have their own commands.
    let current = store.get();
    let settings = Settings { volume: current.volume, plugins: current.plugins, page_scripts: current.page_scripts, debug_page: current.debug_page, ..settings };
    let before = store.get().save_log;
    let saved = store.set(settings)?;
    hub.set_discord(saved.discord);
    // Only debug builds have the switch (and ever write a file).
    if crate::log::DEBUG_BUILD && saved.save_log != before {
        crate::app::set_log_file(&app, saved.save_log);
    }
    Ok(saved)
}

/// What Settings → General's startup and tray switches need to know.
#[derive(Serialize)]
pub struct Startup {
    /// There's a tray icon to hide the window to.
    tray: bool,
    /// The app starts with the system (autostart.rs).
    autostart: bool,
}

#[tauri::command]
pub fn startup(app: AppHandle) -> Startup {
    Startup { tray: crate::tray::available(&app), autostart: crate::autostart::is_on(&app) }
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, on: bool) -> Result<Startup, String> {
    crate::autostart::set(&app, on)?;
    Ok(startup(app))
}

/// YouTube Music's own settings, as the signed-in account has them now.
#[tauri::command]
pub async fn yt_settings(app: AppHandle, hub: State<'_, Arc<Hub>>, api: State<'_, Arc<Api>>) -> Result<Vec<Setting>, String> {
    signed_in(&hub)?;
    yt_settings::load(&app, &api).await
}

/// Changes one of them on the account, to one of the values it came with;
/// answers with all of them as they are then. The UI has asked first where
/// YouTube does.
#[tauri::command]
pub async fn set_yt_setting(
    app: AppHandle,
    hub: State<'_, Arc<Hub>>,
    api: State<'_, Arc<Api>>,
    id: String,
    value: String,
) -> Result<Vec<Setting>, String> {
    signed_in(&hub)?;
    yt_settings::save(&app, &api, &id, &value).await
}

fn signed_in(hub: &Hub) -> Result<(), String> {
    (hub.status().signed_in == Some(true)).then_some(()).ok_or_else(|| "Not signed in".into())
}

/// The plugins folder as it is now, with the CSS of those in use. Async, so
/// reading it doesn't hold up the window.
#[tauri::command]
pub async fn list_plugins(store: State<'_, Store>, plugins: State<'_, Plugins>) -> Result<PluginList, String> {
    Ok(plugins.list(&store))
}

/// Switches a plugin on or off; answers with the new list. One with a page
/// script also needs `allow_script`: the user said yes to the warning.
#[tauri::command]
pub async fn set_plugin(
    store: State<'_, Store>,
    plugins: State<'_, Plugins>,
    id: String,
    on: bool,
    allow_script: bool,
) -> Result<PluginList, String> {
    plugins.switch(&store, &id, on, allow_script)?;
    Ok(plugins.list(&store))
}

/// Opens the plugins folder in the file manager, creating it first.
#[tauri::command]
pub fn open_plugins(app: AppHandle, plugins: State<'_, Plugins>) -> Result<(), String> {
    std::fs::create_dir_all(plugins.dir()).map_err(|e| e.to_string())?;
    let url = Url::from_directory_path(plugins.dir()).map_err(|_| "Not a folder".to_string())?;
    desktop::open_url(&app, url.as_str());
    Ok(())
}

/// Opens Google's sign-in window. Async on purpose: a synchronous command
/// runs on the main thread, and creating a window there deadlocks WebView2
/// on Windows (the sign-in window stayed blank and the whole app stopped
/// responding: issue #6). An async command runs off it.
#[tauri::command]
pub async fn sign_in(app: AppHandle) -> Result<(), String> {
    account::open_sign_in(&app).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sign_out(app: AppHandle) -> Result<(), String> {
    account::sign_out(&app).map_err(|e| e.to_string())
}

/// Switches to another account of the sidebar's menu (the main one or a
/// brand account). Answers once YouTube has switched.
#[tauri::command]
pub async fn switch_account(hub: State<'_, Arc<Hub>>, authuser: String, page_id: String) -> Result<(), String> {
    hub.switch_account(&authuser, &page_id).await
}

/// Open a web link (About page, GitHub) in the user's browser.
#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    let parsed = Url::parse(&url).map_err(|e| e.to_string())?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return Err("Only web links can be opened".into());
    }
    desktop::open_url(&app, parsed.as_str());
    Ok(())
}

/// Linux: the repository the package manager updates the app from. Null on
/// Windows, where the update channel is a normal setting.
#[tauri::command]
pub fn update_channel() -> serde_json::Value {
    #[cfg(target_os = "linux")]
    {
        json!(crate::channel::get())
    }
    #[cfg(not(target_os = "linux"))]
    {
        serde_json::Value::Null
    }
}

/// Linux: switches that repository, after the system's password prompt.
/// False if the user closed the prompt.
#[tauri::command]
pub async fn set_update_channel(prerelease: bool) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(move || crate::channel::set(prerelease))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = prerelease;
        Err("Only for Linux".into())
    }
}

/// One update channel (releases or pre-releases) from GitHub, for About.
#[tauri::command]
pub async fn check_updates(app: AppHandle, prerelease: bool) -> Result<crate::updates::UpdateInfo, String> {
    crate::updates::check(&app, prerelease).await
}

/// Downloads and installs a version from the channel; the app restarts and
/// this doesn't return on success.
#[tauri::command]
pub async fn install_update(app: AppHandle, version: String, prerelease: bool) -> Result<String, String> {
    crate::updates::install(&app, &version, prerelease).await
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

// ------------------------------------------------------------------ debug builds

fn debug_only() -> Result<(), String> {
    if log::DEBUG_BUILD {
        Ok(())
    } else {
        Err("Only available in debug builds".into())
    }
}

/// Where the log is being saved, when the Debug page's switch is on.
#[tauri::command]
pub fn log_file() -> Option<String> {
    log::file().map(|p| p.display().to_string())
}

/// Opens `<cache folder>/logs/` in the file manager (the Debug page).
#[tauri::command]
pub fn open_logs(app: AppHandle) -> Result<(), String> {
    debug_only()?;
    use tauri::Manager;
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("logs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let url = Url::from_directory_path(&dir).map_err(|_| "Not a folder".to_string())?;
    desktop::open_url(&app, url.as_str());
    Ok(())
}

/// The last `limit` log lines, or every one that was kept.
#[tauri::command]
pub fn debug_logs(limit: Option<usize>) -> Vec<String> {
    log::lines(limit.unwrap_or(usize::MAX))
}

/// Turns the Debug page of a release build on or off.
#[tauri::command]
pub fn set_debug_page(app: AppHandle, store: State<'_, Store>, on: bool) -> Result<(), String> {
    store.set(Settings { debug_page: on, ..store.get() })?;
    crate::note!("Debug page turned {}", if on { "on" } else { "off" });
    log::set_page(on);
    if on {
        // The start of the run may be gone from the log by now.
        crate::diag::system(&app);
        crate::perf::start(app);
    }
    Ok(())
}

/// Asks where to save the log, and saves it there. False if the user closed
/// the dialog.
#[tauri::command]
pub async fn save_log() -> Result<bool, String> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("Save the log")
        .set_file_name(log::file_name())
        .add_filter("Log", &["log", "txt"]);
    let Some(file) = dialog.save_file().await else { return Ok(false) };
    std::fs::write(file.path(), log::text()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// A line from the UI (app.js `dlog`) for the log: page timing, errors.
/// Release builds keep only its warnings.
#[tauri::command]
pub fn debug_log(level: String, message: String) {
    // Release builds keep the UI's warnings (script errors, failed commands).
    if !log::DEBUG_BUILD && level != "WARN" {
        return;
    }
    let level = match level.as_str() {
        "WARN" => "WARN",
        "DEBUG" => "DEBUG",
        _ => "INFO",
    };
    let message: String = message.chars().filter(|c| !c.is_control() || *c == '\n').take(4000).collect();
    log::write(level, format!("UI: {message}"));
}

/// Show or reload the hidden engine window. Showing reuses the one engine
/// window (it's never destroyed, see app.rs); its close button hides it.
#[tauri::command]
pub fn debug_engine(hub: State<'_, Arc<Hub>>, action: String) -> Result<(), String> {
    debug_only()?;
    crate::info!("Debug: engine {action}");
    let result = match action.as_str() {
        "show" => {
            let _ = hub.engine.unminimize();
            hub.engine.show().and_then(|_| hub.engine.set_focus())
        }
        "reload" => hub.engine.navigate(Url::parse(player::HOME).expect("valid URL")),
        _ => return Err(format!("Unknown engine action: {action}")),
    };
    let status = hub.status();
    crate::info!(
        "Engine: {} at {}, visible {}, signed in {:?}",
        status.status,
        hub.engine.url().map(|u| u.to_string()).unwrap_or_default(),
        hub.engine.is_visible().unwrap_or(false),
        status.signed_in
    );
    result.map_err(|e| e.to_string())
}
