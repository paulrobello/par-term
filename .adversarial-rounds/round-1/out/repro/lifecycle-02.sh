#!/bin/bash
# lifecycle-02: a window whose only pane is held (remain-on-exit on, process exited)
# is saved by --stop but silently DROPPED at restore, because the restarted daemon
# reverts to remain-on-exit=off; the live set-option flip is not persisted.
# Exit 0 iff the defect reproduces (window present before stop, missing after restart).
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
BIN=$WS/bin/par-mux
T=/tmp/mux-test/lifecycle-repro02; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_STATE_HOME="$T/home/.local/state" XDG_DATA_HOME="$T/home/.local/share" XDG_CACHE_HOME="$T/home/.cache" XDG_RUNTIME_DIR="$T/run" TMPDIR="$T/tmp" SHELL=/bin/bash LANG=C.UTF-8 TERM=xterm-256color "$@"; }
mkdir -p /tmp/mux-slots; SLOT=""; for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { SLOT=$n; break; }; done
[ -n "$SLOT" ] || { echo "NO FREE SLOT"; exit 2; }
S=/tmp/mux-slots/$SLOT; echo "$$ $(date -u +%H:%M:%S) lifecycle-02-repro" > "$S/owner.pid"
mkdir -p "$S/state" "$S/work"
start() { clean "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive >"$S/daemon.log" 2>&1 & DPID=$!; echo $DPID > "$S/server.pid"
  for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && return 0; sleep 0.05; done; echo "SOCKET TIMEOUT"; return 1; }
stop() { clean "$BIN" --socket "$S/daemon.sock" --stop; for i in $(seq 1 200); do kill -0 "$DPID" 2>/dev/null || return 0; sleep 0.05; done; echo "TEARDOWN-DEADLINE: daemon $DPID still alive"; return 1; }
cmd() { clean "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
DEFECT=1
start
cmd "set-option remain-on-exit on"
cmd "new-session -d -s t 'sleep 600'"; sleep 0.3
cmd "new-window -t t -n heldwin 'sh -c \"echo HELD-SCREEN; exit 7\"'"; sleep 1
echo "== before --stop (held pane, frozen screen):"
cmd "list-windows -a" | grep heldwin && cmd "list-panes -a -F '#{pane_id} dead=#{pane_dead}'"
cmd "capture-pane -t $(cmd 'list-panes -a -F "#{pane_id} dead=#{pane_dead}"' | awk '$2=="dead=1"{print $1}') -p" | head -1
stop
start
sleep 1
echo "== after restart on the same state dir:"
cmd "list-windows -a"
cmd "show-options" | grep remain-on-exit
if ! cmd "list-windows -a" | grep -q heldwin; then
  echo "OBSERVED: window heldwin (one held pane) was saved but not restored; remain-on-exit reverted to off"
  echo "DOC: ref/MUX.md:138 'A session whose panes have all exited keeps its windows, so it is saved and restored like a live one, and its panes come back as fresh shells.'"
  echo "DOC: par-mux --help --restart: 'it restores the tree the stop just saved'"
  DEFECT=0
else
  echo "window restored: no defect"
fi
stop
rm -rf "$S/state" "$S/work" "$S/daemon.log" "$S/server.pid" "$S/owner.pid"; rmdir "$S" 2>/dev/null
echo "exit=$DEFECT"
exit $DEFECT
