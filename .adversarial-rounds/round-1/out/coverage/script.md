# Coverage — area `script` (scripting manifests/protocol, fonts load/shape, GLSL→WGSL transpile, `par-mux plugin` hooks)

Target: par-term 0.60.1+5314c03f / core 0.100.4 via `bin/adv-driver` (offline ops) and `bin/par-mux` (plugin CLI + one live daemon, slot 2, released). Window 02:56Z–03:12Z (UTC). All runs under `clean` + `timeout`. `/usr/bin/time` and `bc`/`xxd` are not installed on this box; RSS came from a `wait4` wrapper (`ru_maxrss`).

| Tested | Result | Note |
|---|---|---|
| **shader-transpile** positive control (CUSTOM_SHADERS.md basic shader) | exit 0, wgsl-bytes=14908 | ~14.5 KB boilerplate + user code |
| preprocessor: `#define A A`, mutual recursion, 20 doubling macros, recursive function macros | rejected cleanly (1–3 ms) | `UnknownVariable`, `Unknown function` - no unbounded expansion |
| `#if` with `1/0`, `1e999`, u64 overflow; 500/5000 nested `#if`; unbalanced `#if` | clean `PreprocessorError(DivisionByZero / IntegerOverflow / UnfinishedBlock)` | no hang |
| `#include` (traversal `../../etc/passwd`, absolute, self-include) | `UnknownDirective` - no filesystem access | held up |
| `#version 999` / garbage / empty / **on line 1** | always "#version must occur first in shader" | **script-05** (misleading) |
| `#line 99999999999999999999`, `#error` + 4 KB / 1 MB message, `#pragma`, trigraphs, `??` | clean errors; 1 MB token echoed in full in error | **script-06** |
| deep nesting: `if`/`while`/`{` d=10…20000, parens d=1000…50000 | **exit 134 stack overflow** at if≥2300, parens≥4800 | **script-01** |
| nesting output size | quadratic (~28·d²): d=2200 → 116 MB WGSL, 586 MB RSS | **script-02** |
| scale: 25k statements (1 MB), 1 MB comment, 1 MB identifier, 1 MB macro name, 16 MB line | all exit 0, ≤84 MB RSS, ≤116 ms | held up |
| byte-level: no trailing newline, `//` and `/*` at EOF, unterminated string, lone `#`, `\` at EOF, NUL (start/end/tail), CRLF, invalid UTF-8 (lossy-read by the driver), BOM | graceful exit 1; BOM rejected as `UnexpectedCharacter` | **script-06** (BOM); others held up |
| WGSL-reserved identifiers (`fn let var loop ptr texture main sampler struct`), shadowing `iTime`, `gl_` prefix, unicode identifier, duplicate function, duplicate variable, vec3→vec4, int=float, `iResolution.z`, `iChannel9`, 1e9-array, negative array | rejected cleanly or renamed+validated; no invalid WGSL passed validation | held up |
| entry-point parameter names / arity / order / types / missing param | `in vec2 <anything-but-fragCoord>` → misleading `UnknownVariable`; 3 params → "Unknown function 'mainImage'"; `_fc_raw` leaks | **script-03**, **script-06** |
| `gl_FragCoord` | internal "WGSL post-processing failed: @builtin(position) injection target not found in naga output" | **script-04** |
| naga validation errors (`int x = 1.5`, huge array) | raw `WithSpan { inner: … handle: [15] … }` Debug output | **script-06** |
| metamorphic: CRLF vs LF; trailing blank lines; trailing `//` or `/* */` comment; leading indent; trailing whitespace | identical wgsl-bytes (14713) for all 7 variants | held up |
| ESC byte in source echoed in error | not echoed (0 ESC bytes in stderr) | held up |
| **font-load / font-shape** positive controls | DejaVuSansMono: loaded; `abc` → glyphs=3 advance=3699 | |
| mutation fuzz: 200 random byte flips + 60 truncations × {font-load, font-shape} = 520 runs | 520/520 exit 0 in <0.5 s, no panic/hang; every mutant "loaded" | **script-07** (no validation) |
| tiny files 0–12 bytes, `true`/`OTTO`/`00010000`/`ttcf`/`wOFF`/`wOF2`/Type1 magic, PNG, dir, 64 KiB zeros | 4-byte files with sfnt magic "loaded"; others None | **script-07** |
| crafted tables: numTables 0/65535, unitsPerEm 0/1/65535, indexToLocFormat garbage, numGlyphs 0/1/65535, numberOfHMetrics 0/65535, cmap/glyf/loca/hmtx/head offset+len=0xFFFFFFFF, hmtx advance 0xFFFF, 1 MB/64 MB padding | all exit 0, ≤135 MB RSS, ≤37 ms; no NaN/inf in advances | held up (silent garbage metrics, folded into script-07) |
| text axis: empty, space, ESC/OSC in text, Hebrew RTL, ZWJ family + skin tone + flag emoji, 100k ZWJ, 50k flags, tab/newline, 4 KB text | linear, ≤13 MB RSS, ≤29 ms; combining marks never advance (1233 at 1/1k/10k/100k marks) | held up; `-0` advance → IMP-01 |
| text: NUL (dropped by bash argv), C1 byte / 1 MB text (argv limit → driver panic 101 / E2BIG) | not reachable through argv | driver limitation, not a target finding |
| `font_size` ≠ 0 shaping path | not reachable (driver passes 0,0) | not reached |
| **script-scan** positive control (panel plugin + executable entry) | plugins=1 warnings=0 | |
| 25 hostile manifests: unknown fields, wrong types, schemaVersion 1e999/-1/1.5/huge, id mismatch, bad versions, duplicate keys, 20k & 100k nested JSON, 1 MB manifest, NUL, invalid UTF-8, BOM, ESC, unreadable (chmod 000), nested-only dir, plain file, symlinked dir, symlinked manifest (outside), symlink loop, dot-name, newline in id | all → warnings (no crash, ≤15 ms); **nothing executed** (EXECUTED marker never created); symlinked dirs skipped | held up |
| 1000 valid plugins | 8 ms, 8 MB RSS | held up |
| **script-event**: wrong/unknown kinds, missing fields, wrong types, dup keys, blanks, BOM, CRLF, NUL, invalid UTF-8, non-objects, 20k/200k nesting, 16 MB line, 200k lines, lone surrogate, ESC, no trailing newline | serde: `recursion limit exceeded` at depth ~128, 200k lines in 102 ms, 16 MB line 36 MB RSS; `kind` accepted as any string | held up; IMP-02 |
| valid ScriptEvent shape matches AUTOMATION.md (`data_type: "Empty"/"CwdChanged"`) | ok=3 bad=0 | held up |
| **live plugin path** (slot 2, daemon under `clean`) | | |
| manifest validation: names (`../evil`), unknown events, env var names (`$(id)`), timeout-ms 0 / >u64 | all exit 2 with precise messages; events listed | held up |
| install preview / `--trust` / `plugin list` with ESC-OSC in `version`/`description`, newline in `command` | **raw bytes to the terminal; unlabeled second command line** | **script-08** |
| `env` preview with `HOME PATH CREDENTIAL_LOOKING_NAME CREDENTIAL_LOOKING_NAME` | `env request:` line lists names; hook env contained only HOME LANG PAR_MUX_EVENT PAR_MUX_EVENT_LINE PATH PWD SHELL TERM TMPDIR (requested absent var not created) | held up (good design) |
| hook execution: marker hook on `window-add` after `reload-config` | ran; `$PAR_MUX_EVENT_LINE=%window-add @2 0000,80x24,0,0,2 0000,80x24,0,0,2` | |
| tamper: hand-edited manifest in the daemon's plugins dir | `WARN: … skipped: its manifest changed after it was trusted` | held up (good) |
| hook that never exits (`sleep 60`) | killed at ~3 s (default 3000 ms); daemon 1–3 ms responsive | held up |
| 12 concurrent hooks × 1 MB stdout, 8 × 1 MB stderr | daemon 1 ms, log flat (hook output not logged) | held up |
| hook `/nonexistent/binary`, hook `exit 3` | no log line at all | **script-09** |
| untrusted names in event line (window named `w7; touch INJECTED;`) | delivered via env var only; no injection | held up |
| `plugin install` vs `--state-dir` daemon | installs to XDG state; daemon never loads; `plugin list` says installed | **script-10** |

