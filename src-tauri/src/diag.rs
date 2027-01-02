//! What the log records about the system, the app and the engine page, so a
//! log on its own shows what's running and where startup time goes. Only
//! system() does anything in release builds.
//!
//!   system()           at startup, and when the Debug page is turned on: OS,
//!                      CPU, memory, GPU, display, web view, package versions
//!   page_started()     the engine began loading a page
//!   page_finished()    ... and finished: how long, plus the page's own timing
//!                      (server, DOM ready, load, slowest downloads, ytcfg present)
//!   save_reply()       keeps the last raw API reply of each kind in the cache
//!                      folder (debug-replies/), to see what the parser skipped

use std::sync::Mutex;
use std::time::Instant;

use tauri::{AppHandle, Manager, WebviewWindow};

use crate::log::DEBUG_BUILD;
use crate::{debug, info};

/// When the engine's current page started loading.
static PAGE_STARTED: Mutex<Option<Instant>> = Mutex::new(None);

/// The engine page's own timing (Navigation and Resource Timing APIs).
/// Times are milliseconds from the start of the page's navigation.
const PAGE_TIMING_JS: &str = r#"(() => {
  const n = performance.getEntriesByType('navigation')[0];
  const res = performance.getEntriesByType('resource');
  const ms = (v) => Math.round(v || 0);
  const kb = (v) => Math.round((v || 0) / 1024);
  const byType = {};
  for (const r of res) {
    const t = byType[r.initiatorType] ??= { count: 0, kb: 0 };
    t.count++; t.kb += kb(r.transferSize);
  }
  const slowest = [...res].sort((a, b) => b.duration - a.duration).slice(0, 6).map((r) => {
    let path = r.name;
    try { const u = new URL(r.name); path = u.host + u.pathname; } catch {}
    return `${ms(r.startTime)}+${ms(r.duration)} ms ${kb(r.transferSize)} KB ${path.slice(-90)}`;
  });
  return {
    redirect: n ? ms(n.redirectEnd - n.redirectStart) : 0,
    dns: n ? ms(n.domainLookupEnd - n.domainLookupStart) : 0,
    connect: n ? ms(n.connectEnd - n.connectStart) : 0,
    firstByte: n ? ms(n.responseStart) : 0,
    htmlDone: n ? ms(n.responseEnd) : 0,
    htmlKb: n ? kb(n.transferSize) : 0,
    domInteractive: n ? ms(n.domInteractive) : 0,
    domContentLoaded: n ? ms(n.domContentLoadedEventEnd) : 0,
    load: n && n.loadEventEnd ? ms(n.loadEventEnd) : ms(performance.now()),
    now: ms(performance.now()),
    resources: res.length,
    byType: Object.entries(byType).map(([k, v]) => `${k} ${v.count} (${v.kb} KB)`).join(', '),
    slowest,
    ytcfg: !!globalThis.ytcfg?.get?.('INNERTUBE_API_KEY'),
    app: !!document.querySelector('ytmusic-app'),
    memoryMb: performance.memory ? Math.round(performance.memory.usedJSHeapSize / 1048576) : null,
  };
})()"#;

/// Logs everything useful about the machine and this run: nothing that says
/// who uses it. In release builds from another thread, so the start doesn't
/// wait for it.
pub fn system(app: &AppHandle) {
    if DEBUG_BUILD {
        return describe(app);
    }
    let app = app.clone();
    std::thread::spawn(move || describe(&app));
}

