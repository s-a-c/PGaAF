# Gates: S-1007 Wave 3 Foreign-Host Wire Contracts Research

OWNS: docs/03-research/0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md, docs/03-research/0301-contents.md, docs/03-research/0398-index.md

Scope: Claim and resolve S-1007 (M5, wayfinder:research) by writing the primary-source Wave 3 wire-contract specification for Slint Desktop, Google A2UI v1.0, and Rex in main/docs/03-research/0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md, updating research navigation, closing S-1007, and updating map S-998 without git writes.

- [x] G1: 0322 Wave 3 research spec exists, has ratified frontmatter, TOC, Mermaid diagrams, Primary Sources, and passes ste-lint.py with 0 hard violations
  CHECK: node -e "const fs=require('fs'),cp=require('child_process');const p='docs/03-research/0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md';const s=fs.readFileSync(p,'utf8');if(!/^---\n[\s\S]*status:\s*ratified[\s\S]*---/.test(s))process.exit(1);if(!s.includes('Expand for Table of Contents')||!s.includes('theme: redux-dark-color')||!s.includes('Primary Sources'))process.exit(1);const r=cp.spawnSync('python3',['/Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py',p],{encoding:'utf8'});if(r.status!==0){console.error(r.stdout+r.stderr);process.exit(1);}console.log('G1_0322_VERIFIED');"
  EXPECT: G1_0322_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=b313460710a6f00430b8b627d5d32c510a8aff7de3d56e7b9d35a783519a5054; exit=0; EXPECT=matched; output-sha256=d30dfde333a8cbc23dfd46ba283bf7915bebbd2af002d7b195d14db1cc125057; output-bytes=17; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=d50bf7795af6/53 entries

- [x] G2: Research contents and semantic index link 0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md
  CHECK: node -e "const fs=require('fs');const f='0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md';const c=fs.readFileSync('docs/03-research/0301-contents.md','utf8');const i=fs.readFileSync('docs/03-research/0398-index.md','utf8');if(!c.includes(f)||!i.includes(f))process.exit(1);console.log('G2_RESEARCH_NAV_VERIFIED');"
  EXPECT: G2_RESEARCH_NAV_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=59826cf48b4179d37635e760998664d6a5ab4a3ef0f57a457076d3a339144013; exit=0; EXPECT=matched; output-sha256=561b21076e804c5f8de025f7ab2cf613cc1c72c25b2eb2b3f612efe1f5f9a9d1; output-bytes=25; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=d50bf7795af6/53 entries

- [x] G3: Linear S-1007 closed Done with resolution comment and map S-998 updated
  EVIDENCE: Linear S-1007 closed Done at 2026-12-14T12:57:20Z with comment d4366315-c0bb-4414-886c-043d5cfbed90; map S-998 updated at 2026-12-14T12:57:21Z.

- [x] G4: No git commits created (HEAD unchanged at 670a578) and .unlazy/ stays untracked
  CHECK: node -e "const cp=require('child_process');const head=cp.execFileSync('git',['rev-parse','--short','HEAD'],{encoding:'utf8'}).trim();const st=cp.execFileSync('git',['status','--short'],{encoding:'utf8'});if(head!=='670a578'||st.includes('.unlazy'))process.exit(1);console.log('G4_GIT_POLICY_VERIFIED');"
  EXPECT: G4_GIT_POLICY_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=01c4b5879ea941d6cffa78309d819279ec69844688432565ec465bf4566d6262; exit=0; EXPECT=matched; output-sha256=9128f0de609e92c25e86282469c91bd1db1444aea4ca23a84aa5000bddeed24c; output-bytes=23; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=d50bf7795af6/53 entries
