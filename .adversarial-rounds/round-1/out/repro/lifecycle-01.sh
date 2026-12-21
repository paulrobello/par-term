#!/bin/bash
# lifecycle-01: a fresh par-mux daemon auto-removes exited panes (remain-on-exit=off)
# while ref/MUX.md says "Exited panes are held, not closed" by default.
# Exit 0 iff the defect reproduces (exited pane's window vanishes on a fresh daemon).
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/lifecycle-repro01; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_STATE_HOME="$T/home/.local/state" XDG_DATA_HOME="$T/home/.local/share" XDG_CACHE_HOME="$T/home/.cache" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash LANG=C.UTF-8 TERM=xterm-256color "$@"; }
# slot
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "NO FREE SLOT"; exit 2; }
S=/tmp/mux-slots/$SLOT; echo "$$ $(date -u +%H:%M:%S) lifecycle-01-repro" > "$S/owner.pid"
mkdir -p "$S/state" "$S/work"
clean "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 &
DPID=$!; echo $DPID > "$S/server.pid"
for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && break; sleep 0.05; done
cmd() { clean "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
DEFECT=1
cleanup() {
  clean "$BIN" --socket "$S/daemon.sock" --stop >/dev/null 2>&1
  for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || break; sleep 0.05; done
  kill -0 "$DPID" 2>/dev/null && { echo "TEARDOWN-DEADLINE: daemon $DPID still alive"; DEFECT=1; }
  rm -rf "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
}
echo "== show-options on a fresh daemon (daemon defaults):"
cmd "show-options" | grep -E 'remain-on-exit|exit-empty'
cmd "new-session -d -s t 'sleep 600'"; sleep 0.3
BEFORE=$(cmd "list-windows -a" | wc -l)
cmd "new-window -t t -n exitwin 'sh -c \"exit 3\"'"; sleep 1
echo "== list-windows -a one second after the pane's process exited:"
cmd "list-windows -a"
echo "== list-panes -a:"
cmd "list-panes -a"
AFTER=$(cmd "list-windows -a" | wc -l)
if [ "$AFTER" -eq "$BEFORE" ] && ! cmd "list-windows -a" | grep -q exitwin; then
  echo "OBSERVED: exited pane removed outright (window exitwin gone); remain-on-exit=off by default"
  echo "DOC: ref/MUX.md:138 'Exited panes are held, not closed.' ... 'A daemon running with pane auto-remove (remain-on-exit = false) never holds panes'"
  DEFECT=0
else
  echo "pane held: no defect"
fi
cleanup
echo "exit=$DEFECT"
exit $DEFECT
