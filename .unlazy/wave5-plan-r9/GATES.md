# Round 9 Convergence Verification Gates

SCOPE: wave5-plan-r9
OWNS: docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md, build/egm_artefacts/goldfish_review_report.md

- [x] G1: Target plan is unchanged across both consecutive clean rounds (Rounds 8 & 9, sha256 8a326fa9aff1356bea3e59f82f98a761401518d77158a252b6fbfc5b894abbfb)
  CWD: ../..
  CHECK: shasum -a 256 docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 8a326fa9aff1356bea3e59f82f98a761401518d77158a252b6fbfc5b894abbfb
  EVIDENCE: automatic-evidence=v1; definition-sha256=9c8df22d86cdd6ad775c50ab031925ffb230f83e4d16f9b02d134410b3258d1d; exit=0; EXPECT=matched; output-sha256=791f3d06145aba75c0c785d6fc8438f571bd55a18296934422d3cfdc284be90f; output-bytes=147; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0154da92e4a2/53 entries

- [x] G2: Target plan passes ASD-STE100 lint with 0 violations
  CWD: ../..
  CHECK: python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 0 violations (0 hard, baseline 0)
  EVIDENCE: automatic-evidence=v1; definition-sha256=e7a0b806cdad4de12266114d5d5caaaf067715520aed67dbc756fc5d66a30fd5; exit=0; EXPECT=matched; output-sha256=5a1ad03c52437a5497b040d8775e97fc551501b896867bf213a873271825a476; output-bytes=145; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0154da92e4a2/53 entries

- [x] G3: Round 9 CONVERGED report is recorded and Round 8 clean report is archived
  CWD: ../..
  CHECK: node -e 'const fs=require("fs"); const r9=fs.readFileSync("build/egm_artefacts/goldfish_review_report.md","utf8"); const r8=fs.readFileSync("build/egm_artefacts/goldfish_review_report.resolved-round8.md","utf8"); if (!r9.includes("CONVERGED — 2nd consecutive clean round") || !r8.includes("Round verdict: CLEAN (0 Blockers, 0 Majors, 7/7 completed)")) process.exit(1); console.log("R9_CONVERGED_OK");'
  EXPECT: R9_CONVERGED_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=ee36b107c9e209a8b1b1aeb1b1630e109c84057fc887b2c9a102683823ac9167; exit=0; EXPECT=matched; output-sha256=8463c55f611951620edab15b7e7f400fb0c05ce496b4b155b3be61613fbfe764; output-bytes=16; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0154da92e4a2/53 entries
