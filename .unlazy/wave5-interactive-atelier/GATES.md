# Gates: Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring

OWNS: crates/foundation/src/lib.rs, crates/bin/gateway/src/backend.rs, crates/bin/gateway/src/registry.rs, crates/bin/gateway/src/lib.rs, crates/surfaces/tui/**, crates/bin/cli/src/main.rs, crates/surfaces/desktop-slint/**, crates/surfaces/web/**, crates/bin/dba-ops/**, crates/conformance/tests/wave5_interactive_atelier.rs, docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md, docs/05-architecture/0501-contents.md, docs/05-architecture/0598-index.md

Scope: Implement Wave 5 (M7, Linear S-1026) per docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md (q1-q6): Forma Preview Seam in foundation and gateway with Atelier RBAC, capability-gated TUI and Desktop-Slint Schema Switchers, schema-scoped Web SSE and in-browser Atelier TOML preview within the 2,048-byte inline JS cap, dual-DSN dba-ops migrate apply-atelier under A2 SYSTEM_USER RLS and ADR-044, and live PG 19 Tier 1 conformance.

- [ ] G1: Foundation Forma Preview Seam and Gateway Atelier RBAC unit tests pass
  CWD: ../..
  CHECK: cargo test -p pgaaf-foundation -p pgaaf-bin-gateway
  EXPECT: test result: ok.

- [ ] G2: Capability-gated TUI Schema Switcher, narrow-terminal wrap, and CLI --schema tests pass
  CWD: ../..
  CHECK: cargo test -p pgaaf-surface-tui -p pgaaf-bin-cli
  EXPECT: test result: ok.

- [ ] G3: Desktop-Slint capability-gated Schema Switcher, AboutSlint, and revocation tests pass under i-slint-backend-testing
  CWD: ../..
  CHECK: cargo test -p pgaaf-surface-desktop-slint
  EXPECT: test result: ok.

- [ ] G4: Web schema-scoped SSE, 2,048-byte inline JS cap, and Atelier TOML preview tests pass
  CWD: ../..
  CHECK: cargo test -p pgaaf-surface-web
  EXPECT: test result: ok.

- [ ] G5: dba-ops migrate apply-atelier dual-DSN argument, revision selection, and digest verification unit tests pass
  CWD: ../..
  CHECK: cargo test -p pgaaf-bin-dba-ops
  EXPECT: test result: ok.

- [ ] G6: Wave 5 live PG 19 Tier 1 conformance proves Atelier preview, schema-scoped SSE, TUI smoke, dba-ops apply-atelier, and zero B3ZL vocabulary leakage
  CWD: ../..
  CHECK: cargo test -p pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1 --nocapture
  EXPECT: test result: ok.

- [ ] G7: Full headless workspace test suite, static A4/A7/A8 DAG conformance, clippy -D warnings, and cargo-deny pass
  CWD: ../..
  CHECK: cargo test -- --test-threads=1 && cargo clippy --all-targets -- -D warnings && cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check
  EXPECT: licenses ok

- [ ] G8: Architecture decision doc 0523 passes ASD-STE100 structural lint with zero hard violations
  CWD: ../..
  CHECK: python3 /Users/s-a-c/.agents/skills/asd-ste100/scripts/ste-lint.py --disable synonym-rotation docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md
  EXPECT: 0 violations
