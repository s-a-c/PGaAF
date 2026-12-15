# Gates: EGM Drift Report for docs/05-architecture

OWNS: build/egm_artefacts/2026-12-15_DRIFT_REPORT.md, .unlazy/egm-drift-05-arch/GATES.md

Scope: Audit every Markdown document in docs/05-architecture/ against the current codebase and produce build/egm_artefacts/2026-12-15_DRIFT_REPORT.md in strict egm-drift-report format with ASD-STE100-compliant prose.

- [x] G1: Every file in docs/05-architecture/ has a matching `## docs/05-architecture/<file>` section in build/egm_artefacts/2026-12-15_DRIFT_REPORT.md
  CHECK: node -e "const fs=require('fs'); const docs=fs.readdirSync('docs/05-architecture').filter(f=>f.endsWith('.md')).sort(); const rep=fs.readFileSync('build/egm_artefacts/2026-12-15_DRIFT_REPORT.md','utf8'); const missing=docs.filter(d=>!rep.includes('## docs/05-architecture/'+d)); if(missing.length){console.error('MISSING:',missing); process.exit(1);} console.log('ALL_DOCS_COVERED count='+docs.length);"
  EXPECT: ALL_DOCS_COVERED
  EVIDENCE: automatic-evidence=v1; definition-sha256=ffa2a71c17c61860629dc81e6800871a07465b64f4e0e159b214767cb115aa24; exit=0; EXPECT=matched; output-sha256=ff34e414bd52723f74b20e62d6ce1eeb0eb57789bf93a785ee353d0695ddd537; output-bytes=26; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=b045b1fb2434/53 entries

- [x] G2: Report sections follow strict egm-drift-report format (every section has bullet findings or `No drift detected.`, no TODO/TBD placeholders)
  CHECK: node -e "const fs=require('fs'); const rep=fs.readFileSync('build/egm_artefacts/2026-12-15_DRIFT_REPORT.md','utf8'); if(/\b(TODO|TBD|FIXME)\b/.test(rep)){console.error('PLACEHOLDER_FOUND'); process.exit(1);} const sections=rep.split(/^## /m).slice(1); if(!sections.length){console.error('NO_SECTIONS'); process.exit(1);} for(const s of sections){const lines=s.split('\n').slice(1).map(l=>l.trim()).filter(Boolean); const ok=lines.some(l=>l==='No drift detected.'||l.startsWith('- ')); if(!ok){console.error('BAD_SECTION:',s.split('\n')[0]); process.exit(1);}} console.log('FORMAT_OK sections='+sections.length);"
  EXPECT: FORMAT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=d7e92dc0cc4a390b17db7489c3657a256927ee250ee2de8dfa17514d7c0826b5; exit=0; EXPECT=matched; output-sha256=184a504e5b89b2c4d8157ac4ab2d2bdf04b36f4aa415a8a4d0dd2eac27d755b6; output-bytes=22; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=b045b1fb2434/53 entries

- [x] G3: Report passes ASD-STE100 structural lint (`ste-lint.py --disable synonym-rotation`) with zero hard violations
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation build/egm_artefacts/2026-12-15_DRIFT_REPORT.md && echo STE_LINT_PASSED
  EXPECT: STE_LINT_PASSED
  EVIDENCE: automatic-evidence=v1; definition-sha256=416f58a87959eb78dabdc4bc9cfbf81e328bc05186e95f9f45d0d73f480380b3; exit=0; EXPECT=matched; output-sha256=7d50e520589e7d1b46a8a2d7186aaf4b21fa5c4e6603429370a6f50aecc652fa; output-bytes=159; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=b045b1fb2434/53 entries

- [x] G4: Every reported drift item cites verified document references and verified source file paths/lines read directly from the workspace
  EVIDENCE: Verified all 14 docs in docs/05-architecture/ against direct reads of Cargo.toml, deny.toml, .github/workflows/ci.yml, sql/kernel/*.sql, forma/ledgerdesk/*.toml, crates/core-axioms/src/lib.rs, crates/strata/src/lib.rs, crates/forma/src/*, crates/surfaces/*, crates/bin/*, and crates/conformance/tests/static_dag_and_purity.rs.
