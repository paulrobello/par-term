# Extract par-term-badge Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move the badge code (state, format interpolation, egui render) out of the root crate into a new `par-term-badge` sub-crate, with no behavior change and no public-API breakage in published sub-crates.

**Architecture:** `src/badge.rs` becomes a sub-crate whose only dependencies are `par-term-config` (already a sub-crate; it defines `Profile`) and `egui` (already a workspace dependency). The root crate keeps a `badge` module that re-exports the sub-crate's items, so every existing `crate::badge::X` path keeps compiling unchanged. This is the first extraction of card `01a21e98268075e9be7954a2c66d58c4` (criterion 2); it was chosen from measured counts because it is the smallest cohesive unit in the plan and takes no dependency on `WindowState`.

**Tech Stack:** Rust (edition 2024), cargo workspace, egui 0.37.

**Spec:** kanban card `01a21e98268075e9be7954a2c66d58c4` ("Extract par-term-ui / par-term-session / par-term-badge from the root crate"), re-scoped note of 2026-11-28. No separate design doc: this is a mechanical extraction with one design decision (the re-export shim), recorded here.

## Global Constraints

- Root crate is `par-term` 0.57.0; workspace `rust-version = "1.100"`, `edition = "2024"`, license and repository inherited via `edition.workspace = true` etc. (see `par-term-update/Cargo.toml` for the template).
- `egui` is `0.37` with workspace features `default_fonts`, `monochrome_emoji_fonts`; the sub-crate uses `egui.workspace = true`. The badge code also calls `base64`, `hostname`, `parking_lot` and `log` by full path, so each is a dependency of the new crate (all are workspace dependencies).
- `par-term-config` is `0.20.0` (the version in every dependent's `Cargo.toml`).
- A new crate's own `version` starts at `0.1.0`; its `description` is literal, not inherited.
- **No `Co-Authored-By` trailer.** Stage files by explicit path, never `git add -A`.
- Do not change what the badge does. The moved code is byte-identical apart from its `use` lines.
- The root crate's public surface must not change: `par_term::badge::BadgeState` etc. must still resolve for any external user (the crate is published).
- Files stay under 500 production lines; `make check-line-counts` is part of the gate.
- Sub-crate dependency graph: `par-term-badge` joins Layer 2 (depends on `par-term-config` only). Add it to the "Sub-Crate Dependency Graph" in `CLAUDE.md` and to `docs/architecture/CRATE_STRUCTURE.md`.

## Review Focus

1. `render_badge` must keep taking the egui `Context` and the same five arguments; a changed argument order would silently misplace the badge. Task 3 pins it with a compile-time call that must compile unchanged.
2. `BadgeState::new`/`update_config` read `Config` fields; if a field is private to the root crate's `Config` re-export the move fails to compile (caught by the gate). Task 2 verifies by compiling the sub-crate alone before touching the root.
3. Tests inside `src/badge.rs` move with it and must keep running under `cargo test -p par-term-badge`; a test that silently stops running reads as green. Task 3 counts them before and after.
4. `#[cfg(test)]`-only helpers referenced from other root-crate test modules (for example `widget_click_tests.rs` constructing `SessionVariables`) must remain reachable. Task 4 keeps `widget_click_tests.rs` compiling unchanged.
5. A missing `pub` on an item the root crate re-exports (for example a `pub(crate)` left on a now-external type) is a compile error, not a silent change; the `check-nomux` leg and the `--all-features` lint both compile the re-export path. Task 5 runs both.

---

### Task 1: Create the `par-term-badge` crate skeleton

**Files:**
- Create: `par-term-badge/Cargo.toml`
- Create: `par-term-badge/src/lib.rs` (module docs and `#![forbid(unsafe_code)]` only, in this task)
- Modify: `Cargo.toml` (root): add `"par-term-badge"` to `[workspace].members`, keep alphabetical order between `par-term-acp` and `par-term-config`
- Modify: `Cargo.toml` (root): add `par-term-badge = { path = "par-term-badge", version = "0.1.0" }` to `[dependencies]` beside `par-term-config`. The internal crates are declared there directly, not under `[workspace.dependencies]`.

- [ ] **Step 1: Write the manifest**

`par-term-badge/Cargo.toml`:

```toml
[package]
name = "par-term-badge"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
authors = ["Paul Robello <probello@gmail.com>"]
description = "Profile badge state, format interpolation and egui rendering for par-term"
license.workspace = true
repository.workspace = true
keywords = ["terminal", "badge", "egui"]
categories = ["gui"]

[dependencies]
# Configuration types (Config) and the Profile type
par-term-config = { path = "../par-term-config", version = "0.20.0" }

# Immediate-mode GUI used only by render_badge
egui.workspace = true

# Base64 decoding for OSC 1337 SetBadgeFormat (decode_badge_format)
base64.workspace = true

# The session variables behind the badge text are shared between the app and
# the renderer
parking_lot.workspace = true

# Local hostname for the default session variables
hostname.workspace = true

# Warning when a badge format is refused
log.workspace = true
```

- [ ] **Step 2: Add it to the workspace**

In the root `Cargo.toml`, insert `"par-term-badge"` into `members` after `"par-term-acp"`. (The root dependency line is added in Task 3, once there is something to depend on.)

- [ ] **Step 3: Write the stub library**

`par-term-badge/src/lib.rs`:

```rust
//! Profile badge for par-term: the text shown in the top-right corner of a
//! terminal window, its state, and its egui rendering.
#![forbid(unsafe_code)]
```

- [ ] **Step 4: Verify the empty crate builds and the workspace metadata is valid**

Run: `cargo metadata --no-deps --format-version 1 > /dev/null && cargo check -p par-term-badge`
Expected: exit 0, no warnings about the new crate.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml par-term-badge/Cargo.toml par-term-badge/src/lib.rs
git commit -m "chore(badge): add the par-term-badge crate skeleton"
```

### Task 2: Move `src/badge.rs` into the crate

**Files:**
- Move: `src/badge.rs` to `par-term-badge/src/lib.rs` (replacing the stub body; keep the stub's `#![forbid(unsafe_code)]` and the crate-level doc comment)
- Delete: `src/badge.rs`

**Interfaces:**
- Produces (all `pub`, unchanged signatures): `SessionVariables`, `BadgeState` (`new(&Config)`, `update_config(&mut self, &Config)`, `apply_profile_settings(&mut self, &Profile)`, and the other existing methods), `interpolate_badge_format(&str, &SessionVariables) -> String`, `decode_badge_format(&str) -> Option<String>`, `BadgeInsets { top, bottom, right }`, `render_badge(&egui::Context, &BadgeState, f32, f32, &BadgeInsets)`.

- [ ] **Step 1: Record the test count before the move**

Run: `grep -c '#[test]' src/badge.rs`
Expected: 11 on 2026-11-28 at `4697a153`. Count from the source: a `cargo test` filter cannot isolate these tests. `badge::` and `badge::tests` are substring filters that also match the 4 tests in `app::tab_ops::profile_badge::tests`, and the anchored form `^badge::tests::` matches none. The after-count in Task 3 uses `cargo test -p par-term-badge`, which runs only the moved crate's tests.

- [ ] **Step 2: Move the file and rewrite its two `use` lines**

Move the file, then in `par-term-badge/src/lib.rs` replace

```rust
use crate::config::Config;
use crate::profile::Profile;
```

with

```rust
use par_term_config::{Config, Profile};
```

Change nothing else in the file. Every `crate::` path that remains must be one of these two; verify with `rg -n 'crate::' par-term-badge/src/lib.rs`, which must print only the two replaced lines' region (zero `crate::config`/`crate::profile` left).

- [ ] **Step 3: Compile the sub-crate alone, before touching the root**

Run: `cargo check -p par-term-badge && cargo test -p par-term-badge`
Expected: exit 0. The `cargo test` line reports the same `N passed` as Step 1 (those tests now live in this crate). If it reports a different number, a `#[cfg(test)]` module was left behind or duplicated: stop and fix before continuing.

- [ ] **Step 4: Commit**

```bash
git add par-term-badge/src/lib.rs src/badge.rs
git commit -m "refactor(badge): move badge state and rendering into par-term-badge"
```

### Task 3: Restore the root crate's `badge` path with a re-export

**Files:**
- Create: `src/badge.rs` (the shim, about 10 lines)

**Interfaces:**
- Consumes: every `pub` item from `par_term_badge` (Task 2's Produces list).
- Produces: `crate::badge::SessionVariables`, `crate::badge::BadgeState`, `crate::badge::BadgeInsets`, `crate::badge::render_badge`, `crate::badge::interpolate_badge_format`, `crate::badge::decode_badge_format`, each identical to the sub-crate's item.

- [ ] **Step 1: Add the dependency to the root crate**

In the root `Cargo.toml` `[dependencies]`, add `par-term-badge.workspace = true` beside the other internal `par-term-*.workspace = true` lines.

- [ ] **Step 2: Write the shim**

`src/badge.rs`:

```rust
//! Profile badge. The implementation lives in the `par-term-badge` crate;
//! this module keeps the `crate::badge::…` path that the rest of the root
//! crate uses.
pub use par_term_badge::*;
```

- [ ] **Step 3: Verify every existing call site compiles unchanged**

Run: `rg -n 'crate::badge' src --glob '*.rs' | wc -l` then `cargo check -p par-term --all-features`
Expected: the check exits 0. No call site file is modified in this task (`git status` shows only the manifest, the lock file, the moved file and the shim). A raw count of `crate::badge` is not a useful check here: it includes the shim's own doc comment.

- [ ] **Step 4: Verify the render call compiles with its original arguments**

Run: `rg -n 'render_badge\(ctx, badge, size.width as f32, size.height as f32, &insets\);' src/app/render_pipeline/egui_submit.rs`
Expected: exactly one match, line 514, unchanged.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml src/badge.rs
git commit -m "refactor(badge): re-export par-term-badge from the root crate"
```

### Task 4: Confirm nothing moved out of reach of the root crate's tests

**Files:**
- No production changes. Inspect only; edit a test file only if it genuinely fails to compile, and record why.

- [ ] **Step 1: The root crate's own tests still see the badge types**

Run: `cargo test -p par-term --lib --no-run`
Expected: exit 0. This compiles `status_bar/widget_click_tests.rs` and `snippets/mod.rs`, which use `crate::badge::SessionVariables`.

- [ ] **Step 2: The root crate's lib tests still pass**

Run: `cargo test -p par-term --lib -- status_bar snippets`
Expected: exit 0, 0 failed.

- [ ] **Step 3: The badge tests run from their new home**

Run: `cargo test -p par-term-badge 2>&1 | grep -E '^test result'`
Expected: the same `N passed` recorded in Task 2 Step 1.

- [ ] **Step 4: Commit (only if a test file needed a fix; otherwise skip)**

Only if Step 1 or 2 required an edit, commit that edit alone with a message naming the file and the reason.

### Task 5: Documentation and the full gate

**Files:**
- Modify: `CLAUDE.md` (Sub-Crate Dependency Graph): add `par-term-badge → par-term-config` under Layer 2
- Modify: `docs/architecture/CRATE_STRUCTURE.md`: add the new crate in the same place the other Layer 2 crates are listed
- Modify: `docs/API.md`: add a `par-term-badge` section following the existing per-crate section format, listing the six public items; add it to the Table of Contents in alphabetical position

- [ ] **Step 1: Update the dependency graph in `CLAUDE.md`**

Add one line under "Layer 2 — Depend on par-term-config": `  par-term-badge        → par-term-config`. Do not reorder the existing lines.

- [ ] **Step 2: Update `docs/architecture/CRATE_STRUCTURE.md`**

Find how the Layer 2 crates are listed (a table or list) and add `par-term-badge` with a one-line description: "Profile badge state, format interpolation and egui rendering". Match the surrounding format exactly.

- [ ] **Step 3: Add the `par-term-badge` section to `docs/API.md`**

A section of the same shape as the others:

```markdown
## par-term-badge

The profile badge shown in the top-right corner of a terminal window: its state, the format interpolation that produces its text, and its egui rendering.

| Function / Type | Description |
|------|-------------|
| `BadgeState` | The badge's enabled flag, text, colour, alpha and margins. |
| `BadgeState::new` | Build badge state from the config. |
| `BadgeState::update_config` | Re-read the settings that can change at runtime. |
| `BadgeState::apply_profile_settings` | Apply a profile's badge format and overrides. |
| `SessionVariables` | The values a badge format can interpolate (profile, session, directory, …). |
| `interpolate_badge_format` | Substitute `\(name)` references in a badge format. |
| `decode_badge_format` | Decode a base64 badge format from a profile source. |
| `BadgeInsets` | Space the badge must avoid: tab bar, status bar, side panels. |
| `render_badge` | Draw the badge with egui. |
```

Add `- [par-term-badge](#par-term-badge)` to the Table of Contents between `par-term-acp` and `par-term-config`.

- [ ] **Step 4: The API index gate accepts the new names**

Run: `cargo test -p par-term --test api_index`
Expected: exit 0 (every name in the new section exists as a `pub` item).

- [ ] **Step 5: Run the full CI-parity gate**

Run: `make checkall-ci > /tmp/badge-gate.log 2>&1; echo "EXIT=$?"; grep -E 'test result: FAILED|^error:|CI-parity checks passed' /tmp/badge-gate.log`
Expected: `EXIT=0` and `CI-parity checks passed!`, with no `test result: FAILED` line.

- [ ] **Step 6: Commit**

```bash
git add CLAUDE.md docs/architecture/CRATE_STRUCTURE.md docs/API.md
git commit -m "docs(badge): document the par-term-badge crate"
```

### Task 6: Record the blast-radius measurement on the card

**Files:**
- No repo files. Writes to the kanban card only, and only from the primary session.

- [ ] **Step 1: Take the "before" impact from the pre-extraction commit**

On a checkout of the commit before Task 1 (`4697a153`), use parsight `get_impact` on the `badge` module's public items and record the dependent count it reports. If parsight cannot be pointed at an older revision, record that plainly and use the count from the current tree's index taken before the extraction was indexed; state which one you used.

- [ ] **Step 2: Reindex and take the "after" count**

Run parsight `index_directory` on the repo, then the same `get_impact` on `par_term_badge`'s items. Record the number.

- [ ] **Step 3: Write both numbers and what they mean to the card**

Append to card `01a21e98268075e9be7954a2c66d58c4`: the before and after dependent counts, the exact command or tool call used for each, and which commit each was taken on. Do not check criterion 3 unless after is lower than before and both were measured the same way; if the hub (`WindowState`/`Config`) dependent count did not go down, say so, because a single small extraction may not move a hub's count.

---

## Execution notes (2026-11-28)

Executed in worktree `badge-extract` in two commits instead of six: the empty skeleton warned about unused dependencies, so Tasks 1 and 2 were combined into one atomic commit (the crate only means something once it holds the code), and Tasks 4 and 6 verify rather than change. Gate: `make checkall-ci` exit 0, 77 suites, 3,889 passed.

Criterion 3 of the card is **not met** by this extraction and the plan should not pretend otherwise: files depending on the badge items number 9 before and 9 after, because the re-export keeps every reference valid. Reducing the hub's blast radius needs further extractions.
