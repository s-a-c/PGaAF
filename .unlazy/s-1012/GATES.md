# Unlazy Acceptance Gates — S-1012 (Milestone M5: Wave 3 Slint Desktop, A2UI v1.0, and Rex)

- [x] G1: `forma check --drift` passes with regenerated LedgerDesk SQL (`surface_visibility` Wave 3 + `3.2`)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo run --package pgaaf-forma --bin forma -- check --drift --manifest forma/ledgerdesk/forma.toml --out forma/dist --rust-out crates/decisions/ledgerdesk/src/generated/mod.rs --sql-bundle-out sql/kernel/03_ledgerdesk_reference.sql && echo FORMA_DRIFT_OK
  EXPECT: FORMA_DRIFT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=ae4b772a44e0c3c4f291d0464fa10daaf91e2cc82cca2d16061c6102a892697a; exit=0; EXPECT=matched; output-sha256=df167f5bc138c21851420e9dcf6982765a5e4ea2efa437375f5fe8bee8b27173; output-bytes=417; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries

- [x] G2: Headless workspace clippy (`-D warnings`) passes cleanly
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo clippy --all-targets -- -D warnings && echo HEADLESS_CLIPPY_OK
  EXPECT: HEADLESS_CLIPPY_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=ca9d30a7eae36c8a012dd5e25ff81324f56537527b27ae0f79a2155b688cd0d6; exit=0; EXPECT=matched; output-sha256=ac70df7bbf97c9e961137290f8fb69e9d7fa2acc42dea31525ab01ccadbf2140; output-bytes=92; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries

- [x] G3: Static DAG, A7 zero-PG-driver, and A8 isolation gates pass
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-conformance --test static_dag_and_purity && echo STATIC_A7_A8_OK
  EXPECT: STATIC_A7_A8_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=4f7b3c6b9a15afc50f796d6c2c3f8990c09a8263d8db3aa5f0c4054ebee4ce27; exit=0; EXPECT=matched; output-sha256=e1e7b74fc6259f9c44a803d55d6615d63e87e14bb3e87d321d9b6f1d1cc10abd; output-bytes=821; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries

- [x] G4: `crates/surfaces/a2ui` unit & golden-byte tests pass (Draft 2020-12 schema validation, `{is_some, value}` isolation, canonical `sha256`, router SSE + `@call` guards)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-surface-a2ui && echo A2UI_UNIT_OK
  EXPECT: A2UI_UNIT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=8854fd458ce8068822e188e9b357e0edc24ea71704796b7a391ff6c1abc56a7d; exit=0; EXPECT=matched; output-sha256=42d0146b0fccf430a689f170b36742f212c5ce8ea9e0794cc21523940ed67b1a; output-bytes=937; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries

- [x] G5: `crates/surfaces/rex` unit & golden-byte tests pass (OSC 7501/7577 SHA-256 MAC, `RexSecretHygiene` child-env strip, `init.lua` golden `sha256` + `full_moon` AST parse + injection fuzz)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-surface-rex && echo REX_UNIT_OK
  EXPECT: REX_UNIT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=b8d822b942ea43578a63c6467f62814adedeaf5745f511b1bba4cdfd86b552a8; exit=0; EXPECT=matched; output-sha256=d6151ef413b996738f47c1aae4c148cbfb780c8829f548f82f643ce7d3f7b642; output-bytes=1240; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries

- [x] G6: Isolated `gui-slint-lane` (`pgaaf-surface-desktop-slint` with `renderer-skia` + `i-slint-backend-testing`) clippy and tests pass (`AboutSlint` attribution + zero PG drivers)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo clippy --package pgaaf-surface-desktop-slint --all-targets -- -D warnings && cargo test --package pgaaf-surface-desktop-slint && echo SLINT_GUI_OK
  EXPECT: SLINT_GUI_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=a57e2ed99b1b83fc9f3199e79eb0caf6ad02db0f13c4e5c5c48e37a16827281f; exit=0; EXPECT=matched; output-sha256=150bbe86ec6f094a2ddaa1ed93afcecc8dccf7c7ad2d4d0815014fe04611dca7; output-bytes=1149; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries

- [x] G7: Live two-node PG 19 regression suites (`tier1_axioms`, `tier2_distributed`, `wave1_surfaces`, `wave2_surfaces`) remain green at `schema_version` `3.2`
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-conformance --test tier1_axioms --test tier2_distributed --test wave1_surfaces --test wave2_surfaces -- --test-threads=1 && echo REGRESSION_OK
  EXPECT: REGRESSION_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=50f0c3b9e4f04a203a5e9ae64ff88f0b398a506111f26df6799c6dd3cf72151b; exit=0; EXPECT=matched; output-sha256=4224762e2c6cfadd7a2b948daa2a1c11c988963b28d00799c29f1e29c0f5ca03; output-bytes=3117; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries

- [x] G8: Live two-node PG 19 Wave 3 conformance suite passes (`wave3_surfaces`: A2UI live SSE + `@call` + `event: revoked`, `pgaaf rex emit-lua` live discovery + Lua AST, `discover_surface('desktop-slint', 3, 'all')` `3.2`)
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: cargo test --package pgaaf-conformance --test wave3_surfaces -- --test-threads=1 && echo WAVE3_LIVE_OK
  EXPECT: WAVE3_LIVE_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=edb2475d47441ec57fb11d8bfc67ce3a8355298cd6470ab8f6868df3dab70f84; exit=0; EXPECT=matched; output-sha256=ca373b0a702a16ce136684fe442c205e48a37900749a800339c77e0eb15ce690; output-bytes=567; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries

- [x] G9: `0519-m5-wave3-implementation-decisions.md` passes `ste-lint.py` with zero hard violations
  CWD: /Users/s-a-c/Projects/s-a-c/PGaAF/main
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py docs/05-architecture/0519-m5-wave3-implementation-decisions.md && echo STE_LINT_OK
  EXPECT: STE_LINT_OK
  EVIDENCE: automatic-evidence=v1; definition-sha256=668ab76cd649e683c67bc0a21bb864d30ead32cc5592317cac78684a58147f66; exit=0; EXPECT=matched; output-sha256=dc9cc251666637cb6250b4c4e90d72c31a780755e69500685256912e7a4e7e1f; output-bytes=360; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/main; path=f77c0d1eadc3/53 entries
