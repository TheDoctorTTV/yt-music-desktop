//! The system tray icon: a click shows or hides the window, and its menu has
//! the song, playback and Quit. Adapted from the SmartHome app's.
//!
//!   Hub::update ─► Tray::playing ─► tray thread ─► icon (menu, tooltip)
//!   click ─► main thread ─► show/hide, or the player bar's own commands
//!
//! The two sides never wait for each other: the icon's library holds a lock
//! while it calls us, and an update needs that lock too.
//!
//! The window is only ever hidden while there's an icon to bring it back.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::app::Hub;
use crate::player::PlayerState;
use crate::settings::Store;
use crate::{commands, desktop};

const NAME: &str = "YouTube Music Desktop";
/// At login the app can be up before the desktop's tray is.
const WAIT_FOR_TRAY: Duration = Duration::from_secs(20);

pub struct Tray {
    /// An icon is showing.
    available: AtomicBool,
    /// What the menu shows, and where changes go.
    now: Mutex<Now>,
    changes: Sender<Now>,
}

/// What's playing, as the menu shows it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    /// Empty: nothing is playing.
    song: String,
    playing: bool,
    ad: bool,
}

impl Now {
    fn of(state: &PlayerState) -> Self {
        if !state.available {
            return Self::default();
        }
        let song = match (state.title.trim(), state.artist.trim()) {
            _ if state.ad => "Ad".to_string(),
            ("", _) => "Unknown title".to_string(),
            (title, "") => title.to_string(),
            (title, artist) => format!("{title} – {artist}"),
        };
        Self { song: short(&song), playing: state.status == "Playing", ad: state.ad }
    }
}

/// One line that doesn't make the menu too wide.
fn short(text: &str) -> String {
    const MAX: usize = 60;
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if line.chars().count() <= MAX {
        return line;
    }
    format!("{}…", line.chars().take(MAX - 1).collect::<String>().trim_end())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    PlayPause,
    Previous,
    Next,
    Show,
    CheckUpdates,
    Quit,
}

/// A menu entry; without an action it's only text.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    label: String,
    action: Option<Action>,
    enabled: bool,
}

/// The right-click menu, top to bottom. `None` is a separator. Always the
/// same entries in the same places: Windows changes them one by one.
fn menu(now: &Now) -> [Option<Entry>; 9] {
    let entry = |label: &str, action, enabled| Some(Entry { label: label.into(), action: Some(action), enabled });
    let song = if now.song.is_empty() { "Nothing playing" } else { &now.song };
    let any = !now.song.is_empty();
    [
        // "_" and "&" would underline the next letter.
        Some(Entry { label: song.replace(ACCESS_KEY, &ACCESS_KEY.repeat(2)), action: None, enabled: false }),
        entry(if now.playing { "Pause" } else { "Play" }, Action::PlayPause, any),
        // As the player bar: no skipping during an ad.
        entry("Previous", Action::Previous, any && !now.ad),
        entry("Next", Action::Next, any && !now.ad),
        None,
        entry("Show YouTube Music Desktop", Action::Show, true),
        entry("Check for updates", Action::CheckUpdates, true),
        None,
        entry("Quit", Action::Quit, true),
    ]
}

#[cfg(target_os = "linux")]
const ACCESS_KEY: &str = "_";
#[cfg(windows)]
const ACCESS_KEY: &str = "&";

impl Tray {
    /// From each engine snapshot; only a change goes on.
    pub fn playing(&self, state: &PlayerState) {
        let new = Now::of(state);
        let mut now = self.now.lock().unwrap();
        if *now != new {
            *now = new.clone();
            let _ = self.changes.send(new);
        }
    }

    pub fn available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }

    fn set_available(&self, on: bool) {
        self.available.store(on, Ordering::SeqCst);
    }
}

pub fn available(app: &AppHandle) -> bool {
    app.try_state::<Tray>().is_some_and(|t| t.available())
}

/// The window's X should hide it: the setting is on, and there's an icon.
pub fn close_hides(app: &AppHandle) -> bool {
    app.try_state::<Store>().is_some_and(|s| s.get().close_to_tray) && available(app)
}

