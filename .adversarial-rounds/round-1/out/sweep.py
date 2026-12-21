#!/usr/bin/env python3
"""Phase 0.5 scripted sweep for the par-term 0.60.1 adversarial campaign (round 1).

Runs every command this binary dispatches (par-mux CLI + control commands, the raw
socket, adv-driver's 24 ops, the ACP harness flags) against a trimmed value library
and records exit code + first stdout/stderr line + duration per run into out/sweep.tsv.

Self-contained and bounded: claims a slot (owner.pid first), starts ONE daemon, sweeps,
stops the daemon through its own socket, waits for exit, releases the slot.
"""
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import threading
import time
import zipfile
from concurrent.futures import ThreadPoolExecutor

WS = "/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h"
BIN, DRV, HAR = WS + "/bin/par-mux", WS + "/bin/adv-driver", WS + "/bin/par-term-acp-harness"
OUT = WS + "/out"
SLOTS = "/tmp/mux-slots"
T = "/tmp/mux-test/sweep"

# ---------------------------------------------------------------- value library
def u(s):
    return s.encode("utf-8")

VALS = [
    ("empty", b""), ("space", b" "), ("lead-trail-space", b" x "), ("zero", b"0"), ("neg-zero", b"-0"),
    ("neg-one", b"-1"), ("one-point-five", b"1.5"), ("1e999", b"1e999"), ("1e9", b"1e9"),
    ("huge-int", b"99999999999999999999999"), ("u64-max-plus", b"18446744073709551616"),
    ("hex", b"0x10"), ("plus-five", b"+5"), ("null", b"null"), ("true", b"true"), ("empty-arr", b"[]"),
    ("empty-obj", b"{}"), ("a-space-b", b"a b"), ("tab", b"\t"), ("newline", b"\n"), ("cr", b"\r"),
    ("x01", b"\x01"), ("esc", b"\x1b"), ("osc-title-bel", b"\x1b]0;x\x07"), ("osc-title-st", b"\x1b]2;y\x1b\\"),
    ("del", b"\x7f"), ("soft-hyphen", u("\u00ad")), ("zwj", u("\u200d")), ("flag-emoji", u("\U0001f3f4\u200d\u2620\ufe0f")),
    ("e-combining", u("e\u0301")), ("hebrew", u("\u05d0")), ("fullwidth", u("\uff21")),
    ("str-4kb", b"A" * 4096), ("dotdot", b".."), ("slash", b"/"), ("tilde", b"~"), ("dash", b"-"),
    ("dashdash", b"--"), ("a-semi-b", b"a;b"), ("subshell", b"$(id)"), ("backticks", b"`id`"),
    ("star", b"*"), ("question", b"?"), ("lbrace", b"{"), ("percent", b"%"), ("hash", b"#"),
    ("squote", b"'"), ("dquote", b'"'), ("backslash", b"\\"), ("invalid-utf8", b"\xff\xfe\xc3\x28"),
    ("bom", b"\xef\xbb\xbf"), ("lone-surrogate", b"\xed\xa0\x80"), ("c1-bytes", b"\xc2\x9b\x80"),
]
FILE_EXTRA = [
    ("str-64kb", b"B" * 65536), ("str-1mb", b"C" * 1048576), ("nul-run", b"\x00" * 256),
    ("line-no-newline", b"abc"), ("crlf", b"a\r\nb\r\n"), ("deep-nest", b"[" * 20000 + b"]" * 20000),
    ("dup-keys", b'{"a":1,"a":2}'), ("num-nan", b"NaN"), ("num-inf", b"Infinity"),
]
# values that cannot travel through argv (NUL) or are wire-only
WIRE_EXTRA = [
    ("nul", b"\x00"), ("split-multibyte", "é".encode()[:1]), ("line-1mb", b"D" * 1048576),
    ("spaces-only", b"   "), ("x7f-run", b"\x7f" * 64),
]

ENV = {
    "PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": T + "/home", "XDG_CONFIG_HOME": T + "/home/.config",
    "XDG_DATA_HOME": T + "/home/.local/share", "XDG_STATE_HOME": T + "/home/.local/state",
    "XDG_CACHE_HOME": T + "/home/.cache", "XDG_RUNTIME_DIR": T + "/run", "TMPDIR": T + "/tmp",
    "LANG": "C.UTF-8", "TERM": "xterm-256color", "SHELL": "/bin/sh",
}

