#!/usr/bin/env bash
# script-02: GLSL->WGSL transpiler emits O(depth^2) bytes for nested blocks (quadratic amplification).
# depth 2200 nested `while` (18 KB file) -> ~112 MB of WGSL and >500 MB RSS. Offline: no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }
IN="$T/repro-script-02"; mkdir -p "$IN"
python3 -c "open('$IN/flat_if_2000.glsl','w').write('void mainImage(out vec4 c, in vec2 p){'+'if(true){c=vec4(1.0);}'*2000+'}\n')"
python3 -c "
for d in (500,1000,2000):
    open('$IN/nest_while_%d.glsl'%d,'w').write('void mainImage(out vec4 c, in vec2 p){'+'while(false){'*d+'c=vec4(1.0);'+'}'*d+'}\n')"
# RSS wrapper (fork/exec + wait4 -> ru_maxrss), kept outside the input dir
cat > "$T/rss_script02.py" <<'PY'
import os, sys, time
t0=time.time(); pid=os.fork()
if pid==0: os.execvp(sys.argv[1], sys.argv[1:])
_, st, ru = os.wait4(pid, 0)
print("WRAP exit=%d rss_kb=%d elapsed_ms=%d" % (os.waitstatus_to_exitcode(st), ru.ru_maxrss, int((time.time()-t0)*1000)), file=sys.stderr)
PY
rc=1
for f in flat_if_2000 nest_while_500 nest_while_1000 nest_while_2000; do
  out=$(clean timeout 60 python3 -I "$T/rss_script02.py" timeout 60 "$DRV" shader-transpile "$IN/$f.glsl" 2>&1); e=$?
  bytes=$(echo "$out" | grep -o 'wgsl-bytes=[0-9]*' | cut -d= -f2)
  echo "$f: exit=$e $(echo "$out" | grep -o 'rss_kb=[0-9]* elapsed_ms=[0-9]*') wgsl-bytes=$bytes"
  case $f in
    nest_while_500) b500=$bytes;; nest_while_2000) b2000=$bytes;;
  esac
done
rm -rf "$IN" "$T/rss_script02.py"
# quadratic: 4x depth -> ~16x bytes (linear would be ~4x)
ratio=$(( b2000 / b500 ))
echo "bytes(2000)/bytes(500) = $ratio (linear ~4, quadratic ~16)"
if [ "$ratio" -gt 10 ]; then echo "DEFECT REPRODUCED: output grows quadratically with nesting depth"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
