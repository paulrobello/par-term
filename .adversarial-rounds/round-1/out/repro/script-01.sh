#!/usr/bin/env bash
# script-01: GLSL->WGSL transpiler aborts (stack overflow, SIGABRT/exit 134) on deeply nested `if` / parentheses.
# Offline: no slot, no server. Exit 0 iff the defect reproduces.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
IN="$T/repro-script-01"; mkdir -p "$IN"
# control: 1000-deep nesting is accepted
python3 -c "d=1000; open('$IN/if_1000.glsl','w').write('void mainImage(out vec4 c, in vec2 p){'+'if(true){'*d+'c=vec4(1.0);'+'}'*d+'}\n')"
# attack: 2300-deep nested if (17 KB file); 4800-deep nested parentheses (10 KB file)
python3 -c "d=2300; open('$IN/if_2300.glsl','w').write('void mainImage(out vec4 c, in vec2 p){'+'if(true){'*d+'c=vec4(1.0);'+'}'*d+'}\n')"
python3 -c "d=4800; open('$IN/paren_4800.glsl','w').write('void mainImage(out vec4 c, in vec2 p){c=vec4('+'('*d+'1.0'+')'*d+');}\n')"
echo "== control: nested if depth 1000"
clean timeout 30 "$DRV" shader-transpile "$IN/if_1000.glsl"; echo "exit=$?"
rc=0
for f in if_2300 paren_4800; do
  echo "== attack: $f ($(wc -c < "$IN/$f.glsl") bytes)"
  for i in 1 2 3; do
    out=$(clean timeout 30 "$DRV" shader-transpile "$IN/$f.glsl" 2>&1); e=$?
    echo "run $i: exit=$e $(echo "$out" | grep -o 'stack overflow' | head -1)"
    [ "$e" -eq 134 ] || rc=1
  done
done
rm -rf "$IN"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED: transpiler aborted with stack overflow (exit 134)" || echo "NOT REPRODUCED"
exit $rc
