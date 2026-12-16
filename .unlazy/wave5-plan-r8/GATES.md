# Round 8 Clean-Round Verification Gates

SCOPE: wave5-plan-r8
OWNS: docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md, build/egm_artefacts/goldfish_review_report.md

- [x] G1: Target plan is unchanged after clean Round 8 (sha256 matches Round 7 verified output 8a326fa9aff1356bea3e59f82f98a761401518d77158a252b6fbfc5b894abbfb)
  CWD: ../..
  CHECK: shasum -a 256 docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 8a326fa9aff1356bea3e59f82f98a761401518d77158a252b6fbfc5b894abbfb
  EVIDENCE: automatic-evidence=v1; definition-sha256=9c8df22d86cdd6ad775c50ab031925ffb230f83e4d16f9b02d134410b3258d1d; exit=0; EXPECT=matched; output-sha256=791f3d06145aba75c0c785d6fc8438f571bd55a18296934422d3cfdc284be90f; output-bytes=147; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7db629ded5c5/53 entries

- [x] G2: Target plan passes ASD-STE100 lint with 0 violations
  CWD: ../..
  CHECK: python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 0 violations (0 hard, baseline 0)
  EVIDENCE: automatic-evidence=v1; definition-sha256=e7a0b806cdad4de12266114d5d5caaaf067715520aed67dbc756fc5d66a30fd5; exit=0; EXPECT=matched; output-sha256=5a1ad03c52437a5497b040d8775e97fc551501b896867bf213a873271825a476; output-bytes=145; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7db629ded5c5/53 entries

- [x] G3: Round 8 CLEAN report is recorded and Round 7 report is archived
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const r8=fs.readFileSync("build/egm_artefacts/goldfish_review_report.md","utf8"); const r7=fs.existsSync("build/egm_artefacts/goldfish_review_report.resolved-round7.md"); if (!r8.includes("Round verdict: CLEAN (0 Blockers, 0 Majors, 7/7 completed)") || !r7) process.exit(1); console.log("R8_CLEAN_OK");'
  EXPECT: R8_CLEAN_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=e6c682b96979c230875bcab2b46e81daccc333cbb53e3f7d8e0a90ab2de33dbc; exit=0; EXPECT=matched; output-sha256=cf785abc419540b330ff26e103e3a402765f7019b5417f65ee8a6b2e1e6d7b1b; output-bytes=12; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=7db629ded5c5/53 entries
