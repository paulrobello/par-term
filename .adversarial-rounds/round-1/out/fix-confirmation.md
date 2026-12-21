# Fix confirmation — round 1

Round 1 has no prior corpus: `corpus/` is empty, so Phase 0 (regression replay) is a no-op. There are no
prior-round scripts to replay, **0 regressions** and **0 confirmed fixes**.

The baseline handed to round 2 is the set of repro scripts in `out/repro/` (one per defect, named by area:
`out/idmap.json` maps final ids to scripts). On this build every one of them exits 0, i.e. the defect reproduces.
In the next round `exit=1` from a script is a confirmed fix, `exit=0` a regression finding, and `124`/`127`/`2`
neither (see CLAUDE.md Phase 0).

Lead verification this round (`out/evidence/lead-verify/summary.tsv`): every High and every Medium repro was
re-run by the lead — 21/21 exit 0. Low-severity repros were each run once by the sub-agent that filed them and are
marked `lead-verified: no` in the report.

| Final id | Area id | Severity | Repro script | On this build | Lead-verified |
|---|---|---|---|---|---|
| PT-001 | libs-02 | high | repro/libs-02.sh | exit 0 (reproduces) | yes |
| PT-002 | acp-01 | high | repro/acp-01.sh | exit 0 (reproduces) | yes |
| PT-003 | acp-02 | high | repro/acp-02.sh | exit 0 (reproduces) | yes |
| PT-004 | acp-04 | high | repro/acp-04.sh | exit 0 (reproduces) | yes |
| PT-005 | script-01 | high | repro/script-01.sh | exit 0 (reproduces) | yes |
| PT-006 | script-08 | high | repro/script-08.sh | exit 0 (reproduces) | yes |
| PT-007 | protocol-01 | medium | repro/protocol-01.sh | exit 0 (reproduces) | yes |
| PT-008 | lifecycle-01 | medium | repro/lifecycle-01.sh | exit 0 (reproduces) | yes |
| PT-009 | lifecycle-02 | medium | repro/lifecycle-02.sh | exit 0 (reproduces) | yes |
| PT-010 | libs-03 | medium | repro/libs-03.sh | exit 0 (reproduces) | yes |
| PT-011 | acp-03 | medium | repro/acp-03.sh | exit 0 (reproduces) | yes |
| PT-012 | acp-05 | medium | repro/acp-05.sh | exit 0 (reproduces) | yes |
| PT-013 | acp-06 | medium | repro/acp-06.sh | exit 0 (reproduces) | yes |
| PT-014 | acp-07 | medium | repro/acp-07.sh | exit 0 (reproduces) | yes |
| PT-015 | update-01 | medium | repro/update-01.sh | exit 0 (reproduces) | yes |
| PT-016 | script-02 | medium | repro/script-02.sh | exit 0 (reproduces) | yes |
| PT-017 | script-03 | medium | repro/script-03.sh | exit 0 (reproduces) | yes |
| PT-018 | script-04 | medium | repro/script-04.sh | exit 0 (reproduces) | yes |
| PT-019 | script-07 | medium | repro/script-07.sh | exit 0 (reproduces) | yes |
| PT-020 | lead-01 | medium | repro/lead-01.sh | exit 0 (reproduces) | yes |
| PT-021 | lead-02 | medium | repro/lead-02.sh | exit 0 (reproduces) | yes |
| PT-022 | protocol-02 | low | repro/protocol-02.sh | exit 0 (reproduces) | no |
| PT-023 | protocol-03 | low | repro/protocol-03.sh | exit 0 (reproduces) | no |
| PT-024 | protocol-04 | low | repro/protocol-04.sh | exit 0 (reproduces) | no |
| PT-025 | protocol-05 | low | repro/protocol-05.sh | exit 0 (reproduces) | no |
| PT-026 | protocol-06 | low | repro/protocol-06.sh | exit 0 (reproduces) | no |
| PT-027 | protocol-07 | low | repro/protocol-07.sh | exit 0 (reproduces) | no |
| PT-028 | lifecycle-03 | low | repro/lifecycle-03.sh | exit 0 (reproduces) | no |
| PT-029 | libs-01 | low | repro/libs-01.sh | exit 0 (reproduces) | no |
| PT-030 | libs-04 | low | repro/libs-04.sh | exit 0 (reproduces) | no |
| PT-031 | libs-05 | low | repro/libs-05.sh | exit 0 (reproduces) | no |
| PT-032 | libs-06 | low | repro/libs-06.sh | exit 0 (reproduces) | no |
| PT-033 | libs-07 | low | repro/libs-07.sh | exit 0 (reproduces) | no |
| PT-034 | libs-08 | low | repro/libs-08.sh | exit 0 (reproduces) | no |
| PT-035 | acp-08 | low | repro/acp-08.sh | exit 0 (reproduces) | no |
| PT-036 | acp-09 | low | repro/acp-09.sh | exit 0 (reproduces) | no |
| PT-037 | acp-10 | low | repro/acp-10.sh | exit 0 (reproduces) | no |
| PT-038 | update-02 | low | repro/update-02.sh | exit 0 (reproduces) | no |
| PT-039 | update-03 | low | repro/update-03.sh | exit 0 (reproduces) | no |
| PT-040 | update-04 | low | repro/update-04.sh | exit 0 (reproduces) | no |
| PT-041 | update-05 | low | repro/update-05.sh | exit 0 (reproduces) | no |
| PT-042 | update-06 | low | repro/update-06.sh | exit 0 (reproduces) | no |
| PT-043 | update-07 | low | repro/update-07.sh | exit 0 (reproduces) | no |
| PT-044 | script-05 | low | repro/script-05.sh | exit 0 (reproduces) | no |
| PT-045 | script-06 | low | repro/script-06.sh | exit 0 (reproduces) | no |
| PT-046 | script-09 | low | repro/script-09.sh | exit 0 (reproduces) | no |
| PT-047 | script-10 | low | repro/script-10.sh | exit 0 (reproduces) | no |

Improvements carry no repro script: IMP-001 (update-IMP-01), IMP-002 (protocol-IMP-01), IMP-003 (libs-IMP-01), IMP-004 (update-IMP-02), IMP-005 (update-IMP-03), IMP-006 (script-IMP-01), IMP-007 (script-IMP-02).
