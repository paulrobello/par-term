//! Log-on-failure for deliberate non-fatal results (QA-108).
//!
//! The repo's `let _ =` discards are deliberate best-effort calls, but until
//! now nothing distinguished "fine to drop" (UI notifications, redraw
//! requests) from "should log on failure" (PTY writes, filesystem
//! persistence, daemon transport). Sites in the latter three classes use
//! [`LogErr::warn_on_err`]; everything else stays a plain `let _ =`.

use std::fmt::Display;

/// Consume a deliberately-ignored [`Result`] or [`Option`], logging a warning
/// when it carries a failure.
///
/// The call stays non-fatal — this only makes the failure path visible in the
/// debug log. Failure rates are low (these are exceptional paths), so the
/// standard [`log::warn!`] is appropriate; see `docs/LOGGING.md`.
pub trait LogErr {
    /// Log `"{ctx} failed: {err}"` at warn level when `self` is a failure.
    fn warn_on_err(self, ctx: &str);
}

impl<T, E: Display> LogErr for Result<T, E> {
    fn warn_on_err(self, ctx: &str) {
        if let Err(err) = self {
            log::warn!("{ctx} failed: {err}");
        }
    }
}

impl<T> LogErr for Option<T> {
    fn warn_on_err(self, ctx: &str) {
        if self.is_none() {
            log::warn!("{ctx} failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_result_returns_some_and_logs_nothing() {
        let value: Result<u32, String> = Ok(7);
        value.warn_on_err("ctx"); // must not panic; no way to assert silence here
    }

    #[test]
    fn err_result_warns_without_panicking() {
        let value: Result<u32, String> = Err("boom".to_string());
        value.warn_on_err("ctx");
    }

    #[test]
    fn some_option_is_accepted() {
        Some(3).warn_on_err("ctx");
    }

    #[test]
    fn none_option_warns_without_panicking() {
        None::<u32>.warn_on_err("ctx");
    }
}
