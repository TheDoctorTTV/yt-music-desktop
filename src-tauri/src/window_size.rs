//! The main window's size, remembered in logical pixels (window-size.json
//! in the config folder).
//!
//! The window-state plugin keeps the size in physical pixels and restores
//! it before the window is on a monitor. On Wayland the scale isn't known
//! yet then (it reads as 1), so with GTK's scale 2 (KDE at 150 %) a window
//! saved as 1379×915 came back as 2758×1830 logical: far bigger than a 4K
//! screen. Logical pixels don't depend on the scale, and the window builder
//! takes them directly. The plugin still restores position, maximized and
//! fullscreen.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{Manager, Runtime, Window};

use crate::{debug, info, warn};

pub const DEFAULT: (f64, f64) = (1200.0, 800.0);
pub const MIN: (f64, f64) = (760.0, 520.0);
/// Bigger than any screen: a saved size above this is a mistake.
const MAX: (f64, f64) = (7680.0, 4320.0);
const FILE: &str = "window-size.json";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Saved {
    width: f64,
    height: f64,
}

/// The size to open the main window at.
pub fn load(dir: &Path) -> (f64, f64) {
    let path = dir.join(FILE);
    let saved = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Saved>(&b).ok());
    match saved.and_then(|s| sane(s.width, s.height)) {
        Some(size) => {
            crate::note!("Window size from {}: {}×{} (logical)", path.display(), size.0, size.1);
            size
        }
        None => {
            crate::note!("Window size: default {}×{}", DEFAULT.0, DEFAULT.1);
            DEFAULT
        }
    }
}

/// A usable size, or None (not a number, too big). Too small is raised to
/// the minimum.
fn sane(width: f64, height: f64) -> Option<(f64, f64)> {
    if !width.is_finite() || !height.is_finite() || width > MAX.0 || height > MAX.1 {
        return None;
    }
    Some((width.max(MIN.0).round(), height.max(MIN.1).round()))
}

/// Saves the main window's current size. A maximized, minimized or
/// fullscreen window keeps the size from before, so it comes back to that.
pub fn save<R: Runtime>(window: &Window<R>) {
    let Ok(dir) = window.app_handle().path().app_config_dir() else { return };
    let busy = window.is_maximized().unwrap_or(false)
        || window.is_minimized().unwrap_or(false)
        || window.is_fullscreen().unwrap_or(false);
    if busy {
        debug!("Window size not saved: maximized, minimized or fullscreen");
        return;
    }
    let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else { return };
    let logical = size.to_logical::<f64>(scale);
    let Some((width, height)) = sane(logical.width, logical.height) else {
        warn!("Window size not saved: {}×{} is out of range", logical.width, logical.height);
        return;
    };
    match write(&dir.join(FILE), Saved { width, height }) {
        Ok(()) => info!("Window size saved: {width}×{height} logical ({}×{} at scale {scale})", size.width, size.height),
        Err(e) => warn!("Couldn't save the window size: {e}"),
    }
}

/// Written to a temporary file first, so a crash can't leave half a file.
fn write(path: &PathBuf, saved: Saved) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.part");
    std::fs::write(&temp, serde_json::to_vec_pretty(&saved).unwrap_or_default())?;
    std::fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_checked() {
        assert_eq!(sane(1379.4, 915.0), Some((1379.0, 915.0)));
        assert_eq!(sane(300.0, 200.0), Some(MIN));
        assert_eq!(sane(9000.0, 800.0), None);
        assert_eq!(sane(f64::NAN, 800.0), None);
    }

    #[test]
    fn a_missing_or_broken_file_gives_the_default() {
        let dir = std::env::temp_dir().join(format!("ytmd-window-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), DEFAULT);
        std::fs::write(dir.join(FILE), b"not json").unwrap();
        assert_eq!(load(&dir), DEFAULT);
        write(&dir.join(FILE), Saved { width: 1400.0, height: 900.0 }).unwrap();
        assert_eq!(load(&dir), (1400.0, 900.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
