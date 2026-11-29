//! Focused helper methods for individual phases of `gather_render_data`.
//!
//! Each function here is a thin `impl WindowState` method that accepts the
//! shared local values that `gather_render_data` has already computed, reducing
//! the size of that function without requiring a `GatherDataContext` struct
//! while keeping the borrow checker surface small.

use std::sync::Arc;
use std::time::Instant;

use par_term_config::ScrollbackMark;
use par_term_terminal::TerminalFrameSnapshot;
use par_term_terminal::TerminalManager;

use crate::app::window_state::{WindowState, overlay_ui_state::CollectedMarks};
use crate::config::Cell;

impl WindowState {
    /// Collect scrollback length, terminal title, and drain shell lifecycle events
    /// from the active terminal.  Updates command history from scrollback marks and
    /// the core library.
    ///
    /// Returns `(scrollback_len, terminal_title, shell_lifecycle_events,
    /// metadata_gate)`; the caller stores `metadata_gate` in the focused
    /// pane's render cache. Falls back to cached values when the terminal is
    /// locked. ARC-001: the sweep runs only when the snapshot's generation
    /// moved since its last run — every producer of shell-integration and
    /// screen-cleared events bumps the generation first, so an unchanged
    /// generation cannot have queued anything new — and the title and
    /// scrollback length come from the snapshot, so an unchanged frame takes
    /// no terminal lock at all.
    pub(super) fn collect_scrollback_state(
        &mut self,
        terminal: &Arc<tokio::sync::RwLock<TerminalManager>>,
        snapshot: Option<&TerminalFrameSnapshot>,
        current_cursor_pos: Option<(usize, usize)>,
        cached_scrollback_len: usize,
        cached_terminal_title: &str,
        metadata_gate: u64,
    ) -> (
        usize,
        String,
        Vec<par_term_terminal::ShellLifecycleEvent>,
        u64,
    ) {
        let Some(snapshot) = snapshot else {
            return (
                cached_scrollback_len,
                cached_terminal_title.to_string(),
                Vec::new(),
                metadata_gate,
            );
        };
        let sb_len = snapshot.scrollback_len;
        let title = snapshot.title.clone();
        if snapshot.generation != metadata_gate
            && let Ok(mut term) = terminal.try_write()
        {
            let cursor_row = current_cursor_pos.map(|(_, row)| row).unwrap_or(0);
            term.update_scrollback_metadata(sb_len, cursor_row);

            let shell_events = term.drain_shell_lifecycle_events();

            // Feed newly completed commands into persistent history from two sources:
            // 1. Scrollback marks (populated via set_mark_command_at from grid text extraction)
            // 2. Core library command history (populated by the terminal emulator core)
            //
            // Only run when scrollback has grown since last sync — both
            // scrollback_marks() and core_command_history() clone the FULL
            // internal Vec on each call, which is O(n) where n grows with
            // session time. Skipping when scrollback is unchanged avoids
            // these allocations entirely on idle frames, preventing the
            // gradual FPS degradation seen in long tmux sessions.
            if sb_len > cached_scrollback_len {
                let marks = term.scrollback_marks();
                let prev_mark_count = self.overlay_ui.synced_mark_count;
                if marks.len() > prev_mark_count {
                    for mark in marks.iter().skip(prev_mark_count) {
                        if let Some(ref cmd) = mark.command
                            && !cmd.is_empty()
                        {
                            if self.overlay_ui.synced_commands.insert(cmd.clone()) {
                                self.overlay_ui.command_history.add(
                                    cmd.clone(),
                                    mark.exit_code,
                                    mark.duration_ms,
                                );
                            } else if mark.exit_code.is_some() {
                                self.overlay_ui.command_history.update_exit_code_if_unknown(
                                    cmd,
                                    mark.exit_code,
                                    mark.duration_ms,
                                );
                            }
                        }
                    }
                    self.overlay_ui.synced_mark_count = marks.len();
                }
                let history = term.core_command_history();
                let prev_history_count = self.overlay_ui.synced_core_history_count;
                if history.len() > prev_history_count {
                    for (cmd, exit_code, duration_ms) in history.iter().skip(prev_history_count) {
                        if !cmd.is_empty() {
                            if self.overlay_ui.synced_commands.insert(cmd.clone()) {
                                self.overlay_ui.command_history.add(
                                    cmd.clone(),
                                    *exit_code,
                                    *duration_ms,
                                );
                            } else if exit_code.is_some() {
                                self.overlay_ui.command_history.update_exit_code_if_unknown(
                                    cmd,
                                    *exit_code,
                                    *duration_ms,
                                );
                            }
                        }
                    }
                    self.overlay_ui.synced_core_history_count = history.len();
                }
            }

            return (sb_len, title, shell_events, snapshot.generation);
        }
        (sb_len, title, Vec::new(), metadata_gate)
    }

