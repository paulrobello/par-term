//! What a dropped file writes into the terminal that receives its path.

use par_term_terminal::TerminalManager;

/// The bytes a dropped path writes into the terminal that receives it.
///
/// A program that asked for drop-target reporting (DECSET 2032) gets the
/// 1-based cell the file landed on first, so it can route what follows to
/// the part of its own layout under the drop. The report and the path go out
/// in one write: the report must be read ahead of the path. The cell is
/// clamped to the grid, and a drop with no cell (no renderer, or a point
/// outside the grid) writes the path alone.
pub(crate) fn dropped_file_bytes(
    terminal: &TerminalManager,
    drop_cell: Option<(usize, usize)>,
    quoted_path: &str,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some((col, row)) = drop_cell
        && terminal.drop_target_reporting()
    {
        let (cols, rows) = terminal.dimensions();
        let last_col = cols.saturating_sub(1);
        let last_row = rows.saturating_sub(1);
        bytes.extend_from_slice(
            format!(
                "\x1b[?2032;{};{}n",
                col.min(last_col) + 1,
                row.min(last_row) + 1
            )
            .as_bytes(),
        );
    }
    bytes.extend_from_slice(quoted_path.as_bytes());
    bytes
}
