# PGaAF Coding Standards (Review-Time Judgement Calls)

CI and `crates/conformance` enforce mechanical invariants (`A1`–`A8`, `#![forbid(unsafe_code)]`, `cargo-deny`, `clippy -D warnings`, Forma drift). Reviewers check the judgement-call rules below on every diff.

## 1. Async & Stream Correctness

- **`watch::Sender::send_replace` over `send`:** Whenever a `tokio::sync::watch` channel drops its initial receiver, use `send_replace` and short-circuit terminal states before awaiting so late subscribers never hang.
- **Immediate `policy_epoch` eviction on long-lived streams:** Domain `EventNotification` payloads are tenant/instance-scoped and carry no per-principal `policy_epoch`. Long-lived SSE and WebSocket handlers must subscribe to `subscribe_policy_evictions()` (backed by `LISTEN pgaaf_policy_epoch`). Emit a revocation frame and close the stream immediately when `evict_principal_id == auth.principal_id && evict_epoch > auth.policy_epoch`. Never ignore higher epochs or flush buffered deltas, and return `409 Policy Epoch Stale` on stale-epoch requests.
- **Per-subscriber contract filtering on multiplexed streams:** Never return an unfiltered shared `broadcast::Receiver` from `subscribe_events` (including `"all"`). Scope each subscriber to `(tenant_id, app_instance_id)` and the caller's `FORCE RLS`-visible contract set, and terminate the forwarder on receiver drop or policy-epoch eviction.
- **Concurrent multiplexed proxies:** Any `stdio` or stream JSON-RPC proxy (such as `pgaaf mcp serve --stdio`) must dispatch requests concurrently so cancellation or status calls never stall behind long-running awaits.
- **Bounded remote probes with clean abort/discard:** Wrap every failover, quarantine-reprobe, and `LISTEN` telemetry query or connect in `tokio::time::timeout`. Discard timed-out pooled connections with `deadpool::managed::Object::take` instead of returning them. Call `driver.abort()` on exited or timed-out `tokio_postgres` driver tasks.
- **Generation-stamped failover quarantine on every primary switch:** Quarantine all standbys and advance a monotonic `cutover_generation` on every primary selection or switch (runtime cutover and startup failover). Release a quarantined standby only when its reprobe matches both the current generation and the active primary timeline.

## 2. CLI & Transport Hygiene

- **HTTPS-capable pure-Rust TLS:** Any CLI or gateway HTTP client (`reqwest`) that contacts external IdPs or remote gateways must enable `rustls-tls-native-roots` (never `default-features = false` with `json` only, and never `openssl-sys`).
- **Fail closed on malformed local config:** Never swallow parse errors on user config files (`config.json`) with `.unwrap_or_default()`. Exit `65` so subsequent writes cannot wipe existing profiles.
- **Type-aware CLI coercion:** Coerce `--arg` and dynamic flags using the declared SQL parameter type in `DiscoveryEnvelope`. Keep `text`, domain, and UUID parameters as JSON strings so numeric titles stay strings.
- **Preserve login client metadata for refresh:** Store non-secret `client_id` and `token_endpoint` alongside refreshable credentials so automatic refresh uses the exact client and endpoint used at login.
- **PRG standby read-your-writes:** Any HTTP `303` Post-Redirect-Get handler whose follow-up `GET` reads from a streaming standby must propagate `x-pg-commit-token` / `x-pg-after-token` so redirected reads never race replication lag.

## 3. PostgreSQL 19 Identifier & DDL Hygiene

- **63-byte identifier budget (`NAMEDATALEN - 1`):** Generated constraint and index names exceeding 63 bytes must append a deterministic SHA-256 hash suffix so long table names cannot collide.
- **`FOREIGN KEY ... PERIOD` actions:** PostgreSQL 19 supports only `NO ACTION` on `PERIOD` foreign keys. Validate and reject other actions in `FormaIR`.
- **Uniform SQL AST linting across clauses:** Enforce restrictions on nullable extension aliases uniformly across every SQL AST expression and join-predicate clause (`WHERE`, `HAVING`, `ORDER BY`, `LIKE`/`ILIKE`, subsequent `INNER`/`LEFT JOIN ON`), never only `WHERE`.
- **Role-scoped DDL/runtime privilege parity:** Before `SET LOCAL ROLE <non-superuser>`, verify every system function or catalog view called (e.g. `pg_control_checkpoint`) has an explicit `GRANT EXECUTE` for that role in `sql/kernel/01_roles_and_extensions.sql`.
- **Catalog-based constraint matching:** Match unnamed/rebound FKs and removed inline `CHECK` constraints via `pg_catalog.pg_constraint` + `pg_attribute` definitions or full non-table-level reconciliation. Never assume PostgreSQL auto-generated constraint names or single-column `c.conkey = ARRAY[a.attnum]`.
- **Paired forward/rollback DDL dependency symmetry:** Emit ordinary columns before `generated_virtual` columns and deferred `CHECK`s forward. Drop generated columns, dependent wildcard/`VerticalExtension` views, and calling queries before targets on rollback. Drop outgoing FKs from retained `__prev` shadow tables during forward cutover, and skip shadow-swapped targets in non-swapped rollback FK restore.
- **Atomic in-tx lock + verification:** Acquire `SHARE ROW EXCLUSIVE` (forward/dry-run) or `ACCESS EXCLUSIVE` (rollback) before snapshotting entity row counts and executing Gate 1/2 proofs inside the same migration transaction.
- **PII-free, per-state bounded `SECURITY DEFINER` telemetry:** `SECURITY DEFINER` queue and telemetry functions exposed to `pgaaf_gateway_role` or `pgaaf_outbox_worker` must omit tenant PII (`tenant_id`, `payload`, `event_id`). Partition `LIMIT` per state (`UNION ALL` per status) so retained dead-letter rows cannot starve pending-lag visibility.
- **Production-matching leaf ownership in optional seam setups:** Optional extension seam setup scripts (such as `pg_partman`) must transfer initial leaf partition ownership to `pgaaf_migration_owner`. Least-privilege maintenance then matches production ownership.
- **Exact role match for `NOINHERIT` roles:** Check `current_user = 'pgaaf_migration_owner'` (or `'USAGE'`), never `pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')`, because `pgaaf_direct_operator` is a `NOINHERIT` member and matches `'MEMBER'` before `SET LOCAL ROLE`.
- **Kernel upgrade migration and startup compatibility parity:** Pair every schema change to `sql/kernel/02_runtime_schema.sql` with an idempotent script in `sql/kernel/migrations/` and a fail-closed gateway startup check. Switch roles with `RESET ROLE; GRANT CREATE ON SCHEMA runtime TO pgaaf_kernel_exec; SET LOCAL ROLE pgaaf_kernel_exec;` around kernel-owned routines.
- **Serialized tenant lifecycle and complete PII scrubbing:** Acquire a shared transaction-scoped advisory lock (`pgaaf:tenant_lifecycle:<tenant_id>`) before reading `lifecycle_state` on write or key-provisioning paths. Include `runtime.outbox` alongside mutable heads and encrypted A3 fact ledgers in any PII scrub.
