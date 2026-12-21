#!/usr/bin/env bash
# script-05: a #version directive on line 1 is rejected with "#version must occur first in shader". Offline, no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-05"; mkdir -p "$IN"
printf '#version 450\nvoid mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(1.0);}\n' > "$IN/v450.glsl"
rc=1
for i in 1 2 3; do out=$(clean timeout 30 "$DRV" shader-transpile "$IN/v450.glsl"); e=$?; echo "run $i: exit=$e $out"; echo "$out" | grep -q 'must occur first' && rc=0; done
echo "first line of input: $(head -1 "$IN/v450.glsl")"
rm -rf "$IN"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED" || echo "NOT REPRODUCED"
exit $rc
