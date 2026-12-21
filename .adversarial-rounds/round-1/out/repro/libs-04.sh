#!/usr/bin/env bash
# libs-04: ssh config parser drops aliases containing = (Host a=b)  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-04-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-04.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "Host a=b\n  HostName real\nHost c=d e\n" > "$W/eqdrop"
echo "== target:"; o=$(run ssh-config "$W/eqdrop"); echo "$o"
echo "== oracle (ssh -G):"; command -v ssh >/dev/null 2>&1 && { env -i PATH=/usr/bin:/bin HOME="$H" ssh -G -F "$W/eqdrop" a=b 2>&1 | grep -E "^hostname "; }

rm -rf "$H" "$W"

if echo "$o" | /bin/grep -q "hosts=0"; then echo "REPRODUCED: both aliases (a=b, c=d, e) dropped"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
