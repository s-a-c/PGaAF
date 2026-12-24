# pgaaf-strata (`crates/strata/src`)

## Overview
PostgreSQL 19 runtime driver, pod-wide pooling, TLS/mTLS, causal read-routing, `LISTEN/NOTIFY` coordination, outbox dispatch, multi-version AEAD crypto-shredding, write-rate limiting, bounded-cardinality telemetry, and binary wire-codec layer (`pgaaf-strata`).

## Interface
- `lib.rs`:
  - Module declarations and re-exports: `crypto`, `deadpool_postgres`, `epoch`, `outbox`, `pool`, `quota`, `telemetry`, `tls`, `tokio_postgres`, `wire`.
  - Pool & statement helpers: `clean_recycling_method() -> RecyclingMethod`, `clean_manager_config() -> ManagerConfig`, `clean_pool_config(max_size) -> PoolConfig`, `format_wait_for_lsn(lsn: PgLsn, timeout_ms: u32) -> String`, `format_application_name(traceparent: &str) -> String`.
  - Schema & WAL token queries: `SchemaHashError`, `verify_schema_hash(client, schema_name, expected_sha256)`, `current_commit_token(client)`, `current_observed_token(client)`, `is_read_only_sql_error(err)`.
  - Causal read routing: `CausalReadRouter` (`new`, `with_config`, `with_config_and_max_waiters`, `coordinator`, `budget`, `telemetry_sink`, `standby_ring`, `active_primary_index`, `set_active_primary_index`, `active_primary_dsn`, `primary_pool`, `standby_pool`, `epoch_handle`, `primary_checked`, `primary`, `sample_primary_causal_token`, `execute_on_primary_with_retry`, `acquire_read_connection_checked`, `acquire_read_connection`).
- `pool.rs`:
  - Constants & errors: `ERR_GATEWAY_POOL_SATURATED_CODE`, `ERR_GATEWAY_POOL_SATURATED_DETAIL`, `ERR_STANDBY_TIMELINE_FENCED_CODE`, `format_standby_timeline_fenced`, `RouterError`, `BoundedPoolError`.
  - Budget & ring types: `PoolBudgetConfig` (`from_env`, `from_lookup`, `effective_primary_floor`, `per_node_cap`, `primary_pool_cap`, `standby_global_cap`, `standby_waiters_cap`, `acquire_timeout`, `idle_ttl`, `max_lifetime`, `sweeper_interval`, `reprobe_interval`), `parse_dsn_list`, `FallbackTokenBucket` (`new`, `new_at`, `try_consume`, `try_consume_at`, `available_tokens_at`), `BoundedClient`, `BoundedPoolCoordinator` (`new`, `budget`, `telemetry`, `global_available_permits`, `standby_available_permits`, `build_pool`, `get_checked`, `evict_one_lru_idle`, `sweep_expired_now`, `registered_pool_count`), `BoundedManager`, `StandbySlot`, `MultiStandbyRing` (`new`, `cutover_generation`, `is_empty`, `len`, `slots`, `next_healthy`, `quarantine_slot`, `quarantine_all`, `mark_healthy_if_generation`, `quarantined_count`).
- `epoch.rs`:
  - `SchemaTypeEpoch`, `SchemaTypeEpochHandle` (`new`, `snapshot`, `advance`, `hydrate_from_client`), `EpochAwareClient` (`clear_caches`, `local_epoch`, `Deref`/`DerefMut<Target = ClientWrapper>`), `EpochAwareManager`, `StrataPool`, `StrataObject`, `build_epoch_pool`, `RetrySafety` (`PreExecutionOnly | ReadOnlyOrIdempotent`), `TypeCacheCallError<E>`, `is_retryable_type_cache_error`, `execute_with_type_cache_retry`, `execute_with_type_cache_retry_on`.
- `outbox.rs`:
  - `DomainNotifyMessage`, `DEFAULT_NOTIFY_QUEUE_POLL_INTERVAL` (`10s`).
  - `PolicyEpochCoordinator` (`start`, `start_with_telemetry`, `start_with_candidates`, `schema_type_epoch`, `latest_epoch`, `subscribe_policy_evictions`, `subscribe_domain_events`, `subscribe_outbox_ready`).
  - `OutboxFifoWorker` (`run_once`, `sample_lag_metrics`, `record_lag_sample`, `record_dlq`), `DispatchedIntent` (with optional `enqueue_lag_secs`).
- `tls.rs`:
  - `is_loopback_dsn`, `dsn_param`, `dsn_requires_tls`, `check_dsn_tls`, `build_rustls_connector`, `connect_checked`, `build_pool`.
