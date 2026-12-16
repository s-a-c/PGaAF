# Gates: Wave 5 plan, round-2 auto accept verification

OWNS: docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md, build/egm_artefacts/goldfish_review_report.md, .unlazy/wave5-plan-r2/**

Scope: Verify that the round-2 "auto accept" of the EGM review loop installed every approved fix into the Wave 5 implementation plan and marked the round-2 report resolved, with no git write, no Linear write, and no change to the implementation ledger at .unlazy/wave5-interactive-atelier/GATES.md. Workstation-local: the checks need node, python3, shasum, and git on PATH.

- [x] P1: this ledger states outcomes that can fail
  CHECK: node /Users/s-a-c/.zcode/skills/unlazy/scripts/gate-lint.mjs GATES.md
  EXPECT: LINT OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=4f0ef59991075c9c1a64d3619b6c522b5ebbbe41f344bb78e6c4d9d2aaa7c935; exit=0; EXPECT=matched; output-sha256=eaf92951209541c6016fad9c465e80be60baa662a64ca4811675514d362e868c; output-bytes=150; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main/.unlazy/wave5-plan-r2; path=9ae8985c9b5b/10 entries

- [x] P2: the installed plan is the verified round-2 result and holds every approved fix
  CHECK: test "$(shasum -a 256 docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md | cut -d' ' -f1)" = "26616990d36a8696d3edf95f13395996d87f4b2a15189a707b324fabdf97b561" && node .unlazy/wave5-plan-r2/scripts/verify-plan.mjs docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md .unlazy/wave5-plan-r2/baseline/plan.as-reviewed.md .unlazy/wave5-plan-r2/baseline/report.as-reviewed-open.md
  EXPECT: plan verification passed
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=a727b08f4b64192bae0b47777f5db4e7a715d98f5b5a0e305680c949caa132ca; exit=0; EXPECT=matched; output-sha256=804f49405fb19cb32d907b0e7faed9ec013e72cb46915116cf4901020b68785b; output-bytes=177; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P3: the installed plan passes the ASD-STE100 lint with zero violations
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 0 violations
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=88426dd8f32b96598e01bf852c80a2594c536cbc073f2fe0cf0f141de4203d6c; exit=0; EXPECT=matched; output-sha256=ae6e418843063dbd7dca9e99ad5ac91e24641f6ee66ca7c6ff11bf9817306c2f; output-bytes=145; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P4: every workspace citation the round-2 fixes wrote into the plan resolves to the text it claims
  CHECK: node .unlazy/wave5-plan-r2/scripts/verify-citations.mjs .
  EXPECT: citation verification passed
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=25dbac620861346423102ef6e53cb56cf4ad5921d2dc8ade348ed0a8cfda3dc1; exit=0; EXPECT=matched; output-sha256=c86ca0025f0355ca6ec47fb0516e8acdcb767d16cf5acd0dec1047ea7d2d3f16; output-bytes=160; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P5: the round-2 report is resolved, accounts for all 161 raw findings, and lost nothing from the open report
  CHECK: test "$(shasum -a 256 build/egm_artefacts/goldfish_review_report.md | cut -d' ' -f1)" = "06b2c8b5e2135981071a1e2076875c438fea7685c2443602a852ba68241379a4" && node .unlazy/wave5-plan-r2/scripts/verify-report.mjs build/egm_artefacts/goldfish_review_report.md .unlazy/wave5-plan-r2/baseline/report.as-reviewed-open.md
  EXPECT: report verification passed
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=6e8a46ce96f24d83d98e632f18773c92847960c5e496a3ba67ef9870e49d7f2f; exit=0; EXPECT=matched; output-sha256=cc8df4f9190461f344a33e41a03613c4b74eeb6c30301f97392f4b2f32a11aac; output-bytes=175; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P6: this session made no git write and left the implementation ledger untouched
  CHECK: test "$(git rev-parse HEAD)" = "a0f303d01f460f4b3f24fb4462a47e1ce0b0f291" && test "$(git rev-parse origin/main)" = "a0f303d01f460f4b3f24fb4462a47e1ce0b0f291" && git diff --cached --quiet && test "$(shasum -a 256 .unlazy/wave5-interactive-atelier/GATES.md | cut -d' ' -f1)" = "1e1b4fc04ce762e397318fee6f25f0011346d98a7a186681d2087eae7c7411a7" && echo "git write gate held"
  EXPECT: git write gate held
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=4712e99622367e6378272f50851fd9a91059910925d3601830871100dc8e0421; exit=0; EXPECT=matched; output-sha256=be9f5e1dedd90b03771f0ece28ebf00bf7ea0f1d81291281d45d18588fb96473; output-bytes=20; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P7: the operator ratified the design-bearing fixes through the auto accept decision
  EVIDENCE: 2026-12-15 operator message: "auto accept - with verification "gates" using $unlazy". It covers all 33 PROPOSE FIX issues, including M-13 ([c] command prompt on desk), M-18 (reuse of pgaaf_strata::verify_schema_hash), and M-19 (non-superuser --dsn, apply role pgaaf_apply_operator).
