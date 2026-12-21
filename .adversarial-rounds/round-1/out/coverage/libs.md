# Coverage - area `libs` (offline parsers via adv-driver), round 1

Target: par-term 0.60.1+5314c03f / core 0.100.4. Window: 02:32Z-02:48Z (testing stopped 02:48:30Z).
All runs: `adv-driver` under `env -i` with HOME/XDG under `/tmp/mux-test/libs/`, `timeout 30`. Exit 3 never occurred on any input in this area (no catchable panics); the one crash is an uncatchable stack overflow (libs-02).
Findings: 8 defects (1 high, 1 medium, 6 low) + 1 improvement. Repro: `out/repro/libs-01..08.sh`, `libs-IMP-01.sh` (all exit 0 on this build).

## 1. tmux-parse (`TmuxControlParser` + `ParserBridge::convert_all`) - component tmux-parser

| Tested | Result | Note |
|---|---|---|
| `%output %0 hello` with no trailing newline; split multibyte at EOF; invalid UTF-8 at EOF | held | streaming parser holds the partial line: raw=0 (by design; `parse` never flushes) |
| NUL bytes inside a line, `\x00` in payload | held | raw=2 converted=2 |
| BOM before `%begin` | held | first line becomes Unknown-ish raw, `%end` still parsed |
| CRLF framing | held | `\r` only affects the line terminator handling; `%end` -> None is by design (`End => None` in bridge) |
| `%begin` without `%end`, `%end` without `%begin`, reversed, nested, double `%end` | held | no panic; converted counts consistent with bridge arms |
| unknown `%bogus`, `%OUTPUT`, `%%output`, `%layout-changez` | held | surface as raw Unknown (converted=0) |
| `%output` for unknown pane `%9999` | held | converted=1 (id is just a number) |
| octal escapes: `3031`, `999`, `4`, `\377\376`, `400`, `4000`, `1033`, `8`, `015`, `012`, `177`, `200`, `377` | held | all convert; no panic on bad octal |
| ESC/OSC/DCS/APC/C1 in payload (unterminated OSC, DCS, APC, 0x9b/0x90, OSC 52, OSC 8) | held | raw=1 converted=1 each; nothing answers device queries during parse |
| `%window-add @x 0000,bogus,0,0,1` / `@0` + bogus geometry | held | `@x` -> id parse fails (converted=0); `@0` + bogus -> converted=1 (geometry not validated here) |
| `%layout-change` neg/huge/0-div coords | held (dropped) | **libs-01**: 3-field/bare forms produce no event at all |
| 10k `%begin` in a row | held | raw=20000 converted=10000, 43 ms, 14 MB RSS - bounded |
| 200k tiny `%output` lines | held | 7.3 s wall (36 us/line), 52 MB RSS - linear, slow-ish but not a hang (noted, no finding) |
| one 16 MB `%output` line | held | 41 ms, 83 MB RSS |
| 1 MB `%layout-change` line, 1000-deep `{` | held | dropped before layout parse (3-field) |
| **200k-deep layout inside a 4-field `%layout-change`** | **CRASH** | **libs-02**: stack overflow abort (exit 134) via `zoomed_pane` -> `TmuxLayout::parse` |
| control verbs `%exit %pause %continue` | held | converted (Pause/Continue/SessionEnded) |
| `%verbose on`, `%extended-keys on` | held | raw Unknown |
| `%sessions-changed` | held | raw=1 converted=0 (no bridge arm; informational) |
| `%begin` non-numeric / huge / negative / float timestamps, `%error` alone, begin-then-error | held | graceful |

## 2. tmux-layout (`TmuxLayout::parse`) - component tmux-layout

