#!/usr/bin/env bash
# script-09: a hook whose command does not exist fails silently - the daemon logs nothing (no spawn failure, no
# exit status, no stderr), so a plugin author cannot tell why the hook never fires. ONE slot (one daemon).
set -u
BIN="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/par-mux"
T=/tmp/mux-test/script; H="$T/repro-script-09-home"; rm -rf "$H"; mkdir -p "$H/home" "$H/tmp" "$H/run" "$H/cfg" "$H/data"; chmod 700 "$H/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$H/home" XDG_CONFIG_HOME="$H/cfg" XDG_DATA_HOME="$H/data" XDG_STATE_HOME="$H/home/.local/state" XDG_RUNTIME_DIR="$H/run" XDG_CACHE_HOME="$H/home/.cache" TMPDIR="$H/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
mkdir -p /tmp/mux-slots; slot=""; for i in 1 2 3; do mkdir "/tmp/mux-slots/$i" 2>/dev/null && { slot=$i; break; }; done
[ -n "$slot" ] || { echo "NO SLOT FREE"; exit 1; }
S=/tmp/mux-slots/$slot; echo "$$ $(date -u +%H:%M:%S) script-repro-09" > "$S/owner.pid"; mkdir -p "$S/state/par-mux/plugins"
clean "$BIN" --socket "$S/daemon.sock" --state-dir "$S/state" --foreground --keep-alive > "$S/daemon.log" 2>&1 &
echo $! > "$S/server.pid"; pid=$!
for i in $(seq 1 100); do [ -S "$S/daemon.sock" ] && break; sleep 0.05; done
cmd() { clean "$BIN" --socket "$S/daemon.sock" --cmd "$1"; }
cmd "new-session -s r -x 80 -y 24" > /dev/null
mkdir -p "$T/repro-script-09-src"; printf 'name = "bad"\nversion = "1"\n[[hook]]\nevent = "window-close"\ncommand = "/nonexistent/binary --flag"\n[[hook]]\nevent = "window-add"\ncommand = "exit 3"\n' > "$T/repro-script-09-src/par-mux-plugin.toml"
clean "$BIN" plugin install --trust "$T/repro-script-09-src" > /dev/null
cp -r "$H/home/.local/state/par-mux/plugins/." "$S/state/par-mux/plugins/"
cmd "reload-config" > /dev/null; echo "loaded: $(grep -o 'plugin bad v1 loaded ([0-9]* hooks)' "$S/daemon.log")"
cmd "new-window -n w" > /dev/null; sleep 0.5; w=$(cmd "list-windows" | tail -1 | cut -d: -f1); cmd "kill-window -t $w" > /dev/null; sleep 0.5
echo "log lines mentioning WARN/ERROR/hook after the two failures: $(grep -ciE 'WARN|ERROR|hook (failed|exited|spawn)' "$S/daemon.log")"
n=$(grep -ciE 'WARN|ERROR|hook (failed|exited|spawn)' "$S/daemon.log" || true)
sleep 0.5; clean "$BIN" --socket "$S/daemon.sock" --stop > /dev/null 2>&1
for i in $(seq 1 200); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
kill -0 "$pid" 2>/dev/null && echo "TEARDOWN-DEADLINE: $pid alive"
rm -rf "$S/state" "$S/daemon.log" "$S/owner.pid" "$S/server.pid"; rmdir "$S" 2>/dev/null; rm -rf "$H" "$T/repro-script-09-src"
[ "$n" -eq 0 ] && { echo "DEFECT REPRODUCED: hook failures produced no log line"; exit 0; }
echo "NOT REPRODUCED"; exit 1
