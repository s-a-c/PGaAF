# conformance (`crates/conformance`)

## Overview
Crate root for `pgaaf-conformance`, the PGaAF Axiom Conformance & Falsification Harness package. Provides DSN/credential environment helpers and reusable live-cluster integration fixtures (`MockIdp`, `MultiAppEnv`, `spawn_sse_reader`) under `src/` for the integration test suites under `tests/`.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Conformance library exporting DSN/password env helpers (`lib.rs`) and live-cluster test fixtures (`harness.rs`: `MockIdp`, `MultiAppEnv`, `SseFrame`, `spawn_sse_reader`).
