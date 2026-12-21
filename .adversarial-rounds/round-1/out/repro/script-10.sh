#!/usr/bin/env bash
# script-10: `par-mux plugin install --trust` always writes $XDG_STATE_HOME/par-mux/plugins, but a daemon started
# with --state-dir reads <state-dir>/par-mux/plugins, so `plugin list` says installed while the daemon never
# loads the plugin (reload-config is a no-op for it). Needs ONE slot (one daemon). Exit 0 iff reproduced.
set -u
BIN="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/par-mux"
T=/tmp/mux-test/script; H="$T/repro-script-10-home"; rm -rf "$H"; mkdir -p "$H/home" "$H/tmp" "$H/run" "$H/cfg" "$H/data"; chmod 700 "$H/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$H/home" XDG_CONFIG_HOME="$H/cfg" XDG_DATA_HOME="$H/data" XDG_STATE_HOME="$H/home/.local/state" XDG_RUNTIME_DIR="$H/run" XDG_CACHE_HOME="$H/home/.cache" TMPDIR="$H/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
mkdir -p /tmp/mux-slots; slot=""; for i in 1 2 3; do mkdir "/tmp/mux-slots/$i" 2>/dev/null && { slot=$i; break; }; done
[ -n "$slot" ] || { echo "NO SLOT FREE"; exit 1; }
S=/tmp/mux-slots/$slot; echo "$$ $(date -u +%H:%M:%S) script-repro-10" > "$S/owner.pid"; mkdir -p "$S/state"
clean "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive > "$S/daemon.log" 2>&1 &
echo $! > "$S/server.pid"; pid=$!
for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && break; sleep 0.05; done
cmd() { clean "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
cmd "new-session -s r -x 80 -y 24" > /dev/null
mkdir -p "$T/repro-script-10-src"; printf 'name = "marker"\nversion = "1"\n[[hook]]\nevent = "window-add"\ncommand = "touch %s/hook-ran"\n' "$T" > "$T/repro-script-10-src/par-mux-plugin.toml"
rm -f "$T/hook-ran"
clean "$BIN" plugin install --trust "$T/repro-script-10-src" > /dev/null
echo "plugin list: $(clean "$BIN" plugin list)"
cmd "reload-config" > /dev/null; cmd "new-window -n w" > /dev/null; sleep 1.5
echo "plugin loaded lines in daemon log: $(grep -c 'plugin marker' "$S/daemon.log")"
if [ -e "$T/hook-ran" ]; then echo "hook ran: DEFECT NOT REPRODUCED"; rc=1; else echo "hook-ran absent although plugin list shows it installed: daemon read $S/state/par-mux/plugins, CLI wrote $H/home/.local/state/par-mux/plugins"; rc=0; fi
clean "$BIN" --socket "$S/daemon.sock" --stop > /dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
kill -0 "$pid" 2>/dev/null && echo "TEARDOWN-DEADLINE: $pid alive"
rm -rf "$S/state" "$S/daemon.log" "$S/owner.pid" "$S/server.pid"; rmdir "$S" 2>/dev/null; rm -rf "$H" "$T/repro-script-10-src"
exit $rc