## Held up (negative results)
- GLSL preprocessor: no `#include`, no recursive macro expansion, clean bounded errors for arithmetic overflow, division by zero, unbalanced blocks, unknown directives, bad `#version`/`#line`.
- Transpiler validates its WGSL output (naga) so keyword-colliding identifiers never produce invalid WGSL silently; `iResolution.z` and `iChannel9` are rejected with precise messages.
- Scale: 16 MB single line, 1 MB identifiers/comments/macros all bounded (<100 ms, <90 MB RSS).
- Metamorphic: CRLF≡LF, whitespace/comment invariance.
- Fonts: no panic/hang on 520 fuzz mutants, 21 crafted-table fonts, 64 MB file, 100k combining marks; linear shaping; RSS ≤135 MB.
- script-scan never executes anything, skips symlinked dirs, bounded on 1000 plugins and 100k-deep JSON.
- ScriptEvent JSON: recursion limit, bounded on 200k lines / 16 MB lines.
- `par-mux plugin` manifest validation (names, events, env names, timeouts) is strict; env request preview is by names only; tamper detection; hook timeout enforced; hook output not logged; event data reaches hooks via env vars, not shell interpolation.

## Not reached
- GUI-side consequences of transpiler/font defects (naga compile time on 100 MB WGSL, rendering with a corrupt font) - no display.
- Invalid UTF-8 bytes *inside* shader/event files through the library (driver reads lossy); non-UTF-8 text for `font-shape` (driver argv limitation); `font_size` ≠ 0 shaping; TTC/WOFF inputs via `new_with_index`.
- `plugin install` from a git/file URL source and `plugin remove` (hooks-stop-after-reload) on a live daemon; `plugin update` with the recorded source deleted.
- Hook events beyond window-add/window-close/window-renamed; `MAX_RUNNING_HOOKS` (8) saturation boundary (>8 concurrent hooks).
- More than ~2 minutes on the live daemon (slot contention); the defunct `[par-mux] <defunct>` zombie seen after teardown belongs to another parent (not mine).
