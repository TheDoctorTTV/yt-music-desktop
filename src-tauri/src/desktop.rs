//! Desktop integration: Linux display setup, showing the window, and opening
//! links in the user's browser. Same approach as the smartplugs project.

use tauri::{AppHandle, Manager};

/// Display backend and WebKit renderer for Linux. See "Linux display and GPU
/// rendering" in Docs.md.
#[cfg(target_os = "linux")]
pub fn linux_display_setup() {
    use std::env;

    // The AppImage's GTK hook forces x11 before main() runs, so an inherited
    // value is not the user's choice: pick from the session instead.
    let wayland = env::var_os("WAYLAND_DISPLAY").is_some()
        || (env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
            && env::var_os("DISPLAY").is_none());
    env::set_var("GDK_BACKEND", if wayland { "wayland" } else { "x11" });

    // Keep GPU rendering on. With WebKitGTK 2.46 and later, 1 turns GPU
    // rendering off altogether, not only DMA-BUF. A value the user set is kept.
    if env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "0");
    }

    // Debian's WebKitGTK (bundled in the AppImage) switches NVIDIA to slow
    // shared-memory rendering; this is that patch's own opt-out. Upstream
    // WebKit ignores it. A value the user set is kept.
    if env::var_os("WEBKIT_FORCE_DMABUF_RENDERER").is_none() {
        env::set_var("WEBKIT_FORCE_DMABUF_RENDERER", "1");
    }
}

/// WebView2 (Windows) start-up flags, the same for every window: windows
/// sharing a profile must use the same flags. The first part is wry's own
/// default, which setting flags replaces. HardwareMediaKeyHandling and
/// MediaSessionService are off so WebView2 doesn't show the hidden engine
/// in Windows' media controls as well: smtc.rs is the one entry. The
/// autoplay flag lets the hidden engine start a song: it never gets a click
/// of its own. Ignored on Linux.
pub const WEBVIEW2_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,HardwareMediaKeyHandling,MediaSessionService \
     --autoplay-policy=no-user-gesture-required";

/// Bring the main window to the front.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Open a link in the user's browser.
pub fn open_url(app: &AppHandle, url: &str) {
    #[cfg(target_os = "linux")]
    {
        let _ = app;
        if let Err(e) = open_url_clean_env(url) {
            crate::warn!("Couldn't open {url}: {e}");
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        use tauri_plugin_opener::OpenerExt;
        if let Err(e) = app.opener().open_url(url, None::<&str>) {
            crate::warn!("Couldn't open {url}: {e}");
        }
    }
}

/// Inside the AppImage, GTK's startup hook and linux_display_setup() change
/// variables a browser would inherit and then fail to start with. Run
/// xdg-open with the environment the user's session had.
#[cfg(target_os = "linux")]
fn open_url_clean_env(url: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("xdg-open");
    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    clean_appimage_env(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Reap it so it doesn't linger as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Takes out of `cmd`'s environment everything that belongs to the AppImage.
#[cfg(target_os = "linux")]
fn clean_appimage_env(cmd: &mut std::process::Command) {
    const ALWAYS: [&str; 9] = [
        "GTK_THEME",
        "GDK_BACKEND",
        "WEBKIT_DISABLE_DMABUF_RENDERER",
        "WEBKIT_FORCE_DMABUF_RENDERER",
        "APPDIR",
        "APPIMAGE",
        "ARGV0",
        "OWD",
        "GTK_DATA_PREFIX",
    ];
    const PATH_LISTS: [&str; 5] = [
        "XDG_DATA_DIRS",
        "XDG_CONFIG_DIRS",
        "PATH",
        "LD_LIBRARY_PATH",
        "GI_TYPELIB_PATH",
    ];
    let Some(appdir) = std::env::var_os("APPDIR").and_then(|d| d.into_string().ok()) else {
        return;
    };
    let appdir = appdir.trim_end_matches('/').to_string();
    for (key, value) in std::env::vars_os() {
        let (Some(key), Some(value)) = (key.to_str(), value.to_str()) else {
            continue;
        };
        if ALWAYS.contains(&key) {
            cmd.env_remove(key);
        } else if !value.contains(&appdir) {
            continue;
        } else if PATH_LISTS.contains(&key) {
            let kept: Vec<&str> = value
                .split(':')
                .filter(|p| !p.is_empty() && !p.starts_with(&appdir))
                .collect();
            if kept.is_empty() {
                cmd.env_remove(key);
            } else {
                cmd.env(key, kept.join(":"));
            }
        } else {
            cmd.env_remove(key);
        }
    }
}
