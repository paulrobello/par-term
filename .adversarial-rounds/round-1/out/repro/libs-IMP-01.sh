#!/usr/bin/env bash
# libs-IMP-01: F13-F24 are not named keys  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-IMP-01-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-IMP-01.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "F12\nF13\nF19\nF24\n" > "$W/keys"
o=$(run kb-parse "$W/keys"); echo "$o"

rm -rf "$H" "$W"

if echo "$o" | /bin/grep -q "Unknown key: .F13"; then echo "REPRODUCED: F13+ unsupported"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
