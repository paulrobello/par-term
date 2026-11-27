//! The crate's typed error enum (QA-105).
//!
//! Public fallible functions return [`Result<_, ScriptError>`] so callers can
//! match on the failure kind instead of parsing prose. `Display` still renders
//! the same user-facing sentences the previous `String` errors carried, so
//! surfaces that print the error verbatim (the `par-term plugin` CLI and the
//! Settings UI) keep their wording.

/// A scripting-layer failure, classified by kind.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScriptError {
    /// A `git` subprocess failed, timed out, or produced unusable output
    /// (plugin add / update / remove).
    #[error("{operation} failed: {message}")]
    Git {
        /// The git operation that failed, e.g. `git clone` or `git fetch`.
        operation: String,
        /// The exit status or transport detail git reported.
        message: String,
    },
    /// A plugin manifest or plugin directory failed validation.
    #[error("{0}")]
    Manifest(String),
    /// A script process could not be spawned or communicated with.
    #[error("{0}")]
    Process(String),
    /// Anything the crate does not classify; carries the user-facing text.
    #[error("{0}")]
    Other(String),
}

impl ScriptError {
    /// Build the [`ScriptError::Git`] variant for one git step.
    pub fn git(operation: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Git {
            operation: operation.into(),
            message: message.into(),
        }
    }

    /// Wrap an unclassified message (the historical `String` error).
    pub fn other(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }
}

/// The historical `String` errors become [`ScriptError::Other`] unchanged, so
/// internal helpers that return `Result<_, String>` keep working behind `?`
/// at the public boundary.
impl From<String> for ScriptError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}
