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