    /// Collect scrollbar and separator marks, including trigger-generated marks.
    pub(super) fn collect_scrollback_marks(
        &mut self,
        terminal: &Arc<tokio::sync::RwLock<TerminalManager>>,
    ) -> (Arc<[ScrollbackMark]>, bool) {
        let config = self.config.load();
        let need_marks = config.scrollbar.scrollbar_command_marks
            || config.command_separator.command_separator_enabled;
        let cache = &mut self.overlay_ui.collected_marks;
        if !need_marks
            || cache
                .as_ref()
                .is_some_and(|entry| entry.terminal.as_ptr() != Arc::as_ptr(terminal))
        {
            *cache = None;
        }
        // Read the version and marks under the same guard. A contended terminal
        // can reuse its own marks, but never those of a previously active tab.
        if need_marks && let Ok(term) = terminal.try_read() {
            let version = term.scrollback_marks_version();
            if cache.as_ref().is_none_or(|entry| entry.version != version) {
                *cache = Some(CollectedMarks {
                    terminal: Arc::downgrade(terminal),
                    version,
                    marks: term.scrollback_marks().into(),
                });
            }
        }
        let marks = cache
            .as_ref()
            .map(|entry| Arc::clone(&entry.marks))
            .unwrap_or_default();
        let marks = self
            .with_active_tab(|tab| {
                if tab.scripting.trigger_marks.is_empty() {
                    return Arc::clone(&marks);
                }
                let mut combined =
                    Vec::with_capacity(marks.len() + tab.scripting.trigger_marks.len());
                combined.extend_from_slice(&marks);
                combined.extend_from_slice(&tab.scripting.trigger_marks);
                Arc::from(combined)
            })
            .unwrap_or(marks);
        let override_show = !marks.is_empty();
        (marks, override_show)
    }

    /// Update the OS window title when the terminal has set one via OSC sequences.
    ///
    /// Only fires when `allow_title_change` is configured, no URL tooltip is
    /// being shown, and the terminal-provided title has changed since last frame.
    pub(super) fn update_window_title_if_changed(
        &mut self,
        terminal_title: &str,
        cached_terminal_title: &str,
        hovered_url: &Option<String>,
    ) {
        if self.config.load().allow_title_change
            && hovered_url.is_none()
            && terminal_title != cached_terminal_title
        {
            let owned = terminal_title.to_string();
            self.with_active_tab_mut(|tab| tab.active_cache_mut().terminal_title = owned.clone());
            if let Some(window) = &self.window {
                if terminal_title.is_empty() {
                    window.set_title(&self.format_title(&self.config.load().window_title));
                } else {
                    window.set_title(&self.format_title(terminal_title));
                }
            }
        }
    }

    /// Run URL detection and search index updates for the current frame.
    ///
    /// Re-detects URLs only on cache misses; search match positions are refreshed
    /// every frame since cells may be regenerated even on cache hits.
    ///
    /// Cell modifications (underlines, highlight colors) are NOT applied here —
    /// they are applied to pane cells in `gpu_submit.rs` after
    /// `gather_pane_render_data()`, which is the only path visible to the renderer.
    ///
    /// Returns the elapsed time spent on URL detection (zero on cache hit).
    pub(super) fn apply_url_and_search_highlights(
        &mut self,
        cells: &[Cell],
        wrap_flags: &[bool],
        cell_grid_dims: (usize, usize),
        scroll_offset: usize,
        _scrollback_len: usize,
        visible_lines: usize,
    ) -> std::time::Duration {
        let url_detect_start = Instant::now();
        let debug_url_detect_time = if !self.frame.cache_hit {
            // Use the terminal's actual grid dimensions (from TabCellsSnapshot)
            // rather than the renderer's grid_cols.  In split-pane mode or when
            // the scrollbar is visible, the pane terminal has different dimensions
            // than the renderer grid.  Using renderer dims would mis-align row
            // boundaries in the cell array and produce wrong URL positions.
            let (actual_cols, actual_rows) = cell_grid_dims;
            self.detect_urls(crate::app::window_state::url_hover::UrlDetectData {
                cells,
                wrap_flags,
                cols: if actual_cols > 0 { actual_cols } else { 1 },
                rows: if actual_rows > 0 {
                    actual_rows
                } else {
                    visible_lines
                },
                scroll_offset,
            });
            url_detect_start.elapsed()
        } else {
            std::time::Duration::ZERO
        };

        let search_ui = &mut self.overlay_ui.search_ui;
        if search_ui.visible {
            // ARC-004: a run converts the whole scrollback, so ask the gate
            // BEFORE materialising any rows, then consume rows lazily straight
            // from the core grid inside the read-lock window — no eager
            // Vec<(line, String)> collection. The generation comes from the
            // focused pane's per-frame snapshot (no new lock); the dimensions
            // from the same try-read the rows come from.
            let snapshot_generation = self
                .tab_manager
                .active_tab()
                .and_then(|tab| tab.active_cache().pane_frame_snapshot.as_ref())
                .map(|snapshot| snapshot.generation);
            let grid_dims = self
                .tab_manager
                .active_tab()
                .and_then(|tab| tab.try_with_read_terminal(|term| term.dimensions()));
            let content_key = snapshot_generation
                .zip(grid_dims)
                .map(|(generation, (cols, rows))| (generation, cols, rows));

            if let Some(key) = content_key
                && search_ui.should_search(key)
                && let Some(tab) = self.tab_manager.active_tab()
            {
                let reran = tab
                    .try_with_read_terminal(|term| {
                        term.with_searchable_lines(visible_lines, |lines| {
                            search_ui.update_search(lines, key)
                        })
                    })
                    .unwrap_or(false);

                // Force the GPU cell update only when the match set may have
                // changed: highlights are applied to pane cells per frame, but
                // renderer.update_cells() is skipped on cache hits, so new or
                // moved highlights need this frame's upload to reach the screen.
                if reran {
                    self.frame.cache_hit = false;
                    // Also mark renderer dirty to ensure a full render pass runs
                    // (not just the egui fast-path), so the updated cell buffer is
                    // actually drawn to screen.
                    if let Some(renderer) = &mut self.renderer {
                        renderer.mark_dirty();
                    }
                }
            }
        }

        debug_url_detect_time
    }