LOCK = threading.Lock()
ROWS = []


def first(b, n=170):
    line = (b or b"").split(b"\n", 1)[0]
    return line.decode("utf-8", "backslashreplace")[:n]


def rec(surface, op, variant, rc, out, err, ms):
    with LOCK:
        ROWS.append((surface, op, variant, rc, first(out), first(err), ms))


def run(argv, timeout=8.0, env=None, stdin=None, cwd=None):
    t0 = time.time()
    try:
        p = subprocess.run([a if isinstance(a, bytes) else a.encode() for a in argv], input=stdin,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout,
                           env=env or ENV, cwd=cwd or T + "/work")
        rc, out, err = p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired as e:
        rc, out, err = 124, e.stdout or b"", b"TIMEOUT"
    except OSError as e:
        rc, out, err = 127, b"", str(e).encode()
    return rc, out, err, int((time.time() - t0) * 1000)


def flush():
    tmp = OUT + "/sweep.tsv.tmp"
    with open(tmp, "w") as f:
        f.write("surface\top\tvariant\texit\tstdout_first\tstderr_first\tms\n")
        for r in ROWS:
            f.write("\t".join(first(str(x).encode(), 170) if i in (4, 5) else str(x) for i, x in enumerate(r)) + "\n")
    os.replace(tmp, OUT + "/sweep.tsv")


def par(*vals, parallel=True):
    def one(a):
        rec(*a)
    if parallel:
        with ThreadPoolExecutor(8) as ex:
            list(ex.map(one, vals))
    else:
        for a in vals:
            one(a)


# ---------------------------------------------------------------- slot + daemon
def claim_slot():
    os.makedirs(SLOTS, exist_ok=True)
    for n in ("1", "2", "3"):
        try:
            os.mkdir(SLOTS + "/" + n)
        except OSError:
            continue
        open(SLOTS + "/" + n + "/owner.pid", "w").write("%d %s sweep\n" % (os.getpid(), time.strftime("%H:%M:%S", time.gmtime())))
        return n
    return None


S = None
SRV_PID = None


def start_daemon():
    global SRV_PID
    log = open(S + "/daemon.log", "ab")
    SRV_PID = subprocess.Popen(
        [BIN, "--socket", S + "/daemon.sock", "--state-dir", S + "/state", "--foreground", "--keep-alive"],
        stdout=log, stderr=log, env=ENV, cwd=S + "/work").pid
    open(S + "/server.pid", "w").write(str(SRV_PID))
    for _ in range(150):
        if os.path.exists(S + "/daemon.sock"):
            return True
        if SRV_PID and not os.path.exists("/proc/%d" % SRV_PID):
            return False
        time.sleep(0.05)
    return os.path.exists(S + "/daemon.sock")


def stop_daemon(deadline=8.0):
    subprocess.run([BIN, "--socket", S + "/daemon.sock", "--stop"], stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL, env=ENV, timeout=15)
    t0 = time.time()
    while SRV_PID and os.path.exists("/proc/%d" % SRV_PID):
        if time.time() - t0 > deadline:
            print("TEARDOWN-DEADLINE: daemon pid %d still alive" % SRV_PID, file=sys.stderr)
            return False
        time.sleep(0.05)
    return True


def cmd(c, timeout=8.0):
    return run([BIN, "--socket", S + "/daemon.sock", "--cmd", c if isinstance(c, bytes) else c.encode()], timeout=timeout)


def repair():
    """Daemon alive + one session with >=1 pane; kill-and-restart when the tree grows."""
    rc, out, _, _ = cmd("version")
    if rc != 0:
        if SRV_PID and os.path.exists("/proc/%d" % SRV_PID):
            stop_daemon()
        start_daemon()
    rc, out, _, _ = cmd("list-windows -a")
    n = len([l for l in out.split(b"\n") if l.strip()])
    if n > 40 or rc != 0:
        cmd("kill-server")
        stop_daemon()
        start_daemon()
        n = 0
    rc, out, _, _ = cmd("list-sessions")
    if b"main" not in out:
        cmd("new-session -s main sleep 900")
    rc, out, _, _ = cmd("list-panes -t main")
    if b"%" not in out:
        cmd("new-window -t main sleep 900")


