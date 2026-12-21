# conformance (`crates/conformance`)

## Overview
Crate root for `pgaaf-conformance`, the PGaAF Axiom Conformance & Falsification Harness package. Provides DSN/credential environment helpers and reusable live-cluster integration fixtures (`MockIdp`, `MultiAppEnv`, `spawn_sse_reader`) under `src/` for the integration test suites under `tests/`.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Conformance library exporting DSN/password env helpers (`lib.rs`) and live-cluster test fixtures (`harness.rs`: `MockIdp`, `MultiAppEnv`, `SseFrame`, `spawn_sse_reader`).
- `tests`: Integration and falsification test suites (`static_dag_and_purity.rs`, `tier1_axioms.rs`, `tier2_distributed.rs`, `optional_seams.rs`, `wave1_surfaces.rs`, `wave2_surfaces.rs`, `wave3_surfaces.rs`, `wave4_consumer_apps.rs`, `wave5_interactive_atelier.rs`, `wave6_b3zl_and_atelier_ast.rs`, `m8_1_self_upgrade_compat.rs`).
