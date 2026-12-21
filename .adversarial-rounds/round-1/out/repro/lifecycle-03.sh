#!/bin/bash
# lifecycle-03: split-window -t <session-name> is refused ("no such pane: NAME") while
# new-window -t <session-name> and split-window -t $N work. Inconsistent target grammar.
# Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/lifecycle-repro03; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
E() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_STATE_HOME="$T/home/.local/state" XDG_DATA_HOME="$T/home/.local/share" XDG_CACHE_HOME="$T/home/.cache" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash LANG=C.UTF-8 TERM=xterm-256color "$@"; }
cmd() { E "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "NO FREE SLOT"; exit 2; }
S=/tmp/mux-slots/$SLOT; echo "$$ $(date -u +%H:%M:%S) lifecycle-03-repro" > "$S/owner.pid"
mkdir -p "$S/state" "$S/work"
E "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
WPID=$!; for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && break; sleep 0.05; done
DEFECT=1
cleanup() {
  E "$BIN" --socket "$S/daemon.sock" --stop >/dev/null 2>&1
  for i in $(seq 1 200); do kill -0 "$WPID" 2>/dev/null || break; sleep 0.05; done
  kill -0 "$WPID" 2>/dev/null && { echo "TEARDOWN-DEADLINE: wrapper $WPID still alive"; DEFECT=1; }
  rm -f "$S/daemon.sock" "$S/server.pid" "$S/owner.pid"; rm -rf "$S/state" "$S/work" "$S/daemon.log"; rmdir "$S" 2>/dev/null
}
cmd "new-session -d -s t 'sleep 600'"; sleep 0.3
echo "new-window -t t      -> $(cmd 'new-window -t t' 2>&1) rc=$?"
echo "split-window -t \$0   -> $(cmd 'split-window -t $0 -v' 2>&1) rc=$?"
echo "split-window -t t    -> $(cmd 'split-window -t t -v' 2>&1) rc=$?"
echo "split-window -t @0   -> $(cmd 'split-window -t @0 -v' 2>&1) rc=$?"
if cmd 'split-window -t t -v' >/dev/null 2>&1; then :; else
  if cmd 'split-window -t $0 -v' >/dev/null 2>&1; then
    echo "OBSERVED: session name refused as split target while \$N id and new-window -t <name> accepted"
    DEFECT=0
  fi
fi
cleanup; echo "exit=$DEFECT"; exit $DEFECT