fn describe(app: &AppHandle) {
    crate::note!("App: {} {}, Tauri {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"), tauri::VERSION);
    crate::note!(
        "Web view: {}",
        tauri::webview_version().unwrap_or_else(|e| format!("unknown ({e})"))
    );
    crate::note!("OS: {} ({} {})", os_name(), std::env::consts::OS, std::env::consts::ARCH);
    crate::note!(
        "CPU: {} ({} threads)",
        cpu_name(),
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0)
    );
    crate::note!("Memory: {}", memory());
    for gpu in gpus() {
        crate::note!("GPU: {gpu}");
    }
    for line in display() {
        crate::note!("Display: {line}");
    }
    info!("Process: pid {}, executable {}", std::process::id(), executable());
    let path = app.path();
    let dir = |d: tauri::Result<std::path::PathBuf>| d.map(|p| p.display().to_string()).unwrap_or_else(|e| e.to_string());
    info!("Config folder: {}", dir(path.app_config_dir()));
    info!("Data folder (web view profile): {}", dir(path.app_data_dir()));
    crate::note!("Cache folder: {}", dir(path.app_cache_dir()));
    let env = |name: &str| std::env::var(name).unwrap_or_default();
    crate::note!("Locale: LANG={} LC_ALL={}", env("LANG"), env("LC_ALL"));
    #[cfg(target_os = "linux")]
    std::thread::spawn(|| crate::note!("Packages: {}", packages()));
}

/// The versions of the app's package and of what it runs on, from the
/// system's package manager. The GStreamer ones matter most: without them
/// there's no sound.
#[cfg(target_os = "linux")]
fn packages() -> String {
    // Program, arguments, names. In this order: a system can have another
    // one's tools installed too.
    let managers: [(&str, &[&str], &[&str]); 3] = [
        (
            "/usr/bin/pacman",
            &["-Q"],
            &["yt-music-desktop", "webkit2gtk-4.1", "gtk3", "gstreamer", "gst-plugins-base", "gst-plugins-good", "gst-plugins-bad", "gst-libav"],
        ),
        (
            "/usr/bin/dpkg-query",
            &["-W", "-f=${Package} ${Version}\\n"],
            &[
                "yt-music-desktop",
                "libwebkit2gtk-4.1-0",
                "libgtk-3-0t64",
                "libgtk-3-0",
                "gstreamer1.0-plugins-base",
                "gstreamer1.0-plugins-good",
                "gstreamer1.0-plugins-bad",
                "gstreamer1.0-libav",
            ],
        ),
        (
            "/usr/bin/rpm",
            &["-q", "--qf", "%{NAME} %{VERSION}-%{RELEASE}\\n"],
            &[
                "yt-music-desktop",
                "webkit2gtk4.1",
                "gtk3",
                "gstreamer1-plugins-base",
                "gstreamer1-plugins-good",
                "gstreamer1-plugins-bad-free",
                "gstreamer1-plugin-libav",
            ],
        ),
    ];
    let Some((program, args, names)) = managers.into_iter().find(|(program, ..)| std::path::Path::new(program).exists()) else {
        return "no known package manager".into();
    };
    match std::process::Command::new(program).args(args).args(names).env("LC_ALL", "C").output() {
        Ok(output) => package_list(&String::from_utf8_lossy(&output.stdout), names),
        Err(e) => format!("couldn't ask {program}: {e}"),
    }
}

/// "name version" lines as one line, and which GStreamer packages are missing.
#[cfg(target_os = "linux")]
fn package_list(output: &str, names: &[&str]) -> String {
    let found: Vec<(&str, &str)> = output
        .lines()
        .filter_map(|line| line.trim().split_once(' '))
        // rpm says "package x is not installed" here; dpkg leaves the version out.
        .filter(|(name, version)| names.contains(name) && !version.trim().is_empty())
        .collect();
    let mut list: Vec<String> = found.iter().map(|(name, version)| format!("{name} {version}")).collect();
    let missing = names.iter().filter(|n| n.starts_with("gst") && !found.iter().any(|(name, _)| name == *n));
    list.extend(missing.map(|name| format!("{name} NOT INSTALLED")));
    if list.is_empty() {
        list.push("none found".into());
    }
    list.join(", ")
}

/// Writes an API reply to `<cache>/debug-replies/<name>.json`, replacing the
/// previous one of that name.
pub fn save_reply(app: &AppHandle, name: &str, data: &serde_json::Value) {
    if !DEBUG_BUILD {
        return;
    }
    let Ok(cache) = app.path().app_cache_dir() else { return };
    let dir = cache.join("debug-replies");
    let file: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(80)
        .collect();
    let path = dir.join(format!("{file}.json"));
    let written = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&path, serde_json::to_vec_pretty(data).unwrap_or_default()));
    match written {
        Ok(()) => debug!("API reply saved to {}", path.display()),
        Err(e) => debug!("Couldn't save the API reply to {}: {e}", path.display()),
    }
}

