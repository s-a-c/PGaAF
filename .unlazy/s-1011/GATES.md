# Unlazy Acceptance Gates — S-1011 (Milestone M4: Wave 2 Web Hypermedia + Ratatui TUI)

- [x] G1: `forma check --drift` passes with regenerated LedgerDesk SQL (`pgaaf_work_item_created` + `3.1`)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo run --package pgaaf-forma --bin forma -- check --drift --manifest forma/ledgerdesk/forma.toml --out forma/dist --rust-out crates/decisions/ledgerdesk/src/generated/mod.rs --sql-bundle-out sql/kernel/03_ledgerdesk_reference.sql && echo FORMA_DRIFT_OK
  EXPECT: FORMA_DRIFT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=ae4b772a44e0c3c4f291d0464fa10daaf91e2cc82cca2d16061c6102a892697a; exit=0; EXPECT=matched; output-sha256=8fad85153f004fb7d9658facced76dcdcac565f4c74f8ae6d407a1ade4c5a7d7; output-bytes=417; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0e6a6a32df76/53 entries

- [x] G2: Headless workspace clippy (`-D warnings`) passes cleanly (`cargo-deny` runs in CI)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo clippy --all-targets -- -D warnings && echo CLIPPY_OK
  EXPECT: CLIPPY_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=c642e4d863e5f41bc7a81a61cfa89c111a94d9757b4192b3a26c9de02deb1c27; exit=0; EXPECT=matched; output-sha256=5d8aeb98a3bfbb116169a62852c6f1745ab024be5ba16b45b71ff8b7df1a40cd; output-bytes=83; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0e6a6a32df76/53 entries

- [x] G3: Static DAG, A7 zero-PG-driver boundary, and A8 zero-JS-toolchain gates pass
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-conformance --test static_dag_and_purity && echo STATIC_A7_A8_OK
  EXPECT: STATIC_A7_A8_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=4f7b3c6b9a15afc50f796d6c2c3f8990c09a8263d8db3aa5f0c4054ebee4ce27; exit=0; EXPECT=matched; output-sha256=0393c64ac344f2f47c2a9a499f3cfa92897b530e59c06be313653d6d68847834; output-bytes=821; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0e6a6a32df76/53 entries

- [x] G4: `crates/surfaces/web` Tier 1 unit tests pass (Variant A HTML, `<= 2,048` byte inline `<script>`, CSRF fail-closed, cookie+Bearer auth, PRG, SSE HTML fragment)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-surface-web && echo WEB_UNIT_OK
  EXPECT: WEB_UNIT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=f991835d313838cb930859857246ec90c0f55d53cbd80cf6b92e9931eaf6b211; exit=0; EXPECT=matched; output-sha256=8e5ae752cd93e16439ef06fcd384cc270cc3c620e69cec91cc567b46b34ad8ec; output-bytes=815; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0e6a6a32df76/53 entries

- [x] G5: `crates/surfaces/tui` Tier 1 unit tests pass (including `TestBackend::new(60, 20)` narrow-terminal zero-clipping wrap test)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-surface-tui && echo TUI_UNIT_OK
  EXPECT: TUI_UNIT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=5c110962cc58579af3b9ec78f9838b0db3a26fcb07d4cb9e837aa9f160033f0e; exit=0; EXPECT=matched; output-sha256=238cf498cdc9eefe86c622df95deaeb846ed694ffed264d560f31a274fffab87; output-bytes=695; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0e6a6a32df76/53 entries

- [x] G6: Existing Tier 1 (`tier1_axioms`), Tier 2 (`tier2_distributed`), and Wave 1 (`wave1_surfaces`) live PG 19 suites remain green
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-conformance --test tier1_axioms --test tier2_distributed --test wave1_surfaces -- --test-threads=1 && echo WAVE1_REGRESSION_OK
  EXPECT: WAVE1_REGRESSION_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=52b84c3e482c2cf8ef586d8e603eec19ac6ee6e1baa74a252561e13a27def6ac; exit=0; EXPECT=matched; output-sha256=6f49ace9334f5efcb5c72f81bf5381dd7d2c9f17867d235fb055e7409526be06; output-bytes=2605; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0e6a6a32df76/53 entries

- [x] G7: Wave 2 live two-node PG 19 conformance suite passes (`wave2_surfaces`: Web Variant A PRG, `pgaaf tui --smoke`, `<200ms` TUI->Web coalesced SSE HTML fragment, and instant `policy_epoch` `event: revoked` closure on both streams)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-conformance --test wave2_surfaces && echo WAVE2_LIVE_OK
  EXPECT: WAVE2_LIVE_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=70a6db319667c6b2a0e42c70cb7fce8b6619feb71c1458535b0dd3da02658862; exit=0; EXPECT=matched; output-sha256=2dbc87f66c24ea36134194edca3fee9a787c7d2677d61d1ba6685258e783da18; output-bytes=535; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0e6a6a32df76/53 entries

- [x] G8: `0518-m4-wave2-implementation-decisions.md` passes `ste-lint.py` with zero hard violations
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py docs/05-architecture/0518-m4-wave2-implementation-decisions.md && echo STE_LINT_OK
  EXPECT: STE_LINT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=86e248fccefe277e39457fd962c88a52ff974ec26cdb78a5397e7bea5d362940; exit=0; EXPECT=matched; output-sha256=5ce5ed92c47ecc2ae9068bd832b75ab9d8c63ee7081733494cbb329a441c36a1; output-bytes=777; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=0e6a6a32df76/53 entries
