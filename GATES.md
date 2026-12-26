# Gates: Milestone S2 Optional Adapter Seams (ADR-076 to ADR-080)

OWNS: docs/05-architecture/**, docs/agents/issue-tracker.md, infra/pg19-harness/**, sql/seams/**, crates/conformance/tests/**, scripts/local-ci.sh, .github/workflows/ci.yml, AGENTS.md, graphify-out/**, GATES.md

Scope: Complete Milestone S2 (ADR-076..080): isolated GPL-2.0+ PostGIS 3.7.1 seam + Gate 4/5 falsifiers, formal Rejection Gate deferrals (hypopg, pg_ivm, Plane 2), Core + permissive static zero-impact guards, doc parity, Graphify update, and S-1029 + P-S-16 closure.

- [x] G1: `docs/05-architecture/0559-s2-optional-adapter-seams-decisions.md` has `type: decision`, `status: stable`, and passes `ste-lint.py` with zero hard violations.
  CHECK: node -e "const fs=require('fs'),cp=require('child_process'); const t=fs.readFileSync('docs/05-architecture/0559-s2-optional-adapter-seams-decisions.md','utf8'); if(!/^type: decision$/m.test(t)||!/^status: stable$/m.test(t)) process.exit(1); const r=cp.spawnSync('python3',['/Users/s-a-c/.gemini/config/skills/asd-ste100/scripts/ste-lint.py','docs/05-architecture/0559-s2-optional-adapter-seams-decisions.md'],{stdio:'inherit'}); if(r.status!==0) process.exit(1); console.log('GATE_G1_PASS');"
  EXPECT: GATE_G1_PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=3612932988dd5718c607801214c69c2024027cf0cab0d42ee6751b085f4a5e1f; exit=0; EXPECT=matched; output-sha256=3c60e2826cd241c053646a43bfde300088110b40d941cde5e8044d3695402558; output-bytes=157; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-s2-optional-seams; path=705541f8f876/55 entries

- [x] G2: Static checks, Core + permissive zero-impact guards, Forma drift, cargo-deny, and Archify gate pass.
  CHECK: ./scripts/local-ci.sh --lane static --lane archify
  EXPECT: TOTAL        | PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=63136b9efff8063f2e401b93cca23b135472d52f05e0ddbe3b11bcb199a39c6c; exit=0; EXPECT=matched; output-sha256=ee9df366849942bada1ff41437f7a6934272507be9f5f8cbfcfb66293d5fdd7d; output-bytes=34453; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-s2-optional-seams; path=705541f8f876/55 entries

- [x] G3: Wave 1 permissive optional seams lane passes cleanly against fresh Docker container.
  CHECK: ./scripts/local-ci.sh --lane seams --fresh-docker
  EXPECT: TOTAL        | PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=9195905123c04bdcababc511c4a917c3868d8e81a91fde8afd1c8d8f8defdffc; exit=0; EXPECT=matched; output-sha256=7eab763499badc99588b5363f7f612264d7c724156006a9fb06e41cc0d408e9b; output-bytes=1448; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-s2-optional-seams; path=705541f8f876/55 entries

- [x] G4: Isolated GPL-2.0+ PostGIS 3.7.1 seam lane passes Gate 4/5 falsifiers against fresh Docker container.
  CHECK: ./scripts/local-ci.sh --lane postgis --fresh-docker
  EXPECT: TOTAL        | PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=6d38f2caee959db958b4100508bdbcd5133900c34bcf2ddc7f9418a5e4f52338; exit=0; EXPECT=matched; output-sha256=e94dde155833a551dff4a0062b560a92b575d3c7208d026b9009eddee4a59519; output-bytes=1350; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-s2-optional-seams; path=705541f8f876/55 entries

- [x] G5: Docker Compose configs for Core, permissive seams, and isolated PostGIS all validate.
  CHECK: node -e "const cp=require('child_process'); for(const f of ['docker-compose.yml','docker-compose.seams.yml','docker-compose.postgis.yml']){ const r=cp.spawnSync('docker',['compose','-f','infra/pg19-harness/'+f,'config','-q'],{stdio:'inherit'}); if(r.status!==0) process.exit(1); } console.log('GATE_G5_PASS');"
  EXPECT: GATE_G5_PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=cca73785f916a5a4c83253553c18e16def73a50ccf1a502f2976f1aa443a2e99; exit=0; EXPECT=matched; output-sha256=09e8fc8207c355a9fae8ee3508f87728bb0261fb16a18f32b08029ccca4c13f6; output-bytes=13; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-s2-optional-seams; path=705541f8f876/55 entries

- [x] G6: Strict documentation-structure check passes on `docs/`.
  CHECK: documentation-structure check --strict docs
  EXPECT: compliant: docs
  EVIDENCE: automatic-evidence=v1; definition-sha256=07670cb2d55e86af67e2fb07062ba04193ab90501f487968588479059cb718ef; exit=0; EXPECT=matched; output-sha256=d7f39f68354556215e31555aaa061ff256a045e411976e794000681988a4327f; output-bytes=16; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-s2-optional-seams; path=705541f8f876/55 entries

- [x] G7: `graphify update .` succeeds and `graphify-out/graph.json` is non-empty.
  CHECK: node -e "const fs=require('fs'),cp=require('child_process'); const r=cp.spawnSync('graphify',['update','.'],{stdio:'inherit'}); if(r.status!==0) process.exit(1); if(!fs.statSync('graphify-out/graph.json').size) process.exit(1); console.log('GATE_G7_PASS');"
  EXPECT: GATE_G7_PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=6ac09518c3d9073af2f6795bd0f35e6e95fef0fcdd189a376f58072161afa0eb; exit=0; EXPECT=matched; output-sha256=f291c723e285830a9dc465f643ee2f57f9927dc3675a94ab1f4fef19549043bf; output-bytes=588; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-s2-optional-seams; path=705541f8f876/55 entries

- [x] G8: Zero staged or committed git mutations exist (HEAD equals main, staged index is empty).
  CHECK: node -e "const cp=require('child_process'); const sh=(a)=>cp.execFileSync('git',a,{encoding:'utf8'}).trim(); if(sh(['diff','--cached','--name-only'])!=='') process.exit(1); if(sh(['rev-parse','HEAD'])!==sh(['rev-parse','main'])) process.exit(1); console.log('GATE_G8_PASS');"
  EXPECT: GATE_G8_PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=a6a126e92cefe926dfec732ea404f8b796d5c48ecc03337028ddf411607fdf38; exit=0; EXPECT=matched; output-sha256=66d27e9b5b0a99d6746687ff10db2fe59f991e4d37a73ed86510dd5c1036a8d4; output-bytes=13; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-s2-optional-seams; path=705541f8f876/55 entries
