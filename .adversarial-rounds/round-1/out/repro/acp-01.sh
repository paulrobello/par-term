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
