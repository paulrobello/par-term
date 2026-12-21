#!/usr/bin/env bash
# update-03: extract_bundle reports success with zero files extracted when the first '.app/' entry is a skipped zip-slip name.
# No server; no slot. exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-03; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/staged"
python3 -I - "$T/z.zip" <<'PY'
import zipfile,sys
with zipfile.ZipFile(sys.argv[1],"w") as z:
    for nm,d in [("../../x.app/y",b"e"),("par-term.app/Contents/Info.plist",b"plist"),("par-term.app/ok.txt",b"ok")]:
        zi=zipfile.ZipInfo(nm); zi.external_attr=(0o644<<16); z.writestr(zi,d)
PY
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-extract "$T/x/staged" "$T/z.zip" 2>&1); ec=$?
n=$(find "$T/x/staged" -mindepth 1 | wc -l)
echo "driver exit=$ec out=$(echo "$out"|tr '\n' '|') files_extracted=$n"
if [ "$ec" = 0 ] && [ "$n" = 0 ]; then echo "DEFECT: Ok(\"extracted\") with 0 files; legit entries silently dropped"; exit 0; fi
echo "OK"; exit 1