pub fn page_started() {
    if DEBUG_BUILD {
        *PAGE_STARTED.lock().unwrap() = Some(Instant::now());
    }
}

/// How long the page took, then the page's own timing breakdown.
pub fn page_finished(engine: &WebviewWindow) {
    if !DEBUG_BUILD {
        return;
    }
    if let Some(started) = PAGE_STARTED.lock().unwrap().take() {
        crate::note!("Engine page load took {} ms (load started → finished)", started.elapsed().as_millis());
    }
    let _ = engine.eval_with_callback(PAGE_TIMING_JS, |json| {
        let Ok(t) = serde_json::from_str::<serde_json::Value>(&json) else {
            debug!("Engine page timing unavailable: {json}");
            return;
        };
        let n = |k: &str| t.get(k).and_then(|v| v.as_i64()).unwrap_or(0);
        info!(
            "Engine page timing (ms from navigation start): DNS {}, connect {}, redirect {}, first byte {}, \
             HTML done {} ({} KB), DOM interactive {}, DOMContentLoaded {}, load {}, now {}",
            n("dns"), n("connect"), n("redirect"), n("firstByte"), n("htmlDone"), n("htmlKb"),
            n("domInteractive"), n("domContentLoaded"), n("load"), n("now")
        );
        info!(
            "Engine page: {} resources ({}); ytcfg ready: {}; ytmusic-app present: {}; JS heap: {}",
            n("resources"),
            t.get("byType").and_then(|v| v.as_str()).unwrap_or(""),
            t.get("ytcfg").and_then(|v| v.as_bool()).unwrap_or(false),
            t.get("app").and_then(|v| v.as_bool()).unwrap_or(false),
            t.get("memoryMb").and_then(|v| v.as_i64()).map(|m| format!("{m} MB")).unwrap_or_else(|| "n/a".into()),
        );
        for line in t.get("slowest").and_then(|v| v.as_array()).into_iter().flatten() {
            debug!("Engine slow download: {}", line.as_str().unwrap_or(""));
        }
    });
}

// ------------------------------------------------------------------ system details

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn read(path: &str) -> String {
    std::fs::read_to_string(path).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn executable() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn os_name() -> String {
    let release = read("/etc/os-release");
    let pretty = release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim_matches('"').to_string())
        .unwrap_or_else(|| "Linux".into());
    format!("{pretty}, kernel {}", read("/proc/sys/kernel/osrelease"))
}

#[cfg(target_os = "windows")]
fn os_name() -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("cmd")
        .args(["/C", "ver"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "Windows".into())
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn os_name() -> String {
    std::env::consts::OS.into()
}

#[cfg(target_os = "linux")]
fn cpu_name() -> String {
    read("/proc/cpuinfo")
        .lines()
        .find_map(|l| l.strip_prefix("model name").and_then(|r| r.split_once(':')).map(|(_, v)| v.trim().to_string()))
        .unwrap_or_else(|| "unknown".into())
}

#[cfg(not(target_os = "linux"))]
fn cpu_name() -> String {
    std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unknown".into())
}

#[cfg(target_os = "linux")]
fn memory() -> String {
    let info = read("/proc/meminfo");
    let gib = |key: &str| {
        info.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|r| r.trim().trim_end_matches("kB").trim().parse::<f64>().ok())
            .map(|kb| format!("{:.1} GiB", kb / 1_048_576.0))
            .unwrap_or_else(|| "?".into())
    };
    format!("{} total, {} available", gib("MemTotal:"), gib("MemAvailable:"))
}

#[cfg(not(target_os = "linux"))]
fn memory() -> String {
    "not read on this OS".into()
}

