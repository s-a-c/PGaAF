# Round 7 Plan Verification Gates

SCOPE: wave5-plan-r7
OWNS: docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md, build/egm_artefacts/goldfish_review_report.md

- [x] G1: Round 7 Major fix (M-1 parse_work_item_rows module/re-export citation) and all 6 Nit fixes (N-1 through N-6) are present and absent from the Round 7 baseline
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const cur=fs.readFileSync("docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md","utf8"); const base=fs.readFileSync(".unlazy/wave5-plan-r7/baseline/plan.as-reviewed.md","utf8"); const mustHave = ["pgaaf_surface_desktop_slint::parse_work_item_rows` helper (`crates/surfaces/desktop-slint/src/client.rs:370`, re-exported at `lib.rs:17`", "render_atelier_preview_fragment(res: &FormaPreviewResult) -> Markup", "render_session_lost_fragment(reason: &str) -> Markup", "and then advances to the next arg (or returns `PromptAction::Submit` after the final arg)", "resolves a fallback without re-enforcing `config.schema`", "apply the same `401`/`403`/`409` revocation rule above", "`references_entity`, `references_columns`"]; const mustNotHave = ["render_atelier_preview_fragment(req: &FormaPreviewRequest, res: &FormaPreviewResult)"]; const ok = mustHave.every(s => cur.includes(s) && !base.includes(s)) && mustNotHave.every(s => !cur.includes(s) && base.includes(s)); if (!ok) { console.error({curMissing: mustHave.filter(s => !cur.includes(s)), curStillHas: mustNotHave.filter(s => cur.includes(s))}); process.exit(1); } console.log("R7_FIXES_VERIFIED");'
  EXPECT: R7_FIXES_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=a8cb7d2f23c374918dc2f435873a41a281648a862cac4f9fbfb4464d763559bd; exit=0; EXPECT=matched; output-sha256=99c01570926f7bae6f38dd44a71cade0f5dc4faf37ac9cdf764fdbb8e68450cb; output-bytes=18; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=22eb0d544394/53 entries

- [x] G2: Updated plan passes ASD-STE100 lint with 0 violations
  CWD: ../..
  CHECK: python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 0 violations (0 hard, baseline 0)
  EVIDENCE: automatic-evidence=v1; definition-sha256=e7a0b806cdad4de12266114d5d5caaaf067715520aed67dbc756fc5d66a30fd5; exit=0; EXPECT=matched; output-sha256=5a1ad03c52437a5497b040d8775e97fc551501b896867bf213a873271825a476; output-bytes=145; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=22eb0d544394/53 entries

- [x] G3: Round 7 report is resolved and Round 6 report is archived
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const r7=fs.readFileSync("build/egm_artefacts/goldfish_review_report.md","utf8"); const r6=fs.existsSync("build/egm_artefacts/goldfish_review_report.resolved-round6.md"); if (!r7.includes("Status: resolved — round 7") || !r6) process.exit(1); console.log("R7_REPORT_OK");'
  EXPECT: R7_REPORT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=6de983d3dce59ed1b1cd2b98a9ad69580d08fabf5628388b41d86c9e2f99e7c8; exit=0; EXPECT=matched; output-sha256=fcc0aec919363b35dab1d167381ee0887c9d8dbdb8b51e31c8fb4a1a26d9654f; output-bytes=13; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=22eb0d544394/53 entries
