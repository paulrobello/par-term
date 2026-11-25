//! Compact scrollback: the frontend reads back the same content with compact
//! storage on and off.

use par_term_config::Cell;
use par_term_terminal::TerminalManager;

const COLS: usize = 80;
const ROWS: usize = 6;

fn stored_viewport(text: &str, rectangular: Option<bool>) -> Vec<Cell> {
    let extract = |compact: bool| -> Vec<Cell> {
        let terminal = TerminalManager::new_with_scrollback(COLS, ROWS, 32).unwrap();
        terminal.set_compact_scrollback(compact);
        terminal.process_data(text.as_bytes());
        for _ in 0..ROWS + 3 {
            terminal.process_data(b"\r\nnext");
        }
        let offset = terminal.scrollback_len();
        assert!(offset >= 3, "the first three rows must be in scrollback");
        let selection = rectangular.map(|_| ((4, 0), (6, 0)));
        terminal.get_cells_with_scrollback(offset, selection, rectangular.unwrap_or(false), None)
    };
    let plain = extract(false);
    let compact = extract(true);
    assert_eq!(compact.len(), COLS * ROWS);
    for (index, (actual, expected)) in compact.iter().zip(&plain).enumerate() {
        assert_eq!(actual, expected, "cell at index {index}");
    }
    assert_eq!(compact.len(), plain.len());
    compact
}

#[test]
fn stored_row_preserves_internal_spaces_and_pads_trailing_blanks() {
    let text = format!("start{}end", " ".repeat(40));
    let cells = stored_viewport(&text, None);
    for (col, expected) in text.chars().enumerate() {
        assert_eq!(
            cells[col].grapheme,
            expected.to_string().as_str(),
            "column {col}"
        );
    }
    assert!(cells[48..COLS].iter().all(|cell| cell.grapheme == " "));
    assert_eq!(cells[COLS - 1].bg_color[3], 255);
}

#[test]
fn stored_wrapped_rows_preserve_all_text() {
    let cells = stored_viewport(&"x".repeat(2 * COLS + 5), None);
    assert!(
        cells[..2 * COLS + 5]
            .iter()
            .all(|cell| cell.grapheme == "x")
    );
    assert_eq!(cells[2 * COLS + 5].grapheme, " ");
}

#[test]
fn selection_highlights_padded_columns() {
    let unselected = stored_viewport("hi", None);
    for rectangular in [false, true] {
        let selected = stored_viewport("hi", Some(rectangular));
        for col in 0..COLS {
            assert_eq!(
                selected[col].bg_color != unselected[col].bg_color,
                (4..=6).contains(&col),
                "column {col} (rectangular={rectangular})"
            );
        }
    }
}

#[test]
fn compact_mode_survives_a_terminal_reset() {
    let terminal = TerminalManager::new_with_scrollback(COLS, ROWS, 32).unwrap();
    terminal.set_compact_scrollback(true);
    terminal.process_data(b"\x1bc");
    assert!(terminal.compact_scrollback());
}

/// Output with the shapes real sessions have: SGR colours, inner blanks, an
/// empty line, a wrapped line, wide characters, a full-width coloured line
/// and short lines.
fn mixed_stream(cols: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"\x1b[31mred\x1b[0m plain\r\n");
    bytes.extend_from_slice(format!("start{}end\r\n", " ".repeat(30)).as_bytes());
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(format!("{}wrap\r\n", "y".repeat(cols + 7)).as_bytes());
    bytes.extend_from_slice(
        "\u{65e5}\u{672c}\u{8a9e} mixed \u{4e2d}\u{6587}\r\n"
            .repeat(3)
            .as_bytes(),
    );
    bytes.extend_from_slice(format!("\x1b[44m{}\x1b[0m\r\n", " ".repeat(cols)).as_bytes());
    for n in 0..40 {
        bytes.extend_from_slice(format!("line {n}: ok\r\n").as_bytes());
    }
    bytes
}

/// Everything the frontend reads back is the same with compact storage on
/// and off: viewport cells, per-line text, the full export and search hits.
#[test]
fn every_reader_agrees_between_modes_for_mixed_output() {
    let build = |compact: bool| {
        let terminal = TerminalManager::new_with_scrollback(COLS, ROWS, 64).unwrap();
        terminal.set_compact_scrollback(compact);
        terminal.process_data(&mixed_stream(COLS));
        terminal
    };
    let plain = build(false);
    let compact = build(true);
    assert_eq!(compact.scrollback_len(), plain.scrollback_len());
    let lines = plain.scrollback_len() + ROWS;
    assert!(
        lines > ROWS + 20,
        "the stream must reach the scrollback: {lines}"
    );

    for offset in 0..=plain.scrollback_len() {
        let plain_view = plain.get_cells_with_scrollback(offset, None, false, None);
        let compact_view = compact.get_cells_with_scrollback(offset, None, false, None);
        assert_eq!(
            plain_view, compact_view,
            "viewport cells differ at scroll offset {offset}"
        );
    }

    let trimmed = |text: Option<String>| text.map(|text| text.trim_end().to_string());
    for line in 0..lines {
        assert_eq!(
            trimmed(plain.line_text_at_absolute(line)),
            trimmed(compact.line_text_at_absolute(line)),
            "line {line}"
        );
    }

    // Plain storage pads a history row with trailing blanks, and text export
    // keeps them; compact history has none to keep. Screen rows are trimmed
    // in both modes.
    let export_lines = |terminal: &TerminalManager| -> Vec<String> {
        terminal
            .export_text()
            .lines()
            .map(|line| line.trim_end().to_string())
            .collect()
    };
    assert_eq!(export_lines(&plain), export_lines(&compact));
    for query in ["red", "start", "wrap", "mixed", "line 3"] {
        assert_eq!(
            plain.search_all(query, false),
            compact.search_all(query, false),
            "search for {query:?}"
        );
    }
}
