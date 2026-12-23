//! App updates from GitHub releases, as in the SmartHome app.
//!
//! Two channels (Settings → General): "release" lists only normal releases,
//! "prerelease" lists both kinds, as the Linux repositories do. The highest
//! version wins, so both channels get every new normal release. About checks
//! at startup and every 24 hours, and has one button: Check for updates or
//! Update. The release notes on About come from the same list.
//!
//! Installing is for Windows only: it downloads the exe from the release,
//! renames the running one to `<exe>.old`, puts the new one in its place, then
//! restarts. The `.old` file is deleted on the next launch. On Linux the
//! system's package manager updates the app; About only says there's a new
//! version.
//!
//! Nothing installs on its own: the user always presses Update. It never
//! downgrades: for an older version, download it from GitHub.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};
#[cfg(windows)]
use tauri::Manager;

use crate::warn;

pub const REPO: &str = "TheDoctorTTV/yt-music-desktop";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Set while an install runs, so a second click can't start another one.
static INSTALLING: AtomicBool = AtomicBool::new(false);

// ------------------------------------------------------------- versions

/// "v1.2.0-alpha2" -> ([1, 2, 0], ["alpha", "2"])
fn version_parts(v: &str) -> (Vec<u64>, Vec<String>) {
    let v = v.trim().trim_start_matches(['v', 'V']).to_lowercase();
    let n = v.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(v.len());
    let core = v[..n].trim_end_matches('.').split('.').filter_map(|s| s.parse().ok()).collect();
    let suffix = v[n..].replace("pre-release", "prerelease").replace("pre release", "prerelease");
    // Split the suffix into runs of letters and runs of digits.
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for c in suffix.chars() {
        if !c.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let switches = cur.chars().next().is_some_and(|p| p.is_ascii_digit() != c.is_ascii_digit());
        if switches {
            tokens.push(std::mem::take(&mut cur));
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    (core, tokens)
}

/// Compares versions. A version without a suffix is newer than the same
/// version with one ("2.0.0" > "2.0.0-beta2" > "2.0.0-beta1").
pub fn compare(a: &str, b: &str) -> Ordering {
    let (ac, at) = version_parts(a);
    let (bc, bt) = version_parts(b);
    for i in 0..ac.len().max(bc.len()) {
        let c = ac.get(i).unwrap_or(&0).cmp(bc.get(i).unwrap_or(&0));
        if c != Ordering::Equal {
            return c;
        }
    }
    match (at.is_empty(), bt.is_empty()) {
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        _ => {}
    }
    for (a, b) in at.iter().zip(bt.iter()) {
        let c = match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            _ => a.cmp(b),
        };
        if c != Ordering::Equal {
            return c;
        }
    }
    at.len().cmp(&bt.len())
}

/// The running version is a pre-release ("2.0.0-beta1"): the default
/// update channel follows it.
pub fn running_prerelease() -> bool {
    !version_parts(VERSION).1.is_empty()
}

// ------------------------------------------------------------- releases

#[derive(Serialize, Clone, Debug)]
pub struct Release {
    /// Tag without the leading "v".
    pub version: String,
    pub name: String,
    pub date: String,
    pub url: String,
    /// Release notes as written on GitHub (Markdown); shown in the
    /// Release notes and update dialogs.
    pub body: String,
    /// "newer", "same" or "older" than the running app.
    pub relation: &'static str,
    /// This platform's file in the release; empty if there is none.
    pub asset_name: String,
    pub asset_url: String,
}

#[derive(Serialize)]
pub struct UpdateInfo {
    pub current: String,
    pub prerelease: bool,
    /// Newest first.
    pub releases: Vec<Release>,
    /// Newest version in the channel ("" if the channel is empty).
    pub newest: String,
    /// The channel has something newer than the running app.
    pub newer: bool,
    /// The running app is newer than everything in the channel.
    pub ahead: bool,
    /// In-app install works for this copy of the app.
    pub can_install: bool,
    /// Why it doesn't, when `can_install` is false.
    pub install_note: String,
    pub releases_url: String,
}

fn client(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(concat!("YouTube-Music-Desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

/// The file in a release that installs on this platform: the portable exe on
/// Windows, none elsewhere. Debug builds are never picked.
fn pick_asset(assets: &[Value]) -> Option<(String, String)> {
    if !cfg!(windows) {
        return None;
    }
    let arch = std::env::consts::ARCH;
    let other_arch = |n: &str| {
        let arm = n.contains("aarch64") || n.contains("arm64");
        let x86 = n.contains("x86_64") || n.contains("amd64");
        (arm && arch != "aarch64") || (x86 && arch != "x86_64")
    };
    let mut found: Vec<(String, String)> = assets
        .iter()
        .map(|a| (text(a, "name"), text(a, "browser_download_url")))
        .filter(|(n, u)| {
            let n = n.to_lowercase();
            n.ends_with(".exe") && !u.is_empty() && !n.contains("-debug") && !other_arch(&n)
        })
        .collect();
    // Prefer a file that names this CPU.
    found.sort_by_key(|(n, _)| !n.to_lowercase().contains(arch));
    found.into_iter().next()
}

/// Every published release in one channel, newest first.
async fn fetch_channel(prerelease: bool) -> Result<Vec<Release>, String> {
    let http = client(Duration::from_secs(15))?;
    let mut all = Vec::new();
    for page in 1..=10 {
        let resp = http
            .get(format!("https://api.github.com/repos/{REPO}/releases?per_page=100&page={page}"))
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("GitHub answered {}", resp.status()));
        }
        let body = resp.text().await.map_err(|e| format!("GitHub's answer broke off: {e}"))?;
        let body: Value = serde_json::from_str(&body).map_err(|_| "GitHub sent an unexpected answer".to_string())?;
        let list = body.as_array().ok_or("GitHub sent an unexpected answer")?;
        let count = list.len();
        all.extend(list.iter().cloned());
        if count < 100 {
            break;
        }
    }
    Ok(channel(&all, prerelease))
}

/// One channel of GitHub's release list, highest version first. The
/// pre-release channel has the normal releases too, like the pre-release
/// repository (build-repo.sh).
fn channel(all: &[Value], prerelease: bool) -> Vec<Release> {
    let mut releases: Vec<Release> = all
        .iter()
        .filter(|r| !r.get("draft").and_then(Value::as_bool).unwrap_or(false))
        .filter(|r| prerelease || !r.get("prerelease").and_then(Value::as_bool).unwrap_or(false))
        .map(|r| {
            let version = text(r, "tag_name").trim_start_matches(['v', 'V']).to_string();
            let assets = r.get("assets").and_then(Value::as_array).cloned().unwrap_or_default();
            let (asset_name, asset_url) = pick_asset(&assets).unwrap_or_default();
            let relation = match compare(&version, VERSION) {
                Ordering::Greater => "newer",
                Ordering::Equal => "same",
                Ordering::Less => "older",
            };
            Release {
                name: text(r, "name").trim().to_string(),
                date: text(r, "published_at"),
                url: text(r, "html_url"),
                body: text(r, "body").trim().to_string(),
                version,
                relation,
                asset_name,
                asset_url,
            }
        })
        .filter(|r| !r.version.is_empty())
        .collect();
    releases.sort_by(|a, b| compare(&b.version, &a.version));
    releases
}

pub async fn check(app: &AppHandle, prerelease: bool) -> Result<UpdateInfo, String> {
    let releases = fetch_channel(prerelease).await?;
    let newest = releases.first().map(|r| r.version.clone()).unwrap_or_default();
    let order = if newest.is_empty() { Ordering::Equal } else { compare(&newest, VERSION) };
    let channel = if prerelease { "pre-release" } else { "release" };
    if newest.is_empty() {
        crate::note!("Update check: no {channel}s published yet");
    } else {
        crate::note!(
            "Update check ({channel}s): newest {newest}, running {VERSION}{}",
            if order == Ordering::Greater { " (update available)" } else { "" }
        );
    }
    let (can_install, install_note) = match install_target(app) {
        Ok(_) => (true, String::new()),
        Err(e) => (false, e),
    };
    Ok(UpdateInfo {
        current: VERSION.to_string(),
        prerelease,
        releases,
        newer: order == Ordering::Greater,
        ahead: order == Ordering::Less,
        newest,
        can_install,
        install_note,
        releases_url: format!("https://github.com/{REPO}/releases"),
    })
}

// ------------------------------------------------------------- installing

/// The file the download replaces: the running exe (Windows).
fn install_target(app: &AppHandle) -> Result<PathBuf, String> {
    if crate::log::DEBUG_BUILD {
        return Err("Debug builds don't update themselves.".into());
    }
    #[cfg(windows)]
    {
        tauri::process::current_binary(&app.env()).map_err(|e| format!("Can't find this app's exe: {e}"))
    }
    #[cfg(target_os = "linux")]
    {
        let _ = app;
        let command = crate::channel::get().update_command;
        Err(if command.is_empty() {
            "Get the new version from GitHub, or add the app's repository (Settings → General).".to_string()
        } else {
            format!("Update with your system, or run: {command}")
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = app;
        Err("Update the app with your package manager, or get the new version from GitHub.".to_string())
    }
}

/// `dir/name` -> `dir/name<suffix>`
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

#[derive(Serialize, Clone)]
struct Progress {
    done: u64,
    total: u64,
}

async fn download(app: &AppHandle, url: &str, dest: &Path) -> Result<(), String> {
    use std::io::Write;
    let http = client(Duration::from_secs(30 * 60))?;
    let mut resp = http.get(url).send().await.map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: GitHub answered {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut file = std::fs::File::create(dest).map_err(|e| format!("Can't write {}: {e}", dest.display()))?;
    let mut done = 0u64;
    let mut last = Instant::now() - Duration::from_secs(1);
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Download failed: {e}"))? {
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        done += chunk.len() as u64;
        if last.elapsed() >= Duration::from_millis(200) {
            let _ = app.emit_to("main", "update-progress", Progress { done, total });
            last = Instant::now();
        }
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let _ = app.emit_to("main", "update-progress", Progress { done, total });
    if total > 0 && done != total {
        return Err(format!("Download stopped early ({done} of {total} bytes)"));
    }
    Ok(())
}

/// Catches a wrong or broken file before it replaces the app.
fn check_file_type(path: &Path) -> Result<(), String> {
    use std::io::Read;
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .map_err(|_| "The downloaded file is empty or unreadable".to_string())?;
    if head.starts_with(b"MZ") {
        Ok(())
    } else {
        Err("The downloaded file isn't a valid app for this platform".to_string())
    }
}

/// Downloads `version` from the channel and installs it. Restarts the app
/// and doesn't return on success.
pub async fn install(app: &AppHandle, version: &str, prerelease: bool) -> Result<String, String> {
    if INSTALLING.swap(true, AtomicOrdering::SeqCst) {
        return Err("An install is already running".into());
    }
    let result = install_inner(app, version, prerelease).await;
    INSTALLING.store(false, AtomicOrdering::SeqCst);
    if let Err(e) = &result {
        warn!("Update install failed: {e}");
    }
    result
}

async fn install_inner(app: &AppHandle, version: &str, prerelease: bool) -> Result<String, String> {
    let target = install_target(app)?;
    // Look the release up again here, so the download address always comes
    // from GitHub and never from the page.
    let releases = fetch_channel(prerelease).await?;
    let rel = releases
        .iter()
        .find(|r| compare(&r.version, version) == Ordering::Equal)
        .ok_or_else(|| format!("Version {version} isn't in this channel"))?;
    if rel.asset_url.is_empty() {
        return Err(format!("Release {} has no file for this platform", rel.version));
    }
    if !rel.asset_url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        return Err("The release file has an unexpected address".into());
    }
    if rel.relation != "newer" {
        return Err(format!("Version {} isn't newer than this one", rel.version));
    }
    crate::note!("Updating {VERSION} -> {} ({})", rel.version, rel.asset_name);

    // Download next to the target so the final rename stays on one filesystem.
    let part = with_suffix(&target, ".update-part");
    let downloaded = async {
        download(app, &rel.asset_url, &part).await?;
        check_file_type(&part)
    }
    .await;
    if let Err(e) = downloaded {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    apply(app, &target, &part, &rel.version).await
}

#[cfg(windows)]
async fn apply(app: &AppHandle, target: &Path, part: &Path, version: &str) -> Result<String, String> {
    // Windows can't overwrite a running exe, but it can rename it.
    let old = with_suffix(target, ".old");
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(target, &old) {
        let _ = std::fs::remove_file(part);
        return Err(format!("Couldn't move the running app aside: {e}"));
    }
    if let Err(e) = std::fs::rename(part, target) {
        let _ = std::fs::rename(&old, target); // put the old one back
        let _ = std::fs::remove_file(part);
        return Err(format!("Couldn't put the new version in place: {e}"));
    }
    crate::note!("Installed {version}; restarting");
    app.restart()
}

#[cfg(not(windows))]
async fn apply(_: &AppHandle, _: &Path, _: &Path, _: &str) -> Result<String, String> {
    Err("In-app install isn't supported on this platform.".into())
}

/// Windows: delete the `<exe>.old` left by the last update. The old process
/// may still be exiting, so retry for a few seconds.
pub fn cleanup_after_update(app: &AppHandle) {
    #[cfg(windows)]
    if let Ok(exe) = tauri::process::current_binary(&app.env()) {
        let old = with_suffix(&exe, ".old");
        if old.exists() {
            std::thread::spawn(move || {
                for _ in 0..20 {
                    if std::fs::remove_file(&old).is_ok() || !old.exists() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cmp::Ordering::*;

    #[test]
    fn ordering() {
        assert_eq!(compare("v2.0.0-beta1", "2.0.0"), Less);
        assert_eq!(compare("2.0.0-beta2", "2.0.0-beta1"), Greater);
        assert_eq!(compare("2.0.0-beta10", "2.0.0-beta9"), Greater);
        assert_eq!(compare("2.0.0-rc1", "2.0.0-beta5"), Greater);
        assert_eq!(compare("2.0.0-beta1", "1.9.3"), Greater);
        assert_eq!(compare("v2.0", "2.0.0"), Equal);
    }

    #[test]
    fn channels_and_assets() {
        let all = vec![
            json!({ "tag_name": "v2.0.0-beta2", "prerelease": true, "assets": [
                { "name": "YouTube-Music-Desktop-2.0.0-beta2-debug.exe", "browser_download_url": "https://x/debug" },
                { "name": "YouTube-Music-Desktop-2.0.0-beta2.exe", "browser_download_url": "https://x/exe" },
                { "name": "youtube-music-desktop-2.0.0beta2-1-x86_64.pkg.tar.zst", "browser_download_url": "https://x/pkg" }
            ] }),
            json!({ "tag_name": "v1.9.0", "prerelease": false, "assets": [] }),
            json!({ "tag_name": "v2.1.0", "prerelease": true, "draft": true }),
        ];
        let pre = channel(&all, true);
        assert_eq!(pre.len(), 2); // normal releases too, but no drafts
        assert_eq!(pre[0].version, "2.0.0-beta2");
        // Linux: the package manager updates the app, so no file is picked.
        assert_eq!(pre[0].asset_url, if cfg!(windows) { "https://x/exe" } else { "" });
        let stable = channel(&all, false);
        assert_eq!((stable.len(), stable[0].relation), (1, "older"));
    }

    #[test]
    fn prerelease_channel_gets_the_highest_version() {
        let release = |tag: &str, pre: bool| json!({ "tag_name": tag, "prerelease": pre, "assets": [] });
        let mut all = vec![release("v2.0.0-beta6", true), release("v2.0.0", false)];
        // The final version replaces its betas in both channels.
        assert_eq!(channel(&all, true)[0].version, "2.0.0");
        assert_eq!(channel(&all, false)[0].version, "2.0.0");
        // A later beta is only for the pre-release channel.
        all.push(release("v2.1.0-beta1", true));
        assert_eq!(channel(&all, true)[0].version, "2.1.0-beta1");
        assert_eq!(channel(&all, false)[0].version, "2.0.0");
    }
}
