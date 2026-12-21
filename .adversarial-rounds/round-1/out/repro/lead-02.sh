#!/usr/bin/env bash
# lead-02: the par_term_mux LIBRARY client's connect_or_spawn (par-term's attach path) accepts a daemon
# name containing "/../.." and derives the socket path by plain concatenation, so the daemon's socket lands
# OUTSIDE $XDG_RUNTIME_DIR (and intermediate directories are created) - while the par-mux CLI rejects the
# very same name ("invalid daemon name ... use letters, digits, . _ -"). Exit 0 iff the defect reproduces.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
BIN="$WS/bin/par-mux"; DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/lead; RUN="$T/run"
rm -rf "$RUN" "$T/trav.sock"; mkdir -p "$RUN" "$T/home" "$T/tmp"; chmod 700 "$RUN"
clean() { env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$RUN" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$@"; }
NAME="sub/../../trav"
SOCK="$RUN/par-mux-sub/../../trav.sock"
echo "== CLI with the same name:"
clean "$BIN" --no-attach "$NAME" > "$T/cli.out" 2>&1; echo "cli rc=$? :: $(head -1 "$T/cli.out" | cut -c1-150)"
echo "== library client: adv-driver mux-spawn '$NAME' version"
out=$(clean "$DRV" mux-spawn "$NAME" version 2>&1); echo "lib rc=$? :: $(printf '%s' "$out" | head -2 | tr '\n' ' ' | cut -c1-150)"
srv=$(clean "$BIN" --list-servers 2>/dev/null | grep -F "trav.sock" | head -1); echo "list-servers: $(printf '%s' "$srv" | cut -c1-170)"
outside=no
[ -S "$T/trav.sock" ] && outside=yes
echo "socket outside XDG_RUNTIME_DIR ($T/trav.sock exists): $outside"
[ -d "$RUN/par-mux-sub" ] && echo "intermediate directory created: $RUN/par-mux-sub"
# teardown: sanctioned stop through the daemon's own socket, bounded wait on its recorded pid
pid=$(printf '%s' "$srv" | sed -n 's/.*pid=\([0-9]*\).*/\1/p')
clean "$BIN" --socket "$SOCK" --stop >/dev/null 2>&1
i=0; while [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && [ $i -lt 200 ]; do sleep 0.05; i=$((i+1)); done
if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then echo "TEARDOWN-DEADLINE: spawned daemon $pid still alive"; kill -9 "$pid"; fi
rm -rf "$RUN/par-mux-sub" "$T/trav.sock" "$T/cli.out"
if [ "$outside" = yes ]; then echo "REPRODUCED: socket placed at $T/trav.sock via '$NAME' (library path only)"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
