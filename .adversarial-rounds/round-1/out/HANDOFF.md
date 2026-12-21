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
