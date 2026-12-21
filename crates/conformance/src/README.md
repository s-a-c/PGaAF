# Conformance Library (`crates/conformance/src`)

## Overview
Library target (`pgaaf-conformance`) supporting the PGaAF Axiom Conformance & Falsification Harness. Exports PostgreSQL primary/standby DSN and role-password environment helpers (`lib.rs`) alongside reusable live-cluster integration fixtures (`harness.rs`): ephemeral multi-app PostgreSQL database provisioning (`MultiAppEnv`), a local Ed25519 JWKS/JWT identity provider (`MockIdp`), and an async SSE frame reader (`spawn_sse_reader`).

## Interface
- `lib.rs`:
  - `pub mod harness` — Re-exports live-cluster harness fixtures.
  - Environment constants: `PRIMARY_DSN_ENV` (`"PGAAF_PRIMARY_DSN"`), `STANDBY_DSN_ENV` (`"PGAAF_STANDBY_DSN"`), `GATEWAY_PASSWORD_ENV` (`"PGAAF_GATEWAY_PASSWORD"`), `WORKER_PASSWORD_ENV` (`"PGAAF_WORKER_PASSWORD"`), `OPERATOR_PASSWORD_ENV` (`"PGAAF_OPERATOR_PASSWORD"`).
  - Default local DSNs: `DEFAULT_PRIMARY_DSN` (`postgres://postgres:pgaaf_test_pw@127.0.0.1:55432/postgres`), `DEFAULT_STANDBY_DSN` (`postgres://postgres:pgaaf_test_pw@127.0.0.1:55433/postgres`).
  - Lookup helpers: `primary_dsn() -> String`, `standby_dsn() -> String`, `gateway_password() -> String`, `worker_password() -> String`, `operator_password() -> String`.
- `harness.rs`:
  - Path & DSN utilities: `workspace_root() -> PathBuf`, `sql_dir() -> PathBuf`, `dsn_for_db(base_dsn, db) -> String`, `dsn_for_role(base_dsn, role, password, db) -> String`, `connect(dsn) -> Client`.
  - `MockIdp` (`issuer`, `jwks_url`) — `start()`, `start_with_seed(secret_bytes, kid)`, `mint_jwt(tenant, instance, principal, roles, policy_epoch) -> String`, `shutdown(self)`. Serves `GET /.well-known/jwks.json` on `127.0.0.1:0` and signs EdDSA (`Ed25519`) JWTs for audience `"pgaaf-gateway"`.
  - `MultiAppEnv` (`db_name`, `idp`, `gw`, `admin`) — `start(db_prefix, idp_seed, idp_kid)` and `teardown(self)`. Creates an ephemeral PostgreSQL database, applies `sql/kernel/01..05` (`01_roles_and_extensions.sql`, `02_runtime_schema.sql`, `03_ledgerdesk_reference.sql`, `04_atelier_app.sql`, `05_b3zl_app.sql`), seeds `runtime.schema_migrations` for `desk`, `atelier`, and `b3zl`, and boots `GatewayServer` on `127.0.0.1:0`.
  - `SseFrame` (`event`, `data`) & `spawn_sse_reader(resp: reqwest::Response) -> (UnboundedReceiver<SseFrame>, JoinHandle<()>)` — Streams and parses SSE frames in a background Tokio task.

## Invariants
- `#![forbid(unsafe_code)]` forbids `unsafe` Rust across both `lib.rs` and `harness.rs`.
- Environment lookup helpers (`primary_dsn`, `standby_dsn`, `gateway_password`, `worker_password`, `operator_password`) always fall back to local test defaults when their corresponding env vars are unset or non-UTF-8.
- `MultiAppEnv::start` serializes cluster-level `CREATE DATABASE` and kernel SQL application behind a static `tokio::sync::Mutex<()>` (`CLUSTER_DDL_LOCK`) so concurrent tests do not race on role/DDL creation.
- `MultiAppEnv::teardown` shuts down `GatewayServer` and `MockIdp`, terminates remaining backends on `db_name`, and drops the ephemeral database.
- `MockIdp` binds strictly to loopback (`127.0.0.1:0`) and mints 1-hour EdDSA JWTs with `aud = "pgaaf-gateway"`.

## Side Effects
- `lib.rs` helpers read `PGAAF_PRIMARY_DSN`, `PGAAF_STANDBY_DSN`, `PGAAF_GATEWAY_PASSWORD`, `PGAAF_WORKER_PASSWORD`, and `PGAAF_OPERATOR_PASSWORD` from the process environment.
- `harness.rs` reads `sql/kernel/01..05*.sql` from disk, opens `NoTls` PostgreSQL connections, creates and drops ephemeral databases, mutates cluster roles/schemas/migrations, binds loopback TCP listeners (`MockIdp`, `GatewayServer`), and spawns background Tokio tasks.

## Verification
- Run: `cargo test -p pgaaf-conformance --lib`
