#!/usr/bin/env bash
# script-03: mainImage's input parameter is only recognised when literally named fragCoord; any other
# (valid GLSL / valid on Shadertoy) name is rejected with a misleading UnknownVariable error. Offline, no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-03"; mkdir -p "$IN"
printf 'void mainImage(out vec4 fragColor, in vec2 uv){fragColor = vec4(uv, 0.0, 1.0);}\n' > "$IN/param_uv.glsl"
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(fragCoord, 0.0, 1.0);}\n' > "$IN/param_fragCoord.glsl"
printf 'void mainImage(out vec4 fragColor){fragColor = vec4(fragCoord.x);}\n' > "$IN/noparam.glsl"
echo "== control (parameter named fragCoord)"; clean timeout 30 "$DRV" shader-transpile "$IN/param_fragCoord.glsl"; echo "exit=$?"
rc=1
echo "== attack (parameter named uv)"; out=$(clean timeout 30 "$DRV" shader-transpile "$IN/param_uv.glsl"); e=$?; echo "$out"; echo "exit=$e"
echo "$out" | grep -q 'UnknownVariable("uv")' && rc=0
echo "== variant: no in-parameter, body uses fragCoord"; clean timeout 30 "$DRV" shader-transpile "$IN/noparam.glsl"; echo "exit=$?"
rm -rf "$IN"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED: valid entry-point parameter name rejected with misleading error" || echo "NOT REPRODUCED"
exit $rc
