#!/usr/bin/env bash
# Lead verification runner: runs repro scripts, records exit code + duration + output.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
cd "$WS"
one() {  # id
  local id=$1 out="$WS/out/evidence/lead-verify/$1.txt" t0 rc
  t0=$(date +%s)
  timeout 150 bash "out/repro/$id.sh" > "$out" 2>&1
  rc=$?
  printf '%s\t%s\t%ss\t%s\n' "$id" "$rc" "$(( $(date +%s) - t0 ))" "$(grep -v '^\s*$' "$out" | tail -1 | cut -c1-160)" >> "$WS/out/evidence/lead-verify/summary.tsv"
}
laneA=(libs-02 libs-03 acp-01 acp-02 acp-04 acp-03 acp-05 acp-06 acp-07 update-01 script-01 script-02 script-03 script-07)
laneB=(protocol-01 lifecycle-01 lifecycle-02 script-08)
: > out/evidence/lead-verify/summary.tsv
( for id in "${laneA[@]}"; do one "$id" & while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n; done; done; wait ) &
( for id in "${laneB[@]}"; do one "$id" & while [ "$(jobs -rp | wc -l)" -ge 2 ]; do wait -n; done; done; wait ) &
wait
echo VERIFY-DONE
