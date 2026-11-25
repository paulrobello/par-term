//! Scrollback memory of recorded sessions, with and without compact storage.
//!
//! An opt-in measurement, never part of the normal suite: it replays private
//! session recordings, so it does nothing unless `PAR_TERM_RECORDINGS` names
//! the directory holding them. The largest `PAR_TERM_RECORDING_LIMIT`
//! recordings (default 7) after `PAR_TERM_RECORDING_SKIP` are each replayed
//! into their own terminal at the geometry and resizes the session had, and
//! the process reports its resident memory before and after the replays.
//! `PAR_TERM_COMPACT_SCROLLBACK=1` and `PAR_TERM_XTERM_RESIZE=1` switch those
//! settings on for every terminal. Recording content is never printed.
//!
//! ```text
//! PAR_TERM_RECORDINGS=<session-log-directory> PAR_TERM_COMPACT_SCROLLBACK=1 \
//! cargo test --profile dev-release -p par-term-terminal \
//!   --test scrollback_footprint -- --ignored --nocapture
//! ```

use std::io::BufRead;
use std::path::{Path, PathBuf};

use par_term_terminal::TerminalManager;
use serde_json::Value;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

/// Lines of history kept per terminal: the shipped default.
const SCROLLBACK_LINES: usize = 10_000;

/// Resident memory of this process in bytes.
fn resident_bytes() -> u64 {
    let pid = Pid::from_u32(std::process::id());
    let Ok(mut system) = System::new_with_specifics(
        RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
    ) else {
        return 0;
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    system.process(pid).map_or(0, |process| process.memory())
}

/// `"156x35"` as an asciicast resize event carries it.
fn parse_dims(text: &str) -> Option<(usize, usize)> {
    let (cols, rows) = text.split_once('x')?;
    Some((cols.trim().parse().ok()?, rows.trim().parse().ok()?))
}

fn header_size(path: &Path) -> (usize, usize) {
    let header = std::fs::File::open(path).ok().and_then(|file| {
        let mut line = String::new();
        let mut reader = std::io::BufReader::new(file);
        reader.read_line(&mut line).ok()?;
        serde_json::from_str::<Value>(&line).ok()
    });
    let field = |name: &str| {
        header
            .as_ref()
            .and_then(|header| header.get(name))
            .and_then(Value::as_u64)
            .map_or(0, |value| value as usize)
    };
    (field("width"), field("height"))
}

/// Feed one recording's output to `terminal`, resizing it as the session did.
fn replay(terminal: &mut TerminalManager, path: &Path) -> std::io::Result<(usize, usize)> {
    let file = std::fs::File::open(path)?;
    let mut reader = std::io::BufReader::with_capacity(1 << 20, file);
    let mut line = String::new();
    let (mut output_bytes, mut resizes) = (0, 0);
    while reader.read_line(&mut line)? != 0 {
        let event = serde_json::from_str::<Value>(&line).ok();
        line.clear();
        let Some(event) = event.as_ref().and_then(Value::as_array) else {
            continue;
        };
        let text = event.get(2).and_then(Value::as_str);
        match event.get(1).and_then(Value::as_str) {
            Some("o") => {
                if let Some(text) = text {
                    terminal.process_data(text.as_bytes());
                    output_bytes += text.len();
                }
            }
            // The session's own resizes, so rows are stored at the width they
            // had on screen at the time.
            Some("r") => {
                if let Some((cols, rows)) = text.and_then(parse_dims)
                    && terminal.resize(cols, rows).is_ok()
                {
                    resizes += 1;
                }
            }
            _ => {}
        }
    }
    Ok((output_bytes, resizes))
}

#[test]
#[ignore = "opt-in measurement over private session recordings (see the module docs)"]
fn recorded_sessions_resident_memory() {
    let Some(directory) = std::env::var_os("PAR_TERM_RECORDINGS") else {
        return;
    };
    let directory = PathBuf::from(directory);
    let number = |name: &str| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
    };
    let skip = number("PAR_TERM_RECORDING_SKIP").unwrap_or(0);
    let limit = number("PAR_TERM_RECORDING_LIMIT").unwrap_or(7);
    let compact = std::env::var("PAR_TERM_COMPACT_SCROLLBACK").is_ok_and(|v| v == "1");
    let reflow = std::env::var("PAR_TERM_XTERM_RESIZE").is_ok_and(|v| v == "1");

    let mut recordings: Vec<PathBuf> = std::fs::read_dir(&directory)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "cast"))
        .collect();
    // Largest first: a long session is the one whose history reaches the cap.
    recordings.sort_by_key(|path| std::cmp::Reverse(path.metadata().map_or(0, |meta| meta.len())));
    let recordings: Vec<PathBuf> = recordings.into_iter().skip(skip).take(limit).collect();
    assert!(
        !recordings.is_empty(),
        "no recordings in {}",
        directory.display()
    );

    let mut terminals: Vec<(PathBuf, TerminalManager)> = recordings
        .into_iter()
        .map(|path| {
            let (cols, rows) = header_size(&path);
            let terminal =
                TerminalManager::new_with_scrollback(cols.max(1), rows.max(1), SCROLLBACK_LINES)
                    .expect("terminal without a PTY");
            terminal.set_compact_scrollback(compact);
            terminal.set_xterm_resize(reflow);
            (path, terminal)
        })
        .collect();

    let before = resident_bytes();
    let mut sessions = Vec::new();
    for (path, terminal) in terminals.iter_mut() {
        let (output_bytes, resizes) = replay(terminal, path).expect("read the recording");
        sessions.push(serde_json::json!({
            "recording": path.file_name().unwrap().to_string_lossy(),
            "output_bytes": output_bytes,
            "resizes": resizes,
            "grid": terminal.dimensions(),
            "scrollback_lines": terminal.scrollback_len(),
        }));
    }
    let after = resident_bytes();

    println!(
        "SCROLLBACK_FOOTPRINT {}",
        serde_json::json!({
            "compact_scrollback": compact,
            "xterm_resize": reflow,
            "terminals": terminals.len(),
            "resident_before_bytes": before,
            "resident_after_bytes": after,
            "history_bytes": after.saturating_sub(before),
            "sessions": sessions,
        })
    );
}
