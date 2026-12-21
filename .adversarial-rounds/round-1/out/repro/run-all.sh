#!/usr/bin/env bash
# Runs every repro script sequentially (bounded). Exit 0 = the defect still reproduces on this build.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
cd "$WS"
printf "id\texit\tseconds\tlast-line\n"
for s in out/repro/*.sh; do
  case "$s" in *run-all.sh) continue;; esac
  t0=$(date +%s); out=$(timeout 150 bash "$s" 2>&1); rc=$?
  printf "%s\t%s\t%s\t%s\n" "$(basename "$s" .sh)" "$rc" "$(( $(date +%s) - t0 ))" "$(printf "%s" "$out" | grep -v "^\s*$" | tail -1 | cut -c1-140)"
done
