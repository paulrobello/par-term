#!/usr/bin/env bash
# update-05: update --check network failure exits 2 (same as usage errors) with a vague 'release download failed' message.
# Runs the COPY of par-mux inside a network namespace (unshare -rn) so no request can leave. No server; no slot.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
T=/tmp/mux-test/update/repro-05; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/bin"; cp "$WS/bin/par-mux" "$T/bin/par-mux"
unshare -rn true 2>/dev/null || { echo "SKIP: unshare -rn unavailable"; exit 1; }
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 unshare -rn "$T/bin/par-mux" update --check 2>&1 </dev/null); ec=$?
echo "exit=$ec out=$(echo "$out"|tr '\n' '|')"
usage=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" unshare -rn "$T/bin/par-mux" update --channel bogus 2>&1 </dev/null >/dev/null; echo $?)
echo "usage-error exit for comparison: $usage"
if [ "$ec" = 2 ] && echo "$out" | grep -q "release download failed"; then echo "DEFECT: runtime network failure is indistinguishable from a usage error (exit 2); message says 'download' for a --check"; exit 0; fi
echo "OK"; exit 1
