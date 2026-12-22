# Stage 9 — Implementation Readiness & Codebase Details Report (`DetailedRange` Lines 207–275)

**Target:** `docs/05-architecture/0530-wave7-production-ops-failover-and-telemetry-decisions.md`

## Implementation Readiness (`egm-implementation-readiness`)

1. **[Blocker]** Specify concrete `BoundedManager` / `MultiStandbyRouter` / circuit-breaker numeric parameters (`acquire_timeout`, `WAIT FOR LSN TIMEOUT`, `standby_wait_sem` scope, token-bucket capacity/refill, single-flight eviction, `ClusterConfig` fields, `PGAAF_STANDBY_DSNS` delimiter + fallback, and queue-poller threshold behavior).
2. **[Blocker]** List all workspace wiring files (`Cargo.toml`, `crates/strata/Cargo.toml`, `crates/strata/src/lib.rs`, `crates/bin/gateway/Cargo.toml` + `src/main.rs`, `crates/bin/dba-ops/Cargo.toml` + `src/main.rs`, `scripts/local-ci.sh`, `.github/workflows/ci.yml`) with `Create`/`Modify` tags and cross-surface `503 Retry-After: 1` error mappings.
3. **[Blocker]** Fix `PartitionRollover` SQL contract: exact `runtime.ensure_ledger_partition(...)` signature, Fact Ledger discovery query (`pg_partitioned_table`), exact `pg_trigger` predicate (`tgenabled = 'A'`), and `pgaaf_migration_owner` role separation.
4. **[Blocker]** List all four `0319` §5.1 Prometheus metric names, types, closed label enums, and exact histogram buckets in Section 10, plus `TelemetryConfig` env vars (`PGAAF_METRICS_BIND`, `OTEL_EXPORTER_OTLP_ENDPOINT`), `Content-Type`, and no-op behavior when unset.
5. **[Major]** Specify `dba-ops inspect` and `partition` JSON output schemas, CLI flag defaults, non-zero exit codes, and pre-connect DSN + `pg_stat_ssl` mTLS check mechanics.
6. **[Major]** Specify `docker-compose.chaos.yml` ports/containers/healthchecks, in-process Rust `axum` OTLP/HTTP JSON mock collector, and concrete 7-surface chaos assertions.
7. **[Nit]** Align `## Detailed Implementation Plan` heading numbering and state `idempotency ensure-partitions` backward-compatible delegation.

## Codebase Details Auditor (`egm-codebase-details`)

1. **[Blocker]** `sql/kernel/02_runtime_schema.sql:840-854` defines **singular** `runtime.ensure_idempotency_partition(p_day date)`, NOT `runtime.ensure_idempotency_partitions(days_ahead)`.
2. **[Blocker]** `pgaaf_migration_owner` owns partition DDL and `partman.*` grants (`01_roles_and_extensions.sql`, `04_pg_partman_a3_seam.sql`, `dba-ops/src/main.rs:1068-1071`); `$OPERATOR_DSN` (`pgaaf_direct_operator`) will fail with `42501` on `partition rollover|detach`. Separate `$MIGRATION_DSN`.
3. **[Major]** Mark each file target in §10.1 as `Create` or `Modify` and include all modified wiring files.
4. **[Major]** `crates/bin/dba-ops/Cargo.toml` builds binary `pgaaf-bin-dba-ops` (no `[[bin]] name = "dba-ops"` yet); add `[[bin]] name = "dba-ops"` or document `pgaaf-bin-dba-ops`.
5. **[Major]** `desk.work_item_fact` uses `partition_interval = "yearly"` (`work_item_fact_2025`, `2026`, `2027`) in `sql/kernel/03_ledgerdesk_reference.sql:134-154`, not monthly `work_item_fact_2026_09`.
6. **[Nit]** Keep `axum` out of `crates/strata` default deps; align `observe_pool_wait(pool_role, ...)` label name with `0319` §5.1; fix histogram `pgaaf_pool_wait_ms_count` runbook check.