- `crypto.rs`:
  - Constants & errors: `PGAAF_TENANT_KEK_HEX_ENV`, `PGAAF_TENANT_KEK_RING_ENV`, `PGAAF_TENANT_KEK_ACTIVE_VERSION_ENV`, `ERR_KEK_RING_INVALID`, `CryptoError`.
  - Key & envelope types: `MasterKek` (`from_bytes`, `from_hex`, `from_env`, `version`), `KekProvider`, `KekRing` (`from_single`, `from_keys`, `parse_ring_str`, `from_env`, `from_env_values`, `active_version`, `versions`), `TenantDek` (`generate`, `kid`, `digest_sha256_hex`, `wrap`, `unwrap`), `EnvelopeAad`, `DecodedField` (`Plaintext | RedactedPii`).
  - Field codecs: `is_encrypted_envelope`, `encrypt_field`, `decrypt_field`, `wrap_pii_fields_in_payload`, `decode_payload_fields`, `unwrap_pii_fields_in_payload`.
- `quota.rs`:
  - `QuotaDimension` (`Instances | Entities | StorageBytes | WriteRate`), `QuotaLayer` (`Pg19 | Gateway`), `QuotaExceeded`, `TenantWriteRateLimiter` (`new`, `check_and_consume`, `check_and_consume_at`, `evict_tenant`).
- `telemetry.rs`:
  - Constants & labels: `PROMETHEUS_CONTENT_TYPE`, `MAX_ALLOWED_APP_DBS` (`16`), `POOL_WAIT_MS_BUCKETS`, `OUTBOX_LAG_SECONDS_BUCKETS`, `KEK_ROTATION_OUTCOMES`, `WaitForLsnOutcome`, `PoolRole`, `PoolWaitOutcome`, `OutboxState`.
  - `TelemetrySink` (`new`, `with_allowed_app_dbs`, `allowed_app_dbs`, `is_allowed_app_db`, `record_wait_for_lsn`, `record_pool_wait_ms`, `set_notify_queue_usage_ratio`, `record_outbox_lag`, `inc_otel_spans_dropped`, `otel_spans_dropped`, `record_quota_rejection`, `quota_rejections`, `record_kek_rotation`, `kek_rotations`, `render_prometheus`).
  - Feature-gated (`#[cfg(feature = "telemetry-otlp")] pub mod otlp`): `DEFAULT_OTLP_MAX_QUEUE_SIZE` (`2048`), `DEFAULT_OTLP_EXPORT_TIMEOUT` (`5s`), `DEFAULT_OTLP_MAX_EXPORT_BATCH_SIZE` (`512`), `DEFAULT_OTLP_SCHEDULE_DELAY` (`250ms`), `OtlpTraceConfig`, `ActiveSpan`, `OtlpTracer` (`noop`, `from_endpoint`, `from_env`, `new`, `with_exporter`, `is_enabled`, `start_span`, `flush`, `shutdown`).
