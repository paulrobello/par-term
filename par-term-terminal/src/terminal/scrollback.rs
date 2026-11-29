use super::TerminalManager;
use crate::scrollback_metadata::{CommandSnapshot, LineMetadata, ScrollbackMark};
use par_term_emu_core_rust::shell_integration::ShellIntegrationMarker;
use par_term_emu_core_rust::terminal::Terminal;

impl TerminalManager {
    /// Update scrollback metadata based on shell integration events from the core.
    ///
    /// Drains the queued `ShellIntegrationEvent` events from the terminal, each of
    /// which carries the `cursor_line` at the exact moment the OSC 133 marker was
    /// parsed. This eliminates the batching problem where multiple markers arrive
    /// between frames and only the last one was visible via `marker()`.
    ///
    /// Command text is captured from the terminal grid when the marker changes
    /// away from CommandStart, then injected into scrollback marks after
    /// `apply_event()` creates them.
    pub fn update_scrollback_metadata(&mut self, scrollback_len: usize, cursor_row: usize) {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();

        // Drain any screen-cleared events first.  Only reset scrollback mark
        // metadata when the scrollback buffer itself was cleared (ESC[3J).
        // A screen-only clear (ESC[2J, e.g. alt-screen entry) does not touch
        // the scrollback, so existing marks remain valid and must be preserved.
        let clear_events = term.poll_screen_cleared_events();
        if !clear_events.is_empty() {
            let scrollback_also_cleared = clear_events.iter().any(|&sb| sb);
            if scrollback_also_cleared {
                drop(term);
                drop(terminal);
                drop(pty);
                self.scrollback_metadata.clear();
                self.marker_tracker.reset();
                log::debug!("Scrollback cleared (ESC[3J): scrollback metadata reset");
                return;
            }
            // Screen-only clear (ESC[2J / alt-screen): reset in-progress command
            // tracking so we don't attach a stale command start to a future mark,
            // but keep the existing prompt marks visible on the scrollbar.
            self.marker_tracker.reset();
            log::debug!(
                "Screen cleared (ESC[2J): keeping scrollback marks, resetting marker tracker"
            );
        }

        // Drain queued shell integration events with their recorded cursor positions.
        let shell_events = term.poll_shell_integration_events();

        // Read cumulative history state (used only for CommandFinished events).
        let history = term.get_command_history();
        let history_len = history.len();
        let last_command = history
            .last()
            .map(|c| CommandSnapshot::from_core(c, history_len.saturating_sub(1)));

        // Process each queued event at its recorded cursor position.
        if !shell_events.is_empty() {
            for (event_type, event_command, exit_code, _timestamp, cursor_line) in &shell_events {
                let marker = match event_type.as_str() {
                    "prompt_start" => Some(ShellIntegrationMarker::PromptStart),
                    "command_start" => Some(ShellIntegrationMarker::CommandStart),
                    "command_executed" => Some(ShellIntegrationMarker::CommandExecuted),
                    "command_finished" => Some(ShellIntegrationMarker::CommandFinished),
                    _ => None,
                };

                let abs_line = cursor_line.unwrap_or(scrollback_len + cursor_row);

                // Track cursor position at CommandStart (B) for command text extraction.
                // Delegate the state transition to MarkerTracker, providing a closure
                // that captures `term` and `scrollback_len` for text extraction.
                let cursor_col = term.cursor().col;
                self.marker_tracker.process_marker_transition(
                    marker,
                    abs_line,
                    cursor_col,
                    |start_abs_line, start_col| {
                        Self::extract_command_text(&term, start_abs_line, start_col, scrollback_len)
                    },
                );

                // Only pass history/exit info for CommandFinished events.
                let is_finished = matches!(marker, Some(ShellIntegrationMarker::CommandFinished));

                self.scrollback_metadata.apply_event(
                    marker,
                    abs_line,
                    if is_finished { history_len } else { 0 },
                    if is_finished {
                        last_command.clone()
                    } else {
                        None
                    },
                    if is_finished { *exit_code } else { None },
                );

                // Feed command lifecycle into the core library's command history.
                match event_type.as_str() {
                    "command_executed" => {
                        let cmd_text = event_command
                            .clone()
                            .or_else(|| {
                                self.marker_tracker
                                    .captured_command_text
                                    .as_ref()
                                    .map(|(_, t)| t.clone())
                            })
                            .unwrap_or_default();
                        if !cmd_text.is_empty() {
                            term.start_command_execution(cmd_text.clone());
                            self.marker_tracker.push_command_started(cmd_text, abs_line);
                        }
                    }
                    "command_finished" => {
                        term.end_command_execution(*exit_code);
                        self.marker_tracker.push_command_finished(abs_line);
                    }
                    _ => {}
                }
            }
        }

        drop(term);
        drop(terminal);
        drop(pty);

        // If we captured command text, apply it to the mark at the command's
        // absolute line.
        if let Some((abs_line, cmd)) = self.marker_tracker.take_captured_command_text() {
            self.scrollback_metadata.set_mark_command_at(abs_line, cmd);
        }
    }

