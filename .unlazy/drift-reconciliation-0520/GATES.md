# Gates: PGaAF 0520 Drift Reconciliation Execution

OWNS: crates/**, docs/05-architecture/**, Cargo.toml, Cargo.lock, deny.toml, .unlazy/drift-reconciliation-0520/GATES.md

Scope: Implement all ratified 0520 drift reconciliation decisions (Q1-Q6), verify clippy, tests, cargo-deny, and STE lint, then commit and push to origin/main.

- [x] G1: Workspace headless clippy passes with zero warnings
  CHECK: cargo clippy --all-targets -- -D warnings && echo CLIPPY_OK
  EXPECT: CLIPPY_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=a21149c4338ffe722a5cc7f436385a3f86a1c10f9336e4c25d9dfdf5d5433078; exit=0; EXPECT=matched; output-sha256=b0b28e12659f11988d4445749a978200d2239dcb26d0396087e3a1f09a61674e; output-bytes=83; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=8b6c0a750401/53 entries

- [x] G2: Static DAG, purity, and strict foundation-only surface edge allowlist tests pass
  CHECK: cargo test --package pgaaf-conformance --test static_dag_and_purity && echo STATIC_DAG_OK
  EXPECT: STATIC_DAG_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=164f1481eae6bfbd7712c37df836595d3e987d6b0e3befe3beb65d1128132004; exit=0; EXPECT=matched; output-sha256=c4662c9d3ae7d6ebad31f79ade9bf73d8e31a7bd205b1dfb404febf7315f87e8; output-bytes=819; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=8b6c0a750401/53 entries

- [x] G3: Unit tests across strata, foundation, surfaces, and binaries pass
  CHECK: cargo test --package pgaaf-strata --package pgaaf-foundation --package pgaaf-surface-http --package pgaaf-surface-cli --package pgaaf-surface-mcp --package pgaaf-surface-web --package pgaaf-surface-tui --package pgaaf-surface-a2ui --package pgaaf-surface-rex --package pgaaf-bin-cli --package pgaaf-bin-dba-ops && echo UNIT_TESTS_OK
  EXPECT: UNIT_TESTS_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=d1933bf58d8acf0a8d47c7dcb55fe6afbb36da321e7c1a1078d57785668048a7; exit=0; EXPECT=matched; output-sha256=d69aa94baf4ab218d24c5dc59db8661eb8f71f6dbd63dd7852cab28192c264fd; output-bytes=6774; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=8b6c0a750401/53 entries

- [x] G4: Headless cargo-deny license and ban policy passes after TLS dependency addition
  CHECK: cargo deny --exclude pgaaf-surface-desktop-slint check && echo CARGO_DENY_OK
  EXPECT: CARGO_DENY_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=b43f9f1be2306c31d5ebdecaefea01032811b2a1710e6e341bf309527b2ce567; exit=0; EXPECT=matched; output-sha256=331a1ee62213ddacd2012045a6696365f5f19eb974a9662fdaa0fb67e20b6430; output-bytes=4204; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=8b6c0a750401/53 entries

- [x] G5: New reconciliation spec 0520 passes ASD-STE100 structural lint with zero hard violations
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation docs/05-architecture/0520-drift-reconciliation-decisions.md && echo STE_LINT_OK
  EXPECT: STE_LINT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=1d99cf90b092da01e4d5b4dfe88a687c8824600ca363ec183e933848c599300c; exit=0; EXPECT=matched; output-sha256=e06ac6a84e133fd45c51e7ba71a2a08273236324ebaa0ab3f3303c6b6b7ab77c; output-bytes=156; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=8b6c0a750401/53 entries

- [x] G6: Working tree is clean and HEAD is pushed to origin/main
  CHECK: node -e "const cp=require('child_process'); const st=cp.execSync('git status --porcelain').toString().trim(); if(st){console.error('DIRTY:\n'+st); process.exit(1);} const h=cp.execSync('git rev-parse HEAD').toString().trim(); const r=cp.execSync('git rev-parse origin/main').toString().trim(); if(h!==r){console.error('UNPUSHED',h,r); process.exit(1);} console.log('GIT_PUSHED_OK '+h);"
  EXPECT: GIT_PUSHED_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=1e082377de7fcbae0bf035fad24cca67367517479a49e8ed294f485bba705f74; exit=0; EXPECT=matched; output-sha256=f877158e0a81eae747dfa258fb36f59ea9ffc5849da66629653f613a9d34c77e; output-bytes=55; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=8b6c0a750401/53 entries
