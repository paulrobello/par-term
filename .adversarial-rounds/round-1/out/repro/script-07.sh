#!/usr/bin/env bash
# script-07: FontData::new accepts any >=4-byte blob with a known sfnt magic ('true', 'OTTO', 00 01 00 00) as a
# "valid" font; shaping it silently yields 0 glyphs with no error. Offline, no slot.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
DRV="$WS/bin/adv-driver"
T=/tmp/mux-test/script; mkdir -p "$T/home" "$T/tmp" "$T/run"; chmod 700 "$T/run"
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 SHELL=/bin/bash "$@"; }

IN="$T/repro-script-07"; mkdir -p "$IN"
printf 'true' > "$IN/four_true.ttf"; printf 'OTTO' > "$IN/four_otto.ttf"; printf '\x00\x01\x00\x00' > "$IN/four_00010000.ttf"; printf 'xxxx' > "$IN/four_xxxx.ttf"
head -c 4 /usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf > "$IN/trunc4.ttf"
head -c 4640 /usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf > "$IN/trunc4640.ttf"
for f in four_true four_otto four_00010000 four_xxxx trunc4; do printf '%-14s load: %s | shape(abc): %s\n' "$f" "$(clean timeout 10 "$DRV" font-load "$IN/$f.ttf" | tr -d '\n')" "$(clean timeout 10 "$DRV" font-shape "$IN/$f.ttf" abc | tr '\n' ' ')"; done
echo "trunc4640 (first 4640 bytes of DejaVuSansMono): $(clean timeout 10 "$DRV" font-shape "$IN/trunc4640.ttf" abc | tr '\n' ' ')"
echo "full DejaVuSansMono: $(clean timeout 10 "$DRV" font-shape /usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf abc | tr '\n' ' ')"
rc=0; for f in four_true four_otto four_00010000; do clean timeout 10 "$DRV" font-load "$IN/$f.ttf" | grep -q "ok=true" || rc=1; done
clean timeout 10 "$DRV" font-shape "$IN/four_true.ttf" abc >/dev/null 2>&1
rm -rf "$IN"
[ $rc -eq 0 ] && echo "DEFECT REPRODUCED: 4-byte garbage accepted as a font" || echo "NOT REPRODUCED"; exit $rc
