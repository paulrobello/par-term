//! Minimal stderr logger for headless harness binaries.
//!
//! `log::warn!`/`log::error!` calls in the library (agent TOML parse
//! failures, SEC-003 built-in-identity override warnings) previously went
//! nowhere in the harness because nothing installed a `log` backend
//! (PT-014). This logger writes WARN and ERROR records to stderr.

use std::io::Write as _;

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let mut err = std::io::stderr().lock();
        let _ = writeln!(err, "[{}] {}", record.level(), record.args());
    }

    fn flush(&self) {}
}

/// Install the stderr logger once.
///
/// Returns `false` when another logger is already installed (e.g. a test
/// harness installed its own) — the existing one is left in place.
pub fn init_stderr_logger() -> bool {
    static LOGGER: StderrLogger = StderrLogger;
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
        true
    } else {
        false
    }
}
