//! Name-existence gate for `docs/API.md`.
//!
//! `docs/API.md` is a hand-maintained navigation index over the workspace
//! crates' public surface. Its tables list types and functions per crate;
//! nothing compiled any of those names, so a rename could silently strand a
//! reader on a nonexistent item. This gate extracts the backticked names from
//! the **first column** of every table row inside each crate section and
//! asserts each name still exists as a public item in that crate's sources:
//! `pub struct/enum/trait/type/fn/const/static/mod`, or exported through a
//! `pub use` line (re-exports are counted as the exported name).
//!
//! Matching is deliberately a string-level existence check, not a rustdoc
//! dump: it needs no toolchain feature (rustdoc JSON is unstable) and no
//! compilation of the documented crates. It verifies *existence*, not
//! signatures or descriptions — prose drift between releases is the release
//! pass's job. Spans that do not reduce to a bare identifier (`...`,
//! `content_offset_*()` wildcards, `[_only]` abbreviations, prose fragments)
//! are skipped rather than failed; coverage comes from the concrete names
//! around them.
//!
//! Also asserted: the crate sections in `docs/API.md` match this test's
//! crate list, so a new sub-crate cannot quietly appear unindexed.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The crates `docs/API.md` documents, one `## <crate>` section each.
/// Section heading and workspace directory name must be identical.
const CRATES: &[&str] = &[
    "par-term-config",
    "par-term-fonts",
    "par-term-input",
    "par-term-keybindings",
    "par-term-terminal",
    "par-term-render",
    "par-term-settings-ui",
    "par-term-scripting",
    "par-term-tmux",
    "par-term-mux",
    "par-term-update",
    "par-term-acp",
    "par-term-ssh",
    "par-term-mcp",
];

/// Every name listed under a crate must exist in that crate's sources.
#[test]
fn api_index_names_exist_in_source() {
    let api_md = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/API.md");
    let text =
        fs::read_to_string(&api_md).unwrap_or_else(|e| panic!("read {}: {e}", api_md.display()));

    let sections = crate_sections(&text);
    assert_eq!(
        sections.len(),
        CRATES.len(),
        "docs/API.md crate sections changed; update CRATES in this test"
    );

    let mut failures: Vec<String> = Vec::new();
    for (crate_name, section_lines) in &sections {
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(crate_name)
            .join("src");
        let exported = exported_names(&src_dir);
        if exported.is_empty() {
            failures.push(format!(
                "{crate_name}: no public items found under {}",
                src_dir.display()
            ));
            continue;
        }
        for name in first_cell_candidates(section_lines) {
            if !exported.contains(&name) {
                failures.push(format!(
                    "{crate_name}: `docs/API.md` lists `{name}`, but no `pub \
                     struct/enum/trait/type/fn/const/static/mod` or `pub use` \
                     carries that name under {}",
                    src_dir.display()
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} name(s) in docs/API.md no longer resolve to a public item:\n  - {}",
        failures.len(),
        failures.join("\n  - ")
    );
}

/// Split the document into `(crate_name, section_lines)` pairs, one per
/// `## <crate>` heading whose heading matches an entry of [`CRATES`].
fn crate_sections(text: &str) -> Vec<(String, Vec<&str>)> {
    let mut sections: Vec<(String, Vec<&str>)> = Vec::new();
    let mut current: Option<(String, Vec<&str>)> = None;
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            if current.is_some() {
                sections.push(current.take().expect("checked above"));
            }
            let name = heading.trim();
            if CRATES.contains(&name) {
                current = Some((name.to_string(), Vec::new()));
                continue;
            }
            current = None;
            continue;
        }
        if let Some((_, lines)) = current.as_mut() {
            lines.push(line);
        }
    }
    if let Some(section) = current {
        sections.push(section);
    }
    sections
}

/// All backticked identifier candidates from the first cell of every table
/// row in the section (header and `---` separator rows yield nothing).
fn first_cell_candidates(lines: &[&str]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in lines {
        let Some(row) = line.strip_prefix('|') else {
            continue;
        };
        let Some((first_cell, _)) = row.split_once('|') else {
            continue;
        };
        if first_cell.trim().chars().all(|c| c == '-' || c == ' ') {
            continue; // column separator row
        }
        collect_candidates(first_cell, &mut out);
    }
    out
}

/// Push every verifiable identifier hidden in a first-column cell.
fn collect_candidates(cell: &str, out: &mut BTreeSet<String>) {
    for span in cell.split('`').skip(1).step_by(2) {
        for part in span.split(" / ") {
            // Strip an argument list and any generics: `f(x)` and
            // `Result<T>` reduce to `f` and `Result`.
            let base = part.split('(').next().unwrap_or(part);
            let base = base.split('<').next().unwrap_or(base).trim();
            let Some((prefix_segments, name)) = base.rsplit_once("::") else {
                if is_ident(base) {
                    out.insert(base.to_string());
                }
                continue;
            };
            // `manager::ScriptManager`: lowercase prefixes are module paths.
            if is_ident(name) {
                out.insert(name.to_string());
            }
            for segment in prefix_segments.split("::") {
                if is_ident(segment) && segment.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                {
                    out.insert(segment.to_string());
                }
            }
        }
    }
}

/// ASCII identifier test: used to skip prose spans like `...` or `a*b`.
fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Every name exported by the crate rooted at `src_dir`.
///
/// One pass over `*.rs` files: item keywords after `pub `, plus every
/// identifier on `pub use` lines (including brace-list continuations).
/// False positives in this set are harmless; a false negative would flag a
/// listed name, so the extraction leans inclusive.
fn exported_names(src_dir: &Path) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    collect_from_dir(src_dir, &mut names);
    names
}

