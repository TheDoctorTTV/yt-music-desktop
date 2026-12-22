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

/// Windows: show the log in the terminal the app was started from.
///
/// The release exe is a GUI program (no console of its own, so a double
/// click opens no black window), and Windows doesn't connect a GUI
/// program's output to the Command Prompt or PowerShell that started it.
/// This attaches to that terminal, so `eprintln!` (the log) appears there.
/// Started by a double click there's no terminal to attach to and nothing
/// changes; with the output redirected (`2> log.txt`, a pipe) it's left as
/// it is.
#[cfg(windows)]
#[cfg_attr(debug_assertions, allow(dead_code))] // only called by GUI builds
pub fn attach_parent_console() {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn SetStdHandle(which: u32, handle: Handle) -> i32;
        fn AttachConsole(process: u32) -> i32;
        fn CreateFileW(name: *const u16, access: u32, share: u32, security: *mut c_void, disposition: u32, flags: u32, template: Handle) -> Handle;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const GENERIC_READ_WRITE: u32 = 0x8000_0000 | 0x4000_0000;
    const FILE_SHARE_READ_WRITE: u32 = 0x1 | 0x2;
    const OPEN_EXISTING: u32 = 3;
    let invalid = -1isize as Handle;
    let usable = |handle: Handle| !handle.is_null() && handle != invalid;
    // SAFETY: plain Win32 calls with valid arguments; handles are only
    // checked and passed on, never dereferenced.
    unsafe {
        // Already going somewhere (redirected to a file or a pipe): leave it.
        if usable(GetStdHandle(STD_ERROR_HANDLE)) {
            return;
        }
        // Not started from a terminal (a double click, the Start menu).
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        // The terminal's output, for both streams, if attaching didn't set them.
        if !usable(GetStdHandle(STD_ERROR_HANDLE)) {
            let name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
            let out = CreateFileW(name.as_ptr(), GENERIC_READ_WRITE, FILE_SHARE_READ_WRITE, std::ptr::null_mut(), OPEN_EXISTING, 0, std::ptr::null_mut());
            if usable(out) {
                SetStdHandle(STD_ERROR_HANDLE, out);
                SetStdHandle(STD_OUTPUT_HANDLE, out);
            }
        }
    }
}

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
