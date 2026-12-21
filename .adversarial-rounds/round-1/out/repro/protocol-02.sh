#!/bin/bash
# protocol-02: a dangling `-t` (no value) on list-windows / list-panes is silently dropped (untargeted query, exit 0),
# while adopt-pane/kill-pane/report-state refuse it. Exit 0 iff the inconsistency reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-02; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/state"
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
cmd "new-session -d -s main sleep 600 # protocol-repro-tag" >/dev/null
rc=1
for c in "list-windows -t" "list-panes -t"; do
  o=$(cmd "$c"); e=$?; echo "\$ par-mux --cmd '$c' -> exit=$e : $(echo "$o" | tr '\n' '|')"
  [ "$e" -eq 0 ] || rc=1
done
for c in "adopt-pane -t" "report-state -t"; do
  o=$(cmd "$c"); e=$?; echo "\$ par-mux --cmd '$c' -> exit=$e : $(echo "$o" | tr '\n' '|')"
done
a=$(cmd "list-windows -t" >/dev/null; echo $?); b=$(cmd "report-state -t" >/dev/null; echo $?)
[ "$a" -eq 0 ] && [ "$b" -ne 0 ] && rc=0
# teardown
timeout 40 env -i PATH=/usr/bin:/bin HOME="$T/home" "$BIN" --socket "$SK" --stop >/dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
kill -0 "$DPID" 2>/dev/null && echo "TEARDOWN-DEADLINE: daemon $DPID still alive"
rm -rf "$T" "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
[ "$rc" -eq 0 ] && { echo "REPRODUCED: dangling -t accepted by list-* and refused by others"; exit 0; }
echo "NOT REPRODUCED"; exit 1
