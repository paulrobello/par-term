#!/usr/bin/env bash
# script-06: transpiler error messages: BOM rejected as UnexpectedCharacter; wrong-arity mainImage -> "Unknown function";
# naga debug internals (WithSpan { inner: ... handle: [15] }) leaked; a 1 MB identifier echoed verbatim. Offline.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-06"; mkdir -p "$IN"
B='void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(1.0);}'
printf '\xef\xbb\xbf'"$B\n" > "$IN/bom.glsl"
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord, in vec2 extra){fragColor = vec4(1.0);}\n' > "$IN/threeparam.glsl"
printf 'void mainImage(out vec4 fragColor, in vec2 fragCoord){int x = 1.5; fragColor = vec4(float(x));}\n' > "$IN/intfloat.glsl"
python3 -c "open('$IN/bigident.glsl','w').write('void mainImage(out vec4 fragColor, in vec2 fragCoord){float '+'a'*1000000+'=1.0; fragColor = vec4(1.0);}\n')"
python3 -c "open('$IN/bigident_bad.glsl','w').write('void mainImage(out vec4 fragColor, in vec2 fragCoord){fragColor = vec4(float('+'a'*1000000+'));}\n')"
echo "== BOM"; clean timeout 30 "$DRV" shader-transpile "$IN/bom.glsl" | cut -c1-160; echo "exit=${PIPESTATUS[0]}"
echo "== 3-param mainImage"; clean timeout 30 "$DRV" shader-transpile "$IN/threeparam.glsl" | cut -c1-160
echo "== int x = 1.5"; clean timeout 30 "$DRV" shader-transpile "$IN/intfloat.glsl" | cut -c1-200
echo "== undefined 1 MB identifier (error length):"; clean timeout 30 "$DRV" shader-transpile "$IN/bigident_bad.glsl" > "$IN/out.txt"; echo "exit=$? bytes=$(wc -c < "$IN/out.txt")"
rm -rf "$IN"
