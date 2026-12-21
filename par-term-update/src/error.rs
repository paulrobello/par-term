//! Typed update errors (update-05).
//!
//! Everything else in this crate reports failures as `String`; that is fine for
//! the GUI paths but leaves a CLI unable to tell a runtime update failure from
//! a usage error. This module gives the network layer a distinguishable type so
//! a CLI exit-code mapping can route [`UpdateError::Network`] to the runtime
//! exit code (1) instead of clap's usage code (2).
//!
//! The par-mux `update` CLI (which shells out to its own curl) lives in the
//! core repository and must map this type — or the stable
//! `"update network failure"` display marker — to exit 1 there.

use std::fmt;

/// A failure of one step of the update flow, classified for exit-code mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// A network/transport failure during a named step ("metadata fetch" or
    /// "download"). This is the variant a CLI must report with the runtime
    /// exit code, never the usage exit code.
    Network {
        /// Which step of the update flow failed.
        step: &'static str,
        /// The URL the step targeted, already redacted.
        url: String,
        /// The underlying transport error text.
        source: String,
    },
    /// Any other update failure.
    Other(String),
}

impl UpdateError {
    /// Build a [`UpdateError::Network`], redacting the URL.
    pub fn network(step: &'static str, url: &str, source: String) -> Self {
        Self::Network {
            step,
            url: crate::http::redact_url(url),
            source,
        }
    }

    /// True when the failure was network/transport — the class a CLI maps to
    /// the runtime exit code rather than the usage exit code.
    pub fn is_network(&self) -> bool {
        matches!(self, Self::Network { .. })
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network { step, url, source } => {
                write!(
                    f,
                    "update network failure during {step} from {url}: {source}"
                )
            }
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for UpdateError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// update-05: a network failure must be distinguishable from every other
    /// update failure, and its display text must carry a stable marker a CLI
    /// can grep when it only ever sees the message as a String.
    #[test]
    fn pt041_network_error_is_distinguishable() {
        let err = UpdateError::network(
            "metadata fetch",
            "https://api.github.com/repos/x/y/releases/latest?q=secret",
            "could not resolve host".to_string(),
        );

        assert!(err.is_network());
        let text = err.to_string();
        assert!(
            text.contains("update network failure"),
            "stable marker missing from: {text}"
        );
        assert!(
            text.contains("metadata fetch"),
            "the failing step must be named, got: {text}"
        );
        assert!(
            !text.contains("?q=secret"),
            "query string must be redacted, got: {text}"
        );

        let other = UpdateError::Other("checksum mismatch".to_string());
        assert!(!other.is_network());
        assert_eq!(other.to_string(), "checksum mismatch");
    }
}