    /// Flush the regenerated cell snapshot into the active tab's render cache.
    ///
    /// Stores the snapshot's `Arc` rather than copying out of it, so the tab
    /// cache and this frame's cells share one allocation. Skipped entirely when
    /// `cache_hit` is set, since the cache already holds this content.
    pub(super) fn flush_cell_cache(
        &mut self,
        cells: &Arc<Vec<Cell>>,
        current_cursor_pos: Option<(usize, usize)>,
        grid_dims: (usize, usize),
        generation: u64,
    ) {
        if self.frame.cache_hit {
            return;
        }
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            // Stamp the cache with the generation the cells were actually gathered at
            // (`generation`, from the focused pane's terminal in `extract_tab_cells`),
            // NOT a freshly re-read `update_generation()`. The PTY reader bumps the
            // atomic generation on every read, so re-reading here can return a value
            // newer than the `cells` we hold: the cache would then claim content it
            // does not have, the next frame would see generation-match and serve the
            // stale cells, and the display would stick one output burst behind until
            // an unrelated event (scroll/resize) forced regeneration. Stamping the
            // gathered generation is conservative — if output advanced mid-frame the
            // next frame simply regenerates.
            let current_scroll_offset = tab.active_scroll_state().offset;
            let current_selection = tab.selection_mouse().selection;
            tab.active_cache_mut().cells = Some(Arc::clone(cells));
            tab.active_cache_mut().generation = generation;
            tab.active_cache_mut().scroll_offset = current_scroll_offset;
            tab.active_cache_mut().cursor_pos = current_cursor_pos;
            tab.active_cache_mut().selection = current_selection;
            tab.active_cache_mut().grid_dims = grid_dims;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::RwLock;

    fn terminal_with_mark() -> Arc<RwLock<TerminalManager>> {
        let mut terminal = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        terminal.process_data(b"\x1b]133;A\x07prompt$ \x1b]133;B\x07");
        terminal.update_scrollback_metadata(0, 0);
        assert_eq!(terminal.scrollback_marks().len(), 1);
        Arc::new(RwLock::new(terminal))
    }

    #[test]
    fn scrollback_mark_cache_reuses_and_invalidates_without_crossing_terminals() {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
        );
        let mut state = WindowState::new(crate::config::Config::default(), runtime);
        let first = terminal_with_mark();
        let second = terminal_with_mark();

        let (marks, show) = state.collect_scrollback_marks(&first);
        assert!(show);
        assert_eq!(marks.len(), 1);
        assert!(Arc::ptr_eq(
            &marks,
            &state.collect_scrollback_marks(&first).0
        ));

        let held = first.try_write().unwrap();
        assert!(Arc::ptr_eq(
            &marks,
            &state.collect_scrollback_marks(&first).0
        ));
        drop(held);

        let held = second.try_write().unwrap();
        let (unavailable, show) = state.collect_scrollback_marks(&second);
        assert!(unavailable.is_empty());
        assert!(!show);
        drop(held);
        let (other, _) = state.collect_scrollback_marks(&second);
        assert_eq!(&*other, &*marks);
        assert!(!Arc::ptr_eq(&other, &marks));

        second.try_write().unwrap().clear_scrollback_metadata();
        let (cleared, show) = state.collect_scrollback_marks(&second);
        assert!(cleared.is_empty());
        assert!(!show);
    }
}