    /// Extract command text from the terminal using absolute line positioning.
    pub(crate) fn extract_command_text(
        term: &Terminal,
        start_abs_line: usize,
        start_col: usize,
        current_scrollback_len: usize,
    ) -> String {
        let grid = term.active_grid();
        let mut parts = Vec::new();
        for offset in 0..5 {
            let abs_line = start_abs_line + offset;
            let (text, is_wrapped) = if abs_line < current_scrollback_len {
                let t = Self::scrollback_line_text(grid, abs_line);
                let w = grid.is_scrollback_wrapped(abs_line);
                (t, w)
            } else {
                let grid_row = abs_line - current_scrollback_len;
                let t = grid.row_text(grid_row);
                let w = grid.is_line_wrapped(grid_row);
                (t, w)
            };
            let trimmed = if offset == 0 {
                text.chars()
                    .skip(start_col)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            } else {
                text.trim_end().to_string()
            };
            if !trimmed.is_empty() {
                parts.push(trimmed);
            }
            if !is_wrapped {
                break;
            }
        }
        parts.join("").trim().to_string()
    }

    /// Read text from a scrollback line, converting cells to a string.
    pub(crate) fn scrollback_line_text(
        grid: &par_term_emu_core_rust::grid::Grid,
        scrollback_index: usize,
    ) -> String {
        if let Some(cells) = grid.scrollback_line(scrollback_index) {
            cells
                .iter()
                .filter(|cell| !cell.flags().wide_char_spacer())
                .map(|cell| cell.get_grapheme())
                .collect::<Vec<String>>()
                .join("")
        } else {
            String::new()
        }
    }

    /// Get rendered scrollback marks (prompt/command boundaries).
    pub fn scrollback_marks(&self) -> Vec<ScrollbackMark> {
        self.scrollback_metadata.marks()
    }

    /// A counter that advances whenever the scrollback marks change.
    ///
    /// Lets a caller that holds a copy of [`Self::scrollback_marks`] skip the
    /// clone while the value is unchanged. It is `&self`, so it reads under
    /// the same lock as the marks themselves.
    pub fn scrollback_marks_version(&self) -> u64 {
        self.scrollback_metadata.marks_version()
    }

    /// Find previous prompt mark before the given absolute line (if any).
    pub fn scrollback_previous_mark(&self, line: usize) -> Option<usize> {
        self.scrollback_metadata.previous_mark(line)
    }

    /// Find next prompt mark after the given absolute line (if any).
    pub fn scrollback_next_mark(&self, line: usize) -> Option<usize> {
        self.scrollback_metadata.next_mark(line)
    }

    /// Retrieve metadata for a specific absolute line index, if available.
    pub fn scrollback_metadata_for_line(&self, line: usize) -> Option<LineMetadata> {
        self.scrollback_metadata.metadata_for_line(line)
    }

