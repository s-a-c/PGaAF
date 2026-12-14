# Conformance Library (`pgaaf-conformance/src`)

## Overview
Library target for the PGaAF Axiom Conformance & Falsification Harness. Declares zero runtime `[dependencies]` and exports environment-variable key constants, default local PostgreSQL primary/standby DSN constants (`127.0.0.1:55432` and `127.0.0.1:55433`), and helper functions that resolve those DSNs from the process environment with fallback defaults.

## Interface
- `[lib.rs:PRIMARY_DSN_ENV]` `pub const PRIMARY_DSN_ENV: &str = "PGAAF_PRIMARY_DSN"`.
- `[lib.rs:STANDBY_DSN_ENV]` `pub const STANDBY_DSN_ENV: &str = "PGAAF_STANDBY_DSN"`.
- `[lib.rs:GATEWAY_PASSWORD_ENV]` `pub const GATEWAY_PASSWORD_ENV: &str = "PGAAF_GATEWAY_PASSWORD"`.
- `[lib.rs:WORKER_PASSWORD_ENV]` `pub const WORKER_PASSWORD_ENV: &str = "PGAAF_WORKER_PASSWORD"`.
- `[lib.rs:OPERATOR_PASSWORD_ENV]` `pub const OPERATOR_PASSWORD_ENV: &str = "PGAAF_OPERATOR_PASSWORD"`.
- `[lib.rs:DEFAULT_PRIMARY_DSN]` `pub const DEFAULT_PRIMARY_DSN: &str` (default local PostgreSQL primary DSN on `127.0.0.1:55432/postgres`).
- `[lib.rs:DEFAULT_STANDBY_DSN]` `pub const DEFAULT_STANDBY_DSN: &str` (default local PostgreSQL standby DSN on `127.0.0.1:55433/postgres`).
- `[lib.rs:primary_dsn]` `pub fn primary_dsn() -> String`.
- `[lib.rs:standby_dsn]` `pub fn standby_dsn() -> String`.
- `[lib.rs:gateway_password]` `pub fn gateway_password() -> String`.
- `[lib.rs:worker_password]` `pub fn worker_password() -> String`.
- `[lib.rs:operator_password]` `pub fn operator_password() -> String`.

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` Unsafe Rust code is forbidden crate-wide.
- `[lib.rs:primary_dsn]` Always returns a `String`, falling back to `DEFAULT_PRIMARY_DSN` when `std::env::var(PRIMARY_DSN_ENV)` returns `Err` (unset or invalid Unicode).
- `[lib.rs:standby_dsn]` Always returns a `String`, falling back to `DEFAULT_STANDBY_DSN` when `std::env::var(STANDBY_DSN_ENV)` returns `Err` (unset or invalid Unicode).
- `[Cargo.toml:[dependencies]]` Declares no runtime dependencies; all external and workspace crate dependencies (`futures-util`, `pgaaf-core-axioms`, `pgaaf-decision-ledgerdesk`, `pgaaf-forma`, `pgaaf-foundation`, `pgaaf-strata`, `serde_json`, `sha2`, `tokio`, `tokio-postgres`, `uuid` with `v7` and `serde`) are scoped to `[Cargo.toml:[dev-dependencies]]`.

## Side Effects
- `[lib.rs:primary_dsn]` Reads the `PGAAF_PRIMARY_DSN` process environment variable via `std::env::var` (read-only; no mutations, I/O, network calls, or locks).
- `[lib.rs:standby_dsn]` Reads the `PGAAF_STANDBY_DSN` process environment variable via `std::env::var` (read-only; no mutations, I/O, network calls, or locks).
- `[lib.rs:gateway_password/worker_password/operator_password]` Reads `PGAAF_GATEWAY_PASSWORD`, `PGAAF_WORKER_PASSWORD`, and `PGAAF_OPERATOR_PASSWORD` via `std::env::var` (read-only) with local test fallbacks.

## Verification
- Run: `cargo test -p pgaaf-conformance`