/// Each graphics card: vendor, PCI device, kernel driver (and NVIDIA's version).
#[cfg(target_os = "linux")]
fn gpus() -> Vec<String> {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return vec!["none found".into()] };
    let mut cards: Vec<String> = dir
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_card = name.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
            if !is_card {
                return None;
            }
            let device = entry.path().join("device");
            let get = |f: &str| std::fs::read_to_string(device.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
            let vendor_id = get("vendor");
            let vendor = match vendor_id.as_str() {
                "0x10de" => "NVIDIA".to_string(),
                "0x8086" => "Intel".to_string(),
                "0x1002" => "AMD".to_string(),
                _ => vendor_id.clone(),
            };
            let driver = std::fs::read_link(device.join("driver"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "?".into());
            Some(format!("{name}: {vendor} device {} driver {driver}", get("device")))
        })
        .collect();
    cards.sort();
    let nvidia = read("/sys/module/nvidia/version");
    if !nvidia.is_empty() {
        cards.push(format!("NVIDIA driver version {nvidia}"));
    }
    if cards.is_empty() {
        cards.push("none found".into());
    }
    cards
}

#[cfg(not(target_os = "linux"))]
fn gpus() -> Vec<String> {
    Vec::new()
}

/// The session and the display settings desktop.rs chose for WebKitGTK.
#[cfg(target_os = "linux")]
fn display() -> Vec<String> {
    let env = |name: &str| std::env::var(name).unwrap_or_else(|_| "(unset)".into());
    vec![
        format!(
            "session {} on {}, WAYLAND_DISPLAY={}, DISPLAY={}",
            env("XDG_SESSION_TYPE"),
            env("XDG_CURRENT_DESKTOP"),
            env("WAYLAND_DISPLAY"),
            env("DISPLAY")
        ),
        format!(
            "GDK_BACKEND={}, WEBKIT_DISABLE_DMABUF_RENDERER={}, WEBKIT_FORCE_DMABUF_RENDERER={}, \
             WEBKIT_DISABLE_COMPOSITING_MODE={}",
            env("GDK_BACKEND"),
            env("WEBKIT_DISABLE_DMABUF_RENDERER"),
            env("WEBKIT_FORCE_DMABUF_RENDERER"),
            env("WEBKIT_DISABLE_COMPOSITING_MODE")
        ),
    ]
}

#[cfg(not(target_os = "linux"))]
fn display() -> Vec<String> {
    vec![format!("WebView2 arguments: {}", crate::desktop::WEBVIEW2_ARGS)]
}

/// Debug builds on Linux: the app's own streams in PipeWire/PulseAudio, for
/// the volume trace. A new stream number means the web view opened a new
/// stream (the audio system gives it the volume it remembers for the app);
/// the same number with another volume means something changed it live.
#[cfg(target_os = "linux")]
pub fn audio_streams(reason: &'static str) {
    if !crate::log::DEBUG_BUILD {
        return;
    }
    std::thread::spawn(move || {
        let output = std::process::Command::new("pactl").env("LC_ALL", "C").args(["list", "sink-inputs"]).output();
        let Ok(output) = output else {
            crate::debug!("Audio stream ({reason}): pactl isn't available");
            return;
        };
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let mut found = false;
        for block in text.split("Sink Input #").skip(1) {
            if !block.contains("youtube-music-desktop") && !block.contains("ytmusicdesktop") {
                continue;
            }
            found = true;
            let field = |name: &str| block.lines().map(str::trim).find(|l| l.starts_with(name)).unwrap_or("?");
            crate::debug!(
                "Audio stream ({reason}): #{}, {}, {}, {}",
                block.lines().next().unwrap_or("?"), field("Volume:"), field("Mute:"), field("Corked:")
            );
        }
        if !found {
            crate::debug!("Audio stream ({reason}): the app has none");
        }
    });
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn packages_are_listed_with_whats_missing() {
        let names = ["yt-music-desktop", "gtk3", "gst-libav"];
        assert_eq!(package_list("gtk3 1:3.24-2\n", &names), "gtk3 1:3.24-2, gst-libav NOT INSTALLED");
        let rpm = "package yt-music-desktop is not installed\ngtk3 3.24-1\ngst-libav 1.24-1\n";
        assert_eq!(package_list(rpm, &names), "gtk3 3.24-1, gst-libav 1.24-1");
        assert_eq!(package_list("gtk3 \n", &["gtk3"]), "none found");
    }
}