    /// Get command history from the core library (commands tracked via shell integration).
    ///
    /// Returns commands as `(command_text, exit_code, duration_ms)` tuples.
    pub fn core_command_history(&self) -> Vec<(String, Option<i32>, Option<u64>)> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.get_command_history()
            .iter()
            .map(|cmd| (cmd.command.clone(), cmd.exit_code, cmd.duration_ms))
            .collect()
    }

    /// Get scrollback lines
    pub fn scrollback(&self) -> Vec<String> {
        let pty = self.pty_session.lock();
        pty.scrollback()
    }

    /// Get scrollback length
    pub fn scrollback_len(&self) -> usize {
        let pty = self.pty_session.lock();
        pty.scrollback_len()
    }

    /// Get text of a line at an absolute index (scrollback + screen).
    pub fn line_text_at_absolute(&self, absolute_line: usize) -> Option<String> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        let grid = term.active_grid();
        let scrollback_len = grid.scrollback_len();

        if absolute_line < scrollback_len {
            Some(Self::scrollback_line_text(grid, absolute_line))
        } else {
            let screen_row = absolute_line - scrollback_len;
            if screen_row < grid.rows() {
                Some(grid.row_text(screen_row))
            } else {
                None
            }
        }
    }

    /// Get all lines in a range as text (for search in copy mode).
    pub fn lines_text_range(&self, start: usize, end: usize) -> Vec<(String, usize)> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        let grid = term.active_grid();
        let scrollback_len = grid.scrollback_len();
        let max_line = scrollback_len + grid.rows();

        let start = start.min(max_line);
        let end = end.min(max_line);

        let mut result = Vec::with_capacity(end.saturating_sub(start));
        for abs_line in start..end {
            let text = if abs_line < scrollback_len {
                Self::scrollback_line_text(grid, abs_line)
            } else {
                let screen_row = abs_line - scrollback_len;
                if screen_row < grid.rows() {
                    grid.row_text(screen_row)
                } else {
                    break;
                }
            };
            result.push((text, abs_line));
        }
        result
    }

    /// Get all lines in a range as text plus whether each visual row soft-wraps
    /// into the following row.
    pub fn lines_text_range_with_wraps(
        &self,
        start: usize,
        end: usize,
    ) -> Vec<(String, usize, bool)> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        let grid = term.active_grid();
        let scrollback_len = grid.scrollback_len();
        let max_line = scrollback_len + grid.rows();

        let start = start.min(max_line);
        let end = end.min(max_line);

        let mut result = Vec::with_capacity(end.saturating_sub(start));
        for abs_line in start..end {
            let (text, wrapped) = if abs_line < scrollback_len {
                (
                    Self::scrollback_line_text(grid, abs_line),
                    grid.is_scrollback_wrapped(abs_line),
                )
            } else {
                let screen_row = abs_line - scrollback_len;
                if screen_row < grid.rows() {
                    (grid.row_text(screen_row), grid.is_line_wrapped(screen_row))
                } else {
                    break;
                }
            };
            result.push((text, abs_line, wrapped));
        }
        result
    }

    /// Run `search` with a lazy iterator over `(absolute_line, line_text)`
    /// pairs covering the scrollback plus up to `screen_lines` current screen
    /// rows (ARC-004).
    ///
    /// Same rows and the same per-row text as the eager
    /// [`Self::scrollback_as_cells`] pipeline the search bar previously drove,
    /// produced one row at a time straight from the core grid: no
    /// whole-scrollback `Vec<Vec<Cell>>` materialisation, no collected line
    /// list, and nothing converted unless the callback pulls an item. Text
    /// keeps one character per cell column (wide-character spacer cells become
    /// spaces, only each grapheme's base character is kept) and drops trailing
    /// whitespace, so engine character offsets stay aligned with cell columns
    /// for match highlighting.
    ///
    /// Blocking locks, same window as the eager accessors; the callback runs
    /// with the core read lock held.
    pub fn with_searchable_lines<R>(
        &self,
        screen_lines: usize,
        search: impl FnOnce(&mut dyn Iterator<Item = (usize, String)>) -> R,
    ) -> R {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.read();
        let grid = term.active_grid();
        let cols = grid.cols();
        let scrollback_len = grid.scrollback_len();
        let screen_rows = grid.rows().min(screen_lines);

        let mut lines = (0..scrollback_len + screen_rows).map(|line_idx| {
            let mut text = String::with_capacity(cols);
            if line_idx < scrollback_len {
                if let Some(line) = grid.scrollback_line(line_idx) {
                    push_search_text(line, cols, &mut text);
                }
            } else if let Some(row) = grid.row(line_idx - scrollback_len) {
                push_search_text(row, cols, &mut text);
            }
            text.truncate(text.trim_end().len());
            (line_idx, text)
        });
        search(&mut lines)
    }

    /// Get all scrollback lines as Cell arrays.
    ///
    /// QA-021: the per-line conversion is the shared [`push_render_line`]
    /// helper, the same one viewport extraction drives.
    pub fn scrollback_as_cells(&self) -> Vec<Vec<par_term_config::Cell>> {
        use crate::terminal::rendering::{RowRenderContext, push_render_line};

        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        let grid = term.active_grid();

        let scrollback_len = grid.scrollback_len();
        let cols = grid.cols();
        let mut result = Vec::with_capacity(scrollback_len);

        for line_idx in 0..scrollback_len {
            let mut row_cells = Vec::with_capacity(cols);
            let mut ctx = RowRenderContext {
                cols,
                dest: &mut row_cells,
                screen_row: 0, // screen_row (unused for our purposes)
                selection: None,
                rectangular: false,
                cursor: None,
                theme: &self.theme,
            };
            push_render_line(grid, line_idx, scrollback_len, &mut ctx);
            result.push(row_cells);
        }

        result
    }

    /// Clear scrollback buffer
    pub fn clear_scrollback(&self) {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.process(b"\x1b[3J");
    }

    /// Clear scrollback metadata (prompt marks, command history, timestamps).
    pub fn clear_scrollback_metadata(&mut self) {
        self.scrollback_metadata.clear();
        self.marker_tracker.reset();
    }

    /// Drain queued shell lifecycle events.
    pub fn drain_shell_lifecycle_events(&mut self) -> Vec<super::ShellLifecycleEvent> {
        self.marker_tracker.drain_events()
    }

    /// Search for text in the visible screen.
    pub fn search(
        &self,
        query: &str,
        case_sensitive: bool,
    ) -> Vec<par_term_emu_core_rust::terminal::SearchMatch> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.search_text(query, case_sensitive)
    }

    /// Search for text in the scrollback buffer.
    pub fn search_scrollback(
        &self,
        query: &str,
        case_sensitive: bool,
        max_lines: Option<usize>,
    ) -> Vec<par_term_emu_core_rust::terminal::SearchMatch> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.search_scrollback(query, case_sensitive, max_lines)
    }

    /// Search for text in both visible screen and scrollback.
    pub fn search_all(&self, query: &str, case_sensitive: bool) -> Vec<crate::SearchMatch> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();

        let scrollback_len = term.active_grid().scrollback_len();
        let mut results = Vec::new();

        let scrollback_matches = term.search_scrollback(query, case_sensitive, None);
        for m in scrollback_matches {
            let abs_line = scrollback_len as isize + m.row;
            if abs_line >= 0 {
                results.push(crate::SearchMatch::new(abs_line as usize, m.col, m.length));
            }
        }

        let screen_matches = term.search_text(query, case_sensitive);
        for m in screen_matches {
            let abs_line = scrollback_len + m.row as usize;
            results.push(crate::SearchMatch::new(abs_line, m.col, m.length));
        }

        results.sort_by(|a, b| a.line.cmp(&b.line).then_with(|| a.column.cmp(&b.column)));

        results
    }
}

