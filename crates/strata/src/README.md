# pgaaf-strata (`crates/strata/src`)

## Overview
PostgreSQL 19 data-access, pooling, TLS/mTLS, causal read-routing, `LISTEN/NOTIFY` coordination, outbox dispatch, and binary wire-codec layer (`pgaaf-strata`). Encapsulates all `tokio-postgres`, `deadpool-postgres`, and `rustls` driver plumbing behind clean pool-recycling, epoch-aware type/statement cache invalidation, timeline-fenced standby `WAIT FOR LSN` routing, and domain/enum/composite `ToSql`/`FromSql` wrappers.

## Interface
- `lib.rs`:
  - Re-exports: `deadpool_postgres`, `tokio_postgres`, `wire::{PgDomainWire, PgEnumWire, PgWire}`.
  - Pool & statement helpers: `clean_recycling_method() -> RecyclingMethod`, `clean_manager_config() -> ManagerConfig`, `clean_pool_config(max_size) -> PoolConfig`, `format_wait_for_lsn(lsn: PgLsn, timeout_ms: u32) -> String`, `format_application_name(traceparent: &str) -> String`.
  - TLS & connection builders: `dsn_requires_tls(dsn)`, `check_dsn_tls(dsn)`, `build_rustls_connector(dsn)`, `connect_checked(dsn)`, `build_pool(dsn, max_size)`.
  - Schema & WAL token queries: `SchemaHashError`, `verify_schema_hash(client, schema_name, expected_sha256)`, `current_commit_token(client)`, `current_observed_token(client)`.
  - Epoch-aware pooling & type-cache retry: `SchemaTypeEpoch`, `SchemaTypeEpochHandle` (`new`, `snapshot`, `advance`, `hydrate_from_client`), `EpochAwareClient` (`clear_caches`, `local_epoch`, `Deref`/`DerefMut<Target = ClientWrapper>`), `EpochAwareManager`, `StrataPool`, `StrataObject`, `build_epoch_pool(dsn, max_size, epoch_handle, is_standby)`, `RetrySafety` (`PreExecutionOnly | ReadOnlyOrIdempotent`), `TypeCacheCallError<E>`, `is_retryable_type_cache_error`, `execute_with_type_cache_retry`, `execute_with_type_cache_retry_on`.
  - Causal read routing: `CausalReadRouter` (`new`, `primary_pool`, `standby_pool`, `epoch_handle`, `primary`, `acquire_read_connection`).
  - `LISTEN/NOTIFY` coordination: `DomainNotifyMessage`, `PolicyEpochCoordinator` (`start`, `schema_type_epoch`, `latest_epoch`, `subscribe_policy_evictions`, `subscribe_domain_events`, `subscribe_outbox_ready`).
  - Outbox worker: `OutboxFifoWorker::run_once(worker_client, batch_size, lease_ms)`, `DispatchedIntent`.
- `wire.rs`:
  - `PgWire<T>` (`#[repr(transparent)]`) — `ToSql`/`FromSql` implementations unwrapping PostgreSQL domains for `Sha256Digest` (32-byte `bytea`), `PgTstzRange` (25-byte canonical half-open `[start, end)` `tstzrange` with `RANGE_LB_INC = 0x02`), and `CommandReceiptV1` (4-field composite `(uuid, int8, bool, jsonb)`).
  - `PgEnumWire<T: PgEnumLabel>` — `ToSql`/`FromSql` matching `(TYPE_SCHEMA, TYPE_NAME)` (including `pg_temp_*` aliases) on `Kind::Enum`.
  - `PgDomainWire<T: PgDomainValue>` — `ToSql`/`FromSql` unwrapping `Kind::Domain` and validating via `T::try_from_base`.

## Invariants
- `#![forbid(unsafe_code)]` forbids `unsafe` Rust crate-wide.
- All pools use `RecyclingMethod::Clean` (`RESET ALL`) via `clean_manager_config()`.
- `check_dsn_tls` fails closed on any non-loopback PostgreSQL DSN lacking `sslmode=verify-full`; `NoTls` is permitted only on loopback (`127.0.0.1`, `localhost`, `[::1]`) harnesses.
- `build_rustls_connector` requires both `sslcert`/`PGSSLCERT` and `sslkey`/`PGSSLKEY` when configuring mTLS; setting only one fails closed.
- `format_wait_for_lsn` accepts only a validated `PgLsn` and always emits `NO_THROW`; `format_application_name` prefixes `"pgaaf:"`, caps output at 61 bytes (`NAMEDATALEN - 3`), and strips non-graphic bytes, `'\''`, and `'\\'`.
- `CausalReadRouter` bounds concurrent standby `WAIT FOR LSN` waiters with a semaphore capped at `max(min(max_standby_waiters, max(pool_size / 2, 1)), 1)` (floor of 1 permit even when `max_standby_waiters == 0`), fences timeline mismatches back to primary, and falls back to primary on breaker saturation, standby error, or wait timeout.
- `EpochAwareManager` lazily clears per-connection type and statement caches on recycle when `local_epoch < target.epoch`, gating standby advancement on WAL replay catching up to `ddl_lsn` (or timeline change).
- `execute_with_type_cache_retry*` performs at most one retry after `clear_caches()` and `DEALLOCATE ALL`, restricting `PreExecutionOnly` retries strictly to `SQLSTATE 0A000` (`cached plan must not change result type`).
- `PgWire<PgTstzRange>` rejects non-25-byte or non-`0x02` range payloads; `PgWire<CommandReceiptV1>` rejects `NULL` fields, wrong field counts, or trailing bytes.

## Side Effects
- Opens TCP/TLS/mTLS connections to PostgreSQL primary, standby, and listener endpoints; spawns background Tokio tasks for connection drivers and `PolicyEpochCoordinator` reconnect loops (`1s..30s` exponential backoff).
- Reads `PGSSLROOTCERT`, `PGSSLCERT`, `PGSSLKEY` environment variables and PEM files from disk when configuring `rustls`.
- Issues PostgreSQL `LISTEN`, `SET SESSION idle_in_transaction_session_timeout = '5s'`, `WAIT FOR LSN`, `DEALLOCATE ALL`, and `runtime.outbox_claim` / `runtime.outbox_ack` queries.

## Verification
- Run: `cargo test -p pgaaf-strata`
