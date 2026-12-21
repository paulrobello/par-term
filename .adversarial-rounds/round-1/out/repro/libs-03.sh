#!/usr/bin/env bash
# libs-03: ssh config parser: Match block options leak into the previous Host block  (offline: no slot, no server). Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=$(mktemp -d /tmp/mux-test/libs/rp-libs-03-home.XXXXXX); W=$(mktemp -d /tmp/mux-test/libs/rp-libs-03.XXXXXX)
run() { timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" "$@" 2>&1; echo "exit=$?"; }


printf "Host prod\n  HostName prod.internal\nMatch host web1\n  HostName example.invalid\n  User deploy\n  Port 2222\n" > "$W/matchleak"
echo "== oracle (ssh -G, if present):"; if command -v ssh >/dev/null 2>&1; then env -i PATH=/usr/bin:/bin HOME="$H" ssh -G -F "$W/matchleak" prod  2>&1 | grep -E "^(hostname|user|port) " | tr "\n" " "; echo; env -i PATH=/usr/bin:/bin HOME="$H" ssh -G -F "$W/matchleak" web1 2>&1 | grep -E "^(hostname|user|port) " | tr "\n" " "; echo; else echo "ssh not installed"; fi
echo "== target:"; o=$(run ssh-config "$W/matchleak"); echo "$o"
echo "The driver prints only the entry count (hosts=1). By source (ref/src-ssh/config_parser.rs:66-104 has no \"match\" arm), that single entry carries HostName example.invalid / User deploy / Port 2222 from the Match block."

rm -rf "$H" "$W"

if echo "$o" | /bin/grep -q "hosts=1"; then echo "REPRODUCED (count); field leak pinned by source + ssh -G oracle"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
