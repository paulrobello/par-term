#!/usr/bin/env bash
# libs-01: TmuxControlParser drops 3-field and bare %layout-change (no event, not even Unknown)  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-01-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-01.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "%s" "%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2
" > "$W/three.bin"
printf "%s" "%layout-change @0
" > "$W/bare.bin"
printf "%s" "%layout-change @0 b1e0,80x24,0,0,2 b1e0,80x24,0,0,2 0
" > "$W/four.bin"
echo "== 3-field (what tmux <=3.0 emits):"; o3=$(run tmux-parse "$W/three.bin"); echo "$o3"
echo "== bare:";             ob=$(run tmux-parse "$W/bare.bin");  echo "$ob"
echo "== control, 4-field:";  o4=$(run tmux-parse "$W/four.bin");  echo "$o4"

rm -rf "$H" "$W"

if echo "$o3" | /bin/grep -q "raw=0 converted=0" && echo "$ob" | /bin/grep -q "raw=0 converted=0" && echo "$o4" | /bin/grep -q "raw=1 converted=1"; then echo "REPRODUCED: 3-field/bare layout-change yield no event"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
