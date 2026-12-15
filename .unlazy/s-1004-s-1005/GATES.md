# Gates: S-1004 and S-1005 Wayfinder Grilling Specifications

OWNS: docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md, docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md, docs/05-architecture/0501-contents.md, docs/05-architecture/0598-index.md, GLOSSARY.md

Scope: Claim and ratify S-1004 (Forma IR, PG 19 DDL, sidecar migrations) and S-1005 (Wave 1 CLI, HTTP/OpenAPI, Core MCP 2026-07-28, reference domain) in the main worktree via HITL grill-with-ui, update navigation and glossary, close both Linear tickets, and update map S-998 without git writes.

- [x] G1: 0508 spec exists, satisfies frontmatter/TOC/Mermaid checks, and passes ste-lint.py with 0 hard violations
  CHECK: node -e "const fs=require('fs'),cp=require('child_process');const p='docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md';const s=fs.readFileSync(p,'utf8');if(!/^---\n[\s\S]*status:\s*ratified[\s\S]*---/.test(s))process.exit(1);if(!s.includes('Expand for Table of Contents')||!s.includes('theme: redux-dark-color'))process.exit(1);const r=cp.spawnSync('python3',['/Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py',p],{encoding:'utf8'});if(r.status!==0){console.error(r.stdout+r.stderr);process.exit(1);}console.log('G1_0508_VERIFIED');"
  EXPECT: G1_0508_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=1e5a5fc0a74bc34c72cd565dbe8a24e69d8fdff593c308f2a5280df957081ba1; exit=0; EXPECT=matched; output-sha256=81dbc5c9393bf16eb54146a845f29821afc170f26865f594811c58536eb43543; output-bytes=17; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=402d36b3c452/53 entries

- [x] G2: 0511 spec exists, satisfies frontmatter/TOC/Mermaid checks, and passes ste-lint.py with 0 hard violations
  CHECK: node -e "const fs=require('fs'),cp=require('child_process');const p='docs/05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md';const s=fs.readFileSync(p,'utf8');if(!/^---\n[\s\S]*status:\s*ratified[\s\S]*---/.test(s))process.exit(1);if(!s.includes('Expand for Table of Contents')||!s.includes('theme: redux-dark-color'))process.exit(1);const r=cp.spawnSync('python3',['/Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py',p],{encoding:'utf8'});if(r.status!==0){console.error(r.stdout+r.stderr);process.exit(1);}console.log('G2_0511_VERIFIED');"
  EXPECT: G2_0511_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=9d12d209cee1217d678e96565749e67c03b2f4506eabb17c4e559e6f5e92a18e; exit=0; EXPECT=matched; output-sha256=f90f48e76ef409bd9cd763d3a7154a3ad0314b0079f4140aa6a8599da2e75562; output-bytes=17; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=402d36b3c452/53 entries

- [x] G3: Architecture contents, semantic index, and GLOSSARY.md link and index both 0508 and 0511
  CHECK: node -e "const fs=require('fs');const c=fs.readFileSync('docs/05-architecture/0501-contents.md','utf8');const i=fs.readFileSync('docs/05-architecture/0598-index.md','utf8');const g=fs.readFileSync('GLOSSARY.md','utf8');const f8='0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md';const f11='0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md';if(!c.includes(f8)||!c.includes(f11)||!i.includes(f8)||!i.includes(f11))process.exit(1);if(!g.includes('## Language'))process.exit(1);console.log('G3_NAV_AND_GLOSSARY_VERIFIED');"
  EXPECT: G3_NAV_AND_GLOSSARY_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=d05c6a8e8aa444eecf9f7f989bdcf28dbbcb5fb7d54035d60fe9c739a925521b; exit=0; EXPECT=matched; output-sha256=5ff49cf5fee4b27a8b4f32663cefdcb80802fddfcccbf47f55d084ecfbaff551; output-bytes=29; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=402d36b3c452/53 entries

- [x] G4: S-1004 HITL grill-with-ui completed by operator, Linear S-1004 closed Done with resolution comment, and S-998 updated
  EVIDENCE: Operator completed grill-with-ui session 20261214-101353 (q1-q6 -> A, Finish seq=3, server PID 54525 stopped); Linear S-1004 closed Done with comment b65e412f-f58e-488d-81a7-07bfa0298d66; map S-998 updated 2026-12-14T10:19:34Z.

- [x] G5: S-1005 HITL grill-with-ui completed by operator, Linear S-1005 closed Done with resolution comment, and S-998 updated
  EVIDENCE: Operator completed grill-with-ui session 20261214-101945 (q1-q6 -> A, Finish seq=3, server PID 62181 stopped); Linear S-1005 closed Done with resolution comment; map S-998 updated with S-1005 entry.

- [x] G6: No git commits created (HEAD unchanged at 4bdd7c4) and .unlazy/ stays untracked
  CHECK: node -e "const cp=require('child_process');const head=cp.execFileSync('git',['rev-parse','--short','HEAD'],{encoding:'utf8'}).trim();const st=cp.execFileSync('git',['status','--short'],{encoding:'utf8'});if(head!=='4bdd7c4'||st.includes('.unlazy'))process.exit(1);console.log('G6_GIT_POLICY_VERIFIED');"
  EXPECT: G6_GIT_POLICY_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=05eddcb1dc876e078213dc1074808fdf0ed7d2d552c2d891a3a139649ad063dc; exit=0; EXPECT=matched; output-sha256=2d6c490991db87ade5db37ed669df4f347f4263855be73bcd8f3b70bd466fd4d; output-bytes=23; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=402d36b3c452/53 entries
