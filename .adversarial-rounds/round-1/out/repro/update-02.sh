#!/usr/bin/env bash
# update-02: extraction error message embeds attacker-controlled entry names unescaped (ESC/OSC -> terminal injection).
# No server; no slot. exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-02; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/staged"
python3 -I - "$T/z.zip" <<'PY2'
import zipfile,sys
# one entry whose name is 508 bytes (k*508): build it, then overwrite 8 k's with ESC ]0;pwn BEL (same length)
with zipfile.ZipFile(sys.argv[1],"w") as z:
    zi=zipfile.ZipInfo("par-term.app/"+"k"*508); zi.external_attr=(0o644<<16); z.writestr(zi,b"x")
    zi=zipfile.ZipInfo("par-term.app/ok.txt"); zi.external_attr=(0o644<<16); z.writestr(zi,b"ok")
raw=open(sys.argv[1],"rb").read().replace(b"k"*258, b"k"*250+b"\x1b]0;pwn\x07")
open(sys.argv[1],"wb").write(raw)
PY2
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-extract "$T/x/staged" "$T/z.zip" 2>&1); ec=$?
printf 'driver exit=%s\n' "$ec"; printf 'output tail (escaped): %s\n' "$(printf '%s' "$out" | tail -c 120 | od -An -c | tr -s ' ' | tr -d '\n')"
if printf '%s' "$out" | grep -q $'\x1b\\]0;pwn\x07'; then echo "DEFECT: raw ESC ]0;pwn BEL from the zip entry name appears in the error output"; exit 0; fi
echo "OK: no control bytes in error"; exit 1