class Raw:
    def __init__(self):
        self.s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.s.settimeout(3)
        self.s.connect(S + "/daemon.sock")

    def x(self, payload, timeout=3.0, newline=True):
        t0 = time.time()
        try:
            self.s.settimeout(timeout)
            self.s.sendall(payload + (b"\n" if newline else b""))
            buf = b""
            while True:
                d = self.s.recv(1 << 20)
                if not d:
                    return "CLOSED", buf
                buf += d
                if len(buf) > (8 << 20):
                    return "HUGE", buf
                tail = buf[-64:]
                if b"\n%end " in tail or b"\n%error " in tail or buf.startswith(b"%end ") or buf.startswith(b"%error "):
                    return "OK", buf
        except socket.timeout:
            return "TIMEOUT", b""
        except OSError as e:
            return "ERR:" + type(e).__name__, b""
        finally:
            self.s.settimeout(3)


def main():
    shutil.rmtree(T, ignore_errors=True)
    for d in ("home", "tmp", "run", "work", "f"):
        os.makedirs(T + "/" + d)
    os.chmod(T + "/run", 0o700)
    font = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
    fontbytes = open(font, "rb").read()

    # ---------------------------------------------------------- adv-driver: argv
    FILE_OPS = ["config-parse", "kb-parse", "kb-sequence", "kb-registry", "mcp-frame", "font-load",
                "shader-transpile", "script-event", "ssh-config", "ssh-known-hosts", "tmux-parse", "tmux-layout"]
    jobs = []
    for op in FILE_OPS + ["update-manifest", "script-scan", "mcp-cmdfile", "update-verify", "update-extract"]:
        for lab, v in VALS:
            jobs.append((("driver-argv", op, "path=" + lab) + run([DRV, op, v], timeout=10)))
    for lab, v in VALS:
        jobs.append((("driver-argv", "update-status", "dir,rel=" + lab) + run([DRV, "update-status", v, v])))
        jobs.append((("driver-argv", "font-shape", "font,text=" + lab) + run([DRV, "font-shape", v, v])))
        jobs.append((("driver-argv", "--unknown", "op=" + lab) + run([DRV, v])))
    par(*jobs)
    flush()

    # ---------------------------------------------------------- adv-driver: file contents
    paths = {}
    for lab, v in VALS + FILE_EXTRA + WIRE_EXTRA:
        p = T + "/f/" + lab
        open(p, "wb").write(v)
        paths[lab] = p
    jobs = []
    for op in FILE_OPS:
        for lab, _ in VALS + FILE_EXTRA + WIRE_EXTRA:
            jobs.append((("driver-file", op, "content=" + lab) + run([DRV, op, paths[lab]], timeout=15)))
    for lab, _ in VALS + FILE_EXTRA:
        jobs.append((("driver-file", "font-shape", "font=dejavu,text=" + lab) + run([DRV, "font-shape", font, open(paths[lab], "rb").read().replace(b"\x00", b"")[:65536]], timeout=20)))
        jobs.append((("driver-file", "font-shape", "font=" + lab + ",text=abc") + run([DRV, "font-shape", paths[lab], "abc"], timeout=20)))
        jobs.append((("driver-file", "font-load", "font=" + lab) + run([DRV, "font-load", paths[lab]], timeout=20)))
        jobs.append((("driver-file", "update-verify", "data=" + lab) + run([DRV, "update-verify", paths[lab], font], timeout=15)))
        jobs.append((("driver-file", "mcp-cmdfile", "content=" + lab) + run([DRV, "mcp-cmdfile", paths[lab]])))
        jobs.append((("driver-file", "script-scan", "dir=" + lab) + run([DRV, "script-scan", T + "/f"])))
    # a real (tiny) zip for update-extract, plus each value as "zip"
    zp = T + "/f/real.zip"
    with zipfile.ZipFile(zp, "w") as z:
        z.writestr("bin/par-mux", b"hello")
    jobs.append((("driver-file", "update-extract", "real-zip") + run([DRV, "update-extract", T + "/work/staged-real", zp])))
    for lab, _ in VALS:
        jobs.append((("driver-file", "update-extract", "zip=" + lab) + run([DRV, "update-extract", T + "/work/staged-" + lab, paths[lab]], timeout=15)))
    par(*jobs)
    flush()

    # ---------------------------------------------------------- adv-driver: env fixtures (config-load / migrate)
    jobs = []
    for lab, v in VALS + FILE_EXTRA:
        home = T + "/cfg/" + lab
        os.makedirs(home + "/.config/par-term", exist_ok=True)
        open(home + "/.config/par-term/config.yaml", "wb").write(v)
        e = dict(ENV, HOME=home)
        jobs.append((("driver-env", "config-load", "config.yaml=" + lab) + run([DRV, "config-load"], env=e, timeout=15)))
        jobs.append((("driver-env", "config-migrate", "home=" + lab) + run([DRV, "config-migrate"], env=e, timeout=15)))
    bad = dict(ENV, HOME=T + "/cfg/nodir", XDG_CONFIG_HOME=T + "/f/str-4kb")
    jobs.append((("driver-env", "config-load", "xdg-config-home=is-a-file") + run([DRV, "config-load"], env=bad)))
    bad = dict(ENV, HOME=T + "/f/str-4kb")
    jobs.append((("driver-env", "config-load", "home=is-a-file") + run([DRV, "config-load"], env=bad)))
    jobs.append((("driver-env", "config-migrate", "home=is-a-file") + run([DRV, "config-migrate"], env=bad)))
    par(*jobs)
    flush()

    # ---------------------------------------------------------- ACP harness flags (no agent run)
    jobs = []
    for lab, v in VALS:
        jobs.append((("acp", "--agent V --list-agents", lab) + run([HAR, "--agent", v, "--list-agents"], timeout=10)))
    for flag in ("--prompt", "--cwd", "--par-term-bin", "--screenshot-file", "--transcript-file", "--auto-approve",
                 "--timeout-seconds", "--idle-timeout-seconds", "--auto-recover"):
        for lab, v in VALS[:26]:
            jobs.append((("acp", flag + " V --list-agents", lab) + run([HAR, flag, v, "--list-agents"], timeout=10)))
    for lab, v in VALS:
        jobs.append((("acp", "positional", lab) + run([HAR, v], timeout=6)))
        jobs.append((("acp", "--agent V --print-prompt-blocks", lab) + run([HAR, "--agent", v, "--print-prompt-blocks"], timeout=6)))
    par(*jobs)
    flush()

    # ---------------------------------------------------------- par-mux CLI, no daemon contact that starts one
    jobs = []
    n = len(VALS)
    for lab, v in VALS:
        jobs.append((("cli", "--socket V --cmd list-windows", lab) + run([BIN, "--socket", v, "--cmd", "list-windows"])))
        jobs.append((("cli", "--socket V status", lab) + run([BIN, "--socket", v, "status"])))
        jobs.append((("cli", "--socket V ls", lab) + run([BIN, "--socket", v, "ls"])))
        jobs.append((("cli", "--socket V --stop", lab) + run([BIN, "--socket", v, "--stop"])))
        jobs.append((("cli", "--socket V observe", lab) + run([BIN, "--socket", v, "observe"], timeout=5)))
        jobs.append((("cli", "--socket V control", lab) + run([BIN, "--socket", v, "control"], timeout=5)))
        jobs.append((("cli", "--socket V attach", lab) + run([BIN, "--socket", v, "attach"], timeout=5)))
        jobs.append((("cli", "--state-dir V --list-servers", lab) + run([BIN, "--state-dir", v, "--list-servers"], timeout=10)))
        jobs.append((("cli", "--machine V status", lab) + run([BIN, "--machine", v, "status"], timeout=10)))
        jobs.append((("cli", "--machine V ls", lab) + run([BIN, "--machine", v, "ls"], timeout=10)))
        jobs.append((("cli", "--machine V --stop", lab) + run([BIN, "--machine", v, "--stop"], timeout=10)))
        jobs.append((("cli", "--print-completions V", lab) + run([BIN, "--print-completions", v])))
        jobs.append((("cli", "completion V", lab) + run([BIN, "completion", v])))
        jobs.append((("cli", "help V", lab) + run([BIN, "help", v])))
        jobs.append((("cli", "--skills-dir V --agent-hooks-status", lab) + run([BIN, "--skills-dir", v, "--agent-hooks-status"], timeout=10)))
        jobs.append((("cli", "--skills-dir V --integration-status", lab) + run([BIN, "--skills-dir", v, "--integration-status"], timeout=10)))
        jobs.append((("cli", "machine V", lab) + run([BIN, "machine", v], timeout=10)))
        jobs.append((("cli", "machine list V", lab) + run([BIN, "machine", "list", v], timeout=10)))
        jobs.append((("cli", "machine remove V", lab) + run([BIN, "machine", "remove", v], timeout=10)))
        jobs.append((("cli", "machine rename V V", lab) + run([BIN, "machine", "rename", v, v], timeout=10)))
        jobs.append((("cli", "machine enable V", lab) + run([BIN, "machine", "enable", v], timeout=10)))
        jobs.append((("cli", "machine disable V", lab) + run([BIN, "machine", "disable", v], timeout=10)))
        jobs.append((("cli", "plugin V", lab) + run([BIN, "plugin", v], timeout=10)))
        jobs.append((("cli", "plugin list V", lab) + run([BIN, "plugin", "list", v], timeout=10)))
        jobs.append((("cli", "plugin remove V", lab) + run([BIN, "plugin", "remove", v], timeout=10)))
        jobs.append((("cli", "positional NAME + --cmd", lab) + run([BIN, v, "--cmd", "list-windows"])))
        jobs.append((("cli", "positional NAME stop", lab) + run([BIN, v, "stop"], timeout=5)))
        jobs.append((("cli", "positional NAME status", lab) + run([BIN, v, "status"], timeout=5)))
        jobs.append((("cli", "positional NAME ls", lab) + run([BIN, v, "ls"], timeout=5)))
        jobs.append((("cli", "positional NAME attach", lab) + run([BIN, v, "attach"], timeout=5)))
        jobs.append((("cli", "--version V", lab) + run([BIN, "--version", v])))
        jobs.append((("cli", "-V V", lab) + run([BIN, "-V", v])))
        jobs.append((("cli", "unknown-flag-V", lab) + run([BIN, v])))
        jobs.append((("cli", "--cmd V", lab) + run([BIN, "--socket", "/nonexistent/x.sock", "--cmd", v])))
    par(*jobs)
    flush()

    # ---------------------------------------------------------- daemon-backed surfaces
    global S
    slot = claim_slot()
    if not slot:
        print("sweep: no slot free", file=sys.stderr)
        sys.exit(2)
    S = SLOTS + "/" + slot
    os.makedirs(S + "/state")
    os.makedirs(S + "/work")
    try:
        if not start_daemon():
            print("sweep: daemon failed to start", file=sys.stderr)
        cmd("new-session -s main sleep 900")
        schema = json.loads(subprocess.run([BIN, "--print-schema"], capture_output=True).stdout)
        cmds = schema["commands"]
        STREAM = {"observe-pane": 3, "control-pane": 3, "wait-output": 4}
        EXCLUDE_FLAGS = {"--mesh", "--to"}  # messaging / network: out of scope (rail 5)

        # tier 1: every command, bare + positional value + first three flags
        jobs = []
        for c in cmds:
            name = c["name"]
            to = STREAM.get(name, 8.0)
            jobs.append((("mux-cmd", name, "bare") + cmd(name, timeout=to)))
            nb = name.encode()
            for lab, v in VALS:
                if b"\n" in v or b"\t" in v or b"\r" in v:
                    continue  # whitespace-split variants are covered via the raw socket
                jobs.append((("mux-cmd", name, "pos=" + lab) + cmd(nb + b" " + v, timeout=to)))
            for f in [f for f in c["flags"] if f not in EXCLUDE_FLAGS][:3]:
                for lab, v in VALS[:30]:
                    jobs.append((("mux-cmd", name, f + " " + lab) + cmd(nb + b" " + f.encode() + b" " + v, timeout=to)))
        DESTR = {"kill-server", "kill-session", "kill-window", "kill-pane", "kill-workspace", "load-layout"}
        jobs2 = [j for j in jobs if j[1] in DESTR]
        jobs = [j for j in jobs if j[1] not in DESTR]
        par(*jobs)
        flush()
        for j in jobs2:  # destructive verbs run one at a time, fixture repaired before each
            repair()
            rec(*j)
            flush()
        repair()

        # tier 2: raw socket, wire-only values, every command (sequential, repair after each)
        wire = [(b"", "empty-line"), (b"   ", "spaces"), (b"\x00", "nul"), (b"\xff\xfe\xc3\x28", "invalid-utf8"),
                ("é".encode()[:1], "split-multibyte"), (b"\xef\xbb\xbf", "bom"), (b"D" * 1048576, "line-1mb"),
                (b"\x7f" * 64, "del-run"), (b"a b", "a-space-b"), (b"'a b'", "quoted"), (b'"a b"', "dquoted")]
        r = Raw()
        for c in cmds:
            name = c["name"].encode()
            to = STREAM.get(c["name"], 3.0)
            for v, lab in wire:
                t0 = time.time()
                st, buf = r.x(name + b" " + v, timeout=to)
                ms = int((time.time() - t0) * 1000)
                last = buf.split(b"\n")[-2:] if buf else []
                rec("mux-raw", c["name"], "pos=" + lab, st, b" | ".join(last), b"", ms)
                if st != "OK":
                    try:
                        r.s.close()
                    except OSError:
                        pass
                    r = Raw()
            st, buf = r.x(name, newline=False, timeout=to)  # no trailing newline
            rec("mux-raw", c["name"], "no-trailing-newline", st, buf[-80:], b"", 0)
            if st != "OK":
                r = Raw()
        try:
            t0 = time.time()
            st, buf = r.x(b"list-windows " + b"E" * (16 << 20), timeout=6.0)
            rec("mux-raw", "list-windows", "line-16mb", st, buf[-80:], b"", int((time.time() - t0) * 1000))
        except OSError:
            rec("mux-raw", "list-windows", "line-16mb", "SEND-ERR", b"", b"", 0)
        flush()
        repair()

        # tier 3: adv-driver mux (library client) against the live daemon
        jobs = []
        sub = VALS[:24]
        for c in cmds:
            for lab, v in sub:
                if b"\n" in v or b"\t" in v or b"\r" in v:
                    continue
                jobs.append((("driver-mux", c["name"], "pos=" + lab) + run([DRV, "mux", S + "/daemon.sock", c["name"].encode(), v], timeout=STREAM.get(c["name"], 8.0))))
            jobs.append((("driver-mux", c["name"], "bare") + run([DRV, "mux", S + "/daemon.sock", c["name"]], timeout=STREAM.get(c["name"], 8.0))))
        par(*jobs)
        flush()
        repair()

        # tier 4: named daemon starts (positional NAME) - sequential, bounded, wait for exit-when-empty
        for lab, v in [("empty", b""), ("dotdot", b".."), ("slash", b"/"), ("a-space-b", b"a b"),
                       ("subshell", b"$(id)"), ("dash", b"-"), ("hebrew", u("\u05d0")), ("str-4kb", b"A" * 4096),
                       ("invalid-utf8", b"\xff\xfe"), ("x-slash-dotdot", b"x/../../esc")]:
            if lab == "dash":
                continue  # "-" is read as a flag by the CLI parser (covered by cli rows)
            rc, out, err, ms = run([BIN, "--no-attach", v], timeout=12)
            rec("mux-start", "--no-attach NAME", lab, rc, out, err, ms)
            left = []
            for _ in range(24):  # up to 12 s for exit-when-empty
                time.sleep(0.5)
                r2, o2, _, _ = run([BIN, "--list-servers"], timeout=5)
                left = [l for l in o2.split(b"\n") if b"par-mux" in l and b"no running" not in l]
                if not left:
                    break
            rec("mux-start", "--list-servers after start", lab, r2, o2, b"", 0)
            for l in left:  # never leave a server behind
                sockp = l.split(b"  ")[0].decode("utf-8", "replace").replace("par-mux ", "")
                run([BIN, "--socket", sockp, "--stop"], timeout=10)
        flush()
        shutil.copyfile(S + "/daemon.log", OUT + "/evidence/sweep-daemon.log")
    finally:
        try:
            stop_daemon()
        except Exception as e:  # teardown must never mask the slot state
            print("TEARDOWN-ERROR: %r" % (e,), file=sys.stderr)
        for f in ("owner.pid", "server.pid"):
            try:
                os.remove(S + "/" + f)
            except OSError:
                pass
        alive = SRV_PID and os.path.exists("/proc/%d" % SRV_PID)
        if alive:
            print("sweep: slot %s NOT released (daemon pid %d still alive)" % (slot, SRV_PID), file=sys.stderr)
        else:
            shutil.rmtree(S, ignore_errors=True)
    flush()
    print("sweep rows:", len(ROWS))


if __name__ == "__main__":
    main()
