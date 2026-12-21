# Coverage — par-term 0.60.1 adversarial campaign, round 1

Target: par-term 0.60.1+5314c03f / core 0.100.4 (par-mux 0.100.4+4013dc05). Built 2026-12-20 19:30 UTC-08:00. One table per area: what was tested, the result, what was not reached; negative results are listed so nobody retests a hardened path blind.

Areas with no coverage this round: `ssh-transport` (no transport-level test was run; sshd was available but unused). Partially covered: `mcp-cmdfile`, `config-migration`, `acp-protocol`, `tmux-parser`/`tmux-layout` (reply-shape differential vs tmux not reached), `fonts-shape` (size-0 path only), and the live self-update flow (`update-signature` accept path, `update-extract` under the real download path) — see each area's Not reached list.

# Coverage - area `protocol` (mux-daemon + mux-client)

Target: par-term 0.60.1+5314c03f / core 0.100.4. All tests through `env -i` scrubbed environments under `/tmp/mux-test/protocol`, one slot at a time. Test window 02:31:50Z-02:43:00Z (deadline cut). Findings: `out/findings/protocol.jsonl` (7 defects, 1 improvement), repro scripts `out/repro/protocol-0N.sh` (all run once, all exit 0 except where noted).

## Tested (priority order of the area brief)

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

## Held up (negative results)
- Roster supersede marks the displaced pane, keeps its state, survives further reports from it; the marker rides `list-agents` rows only.
- Hook JSON lines are accepted on the control socket but lock the connection to hook mode: a later control line gets `this connection reports agent state and carries JSON lines only` and the connection closes.
- Messages and window names cannot inject ESC/OSC/newlines into `list-agents`, `list-windows`, `ls`, `events`.
- Upload path traversal is neutralised; chunk/total/name caps match the documentation exactly; abort/commit are idempotent-safe (`no such upload`).
- 1 MiB line budget and 16 MB line handled without daemon loss; hook non-reader bounded (HOOK_QUEUE_BYTES).
- 100 concurrent connections and a flooding non-reader do not stall other clients.
- SIGSTOPped daemon: `--cmd` fails in 10 s, `status` in 3 s.

## Not reached
- `show-notification` queue semantics (bound, per-client vs global, drain by another client, survival across restart) - only the push format was observed.
- `adv-driver mux` (library client) vs CLI differential; `mux-spawn` with hostile names.
- T5 invariant fuzz (3 clients x shuffled ops) and restart-vs-events-ring-seq monotonicity across daemon restarts.
- `pane-info -M`, `agent-explain`, `adopt-pane` beyond the sweep's parse errors; `events` ring eviction under 500 events.
- `observe`/`control` with a dead pane and garbage `--size`.

# Coverage — area `lifecycle` (mux-daemon persistence, restore, lifecycle, signals, children, envelopes)

