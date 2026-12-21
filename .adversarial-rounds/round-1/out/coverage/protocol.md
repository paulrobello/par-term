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
