//! Headless timing of viewport cell extraction at owner-scale grid sizes.
//!
//! Opt-in, because a timing needs a quiet host and is not a pass/fail check.
//! `PAR_TERM_COMPACT_SCROLLBACK=1` stores the history compactly first.
//!
//! ```text
//! make bench-frame-path
//! ```

use std::hint::black_box;
use std::time::Instant;

use par_term_terminal::TerminalManager;

/// Grid sizes of a full window and of a large monitor.
const SIZES: [(usize, usize); 2] = [(200, 50), (400, 120)];
const WARMUP: u32 = 20;
const ITERATIONS: u32 = 200;

/// Output with the shapes a busy session has: coloured short lines, long
/// lines that wrap, wide characters and blank lines.
fn fill(terminal: &TerminalManager, cols: usize) {
    let mut bytes = Vec::new();
    for n in 0..12_000 {
        match n % 7 {
            0 => bytes.extend_from_slice(
                format!("\x1b[32m$\x1b[0m cargo build --release -p par-term [{n}]\r\n").as_bytes(),
            ),
            1 => bytes.extend_from_slice(format!("{}\r\n", "x".repeat(cols + 40)).as_bytes()),
            2 => bytes.extend_from_slice(
                format!("\x1b[33mwarning\x1b[0m: unused variable in module {n}\r\n").as_bytes(),
            ),
            3 => bytes.extend_from_slice(
                "\u{65e5}\u{672c}\u{8a9e} \u{4e2d}\u{6587} mixed text\r\n"
                    .repeat(4)
                    .as_bytes(),
            ),
            4 => bytes.extend_from_slice(b"\r\n"),
            5 => bytes.extend_from_slice(
                format!(
                    "src/app/render_pipeline/gpu_submit.rs:{}:5: note: in this expansion\r\n",
                    100 + n
                )
                .as_bytes(),
            ),
            _ => bytes.extend_from_slice(format!("test module_{n} ... ok\r\n").as_bytes()),
        }
    }
    terminal.process_data(&bytes);
}

/// Median of `samples` timings of one call, so a scheduler hiccup does not
/// set the number.
fn median_ns(mut samples: Vec<u64>) -> u64 {
    samples.sort_unstable();
    samples[samples.len() / 2]
}

#[test]
#[ignore = "timing measurement, not a pass/fail check (see the module docs)"]
fn viewport_extraction_cost() {
    let compact = std::env::var("PAR_TERM_COMPACT_SCROLLBACK").is_ok_and(|v| v == "1");
    for (cols, rows) in SIZES {
        let terminal = TerminalManager::new_with_scrollback(cols, rows, 10_000).unwrap();
        terminal.set_compact_scrollback(compact);
        fill(&terminal, cols);
        let scrolled = terminal.scrollback_len().saturating_sub(rows * 3).max(1);
        let time = |offset: usize, selection: Option<((usize, usize), (usize, usize))>| -> u64 {
            let mut samples = Vec::with_capacity(ITERATIONS as usize);
            for iteration in 0..WARMUP + ITERATIONS {
                let start = Instant::now();
                let cells = black_box(terminal.try_get_cells_with_scrollback(
                    offset,
                    selection,
                    selection.is_some(),
                ));
                let elapsed = start.elapsed().as_nanos() as u64;
                assert_eq!(cells.map(|cells| cells.len()), Some(cols * rows));
                if iteration >= WARMUP {
                    samples.push(elapsed);
                }
            }
            median_ns(samples)
        };

        println!(
            "EXTRACTION_BENCH {}",
            serde_json::json!({
                "cols": cols,
                "rows": rows,
                "compact_scrollback": compact,
                "live_view_ns": time(0, None),
                "history_view_ns": time(scrolled, None),
                "history_view_rectangular_selection_ns": time(
                    scrolled,
                    Some(((3, 2), (cols - 3, rows - 2)))
                ),
            })
        );
    }
}
