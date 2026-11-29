use crate::config::Cell;
use crate::selection::Selection;
use par_term_terminal::TerminalFrameSnapshot;
use std::sync::Arc;

/// Cached overlay decoration for the focused pane. A new cell owner is
/// published whenever an input changes, so the GPU slot cache can reuse it.
#[derive(Default)]
pub(crate) struct PaneOverlayCache {
    pub(crate) source: std::sync::Weak<Vec<Cell>>,
    pub(crate) decorated: Arc<Vec<Cell>>,
    pub(crate) search: Vec<crate::search::SearchMatch>,
    pub(crate) urls: Vec<crate::url_detection::DetectedUrl>,
    pub(crate) params: Option<PaneOverlayParams>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PaneOverlayParams {
    pub(crate) grid: (usize, usize),
    pub(crate) scroll_offset: usize,
    pub(crate) scrollback_len: usize,
    pub(crate) current_match: usize,
    pub(crate) search_color: [u8; 4],
    pub(crate) current_search_color: [u8; 4],
    pub(crate) url_scroll_offset: usize,
    pub(crate) hovered_bounds: Option<(usize, usize, usize)>,
    pub(crate) url_color: [u8; 4],
    pub(crate) url_do_color: bool,
    pub(crate) url_do_underline: bool,
}

/// State related to render caching and dirty tracking
pub struct RenderCache {
    pub(crate) cells: Option<Arc<Vec<Cell>>>, // Cached cells from last render (dirty tracking; Arc avoids double-clone on cache hit)
    pub(crate) generation: u64, // Last terminal generation number (for dirty tracking)
    pub(crate) scroll_offset: usize, // Last scroll offset (for cache invalidation)
    pub(crate) cursor_pos: Option<(usize, usize)>, // Last cursor position (for cache invalidation)
    pub(crate) cursor_style: Option<par_term_emu_core_rust::cursor::CursorStyle>, // Last resolved cursor style (ARC-001: reused on contended frames so the cursor does not blink off)
    pub(crate) shader_cursor_style: Option<par_term_emu_core_rust::cursor::CursorStyle>, // Last resolved shader cursor style (ARC-001, same rule)
    pub(crate) selection: Option<Selection>, // Last selection state (for cache invalidation)
    pub(crate) grid_dims: (usize, usize),    // Last known terminal grid dimensions (cols, rows)
    pub(crate) terminal_title: String,       // Last known terminal title (for change detection)
    pub(crate) scrollback_len: usize,        // Last known scrollback length
    pub(crate) pane_cells: Option<Arc<Vec<Cell>>>, // Cached cells for pane rendering (reuse across frames)
    pub(crate) pane_cells_generation: u64, // Generation of cached pane_cells (0 = stale/unset)
    pub(crate) pane_cells_scroll_offset: usize, // Scroll offset used when pane_cells was generated
    pub(crate) pane_cells_selection: Option<Selection>, // Selection used when pane_cells was generated
    pub(crate) pane_cells_grid_dims: (usize, usize), // Grid dimensions used when pane_cells was generated
    pub(crate) pane_cells_wrap_flags: Arc<[bool]>,   // Wrap flags captured with pane_cells
    pub(crate) pane_overlay: PaneOverlayCache,
    pub(crate) pane_scrollback_len: usize, // Cached scrollback_len for pane rendering
    // ARC-001 fields: the last successful per-frame snapshot, reused on lock
    // contention so cursor/marks/graphics keep their previous values instead
    // of vanishing for a frame, plus the generation/version stamps the gated
    // upkeep calls compare against.
    pub(crate) pane_frame_snapshot: Option<Arc<TerminalFrameSnapshot>>,
    pub(crate) pane_marks_version: u64,
    pub(crate) pane_marks: Arc<[crate::config::ScrollbackMark]>,
    pub(crate) pane_metadata_generation: u64,
    /// The decorated title and the inputs it was built from (ARC-017).
    pub(crate) pane_title: super::PaneTitleCache,
}

impl RenderCache {
    pub(crate) fn new() -> Self {
        Self {
            cells: None,
            generation: 0,
            scroll_offset: 0,
            cursor_pos: None,
            cursor_style: None,
            shader_cursor_style: None,
            selection: None,
            grid_dims: (0, 0),
            terminal_title: String::new(),
            scrollback_len: 0,
            pane_cells: None,
            pane_cells_generation: 0,
            pane_cells_scroll_offset: 0,
            pane_cells_selection: None,
            pane_cells_grid_dims: (0, 0),
            pane_cells_wrap_flags: Arc::default(),
            pane_overlay: PaneOverlayCache::default(),
            pane_scrollback_len: 0,
            pane_frame_snapshot: None,
            pane_marks_version: 0,
            pane_marks: Arc::default(),
            pane_metadata_generation: 0,
            pane_title: super::PaneTitleCache::default(),
        }
    }

    /// Force the next `gather_pane_render_data` call to regather cells for this
    /// pane instead of reusing the cross-frame cache.
    ///
    /// Needed for frontend-driven mutations that change rendered cell content
    /// without going through the PTY reader thread (which is the only place
    /// `update_generation` is bumped) — e.g. theme changes or `clear_scrollback()`.
    pub(crate) fn invalidate_pane_cells(&mut self) {
        self.pane_cells = None;
        self.pane_cells_generation = 0;
    }
}

impl Default for RenderCache {
    fn default() -> Self {
        Self::new()
    }
}
