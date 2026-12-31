//! Logging, in two depths:
//!
//!   release builds  `note!` (essential events) and `warn!` (problems),
//!                   printed live on the terminal (stderr) and kept in
//!                   memory: the last 100 lines, or the whole run while the
//!                   Debug page is on, which can save them where the user
//!                   picks. Anonymous: tokens, cookies, email addresses and
//!                   the home folder are taken out, and songs and playlists
//!                   are only numbered (`private`).
//!   debug builds    everything (`debug!`, `info!` too), on the terminal and
//!                   the Debug page's console; to the same file when "Save
//!                   the log to a file" is on (the last 10 files are kept,
//!                   each at most 10 MB). Only secrets (cookies, the sign-in
//!                   header) are taken out.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use regex::Regex;
use tauri::{AppHandle, Emitter, Url};

/// True in debug builds: shows the Debug page and turns on full logging.
pub const DEBUG_BUILD: bool = cfg!(feature = "debug-page");

/// Lines kept in memory while the Debug page is off.
const KEEP_OFF: usize = 100;
/// And while it's on: the whole run. The limit is only there so that a plugin
/// that never stops logging can't fill the memory.
const KEEP_ON: usize = 50_000;

/// The user turned the Debug page on (release builds).
static PAGE: AtomicBool = AtomicBool::new(false);
/// Lines that made room for newer ones.
static DROPPED: AtomicUsize = AtomicUsize::new(0);

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static APP: OnceLock<AppHandle> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();
/// The log file being written, when saving is on.
static FILE: Mutex<Option<(PathBuf, File)>> = Mutex::new(None);
/// This run's file name: the time it started.
static RUN_NAME: OnceLock<String> = OnceLock::new();
const KEEP_FILES: usize = 10;
/// A log file stops growing here (a runaway loop can't fill the disk).
const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
static WRITTEN: Mutex<u64> = Mutex::new(0);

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

/// There's a Debug page: always in debug builds, else once it's turned on.
pub fn page_on() -> bool {
    DEBUG_BUILD || PAGE.load(Ordering::SeqCst)
}

/// The Debug page was turned on or off, or was on when the app last closed.
pub fn set_page(on: bool) {
    PAGE.store(on, Ordering::SeqCst);
    trim(&mut LINES.lock().unwrap());
}

fn trim(lines: &mut VecDeque<String>) {
    let extra = lines.len().saturating_sub(if page_on() { KEEP_ON } else { KEEP_OFF });
    if extra > 0 {
        lines.drain(..extra);
        DROPPED.fetch_add(extra, Ordering::SeqCst);
    }
}

pub fn write(level: &str, message: String) {
    let elapsed = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    let line = redact(&format!("{elapsed:>9.3} {level:<5} {message}"), !DEBUG_BUILD);
    eprintln!("{line}");
    {
        let mut lines = LINES.lock().unwrap();
        lines.push_back(line.clone());
        trim(&mut lines);
    }
    if let Some((_, file)) = FILE.lock().unwrap().as_mut() {
        let mut written = WRITTEN.lock().unwrap();
        if *written < MAX_FILE_BYTES {
            *written += line.len() as u64 + 1;
            let _ = writeln!(file, "{line}");
            if *written >= MAX_FILE_BYTES {
                let _ = writeln!(file, "(log file full at 10 MB; the rest of this run isn't saved)");
            }
        }
    }
    if page_on() {
        if let Some(app) = APP.get() {
            let _ = app.emit_to("main", "log-line", line);
        }
    }
}

/// Takes secrets out of a log line. Always: cookies and the sign-in header.
/// `full` (release builds) also: long tokens (continuation, feedback and
/// visitor tokens), email addresses, and the home folder's path.
pub fn redact(line: &str, full: bool) -> String {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(SAPISIDHASH|SAPISID1PHASH|SAPISID3PHASH)\s+\S+|\b((?:__Secure-|__Host-)?(?:[0-9]P)?(?:SAPISID|APISID|SSID|HSID|SID|PSID\w*|PSIDTS|PSIDCC|SIDCC|LOGIN_INFO|LSID|OSID|NID))=[^;\s]+").unwrap()
    });
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9_\-%=+/]{40,}").unwrap());
    static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+").unwrap());
    static HOME: LazyLock<Option<String>> = LazyLock::new(|| {
        std::env::var("HOME").ok().or_else(|| std::env::var("USERPROFILE").ok()).filter(|h| h.len() > 1)
    });
    let mut out = SECRET
        .replace_all(line, |c: &regex::Captures| match (c.get(1), c.get(2)) {
            (Some(kind), _) => format!("{} [redacted]", kind.as_str()),
            (_, Some(name)) => format!("{}=[redacted]", name.as_str()),
            _ => "[redacted]".into(),
        })
        .into_owned();
    if full {
        if let Some(home) = HOME.as_deref() {
            out = out.replace(home, "~");
        }
        out = EMAIL.replace_all(&out, "[email]").into_owned();
        // Names like MUSIC_DYNAMIC_QUEUE aren't tokens, however long.
        let name = |t: &str| t.chars().all(|c| c.is_ascii_uppercase() || c == '_');
        out = TOKEN
            .replace_all(&out, |c: &regex::Captures| if name(&c[0]) { c[0].to_string() } else { "[token]".into() })
            .into_owned();
    }
    out
}

/// A song, playlist or page for the log. Debug builds show its ID; in release
/// builds each one only gets a number for this run ("song #2"), so the log
/// can be followed without showing what someone listens to.
pub fn private(kind: &'static str, id: &str) -> String {
    if DEBUG_BUILD {
        format!("{kind} {id}")
    } else {
        format!("{kind} #{}", number(kind, id))
    }
}

