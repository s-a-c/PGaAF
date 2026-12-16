# Gates: Wave 5 plan, round-3 auto accept verification

OWNS: docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md, build/egm_artefacts/goldfish_review_report.md, .unlazy/wave5-plan-r3/**

Scope: Verify that the round-3 "auto accept" of the EGM review loop installed every approved fix into the Wave 5 implementation plan (31 issues, 95 scripted edits), left the two contested issues unedited, and marked the round-3 report resolved, with no git write, no Linear write, and no change to the implementation ledger at .unlazy/wave5-interactive-atelier/GATES.md. The gates also re-measure the facts the applied text asserts: crate-root lint attributes, workspace member counts, registry command counts, fixture types, the sqlparser 0.53.0 gate and type behaviour, and the PostgreSQL 19 role profile. Workstation-local: the checks need the repository at this path, node, python3, rustc 1.100.1 with cargo in the home cargo bin, and the harness container pgaaf-pg19-primary (P8 only). P8 has local side effects: it creates and drops scratch databases and roles named egm_r3_* on that container, and writes its transcripts under this directory. Each verifier's sha256 is pinned in its CHECK line, so a later edit to a verifier voids the approval of its gate.

- [x] P1: this ledger states outcomes that can fail
  CHECK: node /Users/s-a-c/.zcode/skills/unlazy/scripts/gate-lint.mjs GATES.md
  EXPECT: LINT OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=4f0ef59991075c9c1a64d3619b6c522b5ebbbe41f344bb78e6c4d9d2aaa7c935; exit=0; EXPECT=matched; output-sha256=20601eb60410a9941c5246f95e7f76c4ea6d86ee2870da96430960bdf0eb0cc3; output-bytes=150; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main/.unlazy/wave5-plan-r3; path=9ae8985c9b5b/10 entries

- [x] P2: the installed plan is the verified round-3 result and holds every approved fix
  CHECK: test "$(shasum -a 256 docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md | cut -d' ' -f1)" = "6969bb8fcb07bcbf95d95c54d2fc1e3b6f5647b5c2846e5a9f0fa2f21fad1293" && test "$(shasum -a 256 .unlazy/wave5-plan-r3/scripts/verify-plan.mjs | cut -d' ' -f1)" = "eaf28e47e70bdfa669adf5beb7039a837aa0c61a59d59bd7e54b8c127cef8371" && node .unlazy/wave5-plan-r3/scripts/verify-plan.mjs docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md .unlazy/wave5-plan-r3/baseline/plan.as-reviewed.md build/egm_artefacts/round3
  EXPECT: plan verification passed: 31 approved issues present
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=c0c66eeaf3697e4940e19dc6ec03ba71c31de0fbb6b00708ee37ad564b8c1c71; exit=0; EXPECT=matched; output-sha256=89618f0cd37afbfe1c24ad3f2e48992f9b4e7efa3cf961e4a5ec4c3be9487d4f; output-bytes=200; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P3: the installed plan passes the ASD-STE100 lint with zero violations
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md
  EXPECT: 0 violations
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=88426dd8f32b96598e01bf852c80a2594c536cbc073f2fe0cf0f141de4203d6c; exit=0; EXPECT=matched; output-sha256=d8d93210ec51a6364e1a67d46d9d7c777508445d2577fa2024aab44233fde2ed; output-bytes=145; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P4: the facts the applied text asserts hold in the source, the fixtures, and the stored transcripts
  CHECK: test "$(shasum -a 256 .unlazy/wave5-plan-r3/scripts/verify-citations.mjs | cut -d' ' -f1)" = "d369221c6a5f2a80ea42ccbfd655dc51e76bd5c87952e95b08d7fd61c23c7186" && node .unlazy/wave5-plan-r3/scripts/verify-citations.mjs .
  EXPECT: /citation verification passed: [0-9]+ facts hold \([0-9]+ changed lines, [0-9]+ citations, [0-9]+ line ranges/
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=a481c005d4e6523d99b4f3fa2e1554ac7107b978231819b06a17c6a91f78d7ad; exit=0; EXPECT=matched; output-sha256=ab57a50d8b5b668085aa7e2dc601ab9c3c5822a3551faed3bbd52e6fdf9383fc; output-bytes=279; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P5: the round-3 report is resolved, accounts for all 86 raw findings, changes no severity, and lost nothing from the open report
  CHECK: test "$(shasum -a 256 build/egm_artefacts/goldfish_review_report.md | cut -d' ' -f1)" = "484c0c577be1911e56331bade6abd841da095bc498ac0bd0d37dd7b9bab2fb54" && test "$(shasum -a 256 .unlazy/wave5-plan-r3/scripts/verify-report.mjs | cut -d' ' -f1)" = "0f8e55e2a3cc9b92eb409414eb149185f5333dae34c4e54fa910075b5723e164" && node .unlazy/wave5-plan-r3/scripts/verify-report.mjs build/egm_artefacts/goldfish_review_report.md .unlazy/wave5-plan-r3/baseline/report.as-reviewed-open.md
  EXPECT: report verification passed: resolved, 33 issues (31 applied, 2 contested)
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=2285ed13c43fe123cb8ca72b02c6baad1b63cd9c0930bc2c3d8162cc5022f74e; exit=0; EXPECT=matched; output-sha256=1ec4d8168a4e6f3f1d4558576e8138861e5d0f5d3f9dcb947ff6e596f449efc9; output-bytes=236; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P6: this session made no git write, and left the implementation ledger, the round-2 archive, and both baselines untouched
  CHECK: test "$(git rev-parse HEAD)" = "a0f303d01f460f4b3f24fb4462a47e1ce0b0f291" && test "$(git rev-parse origin/main)" = "a0f303d01f460f4b3f24fb4462a47e1ce0b0f291" && git diff --cached --quiet && test "$(shasum -a 256 .unlazy/wave5-interactive-atelier/GATES.md | cut -d' ' -f1)" = "1e1b4fc04ce762e397318fee6f25f0011346d98a7a186681d2087eae7c7411a7" && test "$(shasum -a 256 build/egm_artefacts/goldfish_review_report.resolved-round2.md | cut -d' ' -f1)" = "06b2c8b5e2135981071a1e2076875c438fea7685c2443602a852ba68241379a4" && test "$(shasum -a 256 .unlazy/wave5-plan-r3/baseline/plan.as-reviewed.md | cut -d' ' -f1)" = "26616990d36a8696d3edf95f13395996d87f4b2a15189a707b324fabdf97b561" && test "$(shasum -a 256 .unlazy/wave5-plan-r3/baseline/report.as-reviewed-open.md | cut -d' ' -f1)" = "574e1a708f791f4bb3751a73c077400dabb49442ce49fea179454f59c9059c91" && echo "git write gate held"
  EXPECT: git write gate held
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=a6640ae82a0bdd1f90cbe63bddec863c6e193f2c40548db2e930f70770d02066; exit=0; EXPECT=matched; output-sha256=be9f5e1dedd90b03771f0ece28ebf00bf7ea0f1d81291281d45d18588fb96473; output-bytes=20; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P7: the sqlparser 0.53.0 facts the plan relies on reproduce on a fresh build (gate strings, type gate, E0716)
  CHECK: test "$(shasum -a 256 .unlazy/wave5-plan-r3/scripts/gate-spg.sh | cut -d' ' -f1)" = "dc338bfcdc549e68b2fdfbbecffaf1d9bb5de52c37690796336dcc7cb6c4a2e1" && test "$(cat .unlazy/wave5-plan-r3/evidence/spg/Cargo.toml .unlazy/wave5-plan-r3/evidence/spg/src/main.rs .unlazy/wave5-plan-r3/evidence/spg/src/bin/v_bound.rs .unlazy/wave5-plan-r3/evidence/spg/src/bin/v_ctl.rs .unlazy/wave5-plan-r3/evidence/spg/src/bin/v_match.rs .unlazy/wave5-plan-r3/evidence/spg/src/bin/v_q.rs .unlazy/wave5-plan-r3/evidence/spg/src/bin/v_unwrap.rs | shasum -a 256 | cut -d' ' -f1)" = "08722415fb3fd03ae23e3676e35a5ff77c0491e54b598363dcd8050b41dc3278" && bash .unlazy/wave5-plan-r3/scripts/gate-spg.sh
  EXPECT: spg gate passed: 15 gate rows, 18 type rows
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=59abab69a8c771c86e579dcc7ce4e50e6056fd0900bf55eb3d5622dda9586758; exit=0; EXPECT=matched; output-sha256=f2fc58636e6269c5335b1f1d64a745565074c687b41d51201bbad44446c1d4af; output-bytes=153; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P8: the PostgreSQL 19 role facts the plan relies on reproduce on the harness (the apply-role profile, Apply Gate 2, SYSTEM_USER, the read-only transaction)
  CHECK: test "$(shasum -a 256 .unlazy/wave5-plan-r3/scripts/gate-probe.sh | cut -d' ' -f1)" = "2a25367012908149d946697cce7b129c7d28ea8fc984dfede926afe38eeb305d" && test "$(shasum -a 256 .unlazy/wave5-plan-r3/scripts/pgprobe.sh | cut -d' ' -f1)" = "2d0882d5c3909b97a9badd0508137a112a3667898e7e9787ec6d4e8825b8de8a" && test "$(shasum -a 256 .unlazy/wave5-plan-r3/scripts/pg-readonly.sh | cut -d' ' -f1)" = "b73336e3c3d6c89703f235a666105a1a5e245e9eb2953269e95d7a37be9feb50" && bash .unlazy/wave5-plan-r3/scripts/gate-probe.sh
  EXPECT: probe gate passed: plan profile plus GRANT CREATE ON DATABASE commits 03/04/05
  CWD: ../..
  EVIDENCE: automatic-evidence=v1; definition-sha256=a8cda4534b408994c85fc989ff43a628d7c0a6b6505ff8b35d4fed1472bafd99; exit=0; EXPECT=matched; output-sha256=1443e867277cd95ba3151f5c2ca02b0d9ec8ec4c072947cf9effd617dfa4492c; output-bytes=298; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ae8985c9b5b/10 entries

- [x] P9: the operator ratified the design-bearing fixes through the auto accept decision
  EVIDENCE: 2026-12-16 operator message: "round 3 with `auto accept` with verification "gates" using $unlazy". It covers all 31 PROPOSE FIX issues, including B-1 (non-superuser apply role plus the new GRANT CREATE ON DATABASE prerequisite), M-1 (the client-certificate relaxation on --atelier-dsn, recorded as a declared deviation), M-5 (typed HttpError on the Desktop raw methods), and M-7 (apply-atelier refuses sidecar-declaring revisions). Two decisions remain the operator's own and are listed in the report: accept the certificate relaxation or require certificates before Task 5, and grant CREATE ON DATABASE in real deployments.
