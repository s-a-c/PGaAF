# Round 4 Plan Verification Gates

SCOPE: wave5-plan-r4
OWNS: docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md, build/egm_artefacts/goldfish_review_report.md

- [x] G1: All 3 Round 4 Blocker fixes (B-1 immutable sync_to_window, B-2 single-expression lint_check_expr, B-3 axum-core FailedToBufferBody::LengthLimitError) are present in the updated plan and absent from the Round 4 baseline
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const cur=fs.readFileSync("docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md","utf8"); const base=fs.readFileSync(".unlazy/wave5-plan-r4/baseline/plan.as-reviewed.md","utf8"); const ok = !cur.includes("synced_commands") && cur.includes("window.get_discovered_commands().iter()") && cur.includes("must be a single SQL expression") && cur.includes("FailedToBufferBody::LengthLimitError") && base.includes("synced_commands") && !base.includes("FailedToBufferBody::LengthLimitError"); if (!ok) process.exit(1); console.log("R4_BLOCKERS_VERIFIED");'
  EXPECT: R4_BLOCKERS_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=1d611eb9c79dc272888e6e90867d9e46694ba60ae6a4d106ef102987ae44b623; exit=0; EXPECT=matched; output-sha256=86f142a1895fa36e2982f9b8b8dacfd0602a522ab2c14d3429391cc8cba463bf; output-bytes=21; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=fd22db0cae04/53 entries

- [x] G2: All 8 Round 4 Major fixes (M-1 through M-8) are present in the updated plan
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const cur=fs.readFileSync("docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md","utf8"); const mustHave = ["RefreshOutcome::WorkItems(res)", "WorkItems(WorkItemListResult)", "status: 0, title: String::new()", "0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md` (§4.2, §4.4)", "strips any trailing `(...)` type modifier", "render_app_page(backend, auth, schema: &str", "Run the occupancy probe (`verify_schema_hash`", "REVOKE CREATE ON DATABASE {db_name} FROM {apply_role}", "!b.is_ascii()", "`is_bare_pg_type` adds no entry to `Cargo.lock`"]; const mustNotHave = ["and ticket `S-1033`", "and ticket `S-1035`", "render_atelier_app_page", "DROP ROLE IF EXISTS pgaaf_apply_operator"]; const ok = mustHave.every(s => cur.includes(s)) && mustNotHave.every(s => !cur.includes(s)); if (!ok) { console.error({missing: mustHave.filter(s => !cur.includes(s)), present: mustNotHave.filter(s => cur.includes(s))}); process.exit(1); } console.log("R4_MAJORS_VERIFIED");'
  EXPECT: R4_MAJORS_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=df82985d64bde8315e979fdc2bdb697c41cae27b9f2e7d6167caece1f77fbbdb; exit=0; EXPECT=matched; output-sha256=dd952bf61db4df875c8fccdac7cf0416f033ed64bc5ead36986ea45b2783a098; output-bytes=19; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=fd22db0cae04/53 entries

- [x] G3: All 6 Round 4 Nit fixes (N-1 through N-6) are applied
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const cur=fs.readFileSync("docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md","utf8"); const mustHave = ["pub(crate) fn preview_atelier_revision_forma", "`preview_atelier_revision_forma` returns `FormaPreviewResult`", "SurfaceError::from_problem(resolve_sqlstate", "Every other `KeyCode` (including `Tab`, `Up`, and `Down`) does nothing", "add two `pub(crate)` functions (`parse_single_statement`, `lint_single_statement`)"]; const mustNotHave = ["behaviour", "Every other key appends its `Char`", "returns the `Result`"]; const ok = mustHave.every(s => cur.includes(s)) && mustNotHave.every(s => !cur.includes(s)); if (!ok) { console.error({missing: mustHave.filter(s => !cur.includes(s)), present: mustNotHave.filter(s => cur.includes(s))}); process.exit(1); } console.log("R4_NITS_VERIFIED");'
  EXPECT: R4_NITS_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=214ca352c550643be9ef0a588d62f0f8d238f191eb9ffd6d20df58b4fe518a0e; exit=0; EXPECT=matched; output-sha256=6abea8fbbdfcb36ffd28a11ab59ad30d031d0dc24908c9ca1ce155ceb26896cb; output-bytes=17; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=fd22db0cae04/53 entries

- [x] G4: Updated plan passes ASD-STE100 lint with 0 violations
  CWD: ../..
  CHECK: python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 0 violations (0 hard, baseline 0)
  EVIDENCE: automatic-evidence=v1; definition-sha256=e7a0b806cdad4de12266114d5d5caaaf067715520aed67dbc756fc5d66a30fd5; exit=0; EXPECT=matched; output-sha256=45f25bc46cdabc5d970bc53e92ff7a3784bdfdccc0283ba88bc7229aaa50ef46; output-bytes=145; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=fd22db0cae04/53 entries

- [x] G5: Round 4 report is resolved and Round 3 report is archived
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const r4=fs.readFileSync("build/egm_artefacts/goldfish_review_report.md","utf8"); const r3=fs.existsSync("build/egm_artefacts/goldfish_review_report.resolved-round3.md"); if (!r4.includes("Status: resolved — round 4") || !r3) process.exit(1); console.log("R4_REPORT_OK");'
  EXPECT: R4_REPORT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=afca1384088a7b84a3c720cdf70ec7b2fe9fe3525609c2447313a14a8c79b937; exit=0; EXPECT=matched; output-sha256=733ce4163aaf39672acaa934899351003c38fa15f7dda2e8b39d7b545ac90f66; output-bytes=13; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=fd22db0cae04/53 entries
