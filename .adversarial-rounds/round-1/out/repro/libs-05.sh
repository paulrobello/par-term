#!/usr/bin/env bash
# libs-05: known_hosts parser turns glob/negation patterns into host entries  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-05-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-05.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "*.example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExample\n!bad.com,ok.com ssh-rsa AAAAC3NzaC1lZDI1NTE5AAAAIExample\n" > "$W/kh"
echo "== target:"; o=$(run ssh-known-hosts "$W/kh"); echo "$o"

rm -rf "$H" "$W"

if echo "$o" | /bin/grep -q "hosts=3"; then echo "REPRODUCED: *.example.com and !bad.com returned as hosts"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
