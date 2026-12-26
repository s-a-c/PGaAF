# Gates: Milestone DX1 App Scaffolding, Local PG 19 Bootstrap, and Atelier Tutorials (ADR-081 to ADR-085)

OWNS: crates/forma/**, crates/surfaces/cli/**, crates/bin/cli/**, crates/bin/dba-ops/**, crates/conformance/tests/dx1_scaffolding_and_tutorial.rs, docs/01-contents.md, docs/98-index.md, docs/05-architecture/0501-contents.md, docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md, docs/05-architecture/0561-dx1-app-scaffolding-and-atelier-tutorials-decisions.md, docs/05-architecture/0598-index.md, docs/06-guides/**, docs/agents/issue-tracker.md, scripts/local-ci.sh, .github/workflows/ci.yml, graphify-out/**, GATES.md

Scope: Complete Milestone DX1 (ADR-081..085, Project P-S-17, Wayfinder Map S-1030): pure-Rust `forma new` (`minimal` and `temporal` templates), zero-driver `pgaaf init`, fail-closed `dba-ops dev-bootstrap`, `docs/06-guides/` Atelier tutorial and CLI reference, live PG 19 conformance suite `dx1_scaffolding_and_tutorial.rs`, CI wiring, Graphify update, and partial-milestone Linear handoff keeping `S-1030` `In Progress` and `P-S-17` open for `DX2` and `M11`.

- [x] G1: `0561` ADR has `type: decision` and `status: stable`, and `0561` plus all `docs/06-guides/*.md` pass `ste-lint.py` with zero hard violations.
  CHECK: node -e "const fs=require('fs'),cp=require('child_process'); const t=fs.readFileSync('docs/05-architecture/0561-dx1-app-scaffolding-and-atelier-tutorials-decisions.md','utf8'); if(!/^type: decision$/m.test(t)||!/^status: stable$/m.test(t)) process.exit(1); const files=['docs/05-architecture/0561-dx1-app-scaffolding-and-atelier-tutorials-decisions.md','docs/06-guides/0601-contents.md','docs/06-guides/0602-build-your-first-consumer-app-in-atelier.md','docs/06-guides/0604-local-dev-bootstrap-and-cli-reference.md','docs/06-guides/0698-index.md']; const r=cp.spawnSync('python3',['/Users/s-a-c/.gemini/config/skills/asd-ste100/scripts/ste-lint.py',...files],{stdio:'inherit'}); if(r.status!==0) process.exit(1); console.log('GATE_G1_PASS');"
  EXPECT: GATE_G1_PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=89143614d748ecd715c821a7b6a4e57eefeb4311414c808662bb66beceb76618; exit=0; EXPECT=matched; output-sha256=f7a8f63dc892bc6eabf4ed7ec87f1671cb9e6639a6c978e69872952fb671e6e8; output-bytes=157; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx1-scaffolding-and-tutorials; path=53219640f2e8/55 entries

- [x] G2: Static checks, clippy, unit tests, Forma 3-app drift, A7/A8 DAG purity, cargo-deny, and Archify gate pass.
  CHECK: ./scripts/local-ci.sh --lane static --lane archify
  EXPECT: TOTAL        | PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=63136b9efff8063f2e401b93cca23b135472d52f05e0ddbe3b11bcb199a39c6c; exit=0; EXPECT=matched; output-sha256=d96d48982f69685dee688f80973ee8b9334209028b0f52a0ca9162f58bf54e40; output-bytes=39180; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx1-scaffolding-and-tutorials; path=53219640f2e8/55 entries

- [x] G3: Live two-node PG 19 conformance lane (including `dx1_scaffolding_and_tutorial`) passes.
  CHECK: ./scripts/local-ci.sh --lane pg19
  EXPECT: TOTAL        | PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=a7e51e160418b29e33f3d39bef2cb5fe85a40261fb9f9b30bbb1e3da2bd4950b; exit=0; EXPECT=matched; output-sha256=bba10323f50342534a06c636a4506ed5d1f12041b7eacbfb410848af8f518b70; output-bytes=16802; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx1-scaffolding-and-tutorials; path=695d290a505b/55 entries

- [x] G4: Strict documentation-structure check passes on `docs/`.
  CHECK: documentation-structure check --strict docs
  EXPECT: compliant: docs
  EVIDENCE: automatic-evidence=v1; definition-sha256=07670cb2d55e86af67e2fb07062ba04193ab90501f487968588479059cb718ef; exit=0; EXPECT=matched; output-sha256=d7f39f68354556215e31555aaa061ff256a045e411976e794000681988a4327f; output-bytes=16; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx1-scaffolding-and-tutorials; path=53219640f2e8/55 entries

- [x] G5: `graphify update .` succeeds and `graphify-out/graph.json` is non-empty.
  CHECK: node -e "const fs=require('fs'),cp=require('child_process'); const r=cp.spawnSync('graphify',['update','.'],{stdio:'inherit'}); if(r.status!==0) process.exit(1); if(!fs.statSync('graphify-out/graph.json').size) process.exit(1); console.log('GATE_G5_PASS');"
  EXPECT: GATE_G5_PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=827ef1543682433931729e63bf8c6477a31052d95c79c982fcede69864aa4d83; exit=0; EXPECT=matched; output-sha256=c5fa571206ae7898c6a578979d4059834936232ed312ae5fefeaa2d5fe8c7125; output-bytes=867; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx1-scaffolding-and-tutorials; path=53219640f2e8/55 entries

- [x] G6: Every added or modified Rust file under `crates/` is strictly under 1,500 lines.
  CHECK: node -e "const fs=require('fs'),cp=require('child_process'); const files=new Set(); for(const args of [['diff','--name-only','main'],['ls-files','--others','--exclude-standard']]){ for(const f of cp.execFileSync('git',args,{encoding:'utf8'}).split('\n').filter(Boolean)){ if(f.startsWith('crates/')&&f.endsWith('.rs')&&fs.existsSync(f)) files.add(f); } } let bad=0; for(const f of [...files].sort()){ const lines=fs.readFileSync(f,'utf8').split('\n').length; if(lines>=1500){ console.error(f+': '+lines+' lines (>=1500)'); bad++; } } if(bad>0) process.exit(1); console.log('GATE_G6_PASS count='+files.size);"
  EXPECT: GATE_G6_PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=fdd695e6d73c0c18acb4a9ccdacea26561e2943700aacea2fef650806bf1bb22; exit=0; EXPECT=matched; output-sha256=043be8c6b06c415c7f5e641d4632bce4c17b627a18202853b2b67e7a9e8c96ce; output-bytes=22; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx1-scaffolding-and-tutorials; path=53219640f2e8/55 entries

- [x] G7: Zero staged or committed git mutations exist (HEAD equals main, staged index is empty).
  CHECK: node -e "const cp=require('child_process'); const sh=(a)=>cp.execFileSync('git',a,{encoding:'utf8'}).trim(); if(sh(['diff','--cached','--name-only'])!=='') process.exit(1); if(sh(['rev-parse','HEAD'])!==sh(['rev-parse','main'])) process.exit(1); console.log('GATE_G7_PASS');"
  EXPECT: GATE_G7_PASS
  EVIDENCE: automatic-evidence=v1; definition-sha256=d844c66b05c601919cb3bba007d954b786cb5b396da5e0238e4e79b8d398f519; exit=0; EXPECT=matched; output-sha256=083e6d4f08485f0718679813b272cfc5df0bc40cd70017714606d52fbd66a59c; output-bytes=13; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/feat-dx1-scaffolding-and-tutorials; path=53219640f2e8/55 entries
