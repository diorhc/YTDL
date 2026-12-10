//! Logging: the usual backend (stderr on desktop, logcat on Android) plus the
//! last few hundred lines kept in memory, so a diagnostics report can include
//! them without a log file on disk.

use std::collections::VecDeque;
use std::sync::Mutex;

const KEEP_LINES: usize = 400;

static RECENT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

fn remember(line: String) {
    if let Ok(mut recent) = RECENT.lock() {
        if recent.len() >= KEEP_LINES {
            recent.pop_front();
        }
        recent.push_back(line);
    }
}

/// The remembered lines, oldest first.
pub fn recent_lines() -> Vec<String> {
    RECENT.lock().map(|r| r.iter().cloned().collect()).unwrap_or_default()
}

/// Info and above from this app (not from every dependency).
fn worth_keeping(meta: &log::Metadata) -> bool {
    meta.level() <= log::Level::Info && meta.target().starts_with("ytdl")
}

/// The platform logger (stderr or logcat) plus the in-memory ring.
struct Logger {
    inner: Box<dyn log::Log>,
}

impl log::Log for Logger {
    fn enabled(&self, meta: &log::Metadata) -> bool {
        self.inner.enabled(meta) || worth_keeping(meta)
    }

    fn log(&self, record: &log::Record) {
        if worth_keeping(record.metadata()) {
            remember(format!(
                "{} {:<5} {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                record.level(),
                record.args()
            ));
        }
        if self.inner.enabled(record.metadata()) {
            self.inner.log(record);
        }
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

/// Installs the logger. Call once, first thing in `run`.
pub fn init() {
    #[cfg(target_os = "android")]
    let (inner, max): (Box<dyn log::Log>, log::LevelFilter) = (
        Box::new(android_logger::AndroidLogger::new(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Debug)
                .with_tag("YTDL-Rust"),
        )),
        log::LevelFilter::Debug,
    );
    #[cfg(not(target_os = "android"))]
    let (inner, max): (Box<dyn log::Log>, log::LevelFilter) = {
        let env = env_logger::Builder::from_default_env().build();
        let max = env.filter().max(log::LevelFilter::Info);
        (Box::new(env), max)
    };
    if log::set_boxed_logger(Box::new(Logger { inner })).is_ok() {
        log::set_max_level(max);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_only_the_newest_lines() {
        for i in 0..(super::KEEP_LINES + 5) {
            super::remember(format!("line {i}"));
        }
        let lines = super::recent_lines();
        assert_eq!(lines.len(), super::KEEP_LINES);
        assert_eq!(lines.last().map(String::as_str), Some(format!("line {}", super::KEEP_LINES + 4).as_str()));
    }
}
