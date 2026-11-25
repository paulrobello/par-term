//! Per-frame render decisions.
//!
//! Distinct from `DebugState`: everything here **drives rendering**. `cache_hit`
//! gates the GPU cell upload, URL detection, and the cache flush, so it must not
//! live alongside the F3 overlay's timing metrics where a future
//! "compile the FPS overlay out" change would take rendering with it.

/// Rendering decisions for the current frame.
#[derive(Default)]
pub(crate) struct FrameState {
    /// Whether this frame reused the cached cell buffer (no new terminal output).
    /// Gates renderer updates, URL detection, and the tab cache flush.
    pub(crate) cache_hit: bool,
}

impl FrameState {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}
