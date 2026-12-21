#!/usr/bin/env bash
# libs-08: keybindings: unparsable binding silently dropped; misleading Multiple-keys errors  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-08-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-08.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "[{\"key\":\"C-a\",\"action\":\"x\"}]" > "$W/reg.json"
printf "windows+a\n+\nU+0041\n" > "$W/keys"
echo "== registry (binding with unparsable key):"; or=$(run kb-registry "$W/reg.json"); echo "$or"
echo "== misleading errors:"; run kb-parse "$W/keys"

rm -rf "$H" "$W"

if echo "$or" | /bin/grep -q "loaded=1 registry=0"; then echo "REPRODUCED: binding loaded then silently dropped"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
