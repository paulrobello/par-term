#!/usr/bin/env bash
# libs-07: config parser accepts font_size: .nan / .inf  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-07-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-07.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "font_size: .nan\n" > "$W/nan.yaml"
printf "font_size: .inf\n" > "$W/inf.yaml"
printf "scrollback_lines: .nan\n" > "$W/ctl.yaml"
echo "== font_size .nan:";  on=$(run config-parse "$W/nan.yaml"); echo "$on"
echo "== font_size .inf:";  oi=$(run config-parse "$W/inf.yaml"); echo "$oi"
echo "== control scrollback_lines .nan:"; run config-parse "$W/ctl.yaml"

rm -rf "$H" "$W"

if echo "$on" | /bin/grep -q "exit=0" && echo "$oi" | /bin/grep -q "exit=0"; then echo "REPRODUCED: non-finite font_size accepted"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
