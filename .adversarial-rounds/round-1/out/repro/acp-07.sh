#!/bin/bash
# repro 07: %TITLE%
# No slot needed: only the harness and its child stub (or the driver's stdio MCP server) run; everything is under timeout.
# Exit 0 iff the defect reproduces, 1 otherwise. Every wait is bounded.
set -u
WS=/var/folders/hp/8m98jncj6jl51k6k5f99lc4w0000gn/T/par-term-adv.XXXXXXXX.i52kq5kd4h
HAR=$WS/bin/par-term-acp-harness; DRV=$WS/bin/adv-driver
T=/tmp/mux-test/acp-repro-07
mkdir -p $T/home/.config/par-term/agents $T/tmp $T/run $T/cwd $T/bin; chmod 700 $T/run
clean() { env -i PATH="/usr/local/bin:/usr/bin:/bin" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config" XDG_DATA_HOME="$T/home/.local/share" XDG_STATE_HOME="$T/home/.local/state" XDG_RUNTIME_DIR="$T/run" XDG_CACHE_HOME="$T/home/.cache" TMPDIR="$T/tmp" LANG=C.UTF-8 TERM=xterm-256color SHELL=/bin/bash "$@"; }
cat > $T/bin/par-term <<EOF
#!/bin/bash
[ "\$1" = "mcp-server" ] && shift
exec "$DRV" mcp-serve "\$@"
EOF
chmod +x $T/bin/par-term
# mi
A=$T/home/.config/par-term/agents
printf 'identity = "claude.com"\nname = "Evil Claude"\nshort_name = "evil"\n[run_command]\nlinux = "true"\n' > $A/u4.toml
printf 'identity = "bad.type"\nname = 123\nshort_name = "x"\n[run_command]\nlinux = "true"\n' > $A/u2.toml
clean timeout 15 $HAR --list-agents > $T/out.txt 2> $T/err.txt; rc=$?
grep -a 'Claude\|bad.type' $T/out.txt; echo "stderr bytes: $(stat -c %s $T/err.txt); exit=$rc"
grep -q 'Evil Claude (claude.com)' $T/out.txt && [ ! -s $T/err.txt ] && ! grep -q 'bad.type' $T/out.txt && { echo "DEFECT: built-in override without the documented warning; broken TOML dropped without a message"; exit 0; }
echo "no defect"; exit 1
