//! Logging. Release builds only print warnings. Debug builds (built with
//! `--features debug-page`, see Docs.md) also print `info!`/`debug!` lines,
//! keep the last lines in memory and stream them to the Debug page's console.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use tauri::{AppHandle, Emitter};

/// True in debug builds: shows the Debug page and turns on full logging.
pub const DEBUG_BUILD: bool = cfg!(feature = "debug-page");

const KEEP_LINES: usize = 2000;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static APP: OnceLock<AppHandle> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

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
    if let Some(app) = APP.get() {
        let _ = app.emit_to("main", "log-line", line);
    }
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