| Tested | Result | Note |
|---|---|---|
| named presets `main-horizontal`, `main-vertical`, `tiled`, `even-*`, `stacked`, `main-horizontal-mirrored`, `main-horizontal:60`, `tiled:N` | rejected (exit 1) | `parse` is the dump-string parser, not `select-layout`; real tmux accepts the presets - not a finding for this component |
| `b1e0,80x24,0,0,2`, `{}`/`[]` trees, nested `{…[…{…}]…}`, 6-deep | held | parse, Debug printed |
| `-1x-1`, `99999999999999x0`, `1.5x1`, `0x0`, `80x24,0,0` (3 fields), `80x24,0,0,-1`, `zzzz,`, unbalanced `[]`/`{{}}`, `;`/space separators, `%`/`,` in braces | rejected | graceful `parse-returned-None` |
| trailing garbage `80x24,0,0,2,extra`, `b1e0,…,2,b1e0,…,2` | **accepted** | **libs-06** (lenient; tmux rejects) |
| checksum `0000`/`ffff`/`ab80` on arbitrary trees | **accepted** | **libs-06**; real tmux 3.5a `select-layout` rejects a mutated checksum (`invalid layout`) |
| 1000 / 10000 nesting | held (10000: 31 ms) | |
| 20000 / 30000 / 40000 / 50000 / 100000 / 1000000 nesting (closed, open, `{` variant) | **CRASH** | **libs-02**: exit 134 `fatal runtime error: stack overflow, aborting` (8/8) |
| NUL, invalid UTF-8, BOM, CRLF in line 1 | held | parse-returned-None or lossy |
| 1 MB line | held | 2 ms |

## 3. Differential vs real tmux 3.5a (T6; slot 3 held three times, released each time)

| Tested | Result | Note |
|---|---|---|
| control-mode wire shape of `%layout-change` | info | tmux 3.5a emits the 4-field form `@0 layout visible *` - matches the parser's required shape (libs-01 downgraded to pre-3.1 compat) |
| checksum round trip (`select-layout` own dump vs `0000`-mutated) | divergent | **libs-06**; evidence `out/evidence/libs/tmux-differential.txt` |
| 14 layout strings through `select-layout` vs `tmux-layout` | divergent on checksum/garbage rows | named presets: tmux accepts / target parse rejects (by design, see 2) |
| 20 read-only control-mode reply shapes (list-sessions etc.) | **not reached** | time budget; `-C` capture only used for layout lines |

## 4. ssh-config (`parse_ssh_config_str`) - component ssh-config

| Tested | Result | Note |
|---|---|---|
| `Host foo bar` -> 2 entries; `Host *`, `*.example.com`, `a*b`, `?`, `foo*.example.com` -> 0 | held | matches SSH.md:110/117 (any `*`/`?` alias skipped) |
| `HOST`/`host` keyword casing | held | case-insensitive |
| comments (`#`, indented), blank lines, CRLF, tabs, multi-space | held | |
| `Match host foo`, `Match all`, `Match final all`, `Match host a: b:` | **wrong** | **libs-03**: Match is not a block delimiter; following options leak into the previous Host block (count unchanged, pinned by source + `ssh -G` oracle) |
| `Match exec touch /tmp/mux-test/libs/EXECUTED` | held | never executed (marker file never appeared) |
| `ProxyCommand`/`ProxyJump`/`Host` values containing `$(touch …)` or backticks | held | never executed during parse (marker absent) |
| `Include` of a missing file, a glob dir, `../etc/passwd` | held | not followed, nothing read, hosts unaffected |
| `Host "foo bar"`, `'foo bar'`, unterminated quote | split | quoted pattern split into 2 entries; ssh treats it as one pattern (unusable in ssh anyway: `ssh -G "foo bar"` -> "hostname contains invalid characters") - Low, folded into notes, no finding |
| `Host foo# comment`, `Host foo # comment` | held | same tokens ssh uses (`#`/`comment` become patterns in ssh too) |
| `Host foo=bar`, `Host foo=bar= baz`, `Host =foo` | **wrong** | **libs-04**: `=`-containing aliases dropped |
| `HostName` / `Host` with no value, `Host ""`, `Host ''` | held | 0 or 1 (empty alias) entries; ssh errors on `Host ""` ("empty argument") - lenient, no finding |
| duplicate blocks, `Port -1|0|65536|abc`, `IdentityFile ~/.ssh/x %%`, `HostName a b c` / `a;b` / quoted | held | port parse failure -> None (default), no panic |
| BOM before `Host` | host lost silently (ssh rejects the whole file) | lenient, no finding |
| invalid UTF-8 / NUL in alias | held | lossy -> U+FFFD alias |
| `Host -`, `--`, `..`, `~` | accepted as aliases | SSH.md:97: validated at launch time, not parse time |
| 100k aliases on one line, 100k lines, 1 MB alias | held | 10-12 ms, <= 27 MB RSS |
| `ssh -G` differential on 10 inputs | 2 divergences | libs-03, libs-04 |