fn collect_from_dir(dir: &Path, names: &mut BTreeSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_from_dir(&path, names);
        } else if path.extension().is_some_and(|e| e == "rs") {
            if let Ok(text) = fs::read_to_string(&path) {
                scan_source(&text, names);
            }
        }
    }
}

fn scan_source(text: &str, names: &mut BTreeSet<String>) {
    let mut in_brace_use = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("pub ") {
            in_brace_use = trimmed.contains('{') && !trimmed.contains('}');
            scan_pub_line(trimmed, names);
            continue;
        }
        if in_brace_use {
            for ident in ident_runs(trimmed) {
                names.insert(ident);
            }
            if trimmed.contains('}') {
                in_brace_use = false;
            }
        }
    }
}

/// Extract exported names from a line that starts with `pub `.
fn scan_pub_line(line: &str, names: &mut BTreeSet<String>) {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut index = 1; // skip the leading `pub`
    // Skip adjectives that may precede the item keyword.
    while index < tokens.len() && matches!(tokens[index], "async" | "unsafe" | "extern") {
        index += 1;
    }
    let Some(&kind) = tokens.get(index) else {
        return;
    };
    match kind {
        "use" => {
            for ident in ident_runs(&line[index..]) {
                names.insert(ident);
            }
        }
        "const" => {
            // `pub const NAME: T = …` vs `pub const fn name(…)`.
            if tokens.get(index + 1) == Some(&"fn") {
                push_name(tokens.get(index + 2).copied(), names);
            } else {
                push_name(tokens.get(index + 1).copied(), names);
            }
        }
        "struct" | "enum" | "trait" | "type" | "fn" | "mod" | "static" => {
            push_name(tokens.get(index + 1).copied(), names);
        }
        _ => {}
    }
}

/// Insert the identifier prefix of a name token (`Result<T>` → `Result`).
fn push_name(token: Option<&str>, names: &mut BTreeSet<String>) {
    if let Some(token) = token {
        let ident: String = token
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if is_ident(&ident) {
            names.insert(ident);
        }
    }
}

/// All identifier-shaped runs in a line (`A, B as C` → `A`, `B`, `C`).
fn ident_runs(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in line.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            current.push(c);
        } else {
            if is_ident(&current) {
                out.push(std::mem::take(&mut current));
            }
            current.clear();
        }
    }
    if is_ident(&current) {
        out.push(current);
    }
    out
}
