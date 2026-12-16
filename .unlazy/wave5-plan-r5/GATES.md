# Round 5 Plan Verification Gates

SCOPE: wave5-plan-r5
OWNS: docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md, build/egm_artefacts/goldfish_review_report.md

- [x] G1: All 3 Round 5 Major fixes (M-1 advisory xact lock occupancy probe, M-2 desktop stale-schema guard, M-3 SelectCommand error title) are present in the updated plan and absent from the Round 5 baseline
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const cur=fs.readFileSync("docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md","utf8"); const base=fs.readFileSync(".unlazy/wave5-plan-r5/baseline/plan.as-reviewed.md","utf8"); const mustHave = ["pg_advisory_xact_lock(pg_catalog.hashtextextended", "guard.active_schema != target_schema", "Commands for {schema} — {msg}"]; const ok = mustHave.every(s => cur.includes(s) && !base.includes(s)); if (!ok) { console.error({curMissing: mustHave.filter(s => !cur.includes(s)), baseHad: mustHave.filter(s => base.includes(s))}); process.exit(1); } console.log("R5_MAJORS_VERIFIED");'
  EXPECT: R5_MAJORS_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=7d15803413b69ecf2de986ebee5d2eeaa8e02db7138b05a5eae697e83264ff0c; exit=0; EXPECT=matched; output-sha256=003e7ab66635391098f6811135b036e1ef91b26537c6e2853eec5f1b5db99e0d; output-bytes=19; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=5d47e77edca8/53 entries

- [x] G2: All 7 Round 5 Nit fixes (N-1 through N-7) are applied
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const cur=fs.readFileSync("docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md","utf8"); const mustHave = ["pub enum RefreshOutcome { WorkItems(WorkItemListResult), Rows(RawQueryResult), NoList }", "window.set_command_payload_json(\"\".into())", "render_app_page(backend, auth, schema: &str, preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>) -> Response", "without the reason phrase because `status` is `u16`", "`command.params[].name` (across all `CommandKind` variants)", "gate the command prompt on authorization only", "4. Call `state.backend.preview_forma_revision"]; const mustNotHave = ["gate the picker on authorization only"]; const ok = mustHave.every(s => cur.includes(s)) && mustNotHave.every(s => !cur.includes(s)); if (!ok) { console.error({missing: mustHave.filter(s => !cur.includes(s)), present: mustNotHave.filter(s => cur.includes(s))}); process.exit(1); } console.log("R5_NITS_VERIFIED");'
  EXPECT: R5_NITS_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=ded58ec944648c3880f8cc7081a65f367170e59106aad46f4a1016b3379995a1; exit=0; EXPECT=matched; output-sha256=bbb094ab5556af0e1a75854f7a4be8f2403448984cf3fb8770afd3a2a336958b; output-bytes=17; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=5d47e77edca8/53 entries

- [x] G3: Updated plan passes ASD-STE100 lint with 0 violations
  CWD: ../..
  CHECK: python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 0 violations (0 hard, baseline 0)
  EVIDENCE: automatic-evidence=v1; definition-sha256=e7a0b806cdad4de12266114d5d5caaaf067715520aed67dbc756fc5d66a30fd5; exit=0; EXPECT=matched; output-sha256=0cc42f361dae40dc50d1f068ad37ef8bf8e763a13c6673116efabee2a2a07531; output-bytes=145; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=5d47e77edca8/53 entries

- [x] G4: Round 5 report is resolved and Round 4 report is archived
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const r5=fs.readFileSync("build/egm_artefacts/goldfish_review_report.md","utf8"); const r4=fs.existsSync("build/egm_artefacts/goldfish_review_report.resolved-round4.md"); if (!r5.includes("Status: resolved — round 5") || !r4) process.exit(1); console.log("R5_REPORT_OK");'
  EXPECT: R5_REPORT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=d6839e85cc3352bacfd062e5ec32fce5b4c329d40bcdae0378eac911f157b927; exit=0; EXPECT=matched; output-sha256=026b49117d3ae79ff4625cb19ed7ee92a7fc9b539953c2f649503098bf73d474; output-bytes=13; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=5d47e77edca8/53 entries
