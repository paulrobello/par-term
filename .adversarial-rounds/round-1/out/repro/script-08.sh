#!/usr/bin/env bash
# script-08: par-mux plugin install/preview and plugin list print manifest bytes RAW: ESC/OSC sequences in
# `version`/`description` reach the user's terminal (screen clear, OSC 52 clipboard write); a newline inside a
# hook command makes the preview show an unlabeled second line. No daemon needed. Offline, no slot.
set -u
BIN="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h/bin/par-mux"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
IN="$T/repro-script-08"; rm -rf "$IN" "$T/home/.local/state/par-mux/plugins"; mkdir -p "$IN/ver" "$IN/nl"
cat > "$IN/ver/par-mux-plugin.toml" <<'TOML'
name = "ver"
version = "\x1b[2J\x1b[H\x1b]52;c;CLIP\x07 9.9"
description = "d\x1b]0;pwn\x07"
[[hook]]
event = "session-changed"
command = "true"
TOML
cat > "$IN/nl/par-mux-plugin.toml" <<'TOML'
name = "nl"
version = "1"
[[hook]]
event = "session-changed"
command = "echo a\nrm -rf /tmp/x"
TOML
rc=1
echo "== preview of plugin ver (raw bytes; ESC = 033):"; clean timeout 30 "$BIN" plugin install "$IN/ver" | od -c | head -3
clean timeout 30 "$BIN" plugin install "$IN/ver" > "$IN/preview.out"; n=$(od -c "$IN/preview.out" | grep -c '033'); echo "ESC lines in preview output: $n"
[ "$n" -ge 1 ] && rc=0
echo "== --trust install then plugin list (cat -v):"; clean timeout 30 "$BIN" plugin install --trust "$IN/ver" > /dev/null; clean timeout 30 "$BIN" plugin list | cat -v
echo "== preview of a command with an embedded newline:"; clean timeout 30 "$BIN" plugin install "$IN/nl" | cat -A | sed -n '3,5p'
rm -rf "$IN" "$T/home/.local/state/par-mux/plugins"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED: raw escape bytes in preview output" || echo "NOT REPRODUCED"
exit $rc
