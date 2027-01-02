// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod api;
mod app;
mod autostart;
#[cfg(target_os = "linux")]
mod channel;
mod click;
mod commands;
mod desktop;
mod diag;
mod discord;
mod log;
mod lyrics;
#[cfg(target_os = "linux")]
mod mpris;
mod music;
mod perf;
mod player;
mod plugins;
mod settings;
#[cfg(windows)]
mod smtc;
mod tray;
mod updates;
mod window_size;
mod yt_settings;

fn main() {
    // Windows GUI builds (release, and debug-page builds, which are release
    // builds too): the log goes to the terminal the app was started from.
    #[cfg(all(windows, not(debug_assertions)))]
    desktop::attach_parent_console();
    log::init();
    // Must run first: GTK reads GDK_BACKEND when it starts, and WebKit's
    // helper processes inherit the WEBKIT_* variables.
    #[cfg(target_os = "linux")]
    desktop::linux_display_setup();
    app::run();
}