/// One row's search text, character per cell column (ARC-004).
///
/// Wide-character spacer cells become spaces so string offsets stay aligned
/// with cell columns (the search engine's character offsets double as cell
/// columns for highlighting); only the base character of each grapheme is
/// kept. Callers trim trailing whitespace once the row is complete.
fn push_search_text(cells: &[par_term_emu_core_rust::cell::Cell], cols: usize, text: &mut String) {
    for cell in cells.iter().take(cols) {
        text.push(if cell.flags().wide_char_spacer() {
            ' '
        } else {
            cell.base_char()
        });
    }
}

#[cfg(test)]
mod searchable_lines_tests {
    use super::*;

    /// Replicates the eager pipeline the search bar drove before ARC-004:
    /// scrollback rows via [`TerminalManager::scrollback_as_cells`], screen
    /// rows via `get_cells_with_scrollback`, converted one character per cell
    /// (spacer cells as spaces, first grapheme char only), trailing
    /// whitespace trimmed.
    fn eager_searchable_lines(
        manager: &TerminalManager,
        visible_lines: usize,
    ) -> Vec<(usize, String)> {
        let cols = manager.dimensions().0;
        let mut rows: Vec<String> = manager
            .scrollback_as_cells()
            .into_iter()
            .map(|row| {
                let mut text = String::new();
                for cell in row.iter().take(cols) {
                    text.push(if cell.wide_char_spacer {
                        ' '
                    } else {
                        cell.grapheme.chars().next().unwrap_or(' ')
                    });
                }
                text.trim_end().to_string()
            })
            .collect();

        let screen = manager.get_cells_with_scrollback(0, None, false, None);
        for row in 0..visible_lines {
            let start = row * cols;
            if start >= screen.len() {
                rows.push(String::new());
                continue;
            }
            let end = (start + cols).min(screen.len());
            let mut text = String::new();
            for cell in screen[start..end].iter() {
                text.push(if cell.wide_char_spacer {
                    ' '
                } else {
                    cell.grapheme.chars().next().unwrap_or(' ')
                });
            }
            rows.push(text.trim_end().to_string());
        }
        rows.into_iter().enumerate().collect()
    }

