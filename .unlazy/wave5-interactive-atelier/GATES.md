# Gates: Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring

OWNS: crates/foundation/src/lib.rs, crates/bin/gateway/src/backend.rs, crates/bin/gateway/src/registry.rs, crates/bin/gateway/src/lib.rs, crates/surfaces/tui/**, crates/bin/cli/src/main.rs, crates/surfaces/desktop-slint/**, crates/surfaces/web/**, crates/bin/dba-ops/**, crates/forma/src/{linter.rs,package.rs,ir.rs}, Cargo.lock, crates/conformance/tests/wave5_interactive_atelier.rs, .github/workflows/ci.yml, GLOSSARY.md, docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md, docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md, docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md, docs/05-architecture/0501-contents.md, docs/05-architecture/0598-index.md

Scope: Implement Wave 5 (M7, Linear S-1026) per docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md (q1-q6): Forma Preview Seam in foundation and gateway with Atelier RBAC, capability-gated TUI and Desktop-Slint Schema Switchers, schema-scoped Web SSE and in-browser Atelier TOML preview within the 2,048-byte inline JS cap, dual-DSN dba-ops migrate apply-atelier under A2 SYSTEM_USER RLS and ADR-044, and live PG 19 Tier 1 conformance.

- [x] G1: Foundation Forma Preview Seam preview unit tests and the RBAC role predicate pass
  CWD: ../..
  CHECK: cargo test -p pgaaf-foundation -p pgaaf-bin-gateway
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=cea4453d9aefbb9b4e398a01a242bfff4106d3029a05b0c1b920ed0a825be373; exit=0; EXPECT=matched; output-sha256=e62e290741eda757bf815cf4ef91c4a7167d85c8147db0dc5020a5d6be398d8e; output-bytes=2556; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/wave5; path=c68ea636a4af/53 entries

- [x] G2: Capability-gated TUI Schema Switcher, narrow-terminal wrap, and CLI --schema tests pass
  CWD: ../..
  CHECK: cargo test -p pgaaf-surface-tui -p pgaaf-bin-cli
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=8f3a400ed8faf41ff43fbf0ea9ca87c9224151971229b3441ce42819dceef3ac; exit=0; EXPECT=matched; output-sha256=3afc282433bc5ee0d0fe7684368eaf89c95b3ef949e1713ec2c732a705907db7; output-bytes=2187; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/wave5; path=c68ea636a4af/53 entries

- [x] G3: Desktop-Slint capability-gated Schema Switcher, AboutSlint, and revocation tests pass under i-slint-backend-testing
  CWD: ../..
  CHECK: cargo test -p pgaaf-surface-desktop-slint
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=aac505e99918fe83776a3ac8ff18d2b94f97e865680c8aba032a3b3e3a24eb2a; exit=0; EXPECT=matched; output-sha256=4830d1bb9ff725524053ff5dd5a377f33f1f7257b5a613817624e5fc2af87c01; output-bytes=1225; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/wave5; path=c68ea636a4af/53 entries

- [x] G4: Web schema-scoped SSE, 2,048-byte inline JS cap, and Atelier TOML preview tests pass
  CWD: ../..
  CHECK: cargo test -p pgaaf-surface-web
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=a74ea9bd4d0c90b1782f5bc2ee25511a29ff0d258729568339650c55c19d8117; exit=0; EXPECT=matched; output-sha256=c726aa8b8458470d0653efed001afbaf8236da6d6e21edd892edc2835347c500; output-bytes=2158; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/wave5; path=c68ea636a4af/53 entries

- [x] G5: dba-ops migrate apply-atelier dual-DSN argument, revision selection, and digest verification unit tests pass
  CWD: ../..
  CHECK: cargo test -p pgaaf-bin-dba-ops -p pgaaf-forma
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=223e0e0ecaed7c29cc17bcb0ca4a04dc7f97fc194bb54ad15cbdee83da181c90; exit=0; EXPECT=matched; output-sha256=2b90f0dd54c2310a9cfac00ed95ab14402e8195ae1939453f39d598623d14923; output-bytes=2430; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/wave5; path=c68ea636a4af/53 entries

- [x] G6: Wave 5 live PG 19 Tier 1 conformance proves Atelier preview, schema-scoped SSE, TUI smoke, dba-ops apply-atelier, and zero B3ZL vocabulary leakage (Step 6 run of wave4_b3zl_vocabulary_isolation_from_core satisfies the vocabulary clause)
  CWD: ../..
  CHECK: cargo test -p pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1 --nocapture
  EXPECT: test result: ok.
  EVIDENCE: automatic-evidence=v1; definition-sha256=5feca1f498c27c1d968c06a68165b729ed23c4f420efece1f2069f0628db2369; exit=0; EXPECT=matched; output-sha256=c87e985508a3ee3daec1e7c519f260c166cdcab84649562d83554f48e99c33ca; output-bytes=1640; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/wave5; path=c68ea636a4af/53 entries

- [x] G7: Full headless workspace test suite, static A4/A7/A8 DAG conformance, clippy -D warnings, and cargo-deny pass
  CWD: ../..
  CHECK: cargo test -- --test-threads=1 && cargo clippy --all-targets -- -D warnings && cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check
  EXPECT: licenses ok
  EVIDENCE: automatic-evidence=v1; definition-sha256=350adeaab80de83f76428acc12133bd5f7f525f383c503e918c978d29cf34e28; exit=0; EXPECT=matched; output-sha256=f3dfa1ae91e6db6e8e52037f77280e2f39cc3c8694cef2f511f657f99195f2c0; output-bytes=26332; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/wave5; path=c68ea636a4af/53 entries

- [x] G8: Architecture decision doc 0523 passes ASD-STE100 structural lint with zero hard violations
  CWD: ../..
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md
  EXPECT: 0 violations
  EVIDENCE: automatic-evidence=v1; definition-sha256=6748f961ab26522ebaa41f6829957f50ce74f890692d038b6fc639a05f72de39; exit=0; EXPECT=matched; output-sha256=04e666aeec853dbfbfdb529b0db7eddfe4864f509428427828c47d26dc85433d; output-bytes=144; shell=/bin/sh; cwd=/Users/s-a-c/Projects/s-a-c/PGaAF/wave5; path=c68ea636a4af/53 entries