Window: 02:32Z–02:45Z (13 minutes of testing; the area brief's 18-minute budget was cut by the shared-slot wait). Every test ran under a scrubbed `env -i` home (`/tmp/mux-test/lifecycle`) with `timeout` on every blocking call.

## Tested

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

## Held up (negative results)
- No crash, hang or panic in any run; `daemon.log` never showed WARN/ERROR outside the state-file quarantine path.
- State files are 0600, dirs 0700, socket `srw-------`.
- SIGTERM is a proper graceful stop equivalent to `--stop`.

## Not reached / invalid
- **T1 crash-consistency loop: INVALID.** My loop's `kill -9` hit the bash wrapper around the daemon (backgrounding a shell *function* makes `$!` the wrapper, not `par-mux`), so no daemon was actually killed; the "10/10 clean" result is withdrawn. **Harness warning for the lead:** `lib.sh`'s `start_daemon` records the wrapper PID in `server.pid` (`doctor` reported `daemon-pid: 54627` while `server.pid` held 54626); `kill -9 $(cat server.pid)` will orphan the real daemon instead of killing it. Start the daemon with a direct `env -i … par-mux … &` (no function) so `$!` is the daemon.
- T8 resource envelopes: inconclusive — `ulimit -Hn 64` fails in this sandbox (`cannot modify limit: Invalid argument`) and the daemon raises the soft nofile limit back to the hard limit (31 panes created fine under `ulimit -Sn 64`). `RLIMIT_AS`/`RLIMIT_NPROC` not run.
- `.lock` held by a sleeping process; read-only state dir at `--stop`; two daemons on one state dir; `SIGSTOP` mid-save; saved command with shell metacharacters (restore injection); `--restart` with attached observe/control clients; worktrees; geometry storms; 30-iteration crash loop; FD/RSS leak counts — not reached (time).

## Leftovers
None: `pgrep -a par-mux`, `pgrep -af '^sleep 60'` print nothing; `/tmp/mux-slots/` empty at 02:44:46Z.

# Coverage - area `libs` (offline parsers via adv-driver), round 1

Target: par-term 0.60.1+5314c03f / core 0.100.4. Window: 02:32Z-02:48Z (testing stopped 02:48:30Z).
All runs: `adv-driver` under `env -i` with HOME/XDG under `/tmp/mux-test/libs/`, `timeout 30`. Exit 3 never occurred on any input in this area (no catchable panics); the one crash is an uncatchable stack overflow (libs-02).
Findings: 8 defects (1 high, 1 medium, 6 low) + 1 improvement. Repro: `out/repro/libs-01..08.sh`, `libs-IMP-01.sh` (all exit 0 on this build).

## 1. tmux-parse (`TmuxControlParser` + `ParserBridge::convert_all`) - component tmux-parser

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

## 2. tmux-layout (`TmuxLayout::parse`) - component tmux-layout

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

## 3. Differential vs real tmux 3.5a (T6; slot 3 held three times, released each time)

| Tested | Result | Note |
|---|---|---|
| control-mode wire shape of `%layout-change` | info | tmux 3.5a emits the 4-field form `@0 layout visible *` - matches the parser's required shape (libs-01 downgraded to pre-3.1 compat) |
| checksum round trip (`select-layout` own dump vs `0000`-mutated) | divergent | **libs-06**; evidence `out/evidence/libs/tmux-differential.txt` |
| 14 layout strings through `select-layout` vs `tmux-layout` | divergent on checksum/garbage rows | named presets: tmux accepts / target parse rejects (by design, see 2) |
| 20 read-only control-mode reply shapes (list-sessions etc.) | **not reached** | time budget; `-C` capture only used for layout lines |

## 4. ssh-config (`parse_ssh_config_str`) - component ssh-config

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

## 5. ssh-known-hosts (`parse_known_hosts_str`) - component ssh-known-hosts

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

## 6. kb-parse / kb-sequence / kb-registry - component keybindings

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

## 7. config-parse (+ config-load / config-migrate) - components config-yaml, config-migration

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

## Held up (negative results)
- No exit 3 (caught panic) on any of ~400 parser inputs across the seven components.
- `TmuxControlParser` never panics on NUL, invalid UTF-8, split multibyte, bad octal, 16 MB lines, 200k lines, hostile escape payloads.
- ssh-config and known_hosts parsers never execute `ProxyCommand`/`ProxyJump`/`Match exec` content and never follow `Include`.
- ssh-config / known_hosts are linear and bounded at 100k entries (<= 32 MB RSS, <= 22 ms).
- serde_yaml recursion limit bounds deep nesting; anchors/merge keys do not amplify (9-level bomb in 1 ms).
- kb-parse and kb-sequence agree on every tested combo; no repeat/`*` expansion to attack.
- tmux 3.5a `%layout-change` 4-field shape is accepted by the target parser.

## Not reached
- 20 read-only control-mode reply-shape differential (tmux vs par-mux daemon) - item 3(b).
- `config-load` malformed-file behaviour (overwrite / backup / hashes), env-vs-file precedence, `config-migrate` destination edge cases.
- kb-registry at scale (200k entries, 1 MB key), `font_size: -0`, negative font sizes.
- `ssh -G` differential on HostName quoting/escapes beyond the 10 inputs above.
- Layout strings through the daemon's own `select-layout` command (needs a daemon; left to the mux areas).

# Coverage — area `acp` (ACP harness + protocol vs stubs; MCP JSON-RPC server; agent command files)

Target: par-term 0.60.1+5314c03f / core 0.100.4. Harness `bin/par-term-acp-harness`; MCP server via `adv-driver mcp-serve` (v0.3.3) hosted for the harness by a wrapper `par-term mcp-server` -> `adv-driver mcp-serve`. Stub: `/tmp/mux-test/acp/mut.py` (copy of `stubs/agent-stub.py` extended with ~30 STUB_MODEs). No slot used; every run under `timeout`. Testing window 02:56–03:06 UTC.

## Tested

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

## Held up (negative results)
- Harness never crashed on any stdout byte sequence tried: garbage, NUL, BOM, CRLF, Content-Length framing, invalid UTF-8, split response ordering, 1 MB stderr flood.
- Wrong-type response ids and silence hang (acp-01) but never panic.
- MCP server: every malformed frame class answered with -32700/-32601 or silence (notifications); 1 MiB line cap (SEC-018) and recursion limit hold with RSS ≤ 21 MB; clean exit on EOF.
- MCP path confinement: `command_delete` ids with `..`/NUL rejected; `config_update` rejects unknown keys and `custom_shader` traversal (names the offending component).
- Agent `run_command` is argv-split, not shell-evaluated.
- clap usage errors are clear and exit 2 (duplicate flags, `--` handling, non-UTF-8 argv).

## Not reached
- 16 MB and 50x1 MB agent frames (RSS); `--screenshot-file` validation (PNG signature); `--apply-config-updates` end-to-end via a stub calling `config_update`; harness flag value-library on numeric timeouts (`1e999`, `NaN`, `-1`) beyond the sweep; `mcp-cmdfile` hostile stems/ids with the correct YAML shape; `mcp-frame` parsing; `--cwd` missing/file/read-only; env spoofing of `PAR_TERM_MCP_AUTH_TOKEN` through agent TOML `env`.

# Coverage — area `update` (self-update manifest / signature / extraction; update CLI)

Target: par-term 0.60.1+5314c03f / par-mux 0.100.4 (adv-driver stamped with the same libraries).
Clock: 02:56Z–03:12Z. Harness: `adv-driver` ops `update-extract`, `update-verify`, `update-manifest`, `update-status` under `env -i` (clean HOME/XDG under `/tmp/mux-test/update/`), plus a COPY of `par-mux` run inside `unshare -rn` (network namespace with only `lo`) so no request could leave the sandbox. No server was needed: the stub release server was never started (see IMP-01) and no slot was claimed. Evidence: `out/evidence/update/{zipbattery,manifest-battery,sig-battery,repro-runs}.txt`, `bin-sha256-{before,after}.txt`.

Facts established up front:
- The campaign test key `bin/advtest_key` is an OpenSSH-format ed25519 private key; its public key (via `ssh-keygen -y`, public material only) does NOT match the key pinned in `ref/src-update/signature.rs` (`UPDATE_SIGNING_PUBLIC_KEY = RWRVW7ga…`, key id 555bb81a7f455a7d). So no positive control (a valid signature that verifies) is possible against this build; the accept side was not reachable.
- No loopback override for the release URL exists: the API URL is hardcoded (`https://api.github.com/repos/paulrobello/par-term-emu-core-rust/releases/latest`, strings; `self_updater.rs:70` for the par-term repo), `validate_url_for` demands `https` + exact host in `ALLOWED_HOSTS`, and no env/config key replaces either. The live update flow (download → checksum → signature → install → daemon handoff) was therefore NOT run (rail 5).

## 1. `update-extract <staged-dir> <zip>` (`install_methods::extract_bundle`)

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

## 2. `update-verify <data> <sig>` (`signature::verify_detached`, minisign-verify, pinned key, `allow_legacy=false`)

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

## 3. `update-manifest <dir>` / `update-status <dir> <rel>` (`manifest::Manifest::load`, `check_file_status`)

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

## 4. URL gating (`http.rs validate_update_url` / `validate_url_for`) — source-level oracle only

No driver op reaches it and the live flow is unreachable (IMP-01), so this is read, not executed. Rules confirmed in source: scheme must be `https` (so `http://`, `file://` rejected); host must exactly equal one of `github.com, api.github.com, objects.githubusercontent.com, github-releases.githubusercontent.com, release-assets.githubusercontent.com` (so `https://github.com@evil.example/…` → host `evil.example` rejected; `api.github.com.evil.example` rejected; `url` crate lower-cases hosts so `GITHUB.COM` is accepted; trailing dot rejected; non-default port NOT restricted — `https://github.com:8443/…` passes, port is not part of `host_str()`); redirects are followed manually (`get_validated_for`, bounded max redirects) and re-validated per hop; URLs are redacted in errors (`redact_url`). Also present: `--proto=https --proto-redir` curl flags, `--max-filesize` download cap, `--connect-timeout 15 --max-time 180`. No finding beyond IMP-01 (no test override).

## 5. Update CLI (COPY of `par-mux` only, under `clean`, `timeout 30`, inside `unshare -rn`)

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

## Held up (negative results) — do not retest blind
- `extract_bundle`: every zip-slip form (`..`, absolute, backslash, `..app`, `./`), symlink entries (never materialised as links), setuid/setgid/sticky bits, NUL names, 10k entries, truncated/empty/non-zip/encrypted/lying-size archives, dir/file name conflicts — all clean errors or safe skips, no panic (exit 3) / abort (134) / hang anywhere in the area.
- `verify_detached`: fail-closed on all 45+ malformed/foreign inputs; untrusted comment never echoed; no slice panic on short lines; error names the gate and the cause.
- `Manifest::load`: strict serde typing, duplicate-key detection, unreadable/dir/loop/invalid-UTF-8 inputs all clean; 20k nesting fast.
- `validate_update_url`: https-only, exact-host allow-list, per-hop redirect re-validation, URL redaction (source-level).
- `$WS/bin/*` untouched (before/after hashes identical); no network left the sandbox (all CLI runs in `unshare -rn`).

## Not reached
- Live self-update flow against the stub server (no loopback override; HTTPS + host allow-list): bad checksum, bad/missing `.minisig`, `STUB_FAIL_ASSET` missing asset, HTML/0-byte/1 MB/zip-as-binary assets, version strings (`v0.0.0`, `v99.0.0`, `notasemver`, same-version), `tag_name`/asset-name injection, foreign download URLs, daemon restart handoff, bricking order.
- Signature accept path (pinned key ≠ test key); valid-format foreign-key signature.
- T7 filesystem faults and RLIMIT envelopes on extraction; zip64 >4 GiB declared sizes; data-descriptor streams; macOS-only bundle verification/swap paths.

# Coverage — area `script` (scripting manifests/protocol, fonts load/shape, GLSL→WGSL transpile, `par-mux plugin` hooks)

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

## Held up (negative results)
- GLSL preprocessor: no `#include`, no recursive macro expansion, clean bounded errors for arithmetic overflow, division by zero, unbalanced blocks, unknown directives, bad `#version`/`#line`.
- Transpiler validates its WGSL output (naga) so keyword-colliding identifiers never produce invalid WGSL silently; `iResolution.z` and `iChannel9` are rejected with precise messages.
- Scale: 16 MB single line, 1 MB identifiers/comments/macros all bounded (<100 ms, <90 MB RSS).
- Metamorphic: CRLF≡LF, whitespace/comment invariance.
- Fonts: no panic/hang on 520 fuzz mutants, 21 crafted-table fonts, 64 MB file, 100k combining marks; linear shaping; RSS ≤135 MB.
- script-scan never executes anything, skips symlinked dirs, bounded on 1000 plugins and 100k-deep JSON.
- ScriptEvent JSON: recursion limit, bounded on 200k lines / 16 MB lines.
- `par-mux plugin` manifest validation (names, events, env names, timeouts) is strict; env request preview is by names only; tamper detection; hook timeout enforced; hook output not logged; event data reaches hooks via env vars, not shell interpolation.

## Not reached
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

## Phase 0.5 sweep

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

