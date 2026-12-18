// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod desktop;
mod discord;
mod log;
mod lyrics;
#[cfg(target_os = "linux")]
mod mpris;
mod player;

fn main() {
    // Must run first: GTK reads GDK_BACKEND when it starts, and WebKit's
    // helper processes inherit the WEBKIT_* variables.
    #[cfg(target_os = "linux")]
    desktop::linux_display_setup();
    app::run();
}
