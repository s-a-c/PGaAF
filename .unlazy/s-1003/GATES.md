# Gates: S-1003 Two-Tier Live PG 19 Test Harness and Axiom Falsification CI

OWNS: Cargo.toml, Cargo.lock, deny.toml, .gitignore, .github/workflows/ci.yml, crates/**, sql/kernel/**, infra/pg19-harness/**, docs/05-architecture/0514-two-tier-pg19-harness-and-axiom-falsification-ci.md, docs/05-architecture/0501-contents.md, docs/05-architecture/0598-index.md

Scope: Provision the ratified single Cargo workspace, PG 19.0 primary + streaming standby Docker Compose harness, static A4/A7/A8 + mutation-tested falsifiers, live Tier 1 TEMPLATE+SAVEPOINT and Tier 2 distributed conformance suites, GitHub Actions CI, and ratified 0514 architecture doc to close S-1003 and complete Wayfinder map S-998.

- [x] G1: Headless workspace compiles and passes static A4/A7/A8 DAG falsifiers, mutation-tested negative controls, and clippy disallowed-IO checks
  CHECK: node -e "const cp=require('child_process');for(const args of [['test','--lib'],['test','-p','pgaaf-conformance','--test','static_dag_and_purity'],['clippy','-p','pgaaf-decision-ledgerdesk','--','-D','clippy::disallowed-types','-D','clippy::disallowed-methods']]){const r=cp.spawnSync('cargo',args,{encoding:'utf8'});if(r.status!==0){console.error(r.stdout+r.stderr);process.exit(1);}}console.log('G1_STATIC_AND_CLIPPY_OK');"
  EXPECT: G1_STATIC_AND_CLIPPY_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=3ac70d41da28bf57a225cfde5278366055c8409a8e416ea018391f7218f31031; exit=0; EXPECT=matched; output-sha256=d71ebd0a0ddd105c3f8d6977242bdeb21010411ded6af78cf69b9adff1769b51; output-bytes=24; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=6841f47c0ac3/53 entries

- [x] G2: Live Tier 1 PG 19 TEMPLATE + advisory-lock + SAVEPOINT suite passes all A1-A5 falsifiers and negative controls
  CHECK: node -e "const cp=require('child_process');const r=cp.spawnSync('cargo',['test','-p','pgaaf-conformance','--test','tier1_axioms','--','--test-threads=1'],{encoding:'utf8'});if(r.status!==0){console.error(r.stdout+r.stderr);process.exit(1);}console.log('G2_TIER1_PG19_OK');"
  EXPECT: G2_TIER1_PG19_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=f5f11958004db1b2846b5bd6dd0ef8e87560277b5da625ccd596c2224e38cc00; exit=0; EXPECT=matched; output-sha256=2776da07388a9409651678675b391c3252b164e2f8ae12db5e66776c115a3dd1; output-bytes=17; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=6841f47c0ac3/53 entries

- [x] G3: Live Tier 2 two-node PG 19 primary + standby suite passes SKIP LOCKED outbox, LISTEN/NOTIFY policy_epoch, WAIT FOR LSN + not-in-recovery + SQLi guard + TLI fence, and REPACK CONCURRENTLY
  CHECK: node -e "const cp=require('child_process');const r=cp.spawnSync('cargo',['test','-p','pgaaf-conformance','--test','tier2_distributed','--','--test-threads=1'],{encoding:'utf8'});if(r.status!==0){console.error(r.stdout+r.stderr);process.exit(1);}console.log('G3_TIER2_PG19_OK');"
  EXPECT: G3_TIER2_PG19_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=9a0a6ce211f0bf75878cb5b764e7344bf54347c291d9efa62a1eee67e72133c3; exit=0; EXPECT=matched; output-sha256=2056ce32eb352d61c17deabae6c655b3d2d209c972c7ace781924b7eba7bc5b4; output-bytes=17; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=6841f47c0ac3/53 entries

- [x] G4: Ratified 0514 doc exists, passes ste-lint.py with 0 hard violations, and is linked in 0501-contents.md and 0598-index.md
  CHECK: node -e "const fs=require('fs'),cp=require('child_process');const p='docs/05-architecture/0514-two-tier-pg19-harness-and-axiom-falsification-ci.md';const s=fs.readFileSync(p,'utf8');if(!/^---\n[\s\S]*status:\s*ratified[\s\S]*---/.test(s))process.exit(1);const r=cp.spawnSync('python3',['/Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py',p],{encoding:'utf8'});if(r.status!==0){console.error(r.stdout+r.stderr);process.exit(1);}const f='0514-two-tier-pg19-harness-and-axiom-falsification-ci.md';if(!fs.readFileSync('docs/05-architecture/0501-contents.md','utf8').includes(f)||!fs.readFileSync('docs/05-architecture/0598-index.md','utf8').includes(f))process.exit(1);console.log('G4_0514_SPEC_VERIFIED');"
  EXPECT: G4_0514_SPEC_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=5cefed70e62077fe4d7ce872e4001f1a23073b37a105f8b7668e9f601f744d4e; exit=0; EXPECT=matched; output-sha256=9c91da46cbad8383a49bc7e5decf1ab734d51074e640e3f2ad9d5453fdac114a; output-bytes=22; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=6841f47c0ac3/53 entries

- [x] G5: Linear S-1003 closed Done with resolution comment and Wayfinder map S-998 updated (9/9 Done)
  EVIDENCE: Linear S-1003 closed Done (comment 692be0be-4247-48b6-baac-b9650c9f4b04); Wayfinder map S-998 patched with S-1003 Done (9/9 sub-issues Done).

- [x] G6: No git commits created (HEAD unchanged at 15d6916) and .unlazy/ stays untracked
  CHECK: node -e "const cp=require('child_process');const head=cp.execFileSync('git',['rev-parse','--short','HEAD'],{encoding:'utf8'}).trim();const st=cp.execFileSync('git',['status','--short'],{encoding:'utf8'});if(head!=='15d6916'||st.includes('.unlazy'))process.exit(1);console.log('G6_GIT_POLICY_VERIFIED');"
  EXPECT: G6_GIT_POLICY_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=bbb01f5ca069c54854765178376372a0d791d371a13879a78b91d5570fdda4ad; exit=0; EXPECT=matched; output-sha256=2d6c490991db87ade5db37ed669df4f347f4263855be73bcd8f3b70bd466fd4d; output-bytes=23; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=6841f47c0ac3/53 entries
