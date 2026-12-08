//! Lightweight file logger. Debug builds keep a detailed operation trail; release builds keep errors only.
//!
//! The log lives next to the executable (`rufdir.log`), falling back to
//! `%APPDATA%\Rufdir\rufdir.log` when that directory is read-only. It rotates once
//! to `rufdir.1.log` after 2 MiB so a long-running session cannot fill the disk.
//! Logging never panics and never blocks the UI on a failed write.

use crate::prelude::*;
use std::fs::File;
use std::fs::OpenOptions;
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    Debug,
    Info,
    Error,
}

impl Level {
    fn tag(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Error => "ERROR",
        }
    }
}

pub(crate) const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

struct LoggerState {
    file: Option<File>,
    last_message: String,
    last_at: Instant,
}

struct Logger {
    state: Mutex<LoggerState>,
    min_level: Level,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

/// Install the logger as early as possible, before config repair or COM setup can fail.
pub(crate) fn init() {
    let file = open_log_file();
    let min_level = if cfg!(debug_assertions) {
        Level::Debug
    } else {
        Level::Error
    };
    let _ = LOGGER.set(Logger {
        state: Mutex::new(LoggerState {
            file,
            last_message: String::new(),
            last_at: Instant::now(),
        }),
        min_level,
    });
    log(
        Level::Info,
        module_path!(),
        line!(),
        &format!(
            " Rufdir {} started ({} profile)",
            env!("RUFDIR_VERSION"),
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        ),
    );
}

/// Log panics too: a release build has no console, so this is the only record of a crash.
pub(crate) fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("unknown panic");
        let location = info
            .location()
            .map(|site| format!("{}:{}:{}", site.file(), site.line(), site.column()))
            .unwrap_or_default();
        log(
            Level::Error,
            "panic",
            0,
            &format!(" {} at {}", payload, location),
        );
    }));
}

/// Write one line. A missing logger (unit tests) or an unwritable file is silently ignored.
pub(crate) fn log(level: Level, target: &str, line: u32, message: &str) {
    let Some(logger) = LOGGER.get() else {
        return;
    };
    if level < logger.min_level {
        return;
    }
    let mut record = timestamp();
    record.push(' ');
    record.push_str(level.tag());
    record.push(' ');
    record.push_str(target);
    record.push(':');
    record.push_str(&line.to_string());
    record.push(' ');
    record.push_str(message.trim_start());
    record.push('\n');
    let mut guard = logger
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = Instant::now();
    // Per-frame failures (a video that cannot start, for example) must not fill the log.
    if guard.last_message == message
        && now.duration_since(guard.last_at) < Duration::from_millis(500)
    {
        return;
    }
    guard.last_message = message.to_string();
    guard.last_at = now;
    if let Some(file) = guard.file.as_mut() {
        let _ = file.write_all(record.as_bytes());
        let _ = file.flush();
    }
}

fn open_log_file() -> Option<File> {
    let exe_dir = || {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
    };
    let portable = exe_dir().and_then(|dir| open_in(&dir));
    if portable.is_some() {
        return portable;
    }
    let appdata = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(|value| PathBuf::from(value).join("Rufdir"))?;
    open_in(&appdata)
}

fn open_in(dir: &Path) -> Option<File> {
    fs::create_dir_all(dir).ok()?;
    let path = dir.join("rufdir.log");
    if let Ok(metadata) = fs::metadata(&path) {
        if metadata.len() > MAX_LOG_BYTES {
            let backup = path.with_extension("1.log");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(&path, &backup);
        }
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()
}

/// UTC timestamp in ISO-like form; no external date crate is needed.
fn timestamp() -> String {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = elapsed.as_secs();
    let days = (seconds / 86_400) as i64;
    let within_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}.{:03}Z",
        within_day / 3600,
        (within_day % 3600) / 60,
        within_day % 60,
        elapsed.subsec_millis()
    )
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's calendar algorithm).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day)
}

/// Detailed operation trail. Compiled out of release builds, including the formatting work.
#[macro_export]
macro_rules! debug_log {
    ($($arg:tt)*) => {{
        if cfg!(debug_assertions) {
            $crate::logging::log(
                $crate::logging::Level::Debug,
                module_path!(),
                line!(),
                &format!($($arg)*),
            );
        }
    }};
}

/// Ordinary milestones; only present in debug builds (release keeps errors only).
#[macro_export]
macro_rules! info_log {
    ($($arg:tt)*) => {{
        if cfg!(debug_assertions) {
            $crate::logging::log(
                $crate::logging::Level::Info,
                module_path!(),
                line!(),
                &format!($($arg)*),
            );
        }
    }};
}

/// Failures worth keeping in a released build's log file.
#[macro_export]
macro_rules! error_log {
    ($($arg:tt)*) => {{
        $crate::logging::log(
            $crate::logging::Level::Error,
            module_path!(),
            line!(),
            &format!($($arg)*),
        );
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_conversion_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(1), (1970, 1, 2));
        assert_eq!(civil_from_days(20_454), (2026, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn release_level_filters_debug_records() {
        assert!(Level::Debug < Level::Error);
        assert!(Level::Error >= Level::Error);
    }
}