    #[test]
    fn lazy_pairs_match_the_eager_pipeline() {
        let manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        manager.process_data(b"123456789\r\n");
        manager.process_data("漢字 test\r\n".as_bytes());
        manager.process_data(b"\r\n\r\nneedle here\r\n");
        manager.process_data(b"more output\r\n");
        manager.process_data(b"needle again");
        manager.process_data(b"\x1b[32mgreen\x1b[0m plain\r\n");

        let lazy = manager.with_searchable_lines(3, |lines| lines.collect::<Vec<_>>());
        let eager = eager_searchable_lines(&manager, 3);
        assert_eq!(lazy.len(), eager.len());
        assert_eq!(lazy, eager);
        assert!(
            lazy.iter().any(|(_, text)| text.contains("needle")),
            "needle must appear in the searchable rows"
        );
    }

    #[test]
    fn screen_lines_cap_limits_search_rows() {
        let manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        manager.process_data(b"abc\r\ndef\r\nghi\r\n");
        let sb_len = manager.scrollback_len();
        assert!(sb_len > 0);
        let capped = manager.with_searchable_lines(1, |l| l.count());
        assert_eq!(capped, sb_len + 1);
    }

    #[test]
    fn wide_char_spacers_stay_column_aligned() {
        let manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        manager.process_data("a漢b".as_bytes());
        let rows = manager.with_searchable_lines(3, |l| l.collect::<Vec<_>>());
        assert_eq!(
            rows[0].1, "a漢 b",
            "spacer column becomes a space: 'b' stays at column 3"
        );
    }
}
