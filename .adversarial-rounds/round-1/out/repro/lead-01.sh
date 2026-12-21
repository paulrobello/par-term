#!/usr/bin/env bash
# lead-01: under RLIMIT_NOFILE=64 the daemon spends its last descriptors on new panes and then
# refuses EVERY client connection (exit 2, "command prelude failed: server closed the connection"),
# including `--stop`. Exit 0 iff the defect reproduces. Self-contained; one slot; bounded.
set -u
WS="/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
BIN="$WS/bin/par-mux"
T=/tmp/mux-test/lead
mkdir -p "$T/home" "$T/tmp" "$T/run" "$T/work" /tmp/mux-slots; chmod 700 "$T/run"
slot=""
for n in 1 2 3; do mkdir "/tmp/mux-slots/$n" 2>/dev/null && { slot=$n; break; }; done
[ -n "$slot" ] || { echo "NO FREE SLOT"; exit 2; }
echo "$$ $(date -u +%H:%M:%S) lead" > "/tmp/mux-slots/$slot/owner.pid"
S=/tmp/mux-slots/$slot
mkdir -p "$S/state" "$S/work"
SRV_PID=""
teardown() {
  if [ -n "$SRV_PID" ] && kill -0 "$SRV_PID" 2>/dev/null; then
    env -i PATH=/usr/local/bin:/usr/bin:/bin HOME="$T/home" XDG_RUNTIME_DIR="$T/run" "$BIN" --socket "$S/daemon.sock" --stop >/dev/null 2>&1
    i=0; while kill -0 "$SRV_PID" 2>/dev/null && [ $i -lt 200 ]; do sleep 0.05; i=$((i+1)); done
    kill -0 "$SRV_PID" 2>/dev/null && { echo "TEARDOWN-DEADLINE: daemon $SRV_PID still alive; killing MY recorded pid"; kill -9 "$SRV_PID"; sleep 0.5; }
  fi
  # the daemon is gone here; a SIGKILLed daemon leaves its socket file behind
  rm -rf "$S/state" "$S/work" "$S/daemon.log" "$S/daemon.sock" "$S/owner.pid" "$S/server.pid"
  rmdir "$S" 2>/dev/null || echo "TEARDOWN: slot $slot not released"
}
trap teardown EXIT
python3 - "$S" "$T" "$BIN" <<'PY'
import os, resource, subprocess, sys, time
S, T, BIN = sys.argv[1], sys.argv[2], sys.argv[3]
env = {"PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": T + "/home", "XDG_RUNTIME_DIR": T + "/run", "XDG_STATE_HOME": T + "/home/.local/state",
       "TMPDIR": T + "/tmp", "LANG": "C.UTF-8", "TERM": "xterm-256color", "SHELL": "/bin/sh"}
def nofile():
    resource.setrlimit(resource.RLIMIT_NOFILE, (64, 64))  # soft AND hard: the daemon re-raises a soft-only limit
p = subprocess.Popen([BIN, "--socket", S + "/daemon.sock", "--state-dir", S + "/state", "--foreground", "--keep-alive"],
                     stdout=open(S + "/daemon.log", "wb"), stderr=subprocess.STDOUT, env=env, preexec_fn=nofile)
open(S + "/server.pid", "w").write(str(p.pid))
print("DAEMON_PID=%d" % p.pid)
for _ in range(100):
    if os.path.exists(S + "/daemon.sock"):
        break
    time.sleep(0.05)
def cmd(c):
    r = subprocess.run([BIN, "--socket", S + "/daemon.sock", "--cmd", c], capture_output=True, env=env, timeout=15)
    return r.returncode, r.stdout.decode("utf-8", "replace").strip(), r.stderr.decode("utf-8", "replace").strip()
print("new-session:", cmd("new-session -s main sleep 900"))
oks = errs = 0
for i in range(70):
    rc, out, err = cmd("split-window -t %0 sleep 900")
    if rc == 0:
        oks += 1
    elif errs == 0:
        errs += 1
        print("first refused split (%d ok before): rc=%d err=%s" % (oks, rc, err))
alive = os.path.exists("/proc/%d" % p.pid)
rc, out, err = cmd("version")
print("daemon alive: %s | version: rc=%d out=%r err=%r" % (alive, rc, out, err))
rc2, out2, err2 = cmd("list-windows -a")
print("list-windows -a: rc=%d out=%r err=%r" % (rc2, out2, err2))
r = subprocess.run([BIN, "--socket", S + "/daemon.sock", "--stop"], capture_output=True, env=env, timeout=20)
print("--stop: rc=%d err=%r" % (r.returncode, r.stderr.decode("utf-8", "replace").strip()))
bad = alive and rc != 0 and rc2 != 0 and r.returncode != 0
print("DEFECT: daemon is alive but refuses every control client (version/list-windows/--stop all failed)" if bad
      else "OK: daemon still serves control clients under the fd limit")
sys.exit(0 if bad else 1)
PY
rc=$?
[ $rc -eq 0 ] && SRV_PID=$(cat "$S/server.pid" 2>/dev/null)
exit $rc
