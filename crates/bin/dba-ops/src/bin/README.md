# DBA Operations Default Binary (`pgaaf-bin-dba-ops/src/bin`)

## Overview
Provides the default executable entrypoint `dba-ops` configured by `default-run = "dba-ops"` in `crates/bin/dba-ops/Cargo.toml`.
It delegates all CLI parsing and execution directly to `pgaaf_bin_dba_ops::run_cli`.

## Interface
- `main` [`dba-ops.rs:main`]: asynchronous Tokio entrypoint that awaits `pgaaf_bin_dba_ops::run_cli` and returns its `ExitCode`.

## Invariants
- Enforces `#![forbid(unsafe_code)]` at crate entrypoint level [`dba-ops.rs`].
- Contains zero business logic, keeping binary behavior identical to `src/main.rs` [`dba-ops.rs:main`].

## Side Effects
- Delegates all PostgreSQL 19, filesystem, Docker, and stdio side effects to `pgaaf_bin_dba_ops::run_cli` [`dba-ops.rs:main`].

## Verification
- Run: `cargo test -p pgaaf-bin-dba-ops`
