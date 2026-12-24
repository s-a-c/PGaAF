# conformance (`crates/conformance`)

## Overview
Crate root for `pgaaf-conformance`, the PGaAF Axiom Conformance & Falsification Harness package. Provides DSN/credential environment helpers and reusable live-cluster integration fixtures (`MockIdp`, `MultiAppEnv`, `spawn_sse_reader`) under `src/` for the integration test suites under `tests/`.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Conformance library exporting DSN/password env helpers (`lib.rs`) and live-cluster test fixtures (`harness.rs`: `MockIdp`, `MultiAppEnv`, `SseFrame`, `spawn_sse_reader`).
- `tests`: Integration and falsification suites (`m10_wave8_ux_sse_rex_kek.rs`, `m8_1_self_upgrade_compat.rs`, `m9_1_pitr_repack_quota_offboard.rs`, `optional_seams.rs`, `static_dag_and_purity.rs`, `tier1_axioms.rs`, `tier2_distributed.rs`, `wave1_surfaces.rs`, `wave2_surfaces.rs`, `wave3_surfaces.rs`, `wave4_consumer_apps.rs`, `wave5_interactive_atelier.rs`, `wave6_b3zl_and_atelier_ast.rs`, `wave7_dba_ops_inspect.rs`, `wave7_dba_ops_partition.rs`, `wave7_ops_failover_telemetry.rs`, `wave7_pool_and_breaker.rs`, `wave7_telemetry.rs`).