- `wire.rs`:
  - `PgWire<T>` (`#[repr(transparent)]`) — `ToSql`/`FromSql` unwrapping PostgreSQL domains for `Sha256Digest` (32-byte `bytea`), `PgTstzRange` (25-byte half-open `[start, end)` `tstzrange` with `RANGE_LB_INC = 0x02`), and `CommandReceiptV1` (4-field composite `(uuid, int8, bool, jsonb)`).
  - `PgEnumWire<T: PgEnumLabel>` — `ToSql`/`FromSql` matching `(TYPE_SCHEMA, TYPE_NAME)` (including `pg_temp_*` aliases) on `Kind::Enum`.
  - `PgDomainWire<T: PgDomainValue>` — `ToSql`/`FromSql` unwrapping `Kind::Domain` and validating via `T::try_from_base`.

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]`, `[crypto.rs:#![forbid(unsafe_code)]]`, `[quota.rs:#![forbid(unsafe_code)]]`: Forbids `unsafe` Rust crate-wide.
- `[lib.rs:clean_manager_config]`: Pins all `deadpool-postgres` managers to `RecyclingMethod::Clean` (`RESET ALL`).
- `[tls.rs:is_loopback_dsn]`, `[tls.rs:check_dsn_tls]`: Requires every host and `hostaddr` in URI or keyword-value DSNs to be loopback when omitting `sslmode=verify-full`. Empty, malformed, remote, or mixed DSNs fail closed.
- `[tls.rs:build_rustls_connector]`: Requires both `sslcert`/`PGSSLCERT` and `sslkey`/`PGSSLKEY` for mTLS. Setting only one fails closed.
- `[lib.rs:format_wait_for_lsn]`, `[lib.rs:format_application_name]`: Accepts only validated `PgLsn` and emits `NO_THROW`. Caps `application_name` at 61 bytes (`"pgaaf:"` prefix) and strips non-graphic bytes, `'\''`, and `'\\'`.
- `[pool.rs:BoundedManager]`, `[pool.rs:BoundedPoolCoordinator]`: Enforces pod-wide `global_sem` and `standby_cap_sem` limits so primary retains its reserved floor, triggers cross-pool LRU idle eviction, and never holds the registry lock across `.await` or `Pool::retain`.
- `[pool.rs:MultiStandbyRing::quarantine_all]`, `[pool.rs:MultiStandbyRing::mark_healthy_if_generation]`: Advances cutover generation on primary failover so stale reprobes cannot release quarantined standbys.
- `[lib.rs:CausalReadRouter::with_config_and_max_waiters]`: Clamps positive `max_standby_waiters` to `(standby_cap / 2).max(1)` and defaults `None` or `0` to `budget.standby_waiters_cap()`.
- `[lib.rs:CausalReadRouter::execute_on_primary_with_retry]`: Fails over to another primary candidate on SQLSTATE `25006` (`read_only_sql_transaction`) only when multiple primary candidates exist.
- `[lib.rs:CausalReadRouter::spawn_quarantine_reprober]`: Fails closed and keeps standbys quarantined when primary timeline is unknown or mismatched.
- `[epoch.rs:EpochAwareManager]`: Clears per-connection type and statement caches lazily on recycle when `local_epoch < target.epoch`, gating standby advancement on WAL replay catching up to `ddl_lsn` or timeline change.
- `[epoch.rs:execute_with_type_cache_retry_on]`: Retries at most once after `clear_caches()` and `DEALLOCATE ALL`, restricting `PreExecutionOnly` retries to SQLSTATE `0A000` (`cached plan must not change result type`).
- `[outbox.rs:PolicyEpochCoordinator::start_with_candidates]`: Rejects empty candidate lists and non-loopback DSNs lacking `sslmode=verify-full`, and reconnects with `1s..30s` backoff on disconnect or primary demotion.
- `[crypto.rs:MasterKek]`, `[crypto.rs:KekRing]`, `[crypto.rs:TenantDek]`: Stores key material in `Zeroizing<[u8; 32]>` memory with redacted `Debug` output and HKDF-SHA256 tenant wrapping keys. `KekRing::from_env_values` fails closed on empty or malformed ring configuration.
- `[crypto.rs:decrypt_field]`: Verifies `EnvelopeAad` and GCM tag when a DEK is present, and returns `DecodedField::RedactedPii` when `dek` is `None`.
- `[quota.rs:TenantWriteRateLimiter::check_and_consume_at]`: Refills per-tenant token buckets deterministically and prunes stale entries when bucket count exceeds 4096.
- `[telemetry.rs:TelemetrySink]`: Restricts metric labels to closed enums or validated startup `app_db` allowlist entries (max `16`, ASCII `[a-z0-9_]`, `<= 32` bytes).
- `[telemetry.rs:otlp::FailOpenBatchSpanProcessor]`: Drops spans non-blockingly and increments `pgaaf_otel_spans_dropped_total` when the bounded queue is full or export times out.
- `[wire.rs:PgWire]`: Rejects non-25-byte or non-`0x02` `PgTstzRange` payloads, and rejects `NULL` fields, wrong field counts, or trailing bytes in `CommandReceiptV1`.

## Side Effects
- `[tls.rs:connect_checked]`, `[tls.rs:build_pool]`, `[epoch.rs:build_epoch_pool]`, `[lib.rs:CausalReadRouter]`: Opens TCP/TLS/mTLS connections to PostgreSQL primary and standby nodes, reads `PGSSLROOTCERT`/`PGSSLCERT`/`PGSSLKEY` and PEM files, and spawns Tokio tasks for connection drivers, LRU eviction, TTL sweeping, and standby quarantine reprobing.
- `[outbox.rs:PolicyEpochCoordinator]`, `[outbox.rs:OutboxFifoWorker]`: Opens listener connections, spawns reconnect loops, runs `LISTEN`, `SET SESSION idle_in_transaction_session_timeout = '5s'`, `pg_notification_queue_usage()` polling, `runtime.outbox_claim`, `runtime.outbox_claimed_ages`, `runtime.outbox_ack`, and `runtime.outbox_lag_snapshot`. Logs queue usage warnings to stderr at ratios `>= 0.25` and `>= 0.50`.
- `[crypto.rs:MasterKek::from_env]`, `[crypto.rs:KekRing::from_env]`, `[pool.rs:PoolBudgetConfig::from_env]`, `[telemetry.rs:otlp::OtlpTracer::from_env]`: Reads environment variables (`PGAAF_TENANT_KEK_*`, `PGAAF_POOL_*`, `PGAAF_WAIT_FOR_LSN_TIMEOUT_MS`, `PGAAF_FALLBACK_*`, `OTEL_EXPORTER_OTLP_*`).
- `[telemetry.rs:otlp::OtlpTracer::new]`: Spawns a background Tokio batch span processor and exports OTLP/HTTP JSON spans over `reqwest-rustls`.

## Verification
- Run: `cargo test -p pgaaf-strata`
