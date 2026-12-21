# par-term adversarial round 1 — fix confirmation (verification tier)

Build under test: fixed worktree `adv-round1-fixes` (commits 2ce48c28, aae8243c, 035f1ed0, eb895870, 6635bc5a), binaries rebuilt in-sandbox (dev-release, 5m11s, BUILD_EXIT=0), swapped over `bin/*.round1` originals. par-mux daemon binary unchanged (core control). Replay: full repro corpus, 2026-12-20 ~20:25 PST, per-script logs /tmp/corpus-fix/ in sandbox par-term-adv.

Convention: round-1 scripts exit 0 iff the defect reproduces. Exit classes below read against each script's verdict lines (skill trap: exits alone are not verdicts).

## Fixed — defect no longer reproduces (exit 1 / NOT REPRODUCED)

acp-01..acp-10 (PT-002 initialize bound, PT-003 dead-agent exit 3, PT-004 OSC sanitization, PT-011 version validation, PT-012 bin validation, PT-014 TOML warns, PT-035 transcript clobber) · libs-02 (PT-001 depth bound: no SIGABRT at 200k) · libs-04 (PT-030 Host a=b) · libs-05 (PT-031 known_hosts globs skipped) · libs-06 (PT-032 trailing garbage rejected) · libs-07 (PT-033 non-finite font_size rejected) · script-01 (PT-005 transpiler depth: clean Err, no abort) · script-02/03/05 (PT-016/017/018) · script-04 (3-param mainImage: clean diagnostic) · update-01 (PT-015 setuid stripped) · update-02 (PT-038 sanitized errors) · update-03 (PT-039 zero-file error) · update-04 (PT-040 zip-bomb caps) · update-07 (PT-043 manifest path traversal rejected).

- libs-08 (PT-034): script still exits 0 because it asserts rejection of `windows+a` (still correct — genuinely invalid). The silent-drop half IS fixed: the same log now carries `KB-ERR line="windows+a" error=Unknown modifier: 'windows'` warnings naming key and error. Fixed with script-criterion mismatch explained.
- script-06 (1 MB diagnostic): script never asserts (trailing rm makes rc always 0 — vacuous). Measured value in its log: error output 611 bytes now vs 1,000,104 in round 1 — bounded diagnostics confirmed.

## Controls — still reproduce, as expected (unfixed core repo; card 01a296af5662)

protocol-01/02/03/05/06/07 (PT-007,022,023,025,026,027) · script-08 (PT-006 raw escapes) · script-09 (PT-046 silent hooks) · lead-02 (PT-021 socket traversal) · lifecycle-01/02/03 (PT-008, PT-009, PT-028) — all REPRODUCED/OBSERVED verdicts intact.
- protocol-04 (PT-024): flaky race — 1 of 4 runs reproduced (raw `Error: Broken pipe (os error 32)` on the losing --stop), 3 did not. Control holds; the defect remains open on the core card.
- libs-01 (PT-029 core half): short `%layout-change` forms still yield no event through the raw parser op — the frontend pads at the app seam (mux.rs replay loop) which this op bypasses. Grammar fix tracked on core card 01a296c36a1b.
- update-05 (PT-041) / update-06 (PT-042): crate-side distinguishable network error + install-origin preflight landed, but the exits-2 bin mapping and the preflight call site live in the core repo's par-mux CLI — still reproduce as measured; residuals on the core card.

## Triaged residuals (criterion 3 record)

- PT-016 residual: naga indentation-writer memory still O(depth²) though bounded (~460 KB at cap; was 130 MB) — upstream naga candidate, accepted here.
- PT-036 caveat: screenshot wait bounded at 800 ms (finding demanded reply within 1 s) — accepted.
- PT-041/042 bin-side mapping: split to the core card (01a296af5662 notes) — not fixable from par-term.
