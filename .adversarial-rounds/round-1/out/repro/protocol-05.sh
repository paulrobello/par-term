#!/bin/bash
# protocol-05: --stop against a SIGSTOPped daemon blocks ~30 s (STOP_DEADLINE) while --cmd gives up at 10 s
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-05; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/state"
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

REAL=$(pgrep -f "par-mux --socket $SK" | head -1); [ -n "$REAL" ] || REAL=$DPID
kill -STOP "$REAL"; sleep 0.2
t0=$(date +%s%N); o=$(TMO_OVERRIDE=15 cli --cmd "list-windows"); e=$?; echo "SIGSTOPped daemon, --cmd list-windows: exit=$e after $(( ($(date +%s%N)-t0)/1000000 )) ms : $o"
t0=$(date +%s%N); o=$(TMO_OVERRIDE=40 cli --stop); e=$?; ms=$(( ($(date +%s%N)-t0)/1000000 )); echo "SIGSTOPped daemon, --stop: exit=$e after $ms ms : $o"
kill -CONT "$REAL" 2>/dev/null
if [ "$e" -eq 124 ] || [ "$ms" -ge 25000 ]; then echo "REPRODUCED: --stop blocked for the stop budget while --cmd failed at ~10 s"; return 0; fi
echo "NOT REPRODUCED (stop returned in $ms ms)"; return 1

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
