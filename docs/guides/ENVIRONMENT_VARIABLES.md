# Environment Variables Reference

This document lists the environment variables par-term reads at runtime and the test-only variables its shader harness reads. Variables are grouped by function.

## Table of Contents

- [Logging and Debug](#logging-and-debug)
- [Shell and Terminal](#shell-and-terminal)
- [User and Home](#user-and-home)
- [XDG Base Directories](#xdg-base-directories)
- [Editor and Pager](#editor-and-pager)
- [Display and Windowing](#display-and-windowing)
- [MCP IPC (Internal)](#mcp-ipc-internal)
- [Mux, Agents and Commands](#mux-agents-and-commands)
- [Git and Badge Variables](#git-and-badge-variables)
- [Test Harness Variables (Test-Only)](#test-harness-variables-test-only)
- [Config Variable Substitution](#config-variable-substitution)

## Overview

par-term reads environment variables at startup for two purposes:

1. **Runtime behavior** — variables like `DEBUG_LEVEL` and `RUST_LOG` affect logging and debugging.
2. **Config substitution** — the config file supports `${VAR_NAME}` placeholders that are expanded at load time. Only an explicit allowlist of variables (plus any `PAR_TERM_*` and `LC_*` prefixed names) are substituted by default. Set `allow_all_env_vars: true` in your config to bypass this restriction.

---

## Logging and Debug

| Variable | Default | Description |
|----------|---------|-------------|
| `DEBUG_LEVEL` | `0` (off) | Controls verbosity of par-term's custom debug macros. Accepts `0`–`4`: `0` = off, `1` = error, `2` = info, `3` = debug, `4` = trace. Logs are written to `$TMPDIR/par_term_debug.log`. |
| `RUST_LOG` | unset | Controls verbosity of the standard `log` crate. Parsed as a single case-insensitive token: `off`, `error`, `warn`, `info`, `debug`, or `trace`. Anything else (including module-level filters such as `par_term=debug`) falls back to `info`. When set, log output is also mirrored to stderr. A `log_level` setting in the config file overrides `RUST_LOG`; the `--log-level` CLI flag (used by `make run-debug`/`make run-trace`) overrides both. |

### Log File Location

The debug log is written to `<temp_dir>/par_term_debug.log`:

- **macOS**: `$TMPDIR/par_term_debug.log` — a `/var/folders/...` path, **not** `/tmp`
- **Linux**: `/tmp/par_term_debug.log`, or `$TMPDIR` if you have set it
- **Windows**: `%TEMP%\par_term_debug.log`

Use `make tail-log` (which resolves the path for you) or `tail -f "${TMPDIR:-/tmp}"/par_term_debug.log` to monitor the log in real time.

### Debug Level Values

| Value | Macro Level | What Is Logged |
|-------|-------------|---------------|
| `0` | Off | Nothing (default) |
| `1` | Error | Fatal and error conditions |
| `2` | Info | Major lifecycle events |
| `3` | Debug | Detailed operational events (most useful for development) |
| `4` | Trace | Highest-frequency events (rendering, input per frame) |

---

## Shell and Terminal

| Variable | Default | Description |
|----------|---------|-------------|
| `SHELL` | `/bin/bash` | Path to the shell to launch in new terminal tabs. Falls back to `/bin/bash` if unset. |
| `TERM` | `xterm-256color` | **Force-set, not inherited.** Whatever value the parent environment carries is overwritten before the child process starts, so a `TERM` exported in your login shell has no effect inside par-term. The name is still substitutable in config `${VAR}` placeholders, where it resolves against par-term's own environment. |
| `COLORTERM` | `truecolor` | **Force-set, not inherited.** Overwritten in every child process to advertise 24-bit color, regardless of the parent value. |
| `TERM_PROGRAM` | `iTerm.app` | Set by par-term in every child process environment for maximum protocol compatibility. Tools that check `TERM_PROGRAM` for feature detection (OSC 8 hyperlinks, OSC 9;4 progress bars, OSC 52 clipboard, OSC 1337 file transfer) will enable those features. |
| `TERM_PROGRAM_VERSION` | `3.6.6` | Set by par-term alongside `TERM_PROGRAM` to advertise the iTerm2 protocol version. |
| `LC_TERMINAL` | `iTerm2` | Set by par-term for tools that check this variable for iTerm2 feature compatibility. |
| `LC_TERMINAL_VERSION` | `3.6.6` | Set by par-term alongside `LC_TERMINAL`. |
| `ITERM_SESSION_ID` | `w0t0p0:<uuid>` | Set by par-term per session. Used by Claude Code and other tools for OSC 52 clipboard detection. Format: `w{window}t{tab}p{pane}:{UUID}`. |
| `KITTY_WINDOW_ID` | `1` | Set by the terminal core so tools can detect the Kitty graphics protocol, which par-term implements. |
| `KITTY_PID` | (par-term's PID) | Set by the terminal core alongside `KITTY_WINDOW_ID`. |
| `__PAR_TERM` | `1` | Set by par-term as an identity marker. Shell integration scripts use this to detect they are running inside par-term. |
| `PATH` | — | System executable search path. Read at startup to locate the shell and other programs. par-term augments `PATH` with common tool directories (e.g., `/opt/homebrew/bin`, `~/.cargo/bin`) when launching child processes. |
| `PATHEXT` | `.EXE;.BAT;.CMD;.COM` | **Windows only.** Read when resolving a bare command name on `PATH` — used to find ACP agent binaries and script interpreters that are installed as `.cmd`, `.bat`, or `.exe`. Falls back to a built-in default list if unset (`.EXE;.BAT;.CMD;.COM` for ACP agent lookup, `.EXE;.BAT;.CMD` for script lookup). |
| `LANG` | `en_US.UTF-8` | Locale setting inherited from the parent environment and forwarded to the child shell. If no locale variables (`LANG`, `LC_ALL`, `LC_CTYPE`) are set in the parent environment (e.g., when launched from Finder/Dock), defaults to `en_US.UTF-8`. |

> **Note:** Every variable from `TERM` through `__PAR_TERM` in this table — including `KITTY_WINDOW_ID` and `KITTY_PID`, set by the terminal core — is written unconditionally into child processes, discarding any value inherited from the parent environment. `SHELL`, `PATH`, `PATHEXT` and the locale variables are inherited (`PATH` is augmented; `LANG` defaults to `en_US.UTF-8` when no locale variable is set). The terminal core also drops `COLUMNS`, `LINES`, `TMUX`, `TMUX_PANE`, `STY` and `WINDOW` from the child environment, because the child runs in a fresh PTY. To override a force-set variable, set it under `shell_env` in `config.yaml` — user-configured `shell_env` entries are applied after every built-in default and win, except `PATH`, which par-term recomputes from its own environment after the merge.

---

## User and Home

| Variable | Default | Description |
|----------|---------|-------------|
| `HOME` | — | User's home directory. Used for path expansion in config and shell integration. |
| `USER` | — | Current username. Used in badge variables and snippet substitution. |
| `USERNAME` | — | Windows equivalent of `USER`. |
| `LOGNAME` | — | Alternative username variable, used as fallback after `USER`. |
| `USERPROFILE` | — | Windows home directory path (equivalent to `HOME` on Unix). |
| `HOSTNAME` | — | System hostname. Used in snippet variable substitution. |
| `HOST` | — | Short hostname. Used as fallback after `HOSTNAME`. |

---

## XDG Base Directories

par-term honours **`XDG_CONFIG_HOME` only**. It does not implement the full [XDG Base Directory specification](https://specifications.freedesktop.org/basedir-spec/basedir-spec-latest.html): all per-user data lives together under the config directory rather than being split across separate config, data, state and cache roots.

| Variable | Default | Description |
|----------|---------|-------------|
| `XDG_CONFIG_HOME` | `~/.config` | Base directory for par-term's configuration **and all other per-user data**. Config is at `$XDG_CONFIG_HOME/par-term/config.yaml`; profiles, arrangements, command history, saved windows, sounds and discovered ACP agents sit beside it. |
| `PAR_TERM_NO_MIGRATE` | unset | Set to any non-empty value (e.g. `1`) to skip the startup legacy-config migration entirely. The migration cannot tell a deliberate relocation from a run whose `XDG_CONFIG_HOME` merely points elsewhere — a test harness or wrapper that redirects only `XDG_CONFIG_HOME` would otherwise **move the real `~/.config/par-term` into the redirected location**. Set this (or isolate `HOME`) for scratch-dir runs. |
| `PAR_TERM_MIGRATE_HOME_CONFIG` | unset | Set to any non-empty value (e.g. `1`) to allow the startup migration to sweep `~/.config/par-term` when `XDG_CONFIG_HOME` points elsewhere. **Off by default (2026-11-01 incident):** a sweep without it drained the real config into a scratch dir and deleted the directory. Only needed once, for a genuine deliberate relocation of the home config. |

The value must be an **absolute** path. As the specification requires, a relative or empty `XDG_CONFIG_HOME` is treated as invalid and ignored, falling back to `~/.config`.

`XDG_DATA_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` and `XDG_RUNTIME_DIR` are **not** read for path resolution. They remain on the substitution allowlist, so `${XDG_DATA_HOME}` still expands inside your config file — but setting them does not move any par-term file.

On Windows, `%APPDATA%\par-term` is used and the XDG variables are ignored entirely.

> **Changing `XDG_CONFIG_HOME` after first run?** par-term looks for an existing `~/.config/par-term/` and moves it to the new location on next launch, without overwriting anything already there. See the [Migration Guide](MIGRATION.md).

| Variable | Default | Description |
|----------|---------|-------------|
| `APPDATA` | — | Windows roaming app data directory (e.g., `C:\Users\<user>\AppData\Roaming`). Config is stored at `%APPDATA%\par-term\config.yaml`. |
| `LOCALAPPDATA` | — | Windows local app data directory. |

---

## Editor and Pager

| Variable | Default | Description |
|----------|---------|-------------|
| `EDITOR` | — | Preferred text editor command. Used when opening files from semantic history or URL detection. `VISUAL` is checked as a fallback. |
| `VISUAL` | — | Visual editor command. Checked as a fallback for `EDITOR`. |
| `PAGER` | — | Pager command. Available for config variable substitution. |

---

## Display and Windowing

| Variable | Default | Description |
|----------|---------|-------------|
| `DISPLAY` | — | X11 display server connection string (Linux). Required on X11 systems for GPU rendering. |
| `WAYLAND_DISPLAY` | — | Wayland compositor socket name (Linux). Used when running under a Wayland compositor. |
| `TMPDIR` / `TEMP` / `TMP` | — | Temporary directory override. Used to locate or create the debug log file. |
| `PAR_TERM_IN_APP_MENU` | unset | Force the in-app egui menu on (`1`) or off (`0`). Unset means on where no native menu bar can be attached — Linux and BSD — and off on macOS and Windows, which have a native menu. |
| `PAR_TERM_MAX_DRAWABLES` | unset | Cap the macOS CAMetalLayer drawable pool to 2–8 (applied after every surface configure, since wgpu rewrites layer properties per configure). Unset leaves wgpu's default pool size untouched. Diagnostic knob for the stale-pixel investigation — leave it unset unless chasing a rendering fault. |

---

## MCP IPC (Internal)

par-term supplies `PAR_TERM_CONFIG_UPDATE_PATH`, `PAR_TERM_SCREENSHOT_REQUEST_PATH` and `PAR_TERM_SCREENSHOT_RESPONSE_PATH` in the MCP server configuration it hands to agent hosts; the agent host launches the `par-term mcp-server` subprocess with them. The shader diagnostics variables are not set by par-term and use their defaults. These variables configure the file-based IPC handshake between the MCP server and the GUI application. You do not normally need to set these manually.

| Variable | Default | Description |
|----------|---------|-------------|
| `PAR_TERM_CONFIG_UPDATE_PATH` | `<config_dir>/.config-update.json` | Path for the MCP `config_update` tool to write configuration changes that the GUI app picks up. |
| `PAR_TERM_SCREENSHOT_REQUEST_PATH` | `<config_dir>/.screenshot-request.json` | Path where the MCP server writes a screenshot request. |
| `PAR_TERM_SCREENSHOT_RESPONSE_PATH` | `<config_dir>/.screenshot-response.json` | Path where the GUI app writes the screenshot response. |
| `PAR_TERM_SCREENSHOT_FALLBACK_PATH` | unset | Optional static fallback image path. Used by the ACP harness for testing the screenshot tool without a running GUI. |
| `PAR_TERM_SHADER_DIAGNOSTICS_REQUEST_PATH` | `<config_dir>/.shader-diagnostics-request.json` | Path where the MCP server writes a shader diagnostics request. |
| `PAR_TERM_SHADER_DIAGNOSTICS_RESPONSE_PATH` | `<config_dir>/.shader-diagnostics-response.json` | Path where the GUI app writes the shader diagnostics response. |
| `PAR_TERM_MCP_AUTH_TOKEN` | unset | Opt-in per-process session auth token for the MCP server (SEC-006 hardening). Unlike the rows above, this is **not** set by par-term — operators set it on the spawned `par-term mcp-server` process. When set to a non-empty value, the server requires clients to echo it back as `_meta.parTermAuthToken` in the `initialize` handshake and rejects `tools/list` / `tools/call` (`-32001` error) until they do. When unset (the default), auth is disabled and all calls are allowed, preserving existing ACP flows. |
| `PAR_TERM_MCP_TRACE` | unset (off) | Log full MCP protocol messages to stderr instead of summaries. Enable only for local troubleshooting. The trace can contain credentials and terminal screenshots. |

> **Security:** `PAR_TERM_MCP_AUTH_TOKEN` is OPT-IN. par-term does not spawn the MCP server itself (the agent host does), so it cannot inject a token automatically. Operators who want the hardening must set this env var on the spawned `par-term mcp-server` process AND configure their agent host to forward the same value in `_meta.parTermAuthToken`. Token comparison uses constant-time comparison as defense-in-depth; the threat model is local-process access control.

---

## Mux, Agents and Commands

| Variable | Default | Description |
|----------|---------|-------------|
| `PAR_MUX_ENV` | unset | Set (to `1`) by par-mux in pane environments. par-term reads it, with `PAR_MUX_SOCKET`, to detect that it is running inside a par-mux session and refuses to attach that session inside itself. |
| `PAR_MUX_SOCKET` | unset | Socket path of the par-mux daemon that owns the current pane. Compared with the attach target; see [Mux](../features/MUX.md). |
| `PAR_TERM_COMMAND_ID` | — | Set by par-term in the environment of agent-authored command scripts: the command's id. See [Agent Commands](../features/AGENT_COMMANDS.md). |
| `PAR_TERM_COMMAND_SOURCE_AGENT` | — | Set alongside `PAR_TERM_COMMAND_ID` for commands an agent authored: the authoring agent's name. |
| `PAR_TERM_IPC_DIR` | unset | Root directory the MCP server uses for agent command files (`<dir>/commands`) instead of the config directory. Used by tests. |
| `PAR_TERM_AGENT_USAGE_RECORDS_DIR` | `~/.local/state/par-term/agents/usage/` (Linux/macOS), `%LOCALAPPDATA%\par-term\agents\usage\` (Windows) | Overrides the agent-usage records directory. Used for hermetic `--ui-test` runs and debugging; see [Agent Usage](../features/AGENT_USAGE.md). |
| `PAR_TERM_UI_TEST_SINK` | — | Path of the PTY capture sink for `--ui-test` scripts; expanded in `file_bytes` operands and visible to the config's shell command. See [Agent UI Verification](AGENT_UI_VERIFICATION.md). |
| `CLAUDE_CONFIG_DIR` | `~/.claude` | Claude Code config home; the mux hook installer shows `$CLAUDE_CONFIG_DIR/settings.json` as the settings file it edits. |
| `CODEX_HOME` | `~/.codex` | Codex config home, used by the mux hook installer. |
| `GROK_HOME` | `~/.grok` | Grok config home, used by the mux hook installer. |

---

## Git and Badge Variables

These optional environment variables can be set by external scripts or shell integrations to provide contextual information displayed in the tab bar and status line.

| Variable | Default | Description |
|----------|---------|-------------|
| `GIT_BRANCH` | (computed) | Current git branch name. If unset, par-term runs `git rev-parse --abbrev-ref HEAD` as a fallback. Used in snippet variable substitution (`${git_branch}`). |
| `GIT_COMMIT` | (computed) | Current git commit hash (short form). If unset, par-term runs `git rev-parse --short HEAD` as a fallback. Used in snippet variable substitution (`${git_commit}`). |
| `TTY` | — | TTY device path for the shell. Read by the badge system for display in the status line. |

---

## Test Harness Variables (Test-Only)

These variables are read only by test code and have no effect on the released binaries. Most of them drive the bundled-shader snapshot and timing harness in `par-term-render/src/custom_shader_renderer/snapshot_tests.rs` (`#[ignore]`d tests; see [Measuring Performance](MEASURING_PERFORMANCE.md) for the bench invocation and the meanings of its output). Two more drive dedicated diagnostic tests: an attach-torture regression in `src/app/tmux_handler/notifications/mux_attach_torture_tests.rs` and a child-process re-exec test in `src/debug.rs`.

| Variable | Default | Description |
|----------|---------|-------------|
| `PAR_TERM_ATTACH_TORTURE_CYCLES` | `10` | Cycle count for the `#[ignore]`d mux attach-torture regression (`cargo test -p par-term --lib mux_attach_torture -- --ignored --nocapture`). Each cycle launches its own par-mux daemon and asserts the client mirror's screen stays byte-exact across relaunches. |
| `PAR_TERM_CHILD_OPEN_LOG` | unset | Set (to any value) by the `unopenable_log_path_is_reported_on_stderr` test in `src/debug.rs` when it re-execs the test binary; the child takes the branch that opens a deliberately unopenable debug-log path so the stderr report can be asserted. Not a user-facing knob. |
| `PAR_TERM_SHADER_SNAPSHOT_DIR` | unset | Output directory for snapshot PNGs, `diff.txt`, and `bench.txt`. |
| `PAR_TERM_SHADER_SNAPSHOT_BASELINE` | unset | When set, compare every rendered PNG against a same-named baseline image and write a diff table to `diff.txt`. |
| `PAR_TERM_SHADER_SNAPSHOT_BENCH` | unset | Set to a frame count to time that many frames at 2560x1600 (after 10 warm-up frames) instead of writing snapshots; results report GPU-timestamp or wall-clock median and p90 per shader to `bench.txt`. |
| `PAR_TERM_SHADER_SNAPSHOT_ONLY` | unset | Render only the shader whose file stem matches. |
| `PAR_TERM_SHADER_SNAPSHOT_TIME` | `1.37` | Override the `iTime` uniform; cursor, key, and command event ages shift by the same delta. |
| `PAR_TERM_SHADER_SNAPSHOT_CURSOR_STYLE` | `block` | Cursor style for the render: `block`, `bar`, or `underline`. |
| `PAR_TERM_SHADER_SNAPSHOT_PREVIOUS_CURSOR_STYLE` | unset | Previous cursor's style, to exercise style-change effects. |
| `PAR_TERM_SHADER_SNAPSHOT_CURSOR_CHANGE_AGE` | pinned | Seconds since the cursor last changed. |
| `PAR_TERM_SHADER_SNAPSHOT_CURSOR_SHADER_COLOR` | unset | Replaces the `cursor_shader_color` uniform as `r,g,b` (0-255). |
| `PAR_TERM_SHADER_SNAPSHOT_UNIFORMS` | unset | Control overrides as `key=value,...`. |

---

## Config Variable Substitution

Inside `config.yaml`, you can reference environment variables using `${VAR_NAME}` syntax:

```yaml
font_family: "${PAR_TERM_FONT:-JetBrains Mono}"
shell: "${SHELL}"
```

### Syntax

| Form | Behavior |
|------|----------|
| `${VAR}` | Replaced with the value of `VAR`. Left unchanged if `VAR` is unset. |
| `${VAR:-default}` | Replaced with the value of `VAR`, or `default` if `VAR` is unset. |
| `$${VAR}` | Escaped form — produces the literal string `${VAR}` without substitution. |

### Allowlist

By default, only the following variable categories are substituted. References to other variables are left unchanged and a warning is logged.

- The standard allowlist defined in `par-term-config/src/config/env_vars.rs` (`ALLOWED_ENV_VARS`): `HOME`, `USER`, `USERNAME`, `LOGNAME`, `USERPROFILE`, `SHELL`, `TERM`, `LANG`, `COLORTERM`, `TERM_PROGRAM`, the five `XDG_*` directories, `PATH`, `TMPDIR`, `TEMP`, `TMP`, `DISPLAY`, `WAYLAND_DISPLAY`, `HOSTNAME`, `HOST`, `EDITOR`, `VISUAL`, `PAGER`, `APPDATA`, and `LOCALAPPDATA`.
- Any variable prefixed with `PAR_TERM_`
- Any variable prefixed with `LC_` (locale variables)

> **Note:** `TERM_PROGRAM_VERSION`, `ITERM_SESSION_ID`, `__PAR_TERM`, `KITTY_WINDOW_ID`, `KITTY_PID`, `TTY`, `GIT_BRANCH`, and `GIT_COMMIT` are set or read by par-term at runtime but are **not** on the config-substitution allowlist. (`LC_TERMINAL` and `LC_TERMINAL_VERSION` are substituted via the `LC_` prefix rule above.)

To allow substitution of all environment variables (including secrets — use with caution):

```yaml
allow_all_env_vars: true
```

---

## Related Documentation

- [Configuration Reference](../CONFIG_REFERENCE.md) — All configuration options
- [Getting Started](GETTING_STARTED.md) — Installation and first-launch walkthrough
- [Debug Logging](../LOGGING.md) — Detailed logging documentation
