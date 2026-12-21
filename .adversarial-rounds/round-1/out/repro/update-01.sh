#!/usr/bin/env bash
# update-01: extract_bundle applies archive permission bits verbatim (chmod), bypassing the umask.
# No server is started, so no slot is claimed. Driver op only; exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV=$WS/bin/adv-driver; T=/tmp/mux-test/update/repro-01; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/staged"
python3 -I - "$T/z.zip" <<'PY'
import zipfile,sys
P="par-term.app/"
with zipfile.ZipFile(sys.argv[1],"w",zipfile.ZIP_DEFLATED) as z:
    for name,data,mode in [(P+"rwxall",b"x",0o777),(P+"worldw",b"x",0o666),(P+"zero",b"x",0o000),(P+"setuid",b"x",0o4755),(P+"link",b"/etc/passwd",0o120777)]:
        zi=zipfile.ZipInfo(name); zi.external_attr=(mode<<16); z.writestr(zi,data)
PY
umask 022
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 "$DRV" update-extract "$T/x/staged" "$T/z.zip" 2>&1); ec=$?
echo "driver exit=$ec out=$(echo "$out"|tr '\n' '|')"
modes=$(cd "$T/x/staged" && stat -c '%a %n' rwxall worldw zero setuid link | tr '\n' ';'); echo "modes: $modes (umask 022)"
bad=$(cd "$T/x/staged" && stat -c '%a' rwxall worldw link | grep -c '[67]$' )   # world-writable bit set?
if [ "$ec" = 0 ] && [ "${bad:-0}" -ge 2 ]; then echo "DEFECT: archive modes 0o777/0o666 installed verbatim (umask ignored)"; exit 0; fi
echo "OK: modes narrowed"; exit 1
