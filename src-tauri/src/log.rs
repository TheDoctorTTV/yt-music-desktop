//! Logging. Release builds only print warnings. Debug builds (built with
//! `--features debug-page`, see Docs.md) also print `info!`/`debug!` lines,
//! keep the last lines in memory and stream them to the Debug page's console.
//! With the Debug page's "Save the log to a file" on, they're also written
//! to `<cache folder>/logs/`, one file per run (the last 10 are kept).

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter};

/// True in debug builds: shows the Debug page and turns on full logging.
pub const DEBUG_BUILD: bool = cfg!(feature = "debug-page");

const KEEP_LINES: usize = 2000;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static APP: OnceLock<AppHandle> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();
/// The log file being written, when saving is on.
static FILE: Mutex<Option<(PathBuf, File)>> = Mutex::new(None);
/// This run's file name: the time it started.
static RUN_NAME: OnceLock<String> = OnceLock::new();
const KEEP_FILES: usize = 10;

/// Starts the log's clock. Called first thing in main(), so every line's
/// time is seconds since the process started.
pub fn init() {
    START.get_or_init(Instant::now);
}

/// Lets log lines reach the Debug page once the app is running.
pub fn attach(app: AppHandle) {
    START.get_or_init(Instant::now);
    let _ = APP.set(app);
}

pub fn write(level: &str, message: String) {
    let elapsed = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    let line = format!("{elapsed:>9.3} {level:<5} {message}");
    eprintln!("{line}");
    if !DEBUG_BUILD {
        return;
    }
    {
        let mut lines = LINES.lock().unwrap();
        if lines.len() >= KEEP_LINES {
            lines.pop_front();
        }
        lines.push_back(line.clone());
    }
    if let Some((_, file)) = FILE.lock().unwrap().as_mut() {
        let _ = writeln!(file, "{line}");
    }
    if let Some(app) = APP.get() {
        let _ = app.emit_to("main", "log-line", line);
    }
}

/// Saves the log to `dir` (the cache folder's `logs`), or stops (None).
/// Starting writes the lines kept so far first, so the file has the whole
/// run. Debug builds only.
pub fn save_to(dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let mut slot = FILE.lock().unwrap();
    let Some(dir) = dir.filter(|_| DEBUG_BUILD) else {
        *slot = None;
        return Ok(None);
    };
    if let Some((path, _)) = slot.as_ref() {
        return Ok(Some(path.clone()));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't create {}: {e}", dir.display()))?;
    let name = RUN_NAME.get_or_init(|| format!("ytmd-{}.log", timestamp(SystemTime::now())));
    let path = dir.join(name);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("Can't write {}: {e}", path.display()))?;
    if file.metadata().map(|m| m.len() == 0).unwrap_or(true) {
        for line in LINES.lock().unwrap().iter() {
            let _ = writeln!(file, "{line}");
        }
    }
    *slot = Some((path.clone(), file));
    drop(slot);
    prune(dir);
    Ok(Some(path))
}

/// The file the log is being saved to, if it is.
pub fn file() -> Option<PathBuf> {
    FILE.lock().unwrap().as_ref().map(|(p, _)| p.clone())
}

/// Keeps the newest KEEP_FILES logs (names sort by time).
fn prune(dir: &Path) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut logs: Vec<PathBuf> = read
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ytmd-") && n.ends_with(".log")))
        .collect();
    logs.sort();
    let extra = logs.len().saturating_sub(KEEP_FILES);
    for old in logs.into_iter().take(extra) {
        let _ = std::fs::remove_file(old);
    }
}

/// "2026-12-21_21-29-01" (UTC), for file names that sort by time.
fn timestamp(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}_{:02}-{:02}-{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// The lines kept so far (debug builds only), oldest first.
pub fn lines() -> Vec<String> {
    LINES.lock().unwrap().iter().cloned().collect()
}

/// Detail for the Debug page. Compiled out of release builds.
#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => {
        if $crate::log::DEBUG_BUILD {
            $crate::log::write("DEBUG", format!($($arg)*));
        }
    };
}

/// Normal events (startup, sign-in, page loads). Debug builds only.
#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => {
        if $crate::log::DEBUG_BUILD {
            $crate::log::write("INFO", format!($($arg)*));
        }
    };
}

/// Problems. Always printed, in every build.
#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => {
        $crate::log::write("WARN", format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn file_names_carry_the_date() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01_00-00-00");
        // 2026-12-21 21:29:01 UTC
        assert_eq!(timestamp(UNIX_EPOCH + Duration::from_secs(1_797_888_541)), "2026-12-21_21-29-01");
        // A leap day.
        assert_eq!(timestamp(UNIX_EPOCH + Duration::from_secs(951_782_400)), "2000-02-29_00-00-00");
    }
}
