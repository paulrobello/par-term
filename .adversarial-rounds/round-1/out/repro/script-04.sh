#!/usr/bin/env bash
# script-04: using the standard GLSL builtin gl_FragCoord makes the transpiler's WGSL post-processing fail with an
# internal error (naga output pattern dump). Offline, no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-04"; mkdir -p "$IN"
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(gl_FragCoord.x, 0.0, 0.0, 1.0);}\n' > "$IN/glfrag.glsl"
for i in 1 2; do out=$(clean timeout 30 "$DRV" shader-transpile "$IN/glfrag.glsl"); e=$?; echo "run $i: exit=$e $(echo "$out" | cut -c1-330)"; echo "$out" | grep -q 'WGSL post-processing failed' && rc=0; done
rm -rf "$IN"
[ "${rc:-1}" -eq 0 ] && echo "DEFECT REPRODUCED: internal post-processing error exposed to the user" || echo "NOT REPRODUCED"
