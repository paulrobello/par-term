#!/bin/bash
# protocol-01: `par-mux --socket S --stop` with no daemon prints an error line but exits 0.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/protocol-repro-01; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run"
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "no free slot"; exit 1; }
echo "$$ $(date -u +%H:%M:%S) protocol-repro" > "/tmp/mux-slots/$SLOT/owner.pid"
SK="/tmp/mux-slots/$SLOT/daemon.sock"
rc=0
for i in 1 2 3; do
  out=$(timeout 15 env -i PATH=/usr/bin:/bin HOME="$T/home" XDG_STATE_HOME="$T/home/.local/state" "$BIN" --socket "$SK" --stop 2>&1); e=$?
  echo "run $i: exit=$e  stderr: $out"
  [ "$e" -eq 0 ] && [ "$rc" -eq 0 ] && rc=0 || rc=1
done
rm -f "/tmp/mux-slots/$SLOT/owner.pid"; rmdir "/tmp/mux-slots/$SLOT" 2>/dev/null; rm -rf "$T"
if [ "$rc" -eq 0 ]; then echo "REPRODUCED: --stop with no daemon exits 0 after printing an error"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
