#!/usr/bin/env bash
# update-06: --self-update from a cargo/homebrew/.app install contacts GitHub BEFORE the install-type guard (doc says the opposite).
# Runs the COPY inside unshare -rn (no network possible). No server; no slot.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
T=/tmp/mux-test/update/repro-06; rm -rf "$T"; mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/x/.cargo/bin"; cp "$WS/bin/par-mux" "$T/x/.cargo/bin/par-mux"
unshare -rn true 2>/dev/null || { echo "SKIP: unshare -rn unavailable"; exit 1; }
out=$(timeout 30 env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 unshare -rn "$T/x/.cargo/bin/par-mux" --self-update 2>&1 </dev/null); ec=$?
echo "exit=$ec out=$(echo "$out"|tr '\n' '|')"
if echo "$out" | grep -q "curl:" && ! echo "$out" | grep -q "cargo install"; then echo "DEFECT: network attempted; offline cargo install never sees the 'cargo install par-term' hint"; exit 0; fi
echo "OK"; exit 1
