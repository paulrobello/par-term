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
