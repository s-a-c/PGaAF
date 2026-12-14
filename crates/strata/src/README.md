# pgaaf-strata (`crates/strata/src`)

## Overview
PostgreSQL connection-pool configuration helpers and safe SQL/session-identifier formatting utilities (`WAIT FOR LSN` and `application_name`) for the `pgaaf-strata` crate (`crates/strata/Cargo.toml`).

## Interface
- `[lib.rs:clean_recycling_method]` — `pub fn clean_recycling_method() -> deadpool_postgres::RecyclingMethod` (`[Cargo.toml:deadpool-postgres]`)
- `[lib.rs:clean_manager_config]` — `pub fn clean_manager_config() -> deadpool_postgres::ManagerConfig` (`[Cargo.toml:deadpool-postgres]`)
- `[lib.rs:clean_pool_config]` — `pub fn clean_pool_config(max_size: usize) -> deadpool_postgres::PoolConfig` (`[Cargo.toml:deadpool-postgres]`)
- `[lib.rs:format_wait_for_lsn]` — `pub fn format_wait_for_lsn(lsn: pgaaf_core_axioms::PgLsn, timeout_ms: u32) -> String` (`[Cargo.toml:pgaaf-core-axioms]`)
- `[lib.rs:format_application_name]` — `pub fn format_application_name(traceparent: &str) -> String`

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` — Forbids all `unsafe` Rust code at compile time across the crate.
- `[lib.rs:clean_recycling_method]` — Always returns `deadpool_postgres::RecyclingMethod::Clean` to reset session state (`RESET ALL`).
- `[lib.rs:clean_manager_config]` — Always returns `deadpool_postgres::ManagerConfig` pinned to `clean_recycling_method()`.
- `[lib.rs:clean_pool_config]` — Returns `deadpool_postgres::PoolConfig::new(max_size)` (sizing only; pair with `clean_manager_config()`).
- `[lib.rs:format_wait_for_lsn]` — Accepts only a validated `pgaaf_core_axioms::PgLsn` (formatted via `lsn.as_pg_literal()`) and always includes `NO_THROW` in the `WAIT FOR LSN` statement.
- `[lib.rs:format_application_name]` — Prefixes output with `"pgaaf:"`, caps total byte length at 61 (`NAMEDATALEN - 3`), and retains only ASCII graphic bytes excluding `'\''` and `'\\'`.

## Side Effects
- None

## Verification
- Run: `cargo test -p pgaaf-strata`
