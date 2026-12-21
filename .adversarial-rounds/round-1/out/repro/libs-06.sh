#!/usr/bin/env bash
# libs-06: TmuxLayout::parse ignores the checksum and trailing garbage (real tmux validates)  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-06-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-06.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "0000,80x24,0,0{40x24,0,0,1,39x24,41,0,2}\n" > "$W/a.txt"
printf "80x24,0,0,0,extra\n" > "$W/b.txt"
printf "8205,80x24,0,0{40x24,0,0,0,39x24,41,0,1}\n" > "$W/real.txt"
echo "== placeholder checksum:"; oa=$(run tmux-layout "$W/a.txt"); echo "$oa" | cut -c1-110
echo "== trailing garbage:";     ob=$(run tmux-layout "$W/b.txt"); echo "$ob" | cut -c1-110
echo "== real tmux dump (3.5a):"; or=$(run tmux-layout "$W/real.txt"); echo "$or" | cut -c1-110
echo "oracle (recorded in out/evidence/libs/tmux-differential.txt): tmux 3.5a select-layout rejects 0000,80x24,0,0{...} with \"invalid layout\" (exit 1) and accepts its own dump."

rm -rf "$H" "$W"

if echo "$oa" | /bin/grep -q "exit=0" && echo "$ob" | /bin/grep -q "exit=0"; then echo "REPRODUCED: placeholder checksum and trailing garbage accepted"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
