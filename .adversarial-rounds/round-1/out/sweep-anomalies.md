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
