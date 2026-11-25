//! Per-tab terminal content snapshot for one render frame.
//!
//! `extract_tab_cells` is called by `gather_render_data` to lock the active
//! terminal, build the cell grid (or fall back to cache), resolve cursor
//! position and style, and detect alt-screen state.  All of this must happen
//! inside a single terminal try-lock window so no separate mutable borrow of
//! the tab is needed after the lock is released.

use crate::app::window_state::WindowState;
use crate::config::CursorStyle;
use crate::selection::SelectionMode;
use par_term_emu_core_rust::cursor::CursorStyle as TermCursorStyle;
use std::sync::Arc;

/// Parameters for [`WindowState::extract_tab_cells`].
pub(super) struct TabCellsParams {
    pub scroll_offset: usize,
    pub mouse_selection: Option<crate::selection::Selection>,
    pub cache_cells: Option<Arc<Vec<crate::config::Cell>>>,
    pub cache_wrap_flags: Arc<[bool]>,
    pub cache_generation: u64,
    pub cache_scroll_offset: usize,
    pub cache_cursor_pos: Option<(usize, usize)>,
    /// Last resolved cursor styles (ARC-001): the contended-frame fallback
    /// reuses them so the cursor keeps its last look instead of clearing.
    pub cache_cursor_style: Option<TermCursorStyle>,
    pub cache_shader_cursor_style: Option<TermCursorStyle>,
    pub cache_selection: Option<crate::selection::Selection>,
    pub cache_grid_dims: (usize, usize),
    pub terminal: Arc<tokio::sync::RwLock<par_term_terminal::TerminalManager>>,
    /// Previous frame's alt-screen state (used as fallback when terminal is locked).
    pub was_alt_screen: bool,
}

/// Data returned by `extract_tab_cells`.
pub(super) struct TabCellsSnapshot {
    /// Rendered cell grid (with selection marks, cursor blink applied).
    ///
    /// Shared rather than owned: on a cache hit this is the tab cache's own
    /// `Arc`, so serving a repeat frame costs a refcount bump instead of a
    /// full-grid deep clone. Nothing downstream mutates it — the transient
    /// overlays use a separate immutable pane-local buffer.
    pub(super) cells: Arc<Vec<crate::config::Cell>>,
    /// Soft-wrap continuation flags captured for the same cell viewport.
    pub(super) wrap_flags: Arc<[bool]>,
    /// Actual terminal grid dimensions (cols, rows) at the time cells were generated.
    /// May differ from the renderer grid when split panes are active or a scrollbar
    /// inset reduces the column count.
    pub(super) grid_dims: (usize, usize),
    /// Cursor position on screen (col, row), None if hidden or scrolled away
    pub(super) cursor_pos: Option<(usize, usize)>,
    /// Cursor glyph style (after config overrides)
    pub(super) cursor_style: Option<TermCursorStyle>,
    /// Terminal cursor position for shader uniforms, even when the visible cursor is hidden.
    pub(super) shader_cursor_pos: Option<(usize, usize)>,
    /// Terminal cursor style for shader uniforms.
    pub(super) shader_cursor_style: Option<TermCursorStyle>,
    /// Whether the alternate screen is currently active
    pub(super) is_alt_screen: bool,
    /// Terminal generation counter at the time cells were generated
    pub(super) current_generation: u64,
}

fn snapshot_generation_for_cells(
    terminal_generation: u64,
    cache_generation: u64,
    used_stale_cache: bool,
) -> u64 {
    if used_stale_cache {
        cache_generation
    } else {
        terminal_generation
    }
}

fn cursor_is_on_live_view(scroll_offset: usize, is_alt_screen: bool) -> bool {
    is_alt_screen || scroll_offset == 0
}

