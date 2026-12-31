//! Start with the system. The system's own entry is the setting: nothing is
//! kept in settings.json, so the switch also shows when it was turned off in
//! the desktop's settings or Task Manager.
//!
//!   Linux    ~/.config/autostart/net.thedoctorttv.ytmusicdesktop.desktop
//!   Windows  HKCU\Software\Microsoft\Windows\CurrentVersion\Run

use std::path::PathBuf;

use tauri::AppHandle;

/// On the entry's command line, to tell a start at login from the user
/// opening the app.
pub const ARG: &str = "--autostart";

pub fn at_login() -> bool {
    std::env::args().skip(1).any(|arg| arg == ARG)
}

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Can't find this app's program: {e}"))
}

/// Points an entry that's on at this copy, in case the program was moved.
/// Not in development and debug builds: they'd put themselves there.
pub fn refresh(app: &AppHandle) {
    if cfg!(debug_assertions) || crate::log::DEBUG_BUILD || !is_on(app) {
        return;
    }
    if let Err(e) = set(app, true) {
        crate::warn!("Start with the system: {e}");
    }
}

#[cfg(target_os = "linux")]
fn file(app: &AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    let dir = app.path().config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("autostart/net.thedoctorttv.ytmusicdesktop.desktop"))
}

#[cfg(target_os = "linux")]
pub fn is_on(app: &AppHandle) -> bool {
    file(app).ok().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|entry| enabled(&entry))
}

/// Desktops switch an entry off by adding one of these to it.
#[cfg(target_os = "linux")]
fn enabled(entry: &str) -> bool {
    !entry.lines().any(|line| {
        let line = line.replace(' ', "").to_ascii_lowercase();
        line == "hidden=true" || line == "x-gnome-autostart-enabled=false"
    })
}

#[cfg(target_os = "linux")]
pub fn set(app: &AppHandle, on: bool) -> Result<(), String> {
    let file = file(app)?;
    if !on {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Couldn't remove {}: {e}", file.display())),
            _ => {
                crate::note!("Start with the system: off");
                Ok(())
            }
        };
    }
    let path = exe()?;
    let entry = entry(path.to_str().ok_or("The app's path isn't valid UTF-8")?)?;
    if std::fs::read_to_string(&file).is_ok_and(|old| old == entry) {
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    }
    std::fs::write(&file, entry).map_err(|e| format!("Couldn't write {}: {e}", file.display()))?;
    crate::note!("Start with the system: on, with {}", path.display());
    Ok(())
}

#[cfg(target_os = "linux")]
fn entry(path: &str) -> Result<String, String> {
    // Exec quoting: " ` $ \ get a backslash inside the quotes, and the file
    // format then doubles every backslash.
    let mut exec = String::new();
    for c in path.chars() {
        match c {
            '\n' | '\r' | '\t' => return Err("The app's path has a character a startup entry can't hold".into()),
            '"' | '`' | '$' => {
                exec.push_str("\\\\");
                exec.push(c);
            }
            '\\' => exec.push_str("\\\\\\\\"),
            '%' => exec.push_str("%%"),
            _ => exec.push(c),
        }
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=YouTube Music Desktop\nExec=\"{exec}\" {ARG}\n\
         Icon=net.thedoctorttv.ytmusicdesktop\nTerminal=false\n"
    ))
}

#[cfg(windows)]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager notes which entries it switched off.
#[cfg(windows)]
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
#[cfg(windows)]
const VALUE: &str = "YouTube Music Desktop";

#[cfg(windows)]
pub fn is_on(_app: &AppHandle) -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let there = user.open_subkey(RUN).and_then(|key| key.get_value::<String, _>(VALUE)).is_ok();
    // An odd first byte means switched off.
    let off = user
        .open_subkey(APPROVED)
        .and_then(|key| key.get_raw_value(VALUE))
        .is_ok_and(|value| value.bytes.first().is_some_and(|b| b % 2 == 1));
    there && !off
}

#[cfg(windows)]
pub fn set(_app: &AppHandle, on: bool) -> Result<(), String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let (run, _) = user.create_subkey(RUN).map_err(|e| format!("Couldn't open the startup list: {e}"))?;
    if on {
        let command = format!("\"{}\" {ARG}", exe()?.display());
        run.set_value(VALUE, &command).map_err(|e| format!("Couldn't add the startup entry: {e}"))?;
    } else if let Err(e) = run.delete_value(VALUE) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(format!("Couldn't remove the startup entry: {e}"));
        }
    }
    // Task Manager's note would still keep it off.
    if let Ok((approved, _)) = user.create_subkey(APPROVED) {
        let _ = approved.delete_value(VALUE);
    }
    crate::note!("Start with the system: {}", if on { "on" } else { "off" });
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn entry_quotes_the_path() {
        let text = entry("/opt/my $app/100%\\x").unwrap();
        assert!(text.contains("Exec=\"/opt/my \\\\$app/100%%\\\\\\\\x\" --autostart\n"), "{text}");
        assert!(entry("/a\nb").is_err());
        assert!(enabled(&text));
    }

    #[test]
    fn desktops_can_switch_it_off() {
        assert!(!enabled("[Desktop Entry]\nHidden=true\n"));
        assert!(!enabled("[Desktop Entry]\nX-GNOME-Autostart-enabled = false\n"));
        assert!(enabled("[Desktop Entry]\nHidden=false\n"));
    }
}