## 5. ssh-known-hosts (`parse_known_hosts_str`) - component ssh-known-hosts

| Tested | Result | Note |
|---|---|---|
| plain, multi-host (space-separated), tab, leading spaces, IP, CRLF, 1 MB host | held | 1 entry each (first whitespace token = host field, as in known_hosts) |
| hashed `|1|salt|hash` | held | skipped (SSH.md:130) |
| `@cert-authority`, `@revoked`, `@foo`, bare `@cert-authority` | held | skipped |
| comments, empty, whitespace-only | held | 0 |
| garbage key type, truncated/odd base64, one/two tokens | held | lenient, 1 entry |
| `[host]:2222`, `[host]`, `host:22` (unbracketed) | held | port parsed or None |
| `*.example.com`, `!bad.com,ok.com`, `host @cert-authority` | **wrong** | **libs-05**: patterns become connectable entries |
| duplicate host conflicting keys | held | de-duplicated by host:port |
| NUL, invalid UTF-8, BOM | held | lossy |
| 100k lines | held | 22 ms, 32 MB RSS |

## 6. kb-parse / kb-sequence / kb-registry - component keybindings

| Tested | Result | Note |
|---|---|---|
| documented `+` syntax: `Ctrl+A`, `CTRL+A`, `ctrl+shift+a`, `ctrl+shift+alt+meta+super+a` (5 modifiers), order permutations, `cmd/command/win/super/meta/control` words | held | |
| tmux-style `C-x`, `c-a`, `ctrl-a`, `C-S-a`, `M-a` | rejected | by design: keybinding syntax is `+` (CONFIG_REFERENCE.md:233); `C-b` belongs to `tmux_prefix_key` only |
| lone modifiers `Ctrl`, `Ctrl+`, `C-` | held | clear errors |
| named keys Space/Enter/Return/Escape/Esc/Tab/Backspace/Delete/Del, arrows, Home/End/PageUp/PageDown/Insert | held | case-insensitive |
| `F1-F12` | held | |
| `F13`-`F24`, `F35`, `F0`, `F-1`, `Print`, `Pause`, `KP_*`, `KeyA`, `SPC` | rejected | **libs-IMP-01** (F13-F24) |
| `windows+a`, `hyper+a`, `opt+a` (unknown modifier words), `+`, `C++`, `C-+`, `U+0041` | misleading error | **libs-08** (`hyper` is not a modifier in parser.rs:143-155) |
| `-`, `--`, `C--` | `-` ok; `--` rejected | |
| single chars incl. Hebrew, full-width, `0x01`, ESC, DEL, soft hyphen, ZWJ, NUL | accepted | a NUL key binding is accepted (odd, not filed) |
| combining sequence `e\u0301`, flag emoji (ZWJ sequence), `C-<emoji>` | rejected | multi-char graphemes unsupported (reasonable) |
| invalid UTF-8, lone surrogate, C1 bytes (via file) | held | lossy, rejected |
| 64 KB / 1 MB token, `x*99999999999` repeat syntax, 1000 stacked `C-` | held | rejected in 1-3 ms (no repeat expansion) |
| BOM, blank lines, comments `#`/`//`, trailing spaces, missing separator, `C-x  C-c` | held | kb-parse: blank line is an error (`Unknown key: ''`) while empty file is ok |
| kb-sequence: `a b`, `Escape Escape`, 10k-key sequence, tab/leading/trailing separators | held | 10k keys in 2 ms |
| metamorphic kb-parse vs kb-sequence accept/reject on ~110 combos | **agrees on every combo** | |
| kb-registry JSON: `[]`, valid, dups (last wins: loaded=2 registry=1), case conflict, unknown field (ignored), dup JSON key (rejected), wrong types, missing fields, `null`, top-level object, 200-deep array | held | serde errors name line/column; deep nesting rejected by type, not by recursion |
| kb-registry: unparsable/empty key strings | silent drop | **libs-08** |
| 200k entries, 1 MB key string, NUL in action | **not reached** (shell quoting failure, out of time) | |