impl WindowState {
    /// Lock the active terminal and extract the cell grid for this frame.
    ///
    /// Uses dirty-generation tracking to avoid re-generating cells on every
    /// cursor-blink frame.  Falls back to the cached cell vector when the
    /// terminal write-lock is held by another thread (e.g., PTY reader during
    /// a large upload).  Returns `None` when no cached cells are available and
    /// the lock is unavailable.
    pub(super) fn extract_tab_cells(&mut self, p: TabCellsParams) -> Option<TabCellsSnapshot> {
        let TabCellsParams {
            scroll_offset,
            mouse_selection,
            cache_cells,
            cache_wrap_flags,
            cache_generation,
            cache_scroll_offset,
            cache_cursor_pos,
            cache_cursor_style,
            cache_shader_cursor_style,
            cache_selection,
            cache_grid_dims,
            terminal,
            was_alt_screen,
        } = p;
        if let Ok(term) = terminal.try_read() {
            // ARC-001: one non-blocking snapshot replaces six per-frame
            // accessor calls (generation, alt-screen, cursor visible, cursor
            // position, cursor style), each of which takes the blocking
            // pty-session lock the PTY reader holds while parsing.
            let Some(snapshot) = term.try_frame_snapshot() else {
                return self.cached_tab_cells_fallback(
                    cache_cells,
                    cache_wrap_flags,
                    cache_grid_dims,
                    cache_cursor_pos,
                    cache_cursor_style,
                    cache_shader_cursor_style,
                    cache_generation,
                    was_alt_screen,
                );
            };

            // Get current generation to check if terminal content has changed
            let current_generation = snapshot.generation;

            // Normalize selection if it exists and extract mode.
            // Selection rows are viewport-relative at `sel.scroll_offset`.  Adjust
            // them to the current `scroll_offset` so the highlight tracks the content
            // when the user scrolls after making a selection.
            let (selection, rectangular) = if let Some(sel) = mouse_selection {
                let adjusted = sel.viewport_adjusted(scroll_offset);
                (
                    Some(adjusted.normalized()),
                    sel.mode == SelectionMode::Rectangular,
                )
            } else {
                (None, false)
            };

            let is_alt_screen = snapshot.alt_screen_active;

            // Get cursor position and opacity (only show the geometric cursor if we're at the
            // bottom with no scroll offset and the cursor is visible — TUI apps may hide cursor
            // via DECTCEM). Alternate-screen buffers are always the live view, so stale
            // scrollback offsets must not suppress cursor state there.
            // If lock_cursor_visibility is enabled, ignore the terminal's visibility state.
            // In copy mode, use the copy mode cursor position instead.
            let cursor_visible =
                self.config.load().cursor.lock_cursor_visibility || snapshot.cursor_visible;
            let live_view = cursor_is_on_live_view(scroll_offset, is_alt_screen);
            let terminal_cursor_pos =
                (!self.copy_mode.active && live_view).then_some(snapshot.cursor_position);
            let current_cursor_pos = if self.copy_mode.active {
                self.copy_mode.screen_cursor_pos(scroll_offset)
            } else if cursor_visible {
                terminal_cursor_pos
            } else {
                None
            };
            let shader_cursor_pos = if self.copy_mode.active {
                current_cursor_pos
            } else {
                terminal_cursor_pos
            };

            // Get cursor style for geometric rendering.
            // In copy mode, always use SteadyBlock for clear visibility.
            // If lock_cursor_style is enabled, use the config's cursor style instead of the
            // terminal's. If lock_cursor_blink is enabled and cursor_blink is false, force steady.
            let cursor_style = if self.copy_mode.active && current_cursor_pos.is_some() {
                Some(TermCursorStyle::SteadyBlock)
            } else if current_cursor_pos.is_some() {
                if self.config.load().cursor.lock_cursor_style {
                    let style = if self.config.load().cursor.cursor_blink {
                        match self.config.load().cursor.cursor_style {
                            CursorStyle::Block => TermCursorStyle::BlinkingBlock,
                            CursorStyle::Beam => TermCursorStyle::BlinkingBar,
                            CursorStyle::Underline => TermCursorStyle::BlinkingUnderline,
                        }
                    } else {
                        match self.config.load().cursor.cursor_style {
                            CursorStyle::Block => TermCursorStyle::SteadyBlock,
                            CursorStyle::Beam => TermCursorStyle::SteadyBar,
                            CursorStyle::Underline => TermCursorStyle::SteadyUnderline,
                        }
                    };
                    Some(style)
                } else {
                    let mut style = snapshot.cursor_style;
                    // If blink is locked off, convert blinking styles to steady
                    if self.config.load().cursor.lock_cursor_blink
                        && !self.config.load().cursor.cursor_blink
                    {
                        style = match style {
                            TermCursorStyle::BlinkingBlock => TermCursorStyle::SteadyBlock,
                            TermCursorStyle::BlinkingBar => TermCursorStyle::SteadyBar,
                            TermCursorStyle::BlinkingUnderline => TermCursorStyle::SteadyUnderline,
                            other => other,
                        };
                    }
                    Some(style)
                }
            } else {
                None
            };

            let shader_cursor_style = shader_cursor_pos.map(|_| snapshot.cursor_style);

            // ARC-001: remember the resolved styles so a later contended
            // frame (snapshot None) reuses them instead of clearing the
            // cursor. Position is already cached via flush_cell_cache.
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.active_cache_mut().cursor_style = cursor_style;
                tab.active_cache_mut().shader_cursor_style = shader_cursor_style;
            }

            // ARC-004: per-frame hot path — use the custom debug macros
            // (DEBUG_LEVEL-gated, near-zero overhead) instead of log::trace!.
            crate::debug_trace!(
                "RENDER",
                "Cursor: pos={:?}, shader_pos={:?}, opacity={:.2}, style={:?}, scroll={}, alt_screen={}, visible={}",
                current_cursor_pos,
                shader_cursor_pos,
                self.cursor_anim.cursor_opacity,
                cursor_style,
                scroll_offset,
                is_alt_screen,
                snapshot.cursor_visible
            );

            // Check if we need to regenerate cells.
            // Only regenerate when content actually changes, not on every cursor blink.
            let needs_regeneration = cache_cells.is_none()
                || current_generation != cache_generation
                || scroll_offset != cache_scroll_offset
                || current_cursor_pos != cache_cursor_pos
                || mouse_selection != cache_selection
                || term.dimensions() != cache_grid_dims;

            let cell_gen_start = std::time::Instant::now();
            let mut used_stale_cache = false;
            let (cells, is_cache_hit) = if needs_regeneration {
                // Use try_get_cells_with_scrollback to avoid blocking on the internal
                // pty_session / terminal mutexes when the PTY reader is processing
                // output.  Falls back to the tab-level cell cache on contention.
                if let Some(fresh_cells) =
                    term.try_get_cells_with_scrollback(scroll_offset, selection, rectangular)
                {
                    (Arc::new(fresh_cells), false)
                } else if let Some(ref cached) = cache_cells {
                    // Internal lock contention — use cached cells, but do not advance
                    // the snapshot generation. Downstream consumers must not treat the
                    // terminal's new generation as processed using stale cell content.
                    used_stale_cache = true;
                    (Arc::clone(cached), true)
                } else {
                    // No cache available — fall back to blocking lock for first frame.
                    let fresh_cells =
                        term.get_cells_with_scrollback(scroll_offset, selection, rectangular, None);
                    (Arc::new(fresh_cells), false)
                }
            } else {
                (
                    Arc::clone(cache_cells.as_ref().expect(
                        "window_state: cache_cells must be Some when needs_regeneration is false",
                    )),
                    true,
                )
            };
            let snapshot_generation = snapshot_generation_for_cells(
                current_generation,
                cache_generation,
                used_stale_cache,
            );
            if used_stale_cache {
                crate::debug_trace!(
                    "RENDER",
                    "cell snapshot used stale cache for terminal generation {}; keeping snapshot generation at {}",
                    current_generation,
                    snapshot_generation
                );
            }

            self.frame.cache_hit = is_cache_hit;
            if !is_cache_hit && !used_stale_cache {
                // Content-transition evidence for the stale-pixel hunt (card
                // 01a198054b5d): pairs with the render gate's paused/resumed
                // edges so a sighting can show a generation advance landing
                // entirely inside a paused stretch.
                crate::debug_info!(
                    "RENDER",
                    "gather: cells regenerated at generation {} (cache had {})",
                    current_generation,
                    cache_generation
                );
            }
            // Re-arm a redraw when we rendered behind the live terminal because the
            // core lock was contended (`used_stale_cache`). Cleared as soon as a
            // fresh gather succeeds, so this never loops once caught up / at idle.
            self.focus_state.stale_cells_pending_retry = used_stale_cache;
            self.debug.cell_gen_time = cell_gen_start.elapsed();

            let grid_dims = if is_cache_hit {
                cache_grid_dims
            } else {
                term.dimensions()
            };
            // Fresh cell extraction populates TerminalManager's matching wrap cache.
            // Cache hits must use the flags captured with those cached cells.
            let wrap_flags = if is_cache_hit {
                cache_wrap_flags
            } else {
                term.viewport_wrap_flags(scroll_offset, grid_dims.1).into()
            };

            Some(TabCellsSnapshot {
                cells,
                wrap_flags,
                grid_dims,
                cursor_pos: current_cursor_pos,
                cursor_style,
                shader_cursor_pos,
                shader_cursor_style,
                is_alt_screen,
                current_generation: snapshot_generation,
            })
        } else {
            // Terminal locked (e.g., upload in progress) — use cached cells so the
            // rest of the render pipeline (including file transfer overlay) can
            // proceed. With no cache there is nothing to draw, so skip the frame.
            self.cached_tab_cells_fallback(
                cache_cells,
                cache_wrap_flags,
                cache_grid_dims,
                cache_cursor_pos,
                cache_cursor_style,
                cache_shader_cursor_style,
                cache_generation,
                was_alt_screen,
            )
        }
    }

    /// The lock-miss fallback for [`Self::extract_tab_cells`]: serve the cached
    /// cell snapshot so the render pipeline can proceed on a contended
    /// terminal (ARC-001 keeps this contract for inner-lock contention too).
    /// The cursor keeps its last position AND style — clearing the style
    /// reached `clear_cursor` and blinked the cursor off for the frame.
    #[allow(clippy::too_many_arguments)] // Disjoint TabCellsParams cache fields; a struct would just restate them
    fn cached_tab_cells_fallback(
        &mut self,
        cache_cells: Option<Arc<Vec<crate::config::Cell>>>,
        cache_wrap_flags: Arc<[bool]>,
        cache_grid_dims: (usize, usize),
        cache_cursor_pos: Option<(usize, usize)>,
        cache_cursor_style: Option<TermCursorStyle>,
        cache_shader_cursor_style: Option<TermCursorStyle>,
        cache_generation: u64,
        was_alt_screen: bool,
    ) -> Option<TabCellsSnapshot> {
        self.debug.gather_lock_misses += 1;
        self.frame.cache_hit = cache_cells.is_some();
        self.focus_state.stale_cells_pending_retry = true;
        cache_cells.map(|cached| TabCellsSnapshot {
            cells: cached,
            wrap_flags: cache_wrap_flags,
            grid_dims: cache_grid_dims,
            cursor_pos: cache_cursor_pos,
            cursor_style: cache_cursor_style,
            shader_cursor_pos: cache_cursor_pos,
            shader_cursor_style: cache_shader_cursor_style,
            is_alt_screen: was_alt_screen,
            current_generation: cache_generation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{cursor_is_on_live_view, snapshot_generation_for_cells};

    #[test]
    fn stale_cached_cells_do_not_advance_snapshot_generation() {
        assert_eq!(snapshot_generation_for_cells(42, 41, true), 41);
    }

    #[test]
    fn fresh_cells_use_terminal_generation() {
        assert_eq!(snapshot_generation_for_cells(42, 41, false), 42);
    }

    #[test]
    fn primary_screen_cursor_is_not_live_when_scrolled_back() {
        assert!(!cursor_is_on_live_view(1, false));
    }

    #[test]
    fn alt_screen_cursor_is_live_even_with_stale_scroll_offset() {
        assert!(cursor_is_on_live_view(1, true));
    }
}
