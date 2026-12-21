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