fn number(kind: &'static str, id: &str) -> usize {
    static SEEN: LazyLock<Mutex<HashMap<&'static str, HashMap<String, usize>>>> = LazyLock::new(Mutex::default);
    let mut seen = SEEN.lock().unwrap();
    let ids = seen.entry(kind).or_default();
    let next = ids.len() + 1;
    *ids.entry(id.to_string()).or_insert(next)
}

/// A web address for the log. Release builds leave out what could say who or
/// what it's about: only the site and the kind of page are left.
pub fn address(url: &Url) -> String {
    if DEBUG_BUILD {
        url.to_string()
    } else {
        short_address(url)
    }
}

fn short_address(url: &Url) -> String {
    let site = url.host_str().unwrap_or("(local)");
    let kind = url.path_segments().and_then(|mut parts| parts.next()).unwrap_or_default();
    let known = kind.len() <= 24 && kind.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    format!("{site}/{}", if known { kind } else { "…" })
}

/// Saves the log to `dir` (the cache folder's `logs`), or stops (None).
/// Starting writes the lines kept so far first, so the file has the whole
/// run. Debug builds only (app.rs calls it when switched on).
pub fn save_to(dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let mut slot = FILE.lock().unwrap();
    let Some(dir) = dir else {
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
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        for line in LINES.lock().unwrap().iter() {
            let _ = writeln!(file, "{line}");
        }
    }
    *WRITTEN.lock().unwrap() = file.metadata().map(|m| m.len()).unwrap_or(size);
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

/// The last `limit` lines kept so far, oldest first.
pub fn lines(limit: usize) -> Vec<String> {
    let lines = LINES.lock().unwrap();
    lines.iter().skip(lines.len().saturating_sub(limit)).cloned().collect()
}

/// The whole log for a file: when it was saved, then every line kept.
pub fn text() -> String {
    let mut text = format!("YouTube Music Desktop {}, log saved {} UTC\n", env!("CARGO_PKG_VERSION"), timestamp(SystemTime::now()));
    match DROPPED.load(Ordering::SeqCst) {
        0 => {}
        n => text.push_str(&format!("({n} earlier lines weren't kept)\n")),
    }
    for line in lines(usize::MAX) {
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// The name to suggest for that file.
pub fn file_name() -> String {
    format!("youtube-music-desktop-{}.log", timestamp(SystemTime::now()))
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

/// Essential events, in every build (the release log): start-up and the
/// system, the engine's state, sign-in (never who), songs, update checks,
/// what was chosen. Nothing secret: it's redacted anyway in release builds.
#[macro_export]
macro_rules! note {
    ($($arg:tt)*) => {
        $crate::log::write("INFO", format!($($arg)*))
    };
}

/// More detailed events (timings, choices). Debug builds only.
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
    fn secrets_are_taken_out() {
        let line = "Cookie: SAPISID=abc123; __Secure-3PSID=xyz; PREF=f6=1 auth SAPISIDHASH 1700_deadbeef";
        let debug = redact(line, false);
        assert!(!debug.contains("abc123") && !debug.contains("xyz") && !debug.contains("deadbeef"));
        assert!(debug.contains("PREF=f6=1"));
        let release = redact("continuation 4qmFsgKlAhIMRkVtdXNpY19ob21lGpQCQ0FONnlnRkhUVE40 for me@example.com", true);
        assert!(release.contains("[token]") && release.contains("[email]") && !release.contains("example.com"));
        // Debug builds keep tokens (they help following a request).
        assert!(redact("continuation 4qmFsgKlAhIMRkVtdXNpY19ob21lGpQCQ0FONnlnRkhUVE40", false).contains("4qmF"));
    }

    #[test]
    fn long_names_stay_readable() {
        let name = "ENABLE_CROSS_DEVICE_QUEUE_RESTORATION_ON_SHARED_DEVICE";
        assert!(redact(name, true).contains(name));
    }

    #[test]
    fn songs_are_numbered_and_addresses_cut() {
        assert_eq!((number("song", "a"), number("song", "b"), number("song", "a")), (1, 2, 1));
        assert_eq!(number("playlist", "b"), 1);
        let short = |url: &str| short_address(&Url::parse(url).unwrap());
        assert_eq!(short("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=PLme"), "music.youtube.com/watch");
        assert_eq!(short("https://music.youtube.com/"), "music.youtube.com/");
        assert_eq!(short("https://music.youtube.com/@someone"), "music.youtube.com/…");
        assert_eq!(short("https://music.youtube.com/channel/UCabc"), "music.youtube.com/channel");
    }

    #[test]
    fn the_page_decides_how_much_is_kept() {
        let mut lines: VecDeque<String> = (0..KEEP_OFF + 5).map(|n| n.to_string()).collect();
        trim(&mut lines);
        // Debug builds always keep everything.
        let first = if DEBUG_BUILD { "0" } else { "5" };
        assert_eq!(lines.front().map(String::as_str), Some(first));
    }

    #[test]
    fn file_names_carry_the_date() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01_00-00-00");
        // 2026-12-21 21:29:01 UTC
        assert_eq!(timestamp(UNIX_EPOCH + Duration::from_secs(1_797_888_541)), "2026-12-21_21-29-01");
        // A leap day.
        assert_eq!(timestamp(UNIX_EPOCH + Duration::from_secs(951_782_400)), "2000-02-29_00-00-00");
    }
}
