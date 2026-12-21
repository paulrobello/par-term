#!/usr/bin/env bash
# update-04: extract_bundle has no per-entry/total uncompressed-size cap (zip bomb). 200 MB from ~200 KB.
# No server; no slot. exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-04; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/staged"
python3 -I - "$T/z.zip" <<'PY'
import zipfile,sys
zi=zipfile.ZipInfo("par-term.app/bomb.bin"); zi.compress_type=zipfile.ZIP_DEFLATED; zi.external_attr=(0o644<<16)
with zipfile.ZipFile(sys.argv[1],"w") as z: z.writestr(zi,bytes(200*1024*1024))
PY
echo "zip bytes: $(stat -c %s "$T/z.zip")"
t0=$(date +%s%N)
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-extract "$T/x/staged" "$T/z.zip" 2>&1); ec=$?
ms=$(( ($(date +%s%N)-t0)/1000000 )); sz=$(stat -c %s "$T/x/staged/bomb.bin" 2>/dev/null || echo none)
echo "driver exit=$ec ${ms}ms out=$(echo "$out"|tr '\n' '|') extracted_bytes=$sz"
if [ "$ec" = 0 ] && [ "$sz" -ge 209715200 ]; then echo "DEFECT: 200 MiB written from a 200 KB archive, no cap, no warning"; rm -f "$T/x/staged/bomb.bin"; exit 0; fi
echo "OK"; exit 1
