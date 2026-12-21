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
