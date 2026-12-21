//! Transcript file writing helpers for the ACP harness.
//!
//! Provides a thread-safe, append-only transcript file that mirrors all
//! harness output so sessions can be reviewed after the fact.
//!
//! Every line that passes through [`println_tee`] is first sanitized by
//! [`sanitize_terminal_text`], so agent-derived text (chat chunks, tool
//! descriptions, error strings) can never carry raw terminal escape
//! sequences (OSC 52 clipboard writes, OSC 0 title sets, SGR, hyperlinks)
//! to the operator's terminal or the transcript (PT-004).

use std::fmt;
use std::io::Write as _;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

// ---------------------------------------------------------------------------
// Terminal-output sanitizer (PT-004)
// ---------------------------------------------------------------------------

/// Escape terminal-hostile bytes so the text is safe to print to a live
/// terminal or write into a transcript file.
///
/// ESC is shown as the two-character caret notation `^[` and every other C0
/// control (except `\n` and `\t`) plus C1 (U+0080–U+009F) is rendered in
/// caret/hex notation, mirroring `cat -v`. Printable text, `\n` and `\t`
/// pass through unchanged, so an OSC 52 clipboard write becomes the literal,
/// visible text `]52;c;...` instead of an executed sequence.
pub fn sanitize_terminal_text(input: &str) -> String {
    // Most lines are clean; return the original allocation when untouched.
    let dirty = input
        .chars()
        .any(|c| c == '\x1b' || (c.is_control() && c != '\n' && c != '\t'));
    if !dirty {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '\x1b' => out.push_str("^["),
            '\n' | '\t' => out.push(c),
            c if (c as u32) < 0x20 => {
                out.push('^');
                out.push((b'@' + c as u8) as char);
            }
            '\x7f' => out.push_str("^?"),
            c if ('\u{80}'..='\u{9f}').contains(&c) => {
                out.push_str(&format!("\\x{:02X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Transcript slot
// ---------------------------------------------------------------------------

static TRANSCRIPT_FILE: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();

/// Return the global transcript file slot (initialised lazily).
pub fn transcript_slot() -> &'static Mutex<Option<std::fs::File>> {
    TRANSCRIPT_FILE.get_or_init(|| Mutex::new(None))
}

/// Open (or create) the transcript file at `path` and store it in the global
/// slot. Creates parent directories as needed.
///
/// When `append` is false the call refuses to truncate an existing,
/// non-empty file (PT-035) and names the `--append-transcript` escape hatch
/// in the error. When `append` is true an existing file is opened for
/// appending instead of being truncated.
pub fn init_transcript(
    path: &Path,
    append: bool,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    if !append && path.is_file() && std::fs::metadata(path)?.len() > 0 {
        return Err(format!(
            "Transcript file {} already exists and is non-empty; \
             pass --append-transcript to append to it (or delete it first)",
            path.display()
        )
        .into());
    }
    let file = if append {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
    } else {
        std::fs::File::create(path)?
    };
    let mut guard = transcript_slot()
        .lock()
        .map_err(|_| "Transcript mutex poisoned")?;
    *guard = Some(file);
    Ok(())
}

// ---------------------------------------------------------------------------
// Tee writer
// ---------------------------------------------------------------------------

/// Write a line to stdout and, if a transcript file is open, to it as well.
pub fn println_tee(args: fmt::Arguments<'_>) {
    let mut line = String::new();
    let _ = fmt::write(&mut line, args);

    let line = sanitize_terminal_text(&line);

    {
        let stdout = std::io::stdout();
        let mut out = stdout.lock();
        let _ = writeln!(out, "{line}");
    }

    if let Ok(mut guard) = transcript_slot().lock()
        && let Some(file) = guard.as_mut()
    {
        let _ = writeln!(file, "{line}");
        let _ = file.flush();
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// PT-004: an OSC 52 clipboard write must not survive as a raw ESC byte.
    #[test]
    fn pt004_osc52_clipboard_sequence_is_escaped() {
        let dirty = "\x1b]52;c;aGVsbG8=\x07";
        let clean = sanitize_terminal_text(dirty);
        assert!(
            !clean.contains('\x1b'),
            "raw ESC must not survive: {clean:?}"
        );
        assert!(
            clean.contains("]52;c;"),
            "OSC payload must stay visible: {clean:?}"
        );
        assert!(clean.contains("^["), "ESC must print as ^[: {clean:?}");
    }

    /// PT-004: an OSC 0 title set must not survive as a raw ESC byte.
    #[test]
    fn pt004_osc0_title_sequence_is_escaped() {
        let clean = sanitize_terminal_text("\x1b]0;pwned\x07");
        assert!(!clean.contains('\x1b'));
        assert!(clean.contains("]0;pwned"));
    }

    /// PT-004: SGR colour sequences must not survive as raw ESC bytes.
    #[test]
    fn pt004_sgr_sequence_is_escaped() {
        let clean = sanitize_terminal_text("\x1b[31mRED\x1b[0m");
        assert!(!clean.contains('\x1b'));
        assert!(clean.contains("[31mRED"));
    }

    /// PT-004: the full hostile chunk from repro acp-04 emits no raw ESC.
    #[test]
    fn pt004_hostile_chunk_emits_no_raw_esc() {
        let chunk = "\x1b]52;c;aGVsbG8=\x07\x1b]0;pwned\x07\x1b[31mRED\x1b[0m";
        let line = sanitize_terminal_text(&format!("[chat:agent]\n{chunk}\n"));
        assert_eq!(line.matches('\x1b').count(), 0);
    }

    /// PT-004: clean text, newlines and tabs pass through byte-identical.
    #[test]
    fn pt004_clean_text_passes_through() {
        assert_eq!(sanitize_terminal_text("plain text"), "plain text");
        assert_eq!(
            sanitize_terminal_text("two\nlines\ttabbed"),
            "two\nlines\ttabbed"
        );
        assert_eq!(sanitize_terminal_text(""), "");
    }

    /// PT-004: other C0 controls and DEL are shown in caret notation.
    #[test]
    fn pt004_other_c0_controls_are_caret_escaped() {
        assert_eq!(sanitize_terminal_text("a\x07b"), "a^Gb");
        assert_eq!(sanitize_terminal_text("a\x00b"), "a^@b");
        assert_eq!(sanitize_terminal_text("a\x7fb"), "a^?b");
    }

    /// PT-004: C1 control bytes are hex-escaped, never passed raw.
    #[test]
    fn pt004_c1_controls_are_hex_escaped() {
        let clean = sanitize_terminal_text("a\u{9b}31mb");
        assert!(!clean.contains('\u{9b}'));
        assert!(clean.contains("\\x9B"));
    }

    /// PT-035: an existing non-empty transcript is refused without append.
    #[test]
    fn pt035_existing_nonempty_transcript_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tr.txt");
        std::fs::write(&path, "LINE1-KEEP\n").expect("seed file");

        let err = init_transcript(&path, false).expect_err("must refuse");
        assert!(
            err.to_string().contains("--append-transcript"),
            "error must name the flag: {err}"
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("read back"),
            "LINE1-KEEP\n",
            "refusal must leave the original file untouched"
        );
    }

    /// PT-035: an existing empty file is fine to truncate.
    #[test]
    fn pt035_empty_existing_file_is_allowed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tr.txt");
        std::fs::write(&path, "").expect("seed empty file");
        init_transcript(&path, false).expect("empty file may be truncated");
    }

    /// PT-035: --append-transcript opens the existing file for appending.
    #[test]
    fn pt035_append_mode_preserves_previous_content() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tr.txt");
        std::fs::write(&path, "LINE1-KEEP\n").expect("seed file");
        init_transcript(&path, true).expect("append must be allowed");
        println_tee(format_args!("new line"));
        let content = std::fs::read_to_string(&path).expect("read back");
        assert!(content.starts_with("LINE1-KEEP\n"));
        assert!(content.contains("new line"));
    }

    /// PT-035: a fresh path behaves exactly as before (create + truncate).
    #[test]
    fn pt035_fresh_file_still_works() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested/tr.txt");
        init_transcript(&path, false).expect("fresh path");
        println_tee(format_args!("first"));
        assert_eq!(
            std::fs::read_to_string(&path).expect("read back"),
            "first\n"
        );
    }
}
