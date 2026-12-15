# Gates: S-1006 Wave 2 Hypermedia Web UI and Ratatui TUI Prototype

OWNS: prototypes/s-1006-wave2-hypermedia-tui/**, docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md, docs/05-architecture/0501-contents.md, docs/05-architecture/0598-index.md

Scope: Build and verify the throwaway Rust Wave 2 prototype (axum + maud Server-Driven Hypermedia over SSE + ratatui TUI) over the Wave 1 gateway contract with zero JS build toolchain and zero PG drivers, apply operator HITL verdict, ratify 0513, and close S-1006.

- [x] G1: Throwaway Rust workspace compiles cleanly with cargo build
  CHECK: node -e "const cp=require('child_process');const r=cp.spawnSync('cargo',['build','--manifest-path','prototypes/s-1006-wave2-hypermedia-tui/Cargo.toml'],{encoding:'utf8'});if(r.status!==0){console.error(r.stderr);process.exit(1);}console.log('G1_PROTO_BUILD_OK');"
  EXPECT: G1_PROTO_BUILD_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=9b8f1d4b2d670997bf77c036807ae7e1153033e615bb8242d165812d277e9c8c; exit=0; EXPECT=matched; output-sha256=47e326ba53b9183be4f910d6ba4f9aeacb266854800171dbf90c45902793d485; output-bytes=18; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ec15063806b/53 entries

- [x] G2: A7 and A8 falsifier passes (zero PG drivers in cargo metadata and zero JS build files in prototype)
  CHECK: node -e "const cp=require('child_process'),fs=require('fs'),path=require('path');const meta=JSON.parse(cp.execFileSync('cargo',['metadata','--format-version','1','--manifest-path','prototypes/s-1006-wave2-hypermedia-tui/Cargo.toml'],{encoding:'utf8'}));const banned=new Set(['tokio-postgres','postgres','deadpool-postgres','sqlx','diesel','libpq-sys','pq-sys']);const bad=meta.packages.filter(p=>banned.has(p.name)).map(p=>p.name);if(bad.length){console.error('BANNED_PG_DRIVERS:',bad);process.exit(1);}const root='prototypes/s-1006-wave2-hypermedia-tui';if(fs.existsSync(path.join(root,'package.json'))||fs.existsSync(path.join(root,'node_modules'))){console.error('JS_TOOLCHAIN_FOUND');process.exit(1);}console.log('G2_A7_A8_ZERO_PG_ZERO_JS_OK');"
  EXPECT: G2_A7_A8_ZERO_PG_ZERO_JS_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=9535675a8a0c699c42498070f89cc9e8fbb4f8e6806fb3ee2e697dfaac62da50; exit=0; EXPECT=matched; output-sha256=2ed53c679fe95abe9a450b0f176d53af55f3c561ef88ba1695632a36639df01c; output-bytes=28; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ec15063806b/53 entries

- [x] G3: Live gateway Web UI (?variant=A and ?variant=B) and proto-tui --smoke verify discover_surface, SSE coalesced deltas, and policy_epoch revocation
  CHECK: node -e "const cp=require('child_process');(async()=>{const s=await (await fetch('http://127.0.0.1:8787/v3/surface')).json();if(s.schema_version!=='3.1')process.exit(1);const a=await (await fetch('http://127.0.0.1:8787/?variant=A')).text();const b=await (await fetch('http://127.0.0.1:8787/?variant=B')).text();if(!a.includes('command=\"show-modal\"')||!a.includes('popover')||!b.includes('Split-Pane'))process.exit(1);const r=cp.spawnSync('cargo',['run','--quiet','--manifest-path','prototypes/s-1006-wave2-hypermedia-tui/Cargo.toml','-p','proto-tui','--','--smoke'],{encoding:'utf8'});if(r.status!==0||!r.stdout.includes('PROTO_TUI_SMOKE_OK')){console.error(r.stdout+r.stderr);process.exit(1);}console.log('G3_LIVE_WEB_TUI_SSE_OK');})().catch(e=>{console.error(e);process.exit(1);});"
  EXPECT: G3_LIVE_WEB_TUI_SSE_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=75d2c6bcc2ab7d26459b31a4daa148c51680f16ad95123715e5d2de2958ef478; exit=0; EXPECT=matched; output-sha256=12e134448fe3cce8a212f2894f3f124e7f4611e394bde900ea5cfc7cbadfc9b0; output-bytes=23; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ec15063806b/53 entries

- [x] G4: Operator HITL inspection of Web UI and TUI completed with explicit Wave 2 verdict
  EVIDENCE: Operator verdict on 2026-12-14: pass, Variant A (Table + Native dialog Modal), responsive TUI status/footer line wrap applied and rebuilt; Linear S-1006 closed Done (comment 3f29c5d0-9821-4762-85eb-e242abf6e2e8) and map S-998 updated.

- [x] G5: Ratified Wave 2 spec 0513 exists, passes ste-lint.py with 0 hard violations, and is linked in 0501-contents.md and 0598-index.md
  CHECK: node -e "const fs=require('fs'),cp=require('child_process');const p='docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md';const s=fs.readFileSync(p,'utf8');if(!/^---\n[\s\S]*status:\s*ratified[\s\S]*---/.test(s))process.exit(1);const r=cp.spawnSync('python3',['/Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py',p],{encoding:'utf8'});if(r.status!==0){console.error(r.stdout+r.stderr);process.exit(1);}const f='0513-wave2-hypermedia-web-ui-and-ratatui-tui.md';if(!fs.readFileSync('docs/05-architecture/0501-contents.md','utf8').includes(f)||!fs.readFileSync('docs/05-architecture/0598-index.md','utf8').includes(f))process.exit(1);console.log('G5_0513_SPEC_VERIFIED');"
  EXPECT: G5_0513_SPEC_VERIFIED
  EVIDENCE: automatic-evidence=v1; definition-sha256=e5a8202454266be7858043365c17cb26e4c44a452d3f25ba6fced14d7c3bef29; exit=0; EXPECT=matched; output-sha256=e2ef0fef078620918b74152a75b1d1259a355d195f63cb7bc4a360ae0da7bad0; output-bytes=22; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=9ec15063806b/53 entries
