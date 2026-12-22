//! Google sign-in and sign-out. Sign-in opens Google's own page in a small
//! window; YouTube Music's interface is never shown. All windows share one
//! profile, so the cookies set there reach the hidden engine.
//!
//!   Sign-in window: accounts.google.com → www.youtube.com/signin (sets the
//!   YouTube cookies) → music.youtube.com ✋ stopped here: the window closes
//!   and the engine reloads, now signed in.

use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

use crate::{desktop, player};

/// The sign-in link YouTube Music itself uses, ending on music.youtube.com.
const SIGN_IN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&uilel=3&passive=true\
    &continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop\
    %26hl%3Den%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F";

/// Signs out of Google in the hidden engine, then comes back to YouTube Music.
const SIGN_OUT_URL: &str = "https://accounts.google.com/Logout?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";

pub fn open_sign_in(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("signin") {
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }
    crate::note!("Opening the Google sign-in window");
    let done = app.clone();
    let popups = app.clone();
    WebviewWindowBuilder::new(app, "signin", WebviewUrl::External(Url::parse(SIGN_IN_URL).expect("valid URL")))
        .devtools(false)
        .title("Sign in – YouTube Music Desktop")
        .inner_size(480.0, 700.0)
        .center()
        .additional_browser_args(desktop::WEBVIEW2_ARGS)
        .on_navigation(move |url| {
            crate::debug!("Sign-in window: {}{}", url.host_str().unwrap_or(""), url.path());
            if url.host_str() == Some("music.youtube.com") {
                let app = done.clone();
                tauri::async_runtime::spawn(async move { finish_sign_in(&app) });
                return false;
            }
            true
        })
        // Help and privacy links from Google's page go to the browser.
        .on_new_window(move |url, _| {
            if url.scheme() == "https" || url.scheme() == "http" {
                desktop::open_url(&popups, url.as_str());
            }
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

fn finish_sign_in(app: &AppHandle) {
    crate::note!("Sign-in finished; reloading the engine");
    if let Some(window) = app.get_webview_window("signin") {
        let _ = window.close();
    }
    if let Some(engine) = app.get_webview_window("engine") {
        let _ = engine.navigate(Url::parse(player::HOME).expect("valid URL"));
    }
}

pub fn sign_out(app: &AppHandle) -> tauri::Result<()> {
    crate::note!("Signing out");
    if let Some(engine) = app.get_webview_window("engine") {
        engine.navigate(Url::parse(SIGN_OUT_URL).expect("valid URL"))?;
    }
    Ok(())
}
