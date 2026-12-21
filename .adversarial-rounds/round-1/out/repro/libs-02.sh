#!/usr/bin/env bash
# libs-02: TmuxLayout::parse recurses without a depth limit -> stack overflow abort (SIGABRT)
# on a layout string nested >= ~20000 deep. Offline: no slot, no server. Exit 0 iff the defect reproduces.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
DRV="$WS/bin/adv-driver"
H=/tmp/mux-test/libs/repro-02-home
rm -rf "$H"; mkdir -p "$H"
W=$(mktemp -d /tmp/mux-test/libs/repro02.XXXXXX)
python3 - "$W" <<'EOF'
import sys
w = sys.argv[1]; n = 200000
d = '1x1,0,0[' * n + '1x1,0,0,1' + ']' * n
open(w + '/deep.txt', 'w').write(d + '\n')                    # direct: tmux-layout reads line 1
open(w + '/deep.bin', 'wb').write(('%%layout-change @0 %s %s Z\n' % (d, d)).encode())  # wire path (4-field layout-change -> zoomed_pane)
EOF
echo "== direct: adv-driver tmux-layout (nesting depth 200000)"
timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" tmux-layout "$W/deep.txt" 2>&1 | head -3
rc1=${PIPESTATUS[0]}; echo "exit=$rc1 (134 = 128+SIGABRT)"
echo "== via wire: adv-driver tmux-parse on a 4-field %layout-change carrying the same string"
timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" tmux-parse "$W/deep.bin" 2>&1 | head -3
rc2=${PIPESTATUS[0]}; echo "exit=$rc2"
echo "== control: depth 10000 must parse (shows the limit is unbounded recursion, not size)"
python3 - "$W" <<'EOF'
import sys
w = sys.argv[1]; n = 10000
open(w + '/shallow.txt', 'w').write('1x1,0,0[' * n + '1x1,0,0,1' + ']' * n + '\n')
EOF
timeout 30 env -i HOME="$H" PATH=/usr/bin:/bin "$DRV" tmux-layout "$W/shallow.txt" 2>&1 | cut -c1-90
rc3=${PIPESTATUS[0]}; echo "exit=$rc3"
rm -rf "$W" "$H"
if [ "$rc1" -eq 134 ] && [ "$rc2" -eq 134 ]; then echo "REPRODUCED: stack overflow abort at depth 200000 (direct and wire path)"; exit 0; fi
echo "NOT REPRODUCED"; exit 1
