# Gates: Wave 4 First-Party Consumer Apps (Atelier and B3ZL)

OWNS: crates/forma/**, crates/strata/src/lib.rs, crates/surfaces/web/**, crates/surfaces/tui/**, crates/surfaces/a2ui/**, forma/atelier/**, forma/b3zl/**, forma/dist/**, crates/decisions/atelier/**, crates/decisions/b3zl/**, sql/kernel/04_atelier_app.sql, sql/kernel/05_b3zl_app.sql, crates/bin/gateway/**, crates/conformance/**, docs/05-architecture/**, Cargo.toml, Cargo.lock

Scope: Implement Wave 4 per docs/05-architecture/0522-wave4-atelier-b3zl-design-decisions.md (q1-q6): generic Forma CommandKind codegen + in-memory compile API, Atelier leaf consumer app authoring and compiling B3ZL, B3ZL leaf consumer app with vocabulary isolation, pluggable DomainModule gateway registry with dynamic RBAC and multi-schema verification, schema-driven Web/TUI/A2UI projection, and live PG 19 Tier 1 conformance.

- [x] G1: Forma generic CommandKind (CreateEntity, UpdateEntity, InsertTemporal), in-memory compile API, and LedgerDesk FORMA_IR_SHA256 invariance tests pass
  CHECK: cargo test -p pgaaf-forma
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=b0f64471fe352dcece1f72024b7ecda1444dbbf2652086e51b2327d0ad40fad5; exit=0; EXPECT=matched; output-sha256=3a558f52de272e203e26b5701a1775381866d6c311ee3f3731c14f8596134a1c; output-bytes=1370; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/implement_wave_four_atelier/.unlazy/wave4-atelier-b3zl; path=9f73d61ebce8/53 entries

- [x] G2: Atelier and B3ZL pure Decide crates compile, pass unit tests, and pass A4 clippy purity with zero warnings
  CHECK: cargo test -p pgaaf-decision-atelier -p pgaaf-decision-b3zl && cargo clippy -p pgaaf-decision-atelier -p pgaaf-decision-b3zl --all-targets -- -D warnings
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=365b603446537906b77e50e75d06f6017a8ea89f68e34438f6fc948946b953e8; exit=0; EXPECT=matched; output-sha256=2c9747edb17acf6f6f8a5dec15a0be925e7823594bb431ff90d53ebf2b7456f0; output-bytes=2493; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/implement_wave_four_atelier/.unlazy/wave4-atelier-b3zl; path=9f73d61ebce8/53 entries

- [x] G3: Forma drift check passes with zero drift across LedgerDesk, Atelier, and B3ZL
  CWD: ../..
  CHECK: cargo run -p pgaaf-forma --bin forma -- check --drift --manifest forma/ledgerdesk/forma.toml --out forma/dist --rust-out crates/decisions/ledgerdesk/src/generated/mod.rs --sql-bundle-out sql/kernel/03_ledgerdesk_reference.sql && cargo run -p pgaaf-forma --bin forma -- check --drift --manifest forma/atelier/forma.toml --out forma/dist --rust-out crates/decisions/atelier/src/generated/mod.rs --sql-bundle-out sql/kernel/04_atelier_app.sql && cargo run -p pgaaf-forma --bin forma -- check --drift --manifest forma/b3zl/forma.toml --out forma/dist --rust-out crates/decisions/b3zl/src/generated/mod.rs --sql-bundle-out sql/kernel/05_b3zl_app.sql
  EXPECT: zero drift
  EVIDENCE: automatic-evidence=v1; definition-sha256=a940b45eb7fe498fb46c6abc135bfe8ed43c80554f66d1b385e3c9a6505cbc13; exit=0; EXPECT=matched; output-sha256=7e8e694ae6e452346fdd324833ccfb2908de6950fa88a511c73edbf4fe1a48ff; output-bytes=1165; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/implement_wave_four_atelier; path=91409474bae0/53 entries

- [x] G4: Strata LISTEN, multi-app DomainModule gateway, and schema-driven Web, TUI, and A2UI surface tests pass
  CHECK: cargo test -p pgaaf-strata -p pgaaf-bin-gateway -p pgaaf-surface-web -p pgaaf-surface-tui -p pgaaf-surface-a2ui
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=9a349688e9068945dc37f1a21ca45d79a2f67aa30e5a46e432bf3ce815ffd826; exit=0; EXPECT=matched; output-sha256=ec15a1ad08e8be3d58dec01d1f1457ab710f5446bfc9f1dd48155ee0036fcd82; output-bytes=6131; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/implement_wave_four_atelier/.unlazy/wave4-atelier-b3zl; path=9f73d61ebce8/53 entries

- [x] G5: Wave 4 live PG 19 Tier 1 conformance proves Atelier builds and publishes B3ZL, 3-app coexistence works across surfaces, and zero B3ZL terms leak into core
  CHECK: cargo test -p pgaaf-conformance --test wave4_consumer_apps -- --test-threads=1 --nocapture
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=0fddf4d1987d7f2ad05379d0ce1f00933aa3205daf98f8265a1122596858d320; exit=0; EXPECT=matched; output-sha256=efa963d61ce4bd1a4affbd8bdeed9564b715f9c854b9cf592ae3fa70df1b44bb; output-bytes=1339; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/implement_wave_four_atelier/.unlazy/wave4-atelier-b3zl; path=9f73d61ebce8/53 entries

- [x] G6: Full headless workspace test suite, static A4/A7/A8 DAG conformance, and clippy pass with zero warnings
  CHECK: cargo test -- --test-threads=1 && cargo clippy --all-targets -- -D warnings
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=43beb513899f44ac3a6ceaeb36221e816c939d36f571c2ca51400c3aed25b978; exit=0; EXPECT=matched; output-sha256=b57549b61db122e2bd78caf4555369f14ac9bb89b6f0b6912d39a0753674aed5; output-bytes=22289; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/implement_wave_four_atelier/.unlazy/wave4-atelier-b3zl; path=9f73d61ebce8/53 entries

- [x] G7: Workspace license and dependency policy passes cargo-deny for headless A8 and full workspace
  CWD: ../..
  CHECK: cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check
  EXPECT: licenses ok
  EVIDENCE: automatic-evidence=v1; definition-sha256=cff2678957fda9fc23c6d4c630c292d3a0240afa914b4a55dfc0f11adace0038; exit=0; EXPECT=matched; output-sha256=65fe48dfb9ddf46a5c001a924b3b7191a4f2ba01f68907017e398d75c51ea78c; output-bytes=5156; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/implement_wave_four_atelier; path=91409474bae0/53 entries

- [x] G8: Architecture decision doc 0522 passes ASD-STE100 structural lint with zero hard violations
  CWD: ../..
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation docs/05-architecture/0522-wave4-atelier-b3zl-design-decisions.md
  EXPECT: 0 violations
  EVIDENCE: automatic-evidence=v1; definition-sha256=1179e4d82a91d739bfc83b9222dd0774b3095d7d189070e9ff39640517f36084; exit=0; EXPECT=matched; output-sha256=9d42a82efb2669cee9d1b0995a5290206f9b6f9c8e4414b0806828a02025590a; output-bytes=144; shell=/bin/sh; cwd=/Users/s-a-c/.gemini/antigravity/worktrees/PGaAF/implement_wave_four_atelier; path=91409474bae0/53 entries
