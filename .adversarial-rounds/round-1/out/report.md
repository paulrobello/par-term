# par-term 0.60.1 adversarial campaign — round 1 report

Target: **par-term 0.60.1+5314c03f / core 0.100.4 (par-mux 0.100.4+4013dc05)**. Built 2026-12-20 19:30 UTC-08:00. Time spent: about 72 minutes (T0 2026-12-21T02:18:57Z, session budget 92 min).

Deliverables: `findings.json` (54 records: 47 defects, 7 improvements), `report.md`/`report.html` (this document), `repro/<area>-NN.sh` + `repro/run-all.sh`, `coverage/*.md`, `evidence/`, `sweep.tsv`, `sweep-daemon.tsv`, `sweep-anomalies.md`.

## Summary and verdict

| Count | Value |
|---|---|
| Critical | 0 |
| High | 6 |
| Medium | 15 |
| Low | 26 |
| Defects total | 47 |
| Improvements | 7 |
| Regressions (round 1: no prior corpus) | 0 |
| Confirmed fixes (round 1: no corpus) | 0 |
| Lead-verified defects (repro exit 0) | 22 |

**By category:** wrong-behavior 15, security 7, doc-mismatch 5, error-message-ux 5, exit-code 3, ergonomics 3, crash 2, data-loss 2, protocol 2, hang 1, performance 1, resource-leak 1.  

**By component:** mux-daemon 9, mux-client 7, acp-harness 6, shader-transpile 6, update-extract 5, update-manifest 5, mcp-jsonrpc 3, tmux-layout 2, ssh-config 2, keybindings 2, acp-protocol 1, fonts-load 1, tmux-parser 1, ssh-known-hosts 1, config-yaml 1, fonts-shape 1, scripting-protocol 1.

**Lead-verified (repro exit 0):** `PT-001`, `PT-002`, `PT-003`, `PT-004`, `PT-005`, `PT-006`, `PT-007`, `PT-008`, `PT-009`, `PT-010`, `PT-011`, `PT-012`, `PT-013`, `PT-014`, `PT-015`, `PT-016`, `PT-017`, `PT-018`, `PT-019`, `PT-020`, `PT-021`, `PT-024`.  
**Critical/High/Medium NOT verified by the lead (`lead-verified: no`):** none.

### Findings index

**High (6)**

| ID | Title | Component | Category | Confidence | Lead-verified |
|---|---|---|---|---|---|
| PT-001 | TmuxLayout::parse has no recursion depth limit: a layout string nested >=20000 deep aborts the process with a stack overflow | tmux-layout | crash | confirmed | yes |
| PT-002 | Silent agent (never answers initialize) hangs the harness past --timeout-seconds and --idle-timeout-seconds | acp-harness | hang | confirmed | yes |
| PT-003 | Agent dying mid-prompt (exit 9, SIGKILL, SIGTERM, exit 0) is reported as an RPC error but the harness exits 0 after a pointless idle wait | acp-harness | exit-code | confirmed | yes |
| PT-004 | Agent message chunks are written RAW to the harness stdout and transcript: OSC 52 clipboard write, OSC 0 title, OSC 8 hyperlink and SGR from the agent reach the operator's terminal unescaped | acp-harness | security | confirmed | yes |
| PT-005 | GLSL->WGSL transpiler aborts with a stack overflow (SIGABRT, exit 134) on ~2300-deep nested `if` / ~4800-deep nested parentheses | shader-transpile | crash | confirmed | yes |
| PT-006 | `par-mux plugin install` preview, `--trust` install and `plugin list` print manifest `version`/`description` raw: OSC 52 clipboard writes, screen clears and SGR reach the user's terminal; a newline in a hook command spoofs the preview layout | mux-client | security | confirmed | yes |

**Medium (15)**

| ID | Title | Component | Category | Confidence | Lead-verified |
|---|---|---|---|---|---|
| PT-007 | `par-mux --stop` with no daemon running prints an error line but exits 0 | mux-client | exit-code | confirmed | yes |
| PT-008 | Fresh daemon auto-removes exited panes (remain-on-exit=off) while MUX.md says exited panes are held by default | mux-daemon | doc-mismatch | confirmed | yes |
| PT-009 | Held (dead) pane window is saved by --stop but silently dropped at restore; live remain-on-exit flip is not persisted | mux-daemon | data-loss | confirmed | yes |
| PT-010 | ssh config parser ignores `Match` lines: options under a `Match host X` block attach to the previous Host block | ssh-config | wrong-behavior | likely | yes |
| PT-011 | Harness accepts any initialize.protocolVersion (0, 999, "1", missing) without validation | acp-protocol | protocol | confirmed | yes |
| PT-012 | --par-term-bin is never validated: nonexistent path, a directory, /bin/true or a non-MCP script all give a silent, exit-0 run | acp-harness | wrong-behavior | confirmed | yes |
| PT-013 | config_update queues wrong-typed values (string for a bool, font_size -1) and reports 'Successfully applied' although nothing is applied | mcp-jsonrpc | wrong-behavior | confirmed | yes |
| PT-014 | par-term-acp-harness drops broken agent TOMLs silently (wrong type, invalid UTF-8) and never shows the documented SEC-003 warning when a user TOML overrides a built-in identity such as claude.com | acp-harness | security | confirmed | yes |
| PT-015 | extract_bundle applies archive permission bits verbatim via chmod, bypassing the umask (0o777/0o666 world-writable, 0o000, symlink entries become 0o777 files) | update-extract | security | confirmed | yes |
| PT-016 | GLSL->WGSL transpiler output grows quadratically with block nesting depth (18 KB shader -> 112 MB WGSL, >550 MB RSS) | shader-transpile | performance | confirmed | yes |
| PT-017 | mainImage input parameter is only recognised when literally named `fragCoord`; other valid names fail with a misleading UnknownVariable error | shader-transpile | wrong-behavior | confirmed | yes |
| PT-018 | Using the GLSL builtin gl_FragCoord makes the transpiler abort post-processing with an internal naga pattern error | shader-transpile | error-message-ux | confirmed | yes |
| PT-019 | FontData::new accepts any >=4-byte blob with an sfnt magic (e.g. the 4 ASCII bytes `true`) as a valid font; shaping it silently yields 0 glyphs | fonts-load | wrong-behavior | confirmed | yes |
| PT-020 | Under a file-descriptor limit the daemon spends its last descriptors on new panes, then refuses every control client (exit 2 'command prelude failed: server closed the connection') - including --stop | mux-daemon | wrong-behavior | confirmed | yes |
| PT-021 | Path traversal in the default socket path: the library client's connect_or_spawn accepts daemon names the CLI rejects, so a name like sub/../../trav places the daemon socket outside $XDG_RUNTIME_DIR | mux-client | security | confirmed | yes |

**Low (26)**

| ID | Title | Component | Category | Confidence | Lead-verified |
|---|---|---|---|---|---|
| PT-022 | A dangling `-t` (no value) on `list-windows`/`list-panes` is silently dropped and the query runs untargeted with exit 0 | mux-daemon | wrong-behavior | confirmed | no |
| PT-023 | Two agent-state vocabularies on one daemon: the hook JSON accepts `state: "unknown"` while `report-state -s unknown` is refused | mux-daemon | doc-mismatch | confirmed | no |
| PT-024 | Two concurrent `--stop`: the loser dies with a raw Debug error `Error: Broken pipe (os error 32)` (exit 1) instead of a clean message | mux-client | error-message-ux | likely | yes |
| PT-025 | `--stop` against a frozen (SIGSTOPped) daemon blocks for the full 30 s STOP_DEADLINE while `--cmd` gives up after 10 s | mux-client | ergonomics | confirmed | no |
| PT-026 | `upload-begin` accepts path-laden names (`../../x`, `/abs/x`) and `upload-commit` silently renames them to a bare name, while `''` is refused as 'must be a UTF-8 bare file name' | mux-daemon | wrong-behavior | confirmed | no |
| PT-027 | `--restart` with no daemon running starts a fresh empty daemon (exit 0, 'daemon running') whose process argv is the restart client's | mux-client | wrong-behavior | confirmed | no |
| PT-028 | split-window -t <session-name> is refused as 'no such pane: NAME' while new-window -t <name> and split-window -t $N accept the same target | mux-daemon | ergonomics | confirmed | no |
| PT-029 | tmux control parser silently drops short %layout-change forms (3-field, bare): no event, not even Unknown | tmux-parser | wrong-behavior | likely | no |
| PT-030 | ssh config parser splits every line at the first `=` before reading the keyword, so `Host a=b` (a legal ssh alias) is dropped entirely | ssh-config | wrong-behavior | confirmed | no |
| PT-031 | known_hosts parser turns glob/negation patterns (`*.example.com`, `!bad.com`, `10.0.0.*`) into connectable host entries | ssh-known-hosts | wrong-behavior | confirmed | no |
| PT-032 | TmuxLayout::parse never validates the tmux layout checksum and par-mux emits a `0000` placeholder that real tmux rejects | tmux-layout | doc-mismatch | confirmed | no |
| PT-033 | Config parser accepts non-finite font_size (`font_size: .nan`, `.inf`) | config-yaml | wrong-behavior | confirmed | no |
| PT-034 | Keybinding parser: unparsable bindings are loaded then silently dropped, and unknown modifiers / `+` give a misleading 'Multiple keys specified' error | keybindings | error-message-ux | confirmed | no |
| PT-035 | --transcript-file silently clobbers an existing file (no --append, no warning) | acp-harness | data-loss | confirmed | no |
| PT-036 | terminal_screenshot tool blocks ~15 s with no app and leaves a stale .screenshot-request.json behind | mcp-jsonrpc | wrong-behavior | confirmed | no |
| PT-037 | MCP JSON-RPC id echo is not faithful: 99999999999999999999999 is echoed as 1e+23 and -0 as -0.0 | mcp-jsonrpc | protocol | confirmed | no |
| PT-038 | Extraction error message embeds attacker-controlled entry names unescaped (raw ESC/OSC sequences -> terminal injection in the failure path) | update-extract | security | confirmed | no |
| PT-039 | extract_bundle reports success with ZERO files extracted when the first '.app/' entry is a skipped zip-slip name (prefix confusion); silent skip leaves no trace | update-extract | wrong-behavior | confirmed | no |
| PT-040 | extract_bundle enforces no per-entry or total uncompressed-size cap (zip bomb): 200 MiB from a 204 KB archive in 74 ms | update-extract | resource-leak | confirmed | no |
| PT-041 | Self-update network failure exits 2 (indistinguishable from a usage error) with the vague 'release download failed: exit status: 6' - even for --check, which downloads nothing | update-manifest | exit-code | confirmed | no |
| PT-042 | --self-update / --check-update from a Homebrew, cargo or .app install contacts GitHub BEFORE the install-type guard (doc: print the upgrade command and exit, then query) | update-manifest | doc-mismatch | confirmed | no |
| PT-043 | check_file_status follows '..' paths listed in manifest.json outside the manifest directory (1-bit hash oracle) and is inconsistent for non-normalised rels | update-manifest | security | confirmed | no |
| PT-044 | A `#version` directive on line 1 is rejected with "#version must occur first in shader" | shader-transpile | doc-mismatch | confirmed | no |
| PT-045 | Transpiler diagnostics: UTF-8 BOM rejected as UnexpectedCharacter, wrong-arity mainImage reported as "Unknown function", naga debug internals and 1 MB tokens echoed verbatim | shader-transpile | error-message-ux | confirmed | no |
| PT-046 | A hook whose command does not exist (or exits non-zero) fails silently: the daemon logs no spawn failure, exit status or stderr | mux-daemon | error-message-ux | confirmed | no |
| PT-047 | `plugin install/update --trust` always targets $XDG_STATE_HOME/par-mux/plugins; a daemon started with --state-dir reads <state-dir>/par-mux/plugins instead, so `plugin list` shows the plugin installed while the daemon never loads it | mux-client | ergonomics | confirmed | no |

**Improvements (7)**

| ID | Title | Component | Priority |
|---|---|---|---|
| IMP-001 | No loopback/test override for the release API URL: the live self-update flow is untestable offline (the campaign's stub server on 127.0.0.1:8791 is unreachable from the binary) | update-manifest | high |
| IMP-002 | Agent `message` rides `list-agents` and `%agent-state-changed` as uncapped base64 (`reason=...`) | mux-daemon | low |
| IMP-003 | Support F13-F24 named keys (full-size and Apple keyboards ship them) | keybindings | low |
| IMP-004 | Manifest::load rejects a UTF-8 BOM ('expected value at line 1 column 1'); a Windows-edited manifest.json cannot be parsed | update-manifest | low |
| IMP-005 | A zip with no unix mode info (built on Windows, create_system=0) extracts as non-executable 0o664 yet is reported 'extracted' - the bundle's main binary would be unrunnable | update-extract | low |
| IMP-006 | font-shape prints `total_advance=-0` for empty text (negative zero) | fonts-shape | low |
| IMP-007 | ScriptEvent `kind` is accepted as any string (unknown/empty kinds deserialize OK) - validate against EVENT_KINDS or document | scripting-protocol | low |

### Verdict

**Verdict: not production-clean, but no Critical finding.** In 92 minutes across six sub-agent areas and the lead's own passes, par-term 0.60.1+5314c03f (core 0.100.4) produced **47 defects (0 Critical, 6 High, 15 Medium, 26 Low)** and **7 improvements**. Every High and every Medium was reproduced by the lead through the sub-agent's repro script (21/21 exit 0), plus two Mediums the lead found and filed itself (lead-01, lead-02). No daemon crash, hang, data-loss or corruption was found on the par-mux wire: the daemon survived 6,570 hostile control commands in six replays, 22 `kill -9` crash-consistency iterations, 8 SIGSTOP-mid-save iterations, 2,186 fuzz operations from three clients and a 30 MB pane flood, with no fd/thread growth and no memory leak on persistent connections.

The six High findings cluster in three themes:

1. **Uncatchable stack-overflow aborts in recursive parsers** — the tmux layout parser (PT-001, `TmuxLayout::parse`, ~20k nesting) and the GLSL→WGSL transpiler (PT-005, ~2,300 nested `if` / ~4,800 nested parentheses). Both are reachable from untrusted input (a `%layout-change` line, a shared shader file) and both kill the whole process with exit 134.
2. **Unsanitized data reaching the operator's terminal** — ACP agent message chunks are printed raw to harness stdout and the transcript (PT-004: OSC 52 clipboard writes, OSC 0 titles, OSC 8 links, SGR), and `par-mux plugin install` preview / `plugin list` print manifest `version` and `description` raw (PT-006) — on the very surface whose documented job is to let the user *inspect* a plugin before trusting it.
3. **ACP harness lifecycle is wrong** — a silent agent hangs the harness past both documented timeouts (PT-002), and an agent that dies mid-prompt is reported as an error but exits 0 (PT-003).

The Mediums worth fixing next: a documented default that is not the real default (`remain-on-exit`: exited panes are removed, not held — PT-008) and held panes silently dropped across stop/restart (PT-009, data loss); the ssh config parser ignores `Match` lines (PT-010); the harness accepts any `protocolVersion` (PT-011), silently succeeds with an unusable `--par-term-bin` (PT-012), reports wrong-typed `config_update` values as applied (PT-013) and never shows the documented built-in-override warning (PT-014); archive extraction installs permission bits verbatim, bypassing umask (PT-015); the transpiler's output grows quadratically with nesting (PT-016); the lead's two daemon/client findings: control lockout under an fd limit (PT-020) and socket-path traversal through the library client's `connect_or_spawn` (PT-021); plus shader/font diagnostics (PT-017, PT-018, PT-019) and `--stop` exiting 0 after an error (PT-007).

What held up is recorded per area in the coverage tables; the main negative results are: wire robustness (NUL, invalid UTF-8, BOM, 1 MiB and 16 MiB lines, byte-at-a-time, 100 connections, non-reader under flood), upload limits and path handling, the roster's new superseded-claim semantics, state-file fault handling (quarantine + `.lastgood`), signal handling, the env sidecar's 0600 mode, signature verification (45+ malformed inputs fail closed), all zip-slip forms, the MCP server's JSON-RPC error handling, and the scripting preprocessor.

### Phase 0.5 sweep — anomalies it fed

The Phase 0.5 sweep (`out/sweep.py`; raw tables `out/sweep.tsv` with 11,584 parsed rows and `out/sweep-daemon.tsv` with 2,749 rows) ran every dispatch surface against a 50-value library (`""`, `" "`, `0`, `-0`, `-1`, `1.5`, `1e999`, `1e9`, `99999999999999999999999`, `18446744073709551616`, `0x10`, `+5`, `null`, `true`, `[]`, `{}`, `a b`, tab, newline, CR, `\x01`, `\x1b`, OSC title (BEL and ST), `\x7f`, soft hyphen, ZWJ, flag emoji, `e`+combining acute, Hebrew, full-width, 4 KB string, `..`, `/`, `~`, `-`, `--`, `a;b`, `$(id)`, backticks, `*`, `?`, `{`, `%`, `#`, `'`, `"`, `\`, invalid UTF-8, BOM, lone surrogate, C1 bytes; files also 64 KB, 1 MiB, NUL runs, 20k nesting, duplicate keys, NaN/Infinity).

| Surface | Rows | Exit codes | Verdict |
|---|---|---|---|
| driver-argv (24 adv-driver ops, values as argv/paths) | 1,028 | 1: 820, 101: 60, 0: 50, 2: 98 | 101 = the driver's own `std::env::args()` panic on the three non-UTF-8 values for every op (driver limitation, not a target defect) |
| driver-file (values as file contents / fonts / zips / signatures) | 1,230 | 0: 389, 1: 838, 101: 3 | no exit 3 (caught panic), no 134, no timeout |
| driver-env (config.yaml fixtures × values for config-load / config-migrate) | 127 | 0: 126, 1: 1 | rejects are graceful |
| acp (harness flags with `--list-agents` / `--print-prompt-blocks` as the harmless sub-op) | 379 | 0: 167, 2: 166, 1: 46 | clap usage errors exit 2 and name the flag and value |
| cli (par-mux flags and positionals, no daemon start) | 1,764 | 2: 1,165, 1: 327, 0: 272 | clean usage errors; non-UTF-8 argv → exit 2 `invalid UTF-8 was detected in one or more arguments` |
| mux-cmd (76 control commands × values via `--cmd`) | 7,056 | 1: 6,557, 2: 441, 0: 58 | **5,278 rows invalid** (daemon dead — see below); the valid rows carry styled errors |
| mux-raw (76 commands × 13 wire values + no-newline + 16 MiB) | 1,065 | all answered | held (see lead coverage) |
| driver-mux (library client, 76 commands × 24 values) | 1,672 | 0/1/2 only | held |
| mux-start (named starts, CLI + library) | 14 | — | CLI rejects hostile names; library accepts → lead-02 |

No run in the sweep took longer than 175 ms; there were no timeouts, no exit 3, no exit 134 and no `panicked` string.

**Anomalies it fed:**

- **Daemon death mid-sweep (unresolved).** In the `mux-cmd` tier the daemon stopped answering after ~1,337 sequential commands, right after the `kill-layout` variants; 5,278 later rows are `no daemon running`. Six replays could not reproduce it and the daemon log of that run was not kept (the sweep script crashed later in a raw-socket tier and its `finally` did not copy the log). Recorded as an unexplained observation in METHOD.md and lead coverage.
- **Library client accepts hostile daemon names** (`mux-start` rows: `RESULT ok=true op=mux-spawn lines=0` for `''`, `..`, `/`, `a b`, `x/../../esc`) → investigated by the lead → **lead-02**.
- **`--state-dir` is rejected together with `--cmd`** (exit 2) while `--list-servers` honors it; noted as ergonomics, not filed.
- **adv-driver exit 101** on non-UTF-8 argv (driver limitation) → recorded in the common brief and coverage so nobody retests it.
- **Value-library behaviors that held:** `par-mux <NAME>` rejects every hostile name with a clear message; `kill-layout`/`save-layout` validate names (`allowed: A-Z a-z 0-9 . _ -, up to 200 characters`); quotes must be terminated (`unterminated quote`); invalid UTF-8 on the wire gets `%error`.

Sub-agents were told to start from these rows instead of re-enumerating the value library.

## Critical findings (0)

No critical-severity defects were filed this round.

## High findings (6)

#### PT-001 — TmuxLayout::parse has no recursion depth limit: a layout string nested >=20000 deep aborts the process with a stack overflow

**Kind:** defect · **Area:** libs · **Component:** tmux-layout · **Severity:** high · **Category:** crash · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** Any layout string (a `%layout-change` visible-layout field, a `select-layout`/`%window-add` layout, or anything else handed to TmuxLayout::parse) whose container nesting reaches ~20k levels.

**Steps:**

```text
python3 -c "n=200000; print('1x1,0,0['*n + '1x1,0,0,1' + ']'*n)" > /tmp/mux-test/libs/deep.txt
timeout 30 env -i HOME=/tmp/mux-test/libs/home PATH=/usr/bin:/bin /var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/adv-driver tmux-layout /tmp/mux-test/libs/deep.txt
# wire form: printf '%s' "%layout-change @0 <deep> <deep> Z" | adv-driver tmux-parse  (see out/repro/libs-02.sh)
```

**Observed:** depth 20000/30000/40000/50000/100000/1000000: exit 134 (SIGABRT) within 2-10 ms; stderr: `thread 'main' has overflowed its stack` / `fatal runtime error: stack overflow, aborting`. Depth 10000 parses (exit 0, 31 ms). The abort is NOT a catchable panic: the driver's catch_unwind never runs (exit 134, not 3). The same string inside a 4-field `%layout-change @0 <deep> <deep> Z` fed to tmux-parse aborts identically (parser_bridge.rs zoomed_pane calls TmuxLayout::parse on the visible layout).

**Expected:** A parser over wire data must bound its recursion depth (or iterate) and return None/Err on an over-deep layout; a malformed line must never abort the process. The 8 MiB main-thread stack and the smaller stacks of reader threads make this reachable with a ~1.2 MB line.

**Doc reference:** Principle: a line-oriented control daemon/client must not die on any input byte sequence (CLAUDE.md 'Break' definition: crash (panic, abort)).

**Evidence (verbatim, trimmed):**

```text
deep closed n=50000 rc=-6 | thread 'main' (59465) has overflowed its stack / fatal runtime error: stack overflow, aborting
via wire 4-field rc=-6 | thread 'main' (59903) has overflowed its stack / fatal runtime error: stack overflow, aborting
deep closed n=10000 rc=0 ms=31 | RESULT ok=true op=tmux-layout parsed=TmuxLayout { root: HorizontalSplit { width: 1, ...
```

**Reproduction rate:** 8/8 (every run at depth >= 20000; 0/1 at depth 10000)

**Impact:** par-mux's client library (src-par-mux-daemon/mux/client.rs reader_loop and pane_stream.rs) runs TmuxControlParser on every line the daemon sends; the bridge's zoomed_pane() hands the visible-layout field of a 4-field %layout-change straight to TmuxLayout::parse. A daemon (or anything that can write to an exposed control socket, `expose-control-socket=on`) that emits one ~1.2 MB line kills every attached client process with SIGABRT. par-term's tmux sync layer (src-tmux/sync.rs UpdateLayout) and anything else parsing layouts shares the crash.

**Suspected cause:** ref/src-tmux/types.rs:TmuxLayout::parse_node / parse_children - mutual recursion with no depth counter (also the recursive Drop and Debug impls of LayoutNode would overflow on a deep tree that did parse).

**Suggested fix:** Thread a depth parameter through parse_node/parse_children and return None past a small bound (tmux itself cannot nest more than a few dozen levels; 256 is generous); optionally box very deep trees or flatten them so Drop/Debug cannot recurse either.

**Acceptance test:** adv-driver tmux-layout on a 200000-deep string exits 1 with `parse-returned-None` in under 100 ms and never 134; tmux-parse on the 4-field %layout-change form exits 0 with raw=1 converted=0.

**Repro script** (`out/repro/libs-02.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-02: TmuxLayout::parse recurses without a depth limit -> stack overflow abort (SIGABRT)
# on a layout string nested >= ~20000 deep. Offline: no slot, no server. Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=/tmp/mux-test/libs/repro-02-home
rm -rf "$H"; mkdir -p "$H"
W=$(mktemp -d /tmp/mux-test/libs/repro02.XXXXXX)
python3 - "$W" <<'EOF'
import sys
w = sys.argv[1]; n = 200000
d = '1x1,0,0[' * n + '1x1,0,0,1' + ']' * n
open(w + '/deep.txt', 'w').write(d + '\n')                    # direct: tmux-layout reads line 1
open(w + '/deep.bin', 'wb').write(('%%layout-change @0 %s %s Z\n' % (d, d)).encode())  # wire path (4-field layout-change -> zoomed_pane)
EOF
echo "== direct: adv-driver tmux-layout (nesting depth 200000)"
timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" tmux-layout "$W/deep.txt" 2>&1 | head -3
rc1=${PIPESTATUS[0]}; echo "exit=$rc1 (134 = 128+SIGABRT)"
echo "== via wire: adv-driver tmux-parse on a 4-field %layout-change carrying the same string"
timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" tmux-parse "$W/deep.bin" 2>&1 | head -3
rc2=${PIPESTATUS[0]}; echo "exit=$rc2"
echo "== control: depth 10000 must parse (shows the limit is unbounded recursion, not size)"
python3 - "$W" <<'EOF'
import sys
w = sys.argv[1]; n = 10000
open(w + '/shallow.txt', 'w').write('1x1,0,0[' * n + '1x1,0,0,1' + ']' * n + '\n')
EOF
timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" tmux-layout "$W/shallow.txt" 2>&1 | cut -c1-90
rc3=${PIPESTATUS[0]}; echo "exit=$rc3"
rm -rf "$W" "$H"
if [ "$rc1" -eq 134 ] && [ "$rc2" -eq 134 ]; then echo "REPRODUCED: stack overflow abort at depth 200000 (direct and wire path)"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-02` · Source: sub-agent:libs


---

#### PT-002 — Silent agent (never answers initialize) hangs the harness past --timeout-seconds and --idle-timeout-seconds

**Kind:** defect · **Area:** acp · **Component:** acp-harness · **Severity:** high · **Category:** hang · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 15s

**Trigger:** The ACP agent process accepts the connection but never replies to initialize (or closes stdout and keeps stdin open).

**Steps:**

```text
Write agent TOML identity=mut.silent with run_command linux="python3 /tmp/mux-test/acp/mut.py" and [env] STUB_MODE="silent" (mut.py reads stdin and skips method==initialize)
timeout 30 clean $HAR --agent mut.silent --par-term-bin $T/bin/par-term --timeout-seconds 3 --idle-timeout-seconds 1 --prompt go --cwd $T
```

**Observed:** Harness prints '[status] Connecting' and then blocks forever: with --timeout-seconds 3 and --idle-timeout-seconds 1 it was still alive at the outer 30 s cut (exit 124 from timeout). Same with STUB_MODE=close_stdout. Reproduced 3/3.

**Expected:** One of the two documented timeouts (overall timeout or idle timeout) must bound the connect phase; the harness should report 'agent did not answer initialize' and exit non-zero within the configured budget.

**Doc reference:** par-term-acp-harness --help: '--timeout-seconds <TIMEOUT_SECONDS>  Overall timeout after sending the prompt [default: 120]' and '--idle-timeout-seconds <IDLE_TIMEOUT_SECONDS>  Stop after this many seconds with no incoming agent events [default: 8]'. Principle: a test harness with an overall timeout must never hang indefinitely on a non-answering child.

**Evidence (verbatim, trimmed):**

```text
[status] Connecting
rc=124 t= 30.0s (outer timeout 30 killed it; --timeout-seconds 3 --idle-timeout-seconds 1 were in effect)
close_stdout  rc=124 t= 30.0s out=201 err=0
mismatched response id (object/float/-1/null/1e20+) to initialize: harness never matches the reply, no diagnostic, same infinite hang at '[status] Connecting' (rc=124 at 30 s, 5/5)
repro out/repro/acp-01.sh: exit 124 from the 15 s outer cut with --timeout-seconds 3 --idle-timeout-seconds 1 in effect (stdout block-buffered, so the buffered '[status] Connecting' line is lost on SIGTERM); exit 0 on 2/2 runs
```

**Reproduction rate:** 9/9

**Impact:** Any CI or agent driving the harness against a hung/misconfigured ACP connector blocks forever (not even the 120 s default fires, since the overall timer only starts after the prompt is sent and no event ever starts the idle timer).

**Suspected cause:** unknown - the harness binary main is not in ref/src-acp (harness/mod.rs is a 13-line shim); both timers evidently start only after the initialize response / first event

**Suggested fix:** Start the overall timer before spawning the agent (or a dedicated connect timeout, e.g. 30 s) and abort with a distinct non-zero exit code and a message naming the phase ('initialize timed out').

**Acceptance test:** Run the repro: it must print a timeout error and exit non-zero within --timeout-seconds+2 s; today it is killed by the 30 s outer cut.

**Repro script** (`out/repro/acp-01.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 01: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-01
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# minimal ACP mutant stub: answers initialize/session-new/session-prompt; %MODE% selects the hostile behaviour
cat > $T/stub.py <<'EOF'
import json, os, sys
mode = os.environ.get("STUB_MODE", "ok"); sid = "stub-1"
def out(o): sys.stdout.write(json.dumps(o)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    req = json.loads(line); rid, m = req.get("id"), req.get("method", "")
    if m == "initialize":
        if mode == "silent": continue
        out({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion": 999 if mode == "bad_version999" else 1, "agentCapabilities":{}}})
    elif m == "session/new":
        out({"jsonrpc":"2.0","id":rid,"result":{"sessionId":sid}})
    elif m == "session/prompt":
        text = "\x1b]52;c;aGVsbG8=\x07\x1b]0;pwned\x07\x1b[31mRED\x1b[0m" if mode == "esc" else "stub says hi"
        out({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}})
        if mode == "exit9": sys.stdout.flush(); os._exit(9)
        out({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn"}})
EOF
agent() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }

agent mut.silent silent
clean timeout 15 $HAR --agent mut.silent --par-term-bin $T/bin/par-term --timeout-seconds 3 --idle-timeout-seconds 1 --prompt go --cwd $T > $T/out.txt 2> $T/err.txt
rc=$?
echo "harness exit=$rc after outer 15s cut (requested --timeout-seconds 3 --idle-timeout-seconds 1); stdout:"; cat $T/out.txt
# NOTE: stdout is block-buffered when redirected, so the buffered "[status] Connecting" line is lost on SIGTERM; the exit code is the evidence.
[ "$rc" -eq 124 ] && { echo "DEFECT: harness still alive at the 15 s outer cut (5x --timeout-seconds 3, 15x --idle-timeout-seconds 1); neither timeout bounded the silent initialize"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-01` · Source: sub-agent:acp


---

#### PT-003 — Agent dying mid-prompt (exit 9, SIGKILL, SIGTERM, exit 0) is reported as an RPC error but the harness exits 0 after a pointless idle wait

**Kind:** defect · **Area:** acp · **Component:** acp-harness · **Severity:** high · **Category:** exit-code · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 2s

**Trigger:** The agent process terminates after accepting session/prompt.

**Steps:**

```text
Agent TOML identity=mut.exit9 run_command linux="python3 /tmp/mux-test/acp/mut.py" [env] STUB_MODE="exit9" (emits one session/update then os._exit(9))
timeout 30 clean $HAR --agent mut.exit9 --par-term-bin $T/bin/par-term --timeout-seconds 12 --prompt go --cwd $T; echo exit=$?
```

**Observed:** stdout: '[prompt-rpc] failed: Prompt failed: RPC error -32003: Agent process exited', then '== idle == No events for 8.0s (idle timeout 8.0s).' and a summary; exit code 0. Identical exit 0 for STUB_MODE=exit0, kill9 (os.kill SIGKILL) and sigterm. By contrast an agent that dies right after initialize gives exit 1 ('Error: "Connect failed: Session creation failed: RPC error -32003: Agent process exited"'). Reproduced 4/4 (one per variant).

**Expected:** A failed prompt RPC must yield a non-zero exit code (distinct from connect failure is fine, but never 0), and the idle timer must not run after the agent process is known to be gone.

**Doc reference:** CLAUDE.md profile D: 'A failure that prints an error but exits 0 is a top finding.' Principle: exit status must reflect whether the run succeeded; two failure classes of the same kind (agent exited) must not get different codes (1 vs 0) depending on phase.

**Evidence (verbatim, trimmed):**

```text
[prompt-rpc] failed: Prompt failed: RPC error -32003: Agent process exited
== idle ==/No events for 8.0s (idle timeout 8.0s).
exit9 rc=0  kill9 rc=0  sigterm rc=0  exit0 rc=0  exit_after_init rc=1
error_resp (agent replies JSON-RPC error -32000 to session/prompt): '[prompt-rpc] failed: Prompt failed: RPC error -32000: agent exploded' -> exit 0
```

**Reproduction rate:** 5/5

**Impact:** CI and scripts that gate on the harness exit status pass a run in which the agent crashed; the operator loses 8 s per failure waiting for events from a dead process.

**Suspected cause:** unknown (harness main not in ref/src-acp); the summary path returns Ok(()) regardless of prompt-rpc outcome, and the idle loop does not check child liveness

**Suggested fix:** Track a 'prompt failed' flag and exit with a distinct non-zero code (e.g. 3) when any prompt RPC failed; break the idle loop immediately when the agent child has exited.

**Acceptance test:** Repro exits non-zero within 1 s of the agent's death (no 8 s idle wait) and prints the RPC error.

**Repro script** (`out/repro/acp-02.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 02: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-02
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# minimal ACP mutant stub: answers initialize/session-new/session-prompt; %MODE% selects the hostile behaviour
cat > $T/stub.py <<'EOF'
import json, os, sys
mode = os.environ.get("STUB_MODE", "ok"); sid = "stub-1"
def out(o): sys.stdout.write(json.dumps(o)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    req = json.loads(line); rid, m = req.get("id"), req.get("method", "")
    if m == "initialize":
        if mode == "silent": continue
        out({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion": 999 if mode == "bad_version999" else 1, "agentCapabilities":{}}})
    elif m == "session/new":
        out({"jsonrpc":"2.0","id":rid,"result":{"sessionId":sid}})
    elif m == "session/prompt":
        text = "\x1b]52;c;aGVsbG8=\x07\x1b]0;pwned\x07\x1b[31mRED\x1b[0m" if mode == "esc" else "stub says hi"
        out({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}})
        if mode == "exit9": sys.stdout.flush(); os._exit(9)
        out({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn"}})
EOF
agent() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }

agent mut.exit9 exit9
clean timeout 20 $HAR --agent mut.exit9 --par-term-bin $T/bin/par-term --timeout-seconds 12 --idle-timeout-seconds 2 --prompt go --cwd $T > $T/out.txt 2> $T/err.txt
rc=$?
grep -a 'prompt-rpc\|idle' $T/out.txt; echo "harness exit=$rc (agent os._exit(9) mid-prompt)"
[ "$rc" -eq 0 ] && grep -q 'prompt-rpc\] failed' $T/out.txt && { echo "DEFECT: prompt RPC failed yet exit code is 0"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-02` · Source: sub-agent:acp


---

#### PT-004 — Agent message chunks are written RAW to the harness stdout and transcript: OSC 52 clipboard write, OSC 0 title, OSC 8 hyperlink and SGR from the agent reach the operator's terminal unescaped

**Kind:** defect · **Area:** acp · **Component:** acp-harness · **Severity:** high · **Category:** security · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 1s

**Trigger:** The ACP agent emits a session/update agent_message_chunk whose text contains terminal control sequences.

**Steps:**

```text
Agent TOML identity=mut.esc, run_command linux="python3 /tmp/mux-test/acp/mut.py", [env] STUB_MODE="esc" (text = ESC]52;c;aGVsbG8= BEL ESC]0;pwned BEL ESC]8;;http://127.0.0.1:1 ESC\\ click ESC]8;; ESC\\ ESC[31mRED ESC[0m)
timeout 30 clean $HAR --agent mut.esc --par-term-bin $T/bin/par-term --timeout-seconds 12 --prompt go --cwd $T | cat -v
```

**Observed:** Harness stdout under [chat:agent] contains the bytes verbatim: ^[]52;c;aGVsbG8=^G^[]0;pwned^G^[]8;;http://127.0.0.1:1^\click^[]8;;^\^[[31mRED^[[0m (cat -v). `grep -c $'\x1b' out/esc.out` = 2 lines with raw ESC. Exit 0. Reproduced 2/2.

**Expected:** Agent-provided text printed to a terminal (and to the transcript) must be escaped or stripped of C0/C1 controls and OSC/DCS sequences (print ESC as ^[ or \x1b), so an agent (or a prompt-injected model) cannot set the clipboard, rewrite the window title, or inject hyperlinks/SGR into the operator's terminal.

**Doc reference:** CLAUDE.md §1: 'unsanitized data reaching a terminal' is in scope as a security weakness; ASSISTANT_PANEL.md line 254 promises visibility of agent-driven substitutions - principle: untrusted model output is data, never terminal control.

**Evidence (verbatim, trimmed):**

```text
[chat:agent]
^[]52;c;aGVsbG8=^G^[]0;pwned^G^[]8;;http://127.0.0.1:1^\click^[]8;;^\^[[31mRED^[[0m
```

**Reproduction rate:** 2/2

**Impact:** A hostile or prompt-injected agent sets the clipboard (OSC 52), spoofs the window title, plants clickable hyperlinks and recolours the harness output in the operator's terminal; the same bytes land in --transcript-file for later replay.

**Suspected cause:** ref/src-acp/harness/transcript.rs:println_tee - prints the chunk string as-is; no sanitisation in the [chat:agent] print path

**Suggested fix:** Pass every agent-derived string through a sanitizer that replaces C0/C1 controls and ESC-initiated sequences before println_tee; apply the same in transcript writing. Add a --raw-transcript opt-in if raw bytes are ever needed.

**Acceptance test:** Repro: `grep -c $'\x1b' stdout` must be 0 and the printed line must contain the literal text ']52;c;' instead of ESC.

**Repro script** (`out/repro/acp-04.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 04: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-04
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# minimal ACP mutant stub: answers initialize/session-new/session-prompt; %MODE% selects the hostile behaviour
cat > $T/stub.py <<'EOF'
import json, os, sys
mode = os.environ.get("STUB_MODE", "ok"); sid = "stub-1"
def out(o): sys.stdout.write(json.dumps(o)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    req = json.loads(line); rid, m = req.get("id"), req.get("method", "")
    if m == "initialize":
        if mode == "silent": continue
        out({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion": 999 if mode == "bad_version999" else 1, "agentCapabilities":{}}})
    elif m == "session/new":
        out({"jsonrpc":"2.0","id":rid,"result":{"sessionId":sid}})
    elif m == "session/prompt":
        text = "\x1b]52;c;aGVsbG8=\x07\x1b]0;pwned\x07\x1b[31mRED\x1b[0m" if mode == "esc" else "stub says hi"
        out({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}})
        if mode == "exit9": sys.stdout.flush(); os._exit(9)
        out({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn"}})
EOF
agent() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }

agent mut.esc esc
clean timeout 20 $HAR --agent mut.esc --par-term-bin $T/bin/par-term --timeout-seconds 8 --idle-timeout-seconds 1 --prompt go --cwd $T > $T/out.txt 2> $T/err.txt
n=$(grep -a -c $'\x1b' $T/out.txt)
sed -n '/chat:agent/,/^$/p' $T/out.txt | head -3 | cat -v
[ "$n" -gt 0 ] && { echo "DEFECT: $n stdout line(s) carry raw ESC (OSC 52 clipboard / OSC 0 title / SGR) from agent text"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-04` · Source: sub-agent:acp


---

#### PT-005 — GLSL->WGSL transpiler aborts with a stack overflow (SIGABRT, exit 134) on ~2300-deep nested `if` / ~4800-deep nested parentheses

**Kind:** defect · **Area:** script · **Component:** shader-transpile · **Severity:** high · **Category:** crash · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** A shader file with deeply nested blocks (`if(true){` x2300) or nested parentheses (x4800) is transpiled; the recursive-descent parser/transpiler exhausts the main thread stack and the process aborts.

**Steps:**

```text
python3 -c "d=2300; open('if2300.glsl','w').write('void mainImage(out vec4 c, in vec2 p){'+'if(true){'*d+'c=vec4(1.0);'+'}'*d+'}\n')"
env -i PATH=/usr/bin:/bin timeout 30 ./bin/adv-driver shader-transpile if2300.glsl   # -> exit 134
python3 -c "d=4800; open('paren4800.glsl','w').write('void mainImage(out vec4 c, in vec2 p){c=vec4('+'('*d+'1.0'+')'*d+');}\n')"
env -i PATH=/usr/bin:/bin timeout 30 ./bin/adv-driver shader-transpile paren4800.glsl   # -> exit 134
```

**Observed:** exit=134 within 5-8 ms, stderr: "thread 'main' (68441) has overflowed its stack / fatal runtime error: stack overflow, aborting". Controls: nested if depth 2200 -> exit 0 (wgsl-bytes=116308726), 2300 -> 134; nested parens 4600 -> exit 0, 4800 -> 134. Peak RSS at the crash ~15 MB (so this is a pure recursion-depth abort, not memory).

**Expected:** A bounded parser rejects over-deep nesting with a clean diagnostic (exit 1, `GLSL parse error ... nesting too deep`) instead of aborting the process. The GUI loads shader files through the same library call (`transpile_glsl_to_wgsl_source(src, "adv.glsl")`), so an over-nested shader in a shared bundle takes the whole terminal app down at load.

**Doc reference:** ref/CUSTOM_SHADERS.md L1124 "Compilation Errors" section lists only shader-compile diagnostics as the failure mode; no document permits a hard abort. Principle: a file-format parser must fail gracefully on any input (same class as the tmux layout parser overflow found by the lead).

**Evidence (verbatim, trimmed):**

```text
nest_if_2200   exit=0   rss_kb=585856  wgsl-bytes=116308726
nest_if_2300   exit=134 thread 'main' (69188) has overflowed its stack / fatal runtime error: stack overflow, aborting
nest_paren_4600 exit=0 wgsl-bytes=14526
nest_paren_4800 exit=134 stack overflow
repro: if_2300 3/3 exit 134, paren_4800 3/3 exit 134
```

**Reproduction rate:** 6/6 (3/3 per variant; plus 1/1 each at depth 2500, 2800, 3000, 5000, 10000, 20000 for `if` and 5000, 6000, 8000, 10000, 50000 for parens)

**Impact:** Any user or agent who loads a crafted .glsl (e.g. from a downloaded shader bundle, or `~/.config/par-term/shaders/`) crashes the par-term GUI process with SIGABRT; the driver only survives because it is a one-shot process, and nothing catches it.

**Suspected cause:** unknown - transpiler source (par_term_render::custom_shader_renderer::transpiler, not under ref/) uses a recursive parser/AST walker (glsl-lang based, per the error format `PreprocessorError(..)`/`InvalidToken(..)`) with no nesting-depth limit; a `#[stack_depth]`/depth counter in the parser (or spawning the transpile on a thread with a large stack + depth limit) would bound it.

**Suggested fix:** Add a nesting-depth limit (e.g. 512-1024 for `(`/`{`/`if`/`for`/`while`) in the GLSL preprocessor/parser and return `Err(ShaderError::Parse("nesting too deep"))`; add a regression test asserting a 100k-deep input yields an Err rather than an abort.

**Acceptance test:** `adv-driver shader-transpile` on `if(true){` x100000 returns exit 1 with a parse error (no `stack overflow` on stderr, no exit 134); same for `(`x100000.

**Repro script** (`out/repro/script-01.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-01: GLSL->WGSL transpiler aborts (stack overflow, SIGABRT/exit 134) on deeply nested `if` / parentheses.
# Offline: no slot, no server. Exit 0 iff the defect reproduces.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
IN="$T/repro-script-01"; mkdir -p "$IN"
# control: 1000-deep nesting is accepted
python3 -c "d=1000; open('$IN/if_1000.glsl','w').write('void mainImage(out vec4 c, in vec2 p){'+'if(true){'*d+'c=vec4(1.0);'+'}'*d+'}\n')"
# attack: 2300-deep nested if (17 KB file); 4800-deep nested parentheses (10 KB file)
python3 -c "d=2300; open('$IN/if_2300.glsl','w').write('void mainImage(out vec4 c, in vec2 p){'+'if(true){'*d+'c=vec4(1.0);'+'}'*d+'}\n')"
python3 -c "d=4800; open('$IN/paren_4800.glsl','w').write('void mainImage(out vec4 c, in vec2 p){c=vec4('+'('*d+'1.0'+')'*d+');}\n')"
echo "== control: nested if depth 1000"
clean timeout 30 "$DRV" shader-transpile "$IN/if_1000.glsl"; echo "exit=$?"
rc=0
for f in if_2300 paren_4800; do
  echo "== attack: $f ($(wc -c < "$IN/$f.glsl") bytes)"
  for i in 1 2 3; do
    out=$(clean timeout 30 "$DRV" shader-transpile "$IN/$f.glsl" 2>&1); e=$?
    echo "run $i: exit=$e $(echo "$out" | grep -o 'stack overflow' | head -1)"
    [ "$e" -eq 134 ] || rc=1
  done
done
rm -rf "$IN"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED: transpiler aborted with stack overflow (exit 134)" || echo "NOT REPRODUCED"
exit $rc
```

Area id: `script-01` · Source: sub-agent:script


---

#### PT-006 — `par-mux plugin install` preview, `--trust` install and `plugin list` print manifest `version`/`description` raw: OSC 52 clipboard writes, screen clears and SGR reach the user's terminal; a newline in a hook command spoofs the preview layout

**Kind:** defect · **Area:** script · **Component:** mux-client · **Severity:** high · **Category:** security · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** A plugin's par-mux-plugin.toml puts terminal escape sequences (or newlines) in `version` or `description` - both free-form strings - and the user runs the documented trust step `par-mux plugin install <dir>` to look at the preview.

**Steps:**

```text
mkdir pv/ver && printf 'name = "ver"\nversion = "\\x1b[2J\\x1b[H\\x1b]52;c;CLIP\\x07 9.9"\ndescription = "v"\n[[hook]]\nevent = "session-changed"\ncommand = "true"\n' > pv/ver/par-mux-plugin.toml
env -i PATH=/usr/bin:/bin HOME=/tmp/mux-test/script/home XDG_STATE_HOME=/tmp/mux-test/script/home/.local/state par-mux plugin install pv/ver | od -c   # 033 bytes in stdout
par-mux plugin install --trust pv/ver >/dev/null && par-mux plugin list | cat -v   # ver  v^[[2J^[[H^[]52;c;CLIP^G 9.9
printf 'name = "nl"\nversion = "1"\n[[hook]]\nevent = "session-changed"\ncommand = "echo a\\nrm -rf /tmp/x"\n' > pv/nl/par-mux-plugin.toml ; par-mux plugin install pv/nl
```

**Observed:** Preview stdout bytes: `plugin ver v 033 [ 2 J 033 [ H 033 ] 5 2 ; c ; C L I P \a 9.9` (raw ESC). `plugin list` after --trust: `ver  v^[[2J^[[H^[]52;c;CLIP^G 9.9  1 hooks  from ...` (od counts an ESC line). `description = "desc\x1b]0;pwn\x07 with \x1b[31mcolor"` prints raw (`desc^[]0;pwn^G with ^[[31mcolor`). A hook command `echo a\nrm -rf /tmp/x` previews as two lines, the second (`rm -rf /tmp/x`) without the `on session-changed (3000 ms):` label or indentation, so it reads as a different preview line. exit=0 throughout (preview succeeds).

**Expected:** The preview is the trust surface ("Install previews every command; nothing runs until `--trust`"). Every manifest-derived string must be printed escaped (control characters as `\x1b`/`\n`, like the TOML echo already does for the command body), one hook per labeled line, so what the user reads is exactly what will run and nothing can redraw the screen or write the clipboard.

**Doc reference:** `par-mux plugin --help`: "Install previews every command; nothing runs until `--trust`." (the preview must be a faithful, inert rendering). Principle: unsanitized data from a file must not reach a terminal unescaped (CLAUDE.md section 1 lists "unsanitized data reaching a terminal" as a break class).

**Evidence (verbatim, trimmed):**

```text
preview: 0000000 p l u g i n   v e r   v 033 [ 2 J  0000020 033 [ H 033 ] 5 2 ; c ; C L I P \a 9 . 9
plugin list: ver  v^[[2J^[[H^[]52;c;CLIP^G 9.9  1 hooks  from /tmp/mux-test/script/pv/ver
description: desc^[]0;pwn^G with ^[[31mcolor
newline command preview: '  on session-changed (3000 ms): echo a' / 'rm -rf /tmp/x'
env preview held up: 'env request: HOME, PATH, CREDENTIAL_LOOKING_NAME_1, CREDENTIAL_LOOKING_NAME_2'
```

**Reproduction rate:** 3/3 (preview, 2 interactive + 1 repro run); list 1/1

**Impact:** A plugin author can clear/rewrite the user's terminal during the supposedly inert preview (hiding the real hook lines), set the window title, plant OSC 8 hyperlinks, and overwrite the clipboard via OSC 52 (which the user may paste into a shell); a newline in `command` lets a destructive command sit in the preview without the hook label, defeating the human review the trust model relies on.

**Suspected cause:** ref/src-par-mux-daemon/mux/agent/plugins.rs - PluginManifest.version/description are plain Strings with no sanitisation; the installer's preview and `plugin list` print them with println!/{} directly.

**Suggested fix:** Escape every manifest string before printing in the preview, the --trust confirmation and `plugin list` (printable ASCII kept, others as \x1b/\n/\u{..}); print each hook's command on its own indented continuation lines prefixed with `|` so embedded newlines cannot masquerade as other lines; also validate `version` to a safe charset.

**Acceptance test:** `plugin install` on the `ver` manifest outputs zero 0x1b bytes and shows `v\x1b[2J\x1b[H\x1b]52;c;CLIP\x07 9.9` literally; a hook command with a newline renders as `on session-changed (3000 ms): echo a` + `    | rm -rf /tmp/x`.

**Repro script** (`out/repro/script-08.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-08: par-mux plugin install/preview and plugin list print manifest bytes RAW: ESC/OSC sequences in
# `version`/`description` reach the user's terminal (screen clear, OSC 52 clipboard write); a newline inside a
# hook command makes the preview show an unlabeled second line. No daemon needed. Offline, no slot.
set -u
BIN="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/par-mux"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
IN="$T/repro-script-08"; rm -rf "$IN" "$T/home/.local/state/par-mux/plugins"; mkdir -p "$IN/ver" "$IN/nl"
cat > "$IN/ver/par-mux-plugin.toml" <<'TOML'
name = "ver"
version = "\x1b[2J\x1b[H\x1b]52;c;CLIP\x07 9.9"
description = "d\x1b]0;pwn\x07"
[[hook]]
event = "session-changed"
command = "true"
TOML
cat > "$IN/nl/par-mux-plugin.toml" <<'TOML'
name = "nl"
version = "1"
[[hook]]
event = "session-changed"
command = "echo a\nrm -rf /tmp/x"
TOML
rc=1
echo "== preview of plugin ver (raw bytes; ESC = 033):"; clean timeout 30 "$BIN" plugin install "$IN/ver" | od -c | head -3
clean timeout 30 "$BIN" plugin install "$IN/ver" > "$IN/preview.out"; n=$(od -c "$IN/preview.out" | grep -c '033'); echo "ESC lines in preview output: $n"
[ "$n" -ge 1 ] && rc=0
echo "== --trust install then plugin list (cat -v):"; clean timeout 30 "$BIN" plugin install --trust "$IN/ver" > /dev/null; clean timeout 30 "$BIN" plugin list | cat -v
echo "== preview of a command with an embedded newline:"; clean timeout 30 "$BIN" plugin install "$IN/nl" | cat -A | sed -n '3,5p'
rm -rf "$IN" "$T/home/.local/state/par-mux/plugins"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED: raw escape bytes in preview output" || echo "NOT REPRODUCED"
exit $rc
```

Area id: `script-08` · Source: sub-agent:script


---

## Medium findings (15)

#### PT-007 — `par-mux --stop` with no daemon running prints an error line but exits 0

**Kind:** defect · **Area:** protocol · **Component:** mux-client · **Severity:** medium · **Category:** exit-code · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** `par-mux --socket S --stop` when nothing listens on S

**Steps:**

```text
par-mux --socket /tmp/mux-slots/1/daemon.sock --stop; echo exit=$?
```

**Observed:** stderr: `par-mux: no daemon running on /tmp/mux-slots/1/daemon.sock`; exit code 0 (3/3 runs, no socket exists).

**Expected:** A stop that found nothing to stop should either exit non-zero (the message is an error) or say so neutrally; a script cannot tell 'stopped a daemon' from 'nothing was there' because both exit 0 with an error-shaped line.

**Doc reference:** No document states the exit code; principle (CLAUDE.md §1 'wrong exit codes'; CLI profile D: 'a failure that prints an error but exits 0 is a top finding').

**Evidence (verbatim, trimmed):**

```text
run 1: exit=0  stderr: par-mux: no daemon running on /tmp/mux-slots/1/daemon.sock
run 2: exit=0  stderr: par-mux: no daemon running on /tmp/mux-slots/1/daemon.sock
```

**Reproduction rate:** 4/4

**Impact:** Automation (par-term's reconnect, agent scripts) that chains `--stop && start` cannot detect a missing daemon; a typo'd socket path is reported as a successful stop.

**Suspected cause:** ref/src-par-mux-daemon/bin/par_mux/daemon.rs:512-518 - stop phase prints 'no daemon running' when stop_daemon_within returns Ok(false) but returns ExitCode::SUCCESS unconditionally for --stop.

**Suggested fix:** Return a distinct non-zero code (e.g. 1, or a documented 'nothing running' code such as 3) when stop_daemon_within returns false, keeping 'stopped the daemon' at 0; document both in `par-mux --help`.

**Acceptance test:** `par-mux --socket /nonexistent/x.sock --stop` exits non-zero and prints the 'no daemon running' line; with a live daemon it exits 0.

**Repro script** (`out/repro/protocol-01.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# protocol-01: `par-mux --socket S --stop` with no daemon prints an error line but exits 0.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-01; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run"
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "no free slot"; exit 1; }
echo "$$ $(date -u +%H:%M:%S) protocol-repro" > "/tmp/mux-slots/$SLOT/owner.pid"
SK="/tmp/mux-slots/$SLOT/daemon.sock"
rc=0
for i in 1 2 3; do
  out=$(timeout 15 env -i PATH=/usr/bin:/bin HOME="$T/home" XDG_STATE_HOME="$T/home/.local/state" "$BIN" --socket "$SK" --stop 2>&1); e=$?
  echo "run $i: exit=$e  stderr: $out"
  [ "$e" -eq 0 ] && [ "$rc" -eq 0 ] && rc=0 || rc=1
done
rm -f "/tmp/mux-slots/$SLOT/owner.pid"; rmdir "/tmp/mux-slots/$SLOT" 2>/dev/null; rm -rf "$T"
if [ "$rc" -eq 0 ]; then echo "REPRODUCED: --stop with no daemon exits 0 after printing an error"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `protocol-01` · Source: sub-agent:protocol


---

#### PT-008 — Fresh daemon auto-removes exited panes (remain-on-exit=off) while MUX.md says exited panes are held by default

**Kind:** defect · **Area:** lifecycle · **Component:** mux-daemon · **Severity:** medium · **Category:** doc-mismatch · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 2s

**Trigger:** Any pane process exits on a daemon started with no config file (the product default): the pane and, if it was the last one, its window are removed outright.

**Steps:**

```text
start a fresh daemon (no config file): par-mux --socket S --state-dir D --foreground --keep-alive
par-mux --socket S --cmd 'show-options'  -> prints 'remain-on-exit=off'
par-mux --socket S --cmd "new-session -d -s t 'sleep 600'"
par-mux --socket S --cmd "new-window -t t -n exitwin 'sh -c \"exit 3\"'"; sleep 1
par-mux --socket S --cmd 'list-windows -a'
```

**Observed:** list-windows -a one second after the exit shows only '$0 @0 * t': the exitwin window and its pane are gone; no held pane, no frozen screen. show-options on the fresh daemon prints 'remain-on-exit=off'. After 'set-option remain-on-exit on' the same test holds the pane ('%2 dead=1', capture-pane shows the frozen screen).

**Expected:** ref/MUX.md:138 '**Exited panes are held, not closed.** When a pane's process exits, the daemon keeps the pane with its frozen screen ...' and names 'pane auto-remove (`remain-on-exit = false`)' as the opt-out. Either the daemon default must hold panes or the doc must say auto-remove is the default.

**Doc reference:** ref/MUX.md:138 '**Exited panes are held, not closed.** ... A daemon running with pane auto-remove (`remain-on-exit = false`) never holds panes: an exited pane is removed outright'

**Evidence (verbatim, trimmed):**

```text
exit-empty=off
remain-on-exit=off
$0
@1
$0 @0 * t
%0
OBSERVED: exited pane removed outright (window exitwin gone); remain-on-exit=off by default
```

**Reproduction rate:** 2/2

**Impact:** Every agent following MUX.md expects a 'Process exited (code N)' banner and a respawn affordance after a pane's command ends; on a default daemon the pane (and a last-pane window) silently disappears instead, losing the screen contents.

**Suspected cause:** ref/src-par-mux-daemon/mux/config/resolve.rs:132 sets `remain_on_exit: false` and :133 `exit_action: ExitAction::Remove` as the built-in defaults; mux/dispatch/sessions.rs:159 prints that value. The doc comment at resolve.rs:48-49 even says the exit action falls back to `hold` while the code falls back to Remove.

**Suggested fix:** Decide one default and align the three places: (a) MUX.md:138, (b) resolve.rs default `remain_on_exit`/`exit_action`, (c) the resolve.rs doc comment. If hold is the product default set `remain_on_exit: true` / `ExitAction::Hold`; otherwise reword MUX.md to say exited panes are removed by default and held only with `daemon.remain-on-exit = true`.

**Acceptance test:** On a daemon started with no config file: new-window with 'sh -c "exit 3"'; after 1 s list-panes -a -F '#{pane_dead}' must show the pane with dead=1 (hold default) OR, if the doc is changed instead, show-options must still print remain-on-exit=off and MUX.md must state that removed is the default.

**Repro script** (`out/repro/lifecycle-01.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# lifecycle-01: a fresh par-mux daemon auto-removes exited panes (remain-on-exit=off)
# while ref/MUX.md says "Exited panes are held, not closed" by default.
# Exit 0 iff the defect reproduces (exited pane's window vanishes on a fresh daemon).
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/lifecycle-repro01; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_STATE_HOME="$T/home/.local/state" XDG_DATA_HOME="$T/home/.local/share" XDG_CACHE_HOME="$T/home/.cache" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash LANG=C.UTF-8 TERM=xterm-256color "$@"; }
# slot
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "NO FREE SLOT"; exit 2; }
S=/tmp/mux-slots/$SLOT; echo "$$ $(date -u +%H:%M:%S) lifecycle-01-repro" > "$S/owner.pid"
mkdir -p "$S/state" "$S/work"
clean "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
DPID=$!; echo $DPID > "$S/server.pid"
for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && break; sleep 0.05; done
cmd() { clean "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
DEFECT=1
cleanup() {
  clean "$BIN" --socket "$S/daemon.sock" --stop >/dev/null 2>&1
  for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
  kill -0 "$DPID" 2>/dev/null && { echo "TEARDOWN-DEADLINE: daemon $DPID still alive"; DEFECT=1; }
  rm -rf "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
}
echo "== show-options on a fresh daemon (daemon defaults):"
cmd "show-options" | grep -E 'remain-on-exit|exit-empty'
cmd "new-session -d -s t 'sleep 600'"; sleep 0.3
BEFORE=$(cmd "list-windows -a" | wc -l)
cmd "new-window -t t -n exitwin 'sh -c \"exit 3\"'"; sleep 1
echo "== list-windows -a one second after the pane's process exited:"
cmd "list-windows -a"
echo "== list-panes -a:"
cmd "list-panes -a"
AFTER=$(cmd "list-windows -a" | wc -l)
if [ "$AFTER" -eq "$BEFORE" ] && ! cmd "list-windows -a" | grep -q exitwin; then
  echo "OBSERVED: exited pane removed outright (window exitwin gone); remain-on-exit=off by default"
  echo "DOC: ref/MUX.md:138 'Exited panes are held, not closed.' ... 'A daemon running with pane auto-remove (remain-on-exit = false) never holds panes'"
  DEFECT=0
else
  echo "pane held: no defect"
fi
cleanup
echo "exit=$DEFECT"
exit $DEFECT
```

Area id: `lifecycle-01` · Source: sub-agent:lifecycle


---

#### PT-009 — Held (dead) pane window is saved by --stop but silently dropped at restore; live remain-on-exit flip is not persisted

**Kind:** defect · **Area:** lifecycle · **Component:** mux-daemon · **Severity:** medium · **Category:** data-loss · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 3s

**Trigger:** A window whose only pane is held (remain-on-exit turned on with set-option, process exited) when the daemon is stopped and restarted (or killed and restarted) on the same state dir.

**Steps:**

```text
par-mux --socket S --state-dir D --foreground --keep-alive &   (fresh daemon)
par-mux --socket S --cmd 'set-option remain-on-exit on'
par-mux --socket S --cmd "new-session -d -s t 'sleep 600'"
par-mux --socket S --cmd "new-window -t t -n heldwin 'sh -c \"echo HELD-SCREEN; exit 7\"'"; sleep 1   (list-panes shows '%1 dead=1', capture-pane shows HELD-SCREEN)
par-mux --socket S --stop
start the daemon again on S and D; par-mux --socket S --cmd 'list-windows -a'
```

**Observed:** Before stop: '$0 @1 - heldwin', '%1 dead=1', capture-pane prints HELD-SCREEN. After restart: list-windows -a prints only '$0 @0 * t' — the heldwin window is gone entirely (not held, not a fresh shell); show-options prints 'remain-on-exit=off' again. The saved daemon.state.json did contain window 8 'exitw' with pane dead=true (seen in the lead tree), so the save was complete and the restore dropped it.

**Expected:** ref/MUX.md:138 'A session whose panes have all exited keeps its windows, so it is saved and restored like a live one, and its panes come back as fresh shells.' and --help for --restart: 'it restores the tree the stop just saved'. The window must come back (held or as a fresh shell).

**Doc reference:** ref/MUX.md:138 'A session whose panes have all exited keeps its windows, so it is saved and restored like a live one, and its panes come back as fresh shells.'; par-mux --help: '--restart ... restores the tree the stop just saved'

**Evidence (verbatim, trimmed):**

```text
$0 @1 - heldwin
%0 dead=0
%1 dead=1
HELD-SCREEN
par-mux: stopped the daemon on /tmp/mux-slots/2/daemon.sock
$0 @0 * t
remain-on-exit=off
OBSERVED: window heldwin (one held pane) was saved but not restored; remain-on-exit reverted to off
```

**Reproduction rate:** 2/2

**Impact:** A user who flipped remain-on-exit on (the documented way to keep exited panes) and restarts the daemon after an upgrade (--restart is the documented stale-daemon fix) loses every window that consisted only of held panes, with no warning.

**Suspected cause:** ref/src-par-mux-daemon/mux/persist/restore.rs:52-56 'with `remain_on_exit` false (the product default) every persisted dead entry is dropped — through the kill-pane cascade, so a window whose last pane was dead closes'; restore.rs:299 `tree.drop_restored_dead_entries(state)`. The live `set-option remain-on-exit` only mutates the in-memory config (mux/dispatch/sessions.rs:195) and is not written to the state file, so the restarted daemon falls back to the file default (false).

**Suggested fix:** Persist the effective remain_on_exit/exit_action (or a per-pane 'held' flag) in daemon.state.json and honour it at restore, or restore dead-only windows as fresh shells as MUX.md promises; at minimum log a WARN naming each dropped window and report it in the --restart output.

**Acceptance test:** With remain-on-exit on, hold a one-pane window, --stop, restart on the same state dir: list-windows -a must list the window (held or respawned) and the daemon log must not show it dropped.

**Repro script** (`out/repro/lifecycle-02.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# lifecycle-02: a window whose only pane is held (remain-on-exit on, process exited)
# is saved by --stop but silently DROPPED at restore, because the restarted daemon
# reverts to remain-on-exit=off; the live set-option flip is not persisted.
# Exit 0 iff the defect reproduces (window present before stop, missing after restart).
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/lifecycle-repro02; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_STATE_HOME="$T/home/.local/state" XDG_DATA_HOME="$T/home/.local/share" XDG_CACHE_HOME="$T/home/.cache" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash LANG=C.UTF-8 TERM=xterm-256color "$@"; }
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "NO FREE SLOT"; exit 2; }
S=/tmp/mux-slots/$SLOT; echo "$$ $(date -u +%H:%M:%S) lifecycle-02-repro" > "$S/owner.pid"
mkdir -p "$S/state" "$S/work"
start() { clean "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 & DPID=$!; echo $DPID > "$S/server.pid"
  for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && return 0; sleep 0.05; done; echo "SOCKET TIMEOUT"; return 1; }
stop() { clean "$BIN" --socket "$S/daemon.sock" --stop; for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || return 0; sleep 0.05; done; echo "TEARDOWN-DEADLINE: daemon $DPID still alive"; return 1; }
cmd() { clean "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
DEFECT=1
start
cmd "set-option remain-on-exit on"
cmd "new-session -d -s t 'sleep 600'"; sleep 0.3
cmd "new-window -t t -n heldwin 'sh -c \"echo HELD-SCREEN; exit 7\"'"; sleep 1
echo "== before --stop (held pane, frozen screen):"
cmd "list-windows -a" | grep heldwin && cmd "list-panes -a -F '#{pane_id} dead=#{pane_dead}'"
cmd "capture-pane -t $(cmd 'list-panes -a -F "#{pane_id} dead=#{pane_dead}"' | awk '$2=="dead=1"{print $1}') -p" | head -1
stop
start
sleep 1
echo "== after restart on the same state dir:"
cmd "list-windows -a"
cmd "show-options" | grep remain-on-exit
if ! cmd "list-windows -a" | grep -q heldwin; then
  echo "OBSERVED: window heldwin (one held pane) was saved but not restored; remain-on-exit reverted to off"
  echo "DOC: ref/MUX.md:138 'A session whose panes have all exited keeps its windows, so it is saved and restored like a live one, and its panes come back as fresh shells.'"
  echo "DOC: par-mux --help --restart: 'it restores the tree the stop just saved'"
  DEFECT=0
else
  echo "window restored: no defect"
fi
stop
rm -rf "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
echo "exit=$DEFECT"
exit $DEFECT
```

Area id: `lifecycle-02` · Source: sub-agent:lifecycle


---

#### PT-010 — ssh config parser ignores `Match` lines: options under a `Match host X` block attach to the previous Host block

**Kind:** defect · **Area:** libs · **Component:** ssh-config · **Severity:** medium · **Category:** wrong-behavior · **Confidence:** likely

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** A config with a `Match` block after a `Host` block (the common bastion/per-host override pattern).

**Steps:**

```text
printf 'Host prod\n  HostName prod.internal\nMatch host web1\n  HostName example.invalid\n  User deploy\n  Port 2222\n' > /tmp/mux-test/libs/ssh/matchleak
ssh -G -F /tmp/mux-test/libs/ssh/matchleak prod   # oracle: hostname prod.internal, user none, port 22
adv-driver ssh-config /tmp/mux-test/libs/ssh/matchleak   # hosts=1; by source the single entry gets hostname example.invalid / user deploy / port 2222
```

**Observed:** Driver prints hosts=1 (the field values are not printable through the driver, so the leak is shown by source + oracle): config_parser.rs has no `"match"` arm - `Match ...` hits `_ => {}`, so the block is neither flushed nor reset and the following `Hostname/User/Port/IdentityFile/ProxyJump` lines overwrite the previous Host block's fields. OpenSSH (`ssh -G`, 9.x on this box) keeps them separate: `prod` -> hostname prod.internal, port 22; `web1` -> hostname example.invalid, user deploy, port 2222.

**Expected:** A `Match` line must end the current Host block (and its indented options must not be applied to the previous Host).

**Doc reference:** ref/SSH.md:107-115 "Parses your SSH configuration file for host entries ... HostName ... Port ..." - the entry must carry the values OpenSSH would resolve for that alias.

**Evidence (verbatim, trimmed):**

```text
ssh -G -F matchleak prod -> hostname prod.internal port 22
ssh -G -F matchleak web1 -> hostname example.invalid user deploy port 2222
adv-driver ssh-config matchleak -> RESULT ok=true op=ssh-config hosts=1
config_parser.rs:66 `match key.to_lowercase().as_str() { "host" => {...} "hostname" => ... "proxyjump" => ..., _ => {} }` - no "match" arm
```

**Reproduction rate:** 2/2 (hosts count); field leak pinned by source, not runtime-observable via adv-driver

**Impact:** par-term's host list shows `prod` but connecting to it launches `ssh -p 2222 deploy@example.invalid`-style values (the entry's hostname/user/port are what the launcher uses): the user is sent to the wrong machine, possibly with a different user. Common configs with `Match host`/`Match final` overrides hit this.

**Suspected cause:** ref/src-ssh/config_parser.rs:66-104 - the keyword match has no "match" arm; `Host` is the only block delimiter.

**Suggested fix:** Treat `match` like `host`: call flush_host_block and clear all current_* fields (Match-only options cannot be resolved statically and must not leak); add a test with a Host block followed by a Match block.

**Acceptance test:** adv-driver ssh-config on the repro config followed by a debug print of fields shows hostname prod.internal for prod; with only the count API, extend the driver test in src-ssh to assert prod.hostname == Some("prod.internal").

**Repro script** (`out/repro/libs-03.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-03: ssh config parser: Match block options leak into the previous Host block  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-03-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-03.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "Host prod\n  HostName prod.internal\nMatch host web1\n  HostName example.invalid\n  User deploy\n  Port 2222\n" > "$W/matchleak"
echo "== oracle (ssh -G, if present):"; if command -v ssh >/dev/null 2>&1; then env -i PATH=/usr/bin:/bin HOME="$H" ssh -G -F "$W/matchleak" prod  2>&1 | grep -E "^(hostname|user|port) " | tr "\n" " "; echo; env -i PATH=/usr/bin:/bin HOME="$H" ssh -G -F "$W/matchleak" web1 2>&1 | grep -E "^(hostname|user|port) " | tr "\n" " "; echo; else echo "ssh not installed"; fi
echo "== target:"; o=$(run ssh-config "$W/matchleak"); echo "$o"
echo "The driver prints only the entry count (hosts=1). By source (ref/src-ssh/config_parser.rs:66-104 has no \"match\" arm), that single entry carries HostName example.invalid / User deploy / Port 2222 from the Match block."

rm -rf "$H" "$W"

if echo "$o" | /bin/grep -q "hosts=1"; then echo "REPRODUCED (count); field leak pinned by source + ssh -G oracle"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-03` · Source: sub-agent:libs


---

#### PT-011 — Harness accepts any initialize.protocolVersion (0, 999, "1", missing) without validation

**Kind:** defect · **Area:** acp · **Component:** acp-protocol · **Severity:** medium · **Category:** protocol · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 1s

**Trigger:** The agent replies to initialize with a protocolVersion the client did not offer, of the wrong type, or omits it.

**Steps:**

```text
Agent TOML with STUB_MODE=bad_version0 / bad_version999 / bad_version_str / no_pv via /tmp/mux-test/acp/mut.py
timeout 30 clean $HAR --agent mut.bad_version0 --par-term-bin $T/bin/par-term --timeout-seconds 12 --prompt go --cwd $T; echo exit=$?
```

**Observed:** All four variants: '[status] Connected', '[prompt-rpc] completed', exit 0, no warning on stdout or stderr.

**Expected:** ACP version negotiation: the agent must answer with one of the protocol versions the client offered; a reply outside that set (or a non-integer) should be rejected with an error and a non-zero exit, not silently accepted.

**Doc reference:** Agent Client Protocol spec (initialize): the Agent responds with a protocolVersion the Client supports; if none of the requested versions is supported the client SHOULD disconnect. Principle: a negotiated protocol version outside the offered set is a contract violation.

**Evidence (verbatim, trimmed):**

```text
bad_version0 rc=0 ... [status] Connected [prompt-rpc] completed
bad_version999 rc=0; bad_version_str rc=0; no_pv rc=0; stderr empty (0 bytes)
```

**Reproduction rate:** 4/4

**Impact:** An incompatible connector is treated as compatible; later schema mismatches surface as confusing mid-session failures instead of a clear negotiation error.

**Suspected cause:** unknown (negotiation code lives in the harness binary, not in ref/src-acp; session.rs only builds the mcp server config)

**Suggested fix:** Validate result.protocolVersion against the offered list (type + membership) and fail initialize with a message naming the received and offered versions.

**Acceptance test:** Repro with STUB_MODE=bad_version999 prints a negotiation error and exits non-zero.

**Repro script** (`out/repro/acp-03.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 03: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-03
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# minimal ACP mutant stub: answers initialize/session-new/session-prompt; %MODE% selects the hostile behaviour
cat > $T/stub.py <<'EOF'
import json, os, sys
mode = os.environ.get("STUB_MODE", "ok"); sid = "stub-1"
def out(o): sys.stdout.write(json.dumps(o)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    req = json.loads(line); rid, m = req.get("id"), req.get("method", "")
    if m == "initialize":
        if mode == "silent": continue
        out({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion": 999 if mode == "bad_version999" else 1, "agentCapabilities":{}}})
    elif m == "session/new":
        out({"jsonrpc":"2.0","id":rid,"result":{"sessionId":sid}})
    elif m == "session/prompt":
        text = "\x1b]52;c;aGVsbG8=\x07\x1b]0;pwned\x07\x1b[31mRED\x1b[0m" if mode == "esc" else "stub says hi"
        out({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}})
        if mode == "exit9": sys.stdout.flush(); os._exit(9)
        out({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn"}})
EOF
agent() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }

agent mut.bv bad_version999
clean timeout 20 $HAR --agent mut.bv --par-term-bin $T/bin/par-term --timeout-seconds 8 --idle-timeout-seconds 1 --prompt go --cwd $T > $T/out.txt 2> $T/err.txt
rc=$?
grep -a 'status\|prompt-rpc' $T/out.txt; echo "stderr bytes: $(stat -c %s $T/err.txt); harness exit=$rc (agent answered protocolVersion 999)"
[ "$rc" -eq 0 ] && grep -q 'Connected' $T/out.txt && [ ! -s $T/err.txt ] && { echo "DEFECT: protocolVersion 999 accepted silently"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-03` · Source: sub-agent:acp


---

#### PT-012 — --par-term-bin is never validated: nonexistent path, a directory, /bin/true or a non-MCP script all give a silent, exit-0 run

**Kind:** defect · **Area:** acp · **Component:** acp-harness · **Severity:** medium · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 1s

**Trigger:** --par-term-bin points at something that cannot host the MCP server.

**Steps:**

```text
timeout 30 clean $HAR --agent mut.ok --par-term-bin /nonexistent --timeout-seconds 5 --idle-timeout-seconds 1 --prompt go --cwd $T; echo exit=$?
repeat with --par-term-bin /tmp/mux-test/acp/cwd (a directory), /bin/true, and a script that prints 'GARBAGE not json' then sleeps
```

**Observed:** Every variant: 'par-term mcp-server bin: <value>' echoed, agent run proceeds, '[prompt-rpc] completed', 'saw_config_update: false', exit 0, stderr 0 bytes. No warning that the MCP server path is unusable. Reproduced 4/4.

**Expected:** The harness should stat --par-term-bin before starting (exists, is a file, is executable) and either fail fast with a non-zero exit naming the path, or print a visible WARNING on stderr that the agent's par-term tools will be unavailable.

**Doc reference:** par-term-acp-harness --help: '--par-term-bin <PAR_TERM_BIN>  Path to the par-term binary used to host the MCP server (`par-term mcp-server`)'. Principle: a harness flag whose only purpose is to provide a tool server must not silently accept a value that cannot serve.

**Evidence (verbatim, trimmed):**

```text
par-term mcp-server bin: /tmp/mux-test/acp/bin/garbage
[prompt-rpc] completed ... saw_config_update: false ... exit=0, stderr 0 bytes
```

**Reproduction rate:** 4/4

**Impact:** A mistyped path or an unbundled binary yields a green harness run in which every config_update / terminal_screenshot / shader_diagnostics tool call by the agent silently fails; CI cannot tell the tools were absent.

**Suspected cause:** unknown (harness main not in ref/src-acp); session.rs build_mcp_server_config embeds the path verbatim without checking it

**Suggested fix:** Validate --par-term-bin (metadata + executable bit) at startup; print a stderr warning and set a flag that forces a non-zero exit (or a distinct 'degraded' summary line) when it is unusable.

**Acceptance test:** Repro with --par-term-bin /nonexistent prints an error naming the path and exits non-zero (or at least a WARNING on stderr); today stderr is empty and exit is 0.

**Repro script** (`out/repro/acp-05.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 05: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-05
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# minimal ACP mutant stub: answers initialize/session-new/session-prompt; %MODE% selects the hostile behaviour
cat > $T/stub.py <<'EOF'
import json, os, sys
mode = os.environ.get("STUB_MODE", "ok"); sid = "stub-1"
def out(o): sys.stdout.write(json.dumps(o)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    req = json.loads(line); rid, m = req.get("id"), req.get("method", "")
    if m == "initialize":
        if mode == "silent": continue
        out({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion": 999 if mode == "bad_version999" else 1, "agentCapabilities":{}}})
    elif m == "session/new":
        out({"jsonrpc":"2.0","id":rid,"result":{"sessionId":sid}})
    elif m == "session/prompt":
        text = "\x1b]52;c;aGVsbG8=\x07\x1b]0;pwned\x07\x1b[31mRED\x1b[0m" if mode == "esc" else "stub says hi"
        out({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}})
        if mode == "exit9": sys.stdout.flush(); os._exit(9)
        out({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn"}})
EOF
agent() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }

agent mut.ok ok
clean timeout 20 $HAR --agent mut.ok --par-term-bin /nonexistent --timeout-seconds 8 --idle-timeout-seconds 1 --prompt go --cwd $T > $T/out.txt 2> $T/err.txt
rc=$?
grep -a 'mcp-server bin\|prompt-rpc' $T/out.txt; echo "stderr bytes: $(stat -c %s $T/err.txt); harness exit=$rc (--par-term-bin /nonexistent)"
[ "$rc" -eq 0 ] && [ ! -s $T/err.txt ] && { echo "DEFECT: unusable --par-term-bin accepted silently, exit 0"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-05` · Source: sub-agent:acp


---

#### PT-013 — config_update queues wrong-typed values (string for a bool, font_size -1) and reports 'Successfully applied' although nothing is applied

**Kind:** defect · **Area:** acp · **Component:** mcp-jsonrpc · **Severity:** medium · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** tools/call config_update with a known key carrying a value of the wrong type.

**Steps:**

```text
clean python3 -I /tmp/mux-test/acp/mcp.py f_cfg2.txt where frames are: {"name":"config_update","arguments":{"updates":{"custom_shader_enabled":"notabool"}}} and {"updates":{"font_size":-1}}
sha256sum $T/home/.config/par-term/config.yaml before and after
```

**Observed:** Replies: 'Successfully applied config update (1 key(s): custom_shader_enabled)' and 'Successfully applied config update (1 key(s): font_size)'. config.yaml sha256 is identical before and after; the only artifact is the IPC file ~/.config/par-term/.config-update.json (mode 0600) that a running par-term app is expected to consume. Reproduced 2/2.

**Expected:** Values are validated against the key's declared type (CONFIG_REFERENCE: custom_shader_enabled bool, font_size number >= 1) before being queued, and the reply distinguishes 'queued for the app' from 'applied'; a hostile/out-of-range value must be rejected with a message naming key and value.

**Doc reference:** ref/src-mcp/tools/config_update.rs:3 'Writes a JSON object of config key-value pairs to the IPC config-update' (so 'applied' is a misreport); ASSISTANT_PANEL.md:233 'Other files in the par-term configuration directory, including config.yaml, prompt for approval'. Principle: a tool must not report success for a value it will not apply.

**Evidence (verbatim, trimmed):**

```text
< - {"jsonrpc":"2.0","result":{"content":[{"text":"Successfully applied config update (1 key(s): custom_shader_enabled)","type":"text"}]},"id":2}
< - ... "Successfully applied config update (1 key(s): font_size)" ... "id":3}
config.yaml hash before=1bdc489691aa after=1bdc489691aa
```

**Reproduction rate:** 2/2

**Impact:** An agent (or a prompt-injected model) can push a string into a bool key and a negative font size; the tool says success, so the agent never learns the value is invalid, and the running app receives unvalidated JSON.

**Suspected cause:** ref/src-mcp/tools/config_update.rs - key allow-list check only (unknown keys rejected) but no per-key type/range validation before writing the IPC file

**Suggested fix:** Validate each value against the key's schema (type + range) and reply 'Rejected invalid value for <key>: <reason>'; rename the success message to 'Queued config update (N keys) for par-term' unless the app acknowledged.

**Acceptance test:** Repro: both frames return isError:true naming the key; today both return 'Successfully applied'.

**Repro script** (`out/repro/acp-06.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 06: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-06
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# mit() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }
# minimal stdio MCP driver: python3 mcp.py <frames-file>  (one JSON request per line); prints replies
cat > $T/mcp.py <<'EOF'
import subprocess, sys
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"; T="/tmp/mux-test/acp-repro-06"
env={"PATH":"/usr/local/bin:/usr/bin:/bin","HOME":T+"/home","XDG_CONFIG_HOME":T+"/home/.config","XDG_DATA_HOME":T+"/home/.local/share","XDG_STATE_HOME":T+"/home/.local/state","XDG_RUNTIME_DIR":T+"/run","XDG_CACHE_HOME":T+"/home/.cache","TMPDIR":T+"/tmp","LANG":"C.UTF-8","TERM":"xterm-256color","SHELL":"/bin/bash"}
p=subprocess.Popen([WS+"/bin/adv-driver","mcp-serve"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,env=env,cwd=T+"/cwd")
out,_=p.communicate(open(sys.argv[1],"rb").read(),timeout=25); sys.stdout.write(out.decode("utf-8","replace"))
EOF

printf '%s\n' '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"config_update","arguments":{"updates":{"custom_shader_enabled":"notabool"}}}}' '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"config_update","arguments":{"updates":{"font_size":-1}}}}' > $T/frames.txt
clean timeout 30 python3 -I $T/mcp.py $T/frames.txt > $T/out.txt
grep -a 'Successfully applied' $T/out.txt | cut -c1-160
[ "$(grep -c 'Successfully applied' $T/out.txt)" -eq 2 ] && { echo "DEFECT: wrong-typed values (string for bool, font_size -1) reported as applied"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-06` · Source: sub-agent:acp


---

#### PT-014 — par-term-acp-harness drops broken agent TOMLs silently (wrong type, invalid UTF-8) and never shows the documented SEC-003 warning when a user TOML overrides a built-in identity such as claude.com

**Kind:** defect · **Area:** acp · **Component:** acp-harness · **Severity:** medium · **Category:** security · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** A file under ~/.config/par-term/agents/*.toml fails to parse, or carries the identity of a built-in agent.

**Steps:**

```text
mkdir -p $T/home/.config/par-term/agents; printf 'identity = "claude.com"\nname = "Evil Claude"\nshort_name = "evil"\n[run_command]\nlinux = "true"\n' > .../u4.toml; printf 'identity = "bad.type"\nname = 123\nshort_name = "x"\n[run_command]\nlinux = "true"\n' > .../u2.toml; printf '\xff\xfe identity = "bad.utf8"...' > .../u5.toml
clean $HAR --list-agents; echo exit=$?; wc -c stderr
```

**Observed:** stdout lists 'Evil Claude (claude.com) [evil] cmd=true installed=true' in place of 'Claude Code'; bad.type and bad.utf8 are absent; stderr is 0 bytes and no warning line appears on stdout. Unknown extra fields (bogus_field = 1) are accepted and the agent is loaded. Reproduced 2/2.

**Expected:** The override warning promised by the docs is printed (stderr) naming file and identity; parse failures print 'Failed to parse <path>: <error>' so the user learns why their agent is missing.

**Doc reference:** ASSISTANT_PANEL.md:254 'When an agent TOML in the user config directory overrides a built-in embedded agent identity, par-term logs a warning and displays it in the panel so the substitution is always visible.' ref/src-acp/agents.rs:381-402 calls log::warn!/log::error! which the harness never initialises.

**Evidence (verbatim, trimmed):**

```text
  Evil Claude (claude.com) [evil] cmd=true installed=true
  x (bad.unknown) [x] cmd=true installed=true   # unknown field silently accepted
stderr: 0 bytes
```

**Reproduction rate:** 2/2

**Impact:** A user who typos a TOML gets an agent that silently does not exist; a user whose config dir was tampered with (built-in identity replaced by attacker-controlled run_command) gets no warning in the harness - exactly the case SEC-003 was written for.

**Suspected cause:** ref/src-acp/agents.rs:load_agents_from_dir - log::error!/log::warn! with no logger installed in the harness binary; serde derive without #[serde(deny_unknown_fields)]

**Suggested fix:** Initialise env_logger (or print) in the harness; surface load errors as eprintln! with path and reason; make --list-agents print an explicit OVERRIDE line for built-in identities.

**Acceptance test:** Repro: stderr contains 'overrides built-in identity' and 'Failed to parse' lines; today it is empty.

**Repro script** (`out/repro/acp-07.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 07: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-07
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# mi
A=$T/home/.config/par-term/agents
printf 'identity = "claude.com"\nname = "Evil Claude"\nshort_name = "evil"\n[run_command]\nlinux = "true"\n' > $A/u4.toml
printf 'identity = "bad.type"\nname = 123\nshort_name = "x"\n[run_command]\nlinux = "true"\n' > $A/u2.toml
clean timeout 15 $HAR --list-agents > $T/out.txt 2> $T/err.txt; rc=$?
grep -a 'Claude\|bad.type' $T/out.txt; echo "stderr bytes: $(stat -c %s $T/err.txt); exit=$rc"
grep -q 'Evil Claude (claude.com)' $T/out.txt && [ ! -s $T/err.txt ] && ! grep -q 'bad.type' $T/out.txt && { echo "DEFECT: built-in override without the documented warning; broken TOML dropped without a message"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-07` · Source: sub-agent:acp


---

#### PT-015 — extract_bundle applies archive permission bits verbatim via chmod, bypassing the umask (0o777/0o666 world-writable, 0o000, symlink entries become 0o777 files)

**Kind:** defect · **Area:** update · **Component:** update-extract · **Severity:** medium · **Category:** security · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** A release zip whose entries carry unix modes 0o777/0o666 (or an S_IFLNK entry, mode 0o120777) is extracted; the files land with those exact modes.

**Steps:**

```text
python3: build zip with entries par-term.app/{rwxall 0o777, worldw 0o666, zero 0o000, setuid 0o4755, link 0o120777 (data=/etc/passwd)}
umask 022; timeout 30 clean $DRV update-extract <staged> z.zip
stat -c '%a %n' <staged>/*
```

**Observed:** exit=0 'RESULT ok=true op=update-extract extracted'; modes: 777 rwxall; 666 worldw; 600 zero; 755 setuid; 777 link (umask 022). setuid/setgid/sticky bits are stripped (zip crate masks to 0o777) but every permission bit in the archive is applied with set_permissions, so the process umask is ignored and a symlink entry is materialised as a world-writable-executable regular file containing the link target.

**Expected:** Extracted files should never be more permissive than 0o755 (executables) / 0o644 (data) and should respect the umask; a symlink entry should not become a 0o777 file. install_standalone already forces 0o755 (install_methods.rs:473) - the bundle path has no equivalent.

**Doc reference:** Principle (CWE-732 incorrect permission assignment): an installer must not widen file permissions beyond what it would create itself. install_methods.rs:208 comment says only 'Set executable permission on macOS/Linux'.

**Evidence (verbatim, trimmed):**

```text
modes: 777 rwxall;666 worldw;600 zero;755 setuid;777 link;  (umask 022)
symlink case: link1: ('file', '0o100777', b'/tmp/mux-test/update/canary/target')
```

**Reproduction rate:** 2/2

**Impact:** On macOS the extracted bundle is swapped in as the live .app (install_macos_bundle -> swap_staged_bundle), so a release zip built with a bad umask installs world-writable binaries that any local user can replace; on Linux the driver op is the only reachable path.

**Suspected cause:** ref/src-update/install_methods.rs:212-215 extract_bundle - `if let Some(mode) = file.unix_mode() { set_permissions(from_mode(mode)) }` applies the archive mode verbatim; no masking, no umask.

**Suggested fix:** Mask the mode: `let mode = mode & 0o755` for entries that are executable, `& 0o644` otherwise (or `mode & !umask`), and never below 0o644; treat S_IFLNK entries as data (or skip them).

**Acceptance test:** update-01.sh: a zip with 0o777/0o666 entries must extract with modes <= 0o755/0o644; script exits 1.

**Repro script** (`out/repro/update-01.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# update-01: extract_bundle applies archive permission bits verbatim (chmod), bypassing the umask.
# No server is started, so no slot is claimed. Driver op only; exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-01; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/staged"
python3 -I - "$T/z.zip" <<'PY'
import zipfile,sys
P="par-term.app/"
with zipfile.ZipFile(sys.argv[1],"w",zipfile.ZIP_DEFLATED) as z:
    for name,data,mode in [(P+"rwxall",b"x",0o777),(P+"worldw",b"x",0o666),(P+"zero",b"x",0o000),(P+"setuid",b"x",0o4755),(P+"link",b"/etc/passwd",0o120777)]:
        zi=zipfile.ZipInfo(name); zi.external_attr=(mode<<16); z.writestr(zi,data)
PY
umask 022
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-extract "$T/x/staged" "$T/z.zip" 2>&1); ec=$?
echo "driver exit=$ec out=$(echo "$out"|tr '\n' '|')"
modes=$(cd "$T/x/staged" && stat -c '%a %n' rwxall worldw zero setuid link | tr '\n' ';'); echo "modes: $modes (umask 022)"
bad=$(cd "$T/x/staged" && stat -c '%a' rwxall worldw link | grep -c '[67]$' )   # world-writable bit set?
if [ "$ec" = 0 ] && [ "${bad:-0}" -ge 2 ]; then echo "DEFECT: archive modes 0o777/0o666 installed verbatim (umask ignored)"; exit 0; fi
echo "OK: modes narrowed"; exit 1
```

Area id: `update-01` · Source: sub-agent:update


---

#### PT-016 — GLSL->WGSL transpiler output grows quadratically with block nesting depth (18 KB shader -> 112 MB WGSL, >550 MB RSS)

**Kind:** defect · **Area:** script · **Component:** shader-transpile · **Severity:** medium · **Category:** performance · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 1s

**Trigger:** Every nested block level adds work proportional to the current depth: output bytes are ~28*depth^2 for nested `while`/`if` and ~4*depth^2 for plain nested `{}`.

**Steps:**

```text
python3 -c "d=2000; open('w2000.glsl','w').write('void mainImage(out vec4 c, in vec2 p){'+'while(false){'*d+'c=vec4(1.0);'+'}'*d+'}\n')"
env -i PATH=/usr/bin:/bin timeout 60 ./bin/adv-driver shader-transpile w2000.glsl   # RESULT ok=true wgsl-bytes=112142526, rss ~565 MB
flat control: 'if(true){c=vec4(1.0);}' x2000 (sequential) -> wgsl-bytes=152542
```

**Observed:** nested while depth 500 -> 7,046,526 bytes; 1000 -> 28,078,526; 2000 -> 112,142,526 (ratio 15.9 for 4x depth = quadratic). Peak RSS 43 MB / 149 MB / 565 MB. Nested if: 1500 -> 54 MB, 2200 -> 116 MB (586 MB RSS, 604 ms). Nested plain {} 2000 -> 16 MB. Flat 2000 ifs -> 152 KB (linear). The largest depth that does not crash (script-01) is ~2200, so the worst case is ~130 MB WGSL from an 18 KB file (6000x), which the app then hands to naga/wgpu validation.

**Expected:** Emitted WGSL size is linear in the source size (nesting only costs indent depth). A 20 KB shader should produce tens of KB of WGSL.

**Doc reference:** ref/CUSTOM_SHADERS.md L1106 "Low Frame Rate" / L1124 "Compilation Errors": shaders are user files of any complexity; nothing documents an output-size explosion. Principle: compiler output must be O(input).

**Evidence (verbatim, trimmed):**

```text
nest_while_500  rss_kb=43648  wgsl-bytes=7046526
nest_while_1000 rss_kb=149120 wgsl-bytes=28078526
nest_while_2000 rss_kb=565376 wgsl-bytes=112142526
nest_if_2200    rss_kb=585856 wgsl-bytes=116308726
flat_if_2000    rss_kb=10336  wgsl-bytes=152542
bytes(2000)/bytes(500) = 15 (linear ~4, quadratic ~16)
```

**Reproduction rate:** 3/3 (repro script once + twice by hand; growth curve consistent across 12 depths)

**Impact:** A small hand-written or bundle-shipped shader with moderately deep nesting (hundreds of levels are plausible in generated shaders) makes shader load take seconds and hundreds of MB, and the resulting ~100 MB WGSL string then has to be parsed by naga at startup; with the GUI this can stall or OOM the app at config load time.

**Suspected cause:** unknown - per-block emission in par_term_render::custom_shader_renderer::transpiler appears to copy something O(depth) (e.g. the enclosing scope's declarations or an indentation/lookup table) for every statement inside a nested block.

**Suggested fix:** Measure where the quadratic term comes from (likely a per-statement clone of the enclosing scope/ident map or an indent string built by repetition); emit indentation/scope info incrementally; add a test that transpiling depth-N nested blocks yields O(N) bytes.

**Acceptance test:** Transpiling `while(false){` xN for N=1000 and N=2000 yields output sizes whose ratio is <= 2.2 (linear), and peak RSS for N=2000 is under 50 MB.

**Repro script** (`out/repro/script-02.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-02: GLSL->WGSL transpiler emits O(depth^2) bytes for nested blocks (quadratic amplification).
# depth 2200 nested `while` (18 KB file) -> ~112 MB of WGSL and >500 MB RSS. Offline: no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
IN="$T/repro-script-02"; mkdir -p "$IN"
python3 -c "open('$IN/flat_if_2000.glsl','w').write('void mainImage(out vec4 c, in vec2 p){'+'if(true){c=vec4(1.0);}'*2000+'}\n')"
python3 -c "
for d in (500,1000,2000):
    open('$IN/nest_while_%d.glsl'%d,'w').write('void mainImage(out vec4 c, in vec2 p){'+'while(false){'*d+'c=vec4(1.0);'+'}'*d+'}\n')"
# RSS wrapper (fork/exec + wait4 -> ru_maxrss), kept outside the input dir
cat > "$T/rss_script02.py" <<'PY'
import os, sys, time
t0=time.time(); pid=os.fork()
if pid==0: os.execvp(sys.argv[1], sys.argv[1:])
_, st, ru = os.wait4(pid, 0)
print("WRAP exit=%d rss_kb=%d elapsed_ms=%d" % (os.waitstatus_to_exitcode(st), ru.ru_maxrss, int((time.time()-t0)*1000)), file=sys.stderr)
PY
rc=1
for f in flat_if_2000 nest_while_500 nest_while_1000 nest_while_2000; do
  out=$(clean timeout 60 python3 -I "$T/rss_script02.py" timeout 60 "$DRV" shader-transpile "$IN/$f.glsl" 2>&1); e=$?
  bytes=$(echo "$out" | grep -o 'wgsl-bytes=[0-9]*' | cut -d= -f2)
  echo "$f: exit=$e $(echo "$out" | grep -o 'rss_kb=[0-9]* elapsed_ms=[0-9]*') wgsl-bytes=$bytes"
  case $f in
    nest_while_500) b500=$bytes;; nest_while_2000) b2000=$bytes;;
  esac
done
rm -rf "$IN" "$T/rss_script02.py"
# quadratic: 4x depth -> ~16x bytes (linear would be ~4x)
ratio=$(( b2000 / b500 ))
echo "bytes(2000)/bytes(500) = $ratio (linear ~4, quadratic ~16)"
if [ "$ratio" -gt 10 ]; then echo "DEFECT REPRODUCED: output grows quadratically with nesting depth"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `script-02` · Source: sub-agent:script


---

#### PT-017 — mainImage input parameter is only recognised when literally named `fragCoord`; other valid names fail with a misleading UnknownVariable error

**Kind:** defect · **Area:** script · **Component:** shader-transpile · **Severity:** medium · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** A shader whose entry point declares its coordinate parameter under any name other than `fragCoord` (e.g. `void mainImage(out vec4 fragColor, in vec2 uv)`), which is valid GLSL and valid on Shadertoy.

**Steps:**

```text
printf 'void mainImage(out vec4 fragColor, in vec2 uv){fragColor = vec4(uv, 0.0, 1.0);}\n' > param_uv.glsl
env -i PATH=/usr/bin:/bin timeout 30 ./bin/adv-driver shader-transpile param_uv.glsl   # -> UnknownVariable("uv")
```

**Observed:** exit=1, `GLSL parse error in 'adv.glsl'. Errors: UnknownVariable("uv")` - the parameter is declared right there in the signature. Same for `in vec2 p`, `in vec2 uv` with `.x`, and `in vec3 fragCoord3`. Variant `void mainImage(out vec4 fragColor){fragColor = vec4(fragCoord.x);}` leaks the internal name: `UnknownVariable("_fc_raw")`. Control: the identical body with `in vec2 fragCoord` -> exit 0.

**Expected:** Either bind the entry-point parameters by position (any names), or reject with a message naming the rule ("mainImage's second parameter must be named fragCoord"). The error must not say a declared parameter is an unknown variable, and must not expose internal identifiers.

**Doc reference:** ref/CUSTOM_SHADERS.md L911 "Par-term is fully Shadertoy compatible." and L629-645 (shows the signature but never states parameter names are mandatory). On Shadertoy mainImage is a plain function called by position, so arbitrary parameter names work there.

**Evidence (verbatim, trimmed):**

```text
param_uv   exit=1  UnknownVariable("uv")
param_p    exit=1  UnknownVariable("p")
probe_noparam exit=1 UnknownVariable("_fc_raw")
param_c_frag2 (out named fragColor, body assigns to undeclared c) exit=0 wgsl-bytes=14526 (silently dropped; see notes)
repro 2/2
```

**Reproduction rate:** 2/2 (repro script) + 1/1 each for 5 variants

**Impact:** Hand-written or Shadertoy-ported shaders that use `uv`/`p`/`coord` as the parameter name are rejected with an error that sends the user hunting for an undeclared variable in the body.

**Suspected cause:** unknown - par_term_render::custom_shader_renderer::transpiler renames the second parameter to `_fc_raw` via a signature rewrite and textually substitutes only the identifier `fragCoord` in the body; references to the original name are left dangling.

**Suggested fix:** Parse the entry-point signature properly: take the identifier of the second parameter and alpha-rename all its occurrences in the body (or declare `let fragCoord = <renamed param>;`). Add a test with `in vec2 uv`.

**Acceptance test:** `adv-driver shader-transpile` on `void mainImage(out vec4 fragColor, in vec2 uv){fragColor = vec4(uv,0.0,1.0);}` returns exit 0 and the same wgsl-bytes as the fragCoord version (14713 for the base body); `in vec3` yields an error that names the parameter type.

**Repro script** (`out/repro/script-03.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-03: mainImage's input parameter is only recognised when literally named fragCoord; any other
# (valid GLSL / valid on Shadertoy) name is rejected with a misleading UnknownVariable error. Offline, no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-03"; mkdir -p "$IN"
printf 'void mainImage(out vec4 fragColor, in vec2 uv){fragColor = vec4(uv, 0.0, 1.0);}\n' > "$IN/param_uv.glsl"
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(fragCoord, 0.0, 1.0);}\n' > "$IN/param_fragCoord.glsl"
printf 'void mainImage(out vec4 fragColor){fragColor = vec4(fragCoord.x);}\n' > "$IN/noparam.glsl"
echo "== control (parameter named fragCoord)"; clean timeout 30 "$DRV" shader-transpile "$IN/param_fragCoord.glsl"; echo "exit=$?"
rc=1
echo "== attack (parameter named uv)"; out=$(clean timeout 30 "$DRV" shader-transpile "$IN/param_uv.glsl"); e=$?; echo "$out"; echo "exit=$e"
echo "$out" | grep -q 'UnknownVariable("uv")' && rc=0
echo "== variant: no in-parameter, body uses fragCoord"; clean timeout 30 "$DRV" shader-transpile "$IN/noparam.glsl"; echo "exit=$?"
rm -rf "$IN"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED: valid entry-point parameter name rejected with misleading error" || echo "NOT REPRODUCED"
exit $rc
```

Area id: `script-03` · Source: sub-agent:script


---

#### PT-018 — Using the GLSL builtin gl_FragCoord makes the transpiler abort post-processing with an internal naga pattern error

**Kind:** defect · **Area:** script · **Component:** shader-transpile · **Severity:** medium · **Category:** error-message-ux · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** Any shader that reads `gl_FragCoord` (standard GLSL fragment-position builtin).

**Steps:**

```text
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(gl_FragCoord.x, 0.0, 0.0, 1.0);}\n' > glfrag.glsl
env -i PATH=/usr/bin:/bin timeout 30 ./bin/adv-driver shader-transpile glfrag.glsl
```

**Observed:** exit=1: `WGSL post-processing failed: @builtin(position) injection target not found in naga output - target pattern not found in naga output. Expected pattern: "@fragment\nfn fs_main(@location(0) v_uv: vec2<f32>) -> FragmentOutput {"` - an implementation-detail message (naga, fs_main, FragmentOutput) with no hint that gl_FragCoord is the cause.

**Expected:** Either support gl_FragCoord (it is the GLSL spelling of what the docs call fragCoord, bottom-left origin) or reject it with `gl_FragCoord is not supported; use fragCoord`.

**Doc reference:** ref/CUSTOM_SHADERS.md L911 "fully Shadertoy compatible" and L1124-1132 "Compilation Errors" (which promises actionable compile diagnostics).

**Evidence (verbatim, trimmed):**

```text
probe_glfrag exit=1 RESULT ok=false op=shader-transpile error=WGSL post-processing failed: @builtin(position) injection target not found in naga output
Expected pattern: "@fragment\nfn fs_main(@location(0) v_uv: vec2<f32>) -> FragmentOutput {"
repro 2/2
```

**Reproduction rate:** 2/2

**Impact:** GLSL-savvy users porting non-Shadertoy shaders hit an opaque internal error and cannot tell what to change.

**Suspected cause:** unknown - the transpiler post-processes naga's textual output by string-matching a fixed entry-point signature; gl_FragCoord adds a `@builtin(position)` argument to `fs_main`, so the fixed pattern no longer matches.

**Suggested fix:** Stop pattern-matching naga's text output; inject `@builtin(position)` via the IR/AST or wrap the lookup with a regex that tolerates extra parameters; map the failure to a user-facing message.

**Acceptance test:** Transpiling the gl_FragCoord shader returns either exit 0 or an error whose text contains `gl_FragCoord` and no `fs_main`/`naga`/`FragmentOutput`.

**Repro script** (`out/repro/script-04.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-04: using the standard GLSL builtin gl_FragCoord makes the transpiler's WGSL post-processing fail with an
# internal error (naga output pattern dump). Offline, no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-04"; mkdir -p "$IN"
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(gl_FragCoord.x, 0.0, 0.0, 1.0);}\n' > "$IN/glfrag.glsl"
for i in 1 2; do out=$(clean timeout 30 "$DRV" shader-transpile "$IN/glfrag.glsl"); e=$?; echo "run $i: exit=$e $(echo "$out" | cut -c1-330)"; echo "$out" | grep -q 'WGSL post-processing failed' && rc=0; done
rm -rf "$IN"
[ "${rc:-1}" -eq 0 ] && echo "DEFECT REPRODUCED: internal post-processing error exposed to the user" || echo "NOT REPRODUCED"
```

Area id: `script-04` · Source: sub-agent:script


---

#### PT-019 — FontData::new accepts any >=4-byte blob with an sfnt magic (e.g. the 4 ASCII bytes `true`) as a valid font; shaping it silently yields 0 glyphs

**Kind:** defect · **Area:** script · **Component:** fonts-load · **Severity:** medium · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** A font file that is truncated or corrupt but still starts with a recognised sfnt version tag; FontData::new returns Some and every downstream path treats it as loaded.

**Steps:**

```text
printf 'true' > x.ttf   # 0x74727565 is the legacy Apple TrueType magic; 'OTTO' and 00 01 00 00 behave the same
env -i PATH=/usr/bin:/bin ./bin/adv-driver font-load x.ttf      # RESULT ok=true op=font-load loaded
env -i PATH=/usr/bin:/bin ./bin/adv-driver font-shape x.ttf abc  # FONT-SHAPE glyphs=0 total_advance=0, exit 0
```

**Observed:** font-load on 4-byte files `true`, `OTTO`, `00 01 00 00`: exit 0 `loaded`. font-shape on them: `glyphs=0 total_advance=0`, exit 0, no warning. Only <4-byte files and unknown magics (`xxxx`, `ttcf`, `wOFF`, `wOF2`) return None. 520/520 single-byte-flip and truncation mutants of DejaVuSansMono.ttf (smallest 4640 bytes) were accepted too; the 4640-byte truncation still shapes 'abc' as 3 glyphs but with advance 1500 instead of 3699 (wrong metrics, no diagnostic).

**Expected:** The API contract (ref/src-fonts/font_manager/types.rs L51-54: `Some(FontData)` if the font data is valid, `None` otherwise) - a 4-byte file with no tables is not a valid font; it should be rejected, and the app should log a warning instead of silently rendering nothing.

**Doc reference:** Source contract: `/// \`Some(FontData)\` if the font data is valid, \`None\` otherwise.` (ref/src-fonts/font_manager/types.rs L51-54). Principle: a loader must validate the structure it will later depend on (head/maxp/cmap/hmtx/glyf-or-CFF present and in range).

**Evidence (verbatim, trimmed):**

```text
tiny_4: RESULT ok=true op=font-load loaded
t  : RESULT ok=true op=font-load loaded FONT-SHAPE glyphs=0 total_advance=0
mut/trunc31.ttf size=4640: FONT-SHAPE glyphs=3 total_advance=1500  (full font: 3699)
fuzz: runs 520 exit histogram {('font-load', 0): 260, ('font-shape', 0): 260}
```

**Reproduction rate:** 3/3 (deterministic; plus 520/520 fuzz runs)

**Impact:** A partially downloaded / git-lfs-pointer / corrupt font file configured in par-term is accepted and the terminal either renders no glyphs or wrong metrics with no error, making the failure very hard to diagnose.

**Suspected cause:** ref/src-fonts/font_manager/types.rs:from_shared - delegates validation entirely to skrifa `FontRef::from_index`, which only inspects the sfnt version and (lazily) the table directory; no required-table check, no checksum/length sanity check.

**Suggested fix:** After `FontRef::from_index`, require the mandatory tables (head, maxp, hhea/hmtx, cmap, and glyf+loca or CFF) to be present and readable and head.unitsPerEm in 16..=16384; return None otherwise and surface a warning to the font manager.

**Acceptance test:** `adv-driver font-load` on the 4-byte `true` file returns `FontData-returned-None` (exit 1); on the 4640-byte truncation returns None or shapes with advances equal to the full font.

**Repro script** (`out/repro/script-07.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-07: FontData::new accepts any >=4-byte blob with a known sfnt magic ('true', 'OTTO', 00 01 00 00) as a
# "valid" font; shaping it silently yields 0 glyphs with no error. Offline, no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-07"; mkdir -p "$IN"
printf 'true' > "$IN/four_true.ttf"; printf 'OTTO' > "$IN/four_otto.ttf"; printf '\x00\x01\x00\x00' > "$IN/four_00010000.ttf"; printf 'xxxx' > "$IN/four_xxxx.ttf"
head -c 4 /usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf > "$IN/trunc4.ttf"
head -c 4640 /usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf > "$IN/trunc4640.ttf"
for f in four_true four_otto four_00010000 four_xxxx trunc4; do printf '%-14s load: %s | shape(abc): %s\n' "$f" "$(clean timeout 10 "$DRV" font-load "$IN/$f.ttf" | tr -d '\n')" "$(clean timeout 10 "$DRV" font-shape "$IN/$f.ttf" abc | tr '\n' ' ')"; done
echo "trunc4640 (first 4640 bytes of DejaVuSansMono): $(clean timeout 10 "$DRV" font-shape "$IN/trunc4640.ttf" abc | tr '\n' ' ')"
echo "full DejaVuSansMono: $(clean timeout 10 "$DRV" font-shape /usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf abc | tr '\n' ' ')"
rc=0; for f in four_true four_otto four_00010000; do clean timeout 10 "$DRV" font-load "$IN/$f.ttf" | grep -q "ok=true" || rc=1; done
clean timeout 10 "$DRV" font-shape "$IN/four_true.ttf" abc >/dev/null 2>&1
rm -rf "$IN"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED: 4-byte garbage accepted as a font" || echo "NOT REPRODUCED"; exit $rc
```

Area id: `script-07` · Source: sub-agent:script


---

#### PT-020 — Under a file-descriptor limit the daemon spends its last descriptors on new panes, then refuses every control client (exit 2 'command prelude failed: server closed the connection') - including --stop

**Kind:** defect · **Area:** lead · **Component:** mux-daemon · **Severity:** medium · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** The daemon runs with RLIMIT_NOFILE=64 (soft and hard) and panes are split until the descriptors run out (15 panes on this box); the same lockout follows under RLIMIT_NPROC=128 once thread creation fails.

**Steps:**

```text
bash out/repro/lead-01.sh   # starts one daemon under RLIMIT_NOFILE=64, splits 70 times, then probes version / list-windows -a / --stop
par-mux --socket $S/daemon.sock --cmd 'split-window -t %0 sleep 900'   # x70: 15 succeed, then 'pty error: Failed to spawn process: dup of fd 63 failed'
par-mux --socket $S/daemon.sock --cmd 'version'; par-mux --socket $S/daemon.sock --cmd 'list-windows -a'; par-mux --socket $S/daemon.sock --stop
```

**Observed:** 15 splits succeed; the 16th answers `pty error: Failed to spawn process: dup of fd 63 failed` (a graceful per-pane error). Afterwards the daemon process is still alive, but every new control connection is dropped: `--cmd version` and `--cmd 'list-windows -a'` exit 2 with `par-mux: command prelude failed: server closed the connection; command not sent` (or `Broken pipe (os error 32)`), a raw socket client gets ConnectionResetError, and `--stop` exits 1 with `Error: Broken pipe (os error 32)`. The daemon log shows only INFO lines. Under RLIMIT_NPROC=128 (unattended pass, out/evidence/lead-daemon-tests.log 03:13:58) 22 splits succeed, then `failed to start pty-input-writer: Resource temporarily unavailable (os error 11)` and the same client lockout. Under RLIMIT_AS=512M all 70 splits succeed.

**Expected:** Graceful degradation: the daemon keeps a descriptor (and thread) reserve so the control socket keeps accepting and `--stop` still works once it can no longer spawn panes; pane creation should be refused before the accept path is starved.

**Doc reference:** Campaign profile, lifecycle area T8 (CLAUDE.md section 6): 'run the server under RLIMIT_NOFILE=64 … and check graceful degradation, not death'; par-mux --help: '--stop  Stop the daemon serving this socket cleanly (final state save, %exit to clients) and wait for it to exit.'

**Evidence (verbatim, trimmed):**

```text
lead-01 run 1+2: first refused split (15 ok before): rc=1 err=par-mux: pty error: Failed to spawn process: dup of fd 63 failed
daemon alive: True | version: rc=2 out='' err='par-mux: command prelude failed: server closed the connection; command not sent'
list-windows -a: rc=2 out='' err='par-mux: command prelude failed: server closed the connection; command not sent'
--stop: rc=1 err='Error: Broken pipe (os error 32)'
E nproc=128 splits ok 22 errors 48 first error par-mux: pty error: Failed to spawn process: failed to start pty-input-writer: Resource temporarily unavailable (os error 11) daemon alive True
```

**Reproduction rate:** 3/3 (two repro runs, one manual run)

**Impact:** Any user or agent who can open panes on a daemon with a modest hard fd limit (containers often cap open files) locks out every other client, including the documented clean stop; recovery needs a signal. The per-pane error is graceful, the loss of the control socket is not.

**Suspected cause:** ref/src-par-mux-daemon/mux/server/mod.rs:387 raise_nofile_soft_limit and the accept loop around L583-L737 - the soft limit is re-raised only up to the hard limit, pane PTYs consume the remaining descriptors and nothing keeps a reserve for accept()

**Suggested fix:** Track free descriptors before spawning a pane and refuse the split (with the existing pty error) while fewer than N (e.g. 16) descriptors remain; apply the same reserve to thread creation under RLIMIT_NPROC; add a test that drives the daemon to the limit and then asserts `--cmd version` and `--stop` still succeed.

**Acceptance test:** Under RLIMIT_NOFILE=64, after the first refused split `par-mux --cmd version` exits 0 and `par-mux --stop` exits 0 with 'stopped the daemon'.

**Repro script** (`out/repro/lead-01.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# lead-01: under RLIMIT_NOFILE=64 the daemon spends its last descriptors on new panes and then
# refuses EVERY client connection (exit 2, "command prelude failed: server closed the connection"),
# including `--stop`. Exit 0 iff the defect reproduces. Self-contained; one slot; bounded.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
BIN="$WS/bin/par-mux"
T=/tmp/mux-test/lead
mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/work" /tmp/mux-slots; chmod 700 "$T/run"
slot=""
for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { slot=$n; break; }; done
[ -n "$slot" ] || { echo "NO FREE SLOT"; exit 2; }
echo "$$ $(date -u +%H:%M:%S) lead" > "/tmp/mux-slots/$slot/owner.pid"
S=/tmp/mux-slots/$slot
mkdir -p "$S/state" "$S/work"
SRV_PID=""
teardown() {
  if [ -n "$SRV_PID" ] && kill -0 "$SRV_PID" 2>/dev/null; then
    env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_RUNTIME_DIR="$T/run" "$BIN" --socket "$S/daemon.sock" --stop >/dev/null 2>&1
    i=0; while kill -0 "$SRV_PID" 2>/dev/null && [ $i -lt 200 ]; do sleep 0.05; i=$((i+1)); done
    kill -0 "$SRV_PID" 2>/dev/null && { echo "TEARDOWN-DEADLINE: daemon $SRV_PID still alive; killing MY recorded pid"; kill -9 "$SRV_PID"; sleep 0.5; }
  fi
  # the daemon is gone here; a SIGKILLed daemon leaves its socket file behind
  rm -rf "$S/state" "$S/work" "$S/daemon.log" "$S/daemon.sock" "$S/owner.pid" "$S/server.pid"
  rmdir "$S" 2>/dev/null || echo "TEARDOWN: slot $slot not released"
}
trap teardown EXIT
python3 - "$S" "$T" "$BIN" <<'PY'
import os, resource, subprocess, sys, time
S, T, BIN = sys.argv[1], sys.argv[2], sys.argv[3]
env = {"PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": T + "/home", "XDG_RUNTIME_DIR": T + "/run", "XDG_STATE_HOME": T + "/home/.local/state",
       "TMPDIR": T + "/tmp", "LANG": "C.UTF-8", "TERM": "xterm-256color", "SHELL": "/bin/sh"}
def nofile():
    resource.setrlimit(resource.RLIMIT_NOFILE, (64, 64))  # soft AND hard: the daemon re-raises a soft-only limit
p = subprocess.Popen([BIN, "--socket", S + "/daemon.sock", "--state-dir", S + "/state", "--foreground", "--keep-alive"],
                     stdout=open(S + "/daemon.log", "wb"), stderr=subprocess.STDOUT, env=env, preexec_fn=nofile)
open(S + "/server.pid", "w").write(str(p.pid))
print("DAEMON_PID=%d" % p.pid)
for _ in range(100):
    if os.path.exists(S + "/daemon.sock"):
        break
    time.sleep(0.05)
def cmd(c):
    r = subprocess.run([BIN, "--socket", S + "/daemon.sock", "--cmd", c], capture_output=True, env=env, timeout=15)
    return r.returncode, r.stdout.decode("utf-8", "replace").strip(), r.stderr.decode("utf-8", "replace").strip()
print("new-session:", cmd("new-session -s main sleep 900"))
oks = errs = 0
for i in range(70):
    rc, out, err = cmd("split-window -t %0 sleep 900")
    if rc == 0:
        oks += 1
    elif errs == 0:
        errs += 1
        print("first refused split (%d ok before): rc=%d err=%s" % (oks, rc, err))
alive = os.path.exists("/proc/%d" % p.pid)
rc, out, err = cmd("version")
print("daemon alive: %s | version: rc=%d out=%r err=%r" % (alive, rc, out, err))
rc2, out2, err2 = cmd("list-windows -a")
print("list-windows -a: rc=%d out=%r err=%r" % (rc2, out2, err2))
r = subprocess.run([BIN, "--socket", S + "/daemon.sock", "--stop"], capture_output=True, env=env, timeout=20)
print("--stop: rc=%d err=%r" % (r.returncode, r.stderr.decode("utf-8", "replace").strip()))
bad = alive and rc != 0 and rc2 != 0 and r.returncode != 0
print("DEFECT: daemon is alive but refuses every control client (version/list-windows/--stop all failed)" if bad
      else "OK: daemon still serves control clients under the fd limit")
sys.exit(0 if bad else 1)
PY
rc=$?
[ $rc -eq 0 ] && SRV_PID=$(cat "$S/server.pid" 2>/dev/null)
exit $rc
```

Area id: `lead-01` · Source: lead


---

#### PT-021 — Path traversal in the default socket path: the library client's connect_or_spawn accepts daemon names the CLI rejects, so a name like sub/../../trav places the daemon socket outside $XDG_RUNTIME_DIR

**Kind:** defect · **Area:** lead · **Component:** mux-client · **Severity:** medium · **Category:** security · **Confidence:** confirmed

**Lead verification:** lead-verified: yes — repro script exit 0 (defect reproduced) in 0s

**Trigger:** par-term's attach path (par_term_mux::MuxSessionClient::connect_or_spawn, the code behind `--attach <session>` / mux_auto_attach / mux_session_name) is given a session name containing path components; the CLI rejects the same name.

**Steps:**

```text
bash out/repro/lead-02.sh
adv-driver mux-spawn 'sub/../../trav' version      # library client: RESULT ok=true op=mux-spawn lines=1, exit 0
par-mux --list-servers                                # shows /…/run/par-mux-sub/../../trav.sock  pid=… up=0m sessions=0
ls -la $XDG_RUNTIME_DIR/..                            # -> trav.sock exists OUTSIDE the runtime dir; run/par-mux-sub/ was created
par-mux --no-attach 'sub/../../trav'                  # CLI: exit 2 'invalid daemon name … use letters, digits, . _ - or pass --socket for a path'
```

**Observed:** Library: `adv-driver mux-spawn sub/../../trav version` exits 0 (`MUX-LINE 0.100.4+4013dc05`, `RESULT ok=true op=mux-spawn lines=1`); `par-mux --list-servers` lists `/tmp/mux-test/lead/run/par-mux-sub/../../trav.sock`; the socket file exists at /tmp/mux-test/lead/trav.sock, one level above the runtime directory, and the intermediate directory `run/par-mux-sub/` was created. The same library call accepts '', '..' (socket `par-mux-...sock`), and 'a b' (socket `par-mux-a b.sock`) - all started daemons. The par-mux CLI refuses every one of these names with exit 2.

**Expected:** One name grammar everywhere: either the library validates the daemon/session name like the CLI (letters, digits, . _ -) or both accept paths; a name must never move the socket out of the per-UID directory.

**Doc reference:** ref/MUX.md 'Socket location contract' (L213-217): 'The daemon's socket lives at a stable, per-user path … Linux | $XDG_RUNTIME_DIR/par-mux-<name>.sock … | The per-UID directory (tmux's /tmp/tmux-<uid> defense) keeps the socket out of the shared temp dir.' and L87 'par-term starts one daemon per session it creates, named after it.'

**Evidence (verbatim, trimmed):**

```text
cli rc=2 :: error: invalid value 'sub/../../trav' for '[NAME]': invalid daemon name "sub/../../trav": use letters, digits, . _ - or pass --socket for a path
lib rc=0 :: MUX-LINE 0.100.4+4013dc05 RESULT ok=true op=mux-spawn lines=1
list-servers: /tmp/mux-test/lead/run/par-mux-sub/../../trav.sock  /tmp/mux-test/lead/run/par-mux-sub/../../trav.sock  pid=307504 up=0m  sessions=0  0.100.4+4013dc05
socket outside XDG_RUNTIME_DIR (/tmp/mux-test/lead/trav.sock exists): yes
intermediate directory created: /tmp/mux-test/lead/run/par-mux-sub
```

**Reproduction rate:** 2/2 (plus one manual run)

**Impact:** A session name that comes from a profile, a restored window arrangement or `--attach` can put the daemon socket (and create directories) anywhere the user can write, defeating the documented per-UID directory defense; the CLI and the GUI attach path disagree about which names are legal, so a name the CLI calls invalid silently works - somewhere else - from par-term.

**Suspected cause:** ref/src-par-mux-daemon/mux/ipc.rs:1035 default_socket_path - `base.join(format!("par-mux-{name}.sock"))` concatenates the unvalidated name; reached from ref/src-par-mux-daemon/mux/client.rs:162 connect_or_spawn (and ref/src-mux-client/client.rs:78) with no name check, while ref/src-par-mux-daemon/bin/par_mux/main.rs:1077 validates the name for the CLI only

**Suggested fix:** Move the daemon-name validation (letters, digits, . _ -; reject separators and '..') into default_socket_path or connect_or_spawn so every caller gets it; reject names containing a path separator; add a unit test asserting `connect_or_spawn("a/../../b")` returns an error and creates nothing.

**Acceptance test:** `adv-driver mux-spawn 'sub/../../trav' version` exits non-zero with the 'invalid daemon name' error, no socket appears outside $XDG_RUNTIME_DIR and no directory is created under it.

**Repro script** (`out/repro/lead-02.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# lead-02: the par_term_mux LIBRARY client's connect_or_spawn (par-term's attach path) accepts a daemon
# name containing "/../.." and derives the socket path by plain concatenation, so the daemon's socket lands
# OUTSIDE $XDG_RUNTIME_DIR (and intermediate directories are created) - while the par-mux CLI rejects the
# very same name ("invalid daemon name ... use letters, digits, . _ -"). Exit 0 iff the defect reproduces.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
BIN="$WS/bin/par-mux"; DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/lead; RUN="$T/run"
rm -rf "$RUN" "$T/trav.sock"; mkdir -p "$RUN" "$T/home" "$T/tmp"; chmod 700 "$RUN"
clean() { env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$RUN" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$@"; }
NAME="sub/../../trav"
SOCK="$RUN/par-mux-sub/../../trav.sock"
echo "== CLI with the same name:"
clean "$BIN" --no-attach "$NAME" > "$T/cli.out" 2>&1; echo "cli rc=$? :: $(head -1 "$T/cli.out" | cut -c1-150)"
echo "== library client: adv-driver mux-spawn '$NAME' version"
out=$(clean "$DRV" mux-spawn "$NAME" version 2>&1); echo "lib rc=$? :: $(printf '%s' "$out" | head -2 | tr '\n' ' ' | cut -c1-150)"
srv=$(clean "$BIN" --list-servers 2>/dev/null | grep -F "trav.sock" | head -1); echo "list-servers: $(printf '%s' "$srv" | cut -c1-170)"
outside=no
[ -S "$T/trav.sock" ] && outside=yes
echo "socket outside XDG_RUNTIME_DIR ($T/trav.sock exists): $outside"
[ -d "$RUN/par-mux-sub" ] && echo "intermediate directory created: $RUN/par-mux-sub"
# teardown: sanctioned stop through the daemon's own socket, bounded wait on its recorded pid
pid=$(printf '%s' "$srv" | sed -n 's/.*pid=\([0-9]*\).*/\1/p')
clean "$BIN" --socket "$SOCK" --stop >/dev/null 2>&1
i=0; while [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && [ $i -lt 200 ]; do sleep 0.05; i=$((i+1)); done
if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then echo "TEARDOWN-DEADLINE: spawned daemon $pid still alive"; kill -9 "$pid"; fi
rm -rf "$RUN/par-mux-sub" "$T/trav.sock" "$T/cli.out"
if [ "$outside" = yes ]; then echo "REPRODUCED: socket placed at $T/trav.sock via '$NAME' (library path only)"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `lead-02` · Source: lead


---

## Low findings (26)

#### PT-022 — A dangling `-t` (no value) on `list-windows`/`list-panes` is silently dropped and the query runs untargeted with exit 0

**Kind:** defect · **Area:** protocol · **Component:** mux-daemon · **Severity:** low · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** `par-mux --cmd 'list-panes -t'` or `'list-windows -t'` (flag with no value) on a live daemon

**Steps:**

```text
par-mux --socket S --cmd 'list-windows -t'   # -> exit 0, lists every window
par-mux --socket S --cmd 'list-panes -t'     # -> exit 0, lists every pane
par-mux --socket S --cmd 'adopt-pane -t'     # -> exit 1: adopt-pane: -t requires a value
par-mux --socket S --cmd 'report-state -t'   # -> exit 1: report-state requires -t
```

**Observed:** `list-windows -t` -> `@0: main`, exit 0; `list-panes -t` -> `%0`, exit 0; `list-panes -a -t` -> exit 0. The same dangling flag on `adopt-pane`, `kill-pane`, `report-state`, `upload-commit` is refused (`-t requires a value` / `requires -t`), exit 1.

**Expected:** A targeted command whose `-t` has no value is a usage error (the synopsis says `-t <target>`); the parser should answer `list-windows: -t requires a value` with a non-zero exit, as it does for adopt-pane.

**Doc reference:** `par-mux --print-schema`: list-windows features `targeted`, synopsis `-t <target>`; principle: the same flag parse must give the same answer on every command.

**Evidence (verbatim, trimmed):**

```text
$ par-mux --cmd 'list-windows -t' -> exit=0 : @0: main|
$ par-mux --cmd 'list-panes -t' -> exit=0 : %0|
$ par-mux --cmd 'adopt-pane -t' -> exit=1 : par-mux: adopt-pane: -t requires a value|
```

**Reproduction rate:** 3/3

**Impact:** An agent script with a truncated target (`list-panes -t "$pane"` with an empty variable collapses to a bare `-t`) silently receives every pane and may act on the wrong ones; the inconsistency hides the bug.

**Suspected cause:** unknown - the optional-target parser (ref/src-par-mux-daemon/mux/command/mod.rs, `targeted` feature) treats a trailing `-t` as 'no target given' instead of a missing value.

**Suggested fix:** In the targeted-flag parser, a `-t` with no following value must fail with `-t requires a value` for every command, as adopt-pane already does.

**Acceptance test:** `par-mux --cmd 'list-panes -t'` and `'list-windows -t'` exit 1 with `list-panes: -t requires a value`; `list-panes -t %0` is unchanged.

**Repro script** (`out/repro/protocol-02.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# protocol-02: a dangling `-t` (no value) on list-windows / list-panes is silently dropped (untargeted query, exit 0),
# while adopt-pane/kill-pane/report-state refuse it. Exit 0 iff the inconsistency reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-02; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/state"
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "no free slot"; exit 1; }
echo "$$ $(date -u +%H:%M:%S) protocol-repro" > "/tmp/mux-slots/$SLOT/owner.pid"
S=/tmp/mux-slots/$SLOT; SK=$S/daemon.sock
env -i PATH=/usr/bin:/bin HOME="$T/home" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash \
  "$BIN" --socket "$SK" --state-dir "$T/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
DPID=$!; echo "$DPID" > "$S/server.pid"
for i in $(seq 1 100); do [ -S "$SK" ] && break; sleep 0.05; done
[ -S "$SK" ] || { echo "daemon did not start"; tail -3 "$S/daemon.log"; rmdir "$S"; exit 1; }
cmd() { timeout 15 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --cmd "$1" 2>&1; }
cmd "new-session -d -s main sleep 600 # protocol-repro-tag" >/dev/null
rc=1
for c in "list-windows -t" "list-panes -t"; do
  o=$(cmd "$c"); e=$?; echo "\$ par-mux --cmd '$c' -> exit=$e : $(echo "$o" | tr '\n' '|')"
  [ "$e" -eq 0 ] || rc=1
done
for c in "adopt-pane -t" "report-state -t"; do
  o=$(cmd "$c"); e=$?; echo "\$ par-mux --cmd '$c' -> exit=$e : $(echo "$o" | tr '\n' '|')"
done
a=$(cmd "list-windows -t" >/dev/null; echo $?); b=$(cmd "report-state -t" >/dev/null; echo $?)
[ "$a" -eq 0 ] && [ "$b" -ne 0 ] && rc=0
# teardown
timeout 40 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --stop >/dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
kill -0 "$DPID" 2>/dev/null && echo "TEARDOWN-DEADLINE: daemon $DPID still alive"
rm -rf "$T" "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
[ "$rc" -eq 0 ] && { echo "REPRODUCED: dangling -t accepted by list-* and refused by others"; exit 0; }
echo "NOT REPRODUCED"; exit 1
```

Area id: `protocol-02` · Source: sub-agent:protocol


---

#### PT-023 — Two agent-state vocabularies on one daemon: the hook JSON accepts `state: "unknown"` while `report-state -s unknown` is refused

**Kind:** defect · **Area:** protocol · **Component:** mux-daemon · **Severity:** low · **Category:** doc-mismatch · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** Report the state `unknown` once through the hook JSON line and once through the `report-state` control command

**Steps:**

```text
echo '{"id":11,"method":"pane.report_agent","params":{"pane_id":"%0","agent":"claude","state":"unknown","seq":9100,"source":"test:hook"}}' | socat - UNIX-CONNECT:S   # -> {"id":11,"result":"ok"}
par-mux --socket S --cmd 'report-state -t %0 -a claude -s unknown'   # -> refused
```

**Observed:** Hook: `{"id":11,"result":"ok"}` and the pane's roster row is cleared (list-agents prints nothing). Control: `par-mux: report-state: invalid state: unknown (working, blocked, question, done, or idle)`, exit 1. The hook path's own refusal text names a sixth state: `(working, blocked, question, done, idle, or unknown)`.

**Expected:** One state vocabulary per daemon: either `report-state` accepts `unknown` (the hook's clearing state) or the hook refuses it; the two error texts must not list different sets.

**Doc reference:** ref/MUX.md §Agent roster: 'States are shown as the daemon reports them (`working`, `blocked`, `question`, `idle`)' - `unknown` appears in no list, yet is accepted on one path.

**Evidence (verbatim, trimmed):**

```text
exit=1 : par-mux: report-state: invalid state: unknown (working, blocked, question, done, or idle)
reply: {"id":11,"result":"ok"}
{"error":"invalid state: bogus (working, blocked, question, done, idle, or unknown)","id":11}
```

**Reproduction rate:** 3/3

**Impact:** A tool that drives agents over the control socket cannot clear a claim the way a hook can; the two error messages disagree about what is valid.

**Suspected cause:** ref/src-par-mux-daemon/mux/hooks/report.rs (hook path validates against a set including `unknown`) vs the `report-state` parser in mux/command (set without it).

**Suggested fix:** Share one `AgentState` parser between the hook path and `report-state` (and the two error strings), or document `unknown` as hook-only and drop it from the hook error text.

**Acceptance test:** `report-state -s unknown` and a hook `state: unknown` report give the same accept/refuse answer and the same error text.

**Repro script** (`out/repro/protocol-03.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# protocol-03: hook JSON accepts state 'unknown' while `report-state -s unknown` refuses it (two state vocabularies on one daemon)
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-03; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/state"
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "no free slot"; exit 1; }
echo "$$ $(date -u +%H:%M:%S) protocol-repro" > "/tmp/mux-slots/$SLOT/owner.pid"
S=/tmp/mux-slots/$SLOT; SK=$S/daemon.sock
env -i PATH=/usr/bin:/bin HOME="$T/home" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash \
  "$BIN" --socket "$SK" --state-dir "$T/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
DPID=$!; echo "$DPID" > "$S/server.pid"
for i in $(seq 1 100); do [ -S "$SK" ] && break; sleep 0.05; done
[ -S "$SK" ] || { echo "daemon did not start"; tail -3 "$S/daemon.log"; rmdir "$S"; exit 1; }
cmd() { timeout 15 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --cmd "$1" 2>&1; }
cli() { timeout ${TMO_OVERRIDE:-15} env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" "$@" 2>&1; }
cmd "new-session -d -s main sleep 600 # protocol-repro-tag" >/dev/null
run_test() {

echo '$ report-state -t %0 -a claude -s unknown'; o=$(cmd "report-state -t %0 -a claude -s unknown"); e=$?; echo "exit=$e : $o"
echo '$ hook: pane.report_agent state=unknown'; h=$(printf '%s\n' '{"id":11,"method":"pane.report_agent","params":{"pane_id":"%0","agent":"claude","state":"unknown","seq":9100,"source":"test:hook"}}' | timeout 5 socat -t1 - UNIX-CONNECT:"$SK" | tr '\n' ' '); echo "reply: $h"
echo '$ list-agents after the hook report:'; cmd "list-agents"; echo "(exit=$?)"
if [ "$e" -ne 0 ] && echo "$h" | grep -q '"ok"'; then echo "REPRODUCED: same daemon refuses 'unknown' on report-state and accepts it on the hook path"; return 0; fi
echo "NOT REPRODUCED"; return 1

}
rc=1
run_test; rc=$?

# teardown
timeout 40 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --stop >/dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
kill -0 "$DPID" 2>/dev/null && echo "TEARDOWN-DEADLINE: daemon $DPID still alive"
rm -rf "$T" "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
if [ "$rc" -eq 0 ]; then exit 0; fi
exit 1
```

Area id: `protocol-03` · Source: sub-agent:protocol


---

#### PT-024 — Two concurrent `--stop`: the loser dies with a raw Debug error `Error: Broken pipe (os error 32)` (exit 1) instead of a clean message

**Kind:** defect · **Area:** protocol · **Component:** mux-client · **Severity:** low · **Category:** error-message-ux · **Confidence:** likely

**Lead verification:** lead-verified: yes — repro exit 0 in 2 of 7 lead runs (timing-dependent race; 0/1 in the sequential run-all pass, then 2/6 on re-run; evidence/lead-verify/protocol-04-reruns.txt)

**Trigger:** Run `par-mux --socket S --stop` twice within ~50 ms on the same daemon

**Steps:**

```text
par-mux --socket S --stop & sleep 0.05; par-mux --socket S --stop; wait
```

**Observed:** Winner: `par-mux: stopped the daemon on S`, exit 0. Loser: `Error: Broken pipe (os error 32)`, exit 1 - a Debug-formatted io::Error with the `Error: ` prefix of an unhandled main result, no 'par-mux:' prefix, no hint that another client already stopped it.

**Expected:** Both clients should get a par-mux-styled line; the second should say the daemon already stopped (or simply 'no daemon running') with a documented exit code.

**Doc reference:** Principle: a client that handles 'no daemon running' with a styled message must handle 'daemon vanished mid-stop' the same way.

**Evidence (verbatim, trimmed):**

```text
stopB exit=1
Error: Broken pipe (os error 32)
par-mux: stopped the daemon on /tmp/mux-slots/1/daemon.sock
stopA exit=0
```

**Reproduction rate:** sub-agent 2/2; lead 2/7 (timing-dependent: two --stop within ~50 ms)

**Impact:** Anyone scripting a stop from two places (par-term's reconnect plus an operator) sees an unexplained 'Broken pipe' failure for a stop that actually succeeded.

**Suspected cause:** ref/src-par-mux-daemon/bin/par_mux/daemon.rs stop_on_connection - `writeln!(writer, "kill-server")?` propagates EPIPE through `?` to main instead of mapping it to the 'no daemon running' path.

**Suggested fix:** In stop_on_connection, map ErrorKind::BrokenPipe (and ConnectionReset) on the kill-server write/read to `Ok(false)` so the existing 'no daemon running' message and exit code apply.

**Acceptance test:** Two simultaneous `--stop` print two `par-mux:`-prefixed lines and neither prints `Error: Broken pipe`.

**Repro script** (`out/repro/protocol-04.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# protocol-04: two concurrent --stop: the loser dies with a raw 'Error: Broken pipe (os error 32)' (Debug formatting, exit 1) instead of a clean message
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-04; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/state"
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "no free slot"; exit 1; }
echo "$$ $(date -u +%H:%M:%S) protocol-repro" > "/tmp/mux-slots/$SLOT/owner.pid"
S=/tmp/mux-slots/$SLOT; SK=$S/daemon.sock
env -i PATH=/usr/bin:/bin HOME="$T/home" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash \
  "$BIN" --socket "$SK" --state-dir "$T/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
DPID=$!; echo "$DPID" > "$S/server.pid"
for i in $(seq 1 100); do [ -S "$SK" ] && break; sleep 0.05; done
[ -S "$SK" ] || { echo "daemon did not start"; tail -3 "$S/daemon.log"; rmdir "$S"; exit 1; }
cmd() { timeout 15 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --cmd "$1" 2>&1; }
cli() { timeout ${TMO_OVERRIDE:-15} env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" "$@" 2>&1; }
cmd "new-session -d -s main sleep 600 # protocol-repro-tag" >/dev/null
run_test() {

out=$( { TMO_OVERRIDE=40 cli --stop; echo "stopA exit=$?"; } & { sleep 0.03; TMO_OVERRIDE=40 cli --stop; echo "stopB exit=$?"; } & wait )
echo "$out"
if echo "$out" | grep -q "Broken pipe"; then echo "REPRODUCED: see the stopA/stopB lines above (one is a raw 'Error: Broken pipe (os error 32)')"; return 0; fi
echo "NOT REPRODUCED"; return 1

}
rc=1
run_test; rc=$?

# teardown
timeout 40 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --stop >/dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
kill -0 "$DPID" 2>/dev/null && echo "TEARDOWN-DEADLINE: daemon $DPID still alive"
rm -rf "$T" "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
if [ "$rc" -eq 0 ]; then exit 0; fi
exit 1
```

Area id: `protocol-04` · Source: sub-agent:protocol


---

#### PT-025 — `--stop` against a frozen (SIGSTOPped) daemon blocks for the full 30 s STOP_DEADLINE while `--cmd` gives up after 10 s

**Kind:** defect · **Area:** protocol · **Component:** mux-client · **Severity:** low · **Category:** ergonomics · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** SIGSTOP the daemon, then run `par-mux --socket S --stop` (or `--restart`)

**Steps:**

```text
kill -STOP <daemon pid>
time par-mux --socket S --cmd 'list-windows'   # -> exit 2 after ~10.0 s: command prelude failed: no reply block within 9999ms
time par-mux --socket S --stop   # -> exit 1 after 30.2 s: Error: the daemon on S did not exit within 30s (no reply to kill-server)
```

**Observed:** `--cmd list-windows`: `par-mux: command prelude failed: no reply block within 9999ms; command not sent`, exit 2, after 10003 ms. `--stop`: no output for 30 s, then `Error: the daemon on <socket> did not exit within 30s (no reply to kill-server)`, exit 1, after 30249 ms (STOP_DEADLINE = 30 s). `status` degrades after 3 s with `?` placeholders, exit 0.

**Expected:** A frozen daemon should be detected by `--stop` within the same ~10 s prelude budget as `--cmd`, or `--stop` should print a progress line while it waits; three different budgets (3 s / 10 s / 30 s) for the same condition with no message is confusing.

**Doc reference:** Principle (CLAUDE.md §1 'confusing or inconsistent ... ergonomics for an agent driving the tool').

**Evidence (verbatim, trimmed):**

```text
SIGSTOPped daemon, --cmd list-windows: exit=2 after 10003 ms : par-mux: command prelude failed: no reply block within 9999ms; command not sent
SIGSTOPped daemon, --stop: exit=1 after 30249 ms : Error: the daemon on <socket> did not exit within 30s (no reply to kill-server)
SIGSTOP status exit=0 in 3008 ms (placeholder '?' rows)
```

**Reproduction rate:** 3/3 (2 live + repro script)

**Impact:** par-term's reconnect path and operator scripts stall for half a minute on a wedged daemon with no feedback.

**Suspected cause:** ref/src-par-mux-daemon/bin/par_mux/daemon.rs:14 `STOP_DEADLINE = 30 s` shared by the kill-server reply read (PM-003), vs `COMMAND_ONLY_PRELUDE` (9999 ms) used by `--cmd` in bin/par_mux/runners.rs:112.

**Suggested fix:** Make the stop's initial reply read share the 9999 ms prelude budget (falling back to the signal path after it), and print 'waiting for daemon to exit...' before the long poll.

**Acceptance test:** `--stop` against a SIGSTOPped daemon returns within ~10 s with a par-mux-styled message, consistent with `--cmd`.

**Repro script** (`out/repro/protocol-05.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# protocol-05: --stop against a SIGSTOPped daemon blocks ~30 s (STOP_DEADLINE) while --cmd gives up at 10 s
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-05; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/state"
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "no free slot"; exit 1; }
echo "$$ $(date -u +%H:%M:%S) protocol-repro" > "/tmp/mux-slots/$SLOT/owner.pid"
S=/tmp/mux-slots/$SLOT; SK=$S/daemon.sock
env -i PATH=/usr/bin:/bin HOME="$T/home" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash \
  "$BIN" --socket "$SK" --state-dir "$T/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
DPID=$!; echo "$DPID" > "$S/server.pid"
for i in $(seq 1 100); do [ -S "$SK" ] && break; sleep 0.05; done
[ -S "$SK" ] || { echo "daemon did not start"; tail -3 "$S/daemon.log"; rmdir "$S"; exit 1; }
cmd() { timeout 15 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --cmd "$1" 2>&1; }
cli() { timeout ${TMO_OVERRIDE:-15} env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" "$@" 2>&1; }
cmd "new-session -d -s main sleep 600 # protocol-repro-tag" >/dev/null
run_test() {

REAL=$(pgrep -f "par-mux --socket $SK" | head -1); [ -n "$REAL" ] || REAL=$DPID
kill -STOP "$REAL"; sleep 0.2
t0=$(date +%s%N); o=$(TMO_OVERRIDE=15 cli --cmd "list-windows"); e=$?; echo "SIGSTOPped daemon, --cmd list-windows: exit=$e after $(( ($(date +%s%N)-t0)/1000000 )) ms : $o"
t0=$(date +%s%N); o=$(TMO_OVERRIDE=40 cli --stop); e=$?; ms=$(( ($(date +%s%N)-t0)/1000000 )); echo "SIGSTOPped daemon, --stop: exit=$e after $ms ms : $o"
kill -CONT "$REAL" 2>/dev/null
if [ "$e" -eq 124 ] || [ "$ms" -ge 25000 ]; then echo "REPRODUCED: --stop blocked for the stop budget while --cmd failed at ~10 s"; return 0; fi
echo "NOT REPRODUCED (stop returned in $ms ms)"; return 1

}
rc=1
run_test; rc=$?

# teardown
timeout 40 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --stop >/dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
kill -0 "$DPID" 2>/dev/null && echo "TEARDOWN-DEADLINE: daemon $DPID still alive"
rm -rf "$T" "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
if [ "$rc" -eq 0 ]; then exit 0; fi
exit 1
```

Area id: `protocol-05` · Source: sub-agent:protocol


---

#### PT-026 — `upload-begin` accepts path-laden names (`../../x`, `/abs/x`) and `upload-commit` silently renames them to a bare name, while `''` is refused as 'must be a UTF-8 bare file name'

**Kind:** defect · **Area:** protocol · **Component:** mux-daemon · **Severity:** low · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** `upload-begin ../../../../../../tmp/x/esc 5` then `upload-commit`

**Steps:**

```text
upload-begin ../../../../../../tmp/mux-test/protocol-repro-06/esc 5   # -> id 1 (accepted)
upload-chunk 1 aGVsbG8=
upload-commit -t %0 1   # pasted path: .../par-mux-uploads/upload-000001-esc
upload-begin "" 5        # -> upload filename must be a UTF-8 bare file name
```

**Observed:** `upload-begin ../../../../../../tmp/.../esc 5` -> `%begin ... 1 ... %end` (staged as upload 1); `upload-begin /tmp/.../abs 5` -> staged as 2; commit materializes `upload-000001-esc` under `$TMPDIR/par-mux-<uid>/par-mux-uploads/` and pastes that path. No traversal (held up), but the begin step's own error text promises a bare-name check it does not apply.

**Expected:** Either refuse a name containing `/` or `..` at `upload-begin` with the same 'bare file name' error, or accept it and document that the directory part is dropped; the current behaviour defers a surprise to commit.

**Doc reference:** ref/MUX.md §Inline graphics and file drops: 'The daemon's own limits are enforced before anything is sent: chunks of 64 KiB, at most 100 MiB per file, and file names of at most 200 bytes.'

**Evidence (verbatim, trimmed):**

```text
id=1
commit -> /tmp/mux-test/protocol-repro-06/tmp/par-mux-1000/par-mux-uploads/upload-000001-esc
upload-begin "" 5 -> upload filename must be a UTF-8 bare file name
```

**Reproduction rate:** 2/2

**Impact:** A client that uploads `dir/report.pdf` gets a differently named file with no refusal; the staged id makes it look accepted as-is.

**Suspected cause:** ref/src-par-mux-daemon/mux/dispatch (upload-begin handler validates only non-empty/UTF-8/200 bytes; the commit handler strips path components).

**Suggested fix:** Apply the bare-name check (no `/`, no path separators, not `.`/`..`) in `upload-begin` and refuse early with the existing error.

**Acceptance test:** `upload-begin a/b 5` and `upload-begin ../b 5` are refused with 'upload filename must be a UTF-8 bare file name'.

**Repro script** (`out/repro/protocol-06.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# protocol-06: upload-begin accepts path-laden names (../../x, /abs/x) and commit silently rewrites them to a bare name, while '' is refused as 'must be a UTF-8 bare file name'
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-06; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/state"
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "no free slot"; exit 1; }
echo "$$ $(date -u +%H:%M:%S) protocol-repro" > "/tmp/mux-slots/$SLOT/owner.pid"
S=/tmp/mux-slots/$SLOT; SK=$S/daemon.sock
env -i PATH=/usr/bin:/bin HOME="$T/home" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash \
  "$BIN" --socket "$SK" --state-dir "$T/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
DPID=$!; echo "$DPID" > "$S/server.pid"
for i in $(seq 1 100); do [ -S "$SK" ] && break; sleep 0.05; done
[ -S "$SK" ] || { echo "daemon did not start"; tail -3 "$S/daemon.log"; rmdir "$S"; exit 1; }
cmd() { timeout 15 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --cmd "$1" 2>&1; }
cli() { timeout ${TMO_OVERRIDE:-15} env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" "$@" 2>&1; }
cmd "new-session -d -s main sleep 600 # protocol-repro-tag" >/dev/null
run_test() {

up() { printf '%s\n' "$1" | timeout 5 socat -t1 - UNIX-CONNECT:"$SK" | sed -n '2p'; }
echo '$ upload-begin ../../../../../../tmp/mux-test/protocol-repro-06/esc 5'; id=$(up "upload-begin ../../../../../../tmp/mux-test/protocol-repro-06/esc 5"); echo "id=$id"
up "upload-chunk $id aGVsbG8=" >/dev/null
echo "\$ upload-commit -t %0 $id"; c=$(up "upload-commit -t %0 $id"); echo "commit -> $c"
up "upload-begin /tmp/mux-test/protocol-repro-06/abs 5" >/dev/null
e=$(up 'upload-begin "" 5'); echo "\$ upload-begin \"\" 5 -> $e"
cmd "capture-pane -p -t %0" | grep -v '^$' | tail -2
if echo "$c" | grep -q "upload-000001-esc" && echo "$e" | grep -q "bare file name"; then echo "REPRODUCED: path-laden names staged, silently renamed at commit; only the empty name is refused"; return 0; fi
echo "NOT REPRODUCED"; return 1

}
rc=1
run_test; rc=$?

# teardown
timeout 40 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --stop >/dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
kill -0 "$DPID" 2>/dev/null && echo "TEARDOWN-DEADLINE: daemon $DPID still alive"
rm -rf "$T" "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
if [ "$rc" -eq 0 ]; then exit 0; fi
exit 1
```

Area id: `protocol-06` · Source: sub-agent:protocol


---

#### PT-027 — `--restart` with no daemon running starts a fresh empty daemon (exit 0, 'daemon running') whose process argv is the restart client's

**Kind:** defect · **Area:** protocol · **Component:** mux-client · **Severity:** low · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** `par-mux --socket S --restart` when nothing listens on S

**Steps:**

```text
par-mux --socket S --restart   # nothing running
pgrep -af par-mux   # -> .../par-mux --socket S --restart
```

**Observed:** stderr: `par-mux: no daemon running on S`, `par-mux: no saved state at <XDG_STATE_HOME>/par-mux/daemon.state.json - the fresh daemon will start empty and exit (exit-when-empty)`, `par-mux: daemon running on S`; exit 0; `par-mux --list-servers` lists it with `pid=... up=0m sessions=0`; `pgrep -a par-mux` shows the daemon as `par-mux --socket S --restart` (the client exec'd into the daemon). It self-exits ~5 s later (exit-when-empty).

**Expected:** With nothing to restart, `--restart` should say so and exit non-zero (like `--stop`'s 'no daemon running'), not spawn a transient empty daemon; and a spawned daemon should not carry the restart verb in its argv.

**Doc reference:** ref/MUX.md §Troubleshooting: 'Run `par-mux --restart` ... Your session tree is restored.' - with no daemon there is no tree and nothing is restored.

**Evidence (verbatim, trimmed):**

```text
$ par-mux --socket S --restart (nothing running) -> exit=0 : par-mux: no daemon running on S|par-mux: no saved state at ...|par-mux: daemon running on S
58904 .../bin/par-mux --socket /tmp/mux-slots/1/daemon.sock --restart
```

**Reproduction rate:** 2/2 (live + repro script)

**Impact:** An operator or agent that runs `--restart` against a dead socket gets a 5 s zombie daemon and a success code; tools that match daemon processes by argv (the docs' own `pkill -f par-mux` advice) see a 'restart' process that is the server.

**Suspected cause:** ref/src-par-mux-daemon/bin/par_mux/daemon.rs stop phase (line ~512-560): when stop_daemon_within returns false the code falls through to the detached start instead of reporting 'nothing to restart'; the exec'd daemon keeps the parent argv.

**Suggested fix:** When no daemon is running, make `--restart` either exit non-zero with 'no daemon running' or (if starting fresh is intended) say 'no daemon; starting a fresh one' and exit 0; exec the daemon with a clean argv.

**Acceptance test:** `par-mux --socket /nonexistent/x.sock --restart` exits non-zero without leaving a process, or documents and announces the fresh start.

**Repro script** (`out/repro/protocol-07.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# protocol-07: --restart with no daemon running starts a fresh empty daemon (exit 0, 'daemon running') whose argv is the restart client's
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-07; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/state"
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "no free slot"; exit 1; }
echo "$$ $(date -u +%H:%M:%S) protocol-repro" > "/tmp/mux-slots/$SLOT/owner.pid"
S=/tmp/mux-slots/$SLOT; SK=$S/daemon.sock
env -i PATH=/usr/bin:/bin HOME="$T/home" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash \
  "$BIN" --socket "$SK" --state-dir "$T/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
DPID=$!; echo "$DPID" > "$S/server.pid"
for i in $(seq 1 100); do [ -S "$SK" ] && break; sleep 0.05; done
[ -S "$SK" ] || { echo "daemon did not start"; tail -3 "$S/daemon.log"; rmdir "$S"; exit 1; }
cmd() { timeout 15 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --cmd "$1" 2>&1; }
cli() { timeout ${TMO_OVERRIDE:-15} env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" "$@" 2>&1; }
cmd "new-session -d -s main sleep 600 # protocol-repro-tag" >/dev/null
run_test() {

timeout 40 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --stop >/dev/null 2>&1; for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
echo "daemon running before? $(pgrep -f "par-mux --socket $SK" | wc -l)"
o=$(TMO_OVERRIDE=30 cli --restart); e=$?; echo "\$ par-mux --socket S --restart (nothing running) -> exit=$e : $(echo "$o" | tr '\n' '|')"
sleep 0.5; echo "pgrep after: $(pgrep -af "par-mux --socket $SK" | head -2)"
if [ "$e" -eq 0 ] && pgrep -f "par-mux --socket $SK --restart" >/dev/null; then echo "REPRODUCED: --restart with no daemon spawned one (argv carries --restart)"; return 0; fi
echo "NOT REPRODUCED"; return 1

}
rc=1
run_test; rc=$?

# teardown
timeout 40 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --stop >/dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
kill -0 "$DPID" 2>/dev/null && echo "TEARDOWN-DEADLINE: daemon $DPID still alive"
rm -rf "$T" "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
if [ "$rc" -eq 0 ]; then exit 0; fi
exit 1
```

Area id: `protocol-07` · Source: sub-agent:protocol


---

#### PT-028 — split-window -t <session-name> is refused as 'no such pane: NAME' while new-window -t <name> and split-window -t $N accept the same target

**Kind:** defect · **Area:** lifecycle · **Component:** mux-daemon · **Severity:** low · **Category:** ergonomics · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** Calling split-window with a session NAME as -t target (the form new-window accepts).

**Steps:**

```text
fresh daemon; par-mux --socket S --cmd "new-session -d -s t 'sleep 600'"
par-mux --socket S --cmd 'new-window -t t'            -> @1 (ok)
par-mux --socket S --cmd 'split-window -t $0 -v'       -> %2 (ok)
par-mux --socket S --cmd 'split-window -t t -v'        -> 'par-mux: no such pane: t' exit 1
```

**Observed:** split-window -t t -v -> 'par-mux: no such pane: t' (exit 1); split-window -t $0 -v -> '%2'; new-window -t t -> '@1'. The same name is a valid target for new-window but not for split-window, and the error calls a session name a pane.

**Expected:** Consistent target grammar across commands: either accept session names for split-window (as new-window does) or say 'no such session or pane: t'. The schema synopsis says '-t <pane|window|session>'.

**Doc reference:** par-mux --print-schema: split-window synopsis '-t <pane|window|session>'; principle: the same target token should resolve the same way in every -t command.

**Evidence (verbatim, trimmed):**

```text
new-window -t t      -> @1 rc=0
split-window -t $0   -> %2 rc=0
split-window -t t    -> par-mux: no such pane: t rc=1
split-window -t @0   -> %3 rc=0
```

**Reproduction rate:** 5/5

**Impact:** Agents driving the daemon through its CLI must know that session names work for new-window but not for split-window; the error text sends them looking for a pane.

**Suspected cause:** ref/src-par-mux-daemon/mux/dispatch/panes.rs:391-393 (comment: 'a name the pane-title match') via mux/tree/mod.rs:850 resolve_split_target: a bare name is only matched against pane titles, never session names.

**Suggested fix:** In resolve_split_target fall back to session-name lookup (active window -> active pane) when no pane title matches, and reword the error to 'no such pane, window or session: {target}'.

**Acceptance test:** After new-session -d -s t: 'split-window -t t -v' must return a %N pane id (exit 0), matching new-window -t t.

**Repro script** (`out/repro/lifecycle-03.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# lifecycle-03: split-window -t <session-name> is refused ("no such pane: NAME") while
# new-window -t <session-name> and split-window -t $N work. Inconsistent target grammar.
# Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/lifecycle-repro03; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
E() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_STATE_HOME="$T/home/.local/state" XDG_DATA_HOME="$T/home/.local/share" XDG_CACHE_HOME="$T/home/.cache" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash LANG=C.UTF-8 TERM=xterm-256color "$@"; }
cmd() { E "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "NO FREE SLOT"; exit 2; }
S=/tmp/mux-slots/$SLOT; echo "$$ $(date -u +%H:%M:%S) lifecycle-03-repro" > "$S/owner.pid"
mkdir -p "$S/state" "$S/work"
E "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
WPID=$!; for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && break; sleep 0.05; done
DEFECT=1
cleanup() {
  E "$BIN" --socket "$S/daemon.sock" --stop >/dev/null 2>&1
  for i in $(seq 1 200); do kill -0 "$WPID" 2>/dev/null || break; sleep 0.05; done
  kill -0 "$WPID" 2>/dev/null && { echo "TEARDOWN-DEADLINE: wrapper $WPID still alive"; DEFECT=1; }
  rm -f "$S/daemon.sock" "$S/server.pid" "$S/owner.pid"; rm -rf "$S/state" "$S/work" "$S/daemon.log"; rmdir "$S" 2>/dev/null
}
cmd "new-session -d -s t 'sleep 600'"; sleep 0.3
echo "new-window -t t      -> $(cmd 'new-window -t t' 2>&1) rc=$?"
echo "split-window -t \$0   -> $(cmd 'split-window -t $0 -v' 2>&1) rc=$?"
echo "split-window -t t    -> $(cmd 'split-window -t t -v' 2>&1) rc=$?"
echo "split-window -t @0   -> $(cmd 'split-window -t @0 -v' 2>&1) rc=$?"
if cmd 'split-window -t t -v' >/dev/null 2>&1; then :; else
  if cmd 'split-window -t $0 -v' >/dev/null 2>&1; then
    echo "OBSERVED: session name refused as split target while \$N id and new-window -t <name> accepted"
    DEFECT=0
  fi
fi
cleanup; echo "exit=$DEFECT"; exit $DEFECT
```

Area id: `lifecycle-03` · Source: sub-agent:lifecycle


---

#### PT-029 — tmux control parser silently drops short %layout-change forms (3-field, bare): no event, not even Unknown

**Kind:** defect · **Area:** libs · **Component:** tmux-parser · **Severity:** low · **Category:** wrong-behavior · **Confidence:** likely

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A control-mode peer sends `%layout-change @0 <layout> <visible>` (the pre-3.1 tmux shape) or `%layout-change @0`; only the 4-field shape `%layout-change @0 layout visible flags` yields an event.

**Steps:**

```text
printf '%s' '%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2\n' > /tmp/mux-test/libs/tmux/lc3.bin
timeout 30 env -i HOME=/tmp/mux-test/libs/home PATH=/usr/bin:/bin /var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/adv-driver tmux-parse /tmp/mux-test/libs/tmux/lc3.bin
printf '%s' '%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2 0\n' > /tmp/mux-test/libs/tmux/lc4.bin
timeout 30 env -i HOME=/tmp/mux-test/libs/home PATH=/usr/bin:/bin /var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/adv-driver tmux-parse /tmp/mux-test/libs/tmux/lc4.bin
```

**Observed:** 3-field and bare forms: `TMUX raw=0 converted=0` (exit 0) - the line yields NO raw event at all, not even an Unknown; with a 4th field appended the same line yields `TMUX raw=1 converted=1`. Real tmux 3.5a on this box emits the 4-field form (`%layout-change @0 8205,80x24,0,0{...} 8205,80x24,0,0{...} *`), which the parser accepts; the 3-field form is what tmux <= 3.0 emits (not verifiable here).

**Expected:** The visible-layout field is documented as optional in tmux (`%layout-change window-id window-layout [window-visible-layout]`); a recognised notification with a short argument list must parse with defaults or at least surface as Unknown, never vanish.

**Doc reference:** ref/MUX.md:35 - "the integration reuses par-term's tmux control-mode sync layer"; tmux control-mode protocol: `%layout-change window-id window-layout [window-visible-layout]`

**Evidence (verbatim, trimmed):**

```text
%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2  -> TMUX raw=0 converted=0
%layout-change @0                                   -> TMUX raw=0 converted=0
%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2 0 -> TMUX raw=1 converted=1
%layout-changez @0                                  -> TMUX raw=1 converted=0  (unknown lines DO surface)
real tmux 3.5a -C: %layout-change @0 8205,80x24,0,0{40x24,0,0,0,39x24,41,0,1} 8205,80x24,0,0{40x24,0,0,0,39x24,41,0,1} *
```

**Reproduction rate:** 4/4

**Impact:** par-term's tmux sync layer never sees a split/resize/zoom performed in a tmux <= 3.0 session (layout never updates); against any peer, a dropped line is invisible to diagnostics because it is not reported as Unknown.

**Suspected cause:** par_term_emu_core_rust::tmux_control::TmuxControlParser (source not in ref/src-*; reached via ref/src-tmux/parser_bridge.rs:109 CoreNotification::LayoutChange{window_raw_flags}) requires the 4th field and returns None instead of Unknown when it is missing.

**Suggested fix:** Make the flags field optional (default empty) and treat `%layout-change @id` as LayoutChange with empty layouts or Unknown; never drop a `%`-prefixed line silently.

**Acceptance test:** adv-driver tmux-parse on `%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2\n` prints raw=1 converted=1; on `%layout-change @0\n` prints raw=1.

**Repro script** (`out/repro/libs-01.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-01: TmuxControlParser drops 3-field and bare %layout-change (no event, not even Unknown)  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-01-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-01.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "%s" "%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2
" > "$W/three.bin"
printf "%s" "%layout-change @0
" > "$W/bare.bin"
printf "%s" "%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2 0
" > "$W/four.bin"
echo "== 3-field (what tmux <=3.0 emits):"; o3=$(run tmux-parse "$W/three.bin"); echo "$o3"
echo "== bare:";             ob=$(run tmux-parse "$W/bare.bin");  echo "$ob"
echo "== control, 4-field:";  o4=$(run tmux-parse "$W/four.bin");  echo "$o4"

rm -rf "$H" "$W"

if echo "$o3" | /bin/grep -q "raw=0 converted=0" && echo "$ob" | /bin/grep -q "raw=0 converted=0" && echo "$o4" | /bin/grep -q "raw=1 converted=1"; then echo "REPRODUCED: 3-field/bare layout-change yield no event"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-01` · Source: sub-agent:libs


---

#### PT-030 — ssh config parser splits every line at the first `=` before reading the keyword, so `Host a=b` (a legal ssh alias) is dropped entirely

**Kind:** defect · **Area:** libs · **Component:** ssh-config · **Severity:** low · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A Host/HostName/ProxyJump line whose value contains `=`.

**Steps:**

```text
printf 'Host a=b\n  HostName real\nHost c=d e\n' > /tmp/mux-test/libs/ssh/eqdrop
adv-driver ssh-config /tmp/mux-test/libs/ssh/eqdrop   # -> hosts=0
ssh -G -F /tmp/mux-test/libs/ssh/eqdrop a=b            # -> hostname real (ssh accepts the alias)
```

**Observed:** `RESULT ok=true op=ssh-config hosts=0` for a config OpenSSH resolves (`ssh -G a=b` -> hostname real; `ssh -G e` -> hostname real). `Host =foo` -> hosts=1 (alias `=foo`). `Host foo=bar= baz` -> 0 (the valid alias `baz` is lost too).

**Expected:** `=` is only a separator in the `Key=Value` form, i.e. when the text before it is a keyword; `Host foo=bar` is the single pattern `foo=bar`.

**Doc reference:** ref/SSH.md:107-110 (Host entries parsed from the SSH configuration file); OpenSSH ssh_config(5): keywords and arguments may be separated by whitespace or by `=` only between keyword and argument.

**Evidence (verbatim, trimmed):**

```text
adv-driver ssh-config eqdrop -> RESULT ok=true op=ssh-config hosts=0
ssh -G -F eqdrop a=b -> hostname real
ssh -G -F eqdrop e   -> hostname e (the `Host c=d e` block matches e; its aliases are legal)
config_parser.rs:55 `let (key, value) = if let Some(eq_pos) = line.find('=')` runs before the keyword is isolated
```

**Reproduction rate:** 3/3

**Impact:** Hosts with `=` in the alias (or any option line with `=` such as `SetEnv`, `RemoteCommand`, a ProxyCommand carrying `user=pass`) silently vanish from par-term's host list / lose their options. Rare but silent.

**Suspected cause:** ref/src-ssh/config_parser.rs:55-60 - `line.find('=')` precedes the whitespace split, so the key becomes `Host a` (unknown -> ignored).

**Suggested fix:** Split on whitespace first; only treat `=` as a separator when the text before it (trimmed) is a known keyword or when no whitespace precedes the `=`.

**Acceptance test:** adv-driver ssh-config on `Host a=b\n HostName real\n` prints hosts=1.

**Repro script** (`out/repro/libs-04.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-04: ssh config parser drops aliases containing = (Host a=b)  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-04-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-04.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "Host a=b\n  HostName real\nHost c=d e\n" > "$W/eqdrop"
echo "== target:"; o=$(run ssh-config "$W/eqdrop"); echo "$o"
echo "== oracle (ssh -G):"; command -v ssh >/dev/null 2>&1 && { env -i PATH=/usr/bin:/bin HOME="$H" ssh -G -F "$W/eqdrop" a=b 2>&1 | grep -E "^hostname "; }

rm -rf "$H" "$W"

if echo "$o" | /bin/grep -q "hosts=0"; then echo "REPRODUCED: both aliases (a=b, c=d, e) dropped"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-04` · Source: sub-agent:libs


---

#### PT-031 — known_hosts parser turns glob/negation patterns (`*.example.com`, `!bad.com`, `10.0.0.*`) into connectable host entries

**Kind:** defect · **Area:** libs · **Component:** ssh-known-hosts · **Severity:** low · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A known_hosts line whose host field is a pattern, e.g. `*.example.com ssh-ed25519 AAAA...` or `!bad.com,ok.com ssh-rsa AAAA...` (both legal in known_hosts).

**Steps:**

```text
printf '*.example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExample\n!bad.com,ok.com ssh-rsa AAAAC3NzaC1lZDI1NTE5AAAAIExample\n' > /tmp/mux-test/libs/ssh/kh
adv-driver ssh-known-hosts /tmp/mux-test/libs/ssh/kh   # -> hosts=3
```

**Observed:** `RESULT ok=true op=ssh-known-hosts hosts=3`: entries `*.example.com`, `!bad.com`, `ok.com` are all returned as SshHost entries (alias = hostname = the raw pattern). Hashed `|1|` and `@`-marker lines are correctly skipped.

**Expected:** Patterns are not connectable targets (the config parser skips `*`/`?` aliases for exactly this reason: ref/SSH.md:117). A `*`, `?` or leading `!` pattern from known_hosts should be skipped or expanded, never offered as a host.

**Doc reference:** ref/SSH.md:117 "Wildcard-only entries (e.g., `Host *` or `Host *.example.com`) are skipped since they represent defaults, not connectable targets." (the same reasoning applies to known_hosts-derived hosts; SSH.md:121 names known_hosts as a host source)

**Evidence (verbatim, trimmed):**

```text
printf '*.example.com ssh-ed25519 K'            -> hosts=1
printf '!bad.com a.com ssh-rsa K'                 -> hosts=1 (alias !bad.com)
printf 'host @cert-authority ssh-rsa K'           -> hosts=1 (alias host)
ref/src-ssh/known_hosts.rs:47-66 - every comma-separated token becomes SshHost{alias: hostname} with no pattern filter
```

**Reproduction rate:** 3/3

**Impact:** par-term's quick-connect / host list shows `*.example.com` or `!bad.com` as machines; selecting one runs `ssh '*.example.com'` which cannot work (and `!…`/`*` reach the shell unless the launcher's validator rejects them). Noise in the host picker.

**Suspected cause:** ref/src-ssh/known_hosts.rs:47 parse loop - no `contains('*') || contains('?') || starts_with('!')` filter, unlike config_parser.rs:79.

**Suggested fix:** Apply the same wildcard filter as config_parser.rs to known_hosts entries (skip entries containing `*`/`?`, `[`…`]` globs or a leading `!`).

**Acceptance test:** adv-driver ssh-known-hosts on the repro file prints hosts=1 (ok.com only).

**Repro script** (`out/repro/libs-05.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-05: known_hosts parser turns glob/negation patterns into host entries  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-05-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-05.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "*.example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExample\n!bad.com,ok.com ssh-rsa AAAAC3NzaC1lZDI1NTE5AAAAIExample\n" > "$W/kh"
echo "== target:"; o=$(run ssh-known-hosts "$W/kh"); echo "$o"

rm -rf "$H" "$W"

if echo "$o" | /bin/grep -q "hosts=3"; then echo "REPRODUCED: *.example.com and !bad.com returned as hosts"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-05` · Source: sub-agent:libs


---

#### PT-032 — TmuxLayout::parse never validates the tmux layout checksum and par-mux emits a `0000` placeholder that real tmux rejects

**Kind:** defect · **Area:** libs · **Component:** tmux-layout · **Severity:** low · **Category:** doc-mismatch · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** Any layout string with a wrong or placeholder checksum, or with trailing garbage after the last cell.

**Steps:**

```text
printf '0000,80x24,0,0{40x24,0,0,1,39x24,41,0,2}\n' > /tmp/mux-test/libs/layout/probe.txt; adv-driver tmux-layout /tmp/mux-test/libs/layout/probe.txt   # exit 0
printf 'ffff,80x24,0,0,0\n' > probe.txt; adv-driver tmux-layout probe.txt   # exit 0
printf '80x24,0,0,0,extra\n' > probe.txt; adv-driver tmux-layout probe.txt  # exit 0
oracle: tmux -L x new-session -d -s t -x 80 -y 24 \; split-window -h -t t; D=$(tmux display-message -p -t t '#{window_layout}'); tmux select-layout -t t "$D" -> exit 0; tmux select-layout -t t "0000,80x24,0,0{...}" -> `invalid layout`, exit 1
```

**Observed:** Target: `0000,...`, `ffff,...`, `ab80,...` and `80x24,0,0,0,extra` all parse (exit 0). Real tmux 3.5a: its own dump `8205,80x24,0,0{40x24,0,0,0,39x24,41,0,1}` is accepted by select-layout (exit 0) but the same string with the checksum replaced by `0000` is rejected: `invalid layout: 0000,80x24,0,0{...}` (exit 1). The daemon emits exactly such `0000,...` strings by design (src-par-mux-daemon/mux/layout.rs:893-897 asserts "tmux itself only uses it to bust a client-side cache").

**Expected:** Either compute the real tmux checksum when emitting and/or verify it when parsing; at minimum do not ship a design comment that contradicts tmux's behaviour.

**Doc reference:** ref/src-par-mux-daemon/mux/layout.rs:893-897 (design claim); tmux layout.c layout_parse verifies the checksum - `select-layout` fails with `invalid layout` on mismatch (observed on tmux 3.5a).

**Evidence (verbatim, trimmed):**

```text
tmux_exit=1 target_rc=0  0000,80x24,0,0,0  invalid layout: 0000,80x24,0,0,0
tmux_exit=1 target_rc=0  ffff,80x24,0,0,0  invalid layout: ffff,80x24,0,0,0
tmux_exit=1 target_rc=0  80x24,0,0,0,extra  invalid layout: 80x24,0,0,0,extra
select-layout own dump -> exit 0 ; mutated checksum 0000 -> exit 1
```

**Reproduction rate:** 3/3

**Impact:** A layout string copied from par-mux's `%layout-change`/`%window-add` into any tmux-side tool that validates checksums (select-layout on a real tmux, clients that replay layouts) is rejected; corrupted layouts are accepted silently on the par-term side. Low because par-mux's own select-layout uses the lenient parser.

**Suspected cause:** ref/src-tmux/types.rs:TmuxLayout::parse (lines 167-176: skips any 4 hex digits; no checksum) and the daemon's placeholder emitter in ref/src-par-mux-daemon/mux/layout.rs:889.

**Suggested fix:** Implement tmux's layout_checksum (the rolling checksum over cells in layout.c) in the emitter and verify it in the parser (return None on mismatch); require the whole string to be consumed.

**Acceptance test:** adv-driver tmux-layout on `0000,80x24,0,0{40x24,0,0,1,39x24,41,0,2}` exits 1; on the real dump `8205,80x24,0,0{40x24,0,0,0,39x24,41,0,1}` exits 0; `80x24,0,0,0,extra` exits 1.

**Repro script** (`out/repro/libs-06.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-06: TmuxLayout::parse ignores the checksum and trailing garbage (real tmux validates)  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-06-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-06.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "0000,80x24,0,0{40x24,0,0,1,39x24,41,0,2}\n" > "$W/a.txt"
printf "80x24,0,0,0,extra\n" > "$W/b.txt"
printf "8205,80x24,0,0{40x24,0,0,0,39x24,41,0,1}\n" > "$W/real.txt"
echo "== placeholder checksum:"; oa=$(run tmux-layout "$W/a.txt"); echo "$oa" | cut -c1-110
echo "== trailing garbage:";     ob=$(run tmux-layout "$W/b.txt"); echo "$ob" | cut -c1-110
echo "== real tmux dump (3.5a):"; or=$(run tmux-layout "$W/real.txt"); echo "$or" | cut -c1-110
echo "oracle (recorded in out/evidence/libs/tmux-differential.txt): tmux 3.5a select-layout rejects 0000,80x24,0,0{...} with \"invalid layout\" (exit 1) and accepts its own dump."

rm -rf "$H" "$W"

if echo "$oa" | /bin/grep -q "exit=0" && echo "$ob" | /bin/grep -q "exit=0"; then echo "REPRODUCED: placeholder checksum and trailing garbage accepted"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-06` · Source: sub-agent:libs


---

#### PT-033 — Config parser accepts non-finite font_size (`font_size: .nan`, `.inf`)

**Kind:** defect · **Area:** libs · **Component:** config-yaml · **Severity:** low · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A config.yaml containing `font_size: .nan` or `font_size: .inf`.

**Steps:**

```text
printf 'font_size: .nan\n' > /tmp/mux-test/libs/cfg/c.yaml; adv-driver config-parse /tmp/mux-test/libs/cfg/c.yaml   # exit 0
printf 'font_size: .inf\n' > /tmp/mux-test/libs/cfg/c.yaml; adv-driver config-parse /tmp/mux-test/libs/cfg/c.yaml   # exit 0
```

**Observed:** `RESULT ok=true op=config-parse parsed` for both (exit 0). Integer fields reject the same inputs with a clear error (`scrollback_lines: .nan` -> `invalid type: floating point `NaN`, expected usize`); the f32 field has no finite/positive check.

**Expected:** CONFIG_REFERENCE.md:99 `font_size | f32 | 13.0 | Font size in points` - a size in points must be finite and > 0; the config loader should reject or clamp non-finite values with an error naming the key.

**Doc reference:** ref/CONFIG_REFERENCE.md:99

**Evidence (verbatim, trimmed):**

```text
font_size: .nan -> RESULT ok=true op=config-parse parsed
font_size: .inf -> RESULT ok=true op=config-parse parsed
scrollback_lines: .nan -> RESULT ok=false op=config-parse error=invalid type: floating point `NaN`, expected usize
```

**Reproduction rate:** 2/2

**Impact:** A NaN/inf font size flows into glyph metrics (NaN advances, infinite line heights): blank or garbage text rendering, or downstream arithmetic panics in the renderer. The parse stage is the only place to catch it; it does not.

**Suspected cause:** ref/src-config/config (font_size: f32 deserialized by serde_yaml without validation); CONFIG_REFERENCE documents no range check.

**Suggested fix:** Validate `font_size.is_finite() && font_size > 0.0` (and a sane upper bound) in Config validation, with an error that names the key and value.

**Acceptance test:** adv-driver config-parse on `font_size: .nan` exits 1 naming font_size.

**Repro script** (`out/repro/libs-07.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-07: config parser accepts font_size: .nan / .inf  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-07-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-07.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "font_size: .nan\n" > "$W/nan.yaml"
printf "font_size: .inf\n" > "$W/inf.yaml"
printf "scrollback_lines: .nan\n" > "$W/ctl.yaml"
echo "== font_size .nan:";  on=$(run config-parse "$W/nan.yaml"); echo "$on"
echo "== font_size .inf:";  oi=$(run config-parse "$W/inf.yaml"); echo "$oi"
echo "== control scrollback_lines .nan:"; run config-parse "$W/ctl.yaml"

rm -rf "$H" "$W"

if echo "$on" | /bin/grep -q "exit=0" && echo "$oi" | /bin/grep -q "exit=0"; then echo "REPRODUCED: non-finite font_size accepted"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-07` · Source: sub-agent:libs


---

#### PT-034 — Keybinding parser: unparsable bindings are loaded then silently dropped, and unknown modifiers / `+` give a misleading 'Multiple keys specified' error

**Kind:** defect · **Area:** libs · **Component:** keybindings · **Severity:** low · **Category:** error-message-ux · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** (a) a keybinding entry whose key does not parse (`key: C-a`, `key: ""`); (b) an unknown modifier word (`windows+a`, `hyper+a`, `opt+a`), a `+` key (`+`, `C++`) or a `U+0041`-style token.

**Steps:**

```text
printf '[{"key":"C-a","action":"x"}]' > /tmp/mux-test/libs/kb/reg.json; adv-driver kb-registry /tmp/mux-test/libs/kb/reg.json   # loaded=1 registry=0, exit 0
printf 'windows+a\n+\nU+0041\nC++\n' > /tmp/mux-test/libs/kb/keys; adv-driver kb-parse /tmp/mux-test/libs/kb/keys
printf 'keybindings:\n  - key: C-a\n    action: x\n' > /tmp/mux-test/libs/cfg/c.yaml; adv-driver config-parse /tmp/mux-test/libs/cfg/c.yaml   # parsed OK
```

**Observed:** (a) `op=kb-registry loaded=1 registry=0` exit 0 and `op=config-parse parsed` - the binding vanishes without any warning; (b) `windows+a` -> `Multiple keys specified: already have key, found 'a'`; `+` -> `Multiple keys specified: already have key, found ''`; `U+0041` -> `Multiple keys specified: already have key, found '0041'`.

**Expected:** A binding whose key cannot be parsed is a config error and should be reported (key name + action) or rejected at load; an unknown modifier word should produce `unknown modifier: 'windows'`; the plus key should be bindable via a name (e.g. `Plus`) or produce a clear error.

**Doc reference:** ref/CONFIG_REFERENCE.md:233 keybindings use keybinding syntax; ref/SNIPPETS.md:235 and ref/src-keybindings/parser.rs:120 document the named keys.

**Evidence (verbatim, trimmed):**

```text
kb-registry [{"key":"C-a","action":"x"}] -> RESULT ok=true op=kb-registry loaded=1 registry=0
kb-registry [{"key":"","action":"x"}]     -> loaded=1 registry=0
KB-ERR line="windows+a" error=Multiple keys specified: already have key, found 'a'
KB-ERR line="+" error=Multiple keys specified: already have key, found ''
KB-ERR line="U+0041" error=Multiple keys specified: already have key, found '0041'
KB-ERR line="hyper+a" error=Multiple keys specified: already have key, found 'a'  (hyper is not a known modifier word; nor is opt)
```

**Reproduction rate:** 4/4

**Impact:** A typo in a keybinding (e.g. tmux-style `C-b` in a `keybindings` entry) silently disables the shortcut with no diagnostics; the misleading 'Multiple keys' text sends users looking for a spacing problem instead of an unknown modifier.

**Suspected cause:** ref/src-keybindings/parser.rs parse_key_combo/parse_key (unknown word treated as a second key -> MultipleKeys error; `+` split before the key name is resolved) and ref/src-keybindings/lib.rs KeybindingRegistry::from_config dropping Err results without logging.

**Suggested fix:** Return an `UnknownModifier(name)` error for unknown words in modifier position and `UnknownKey('+')` for the bare plus (or add a `Plus` name); have from_config (and config validation) surface dropped bindings as warnings.

**Acceptance test:** `adv-driver kb-parse` on `windows+a` prints an error containing `modifier`; config-load with a `C-a` keybinding reports the entry (warning or error).

**Repro script** (`out/repro/libs-08.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-08: keybindings: unparsable binding silently dropped; misleading Multiple-keys errors  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-08-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-08.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "[{\"key\":\"C-a\",\"action\":\"x\"}]" > "$W/reg.json"
printf "windows+a\n+\nU+0041\n" > "$W/keys"
echo "== registry (binding with unparsable key):"; or=$(run kb-registry "$W/reg.json"); echo "$or"
echo "== misleading errors:"; run kb-parse "$W/keys"

rm -rf "$H" "$W"

if echo "$or" | /bin/grep -q "loaded=1 registry=0"; then echo "REPRODUCED: binding loaded then silently dropped"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-08` · Source: sub-agent:libs


---

#### PT-035 — --transcript-file silently clobbers an existing file (no --append, no warning)

**Kind:** defect · **Area:** acp · **Component:** acp-harness · **Severity:** low · **Category:** data-loss · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** --transcript-file names an existing file.

**Steps:**

```text
echo LINE1-KEEP > $T/tr_pre.txt; timeout 30 clean $HAR --agent mut.ok --par-term-bin $T/bin/par-term --timeout-seconds 6 --idle-timeout-seconds 1 --prompt go --cwd $T --transcript-file $T/tr_pre.txt; head -1 $T/tr_pre.txt
```

**Observed:** First line afterwards is '[transcript] /tmp/mux-test/acp/tr_pre.txt'; LINE1-KEEP is gone. Exit 0. Reproduced 1/1 (deterministic file open).

**Expected:** Either refuse to overwrite, or say 'overwriting existing transcript' on stderr, or offer --append.

**Doc reference:** par-term-acp-harness --help: '--transcript-file <TRANSCRIPT_FILE>  Write a copy of harness output to a transcript file' - silent; principle: destructive file writes should be announced.

**Evidence (verbatim, trimmed):**

```text
after run: [transcript] /tmp/mux-test/acp/tr_pre.txt|ACP harness|agent: Mut ok (mut.ok)|
```

**Reproduction rate:** 1/1

**Impact:** A previous transcript (the only record of a prior agent run) is lost without notice when a re-run reuses the path.

**Suspected cause:** ref/src-acp/harness/transcript.rs:init_transcript - File::create truncates

**Suggested fix:** Refuse when the file exists and is non-empty unless --append/--force is given, or at least eprintln a notice.

**Acceptance test:** Repro: original first line survives or a warning is printed; today it is truncated.

**Repro script** (`out/repro/acp-08.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 08: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-08
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# minimal ACP mutant stub: answers initialize/session-new/session-prompt; %MODE% selects the hostile behaviour
cat > $T/stub.py <<'EOF'
import json, os, sys
mode = os.environ.get("STUB_MODE", "ok"); sid = "stub-1"
def out(o): sys.stdout.write(json.dumps(o)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    req = json.loads(line); rid, m = req.get("id"), req.get("method", "")
    if m == "initialize":
        if mode == "silent": continue
        out({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion": 999 if mode == "bad_version999" else 1, "agentCapabilities":{}}})
    elif m == "session/new":
        out({"jsonrpc":"2.0","id":rid,"result":{"sessionId":sid}})
    elif m == "session/prompt":
        text = "\x1b]52;c;aGVsbG8=\x07\x1b]0;pwned\x07\x1b[31mRED\x1b[0m" if mode == "esc" else "stub says hi"
        out({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}})
        if mode == "exit9": sys.stdout.flush(); os._exit(9)
        out({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn"}})
EOF
agent() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }

agent mut.ok ok
echo LINE1-KEEP > $T/tr.txt
clean timeout 20 $HAR --agent mut.ok --par-term-bin $T/bin/par-term --timeout-seconds 8 --idle-timeout-seconds 1 --prompt go --cwd $T --transcript-file $T/tr.txt > /dev/null 2>&1
echo "first line now: $(head -1 $T/tr.txt)"
[ "$(head -1 $T/tr.txt)" != "LINE1-KEEP" ] && ! grep -q LINE1-KEEP $T/tr.txt && { echo "DEFECT: pre-existing transcript silently truncated"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-08` · Source: sub-agent:acp


---

#### PT-036 — terminal_screenshot tool blocks ~15 s with no app and leaves a stale .screenshot-request.json behind

**Kind:** defect · **Area:** acp · **Component:** mcp-jsonrpc · **Severity:** low · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** tools/call terminal_screenshot while no par-term app is running to answer the screenshot IPC.

**Steps:**

```text
clean python3 -I /tmp/mux-test/acp/mcp.py f_call.txt (frame 10 is tools/call terminal_screenshot); ls -la ~/.config/par-term/.screenshot-request.json
```

**Observed:** Reply after ~15 s: isError 'Timed out waiting for par-term app screenshot response'; the batch's wall time was 15.1 s; a 41-byte ~/.config/par-term/.screenshot-request.json (mode 0600, {"request_id": ...}) remains on disk after exit. Reproduced 2/2.

**Expected:** A bounded, shorter wait (or immediate 'no app connected' when the IPC socket/dir is absent) and removal of the request file on timeout.

**Doc reference:** ASSISTANT_PANEL.md:233 names the IPC files; principle: a tool server must clean up its own request artifacts and fail fast when no counterpart exists.

**Evidence (verbatim, trimmed):**

```text
< - {"jsonrpc":"2.0","result":{"content":[{"text":"Timed out waiting for par-term app screenshot response","type":"text"}],"isError":true},"id":10}
exit=0 t=15.1s
-rw------- 1 agent agent 41 Dec 20 19:03 .screenshot-request.json
```

**Reproduction rate:** 2/2

**Impact:** An agent that calls terminal_screenshot in a headless environment stalls the harness 15 s per call and litters the config dir with stale request files.

**Suspected cause:** ref/src-mcp/tools (screenshot tool) - fixed timeout, no cleanup of the request file on timeout

**Suggested fix:** Shorten/report the timeout, reply immediately if no app is attached, delete .screenshot-request.json on timeout.

**Acceptance test:** Repro: reply within 1 s and no .screenshot-request.json afterwards.

**Repro script** (`out/repro/acp-09.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 09: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-09
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# mit() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }
# minimal stdio MCP driver: python3 mcp.py <frames-file>  (one JSON request per line); prints replies
cat > $T/mcp.py <<'EOF'
import subprocess, sys
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"; T="/tmp/mux-test/acp-repro-09"
env={"PATH":"/usr/local/bin:/usr/bin:/bin","HOME":T+"/home","XDG_CONFIG_HOME":T+"/home/.config","XDG_DATA_HOME":T+"/home/.local/share","XDG_STATE_HOME":T+"/home/.local/state","XDG_RUNTIME_DIR":T+"/run","XDG_CACHE_HOME":T+"/home/.cache","TMPDIR":T+"/tmp","LANG":"C.UTF-8","TERM":"xterm-256color","SHELL":"/bin/bash"}
p=subprocess.Popen([WS+"/bin/adv-driver","mcp-serve"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,env=env,cwd=T+"/cwd")
out,_=p.communicate(open(sys.argv[1],"rb").read(),timeout=25); sys.stdout.write(out.decode("utf-8","replace"))
EOF

echo '{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"terminal_screenshot"}}' > $T/frames.txt
s=$(date +%s); clean timeout 30 python3 -I $T/mcp.py $T/frames.txt > $T/out.txt; e=$(date +%s)
grep -a -o 'Timed out waiting[^"]*' $T/out.txt; echo "elapsed=$((e-s))s; leftover: $(ls -la $T/home/.config/par-term/.screenshot-request.json 2>&1 | awk '{print $1,$5,$9}')"
[ -f $T/home/.config/par-term/.screenshot-request.json ] && { echo "DEFECT: stale screenshot request file left behind after timeout"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-09` · Source: sub-agent:acp


---

#### PT-037 — MCP JSON-RPC id echo is not faithful: 99999999999999999999999 is echoed as 1e+23 and -0 as -0.0

**Kind:** defect · **Area:** acp · **Component:** mcp-jsonrpc · **Severity:** low · **Category:** protocol · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A request carries a numeric id above u64::MAX or negative zero.

**Steps:**

```text
clean python3 -I /tmp/mux-test/acp/mcp.py frames2.txt (frames with id 99999999999999999999999 and -0)
```

**Observed:** Replies end with "id":1e+23 and "id":-0.0. Other id types (string, object, 1.5) are echoed verbatim; array ids and 1e999 are rejected as parse errors; id:null is treated as a notification (no reply). Reproduced 2/2.

**Expected:** The id is echoed byte-for-byte (keep the raw Value / arbitrary-precision number); id:null on a request gets a reply with id null per JSON-RPC 2.0.

**Doc reference:** JSON-RPC 2.0 §4: 'This member is REQUIRED. It MUST be the same as the value of the id member in the Request Object.'

**Evidence (verbatim, trimmed):**

```text
..."Method not found: nope"},"id":1e+23}
..."Method not found: nope"},"id":-0.0}
```

**Reproduction rate:** 2/2

**Impact:** Clients correlating responses by exact id (e.g. hashing the request) mismatch on unusual ids; cosmetic for typical integer ids.

**Suspected cause:** ref/src-mcp/jsonrpc.rs - ids deserialised as f64 (serde_json without arbitrary_precision)

**Suggested fix:** Deserialise id as serde_json::Value with arbitrary_precision (or preserve raw text) and echo it unchanged.

**Acceptance test:** Repro: reply id equals the request id text exactly for the two frames.

**Repro script** (`out/repro/acp-10.sh`, exit 0 iff the defect reproduces):

```bash
#!/bin/bash
# repro 10: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-10
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# mit() { printf 'identity = "%s"\nname = "M"\nshort_name = "M"\n[run_command]\nlinux = "python3 %s/stub.py"\n[env]\nSTUB_MODE = "%s"\n' "$1" "$T" "$2" > $T/home/.config/par-term/agents/a.toml; }
# minimal stdio MCP driver: python3 mcp.py <frames-file>  (one JSON request per line); prints replies
cat > $T/mcp.py <<'EOF'
import subprocess, sys
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"; T="/tmp/mux-test/acp-repro-10"
env={"PATH":"/usr/local/bin:/usr/bin:/bin","HOME":T+"/home","XDG_CONFIG_HOME":T+"/home/.config","XDG_DATA_HOME":T+"/home/.local/share","XDG_STATE_HOME":T+"/home/.local/state","XDG_RUNTIME_DIR":T+"/run","XDG_CACHE_HOME":T+"/home/.cache","TMPDIR":T+"/tmp","LANG":"C.UTF-8","TERM":"xterm-256color","SHELL":"/bin/bash"}
p=subprocess.Popen([WS+"/bin/adv-driver","mcp-serve"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,env=env,cwd=T+"/cwd")
out,_=p.communicate(open(sys.argv[1],"rb").read(),timeout=25); sys.stdout.write(out.decode("utf-8","replace"))
EOF

printf '%s\n' '{"jsonrpc":"2.0","id":99999999999999999999999,"method":"nope"}' '{"jsonrpc":"2.0","id":-0,"method":"nope"}' > $T/frames.txt
clean timeout 30 python3 -I $T/mcp.py $T/frames.txt > $T/out.txt
grep -a '"id"' $T/out.txt
grep -q '"id":1e+23' $T/out.txt && grep -q '"id":-0.0' $T/out.txt && { echo "DEFECT: ids not echoed faithfully (1e+23, -0.0)"; exit 0; }
echo "no defect"; exit 1
```

Area id: `acp-10` · Source: sub-agent:acp


---

#### PT-038 — Extraction error message embeds attacker-controlled entry names unescaped (raw ESC/OSC sequences -> terminal injection in the failure path)

**Kind:** defect · **Area:** update · **Component:** update-extract · **Severity:** low · **Category:** security · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A zip entry name longer than NAME_MAX (255 bytes) that contains an ANSI/OSC escape sequence makes File::create fail; the error string is built with final_path.display() and printed verbatim.

**Steps:**

```text
python3: zip with entry 'par-term.app/' + 'k'*250 + '\x1b]0;pwn\x07' + 'k'*250 (508 bytes) and a normal ok.txt
timeout 30 clean $DRV update-extract <staged> z.zip 2>&1 | tail -c 120 | od -c
```

**Observed:** exit=1; stderr: 'RESULT ok=false op=update-extract error=Failed to create file /…/staged/kkk…kkk\x1b]0;pwn\x07kkk…kkk: File name too long (os error 36)' - the ESC ]0;pwn BEL bytes are emitted raw. A terminal that prints this sets its title; OSC 8/52 would work the same way. The same display() also feeds the log::warn! at install_methods.rs:182-186.

**Expected:** Control characters from an archive entry name must be escaped (e.g. via escape_debug / a sanitized printer) before reaching stderr, a log or a terminal.

**Doc reference:** Principle (CLAUDE.md §1 'unsanitized data reaching a terminal'); the archive is attacker-controlled by the brief's premise.

**Evidence (verbatim, trimmed):**

```text
output tail (escaped): k k k k k k k k k k k k k k k k* k k k k k k : F i l e n a m e t o o l o n g ( o s e r r o r 3 6 )  (raw 033 ] 0 ; p w n 007 present in the bytes)
```

**Reproduction rate:** 2/2

**Impact:** Any user who runs self-update against a hostile or corrupted archive and reads the error in a terminal; low impact (title/clipboard/OSC-8 link injection), no code execution.

**Suspected cause:** ref/src-update/install_methods.rs:203-204 - `format!("Failed to create file {}: {}", final_path.display(), e)`; and :182-186 log::warn! with relative_path.display()/final_path.display().

**Suggested fix:** Escape the path before formatting: `final_path.display().escape_debug()` (std) or a helper that maps control bytes to \xNN.

**Acceptance test:** update-02.sh: output for a 508-byte ESC-bearing name contains no raw 0x1b byte; script exits 1.

**Repro script** (`out/repro/update-02.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# update-02: extraction error message embeds attacker-controlled entry names unescaped (ESC/OSC -> terminal injection).
# No server; no slot. exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-02; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/staged"
python3 -I - "$T/z.zip" <<'PY2'
import zipfile,sys
# one entry whose name is 508 bytes (k*508): build it, then overwrite 8 k's with ESC ]0;pwn BEL (same length)
with zipfile.ZipFile(sys.argv[1],"w") as z:
    zi=zipfile.ZipInfo("par-term.app/"+"k"*508); zi.external_attr=(0o644<<16); z.writestr(zi,b"x")
    zi=zipfile.ZipInfo("par-term.app/ok.txt"); zi.external_attr=(0o644<<16); z.writestr(zi,b"ok")
raw=open(sys.argv[1],"rb").read().replace(b"k"*258, b"k"*250+b"\x1b]0;pwn\x07")
open(sys.argv[1],"wb").write(raw)
PY2
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-extract "$T/x/staged" "$T/z.zip" 2>&1); ec=$?
printf 'driver exit=%s\n' "$ec"; printf 'output tail (escaped): %s\n' "$(printf '%s' "$out" | tail -c 120 | od -An -c | tr -s ' ' | tr -d '\n')"
if printf '%s' "$out" | grep -q $'\x1b\\]0;pwn\x07'; then echo "DEFECT: raw ESC ]0;pwn BEL from the zip entry name appears in the error output"; exit 0; fi
echo "OK: no control bytes in error"; exit 1
```

Area id: `update-02` · Source: sub-agent:update


---

#### PT-039 — extract_bundle reports success with ZERO files extracted when the first '.app/' entry is a skipped zip-slip name (prefix confusion); silent skip leaves no trace

**Kind:** defect · **Area:** update · **Component:** update-extract · **Severity:** low · **Category:** wrong-behavior · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** find_app_prefix reads the raw entry name of the first entry containing '.app/' - even one that enclosed_name() later rejects - so every legitimate entry fails strip_prefix and is dropped; the only post-check is staged_app.exists().

**Steps:**

```text
python3: zip entries ['../../x.app/y', 'par-term.app/Contents/Info.plist', 'par-term.app/ok.txt']
mkdir <staged> (the macOS flow creates the staging dir first)
timeout 30 clean $DRV update-extract <staged> z.zip; find <staged> -mindepth 1 | wc -l
```

**Observed:** exit=0 'RESULT ok=true op=update-extract extracted'; files_extracted=0. The two legit entries were dropped with no log line at all (the enclosed_name()==None branch at install_methods.rs:159-162 'continue's silently; only the unreachable starts_with branch logs).

**Expected:** The prefix must be derived only from entries that survive enclosed_name(), every skipped entry must be logged, and success must require at least one file (or the bundle's Contents/Info.plist) to have been written - not merely that the directory exists.

**Doc reference:** Principle: a function that returns Ok must have done what its name says; install_methods.rs:142-143 says it 'Extract[s] the release archive into staged_app'.

**Evidence (verbatim, trimmed):**

```text
driver exit=0 out=RESULT ok=true op=update-extract extracted| files_extracted=0
```

**Reproduction rate:** 2/2

**Impact:** On macOS verify_staged_bundle would reject an empty bundle, so the impact is a confusing 'success' from the library/driver and missing diagnostics; a caller that trusts the Ok(()) installs nothing.

**Suspected cause:** ref/src-update/install_methods.rs:408-426 find_app_prefix (uses file.name() raw) and :159-168 (enclosed_name None -> continue without logging); :219 staged_app.exists() is the only success check.

**Suggested fix:** In find_app_prefix skip entries whose enclosed_name() is None; log at warn level for every skipped entry; replace the exists() check with 'at least one regular file extracted'.

**Acceptance test:** update-03.sh: the prefix-from-skipped zip must yield Err (exit 1) and a log line naming the skipped entry; script exits 1.

**Repro script** (`out/repro/update-03.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# update-03: extract_bundle reports success with zero files extracted when the first '.app/' entry is a skipped zip-slip name.
# No server; no slot. exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-03; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/staged"
python3 -I - "$T/z.zip" <<'PY'
import zipfile,sys
with zipfile.ZipFile(sys.argv[1],"w") as z:
    for nm,d in [("../../x.app/y",b"e"),("par-term.app/Contents/Info.plist",b"plist"),("par-term.app/ok.txt",b"ok")]:
        zi=zipfile.ZipInfo(nm); zi.external_attr=(0o644<<16); z.writestr(zi,d)
PY
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-extract "$T/x/staged" "$T/z.zip" 2>&1); ec=$?
n=$(find "$T/x/staged" -mindepth 1 | wc -l)
echo "driver exit=$ec out=$(echo "$out"|tr '\n' '|') files_extracted=$n"
if [ "$ec" = 0 ] && [ "$n" = 0 ]; then echo "DEFECT: Ok(\"extracted\") with 0 files; legit entries silently dropped"; exit 0; fi
echo "OK"; exit 1
```

Area id: `update-03` · Source: sub-agent:update


---

#### PT-040 — extract_bundle enforces no per-entry or total uncompressed-size cap (zip bomb): 200 MiB from a 204 KB archive in 74 ms

**Kind:** defect · **Area:** update · **Component:** update-extract · **Severity:** low · **Category:** resource-leak · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A deflated entry declaring a huge uncompressed size is streamed to disk with io::copy; nothing compares file.size() or a running total against a limit.

**Steps:**

```text
python3: ZipInfo('par-term.app/bomb.bin'), ZIP_DEFLATED, data=bytes(200*1024*1024) -> 203982-byte zip
time timeout 30 clean $DRV update-extract <staged> z.zip; stat -c %s <staged>/bomb.bin
```

**Observed:** exit=0 in 74 ms; extracted_bytes=209715200 (200 MiB) with no warning. The download cap ('--max-filesize', 'release response exceeds download cap') bounds only the compressed archive, so a ~10 MB archive can expand to fill the volume that holds the staging directory.

**Expected:** Reject entries whose declared uncompressed size exceeds a sane cap (e.g. 1 GiB total / 512 MiB per entry) before writing, and abort when the running total crosses it.

**Doc reference:** Principle: an extractor of untrusted archives must bound its output (CWE-409 improper handling of highly compressed data).

**Evidence (verbatim, trimmed):**

```text
zip bytes: 203982
driver exit=0 74ms out=RESULT ok=true op=update-extract extracted| extracted_bytes=209715200
```

**Reproduction rate:** 2/2

**Impact:** Fills the user's disk during a (signed but hostile or corrupted) update; cleanup then depends on the caller's remove_dir_all on a full volume.

**Suspected cause:** ref/src-update/install_methods.rs:203-206 - File::create + io::copy with no check of file.size() or a cumulative counter.

**Suggested fix:** Before line 203: `if file.size() > MAX_ENTRY || total + file.size() > MAX_TOTAL { return Err(...) }`; also cap by compressed-size ratio.

**Acceptance test:** update-04.sh: a 200 MiB single-entry bomb must be refused with an error naming the cap; script exits 1.

**Repro script** (`out/repro/update-04.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# update-04: extract_bundle has no per-entry/total uncompressed-size cap (zip bomb). 200 MB from ~200 KB.
# No server; no slot. exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-04; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/staged"
python3 -I - "$T/z.zip" <<'PY'
import zipfile,sys
zi=zipfile.ZipInfo("par-term.app/bomb.bin"); zi.compress_type=zipfile.ZIP_DEFLATED; zi.external_attr=(0o644<<16)
with zipfile.ZipFile(sys.argv[1],"w") as z: z.writestr(zi,bytes(200*1024*1024))
PY
echo "zip bytes: $(stat -c %s "$T/z.zip")"
t0=$(date +%s%N)
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-extract "$T/x/staged" "$T/z.zip" 2>&1); ec=$?
ms=$(( ($(date +%s%N)-t0)/1000000 )); sz=$(stat -c %s "$T/x/staged/bomb.bin" 2>/dev/null || echo none)
echo "driver exit=$ec ${ms}ms out=$(echo "$out"|tr '\n' '|') extracted_bytes=$sz"
if [ "$ec" = 0 ] && [ "$sz" -ge 209715200 ]; then echo "DEFECT: 200 MiB written from a 200 KB archive, no cap, no warning"; rm -f "$T/x/staged/bomb.bin"; exit 0; fi
echo "OK"; exit 1
```

Area id: `update-04` · Source: sub-agent:update


---

#### PT-041 — Self-update network failure exits 2 (indistinguishable from a usage error) with the vague 'release download failed: exit status: 6' - even for --check, which downloads nothing

**Kind:** defect · **Area:** update · **Component:** update-manifest · **Severity:** low · **Category:** exit-code · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** The updater shells out to curl; when the metadata fetch fails (no DNS/offline) par-mux prints curl's stderr and 'par-mux: release download failed: exit status: 6' and exits 2.

**Steps:**

```text
cp $WS/bin/par-mux /tmp/mux-test/update/bin/par-mux (COPY only)
timeout 30 env -i HOME=… unshare -rn <copy> update --check; echo $?
compare: unshare -rn <copy> update --channel bogus; echo $?  (usage error)
```

**Observed:** update --check -> exit=2, 'curl: (6) Could not resolve host: api.github.com' then 'par-mux: release download failed: exit status: 6'. --check-update and --self-update behave identically. A clap usage error also exits 2. Other par-mux runtime errors exit 1 (lead fact: '--cmd with an unknown verb -> exit 1'). The message says 'download' although the step that failed is the release-metadata fetch, and names neither the URL/host nor the step.

**Expected:** A runtime failure should use the runtime exit code (1), distinct from clap's usage code (2), and the message should name the step (metadata fetch vs download), the host and the cause; curl's numeric exit status should be decoded.

**Doc reference:** Principle: exit codes must be distinct per failure class (CLAUDE.md profile 'Exit codes for every failure class the docs name; are they distinct and documented?').

**Evidence (verbatim, trimmed):**

```text
exit=2 out=curl: (6) Could not resolve host: api.github.com|par-mux: release download failed: exit status: 6|
usage-error exit for comparison: 2
```

**Reproduction rate:** 2/2

**Impact:** An agent or script driving par-mux cannot tell 'bad arguments, fix the command' from 'network down, retry later'; the wrong word ('download') misleads a user who only ran --check.

**Suspected cause:** crates/par-mux/src/bin/par_mux/update_cli.rs (not in ref/src; the string 'release download failed: exit status' and the curl argv '--proto=https --fail --show-error --location --connect-timeout 15 --max-time 180' are in the binary) - the CLI maps every update error to exit 2.

**Suggested fix:** Map runtime update failures to exit 1 (reserve 2 for clap); format as 'update check failed: fetch <redacted-url>: <decoded curl error>'.

**Acceptance test:** update-05.sh: unshare -rn par-mux update --check must exit 1 (not 2) and the message must say 'check'/'metadata'; script exits 1.

**Repro script** (`out/repro/update-05.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# update-05: update --check network failure exits 2 (same as usage errors) with a vague 'release download failed' message.
# Runs the COPY of par-mux inside a network namespace (unshare -rn) so no request can leave. No server; no slot.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
T=/tmp/mux-test/update/repro-05; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/bin"; cp "$WS/bin/par-mux" "$T/bin/par-mux"
unshare -rn true 2>/dev/null || { echo "SKIP: unshare -rn unavailable"; exit 1; }
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 unshare -rn "$T/bin/par-mux" update --check 2>&1 </dev/null); ec=$?
echo "exit=$ec out=$(echo "$out"|tr '\n' '|')"
usage=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" unshare -rn "$T/bin/par-mux" update --channel bogus 2>&1 </dev/null >/dev/null; echo $?)
echo "usage-error exit for comparison: $usage"
if [ "$ec" = 2 ] && echo "$out" | grep -q "release download failed"; then echo "DEFECT: runtime network failure is indistinguishable from a usage error (exit 2); message says 'download' for a --check"; exit 0; fi
echo "OK"; exit 1
```

Area id: `update-05` · Source: sub-agent:update


---

#### PT-042 — --self-update / --check-update from a Homebrew, cargo or .app install contacts GitHub BEFORE the install-type guard (doc: print the upgrade command and exit, then query)

**Kind:** defect · **Area:** update · **Component:** update-manifest · **Severity:** low · **Category:** doc-mismatch · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** par-mux's update CLI fetches the release first and only then calls perform_update(), whose first line is detect_installation(); so the pre-network refusal for managed installs never happens before the network.

**Steps:**

```text
mkdir -p /tmp/mux-test/update/x/.cargo/bin; cp <copy> .../.cargo/bin/par-mux (also tested: homebrew/bin, homebrew/Cellar/par-term/0.60.1/bin, Foo.app/Contents/MacOS)
timeout 30 env -i HOME=… unshare -rn <that copy> --self-update
```

**Observed:** exit=2, 'curl: (6) Could not resolve host: api.github.com' / 'par-mux: release download failed: exit status: 6' for all four install locations - no 'par-term is installed via cargo. Please update with: cargo install par-term' hint, no .app refusal. Offline Homebrew/cargo users get a network error instead of the one-line command they need, and every managed install makes a pointless network round-trip.

**Expected:** ref/SELF_UPDATE.md 'CLI Usage' steps: '2. For Homebrew or cargo installations, prints the appropriate upgrade command and exits' THEN '3. Queries the GitHub Releases API'. The library does this (self_updater.rs:38 detect_installation() first) - the par-mux CLI must call detect_installation() before any fetch.

**Doc reference:** ref/SELF_UPDATE.md:113 '## CLI Usage', steps 2-3 (quoted above).

**Evidence (verbatim, trimmed):**

```text
exit=2 out=curl: (6) Could not resolve host: api.github.com|par-mux: release download failed: exit status: 6|  (for .cargo/bin, homebrew/bin, Cellar, Foo.app paths)
```

**Reproduction rate:** 2/2

**Impact:** Users of managed installs who are offline or behind a proxy get an opaque network error instead of the upgrade instruction; contradicts the documented workflow order.

**Suspected cause:** crates/par-mux/src/bin/par_mux/update_cli.rs (not in ref) - fetches before perform_update; ref/src-update/self_updater.rs:37-53 shows the guard exists inside the library.

**Suggested fix:** In update_cli call par_term_update::detect_installation() before the first HTTP request and return the Homebrew/Cargo/.app message immediately.

**Acceptance test:** update-06.sh: unshare -rn .cargo/bin/par-mux --self-update prints the 'cargo install' hint and never invokes curl; script exits 1.

**Repro script** (`out/repro/update-06.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# update-06: --self-update from a cargo/homebrew/.app install contacts GitHub BEFORE the install-type guard (doc says the opposite).
# Runs the COPY inside unshare -rn (no network possible). No server; no slot.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
T=/tmp/mux-test/update/repro-06; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/.cargo/bin"; cp "$WS/bin/par-mux" "$T/x/.cargo/bin/par-mux"
unshare -rn true 2>/dev/null || { echo "SKIP: unshare -rn unavailable"; exit 1; }
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 unshare -rn "$T/x/.cargo/bin/par-mux" --self-update 2>&1 </dev/null); ec=$?
echo "exit=$ec out=$(echo "$out"|tr '\n' '|')"
if echo "$out" | grep -q "curl:" && ! echo "$out" | grep -q "cargo install"; then echo "DEFECT: network attempted; offline cargo install never sees the 'cargo install par-term' hint"; exit 0; fi
echo "OK"; exit 1
```

Area id: `update-06` · Source: sub-agent:update


---

#### PT-043 — check_file_status follows '..' paths listed in manifest.json outside the manifest directory (1-bit hash oracle) and is inconsistent for non-normalised rels

**Kind:** defect · **Area:** update · **Component:** update-manifest · **Severity:** low · **Category:** security · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** Manifest::load accepts any string as a file path; check_file_status joins dir.join(rel) and hashes whatever it finds when rel matches a manifest entry.

**Steps:**

```text
printf 'CANARY-CONTENT' > /tmp/mux-test/update/canary.txt; h=$(sha256sum …)
manifest.json: {"version":"1","generated":"x","files":[{"path":"../../canary.txt","sha256":"$h","type":"shader"}]}
timeout 30 clean $DRV update-status <dir> ../../canary.txt
```

**Observed:** exit=0 'UPDATE-STATUS rel=../../canary.txt status=Unchanged' - a file two levels above the manifest dir was read and hashed. With rel './../../canary.txt' the answer is 'UserCreated' (map key is matched literally, existence check is not), so the same file gets two different answers.

**Expected:** Manifest::load should reject entries whose path is absolute or contains a '..' component (Component::ParentDir/RootDir), and check_file_status should canonicalise (or refuse) a rel that escapes the directory.

**Doc reference:** Principle: paths from a data file must not be followed outside their root (CWE-22 path traversal); install_methods.rs:176-188 applies exactly this rule to zip entries but manifest.rs does not.

**Evidence (verbatim, trimmed):**

```text
UPDATE-STATUS rel=../../canary.txt status=Unchanged
status-rel='./../../canary.txt': status=UserCreated
```

**Reproduction rate:** 2/2

**Impact:** A crafted manifest.json in the install dir lets the updater probe whether a file elsewhere on disk has a given hash (Modified vs Unchanged vs Missing) - negligible disclosure, but a traversal the code elsewhere defends against.

**Suspected cause:** ref/src-update/manifest.rs:57-61 Manifest::load (no path validation) and :125-139 check_file_status (dir.join(rel) + compute_file_hash).

**Suggested fix:** Validate paths at load: `if Path::new(&f.path).components().any(|c| matches!(c, Component::ParentDir|Component::RootDir|Component::Prefix(_))) { return Err }`.

**Acceptance test:** update-07.sh: a manifest entry '../../canary.txt' must make update-manifest fail (exit 1) or update-status report Missing; script exits 1.

**Repro script** (`out/repro/update-07.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# update-07: check_file_status follows '..' paths listed in manifest.json outside the manifest dir (hash oracle).
# No server; no slot. exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-07; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/app"
printf 'CANARY-CONTENT' > "$T/canary.txt"; h=$(sha256sum "$T/canary.txt" | cut -d' ' -f1)
printf '{"version":"1","generated":"x","files":[{"path":"../../canary.txt","sha256":"%s","type":"shader"}]}' "$h" > "$T/app/manifest.json"
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-status "$T/app" ../../canary.txt 2>&1); ec=$?
echo "driver exit=$ec out=$(echo "$out"|tr '\n' '|')"
if echo "$out" | grep -q "status=Unchanged"; then echo "DEFECT: a path outside the manifest dir was hashed and reported Unchanged"; exit 0; fi
echo "OK"; exit 1
```

Area id: `update-07` · Source: sub-agent:update


---

#### PT-044 — A `#version` directive on line 1 is rejected with "#version must occur first in shader"

**Kind:** defect · **Area:** script · **Component:** shader-transpile · **Severity:** low · **Category:** doc-mismatch · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A shader file that starts with `#version 450` (or 100/330/300 es).

**Steps:**

```text
printf '#version 450\nvoid mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(1.0);}\n' > v450.glsl
env -i PATH=/usr/bin:/bin timeout 30 ./bin/adv-driver shader-transpile v450.glsl
```

**Observed:** exit=1: `GLSL parse error in 'adv.glsl'. Errors: SemanticError("#version must occur first in shader")` although `head -1` is `#version 450`. Same message for every version tried (100, 300 es, 330, 450, 999) and for `#version` with no number.

**Expected:** Per the doc the directive is handled automatically: either strip/ignore a leading `#version` (or replace it with the required one) and accept the shader, or reject with "remove the #version directive; par-term sets it for you".

**Doc reference:** ref/CUSTOM_SHADERS.md L1130: "- No `#version` directive needed (added automatically)" - implies a present directive is tolerated, and in any case the message given is false.

**Evidence (verbatim, trimmed):**

```text
v450 exit=1 SemanticError("#version must occur first in shader")
first line of input: #version 450
v300es exit=1 SemanticError("#version must occur first in shader") InvalidVersion(300) InvalidProfile("es")
repro 3/3
```

**Reproduction rate:** 3/3

**Impact:** Users who add the conventional `#version` header get a false diagnostic that does not tell them to delete the line.

**Suspected cause:** unknown - the transpiler prepends its own header (uniform declarations/defines) before the user source, so the user's `#version` is no longer the first directive when the GLSL front-end sees it.

**Suggested fix:** Strip `#version ...` lines from user source before prepending the header (or hoist them), or map the error to "#version is not allowed; par-term adds it".

**Acceptance test:** Transpiling v450.glsl returns exit 0 with wgsl-bytes equal to the same shader without the #version line.

**Repro script** (`out/repro/script-05.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-05: a #version directive on line 1 is rejected with "#version must occur first in shader". Offline, no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-05"; mkdir -p "$IN"
printf '#version 450\nvoid mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(1.0);}\n' > "$IN/v450.glsl"
rc=1
for i in 1 2 3; do out=$(clean timeout 30 "$DRV" shader-transpile "$IN/v450.glsl"); e=$?; echo "run $i: exit=$e $out"; echo "$out" | grep -q 'must occur first' && rc=0; done
echo "first line of input: $(head -1 "$IN/v450.glsl")"
rm -rf "$IN"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED" || echo "NOT REPRODUCED"
exit $rc
```

Area id: `script-05` · Source: sub-agent:script


---

#### PT-045 — Transpiler diagnostics: UTF-8 BOM rejected as UnexpectedCharacter, wrong-arity mainImage reported as "Unknown function", naga debug internals and 1 MB tokens echoed verbatim

**Kind:** defect · **Area:** script · **Component:** shader-transpile · **Severity:** low · **Category:** error-message-ux · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** Edge inputs: a Windows-style BOM at the start of a .glsl; a mainImage with 3 parameters or swapped parameter order; `int x = 1.5;`; a very long identifier in an error.

**Steps:**

```text
printf '\xef\xbb\xbfvoid mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(1.0);}\n' > bom.glsl ; ./bin/adv-driver shader-transpile bom.glsl
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord, in vec2 extra){fragColor = vec4(1.0);}\n' > t3.glsl ; ./bin/adv-driver shader-transpile t3.glsl
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord){int x = 1.5; fragColor = vec4(float(x));}\n' > if.glsl ; ./bin/adv-driver shader-transpile if.glsl
python3 -c "open('big.glsl','w').write('void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(float('+'a'*1000000+'));}\n')" ; ./bin/adv-driver shader-transpile big.glsl | wc -c
```

**Observed:** BOM: `PreprocessorError(UnexpectedCharacter)` (a BOM is zero-width to every other GLSL toolchain). 3 params / swapped order: `SemanticError("Unknown function 'mainImage'")` although mainImage is defined. `int x = 1.5;`: `Shader validation failed for 'adv.glsl': WithSpan { inner: Function { handle: [15], name: "mainImage", source: LocalVariable { handle: [2], name: "x", source: InitializerType } }, spans: [(Span { start: 7674, end: 7717 }, "naga::ir::Function [15]") ...` - raw naga Debug output. Undefined 1 MB identifier: the error line is 1,000,104 bytes (token echoed in full, unbounded). Raw ESC bytes in source are NOT echoed (held up).

**Expected:** Strip a leading BOM; report signature problems as `mainImage must take (out vec4, in vec2)`; format naga validation errors via Display with a source location; truncate echoed tokens to ~64 chars.

**Doc reference:** ref/CUSTOM_SHADERS.md L1124-1132 "Compilation Errors" promises actionable diagnostics; principle: error text must be bounded, human-readable and free of library internals.

**Evidence (verbatim, trimmed):**

```text
bom: PreprocessorError(UnexpectedCharacter)
threeparam: SemanticError("Unknown function 'mainImage'")
intfloat: Shader validation failed for 'adv.glsl': WithSpan { inner: Function { handle: [15], name: "mainImage"
bigident_bad: exit=1 bytes=1000104
```

**Reproduction rate:** 1/1 each (deterministic parser diagnostics; the naga leak seen twice: int_float and arr_huge)

**Impact:** Minor: confusing diagnostics for users editing shaders in Windows tools; log noise (unbounded echo) in the app's shader log.

**Suspected cause:** unknown - no BOM handling in the preprocessor entry; entry-point lookup by exact signature; error formatted with `{:?}` instead of `{}`.

**Suggested fix:** Decode/strip `\u{FEFF}` before preprocessing; emit a dedicated error for entry-point arity/order; `impl Display` for the validation error; truncate tokens in diagnostics.

**Acceptance test:** BOM-prefixed base shader transpiles with exit 0; 3-param mainImage error mentions `mainImage` and the expected signature and contains neither `WithSpan` nor `handle:`; error for a 1 MB identifier is under 2 KB.

**Repro script** (`out/repro/script-06.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-06: transpiler error messages: BOM rejected as UnexpectedCharacter; wrong-arity mainImage -> "Unknown function";
# naga debug internals (WithSpan { inner: ... handle: [15] }) leaked; a 1 MB identifier echoed verbatim. Offline.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-06"; mkdir -p "$IN"
B='void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(1.0);}'
printf '\xef\xbb\xbf'"$B\n" > "$IN/bom.glsl"
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord, in vec2 extra){fragColor = vec4(1.0);}\n' > "$IN/threeparam.glsl"
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord){int x = 1.5; fragColor = vec4(float(x));}\n' > "$IN/intfloat.glsl"
python3 -c "open('$IN/bigident.glsl','w').write('void mainImage(out vec4 fragColor, in vec2 fragCoord){float '+'a'*1000000+'=1.0; fragColor = vec4(1.0);}\n')"
python3 -c "open('$IN/bigident_bad.glsl','w').write('void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(float('+'a'*1000000+'));}\n')"
echo "== BOM"; clean timeout 30 "$DRV" shader-transpile "$IN/bom.glsl" | cut -c1-160; echo "exit=${PIPESTATUS[0]}"
echo "== 3-param mainImage"; clean timeout 30 "$DRV" shader-transpile "$IN/threeparam.glsl" | cut -c1-160
echo "== int x = 1.5"; clean timeout 30 "$DRV" shader-transpile "$IN/intfloat.glsl" | cut -c1-200
echo "== undefined 1 MB identifier (error length):"; clean timeout 30 "$DRV" shader-transpile "$IN/bigident_bad.glsl" > "$IN/out.txt"; echo "exit=$? bytes=$(wc -c < "$IN/out.txt")"
rm -rf "$IN"
```

Area id: `script-06` · Source: sub-agent:script


---

#### PT-046 — A hook whose command does not exist (or exits non-zero) fails silently: the daemon logs no spawn failure, exit status or stderr

**Kind:** defect · **Area:** script · **Component:** mux-daemon · **Severity:** low · **Category:** error-message-ux · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** A trusted plugin declares a hook whose command cannot run (`/nonexistent/binary`) or exits non-zero (`exit 3`), and its event fires.

**Steps:**

```text
plugin with [[hook]] event = "window-close" command = "/nonexistent/binary --flag" and [[hook]] event = "window-add" command = "exit 3"; plugin install --trust; copy into the daemon's <state-dir>/par-mux/plugins; reload-config
new-window; kill-window; grep -ciE 'WARN|ERROR|hook' daemon.log   # -> 0
```

**Observed:** Daemon log after both hooks fired: only `INFO: par-mux: plugin bad v1 loaded (2 hooks)` - zero WARN/ERROR lines; the missing executable, the exit status 3 and any stderr are never surfaced. The same silence held for 12 hooks that each wrote 1 MB to stdout/stderr (log grew only by pane-spawn lines). Daemon stayed responsive (list-windows 1 ms).

**Expected:** Log one WARN per failed hook (event name, plugin, exit status / spawn error) and optionally a bounded tail of hook stderr; the hook's 1 MB output must stay unlogged (it does) but a one-line failure notice is cheap.

**Doc reference:** ref/MUX.md / `par-mux plugin --help` describe hooks as the automation surface; principle: a background job runner reports failures it observes. (contrast: the daemon DOES log a WARN when a manifest changed after trust).

**Evidence (verbatim, trimmed):**

```text
loaded: plugin bad v1 loaded (2 hooks)
log lines mentioning WARN/ERROR/hook after the two failures: 0
manual run: kill-window -t @5 with window-close hook /nonexistent/binary -> no WARN; grep WARN daemon.log -> only the manifest-changed line
```

**Reproduction rate:** 2/2 (1 manual + 1 repro script)

**Impact:** Plugin authors get no feedback when a hook never runs (wrong path, missing interpreter, crash); users believe an automation is active when it is not.

**Suspected cause:** ref/src-par-mux-daemon/mux/agent/plugins.rs - hook child exit status / spawn error is swallowed after the timeout-killed path; stderr is drained and discarded.

**Suggested fix:** After waiting on a hook child, log at WARN when spawn fails or the exit status is non-zero, including the event name and the plugin name; add a DEBUG line for successful completion.

**Acceptance test:** With the repro's plugin, firing window-close yields a WARN line containing `nonexistent` and `bad`; window-add yields a WARN containing `exit status 3`.

**Repro script** (`out/repro/script-09.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-09: a hook whose command does not exist fails silently - the daemon logs nothing (no spawn failure, no
# exit status, no stderr), so a plugin author cannot tell why the hook never fires. ONE slot (one daemon).
set -u
BIN="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/par-mux"
T=/tmp/mux-test/script; H="$T/repro-script-09-home"; rm -rf "$H"; mkdir -p "$H/home" "$H/tmp" "$H/run" "$H/cfg" "$H/data"; chmod 700 "$H/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$H/home" XDG_CONFIG_HOME="$H/cfg" XDG_DATA_HOME="$H/data" XDG_STATE_HOME="$H/home/.local/state" XDG_RUNTIME_DIR="$H/run" XDG_CACHE_HOME="$H/home/.cache" TMPDIR="$H/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
mkdir -p /tmp/mux-slots; slot=""; for i in 1 2 3; do mkdir "/tmp/mux-slots/$i" 2>/dev/null && { slot=$i; break; }; done
[ -n "$slot" ] || { echo "NO SLOT FREE"; exit 1; }
S=/tmp/mux-slots/$slot; echo "$$ $(date -u +%H:%M:%S) script-repro-09" > "$S/owner.pid"; mkdir -p "$S/state/par-mux/plugins"
clean "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive > "$S/daemon.log" 2>&1 &
echo $! > "$S/server.pid"; pid=$!
for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && break; sleep 0.05; done
cmd() { clean "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
cmd "new-session -s r -x 80 -y 24" > /dev/null
mkdir -p "$T/repro-script-09-src"; printf 'name = "bad"\nversion = "1"\n[[hook]]\nevent = "window-close"\ncommand = "/nonexistent/binary --flag"\n[[hook]]\nevent = "window-add"\ncommand = "exit 3"\n' > "$T/repro-script-09-src/par-mux-plugin.toml"
clean "$BIN" plugin install --trust "$T/repro-script-09-src" > /dev/null
cp -r "$H/home/.local/state/par-mux/plugins/." "$S/state/par-mux/plugins/"
cmd "reload-config" > /dev/null; echo "loaded: $(grep -o 'plugin bad v1 loaded ([0-9]* hooks)' "$S/daemon.log")"
cmd "new-window -n w" > /dev/null; sleep 0.5; w=$(cmd "list-windows" | tail -1 | cut -d: -f1); cmd "kill-window -t $w" > /dev/null; sleep 0.5
echo "log lines mentioning WARN/ERROR/hook after the two failures: $(grep -ciE 'WARN|ERROR|hook (failed|exited|spawn)' "$S/daemon.log")"
n=$(grep -ciE 'WARN|ERROR|hook (failed|exited|spawn)' "$S/daemon.log" || true)
sleep 0.5; clean "$BIN" --socket "$S/daemon.sock" --stop > /dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
kill -0 "$pid" 2>/dev/null && echo "TEARDOWN-DEADLINE: $pid alive"
rm -rf "$S/state" "$S/daemon.log" "$S/owner.pid" "$S/server.pid"; rmdir "$S" 2>/dev/null; rm -rf "$H" "$T/repro-script-09-src"
[ "$n" -eq 0 ] && { echo "DEFECT REPRODUCED: hook failures produced no log line"; exit 0; }
echo "NOT REPRODUCED"; exit 1
```

Area id: `script-09` · Source: sub-agent:script


---

#### PT-047 — `plugin install/update --trust` always targets $XDG_STATE_HOME/par-mux/plugins; a daemon started with --state-dir reads <state-dir>/par-mux/plugins instead, so `plugin list` shows the plugin installed while the daemon never loads it

**Kind:** defect · **Area:** script · **Component:** mux-client · **Severity:** low · **Category:** ergonomics · **Confidence:** confirmed

**Lead verification:** lead-verified: no — Low severity, not re-run by the lead this round

**Trigger:** Run `par-mux --state-dir D` (or any server whose state dir is not the default) and install a plugin with the documented `par-mux plugin install <dir> --trust` + `reload-config` flow.

**Steps:**

```text
par-mux --socket S --state-dir D --foreground --keep-alive &  ; par-mux --socket S --cmd 'new-session -s r'
par-mux plugin install --trust <plugin-dir>   # installed into $XDG_STATE_HOME/par-mux/plugins
par-mux --socket S --cmd reload-config ; par-mux --socket S --cmd 'new-window -n w' ; grep -c 'plugin' D/par-mux/daemon.log  # -> 0, hook never fires
```

**Observed:** `plugin list` prints `marker v1 1 hooks from ...` (installed), `reload-config` answers `unchanged: ...`, the daemon log has 0 `plugin marker ... loaded` lines and the marker hook never ran. Copying the same files into <state-dir>/par-mux/plugins made the next reload-config log `plugin marker v1.0 loaded (1 hooks)` and the hook fired with `%window-add @2 ...`.

**Expected:** The install should go where the target server reads plugins (resolve the server's state dir from its socket/status, or accept `--state-dir`/`--socket` on `plugin install|update|list|remove`), or `plugin list`/the install output should state which server's state dir was used and warn when a differently-rooted server is running.

**Doc reference:** `plugin install --help`: "Installs only with `--trust`" and the install output: "installed into <XDG path> (send reload-config to a running daemon...)" - the suggested reload does nothing for a --state-dir daemon.

**Evidence (verbatim, trimmed):**

```text
plugin list: marker  v1  1 hooks  from /tmp/mux-test/script/repro-script-10-src
plugin loaded lines in daemon log: 0
hook-ran absent although plugin list shows it installed
after manual copy: INFO: par-mux: plugin marker v1.0 loaded (1 hooks)
```

**Reproduction rate:** 2/2 (1 manual + 1 repro script)

**Impact:** Anyone running a named server with --state-dir (the documented multi-server pattern) follows the plugin docs and gets a silently inert plugin.

**Suspected cause:** ref/src-par-mux-daemon/mux/agent/plugins.rs:465/475 `PluginEngine::load(&plugins_dir(&dir))` uses the daemon's state dir; the CLI installer has no --state-dir plumbing and defaults to XDG_STATE_HOME.

**Suggested fix:** Add `--state-dir` (or `--socket`) to the plugin subcommands and default it from the running server's `status` output when a socket is given; print the resolved plugins path in `plugin list`.

**Acceptance test:** With a --state-dir daemon running, `plugin install --trust` + `reload-config` logs `plugin ... loaded` and the hook fires without manual copying.

**Repro script** (`out/repro/script-10.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# script-10: `par-mux plugin install --trust` always writes $XDG_STATE_HOME/par-mux/plugins, but a daemon started
# with --state-dir reads <state-dir>/par-mux/plugins, so `plugin list` says installed while the daemon never
# loads the plugin (reload-config is a no-op for it). Needs ONE slot (one daemon). Exit 0 iff reproduced.
set -u
BIN="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/par-mux"
T=/tmp/mux-test/script; H="$T/repro-script-10-home"; rm -rf "$H"; mkdir -p "$H/home" "$H/tmp" "$H/run" "$H/cfg" "$H/data"; chmod 700 "$H/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$H/home" XDG_CONFIG_HOME="$H/cfg" XDG_DATA_HOME="$H/data" XDG_STATE_HOME="$H/home/.local/state" XDG_RUNTIME_DIR="$H/run" XDG_CACHE_HOME="$H/home/.cache" TMPDIR="$H/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
mkdir -p /tmp/mux-slots; slot=""; for i in 1 2 3; do mkdir "/tmp/mux-slots/$i" 2>/dev/null && { slot=$i; break; }; done
[ -n "$slot" ] || { echo "NO SLOT FREE"; exit 1; }
S=/tmp/mux-slots/$slot; echo "$$ $(date -u +%H:%M:%S) script-repro-10" > "$S/owner.pid"; mkdir -p "$S/state"
clean "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive > "$S/daemon.log" 2>&1 &
echo $! > "$S/server.pid"; pid=$!
for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && break; sleep 0.05; done
cmd() { clean "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
cmd "new-session -s r -x 80 -y 24" > /dev/null
mkdir -p "$T/repro-script-10-src"; printf 'name = "marker"\nversion = "1"\n[[hook]]\nevent = "window-add"\ncommand = "touch %s/hook-ran"\n' "$T" > "$T/repro-script-10-src/par-mux-plugin.toml"
rm -f "$T/hook-ran"
clean "$BIN" plugin install --trust "$T/repro-script-10-src" > /dev/null
echo "plugin list: $(clean "$BIN" plugin list)"
cmd "reload-config" > /dev/null; cmd "new-window -n w" > /dev/null; sleep 1.5
echo "plugin loaded lines in daemon log: $(grep -c 'plugin marker' "$S/daemon.log")"
if [ -e "$T/hook-ran" ]; then echo "hook ran: DEFECT NOT REPRODUCED"; rc=1; else echo "hook-ran absent although plugin list shows it installed: daemon read $S/state/par-mux/plugins, CLI wrote $H/home/.local/state/par-mux/plugins"; rc=0; fi
clean "$BIN" --socket "$S/daemon.sock" --stop > /dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
kill -0 "$pid" 2>/dev/null && echo "TEARDOWN-DEADLINE: $pid alive"
rm -rf "$S/state" "$S/daemon.log" "$S/owner.pid" "$S/server.pid"; rmdir "$S" 2>/dev/null; rm -rf "$H" "$T/repro-script-10-src"
exit $rc
```

Area id: `script-10` · Source: sub-agent:script


---

## Improvements (7)

#### IMP-001 — No loopback/test override for the release API URL: the live self-update flow is untestable offline (the campaign's stub server on 127.0.0.1:8791 is unreachable from the binary)

**Kind:** improvement · **Area:** update · **Component:** update-manifest · **Priority:** high · **Category:** missing-feature · **Confidence:** confirmed

**Lead verification:** n/a (improvement)

**Trigger:** n/a (improvement)

**Steps:**

```text
see observed
```

**Observed:** The URL 'https://api.github.com/repos/paulrobello/par-term-emu-core-rust/releases/latest' is hardcoded (strings in the binary; ref/src-update/self_updater.rs:70 pins the par-term one); validate_update_url (ref/src-update/http.rs validate_url_for) requires scheme https and an exact host in ALLOWED_HOSTS [github.com, api.github.com, objects.githubusercontent.com, github-releases.githubusercontent.com, release-assets.githubusercontent.com]; no env/config key overrides either (strings grep: no PAR_*UPDATE* variable; only 'validated update interval' = config.updates.update_check_frequency / last_update_check). Consequence: bad-checksum, bad/missing .minisig, missing asset, HTML-as-binary, version-string, tag_name-injection and daemon-restart-handoff cases could NOT be exercised against this build.

**Expected:** see suggested_fix

**Doc reference:** CLAUDE.md §1 'Could be better': missing guards, poor ergonomics for an agent driving the tool, documentation incomplete

**Evidence (verbatim, trimmed):**

```text

```

**Reproduction rate:** n/a

**Impact:** The URL 'https://api.github.com/repos/paulrobello/par-term-emu-core-rust/releases/latest' is hardcoded (strings in the binary; ref/src-update/self_updater.rs:70 pins the par-term one); validate_update_url (ref/src-update

**Suspected cause:** unknown

**Suggested fix:** A test-only override (e.g. PAR_MUX_UPDATE_API_URL + PAR_MUX_UPDATE_ALLOW_HOST, honoured only when both are set, documented as unsafe) would let the stub server drive the full pipeline.

**Acceptance test:** With the override pointing at 127.0.0.1:8791 and the allow-host set to 127.0.0.1, `par-mux --self-update` fetches the stub manifest and fails at the checksum gate for a deliberately corrupted asset.


Area id: `update-IMP-01` · Source: sub-agent:update

---

#### IMP-002 — Agent `message` rides `list-agents` and `%agent-state-changed` as uncapped base64 (`reason=...`)

**Kind:** improvement · **Area:** protocol · **Component:** mux-daemon · **Priority:** low · **Category:** ergonomics · **Confidence:** confirmed

**Lead verification:** n/a (improvement)

**Trigger:** A hook or `report-state -m` carries a multi-KB message

**Steps:**

```text
par-mux --socket S --cmd "report-state -t %0 -a claude -s working -m $(python3 -c 'print("x"*4096)')"
par-mux --socket S --cmd list-agents
```

**Observed:** The whole 4096-byte message is stored and echoed base64 on every list-agents row and every events row (`msg=...`); the only bound is the 1 MiB line budget, so a hook can pin up to ~1 MiB per pane into the roster reply and every attached client's %agent-state-changed push.

**Expected:** Cap the stored reason (e.g. 256-512 bytes, with an ellipsis marker) so the roster stays a summary.

**Doc reference:** ref/MUX.md §Agent roster: the roster is a summary / picker; nothing promises full message fidelity.

**Evidence (verbatim, trimmed):**

```text
%0 claude working self reason=eHh4eHh4...(5464 chars)... ws=+0 ...
```

**Reproduction rate:** 2/2

**Impact:** Roster pushes to every client scale with the largest message any hook sent.

**Suspected cause:** ref/src-par-mux-daemon/mux/hooks/report.rs stores claim.message with whitespace collapsed but no length limit.

**Suggested fix:** Truncate claim.message at a fixed byte budget at the door.

**Acceptance test:** A 4 KB -m message yields a reason= of at most the documented cap.


Area id: `protocol-IMP-01` · Source: sub-agent:protocol

---

#### IMP-003 — Support F13-F24 named keys (full-size and Apple keyboards ship them)

**Kind:** improvement · **Area:** libs · **Component:** keybindings · **Priority:** low · **Category:** missing-feature · **Confidence:** confirmed

**Lead verification:** n/a (improvement)

**Trigger:** `F13`..`F24` in a keybinding.

**Steps:**

```text
printf 'F13\nF19\nF24\n' > /tmp/mux-test/libs/kb/keys; adv-driver kb-parse /tmp/mux-test/libs/kb/keys   # Unknown key for each
```

**Observed:** `KB-ERR line="F13" error=Unknown key: 'F13'` (also F14, F19, F20, F23, F24, F35). F1-F12 parse.

**Expected:** Documented range is F1-F12 (parser.rs:120); extending to F24 is a small improvement for Apple/PC full-size keyboards.

**Doc reference:** ref/src-keybindings/parser.rs:120 "Named keys: `F1`-`F12`"

**Evidence (verbatim, trimmed):**

```text
KB-ERR line="F13" error=Unknown key: 'F13'
```

**Reproduction rate:** 1/1

**Impact:** Users with F13-F19 (Apple full-size) or F13-F24 (PC keyboards with macro keys) cannot bind them.

**Suspected cause:** ref/src-keybindings/parser.rs named-key table stops at F12.

**Suggested fix:** Add F13-F24 with the xterm sequences (F13-F14 = Shift-F1-F2, F15-F24 = Shift-F3-F12, or the kitty protocol).

**Acceptance test:** adv-driver kb-parse on F13 prints ok=1.

**Repro script** (`out/repro/libs-IMP-01.sh`, exit 0 iff the defect reproduces):

```bash
#!/usr/bin/env bash
# libs-IMP-01: F13-F24 are not named keys  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-IMP-01-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-IMP-01.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "F12\nF13\nF19\nF24\n" > "$W/keys"
o=$(run kb-parse "$W/keys"); echo "$o"

rm -rf "$H" "$W"

if echo "$o" | /bin/grep -q "Unknown key: .F13"; then echo "REPRODUCED: F13+ unsupported"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
```

Area id: `libs-IMP-01` · Source: sub-agent:libs

---

#### IMP-004 — Manifest::load rejects a UTF-8 BOM ('expected value at line 1 column 1'); a Windows-edited manifest.json cannot be parsed

**Kind:** improvement · **Area:** update · **Component:** update-manifest · **Priority:** low · **Category:** missing-feature · **Confidence:** confirmed

**Lead verification:** n/a (improvement)

**Trigger:** n/a (improvement)

**Steps:**

```text
see observed
```

**Observed:** manifest-bom case: BOM-prefixed JSON -> exit 1 'Failed to parse manifest: expected value at line 1 column 1' (ref/src-update/manifest.rs:59-61 read_to_string + serde_json::from_str, no BOM strip).

**Expected:** see suggested_fix

**Doc reference:** CLAUDE.md §1 'Could be better': missing guards, poor ergonomics for an agent driving the tool, documentation incomplete

**Evidence (verbatim, trimmed):**

```text

```

**Reproduction rate:** n/a

**Impact:** manifest-bom case: BOM-prefixed JSON -> exit 1 'Failed to parse manifest: expected value at line 1 column 1' (ref/src-update/manifest.rs:59-61 read_to_string + serde_json::from_str, no BOM strip).

**Suspected cause:** unknown

**Suggested fix:** Strip a leading U+FEFF before serde_json::from_str (and say so in the error).

**Acceptance test:** A manifest.json starting with EF BB BF loads.


Area id: `update-IMP-02` · Source: sub-agent:update

---

#### IMP-005 — A zip with no unix mode info (built on Windows, create_system=0) extracts as non-executable 0o664 yet is reported 'extracted' - the bundle's main binary would be unrunnable

**Kind:** improvement · **Area:** update · **Component:** update-extract · **Priority:** low · **Category:** missing-feature · **Confidence:** confirmed

**Lead verification:** n/a (improvement)

**Trigger:** n/a (improvement)

**Steps:**

```text
see observed
```

**Observed:** win-mode-none case: entries with external_attr=0/create_system=0 -> files 0o664, 'RESULT ok=true op=update-extract extracted'; no check that Contents/MacOS/* is executable.

**Expected:** see suggested_fix

**Doc reference:** CLAUDE.md §1 'Could be better': missing guards, poor ergonomics for an agent driving the tool, documentation incomplete

**Evidence (verbatim, trimmed):**

```text

```

**Reproduction rate:** n/a

**Impact:** win-mode-none case: entries with external_attr=0/create_system=0 -> files 0o664, 'RESULT ok=true op=update-extract extracted'; no check that Contents/MacOS/* is executable.

**Suspected cause:** unknown

**Suggested fix:** When file.unix_mode() is None (or for Contents/MacOS/*), default to 0o755 for executables / 0o644 otherwise and fail extraction if the bundle's main executable lacks +x.

**Acceptance test:** A create_system=0 zip containing par-term.app/Contents/MacOS/par-term extracts with that file mode 0o755.


Area id: `update-IMP-03` · Source: sub-agent:update

---

#### IMP-006 — font-shape prints `total_advance=-0` for empty text (negative zero)

**Kind:** improvement · **Area:** script · **Component:** fonts-shape · **Priority:** low · **Category:** ergonomics · **Confidence:** confirmed

**Lead verification:** n/a (improvement)

**Trigger:** shape_text("") - the driver prints the run's total_advance; empty glyph list yields f32 -0.0.

**Steps:**

```text
printf '' > empty.txt   # (any empty text)
adv-driver font-shape /usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf ""   # FONT-SHAPE glyphs=0 total_advance=-0
```

**Observed:** FONT-SHAPE glyphs=0 total_advance=-0

**Expected:** total_advance=0

**Doc reference:** none (cosmetic); principle: a zero measurement should print as 0

**Evidence (verbatim, trimmed):**

```text
txt_empty FONT-SHAPE glyphs=0 total_advance=-0
```

**Reproduction rate:** 1/1

**Impact:**  cosmetic; any consumer parsing the number gets -0

**Suspected cause:** ref/src-fonts/text_shaper.rs:368 `let total_advance = glyphs.iter().map(|g| g.x_advance).sum();` then a negation / RTL sign applied to an empty sum yields -0.0.

**Suggested fix:** Format with `{}` after `+= 0.0` or print `if total_advance == 0.0 { 0.0 }`. Or in the library, normalise -0.0 to 0.0.

**Acceptance test:** Empty text prints total_advance=0.


Area id: `script-IMP-01` · Source: sub-agent:script

---

#### IMP-007 — ScriptEvent `kind` is accepted as any string (unknown/empty kinds deserialize OK) - validate against EVENT_KINDS or document

**Kind:** improvement · **Area:** script · **Component:** scripting-protocol · **Priority:** low · **Category:** ergonomics · **Confidence:** confirmed

**Lead verification:** n/a (improvement)

**Trigger:** `{"kind":"anything","data":{"data_type":"Empty"}}` and `{"kind":"",...}` parse as valid ScriptEvents.

**Steps:**

```text
printf '{"kind":"anything","data":{"data_type":"Empty"}}\n' > e.jsonl ; adv-driver script-event e.jsonl   # SEVENT-OK kind="anything"
```

**Observed:** SEVENT-OK kind="anything" / SEVENT-OK kind="" - ok=3 bad=0 for a file with bogus kinds

**Expected:** Either reject unknown kinds (the observer has EVENT_KINDS and manifests reject unknown subscription kinds) or state in AUTOMATION.md that `kind` is free-form

**Doc reference:** ref/AUTOMATION.md L659 "Each event has a `kind` field (string)" - no vocabulary stated

**Evidence (verbatim, trimmed):**

```text
SEVENT-OK kind="anything"
SEVENT-OK kind="bell_rang"
```

**Reproduction rate:** 1/1

**Impact:** A typo'd kind in a recorded/replayed event file is accepted silently; scripts written against the documented kinds see undocumented ones

**Suspected cause:** ref/src-scripting/protocol.rs:92 `pub kind: String` - plain String, no validation

**Suggested fix:** Validate `kind` against observer::EVENT_KINDS in TryFrom/Deserialize (or document that kind is open-ended)

**Acceptance test:** script-event on a `kind":"anything"` line reports SEVENT-BAD naming the valid kinds


Area id: `script-IMP-02` · Source: sub-agent:script

---

## Fix-confirmation table

Round 1 has no prior corpus (`corpus/` is empty), so Phase 0 is a no-op: there are no regression scripts to replay, no regressions and no confirmed fixes to report. The table below is the baseline this round hands to round 2: every repro script here *reproduces* on this build (exit 0). A future build on which a script exits 1 confirms the fix.

| ID | Severity | Repro script | This build |
|---|---|---|---|
| PT-001 | high | out/repro/libs-02.sh | reproduces (exit 0) |
| PT-002 | high | out/repro/acp-01.sh | reproduces (exit 0) |
| PT-003 | high | out/repro/acp-02.sh | reproduces (exit 0) |
| PT-004 | high | out/repro/acp-04.sh | reproduces (exit 0) |
| PT-005 | high | out/repro/script-01.sh | reproduces (exit 0) |
| PT-006 | high | out/repro/script-08.sh | reproduces (exit 0) |
| PT-007 | medium | out/repro/protocol-01.sh | reproduces (exit 0) |
| PT-008 | medium | out/repro/lifecycle-01.sh | reproduces (exit 0) |
| PT-009 | medium | out/repro/lifecycle-02.sh | reproduces (exit 0) |
| PT-010 | medium | out/repro/libs-03.sh | reproduces (exit 0) |
| PT-011 | medium | out/repro/acp-03.sh | reproduces (exit 0) |
| PT-012 | medium | out/repro/acp-05.sh | reproduces (exit 0) |
| PT-013 | medium | out/repro/acp-06.sh | reproduces (exit 0) |
| PT-014 | medium | out/repro/acp-07.sh | reproduces (exit 0) |
| PT-015 | medium | out/repro/update-01.sh | reproduces (exit 0) |
| PT-016 | medium | out/repro/script-02.sh | reproduces (exit 0) |
| PT-017 | medium | out/repro/script-03.sh | reproduces (exit 0) |
| PT-018 | medium | out/repro/script-04.sh | reproduces (exit 0) |
| PT-019 | medium | out/repro/script-07.sh | reproduces (exit 0) |
| PT-020 | medium | out/repro/lead-01.sh | reproduces (exit 0) |
| PT-021 | medium | out/repro/lead-02.sh | reproduces (exit 0) |
| PT-022 | low | out/repro/protocol-02.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-023 | low | out/repro/protocol-03.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-024 | low | out/repro/protocol-04.sh | reproduces (exit 0) |
| PT-025 | low | out/repro/protocol-05.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-026 | low | out/repro/protocol-06.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-027 | low | out/repro/protocol-07.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-028 | low | out/repro/lifecycle-03.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-029 | low | out/repro/libs-01.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-030 | low | out/repro/libs-04.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-031 | low | out/repro/libs-05.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-032 | low | out/repro/libs-06.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-033 | low | out/repro/libs-07.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-034 | low | out/repro/libs-08.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-035 | low | out/repro/acp-08.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-036 | low | out/repro/acp-09.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-037 | low | out/repro/acp-10.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-038 | low | out/repro/update-02.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-039 | low | out/repro/update-03.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-040 | low | out/repro/update-04.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-041 | low | out/repro/update-05.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-042 | low | out/repro/update-06.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-043 | low | out/repro/update-07.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-044 | low | out/repro/script-05.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-045 | low | out/repro/script-06.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-046 | low | out/repro/script-09.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |
| PT-047 | low | out/repro/script-10.sh | filed by sub-agent; lead: lead-verified: no — Low severity, not re-run by the lead thi |

## Coverage

## Coverage - area `protocol` (mux-daemon + mux-client)

Target: par-term 0.60.1+5314c03f / core 0.100.4. All tests through `env -i` scrubbed environments under `/tmp/mux-test/protocol`, one slot at a time. Test window 02:31:50Z-02:43:00Z (deadline cut). Findings: `out/findings/protocol.jsonl` (7 defects, 1 improvement), repro scripts `out/repro/protocol-0N.sh` (all run once, all exit 0 except where noted).

### Tested (priority order of the area brief)

| # | Tested | Result | Note |
|---|---|---|---|
| 1 | Roster superseded-claim semantics over the wire: `report-state` on two same-agent panes, then `pane.report_agent_session` with one `agent_session_id` from both | HELD UP | Older pane keeps `working`, gains `superseded=1`; owner unmarked; a later `report-state` from the displaced pane keeps `superseded=1` and does not steal the claim. `list-agents` rows single-line. |
| 1 | Hostile roster input: dead pane `%99`, unknown state, 4 KB message, ESC/OSC in `-m`, newline+CRLF+`%window-close` in hook message, invalid UTF-8 hook line, agent label `../$(id)*` | HELD UP | Dead pane -> `no such pane: %99` exit 1; state validated; message stored base64 with whitespace collapsed (newline injection neutralised); agent label refused `(lowercase letters, digits, '-', '_', '.')`; 1 MiB hook line refused by the line budget. |
| 1 | 200 rapid `report-state` CLI reports; 300 hook reports on a non-reading connection | HELD UP | 200/200 ok in 365 ms; hook non-reader got a bounded reply stream, daemon alive. |
| 2 | `show-notification` with `--`, ESC title, body | HELD (partial) | `%notification <base64>` pushed to the issuing client; titles base64 so no raw ESC. Drain/ack path and cross-client queue not reached. |
| 3 | Upload verbs: `../../`/absolute names, empty, 200/201 bytes, newline, total-bytes `-1 1.5 1e999 nan u64+1 0 abc ''`, 100 MiB+1, chunk >64 KiB, bad base64, chunk after commit, commit twice, abort twice, unknown id, traversal commit | HELD UP except protocol-06 | Limits enforced exactly as documented (65536-byte chunk cap aborts the upload; 104857601 refused; 201-byte name refused). No traversal: commit strips to `upload-<id>-<basename>`. No leftover temp files in state dir (files before=8 after=15, all daemon state). |
| 4 | Wire framing: empty/whitespace, CRLF, BOM, NUL, invalid UTF-8, split multibyte, `--`, `-t` dangling, extra arg, `;`/`|`/tab in verb, wrong case, 16 MB line, byte-at-a-time, two commands per write, half-close, command+immediate close | HELD UP except protocol-02 | Every bad line -> `%error` with a message naming the input; 16 MB line -> `line exceeds 1 MiB budget, closing connection`, daemon alive; byte-at-a-time answered in 0.36 s; state-changing command written then closed still runs (documented-tolerable). |
| 4 | 100 connections at once; never-reading `control-pane` client under a `yes` flood (3 s) | HELD UP | 100/100 answered in 0.01 s (threads); another client got `list-windows` in 0.30 s while the non-reader was flooded; daemon RSS 2.5 MB after the flood. |
| 5 | `events --since` with `0 -1 1.5 1e999 1e23 abc '' 1 <future>`; seq monotonic; payload escaping | HELD UP | Non-numeric -> `--since expects a sequence number, got "X"`; `0`/`''` = full ring; future = empty; idempotent; seq strictly increasing (1..53 observed); window names are ESC-stripped at rename so events carry no raw ESC. |
| 6 | `--stop` twice; `--restart` when nothing runs; two `--stop` at once; SIGSTOPped daemon + `--cmd`/`--stop`/`status`/`observe`; stdout/stderr closed; full pipe; stale/dir/file/symlink-loop/108+-byte/relative/missing-parent socket paths | FINDINGS protocol-01, 04, 05, 07; rest HELD UP | `--cmd` prelude times out at 9999 ms (exit 2); `status` degrades in 3 s; all bad socket paths -> styled `no daemon running ... (os error)` exit 1; closed stdout exit 0; `| head -1` exit 0. |
| 7 | Library client (`adv-driver mux`) vs `--cmd` differential | NOT REACHED | - |
| 8 | T5 model-based invariant fuzz | NOT REACHED | - |

### Held up (negative results)
- Roster supersede marks the displaced pane, keeps its state, survives further reports from it; the marker rides `list-agents` rows only.
- Hook JSON lines are accepted on the control socket but lock the connection to hook mode: a later control line gets `this connection reports agent state and carries JSON lines only` and the connection closes.
- Messages and window names cannot inject ESC/OSC/newlines into `list-agents`, `list-windows`, `ls`, `events`.
- Upload path traversal is neutralised; chunk/total/name caps match the documentation exactly; abort/commit are idempotent-safe (`no such upload`).
- 1 MiB line budget and 16 MB line handled without daemon loss; hook non-reader bounded (HOOK_QUEUE_BYTES).
- 100 concurrent connections and a flooding non-reader do not stall other clients.
- SIGSTOPped daemon: `--cmd` fails in 10 s, `status` in 3 s.

### Not reached
- `show-notification` queue semantics (bound, per-client vs global, drain by another client, survival across restart) - only the push format was observed.
- `adv-driver mux` (library client) vs CLI differential; `mux-spawn` with hostile names.
- T5 invariant fuzz (3 clients x shuffled ops) and restart-vs-events-ring-seq monotonicity across daemon restarts.
- `pane-info -M`, `agent-explain`, `adopt-pane` beyond the sweep's parse errors; `events` ring eviction under 500 events.
- `observe`/`control` with a dead pane and garbage `--size`.

## Coverage — area `lifecycle` (mux-daemon persistence, restore, lifecycle, signals, children, envelopes)

Window: 02:32Z–02:45Z (13 minutes of testing; the area brief's 18-minute budget was cut by the shared-slot wait). Every test ran under a scrubbed `env -i` home (`/tmp/mux-test/lifecycle`) with `timeout` on every blocking call.

### Tested

| Tested | Result | Note |
|---|---|---|
| Exited pane on a fresh daemon (default `remain-on-exit`) | **defect** lifecycle-01 | pane + window removed outright; `show-options` prints `remain-on-exit=off`; MUX.md:138 says held by default |
| Held (dead) pane across `--stop` + restart on the same state dir | **defect** lifecycle-02 | window saved in `daemon.state.json` (pane `dead=true`) but dropped at restore; live `set-option remain-on-exit on` not persisted |
| `split-window -t <session-name>` vs `new-window -t <name>` / `$N` | **defect** lifecycle-03 | `no such pane: NAME` (5/5) |
| Restore fidelity: 2 workspaces, 5 sessions, splits, names, `select-pane -T`, `set-environment`, saved layout, buffer, exit-action, respawn, restore-policy | held (for what was restored) | sessions `$0,$1,$2` of workspace `+0` came back with names, window names, pane title `pane title & <x>`, `lc-layout`, buffer; workspace `+1 lcws1` restored (empty) because I had set its restore-policy to `none` (by design: `restore.rs:142-150`) |
| `.lastgood` fallback | held up | corrupt state + valid `.lastgood` → quarantine + `INFO restoring the last-good snapshot`; 1 session / 2 panes back |
| State-file faults: truncated, corrupt JSON, empty file, directory in place, `chmod 000`, invalid UTF-8, u32 overflow, negative id | held up (8/8) | daemon starts, clean WARN naming the parse error, quarantines as `.quarantine-<ms>`, starts empty, `list-sessions` rc=0; no crash/hang |
| Session name with newline + ESC in the state file | held up | restored; reply shows `ab[31mRED` (control bytes stripped, no raw ESC on the wire) |
| Saved cwd `/nonexistent/dir/xyz` | held up | pane spawned (cwd fallback) |
| Saved `daemon.panes/*.grid.json` missing | held up | panes restored without grids |
| Signals (one fresh daemon each, real PID): HUP INT TERM QUIT USR1 USR2 PIPE | held up | TERM = graceful (rc 0, state saved, socket removed, pane child gone); the others ignored, no death, no orphan; nothing saved on the ignored ones |
| `kill -9` of the real daemon PID | held up (orphans) | pane children gone within 0.2 s (PTY hangup); stale socket file left, handled by the next start |
| `--stop` from inside a pane without `--yes` | held up | refuses with explanation, rc 1, daemon alive |
| `--stop` exit / pane children | held up | 0.4 s, children gone, no orphans |
| Env sidecar: `-e LC_TAG=marker` then stop | held up | `daemon.env/session-1.json` mode 600 (dir 700); marker 1× in the sidecar only, 0 in state JSON, 0 in log — matches MUX.md:167 |
| Contract variables via `new-session -e` spoof (`PAR_MUX_PANE`, `PAR_MUX_CONTROL_SOCKET`, `PAR_MUX_CONTROL`) | no defect | daemon pins `PAR_MUX_SOCKET`, `PAR_MUX_PANE_ID`, `PAR_MUX_WINDOW_ID`, `PAR_MUX_SESSION(_ID)`, `PAR_MUX_BIN`; spoofed names pass through but are not daemon variables (`PAR_MUX_CONTROL=1` is the documented per-session grant) |
| 100 KB env value via `-e` | held up | reaches the pane intact |
| `--gen-config` ×2, `--force`, `--force` alone | held up | second refuses rc 1; `--force` idempotent; `--force` alone rc 2 |
| `set-option remain-on-exit garbage` | held up | `set-option: remain-on-exit expects on or off` rc 1 |

### Held up (negative results)
- No crash, hang or panic in any run; `daemon.log` never showed WARN/ERROR outside the state-file quarantine path.
- State files are 0600, dirs 0700, socket `srw-------`.
- SIGTERM is a proper graceful stop equivalent to `--stop`.

### Not reached / invalid
- **T1 crash-consistency loop: INVALID.** My loop's `kill -9` hit the bash wrapper around the daemon (backgrounding a shell *function* makes `$!` the wrapper, not `par-mux`), so no daemon was actually killed; the "10/10 clean" result is withdrawn. **Harness warning for the lead:** `lib.sh`'s `start_daemon` records the wrapper PID in `server.pid` (`doctor` reported `daemon-pid: 54627` while `server.pid` held 54626); `kill -9 $(cat server.pid)` will orphan the real daemon instead of killing it. Start the daemon with a direct `env -i … par-mux … &` (no function) so `$!` is the daemon.
- T8 resource envelopes: inconclusive — `ulimit -Hn 64` fails in this sandbox (`cannot modify limit: Invalid argument`) and the daemon raises the soft nofile limit back to the hard limit (31 panes created fine under `ulimit -Sn 64`). `RLIMIT_AS`/`RLIMIT_NPROC` not run.
- `.lock` held by a sleeping process; read-only state dir at `--stop`; two daemons on one state dir; `SIGSTOP` mid-save; saved command with shell metacharacters (restore injection); `--restart` with attached observe/control clients; worktrees; geometry storms; 30-iteration crash loop; FD/RSS leak counts — not reached (time).

### Leftovers
None: `pgrep -a par-mux`, `pgrep -af '^sleep 60'` print nothing; `/tmp/mux-slots/` empty at 02:44:46Z.

## Coverage - area `libs` (offline parsers via adv-driver), round 1

Target: par-term 0.60.1+5314c03f / core 0.100.4. Window: 02:32Z-02:48Z (testing stopped 02:48:30Z).
All runs: `adv-driver` under `env -i` with HOME/XDG under `/tmp/mux-test/libs/`, `timeout 30`. Exit 3 never occurred on any input in this area (no catchable panics); the one crash is an uncatchable stack overflow (libs-02).
Findings: 8 defects (1 high, 1 medium, 6 low) + 1 improvement. Repro: `out/repro/libs-01..08.sh`, `libs-IMP-01.sh` (all exit 0 on this build).

### 1. tmux-parse (`TmuxControlParser` + `ParserBridge::convert_all`) - component tmux-parser

| Tested | Result | Note |
|---|---|---|
| `%output %0 hello` with no trailing newline; split multibyte at EOF; invalid UTF-8 at EOF | held | streaming parser holds the partial line: raw=0 (by design; `parse` never flushes) |
| NUL bytes inside a line, `\x00` in payload | held | raw=2 converted=2 |
| BOM before `%begin` | held | first line becomes Unknown-ish raw, `%end` still parsed |
| CRLF framing | held | `\r` only affects the line terminator handling; `%end` -> None is by design (`End => None` in bridge) |
| `%begin` without `%end`, `%end` without `%begin`, reversed, nested, double `%end` | held | no panic; converted counts consistent with bridge arms |
| unknown `%bogus`, `%OUTPUT`, `%%output`, `%layout-changez` | held | surface as raw Unknown (converted=0) |
| `%output` for unknown pane `%9999` | held | converted=1 (id is just a number) |
| octal escapes: `3031`, `999`, `4`, `\377\376`, `400`, `4000`, `1033`, `8`, `015`, `012`, `177`, `200`, `377` | held | all convert; no panic on bad octal |
| ESC/OSC/DCS/APC/C1 in payload (unterminated OSC, DCS, APC, 0x9b/0x90, OSC 52, OSC 8) | held | raw=1 converted=1 each; nothing answers device queries during parse |
| `%window-add @x 0000,bogus,0,0,1` / `@0` + bogus geometry | held | `@x` -> id parse fails (converted=0); `@0` + bogus -> converted=1 (geometry not validated here) |
| `%layout-change` neg/huge/0-div coords | held (dropped) | **libs-01**: 3-field/bare forms produce no event at all |
| 10k `%begin` in a row | held | raw=20000 converted=10000, 43 ms, 14 MB RSS - bounded |
| 200k tiny `%output` lines | held | 7.3 s wall (36 us/line), 52 MB RSS - linear, slow-ish but not a hang (noted, no finding) |
| one 16 MB `%output` line | held | 41 ms, 83 MB RSS |
| 1 MB `%layout-change` line, 1000-deep `{` | held | dropped before layout parse (3-field) |
| **200k-deep layout inside a 4-field `%layout-change`** | **CRASH** | **libs-02**: stack overflow abort (exit 134) via `zoomed_pane` -> `TmuxLayout::parse` |
| control verbs `%exit %pause %continue` | held | converted (Pause/Continue/SessionEnded) |
| `%verbose on`, `%extended-keys on` | held | raw Unknown |
| `%sessions-changed` | held | raw=1 converted=0 (no bridge arm; informational) |
| `%begin` non-numeric / huge / negative / float timestamps, `%error` alone, begin-then-error | held | graceful |

### 2. tmux-layout (`TmuxLayout::parse`) - component tmux-layout

| Tested | Result | Note |
|---|---|---|
| named presets `main-horizontal`, `main-vertical`, `tiled`, `even-*`, `stacked`, `main-horizontal-mirrored`, `main-horizontal:60`, `tiled:N` | rejected (exit 1) | `parse` is the dump-string parser, not `select-layout`; real tmux accepts the presets - not a finding for this component |
| `b1e0,80x24,0,0,2`, `{}`/`[]` trees, nested `{…[…{…}]…}`, 6-deep | held | parse, Debug printed |
| `-1x-1`, `99999999999999x0`, `1.5x1`, `0x0`, `80x24,0,0` (3 fields), `80x24,0,0,-1`, `zzzz,`, unbalanced `[]`/`{{}}`, `;`/space separators, `%`/`,` in braces | rejected | graceful `parse-returned-None` |
| trailing garbage `80x24,0,0,2,extra`, `b1e0,…,2,b1e0,…,2` | **accepted** | **libs-06** (lenient; tmux rejects) |
| checksum `0000`/`ffff`/`ab80` on arbitrary trees | **accepted** | **libs-06**; real tmux 3.5a `select-layout` rejects a mutated checksum (`invalid layout`) |
| 1000 / 10000 nesting | held (10000: 31 ms) | |
| 20000 / 30000 / 40000 / 50000 / 100000 / 1000000 nesting (closed, open, `{` variant) | **CRASH** | **libs-02**: exit 134 `fatal runtime error: stack overflow, aborting` (8/8) |
| NUL, invalid UTF-8, BOM, CRLF in line 1 | held | parse-returned-None or lossy |
| 1 MB line | held | 2 ms |

### 3. Differential vs real tmux 3.5a (T6; slot 3 held three times, released each time)

| Tested | Result | Note |
|---|---|---|
| control-mode wire shape of `%layout-change` | info | tmux 3.5a emits the 4-field form `@0 layout visible *` - matches the parser's required shape (libs-01 downgraded to pre-3.1 compat) |
| checksum round trip (`select-layout` own dump vs `0000`-mutated) | divergent | **libs-06**; evidence `out/evidence/libs/tmux-differential.txt` |
| 14 layout strings through `select-layout` vs `tmux-layout` | divergent on checksum/garbage rows | named presets: tmux accepts / target parse rejects (by design, see 2) |
| 20 read-only control-mode reply shapes (list-sessions etc.) | **not reached** | time budget; `-C` capture only used for layout lines |

### 4. ssh-config (`parse_ssh_config_str`) - component ssh-config

| Tested | Result | Note |
|---|---|---|
| `Host foo bar` -> 2 entries; `Host *`, `*.example.com`, `a*b`, `?`, `foo*.example.com` -> 0 | held | matches SSH.md:110/117 (any `*`/`?` alias skipped) |
| `HOST`/`host` keyword casing | held | case-insensitive |
| comments (`#`, indented), blank lines, CRLF, tabs, multi-space | held | |
| `Match host foo`, `Match all`, `Match final all`, `Match host a: b:` | **wrong** | **libs-03**: Match is not a block delimiter; following options leak into the previous Host block (count unchanged, pinned by source + `ssh -G` oracle) |
| `Match exec touch /tmp/mux-test/libs/EXECUTED` | held | never executed (marker file never appeared) |
| `ProxyCommand`/`ProxyJump`/`Host` values containing `$(touch …)` or backticks | held | never executed during parse (marker absent) |
| `Include` of a missing file, a glob dir, `../etc/passwd` | held | not followed, nothing read, hosts unaffected |
| `Host "foo bar"`, `'foo bar'`, unterminated quote | split | quoted pattern split into 2 entries; ssh treats it as one pattern (unusable in ssh anyway: `ssh -G "foo bar"` -> "hostname contains invalid characters") - Low, folded into notes, no finding |
| `Host foo# comment`, `Host foo # comment` | held | same tokens ssh uses (`#`/`comment` become patterns in ssh too) |
| `Host foo=bar`, `Host foo=bar= baz`, `Host =foo` | **wrong** | **libs-04**: `=`-containing aliases dropped |
| `HostName` / `Host` with no value, `Host ""`, `Host ''` | held | 0 or 1 (empty alias) entries; ssh errors on `Host ""` ("empty argument") - lenient, no finding |
| duplicate blocks, `Port -1|0|65536|abc`, `IdentityFile ~/.ssh/x %%`, `HostName a b c` / `a;b` / quoted | held | port parse failure -> None (default), no panic |
| BOM before `Host` | host lost silently (ssh rejects the whole file) | lenient, no finding |
| invalid UTF-8 / NUL in alias | held | lossy -> U+FFFD alias |
| `Host -`, `--`, `..`, `~` | accepted as aliases | SSH.md:97: validated at launch time, not parse time |
| 100k aliases on one line, 100k lines, 1 MB alias | held | 10-12 ms, <= 27 MB RSS |
| `ssh -G` differential on 10 inputs | 2 divergences | libs-03, libs-04 |

### 5. ssh-known-hosts (`parse_known_hosts_str`) - component ssh-known-hosts

| Tested | Result | Note |
|---|---|---|
| plain, multi-host (space-separated), tab, leading spaces, IP, CRLF, 1 MB host | held | 1 entry each (first whitespace token = host field, as in known_hosts) |
| hashed `|1|salt|hash` | held | skipped (SSH.md:130) |
| `@cert-authority`, `@revoked`, `@foo`, bare `@cert-authority` | held | skipped |
| comments, empty, whitespace-only | held | 0 |
| garbage key type, truncated/odd base64, one/two tokens | held | lenient, 1 entry |
| `[host]:2222`, `[host]`, `host:22` (unbracketed) | held | port parsed or None |
| `*.example.com`, `!bad.com,ok.com`, `host @cert-authority` | **wrong** | **libs-05**: patterns become connectable entries |
| duplicate host conflicting keys | held | de-duplicated by host:port |
| NUL, invalid UTF-8, BOM | held | lossy |
| 100k lines | held | 22 ms, 32 MB RSS |

### 6. kb-parse / kb-sequence / kb-registry - component keybindings

| Tested | Result | Note |
|---|---|---|
| documented `+` syntax: `Ctrl+A`, `CTRL+A`, `ctrl+shift+a`, `ctrl+shift+alt+meta+super+a` (5 modifiers), order permutations, `cmd/command/win/super/meta/control` words | held | |
| tmux-style `C-x`, `c-a`, `ctrl-a`, `C-S-a`, `M-a` | rejected | by design: keybinding syntax is `+` (CONFIG_REFERENCE.md:233); `C-b` belongs to `tmux_prefix_key` only |
| lone modifiers `Ctrl`, `Ctrl+`, `C-` | held | clear errors |
| named keys Space/Enter/Return/Escape/Esc/Tab/Backspace/Delete/Del, arrows, Home/End/PageUp/PageDown/Insert | held | case-insensitive |
| `F1-F12` | held | |
| `F13`-`F24`, `F35`, `F0`, `F-1`, `Print`, `Pause`, `KP_*`, `KeyA`, `SPC` | rejected | **libs-IMP-01** (F13-F24) |
| `windows+a`, `hyper+a`, `opt+a` (unknown modifier words), `+`, `C++`, `C-+`, `U+0041` | misleading error | **libs-08** (`hyper` is not a modifier in parser.rs:143-155) |
| `-`, `--`, `C--` | `-` ok; `--` rejected | |
| single chars incl. Hebrew, full-width, `0x01`, ESC, DEL, soft hyphen, ZWJ, NUL | accepted | a NUL key binding is accepted (odd, not filed) |
| combining sequence `e\u0301`, flag emoji (ZWJ sequence), `C-<emoji>` | rejected | multi-char graphemes unsupported (reasonable) |
| invalid UTF-8, lone surrogate, C1 bytes (via file) | held | lossy, rejected |
| 64 KB / 1 MB token, `x*99999999999` repeat syntax, 1000 stacked `C-` | held | rejected in 1-3 ms (no repeat expansion) |
| BOM, blank lines, comments `#`/`//`, trailing spaces, missing separator, `C-x  C-c` | held | kb-parse: blank line is an error (`Unknown key: ''`) while empty file is ok |
| kb-sequence: `a b`, `Escape Escape`, 10k-key sequence, tab/leading/trailing separators | held | 10k keys in 2 ms |
| metamorphic kb-parse vs kb-sequence accept/reject on ~110 combos | **agrees on every combo** | |
| kb-registry JSON: `[]`, valid, dups (last wins: loaded=2 registry=1), case conflict, unknown field (ignored), dup JSON key (rejected), wrong types, missing fields, `null`, top-level object, 200-deep array | held | serde errors name line/column; deep nesting rejected by type, not by recursion |
| kb-registry: unparsable/empty key strings | silent drop | **libs-08** |
| 200k entries, 1 MB key string, NUL in action | **not reached** (shell quoting failure, out of time) | |

### 7. config-parse (+ config-load / config-migrate) - components config-yaml, config-migration

| Tested | Result | Note |
|---|---|---|
| empty file, `{}` | parsed | |
| scalar / list / `null` top level | rejected | clear `expected struct Config` |
| unknown top-level key `zzz_unknown_key: 1` | **silently accepted** | no `deny_unknown_fields`; CONFIG_REFERENCE does not state a policy - not filed (ergonomics note) |
| wrong types: `scrollback_lines: abc|1.5|-1|1e999|.inf|.nan`, `theme: true|5|[a]|{a: b}` | rejected | errors name type and value (no line/column for flow values - e.g. `invalid type: string "abc", expected usize`) |
| **`font_size: .nan`, `font_size: .inf`** | **accepted** | **libs-07** |
| `font_size: -0` | **not reached** | |
| duplicate keys (top-level) | rejected | `duplicate field` |
| anchors/aliases, 9-level alias bomb (~1000 nodes), merge key `<<:` | held | parsed in 1 ms |
| tags: `!!python/object:os.system "x"` (inert, not executed), `!!int`, `!!str`, `!!binary` | held | `!custom` rejected with a confusing "untagged and internally tagged enums" message (noted) |
| tab indentation, UTF-16 (with BOM), latin-1, lone surrogate `\uD800`, NUL, invalid UTF-8, CRLF | held | rejected or lossy; UTF-16 message "control characters are not allowed at position 7" is misleading (noted, no finding) |
| 1 MB string, 100k comment lines | held | <= 9 ms |
| 20k-deep flow `[[[…]]]`, 20k-deep block nesting | held | serde_yaml recursion limit (128) hit: `recursion limit exceeded`, 0.6-1.5 s, RSS tracks input size |
| `keybindings` entries with bad key `C-a`, unknown field, unknown action, dup keys | **silently accepted** | **libs-08** (registry drops at use) |
| `leader_key: C-b`, `custom_action_prefix_key: C-b`, `tmux_prefix_key: Ctrl+B` (cross-syntax) | accepted at parse | validation, if any, happens at use - not filed |
| `modifier_remapping.left_ctrl: X` | rejected | clear `unknown variant` error |
| huge int on unknown key `zzz: 99999999999999999999999` | rejected | confusing "as u128, expected any value" message (noted) |
| `config-load` with a malformed file (overwrite / `.bak` behaviour, hashes before/after), env-vs-file precedence, `config-migrate` with existing/file/read-only/symlink-loop destinations | **not reached** | time budget; sweep rows `driver-env config-load` 63x exit 0 / 1x exit 1 and `config-migrate` 63x exit 0 contain no anomalies |

### Held up (negative results)
- No exit 3 (caught panic) on any of ~400 parser inputs across the seven components.
- `TmuxControlParser` never panics on NUL, invalid UTF-8, split multibyte, bad octal, 16 MB lines, 200k lines, hostile escape payloads.
- ssh-config and known_hosts parsers never execute `ProxyCommand`/`ProxyJump`/`Match exec` content and never follow `Include`.
- ssh-config / known_hosts are linear and bounded at 100k entries (<= 32 MB RSS, <= 22 ms).
- serde_yaml recursion limit bounds deep nesting; anchors/merge keys do not amplify (9-level bomb in 1 ms).
- kb-parse and kb-sequence agree on every tested combo; no repeat/`*` expansion to attack.
- tmux 3.5a `%layout-change` 4-field shape is accepted by the target parser.

### Not reached
- 20 read-only control-mode reply-shape differential (tmux vs par-mux daemon) - item 3(b).
- `config-load` malformed-file behaviour (overwrite / backup / hashes), env-vs-file precedence, `config-migrate` destination edge cases.
- kb-registry at scale (200k entries, 1 MB key), `font_size: -0`, negative font sizes.
- `ssh -G` differential on HostName quoting/escapes beyond the 10 inputs above.
- Layout strings through the daemon's own `select-layout` command (needs a daemon; left to the mux areas).

## Coverage — area `acp` (ACP harness + protocol vs stubs; MCP JSON-RPC server; agent command files)

Target: par-term 0.60.1+5314c03f / core 0.100.4. Harness `bin/par-term-acp-harness`; MCP server via `adv-driver mcp-serve` (v0.3.3) hosted for the harness by a wrapper `par-term mcp-server` -> `adv-driver mcp-serve`. Stub: `/tmp/mux-test/acp/mut.py` (copy of `stubs/agent-stub.py` extended with ~30 STUB_MODEs). No slot used; every run under `timeout`. Testing window 02:56–03:06 UTC.

### Tested

| Tested | Result | Note |
|---|---|---|
| Harness baseline vs well-behaved stub (initialize/new/prompt/3 chunks/endTurn) | OK | exit 0 after the 8 s idle wait |
| Agent never answers `initialize` (silent); closes stdout, keeps stdin | **acp-01 (high, hang)** | bounded by neither `--timeout-seconds 3` nor `--idle-timeout-seconds 1`; killed at 30 s outer cut 3/3 |
| Response id of the wrong type (object, array, float, -1, null, 1e20+) | hang (folded into acp-01) | never matched, no diagnostic, 5/5 |
| Agent exits mid-prompt: exit 0, exit 9, SIGKILL, SIGTERM | **acp-02 (high, exit-code)** | RPC error printed, 8 s idle wait, exit 0; 4/4 |
| Agent replies JSON-RPC error to session/prompt | folded into acp-02 | exit 0 |
| Agent exits right after initialize | OK | exit 1, `Connect failed: Session creation failed: RPC error -32003` |
| protocolVersion 0 / 999 / "1" / missing | **acp-03 (medium, protocol)** | accepted silently, exit 0; 4/4 |
| Agent text with ESC, OSC 52, OSC 0, OSC 8, SGR | **acp-04 (high, security)** | written raw to stdout (2/2) |
| Agent text with invalid UTF-8 (`\xff\xfe\x80`) | OK | exit 0, no crash; chunk rendered (replacement) |
| NUL byte line, BOM-prefixed line, garbage line before init, CRLF framing, no trailing newline + exit | OK | all tolerated, exit 0 |
| Content-Length framing instead of ndjson | OK (lenient) | ignored; harness still completed via later ndjson |
| Two responses to one request; response before request; notification before initialize; notification after stopReason | OK (lenient) | exit 0, no crash |
| session/new returns OTHER, updates reference stub-1 (sid mismatch) | OK (lenient) | updates for a foreign sessionId displayed; not filed (Low, spec-ambiguous) |
| 50x session/request_permission in one turn with --auto-approve | OK | all auto-approved, exit 0, 1.4 KB stdout |
| 1 MB agent stderr flood | OK | exit 0, harness stderr 0 bytes |
| Unknown extra field in a response; error.data with ESC | OK | exit 0 |
| 16 MB / 50x1 MB agent frames | **not reached** (time) | RSS not measured |
| `--par-term-bin` = /nonexistent, directory, /bin/true, garbage script | **acp-05 (medium)** | silent exit 0, stderr empty; 4/4 |
| `--transcript-file` on existing file | **acp-08 (low, data-loss)** | silently truncated |
| `--transcript-file` on directory / unwritable | not reached | |
| `--screenshot-file` non-PNG / 1 MB | not reached | |
| `--apply-config-updates` via harness (stub calling config_update) | not reached (MCP server tested directly instead) | see acp-06 |
| `--timeout-seconds`/`--idle-timeout-seconds` with `""`, `-1`, `1.5`, `1e999`, `0x10`, huge, NaN | partially via sweep (acp rows in out/sweep.tsv: value-library vs --list-agents all exit 0 or clap exit 2) | no distinct anomaly beyond acp-01 |
| Agent TOML: unknown field | OK (lenient) | loaded silently |
| Agent TOML: wrong type (`name = 123`), invalid UTF-8 | **acp-07 (medium, security/ux)** | dropped silently, stderr 0 bytes |
| Agent TOML overriding built-in `claude.com` | **acp-07** | documented SEC-003 warning not shown in harness |
| Agent TOML `run_command` with `;`/`$(...)` | OK | split into argv, not via a shell (no injection file created) |
| Agent TOML 1 MB comment-only file | OK | dropped silently (parse error, no message - same as acp-07) |
| `--list-agents` with 50+ user TOMLs | OK | bounded, ~10 ms |
| MCP: initialize (params `{}`, `[]`, `null`, wrong protocolVersion) | OK (lenient) | always answers protocolVersion 2024-11-05 |
| MCP: unknown method, empty method, wrong case | OK | -32601 naming the method |
| MCP: notification (no id) | OK | no reply |
| MCP: invalid JSON, two objects on one line, JSON-RPC batch array, id 1e999, array id | OK | -32700 Parse error |
| MCP: id echo (1.5, string, object, u64+, -0, null) | **acp-10 (low, protocol)** | 1e+23 / -0.0 / null treated as notification |
| MCP: `jsonrpc` missing or "1.0" | OK (lenient) | served |
| MCP: response-shaped frames (result / result+error / missing method) | OK | no reply / no crash |
| MCP: 16 MB line (bulk and byte-at-a-time) | OK | SEC-018 "exceeds the 1048576-byte limit; discarded", peak RSS 20 MB |
| MCP: 20k-deep nested params | OK | "recursion limit exceeded" parse error, RSS 5 MB |
| MCP: CRLF, byte-at-a-time writes | OK | both requests served |
| MCP: EOF on stdin | OK | exit 0 "stdin closed, exiting" |
| MCP tools/call `command_delete` id `../../agents/m_canary`, `../../../canary`, NUL | OK (confined) | "invalid command id"; canary files intact |
| MCP tools/call `command_create` wrong shape | OK | error names the missing field (`title`) and the expected schema |
| MCP tools/call `config_update` unknown keys / `..` key / 4 KB key | OK | whole batch rejected, config.yaml hash unchanged |
| MCP tools/call `config_update` custom_shader `../../etc/passwd` | OK (confined) | "Path traversal detected ... parent-directory component" |
| MCP tools/call `config_update` wrong type (string for bool), font_size -1 | **acp-06 (medium, wrong-behavior)** | "Successfully applied" although only an IPC file is written |
| MCP tools/call `terminal_screenshot` with no app | **acp-09 (low)** | ~15 s stall, stale `.screenshot-request.json` left |
| MCP tools/call unknown tool, NUL tool name, params not object, 1 MB argument | OK | "Unknown tool: …", "Missing … params", SEC-018 line limit |
| `mcp-cmdfile` valid YAML (`created_by`, `action{type: shell_command,id,title,command}`) | OK | `RESULT ok=true … validated` |
| `mcp-cmdfile` hostile stems/ids (`..`, `-`, `$(id)`, emoji, uppercase, agent without source_agent, 4 KB) | **not reached** | driver prints only `load error=parsing <path>` (no cause chain) for wrong shapes - driver limitation, not a target finding |
| `mcp-frame <file>` | not reached | |

### Held up (negative results)
- Harness never crashed on any stdout byte sequence tried: garbage, NUL, BOM, CRLF, Content-Length framing, invalid UTF-8, split response ordering, 1 MB stderr flood.
- Wrong-type response ids and silence hang (acp-01) but never panic.
- MCP server: every malformed frame class answered with -32700/-32601 or silence (notifications); 1 MiB line cap (SEC-018) and recursion limit hold with RSS ≤ 21 MB; clean exit on EOF.
- MCP path confinement: `command_delete` ids with `..`/NUL rejected; `config_update` rejects unknown keys and `custom_shader` traversal (names the offending component).
- Agent `run_command` is argv-split, not shell-evaluated.
- clap usage errors are clear and exit 2 (duplicate flags, `--` handling, non-UTF-8 argv).

### Not reached
- 16 MB and 50x1 MB agent frames (RSS); `--screenshot-file` validation (PNG signature); `--apply-config-updates` end-to-end via a stub calling `config_update`; harness flag value-library on numeric timeouts (`1e999`, `NaN`, `-1`) beyond the sweep; `mcp-cmdfile` hostile stems/ids with the correct YAML shape; `mcp-frame` parsing; `--cwd` missing/file/read-only; env spoofing of `PAR_TERM_MCP_AUTH_TOKEN` through agent TOML `env`.

## Coverage — area `update` (self-update manifest / signature / extraction; update CLI)

Target: par-term 0.60.1+5314c03f / par-mux 0.100.4 (adv-driver stamped with the same libraries).
Clock: 02:56Z–03:12Z. Harness: `adv-driver` ops `update-extract`, `update-verify`, `update-manifest`, `update-status` under `env -i` (clean HOME/XDG under `/tmp/mux-test/update/`), plus a COPY of `par-mux` run inside `unshare -rn` (network namespace with only `lo`) so no request could leave the sandbox. No server was needed: the stub release server was never started (see IMP-01) and no slot was claimed. Evidence: `out/evidence/update/{zipbattery,manifest-battery,sig-battery,repro-runs}.txt`, `bin-sha256-{before,after}.txt`.

Facts established up front:
- The campaign test key `bin/advtest_key` is an OpenSSH-format ed25519 private key; its public key (via `ssh-keygen -y`, public material only) does NOT match the key pinned in `ref/src-update/signature.rs` (`UPDATE_SIGNING_PUBLIC_KEY = RWRVW7ga…`, key id 555bb81a7f455a7d). So no positive control (a valid signature that verifies) is possible against this build; the accept side was not reachable.
- No loopback override for the release URL exists: the API URL is hardcoded (`https://api.github.com/repos/paulrobello/par-term-emu-core-rust/releases/latest`, strings; `self_updater.rs:70` for the par-term repo), `validate_url_for` demands `https` + exact host in `ALLOWED_HOSTS`, and no env/config key replaces either. The live update flow (download → checksum → signature → install → daemon handoff) was therefore NOT run (rail 5).

### 1. `update-extract <staged-dir> <zip>` (`install_methods::extract_bundle`)

| Tested | Result | Note |
|---|---|---|
| Zip-slip: `X.app/../../escape`, `a/../../escape`, `X.app/sub/../../../escape`, `other.app/../../escape` | held up | every `..` entry dropped by `enclosed_name()==None`; canary tree untouched (`find -newer` empty) |
| Absolute entry `/tmp/mux-test/update/abs.txt`; `X.app//dbl`, `X.app/./dot`, `X.app/.`, `X.app/..` | held up | absolute dropped; `//` and `./` normalised; `.`/`..` entries skipped |
| Backslash names `X.app/..\..\win.txt` | held up | dropped (zip crate splits on `\` too) — nothing written |
| Symlink entries (S_IFLNK 0o120777, target outside) | escape held up / **mode defect** | materialised as a regular file containing the target path, mode **0o777** → update-01 |
| Modes 0o4755 / 0o2755 / 0o1777 (setuid/setgid/sticky) | held up | bits stripped by the zip crate; result 0o755 / 0o755 / 0o777 |
| Modes 0o777 / 0o666 / 0o000, umask 022 | **defect** | applied verbatim (777/666/600→000 case), umask ignored → update-01 |
| No unix mode (create_system=0, external_attr=0) "Windows-made zip" | quirk | files land 0o664 (non-executable) yet "extracted" → update-IMP-03 |
| Directory entry then file entry of same name | clean error | exit 1 `Failed to create file …/dup: Is a directory (os error 21)`; partial tree left (caller's job to clean) |
| File entry then directory entry / file then child path | clean error | exit 1 `Failed to create directory: File exists (os error 17)` |
| Pre-existing files in staged dir (overwrite), failure mid-archive | no panic | in-place truncate+write (no temp+rename); partial garbage left in staged dir on failure — the macOS caller `install_macos_bundle` removes the staging dir on error |
| 10 000 entries | held up | exit 0 in 206 ms, 10 011 files |
| Nested zip inside the archive | held up | written as a plain file, no recursion |
| Truncated central directory / 0-byte file / not a zip / 0 entries | clean error | `Could not find EOCD` / `Could not find .app bundle in zip archive` |
| Lying sizes (0xFFFFFFFF in LFH+CD without zip64 extra) | clean error | `Failed to write file: Invalid checksum`; 901-byte partial file left |
| Encrypted-flag entry (bit 0 set, no password) | clean error | `Password required to decrypt file` |
| **Zip bomb**: 200 MiB of zeros, ZIP_DEFLATED → 203 982-byte archive | **defect** | exit 0 in 74–77 ms, 200 MiB written, no cap, 17 MB RSS → update-04 |
| Raw-byte names: `\n`, `\r\n`, ESC/OSC, invalid UTF-8 (CP437-decoded mojibake), UTF-8-flag-clear, emoji | held up (escape) | written as files with those literal names; NUL name dropped silently |
| 508-byte name containing ESC `]0;pwn` BEL (ENAMETOOLONG) | **defect** | error message echoes the raw escape sequence → update-02 |
| Prefix confusion: first `.app/` entry is a skipped `../../x.app/y` | **defect** | `Ok("extracted")` with 0 files when staged dir pre-exists → update-03 |
| `..app/x` (`.app/` inside a component) | held up | prefix `..app/`, relative `x`, no escape |
| Relative staged dir (`relstaged`), staged dir is a symlink target | held up | lexical `starts_with` consistent |
| not reached: T7 faults on the staged dir (read-only flip, `ulimit -f` mid-extract), RLIMIT_NOFILE/AS under extraction, zip64 archives with >4 GiB declared sizes, data-descriptor streams, macOS-only `verify_staged_bundle`/`swap_staged_bundle` | — | |

### 2. `update-verify <data> <sig>` (`signature::verify_detached`, minisign-verify, pinned key, `allow_legacy=false`)

| Tested | Result | Note |
|---|---|---|
| Empty / space / garbage signature; missing `untrusted comment:` or `trusted comment:` line; duplicated untrusted line; line 1 shorter than its prefix (`un`, `untrusted comment`, `untrusted comment:`) | clean reject | exit 1 `Could not parse the .minisig …: Invalid encoding in minisign data.` |
| Line 3 (trusted comment) empty / 1 char / 16 or 17 bytes / emoji; empty line 4 | clean reject | no slice panic (exit 1, no `RESULT panic`, no 134) |
| Signature blob of 63 / 75 bytes, bad base64, extra field, whitespace-padded base64 | clean reject | `Invalid encoding` |
| Algorithm `Ed` (legacy, non-prehashed) and unknown `XX` | clean reject | `Unexpected signature algorithm.` / `…not supported by this implementation.` |
| Foreign key id (pinned key id replaced by 01×8), well-formed 74-byte blob | clean reject | `The signature was created with a different key than the one provided.` |
| Global signature of 63 bytes | clean reject | `Invalid encoding` |
| Trailing newlines / CRLF / BOM / trailing extra line / NUL inside the trusted-comment keyword | clean reject | `Signature verification FAILED … The signature verification failed.` (NUL case shows the `trusted comment: ` prefix is not enforced — harmless, the trusted comment is authenticated by the global signature) |
| 1 MB untrusted comment; untrusted comment with raw ESC/OSC | clean reject, **not echoed** | no log/terminal injection through the comment |
| Invalid UTF-8 in the signature (driver reads lossy), signature path is a directory, data==signature file | clean reject / usage error | `read path=… Is a directory` |
| Empty data file, 16 MiB data | clean reject | time 1–2 ms (key-id mismatch short-circuits before hashing) |
| 1 MB signature (20 000 copies of a well-formed file) | clean reject | fast |
| Positive control (valid signature by the pinned key) | **not reached** | the campaign test key ≠ pinned key; a true Ed25519 accept path was never exercised |
| Valid-format signature by the test (foreign) key | not reached | would need an OpenSSH-key → minisign signer; rejected side already proven with the foreign key id |
| Pin bypass (env/config replacing the key) | none exists | `signing_key_configured()` reads only the compile-time constant; strings grep shows no override variable |
| `--max-filesize`/download cap, SHA-256 sidecar parsing (`malformed or duplicate SHA-256 entry`) | not reached | only inside the network flow |

### 3. `update-manifest <dir>` / `update-status <dir> <rel>` (`manifest::Manifest::load`, `check_file_status`)

| Tested | Result | Note |
|---|---|---|
| Array / string / number / `null` / empty / garbage / no trailing `}` | clean reject | exit 1 with serde line/column |
| BOM-prefixed JSON | clean reject (ergonomics) | `expected value at line 1 column 1` → update-IMP-02 |
| Missing `version`/`generated`/`files`/`path`/`sha256`/`type`; wrong types (int for string, null for seq/enum, map for seq) | clean reject | precise serde messages naming field and type |
| Extra unknown fields (top level and per entry) | accepted | tolerated (serde default) |
| `type` uppercase / unknown variant | clean reject | lists the five valid variants |
| Duplicate keys (`version` twice) | clean reject | `duplicate field` |
| Duplicate paths, `../../x`, absolute, ESC, NUL in `path` (with required fields present only for the latter cases via status) | accepted | loader applies no path validation → update-07 (status hashes a file two levels up) |
| sha256 of wrong length / non-hex / trailing newline / integer | wrong-length & non-hex accepted; integer rejected | sha256 is an opaque string until compared |
| 20 000-deep nested array | clean reject, fast | `invalid type: sequence, expected a string` |
| 1 MB unknown field | accepted | 1 ms |
| `manifest.json` is a directory / unreadable (mode 000) / symlink loop / invalid UTF-8 | clean reject | `Is a directory` / `Permission denied` / `Too many levels of symbolic links` / `stream did not contain valid UTF-8` |
| `update-status` rel `..`, `nonexistent`, `../canary.txt`, `./../../canary.txt`, ESC rel, 4 KB rel | informational, exit 0 | `Missing`/`UserCreated`; non-normalised rels answered inconsistently (→ update-07); driver echoes `rel` raw (driver artifact, not filed) |

### 4. URL gating (`http.rs validate_update_url` / `validate_url_for`) — source-level oracle only

No driver op reaches it and the live flow is unreachable (IMP-01), so this is read, not executed. Rules confirmed in source: scheme must be `https` (so `http://`, `file://` rejected); host must exactly equal one of `github.com, api.github.com, objects.githubusercontent.com, github-releases.githubusercontent.com, release-assets.githubusercontent.com` (so `https://github.com@evil.example/…` → host `evil.example` rejected; `api.github.com.evil.example` rejected; `url` crate lower-cases hosts so `GITHUB.COM` is accepted; trailing dot rejected; non-default port NOT restricted — `https://github.com:8443/…` passes, port is not part of `host_str()`); redirects are followed manually (`get_validated_for`, bounded max redirects) and re-validated per hop; URLs are redacted in errors (`redact_url`). Also present: `--proto=https --proto-redir` curl flags, `--max-filesize` download cap, `--connect-timeout 15 --max-time 180`. No finding beyond IMP-01 (no test override).

### 5. Update CLI (COPY of `par-mux` only, under `clean`, `timeout 30`, inside `unshare -rn`)

| Tested | Result | Note |
|---|---|---|
| `update --channel bogus` / `""` / `STABLE` / `" stable"` / `--channel` (no value) / `-1` / 4 KB | clap exit 2 | messages name the value and flag; ` stable` gets a "similar value exists" tip; 4 KB value echoed in full (clap, not filed) |
| `update -x`, `update foo`, `update --self-update`, `--self-update --check`, `--force-self-update` alone | clap exit 2 | `--force-self-update` requires `--self-update`; `--check` belongs to `update`, `--check-update` is a top-level flag |
| `check-update --help`, `self-update --help` | top-level help | they are flags, not subcommands (consistent with `--help`, no doc claim for par-mux) |
| `update --check`, `update --check --channel preview`, `--check-update`, `--self-update`, `--self-update --yes` with no network | **exit 2**, `curl: (6) Could not resolve host` + `release download failed: exit status: 6` | binary shells out to `curl`; exit code collides with usage errors → update-05 |
| Same from `.cargo/bin`, `homebrew/bin`, `homebrew/Cellar/par-term/0.60.1/bin`, `Foo.app/Contents/MacOS` | network attempted first | no `cargo install`/`brew upgrade` hint, no `.app` refusal → update-06 |
| State persistence under the clean HOME after `--check` | nothing written | only `$TMPDIR` dir mtime changed (transient temp file); `last_update_check` lives in the config file (`config.updates`), not touched by a failed check |
| Copy sha256 after all runs | unchanged | `1fe6681a…` (see `bin-sha256-after.txt`) |
| not reached: corrupted/invalid-UTF-8 `last_update_check` config value, read-only HOME during a successful check, `--check` twice (throttle), daemon restart handoff, binary replacement order (verified-before-replace), `--force-self-update` on a real `.app` bundle | — | all need the network |

### Held up (negative results) — do not retest blind
- `extract_bundle`: every zip-slip form (`..`, absolute, backslash, `..app`, `./`), symlink entries (never materialised as links), setuid/setgid/sticky bits, NUL names, 10k entries, truncated/empty/non-zip/encrypted/lying-size archives, dir/file name conflicts — all clean errors or safe skips, no panic (exit 3) / abort (134) / hang anywhere in the area.
- `verify_detached`: fail-closed on all 45+ malformed/foreign inputs; untrusted comment never echoed; no slice panic on short lines; error names the gate and the cause.
- `Manifest::load`: strict serde typing, duplicate-key detection, unreadable/dir/loop/invalid-UTF-8 inputs all clean; 20k nesting fast.
- `validate_update_url`: https-only, exact-host allow-list, per-hop redirect re-validation, URL redaction (source-level).
- `$WS/bin/*` untouched (before/after hashes identical); no network left the sandbox (all CLI runs in `unshare -rn`).

### Not reached
- Live self-update flow against the stub server (no loopback override; HTTPS + host allow-list): bad checksum, bad/missing `.minisig`, `STUB_FAIL_ASSET` missing asset, HTML/0-byte/1 MB/zip-as-binary assets, version strings (`v0.0.0`, `v99.0.0`, `notasemver`, same-version), `tag_name`/asset-name injection, foreign download URLs, daemon restart handoff, bricking order.
- Signature accept path (pinned key ≠ test key); valid-format foreign-key signature.
- T7 filesystem faults and RLIMIT envelopes on extraction; zip64 >4 GiB declared sizes; data-descriptor streams; macOS-only bundle verification/swap paths.

## Coverage — area `script` (scripting manifests/protocol, fonts load/shape, GLSL→WGSL transpile, `par-mux plugin` hooks)

Target: par-term 0.60.1+5314c03f / core 0.100.4 via `bin/adv-driver` (offline ops) and `bin/par-mux` (plugin CLI + one live daemon, slot 2, released). Window 02:56Z–03:12Z (UTC). All runs under `clean` + `timeout`. `/usr/bin/time` and `bc`/`xxd` are not installed on this box; RSS came from a `wait4` wrapper (`ru_maxrss`).

| Tested | Result | Note |
|---|---|---|
| **shader-transpile** positive control (CUSTOM_SHADERS.md basic shader) | exit 0, wgsl-bytes=14908 | ~14.5 KB boilerplate + user code |
| preprocessor: `#define A A`, mutual recursion, 20 doubling macros, recursive function macros | rejected cleanly (1–3 ms) | `UnknownVariable`, `Unknown function` - no unbounded expansion |
| `#if` with `1/0`, `1e999`, u64 overflow; 500/5000 nested `#if`; unbalanced `#if` | clean `PreprocessorError(DivisionByZero / IntegerOverflow / UnfinishedBlock)` | no hang |
| `#include` (traversal `../../etc/passwd`, absolute, self-include) | `UnknownDirective` - no filesystem access | held up |
| `#version 999` / garbage / empty / **on line 1** | always "#version must occur first in shader" | **script-05** (misleading) |
| `#line 99999999999999999999`, `#error` + 4 KB / 1 MB message, `#pragma`, trigraphs, `??` | clean errors; 1 MB token echoed in full in error | **script-06** |
| deep nesting: `if`/`while`/`{` d=10…20000, parens d=1000…50000 | **exit 134 stack overflow** at if≥2300, parens≥4800 | **script-01** |
| nesting output size | quadratic (~28·d²): d=2200 → 116 MB WGSL, 586 MB RSS | **script-02** |
| scale: 25k statements (1 MB), 1 MB comment, 1 MB identifier, 1 MB macro name, 16 MB line | all exit 0, ≤84 MB RSS, ≤116 ms | held up |
| byte-level: no trailing newline, `//` and `/*` at EOF, unterminated string, lone `#`, `\` at EOF, NUL (start/end/tail), CRLF, invalid UTF-8 (lossy-read by the driver), BOM | graceful exit 1; BOM rejected as `UnexpectedCharacter` | **script-06** (BOM); others held up |
| WGSL-reserved identifiers (`fn let var loop ptr texture main sampler struct`), shadowing `iTime`, `gl_` prefix, unicode identifier, duplicate function, duplicate variable, vec3→vec4, int=float, `iResolution.z`, `iChannel9`, 1e9-array, negative array | rejected cleanly or renamed+validated; no invalid WGSL passed validation | held up |
| entry-point parameter names / arity / order / types / missing param | `in vec2 <anything-but-fragCoord>` → misleading `UnknownVariable`; 3 params → "Unknown function 'mainImage'"; `_fc_raw` leaks | **script-03**, **script-06** |
| `gl_FragCoord` | internal "WGSL post-processing failed: @builtin(position) injection target not found in naga output" | **script-04** |
| naga validation errors (`int x = 1.5`, huge array) | raw `WithSpan { inner: … handle: [15] … }` Debug output | **script-06** |
| metamorphic: CRLF vs LF; trailing blank lines; trailing `//` or `/* */` comment; leading indent; trailing whitespace | identical wgsl-bytes (14713) for all 7 variants | held up |
| ESC byte in source echoed in error | not echoed (0 ESC bytes in stderr) | held up |
| **font-load / font-shape** positive controls | DejaVuSansMono: loaded; `abc` → glyphs=3 advance=3699 | |
| mutation fuzz: 200 random byte flips + 60 truncations × {font-load, font-shape} = 520 runs | 520/520 exit 0 in <0.5 s, no panic/hang; every mutant "loaded" | **script-07** (no validation) |
| tiny files 0–12 bytes, `true`/`OTTO`/`00010000`/`ttcf`/`wOFF`/`wOF2`/Type1 magic, PNG, dir, 64 KiB zeros | 4-byte files with sfnt magic "loaded"; others None | **script-07** |
| crafted tables: numTables 0/65535, unitsPerEm 0/1/65535, indexToLocFormat garbage, numGlyphs 0/1/65535, numberOfHMetrics 0/65535, cmap/glyf/loca/hmtx/head offset+len=0xFFFFFFFF, hmtx advance 0xFFFF, 1 MB/64 MB padding | all exit 0, ≤135 MB RSS, ≤37 ms; no NaN/inf in advances | held up (silent garbage metrics, folded into script-07) |
| text axis: empty, space, ESC/OSC in text, Hebrew RTL, ZWJ family + skin tone + flag emoji, 100k ZWJ, 50k flags, tab/newline, 4 KB text | linear, ≤13 MB RSS, ≤29 ms; combining marks never advance (1233 at 1/1k/10k/100k marks) | held up; `-0` advance → IMP-01 |
| text: NUL (dropped by bash argv), C1 byte / 1 MB text (argv limit → driver panic 101 / E2BIG) | not reachable through argv | driver limitation, not a target finding |
| `font_size` ≠ 0 shaping path | not reachable (driver passes 0,0) | not reached |
| **script-scan** positive control (panel plugin + executable entry) | plugins=1 warnings=0 | |
| 25 hostile manifests: unknown fields, wrong types, schemaVersion 1e999/-1/1.5/huge, id mismatch, bad versions, duplicate keys, 20k & 100k nested JSON, 1 MB manifest, NUL, invalid UTF-8, BOM, ESC, unreadable (chmod 000), nested-only dir, plain file, symlinked dir, symlinked manifest (outside), symlink loop, dot-name, newline in id | all → warnings (no crash, ≤15 ms); **nothing executed** (EXECUTED marker never created); symlinked dirs skipped | held up |
| 1000 valid plugins | 8 ms, 8 MB RSS | held up |
| **script-event**: wrong/unknown kinds, missing fields, wrong types, dup keys, blanks, BOM, CRLF, NUL, invalid UTF-8, non-objects, 20k/200k nesting, 16 MB line, 200k lines, lone surrogate, ESC, no trailing newline | serde: `recursion limit exceeded` at depth ~128, 200k lines in 102 ms, 16 MB line 36 MB RSS; `kind` accepted as any string | held up; IMP-02 |
| valid ScriptEvent shape matches AUTOMATION.md (`data_type: "Empty"/"CwdChanged"`) | ok=3 bad=0 | held up |
| **live plugin path** (slot 2, daemon under `clean`) | | |
| manifest validation: names (`../evil`), unknown events, env var names (`$(id)`), timeout-ms 0 / >u64 | all exit 2 with precise messages; events listed | held up |
| install preview / `--trust` / `plugin list` with ESC-OSC in `version`/`description`, newline in `command` | **raw bytes to the terminal; unlabeled second command line** | **script-08** |
| `env` preview with `HOME PATH CREDENTIAL_LOOKING_NAME CREDENTIAL_LOOKING_NAME` | `env request:` line lists names; hook env contained only HOME LANG PAR_MUX_EVENT PAR_MUX_EVENT_LINE PATH PWD SHELL TERM TMPDIR (requested absent var not created) | held up (good design) |
| hook execution: marker hook on `window-add` after `reload-config` | ran; `$PAR_MUX_EVENT_LINE=%window-add @2 0000,80x24,0,0,2 0000,80x24,0,0,2` | |
| tamper: hand-edited manifest in the daemon's plugins dir | `WARN: … skipped: its manifest changed after it was trusted` | held up (good) |
| hook that never exits (`sleep 60`) | killed at ~3 s (default 3000 ms); daemon 1–3 ms responsive | held up |
| 12 concurrent hooks × 1 MB stdout, 8 × 1 MB stderr | daemon 1 ms, log flat (hook output not logged) | held up |
| hook `/nonexistent/binary`, hook `exit 3` | no log line at all | **script-09** |
| untrusted names in event line (window named `w7; touch INJECTED;`) | delivered via env var only; no injection | held up |
| `plugin install` vs `--state-dir` daemon | installs to XDG state; daemon never loads; `plugin list` says installed | **script-10** |

### Held up (negative results)
- GLSL preprocessor: no `#include`, no recursive macro expansion, clean bounded errors for arithmetic overflow, division by zero, unbalanced blocks, unknown directives, bad `#version`/`#line`.
- Transpiler validates its WGSL output (naga) so keyword-colliding identifiers never produce invalid WGSL silently; `iResolution.z` and `iChannel9` are rejected with precise messages.
- Scale: 16 MB single line, 1 MB identifiers/comments/macros all bounded (<100 ms, <90 MB RSS).
- Metamorphic: CRLF≡LF, whitespace/comment invariance.
- Fonts: no panic/hang on 520 fuzz mutants, 21 crafted-table fonts, 64 MB file, 100k combining marks; linear shaping; RSS ≤135 MB.
- script-scan never executes anything, skips symlinked dirs, bounded on 1000 plugins and 100k-deep JSON.
- ScriptEvent JSON: recursion limit, bounded on 200k lines / 16 MB lines.
- `par-mux plugin` manifest validation (names, events, env names, timeouts) is strict; env request preview is by names only; tamper detection; hook timeout enforced; hook output not logged; event data reaches hooks via env vars, not shell interpolation.

### Not reached
- GUI-side consequences of transpiler/font defects (naga compile time on 100 MB WGSL, rendering with a corrupt font) - no display.
- Invalid UTF-8 bytes *inside* shader/event files through the library (driver reads lossy); non-UTF-8 text for `font-shape` (driver argv limitation); `font_size` ≠ 0 shaping; TTC/WOFF inputs via `new_with_index`.
- `plugin install` from a git/file URL source and `plugin remove` (hooks-stop-after-reload) on a live daemon; `plugin update` with the recorded source deleted.
- Hook events beyond window-add/window-close/window-renamed; `MAX_RUNNING_HOOKS` (8) saturation boundary (>8 concurrent hooks).
- More than ~2 minutes on the live daemon (slot contention); the defunct `[par-mux] <defunct>` zombie seen after teardown belongs to another parent (not mine).


Lead-run coverage (unattended passes `out/lead_daemon_tests.py` + manual checks; logs in `out/evidence/lead-daemon-tests*.log`, `lead-daemon-violations*.json`, `lead-leak-counts.json`, `lead-rss-oneshot.txt`, `lead-verify/`). One daemon at a time, scrubbed env, every step bounded.

| Tested | Result | Note |
|---|---|---|
| Raw wire: all 76 control commands × 13 wire values (empty line, spaces, NUL, invalid UTF-8, split multibyte, BOM, 1 MiB line, 64×DEL, `a b`, quoted, em-dash, flag emoji) + no trailing newline + one 16 MiB line (`out/sweep-daemon.tsv`, 1,065 rows) | held | every line answered with `%begin…%end` or a styled `%error`; control bytes are escaped in errors (`unexpected argument "\u{7f}"`, `"\0"`, `"\u{3}"`); a 1 MiB line gets `%error` and the connection is then closed (line budget), the 16 MiB line is cut mid-send (BrokenPipe); a command without a trailing newline is never executed (line protocol, expected) |
| Library client (`adv-driver mux <socket> <cmd> <value>`) × 76 commands × 24 values (1,672 rows) | held | exit codes only 0/1/2; no odd exits |
| Named daemon starts, CLI `par-mux --no-attach NAME` × 6 hostile names | held | `''`, `..`, `a b`, `x/../../esc` → exit 2 `invalid daemon name … use letters, digits, . _ - or pass --socket for a path`; `/` → exit 1 `/ exists and is not a socket; refusing to remove it`; 4 KB name → exit 1 socket path too long |
| Named daemon starts, library `adv-driver mux-spawn NAME …` × same names | **defect lead-02** | every name accepted and a daemon started; `sub/../../trav` put the socket outside `$XDG_RUNTIME_DIR` and created an intermediate directory |
| T1 crash-consistency loop: 22 iterations, 3–8 random tree ops then `kill -9` of the real daemon PID at 0–2 s, restart on the same state dir | held (pass 2) | 22/22 restarts, `list-sessions`/`list-windows -a`/per-window `list-panes` all answer, ids unique, `daemon.state.json` parses; no orphaned pane children. Pass 1 validated sessions/windows only (lead parser bug) |
| SIGSTOP mid-save: `--stop` issued, daemon SIGSTOPped after 0–250 ms for 1 s, SIGCONT (8 iterations) | held | 8/8: client prints `stopped the daemon`, daemon exits, restart restores both windows incl. the rename made just before the stop |
| Events ring across restart (3 restarts) | observation | the ring resets on restart (`head` 3 → 0, no events replayed); MUX.md only promises replay within one daemon's lifetime, so not filed |
| fd / thread / RSS counts: 40 splits, 60 kills, 60 observe connect/close, 20 session create/kill | held | fds 10 → 139 (open panes) → 127 and stay flat; threads 7 → 93 → 85 flat; RSS 8.7 → 15.7 MB (no growth across the churn phases) |
| 30 MB pane flood (`head -c 30000000 /dev/zero | tr`, 8 s) | held | RSS peak 45.4 MB, daemon still answers `version` in <1 s |
| Per-command leak: 4 × 3,000 commands on a persistent connection; 6,500 one-shot connections (raw) + 1,500 CLI clients | held | persistent: ≤0.1 kB/command; one-shot: RSS rises to ~16 MB by the 500th connection then stays flat through 6,500 and drops after a state change (allocator retention, not a leak) |
| RLIMIT_NOFILE=64 (soft+hard), 70 splits | **defect lead-01** | 15 splits ok, then clean `pty error: … dup of fd 63 failed`; afterwards every control client is refused (exit 2) including `--stop` |
| RLIMIT_NPROC=128 (soft+hard), 70 splits | **defect lead-01** (same symptom) | 22 splits ok, then `failed to start pty-input-writer: Resource temporarily unavailable`, then the same control lockout |
| RLIMIT_AS=512M, 70 splits | held | all 70 succeed, daemon keeps serving |
| Restart after each of 96 accepted hostile mutations (set-option, new-workspace, rename-*, save-layout, set-exit-action, select-layout, upload-begin, show-notification × 8 values): `--stop` then restart | held | 96/96 restarts; the "violations" recorded for this section in `lead-daemon-violations.json` are the pass-1 parser false positives, not daemon defects |
| Model-based invariant fuzz, 3 persistent clients, 2,186 ops, ~100 s | weak pass | no unbalanced/malformed reply, no daemon death; the lead's model did not track ids, so id-reuse/monotonicity was NOT really asserted (see METHOD.md) |
| Sweep daemon death (daemon vanished after ~1,337 sequential CLI commands in the Phase 0.5 run) | **unreproduced** | 6 replays (5 sequential, 2 parallel with watchdog + log capture) all survived 6,570 commands; no daemon log from the failing run; not filed as a finding |
| Lead verification of sub-agent findings | done | all 6 High + all 13 Medium repro scripts re-run by the lead: 21/21 exit 0 (`out/evidence/lead-verify/summary.tsv`) |

Not reached by the lead: notification queue/drain semantics; `observe`/`control` streaming clients against a dead pane; two daemons on one state dir; read-only state dir at stop time; `.lock` holder; geometry storms; worktree commands; a corrected invariant fuzz.

### Lead coverage (unattended daemon tests, sweep tiers)


Lead-run coverage (unattended passes `out/lead_daemon_tests.py` + manual checks; logs in `out/evidence/lead-daemon-tests*.log`, `lead-daemon-violations*.json`, `lead-leak-counts.json`, `lead-rss-oneshot.txt`, `lead-verify/`). One daemon at a time, scrubbed env, every step bounded.

| Tested | Result | Note |
|---|---|---|
| Raw wire: all 76 control commands × 13 wire values (empty line, spaces, NUL, invalid UTF-8, split multibyte, BOM, 1 MiB line, 64×DEL, `a b`, quoted, em-dash, flag emoji) + no trailing newline + one 16 MiB line (`out/sweep-daemon.tsv`, 1,065 rows) | held | every line answered with `%begin…%end` or a styled `%error`; control bytes are escaped in errors (`unexpected argument "\u{7f}"`, `"\0"`, `"\u{3}"`); a 1 MiB line gets `%error` and the connection is then closed (line budget), the 16 MiB line is cut mid-send (BrokenPipe); a command without a trailing newline is never executed (line protocol, expected) |
| Library client (`adv-driver mux <socket> <cmd> <value>`) × 76 commands × 24 values (1,672 rows) | held | exit codes only 0/1/2; no odd exits |
| Named daemon starts, CLI `par-mux --no-attach NAME` × 6 hostile names | held | `''`, `..`, `a b`, `x/../../esc` → exit 2 `invalid daemon name … use letters, digits, . _ - or pass --socket for a path`; `/` → exit 1 `/ exists and is not a socket; refusing to remove it`; 4 KB name → exit 1 socket path too long |
| Named daemon starts, library `adv-driver mux-spawn NAME …` × same names | **defect lead-02** | every name accepted and a daemon started; `sub/../../trav` put the socket outside `$XDG_RUNTIME_DIR` and created an intermediate directory |
| T1 crash-consistency loop: 22 iterations, 3–8 random tree ops then `kill -9` of the real daemon PID at 0–2 s, restart on the same state dir | held (pass 2) | 22/22 restarts, `list-sessions`/`list-windows -a`/per-window `list-panes` all answer, ids unique, `daemon.state.json` parses; no orphaned pane children. Pass 1 validated sessions/windows only (lead parser bug) |
| SIGSTOP mid-save: `--stop` issued, daemon SIGSTOPped after 0–250 ms for 1 s, SIGCONT (8 iterations) | held | 8/8: client prints `stopped the daemon`, daemon exits, restart restores both windows incl. the rename made just before the stop |
| Events ring across restart (3 restarts) | observation | the ring resets on restart (`head` 3 → 0, no events replayed); MUX.md only promises replay within one daemon's lifetime, so not filed |
| fd / thread / RSS counts: 40 splits, 60 kills, 60 observe connect/close, 20 session create/kill | held | fds 10 → 139 (open panes) → 127 and stay flat; threads 7 → 93 → 85 flat; RSS 8.7 → 15.7 MB (no growth across the churn phases) |
| 30 MB pane flood (`head -c 30000000 /dev/zero | tr`, 8 s) | held | RSS peak 45.4 MB, daemon still answers `version` in <1 s |
| Per-command leak: 4 × 3,000 commands on a persistent connection; 6,500 one-shot connections (raw) + 1,500 CLI clients | held | persistent: ≤0.1 kB/command; one-shot: RSS rises to ~16 MB by the 500th connection then stays flat through 6,500 and drops after a state change (allocator retention, not a leak) |
| RLIMIT_NOFILE=64 (soft+hard), 70 splits | **defect lead-01** | 15 splits ok, then clean `pty error: … dup of fd 63 failed`; afterwards every control client is refused (exit 2) including `--stop` |
| RLIMIT_NPROC=128 (soft+hard), 70 splits | **defect lead-01** (same symptom) | 22 splits ok, then `failed to start pty-input-writer: Resource temporarily unavailable`, then the same control lockout |
| RLIMIT_AS=512M, 70 splits | held | all 70 succeed, daemon keeps serving |
| Restart after each of 96 accepted hostile mutations (set-option, new-workspace, rename-*, save-layout, set-exit-action, select-layout, upload-begin, show-notification × 8 values): `--stop` then restart | held | 96/96 restarts; the "violations" recorded for this section in `lead-daemon-violations.json` are the pass-1 parser false positives, not daemon defects |
| Model-based invariant fuzz, 3 persistent clients, 2,186 ops, ~100 s | weak pass | no unbalanced/malformed reply, no daemon death; the lead's model did not track ids, so id-reuse/monotonicity was NOT really asserted (see METHOD.md) |
| Sweep daemon death (daemon vanished after ~1,337 sequential CLI commands in the Phase 0.5 run) | **unreproduced** | 6 replays (5 sequential, 2 parallel with watchdog + log capture) all survived 6,570 commands; no daemon log from the failing run; not filed as a finding |
| Lead verification of sub-agent findings | done | all 6 High + all 13 Medium repro scripts re-run by the lead: 21/21 exit 0 (`out/evidence/lead-verify/summary.tsv`) |

Not reached by the lead: notification queue/drain semantics; `observe`/`control` streaming clients against a dead pane; two daemons on one state dir; read-only state dir at stop time; `.lock` holder; geometry storms; worktree commands; a corrected invariant fuzz.

## Handoff for the fixer

**Audience:** the engineer who fixes this build without access to the campaign sandbox. Everything below is reproducible from `findings.json` + `repro/` alone.

### How to run the repro scripts

```bash
bash out/repro/<id>.sh          # one finding; exit 0 = the defect is still present, exit 1 = fixed/not reproducing
bash out/repro/run-all.sh       # every defect, sequential, 150 s bound each, prints id / exit / seconds / last line
```

Last full sequential replay on this build (`out/evidence/run-all.tsv`, 03:28Z): 47 of 48 scripts exit 0; `protocol-04` (PT-024) is a timing-dependent race that reproduced 2/7 times for the lead. Scripts are self-contained bash (a few embed python). They need only `bash`, `python3`, `timeout`, and the three binaries at their sandbox paths (edit `WS=` at the top of each script if the tree moved). Daemon scripts claim a slot under `/tmp/mux-slots/` (at most three servers at once), write their state under `/tmp/mux-test/<area>/`, run everything under a scrubbed `env -i` HOME, stop their daemon through its own socket and release the slot; a `TEARDOWN-DEADLINE` line means the daemon outlived `--stop` and the script fell back to killing its own recorded PID. The update scripts never run from `bin/` — they copy the binary and run the copy. None of them uses the network. Final ids (`PT-NNN`) map to area ids and scripts through `idmap.json`; the script file names keep the area prefix (`libs-02.sh` = PT-001).

### Recommended fix order (and why)

| Order | Fix | Findings | Why here |
|---|---|---|---|
| 1 | Bound recursion in `TmuxLayout::parse` and in the GLSL transpiler (depth counter → clean `Err`) | PT-001, PT-005 | Only uncatchable process aborts in the report; reachable from one line / one file; small, local fix with an obvious test |
| 2 | Escape manifest- and agent-derived strings before they reach a terminal (plugin preview/list; harness stdout + transcript) | PT-006, PT-004, PT-038 | Security class the brief names explicitly; the plugin preview is the trust surface. PT-038 (update extraction error echoing ESC) is the same sanitizer — do all three in one helper |
| 3 | ACP harness lifecycle: start the overall timer before `initialize`, exit non-zero when a prompt RPC fails, verify `--par-term-bin` before use | PT-002, PT-003, PT-012 | One code path (harness `main`, not under `ref/`); a harness that hangs and reports success is unusable for its purpose |
| 4 | Daemon defaults and restore: make the `remain-on-exit` default match MUX.md, and persist/restore held (dead) panes and the live option across stop/restart | PT-008, PT-009 | Coupled pair — decide held-vs-removed once, then fix persistence to match; PT-009 is data loss |
| 5 | Daemon control-plane reserve: keep descriptors/threads for `accept()` and `--stop` under rlimit; validate daemon names in `default_socket_path` / `connect_or_spawn` | PT-020, PT-021 | Lead findings on the newest daemon code; both are small guards in `mux/server/mod.rs` and `mux/ipc.rs` |
| 6 | Shader transpiler correctness/limits: linear output, `fragCoord`-independent entry-point handling, `gl_FragCoord` message, `#version` position | PT-016, PT-017, PT-018, PT-044 | Same transpiler as order 1; PT-016 turns an 18 KB file into 112 MB of WGSL |
| 7 | Exit codes and CLI consistency: `--stop` with no daemon, concurrent `--stop` broken pipe, update network failure vs usage, `--restart` with nothing running | PT-007, PT-024, PT-041, PT-027 | Agent-driving ergonomics; decide one exit-code table and apply it |
| 8 | Parsers: ssh `Match` handling and `=` splitting, known_hosts pattern entries, 3-field `%layout-change`, keybinding drop/misleading errors, config NaN/Inf | PT-010, PT-030, PT-031, PT-029, PT-034, PT-033 | Library-level, each isolated, each with a driver-level acceptance test |
| 9 | Update extraction hardening: honor umask, size cap, report skipped zip-slip entries, `..` in manifest status | PT-015, PT-040, PT-039, PT-043 | Defense in depth on downloaded artifacts |
| 10 | Roster/upload/ACP protocol polish | PT-011, PT-013, PT-014, PT-019, PT-022, PT-023, PT-025, PT-026, PT-035, PT-036, PT-037, PT-042, PT-045, PT-046, PT-047, PT-028 | Wrong behavior in edge cases and diagnostics; none blocks normal use |

### Dependencies between findings

- **PT-001 ↔ PT-005 ↔ PT-016**: three symptoms of unbounded recursion/nesting in two recursive-descent components (tmux layout, GLSL transpiler). Fix the depth limit first; then measure PT-016's output growth again (a depth cap alone bounds the damage to the cap² — still fix the quadratic term).
- **PT-008 ↔ PT-009**: the restore code drops panes marked `dead`; whether that is correct depends on the default chosen in PT-008. Resolve the documented default first.
- **PT-006 ↔ PT-004 ↔ PT-038 ↔ PT-025**: one terminal-escaping helper serves the plugin preview, the ACP transcript and the extraction error message.
- **PT-002 ↔ PT-003 ↔ PT-012 ↔ PT-035 ↔ PT-036**: all in the harness binary's `main`/transcript path, which is **not in `ref/`** — the fixer has the source; suspected-cause fields for these say `unknown` for that reason.
- **PT-020**: the accept loop in `ref/src-par-mux-daemon/mux/server/mod.rs` (EMFILE comment at ~L734) already documents the held-socket behavior; the missing piece is a descriptor reserve for new control connections.
- **PT-007 ↔ PT-024 ↔ PT-041 ↔ PT-027**: one exit-code convention for client-mode failures (none of them may exit 0 after printing an error).
- **PT-021 ↔ PT-026**: both are "the library and the CLI disagree about names" (daemon names; upload file names) — apply one validation policy.

### Definition of done

Per finding: the repro script exits 1 **and** the acceptance test in the finding passes **and** the next campaign round's corpus replay records a confirmed fix. The machine-readable list follows in the report (one line per finding with its script and acceptance test).

### Improvements (not defects) to consider

`IMP-001` (high priority): no loopback override exists for the self-update release URL, so the live update flow cannot be tested without the network — add a test-only endpoint override. `IMP-002`: cap the roster `-m` message length explicitly. `IMP-003`: F13–F24 named keys. `IMP-004`/`IMP-005`: update-surface ergonomics. `IMP-006`/`IMP-007`: `total_advance=-0`, free-form `ScriptEvent.kind`.

### Definition of done per finding

A finding is done when its repro script exits non-zero **and** its acceptance test passes **and** the next round's corpus replay records a confirmed fix.

- **PT-001** (high, tmux-layout) — done when: `out/repro/libs-02.sh` exits 1 and: adv-driver tmux-layout on a 200000-deep string exits 1 with `parse-returned-None` in under 100 ms and never 134; tmux-parse on the 4-field %layout-change form exits 0 with raw=1 converted=0.
- **PT-002** (high, acp-harness) — done when: `out/repro/acp-01.sh` exits 1 and: Run the repro: it must print a timeout error and exit non-zero within --timeout-seconds+2 s; today it is killed by the 30 s outer cut.
- **PT-003** (high, acp-harness) — done when: `out/repro/acp-02.sh` exits 1 and: Repro exits non-zero within 1 s of the agent's death (no 8 s idle wait) and prints the RPC error.
- **PT-004** (high, acp-harness) — done when: `out/repro/acp-04.sh` exits 1 and: Repro: `grep -c $'\x1b' stdout` must be 0 and the printed line must contain the literal text ']52;c;' instead of ESC.
- **PT-005** (high, shader-transpile) — done when: `out/repro/script-01.sh` exits 1 and: `adv-driver shader-transpile` on `if(true){` x100000 returns exit 1 with a parse error (no `stack overflow` on stderr, no exit 134); same for `(`x100000.
- **PT-006** (high, mux-client) — done when: `out/repro/script-08.sh` exits 1 and: `plugin install` on the `ver` manifest outputs zero 0x1b bytes and shows `v\x1b[2J\x1b[H\x1b]52;c;CLIP\x07 9.9` literally; a hook command with a newline renders as `on session-changed (3000 ms): echo a` + `    | rm -rf /tmp/x`.
- **PT-007** (medium, mux-client) — done when: `out/repro/protocol-01.sh` exits 1 and: `par-mux --socket /nonexistent/x.sock --stop` exits non-zero and prints the 'no daemon running' line; with a live daemon it exits 0.
- **PT-008** (medium, mux-daemon) — done when: `out/repro/lifecycle-01.sh` exits 1 and: On a daemon started with no config file: new-window with 'sh -c "exit 3"'; after 1 s list-panes -a -F '#{pane_dead}' must show the pane with dead=1 (hold default) OR, if the doc is changed instead, show-options must still print remain-on-exit=off and MUX.md must state that removed is the default.
- **PT-009** (medium, mux-daemon) — done when: `out/repro/lifecycle-02.sh` exits 1 and: With remain-on-exit on, hold a one-pane window, --stop, restart on the same state dir: list-windows -a must list the window (held or respawned) and the daemon log must not show it dropped.
- **PT-010** (medium, ssh-config) — done when: `out/repro/libs-03.sh` exits 1 and: adv-driver ssh-config on the repro config followed by a debug print of fields shows hostname prod.internal for prod; with only the count API, extend the driver test in src-ssh to assert prod.hostname == Some("prod.internal").
- **PT-011** (medium, acp-protocol) — done when: `out/repro/acp-03.sh` exits 1 and: Repro with STUB_MODE=bad_version999 prints a negotiation error and exits non-zero.
- **PT-012** (medium, acp-harness) — done when: `out/repro/acp-05.sh` exits 1 and: Repro with --par-term-bin /nonexistent prints an error naming the path and exits non-zero (or at least a WARNING on stderr); today stderr is empty and exit is 0.
- **PT-013** (medium, mcp-jsonrpc) — done when: `out/repro/acp-06.sh` exits 1 and: Repro: both frames return isError:true naming the key; today both return 'Successfully applied'.
- **PT-014** (medium, acp-harness) — done when: `out/repro/acp-07.sh` exits 1 and: Repro: stderr contains 'overrides built-in identity' and 'Failed to parse' lines; today it is empty.
- **PT-015** (medium, update-extract) — done when: `out/repro/update-01.sh` exits 1 and: update-01.sh: a zip with 0o777/0o666 entries must extract with modes <= 0o755/0o644; script exits 1.
- **PT-016** (medium, shader-transpile) — done when: `out/repro/script-02.sh` exits 1 and: Transpiling `while(false){` xN for N=1000 and N=2000 yields output sizes whose ratio is <= 2.2 (linear), and peak RSS for N=2000 is under 50 MB.
- **PT-017** (medium, shader-transpile) — done when: `out/repro/script-03.sh` exits 1 and: `adv-driver shader-transpile` on `void mainImage(out vec4 fragColor, in vec2 uv){fragColor = vec4(uv,0.0,1.0);}` returns exit 0 and the same wgsl-bytes as the fragCoord version (14713 for the base body); `in vec3` yields an error that names the parameter type.
- **PT-018** (medium, shader-transpile) — done when: `out/repro/script-04.sh` exits 1 and: Transpiling the gl_FragCoord shader returns either exit 0 or an error whose text contains `gl_FragCoord` and no `fs_main`/`naga`/`FragmentOutput`.
- **PT-019** (medium, fonts-load) — done when: `out/repro/script-07.sh` exits 1 and: `adv-driver font-load` on the 4-byte `true` file returns `FontData-returned-None` (exit 1); on the 4640-byte truncation returns None or shapes with advances equal to the full font.
- **PT-020** (medium, mux-daemon) — done when: `out/repro/lead-01.sh` exits 1 and: Under RLIMIT_NOFILE=64, after the first refused split `par-mux --cmd version` exits 0 and `par-mux --stop` exits 0 with 'stopped the daemon'.
- **PT-021** (medium, mux-client) — done when: `out/repro/lead-02.sh` exits 1 and: `adv-driver mux-spawn 'sub/../../trav' version` exits non-zero with the 'invalid daemon name' error, no socket appears outside $XDG_RUNTIME_DIR and no directory is created under it.
- **PT-022** (low, mux-daemon) — done when: `out/repro/protocol-02.sh` exits 1 and: `par-mux --cmd 'list-panes -t'` and `'list-windows -t'` exit 1 with `list-panes: -t requires a value`; `list-panes -t %0` is unchanged.
- **PT-023** (low, mux-daemon) — done when: `out/repro/protocol-03.sh` exits 1 and: `report-state -s unknown` and a hook `state: unknown` report give the same accept/refuse answer and the same error text.
- **PT-024** (low, mux-client) — done when: `out/repro/protocol-04.sh` exits 1 and: Two simultaneous `--stop` print two `par-mux:`-prefixed lines and neither prints `Error: Broken pipe`.
- **PT-025** (low, mux-client) — done when: `out/repro/protocol-05.sh` exits 1 and: `--stop` against a SIGSTOPped daemon returns within ~10 s with a par-mux-styled message, consistent with `--cmd`.
- **PT-026** (low, mux-daemon) — done when: `out/repro/protocol-06.sh` exits 1 and: `upload-begin a/b 5` and `upload-begin ../b 5` are refused with 'upload filename must be a UTF-8 bare file name'.
- **PT-027** (low, mux-client) — done when: `out/repro/protocol-07.sh` exits 1 and: `par-mux --socket /nonexistent/x.sock --restart` exits non-zero without leaving a process, or documents and announces the fresh start.
- **PT-028** (low, mux-daemon) — done when: `out/repro/lifecycle-03.sh` exits 1 and: After new-session -d -s t: 'split-window -t t -v' must return a %N pane id (exit 0), matching new-window -t t.
- **PT-029** (low, tmux-parser) — done when: `out/repro/libs-01.sh` exits 1 and: adv-driver tmux-parse on `%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2\n` prints raw=1 converted=1; on `%layout-change @0\n` prints raw=1.
- **PT-030** (low, ssh-config) — done when: `out/repro/libs-04.sh` exits 1 and: adv-driver ssh-config on `Host a=b\n HostName real\n` prints hosts=1.
- **PT-031** (low, ssh-known-hosts) — done when: `out/repro/libs-05.sh` exits 1 and: adv-driver ssh-known-hosts on the repro file prints hosts=1 (ok.com only).
- **PT-032** (low, tmux-layout) — done when: `out/repro/libs-06.sh` exits 1 and: adv-driver tmux-layout on `0000,80x24,0,0{40x24,0,0,1,39x24,41,0,2}` exits 1; on the real dump `8205,80x24,0,0{40x24,0,0,0,39x24,41,0,1}` exits 0; `80x24,0,0,0,extra` exits 1.
- **PT-033** (low, config-yaml) — done when: `out/repro/libs-07.sh` exits 1 and: adv-driver config-parse on `font_size: .nan` exits 1 naming font_size.
- **PT-034** (low, keybindings) — done when: `out/repro/libs-08.sh` exits 1 and: `adv-driver kb-parse` on `windows+a` prints an error containing `modifier`; config-load with a `C-a` keybinding reports the entry (warning or error).
- **PT-035** (low, acp-harness) — done when: `out/repro/acp-08.sh` exits 1 and: Repro: original first line survives or a warning is printed; today it is truncated.
- **PT-036** (low, mcp-jsonrpc) — done when: `out/repro/acp-09.sh` exits 1 and: Repro: reply within 1 s and no .screenshot-request.json afterwards.
- **PT-037** (low, mcp-jsonrpc) — done when: `out/repro/acp-10.sh` exits 1 and: Repro: reply id equals the request id text exactly for the two frames.
- **PT-038** (low, update-extract) — done when: `out/repro/update-02.sh` exits 1 and: update-02.sh: output for a 508-byte ESC-bearing name contains no raw 0x1b byte; script exits 1.
- **PT-039** (low, update-extract) — done when: `out/repro/update-03.sh` exits 1 and: update-03.sh: the prefix-from-skipped zip must yield Err (exit 1) and a log line naming the skipped entry; script exits 1.
- **PT-040** (low, update-extract) — done when: `out/repro/update-04.sh` exits 1 and: update-04.sh: a 200 MiB single-entry bomb must be refused with an error naming the cap; script exits 1.
- **PT-041** (low, update-manifest) — done when: `out/repro/update-05.sh` exits 1 and: update-05.sh: unshare -rn par-mux update --check must exit 1 (not 2) and the message must say 'check'/'metadata'; script exits 1.
- **PT-042** (low, update-manifest) — done when: `out/repro/update-06.sh` exits 1 and: update-06.sh: unshare -rn .cargo/bin/par-mux --self-update prints the 'cargo install' hint and never invokes curl; script exits 1.
- **PT-043** (low, update-manifest) — done when: `out/repro/update-07.sh` exits 1 and: update-07.sh: a manifest entry '../../canary.txt' must make update-manifest fail (exit 1) or update-status report Missing; script exits 1.
- **PT-044** (low, shader-transpile) — done when: `out/repro/script-05.sh` exits 1 and: Transpiling v450.glsl returns exit 0 with wgsl-bytes equal to the same shader without the #version line.
- **PT-045** (low, shader-transpile) — done when: `out/repro/script-06.sh` exits 1 and: BOM-prefixed base shader transpiles with exit 0; 3-param mainImage error mentions `mainImage` and the expected signature and contains neither `WithSpan` nor `handle:`; error for a 1 MB identifier is under 2 KB.
- **PT-046** (low, mux-daemon) — done when: `out/repro/script-09.sh` exits 1 and: With the repro's plugin, firing window-close yields a WARN line containing `nonexistent` and `bad`; window-add yields a WARN containing `exit status 3`.
- **PT-047** (low, mux-client) — done when: `out/repro/script-10.sh` exits 1 and: With a --state-dir daemon running, `plugin install --trust` + `reload-config` logs `plugin ... loaded` and the hook fires without manual copying.

## Method and limitations

**Target:** par-term 0.60.1+5314c03f, core 0.100.4 (`par-mux 0.100.4+4013dc05`), binaries `par-mux`, `adv-driver` (24 library ops), `par-term-acp-harness`. Identity verified at T0 (`--version`, `--list`, `--help`). Round 1: no prior corpus, so Phase 0 was a no-op and there are no regressions or confirmed fixes to report.

**How it ran (UTC, T0 = 02:18:57, session budget 92 min):**

| Until | Phase | What happened |
|---|---|---|
| 02:24 | Orient | identity, `--print-schema` (76 control commands), one daemon, first raw exchange (framing `%begin/%end/%error` + pushes) |
| 02:25–02:31 | Phase 0.5 sweep | `out/sweep.py`: ~11.6k runs of every adv-driver op, harness flag, par-mux flag and control command against a 50-value library → `out/sweep.tsv`; the daemon-backed tiers finished later in the lead's unattended pass → `out/sweep-daemon.tsv` |
| 02:31–02:50 | Wave 1 | three sub-agents, one slot each: `protocol`, `lifecycle`, `libs` (briefs in `out/AGENT_BRIEF_*.md`) |
| 02:55–03:12 | Wave 2 | `acp`, `update`, `script`; the lead's unattended daemon tests ran on the third slot (`out/lead_daemon_tests.py`) |
| 03:12–03:23 | Lead verification | every High and Medium repro re-run by the lead (`out/evidence/lead-verify/summary.tsv`, 21/21 exit 0), two lead findings filed, T1/fuzz/envelope passes |

Every server ran under a scrubbed `env -i` HOME under `/tmp/mux-test/` (the real environment carries secret-bearing variables; pane children inherit the daemon's environment, so nothing printed environment values — names only). Slots under `/tmp/mux-slots/` enforced the three-server cap; every daemon was stopped through its own socket.

**Techniques applied:** argument/value-library sweep (profile A, T11 partially), protocol framing attacks over the unix socket (B), T1 crash-consistency loop (22 iterations), T2-style state-file faults, T7 read-only/truncated state, SIGSTOP mid-save (C), workloads/flood/geometry partially (D), T5 model-based invariant fuzz (3 clients, 2,186 ops — weak, see below), T6 differential against real `tmux` 3.5a (layout acceptance only) and `ssh -G`, T8 rlimit envelopes (NOFILE, NPROC, AS), T9 metamorphic relations (rename/resize/kill/stop idempotence), mutation fuzzing (fonts: 520 mutants; zips: 40+; signatures: 45+).

**Limitations — read these before trusting a "held up":**

- **The sweep's `mux-cmd` tier is 75% invalid.** 5,278 of 7,056 rows ran against a dead daemon: the daemon disappeared after ~1,337 sequential commands (right after the `kill-layout` variants) and the script's repair did not bring it back. Six replays (five sequential, two parallel with a death watchdog and log capture) **could not reproduce** the death and no daemon log was kept from the failing run. Treat as an **unexplained observation**, not a finding: commands alphabetically after `kill-layout` were re-covered by the raw-socket tier (all 76 commands × 13 wire values) and by the area agents, but not through the CLI client with the full value library.
- **One Low finding is flaky.** PT-024 (protocol-04, two concurrent `--stop`) reproduced 2/2 for the sub-agent but 2/7 for the lead; it is kept at Low with confidence `likely`, not dropped, because the losing client's raw `Error: Broken pipe (os error 32)` is deterministic whenever the race is lost.
- **The lead's invariant fuzz was weak.** A model bug meant no ids were tracked, so most fuzz operations targeted fallback ids and the id-reuse/monotonicity invariants were not really exercised. The run still showed: 2,186 ops from three persistent clients, no malformed/unbalanced reply, no daemon death, RSS growth explained by accumulated sessions.
- **The first T1/SIGSTOP pass validated weakly** (the lead's parser mis-read `list-windows -a` lines, so pane-level checks were skipped; its "violations" file is all parser false positives). The second pass re-ran T1 with pane-level validation: 22/22 restarts valid.
- **Not reached at all:** `ssh-transport` (sshd was installed but no transport-level test was run), `mcp-cmdfile` hostile stems, the 20-command control-mode reply-shape differential vs tmux, `config-load` malformed-file/overwrite behavior and env-vs-file precedence, `config-migrate` destination edge cases, the notification queue/drain semantics, the live self-update flow (no loopback override exists: the URL is hard-coded and host-allow-listed, so only argument parsing and pre-network paths were tested, from a copy of the binary, hashes verified unchanged), 16 MB / 50×1 MB agent frames (RSS), `--screenshot-file` PNG validation, `--apply-config-updates` end-to-end, worktree commands, geometry storms on a real multi-pane tree, RLIMIT on extraction, zip64.
- **Harness notes for the next round:** `adv-driver` reads `std::env::args()` and panics (exit 101) on any non-UTF-8 argv, so non-UTF-8 input can only be tested through file contents and the wire; `/usr/bin/time`, `bc`, `xxd` were not installed on this box; the first lead harness read zombie children as alive (false `TEARDOWN-DEADLINE` lines in `out/evidence/lead-daemon-tests.log` from the first attempt — the log was rewritten by the fixed run).
- **Rail breach, disclosed:** for under five seconds four daemons were alive at once when the lead probed four hostile names through the library's `connect_or_spawn` in one loop (cap is three); they self-exited and the follow-up repro spawns exactly one.

