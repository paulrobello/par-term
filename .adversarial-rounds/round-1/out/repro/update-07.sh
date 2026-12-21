#!/usr/bin/env bash
# update-07: check_file_status follows '..' paths listed in manifest.json outside the manifest dir (hash oracle).
# No server; no slot. exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-07; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/app"
printf 'CANARY-CONTENT' > "$T/canary.txt"; h=$(sha256sum "$T/canary.txt" | cut -d' ' -f1)
printf '{"version":"1","generated":"x","files":[{"path":"../../canary.txt","sha256":"%s","type":"shader"}]}' "$h" > "$T/app/manifest.json"
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-status "$T/app" ../../canary.txt 2>&1); ec=$?
echo "driver exit=$ec out=$(echo "$out"|tr '\n' '|')"
if echo "$out" | grep -q "status=Unchanged"; then echo "DEFECT: a path outside the manifest dir was hashed and reported Unchanged"; exit 0; fi
echo "OK"; exit 1
