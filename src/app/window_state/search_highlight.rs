//! Search highlighting functionality for terminal cells.

use crate::config::Cell;
use crate::search::SearchMatch;

/// Parameters for [`apply_search_highlights_to_cells`].
pub(crate) struct SearchHighlightParams<'a> {
    /// Mutable cell grid for the current frame.
    pub cells: &'a mut [Cell],
    /// Number of columns per row.
    pub cols: usize,
    /// Current viewport scroll offset.
    pub scroll_offset: usize,
    /// Total lines in the scrollback buffer.
    pub scrollback_len: usize,
    /// Number of visible rows in the grid.
    pub visible_lines: usize,
    /// All current search matches.
    pub matches: &'a [SearchMatch],
    /// Index of the "current" match (rendered with a distinct color).
    pub current_match_idx: usize,
    /// Background color applied to non-current match cells.
    pub highlight_color: [u8; 4],
    /// Background color applied to the current match cells.
    pub current_highlight_color: [u8; 4],
}

/// Apply search highlights directly to a cell slice.
///
/// Called per-pane after `gather_pane_render_data` in `gpu_submit.rs`.
pub(crate) fn apply_search_highlights_to_cells(params: SearchHighlightParams<'_>) {
    let SearchHighlightParams {
        cells,
        cols,
        scroll_offset,
        scrollback_len,
        visible_lines,
        matches,
        current_match_idx,
        highlight_color,
        current_highlight_color,
    } = params;
    if matches.is_empty() {
        return;
    }

    let total_lines = scrollback_len + visible_lines;
    let visible_end = total_lines.saturating_sub(scroll_offset);
    let visible_start = visible_end.saturating_sub(visible_lines);

    for (match_idx, search_match) in matches.iter().enumerate() {
        if search_match.line < visible_start || search_match.line >= visible_end {
            continue;
        }

        let viewport_row = search_match.line - visible_start;
        let color = if match_idx == current_match_idx {
            current_highlight_color
        } else {
            highlight_color
        };

        for offset in 0..search_match.length {
            let col = search_match.column + offset;
            if col >= cols {
                break;
            }
            let cell_idx = viewport_row * cols + col;
            if cell_idx < cells.len() {
                cells[cell_idx].bg_color = color;
            }
        }
    }
}

/// Get all searchable lines (scrollback + current screen) as (line_index, line_text) pairs.
///
/// ARC-004: rows come from `TerminalManager::with_searchable_lines`, the lazy
/// core the frame path consumes directly. This collected form stays for the
/// diagnostic and test callers. Text keeps one character per cell column so
/// match columns double as cell columns.
///
/// # Arguments
/// * `term` - The terminal manager
/// * `visible_lines` - Number of visible terminal rows
///
/// # Returns
/// Iterator of (absolute_line_index, line_text) pairs where line 0 is the oldest scrollback line.
///
/// Test-only: all callers live in `#[cfg(test)]` modules (crash-triage and mux
/// tests); the frame path consumes [`TerminalManager::with_searchable_lines`]
/// directly.
#[cfg(test)]
pub(crate) fn get_all_searchable_lines(
    term: &par_term_terminal::TerminalManager,
    visible_lines: usize,
) -> impl Iterator<Item = (usize, String)> {
    term.with_searchable_lines(visible_lines, |rows| rows.collect::<Vec<_>>())
        .into_iter()
}