/// Creates the icon. `hidden`: the window started hidden, so it has to be
/// shown if there turns out to be no tray.
pub fn start(app: &AppHandle, hidden: bool) {
    let (changes, receive) = channel::<Now>();
    app.manage(Tray { available: AtomicBool::new(false), now: Mutex::new(Now::default()), changes });
    // Windows wants it made on the main thread, which this is.
    #[cfg(windows)]
    let icon = icon::Icon::create(app);
    let app = app.clone();
    let made = std::thread::Builder::new().name("tray".into()).spawn(move || {
        // Linux: talks to the desktop, which shouldn't hold up the start.
        #[cfg(target_os = "linux")]
        let icon = icon::Icon::create(&app);
        let icon = match icon {
            Ok(icon) => icon,
            Err(e) => {
                crate::warn!("No system tray icon ({e}): closing the window quits the app");
                if hidden {
                    on_main(&app, desktop::show);
                }
                return;
            }
        };
        if hidden {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(WAIT_FOR_TRAY);
                if !available(&app) {
                    crate::warn!("Still no system tray: showing the window");
                    on_main(&app, desktop::show);
                }
            });
        }
        for now in receive {
            icon.update(&now);
        }
    });
    if let Err(e) = made {
        crate::warn!("Couldn't start the tray thread: {e}");
    }
}

/// Runs `f` on the main thread, without waiting for it.
fn on_main(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || f(&handle));
}

/// A click on the icon: hides the window if it's on screen, else shows it.
fn toggle(app: &AppHandle) {
    on_main(app, |app| {
        let Some(window) = app.get_webview_window("main") else { return };
        if window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false) {
            crate::window_size::save(&window.as_ref().window());
            let _ = window.hide();
        } else {
            desktop::show(app);
        }
    });
}

fn run(app: &AppHandle, action: Action) {
    crate::debug!("Tray menu: {action:?}");
    on_main(app, move |app| match action {
        Action::PlayPause => press(app, "toggle"),
        Action::Previous => press(app, "previous"),
        Action::Next => press(app, "next"),
        Action::Show => desktop::show(app),
        Action::CheckUpdates => {
            desktop::show(app);
            // app.js opens About and presses its update button.
            let _ = app.emit_to("main", "tray-check-updates", ());
        }
        Action::Quit => app.exit(0),
    });
}

/// The same as the player bar's button.
fn press(app: &AppHandle, action: &str) {
    let Some(hub) = app.try_state::<Arc<Hub>>() else { return };
    if let Err(e) = commands::player_command(hub, action.into(), None) {
        crate::debug!("Tray menu: {action}: {e}");
    }
}

/// StatusNotifierItem over D-Bus, through ksni: Tauri's own tray uses
/// libappindicator on Linux, which never reports left clicks.
#[cfg(target_os = "linux")]
mod icon {
    use super::*;
    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::{MenuItem, StandardItem};

    pub struct Icon(Handle<Item>);

    pub struct Item {
        app: AppHandle,
        image: ksni::Icon,
        now: Now,
    }

    impl Icon {
        pub fn create(app: &AppHandle) -> Result<Self, String> {
            let image = tauri::include_image!("icons/64x64.png");
            let image = ksni::Icon {
                width: image.width() as i32,
                height: image.height() as i32,
                // It wants ARGB; the image is RGBA.
                data: image.rgba().chunks_exact(4).flat_map(|p| [p[3], p[0], p[1], p[2]]).collect(),
            };
            // Before spawn(), which calls watcher_offline if there's no tray.
            // It then waits for one: at login it may not be there yet.
            app.state::<Tray>().set_available(true);
            let item = Item { app: app.clone(), image, now: Now::default() };
            let handle = item.assume_sni_available(true).spawn().map_err(|e| {
                app.state::<Tray>().set_available(false);
                e.to_string()
            })?;
            if available(app) {
                crate::note!("Tray icon ready");
            }
            Ok(Self(handle))
        }

        pub fn update(&self, now: &Now) {
            self.0.update(|item| item.now = now.clone());
        }
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            "net.thedoctorttv.ytmusicdesktop".into()
        }

        fn title(&self) -> String {
            NAME.into()
        }

        fn category(&self) -> ksni::Category {
            ksni::Category::ApplicationStatus
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            vec![self.image.clone()]
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            // The description may be drawn as HTML.
            let song = self.now.song.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            ksni::ToolTip { title: NAME.into(), description: song, ..Default::default() }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            toggle(&self.app);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            menu(&self.now)
                .into_iter()
                .map(|entry| match entry {
                    None => MenuItem::Separator,
                    Some(Entry { label, action, enabled }) => StandardItem {
                        label,
                        enabled,
                        activate: Box::new(move |item: &mut Self| {
                            if let Some(action) = action {
                                run(&item.app, action);
                            }
                        }),
                        ..Default::default()
                    }
                    .into(),
                })
                .collect()
        }

        fn watcher_online(&self) {
            self.app.state::<Tray>().set_available(true);
            crate::note!("Tray icon ready (the desktop's tray came up)");
        }

        fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
            // No tray yet, or the panel with it went away. A window that was
            // hidden must not stay out of reach; one that started hidden gets
            // some time first (start).
            let was = self.app.state::<Tray>().available.swap(false, Ordering::SeqCst);
            match reason {
                ksni::OfflineReason::No => {
                    crate::warn!("The desktop's tray went away: closing the window quits the app");
                    if was {
                        on_main(&self.app, |app| {
                            let hidden = app.get_webview_window("main").is_some_and(|w| !w.is_visible().unwrap_or(true));
                            if hidden {
                                desktop::show(app);
                            }
                        });
                    }
                }
                ksni::OfflineReason::Error(e) => crate::warn!("No system tray yet ({e}): closing the window quits the app"),
                _ => {}
            }
            true // keep waiting for it
        }
    }
}

/// Tauri's own tray icon.
#[cfg(windows)]
mod icon {
    use super::*;
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use tauri::Wry;

    pub struct Icon {
        icon: TrayIcon,
        /// One for each entry of menu(), with None for its separators.
        items: Vec<Option<MenuItem<Wry>>>,
    }

    impl Icon {
        pub fn create(app: &AppHandle) -> Result<Self, String> {
            let (icon, items) = Self::build(app).map_err(|e| e.to_string())?;
            app.state::<Tray>().set_available(true);
            crate::note!("Tray icon ready");
            Ok(Self { icon, items })
        }

        fn build(app: &AppHandle) -> tauri::Result<(TrayIcon, Vec<Option<MenuItem<Wry>>>)> {
            let entries = menu(&Now::default());
            let actions: Vec<Option<Action>> = entries.iter().map(|e| e.as_ref().and_then(|e| e.action)).collect();
            let list = Menu::new(app)?;
            let mut items = Vec::new();
            for (i, entry) in entries.iter().enumerate() {
                match entry {
                    None => {
                        list.append(&PredefinedMenuItem::separator(app)?)?;
                        items.push(None);
                    }
                    Some(e) => {
                        let item = MenuItem::with_id(app, format!("tray-{i}"), &e.label, e.enabled, None::<&str>)?;
                        list.append(&item)?;
                        items.push(Some(item));
                    }
                }
            }
            let icon = TrayIconBuilder::with_id("main")
                .icon(tauri::include_image!("icons/64x64.png"))
                .tooltip(NAME)
                .menu(&list)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| {
                    let at = event.id.as_ref().strip_prefix("tray-").and_then(|i| i.parse::<usize>().ok());
                    if let Some(action) = at.and_then(|i| actions.get(i).copied().flatten()) {
                        run(app, action);
                    }
                })
                .on_tray_icon_event(|icon, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        toggle(icon.app_handle());
                    }
                })
                .build(app)?;
            Ok((icon, items))
        }

        pub fn update(&self, now: &Now) {
            for (item, entry) in self.items.iter().zip(menu(now)) {
                if let (Some(item), Some(entry)) = (item, entry) {
                    let _ = item.set_text(&entry.label);
                    let _ = item.set_enabled(entry.enabled);
                }
            }
            let tip = if now.song.is_empty() { NAME.to_string() } else { format!("{}\n{NAME}", now.song) };
            let _ = self.icon.set_tooltip(Some(tip));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(title: &str, artist: &str, status: &str, ad: bool) -> PlayerState {
        PlayerState { title: title.into(), artist: artist.into(), status: status.into(), ad, available: true, ..Default::default() }
    }

    /// "label" when it can be clicked, "(label)" when not.
    fn labels(now: &Now) -> Vec<String> {
        menu(now).into_iter().flatten().map(|e| if e.enabled { e.label } else { format!("({})", e.label) }).collect()
    }

    #[test]
    fn menu_follows_the_player() {
        let song = Now::of(&state("Title", "Artist", "Playing", false));
        assert_eq!(labels(&song)[..4], ["(Title – Artist)", "Pause", "Previous", "Next"]);
        let paused = Now::of(&state("Title", "", "Paused", false));
        assert_eq!(labels(&paused)[..2], ["(Title)", "Play"]);
        let ad = Now::of(&state("Buy this", "Shop", "Playing", true));
        assert_eq!(labels(&ad)[..4], ["(Ad)", "Pause", "(Previous)", "(Next)"]);
        let nothing = Now::of(&PlayerState::default());
        assert_eq!(labels(&nothing)[..4], ["(Nothing playing)", "(Play)", "(Previous)", "(Next)"]);
        assert_eq!(labels(&nothing).last().unwrap(), "Quit");
    }

    #[test]
    fn long_and_odd_titles_fit() {
        assert_eq!(short(&"é".repeat(60)).chars().count(), 60);
        assert!(short(&"é".repeat(61)).ends_with('…') && short(&"é".repeat(61)).chars().count() == 60);
        assert_eq!(short("a\nb"), "a b");
        let key = Now { song: format!("a{ACCESS_KEY}b"), ..Default::default() };
        assert_eq!(labels(&key)[0], format!("(a{ACCESS_KEY}{ACCESS_KEY}b)"));
    }
}