## 7. config-parse (+ config-load / config-migrate) - components config-yaml, config-migration

| Tested | Result | Note |
|---|---|---|
| empty file, `{}` | parsed | |
| scalar / list / `null` top level | rejected | clear `expected struct Config` |
| unknown top-level key `zzz_unknown_key: 1` | **silently accepted** | no `deny_unknown_fields`; CONFIG_REFERENCE does not state a policy - not filed (ergonomics note) |
| wrong types: `scrollback_lines: abc|1.5|-1|1e999|.inf|.nan`, `theme: true|5|[a]|{a: b}` | rejected | errors name type and value (no line/column for flow values - e.g. `invalid type: string "abc", expected usize`) |
| **`font_size: .nan`, `font_size: .inf`** | **accepted** | **libs-07** |
| `font_size: -0` | **not reached** | |
| duplicate keys (top-level) | rejected | `duplicate field` |
| anchors/aliases, 9-level alias bomb (~1000 nodes), merge key `<<:` | held | parsed in 1 ms |
| tags: `!!python/object:os.system "x"` (inert, not executed), `!!int`, `!!str`, `!!binary` | held | `!custom` rejected with a confusing "untagged and internally tagged enums" message (noted) |
| tab indentation, UTF-16 (with BOM), latin-1, lone surrogate `\uD800`, NUL, invalid UTF-8, CRLF | held | rejected or lossy; UTF-16 message "control characters are not allowed at position 7" is misleading (noted, no finding) |
| 1 MB string, 100k comment lines | held | <= 9 ms |
| 20k-deep flow `[[[…]]]`, 20k-deep block nesting | held | serde_yaml recursion limit (128) hit: `recursion limit exceeded`, 0.6-1.5 s, RSS tracks input size |
| `keybindings` entries with bad key `C-a`, unknown field, unknown action, dup keys | **silently accepted** | **libs-08** (registry drops at use) |
| `leader_key: C-b`, `custom_action_prefix_key: C-b`, `tmux_prefix_key: Ctrl+B` (cross-syntax) | accepted at parse | validation, if any, happens at use - not filed |
| `modifier_remapping.left_ctrl: X` | rejected | clear `unknown variant` error |
| huge int on unknown key `zzz: 99999999999999999999999` | rejected | confusing "as u128, expected any value" message (noted) |
| `config-load` with a malformed file (overwrite / `.bak` behaviour, hashes before/after), env-vs-file precedence, `config-migrate` with existing/file/read-only/symlink-loop destinations | **not reached** | time budget; sweep rows `driver-env config-load` 63x exit 0 / 1x exit 1 and `config-migrate` 63x exit 0 contain no anomalies |

## Held up (negative results)
- No exit 3 (caught panic) on any of ~400 parser inputs across the seven components.
- `TmuxControlParser` never panics on NUL, invalid UTF-8, split multibyte, bad octal, 16 MB lines, 200k lines, hostile escape payloads.
- ssh-config and known_hosts parsers never execute `ProxyCommand`/`ProxyJump`/`Match exec` content and never follow `Include`.
- ssh-config / known_hosts are linear and bounded at 100k entries (<= 32 MB RSS, <= 22 ms).
- serde_yaml recursion limit bounds deep nesting; anchors/merge keys do not amplify (9-level bomb in 1 ms).
- kb-parse and kb-sequence agree on every tested combo; no repeat/`*` expansion to attack.
- tmux 3.5a `%layout-change` 4-field shape is accepted by the target parser.

## Not reached
- 20 read-only control-mode reply-shape differential (tmux vs par-mux daemon) - item 3(b).
- `config-load` malformed-file behaviour (overwrite / backup / hashes), env-vs-file precedence, `config-migrate` destination edge cases.
- kb-registry at scale (200k entries, 1 MB key), `font_size: -0`, negative font sizes.
- `ssh -G` differential on HostName quoting/escapes beyond the 10 inputs above.
- Layout strings through the daemon's own `select-layout` command (needs a daemon; left to the mux areas).
