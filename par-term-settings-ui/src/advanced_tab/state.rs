//! Per-tab state for the Advanced tab.

/// Preferences import/export form state.
#[derive(Debug, Default)]
pub struct AdvancedTabState {
    /// Temporary URL for import-from-URL feature
    pub temp_import_url: String,
    /// Status message for import/export operations
    pub import_export_status: Option<String>,
    /// Whether the import/export status is an error (true) or success (false)
    pub import_export_is_error: bool,
    /// The anti-idle picker is on "Custom" even though the value matches a
    /// named character (the user is typing one in).
    pub anti_idle_custom_code: bool,
    /// In-flight import-from-URL fetch (QA-104): the worker thread's channel
    /// carrying `(mode, Result<body, error>)`. `Some` while a fetch runs.
    pub(crate) import_fetch_receiver: Option<
        std::sync::mpsc::Receiver<(
            crate::advanced_tab::import_export::ImportMode,
            Result<String, String>,
        )>,
    >,
}
