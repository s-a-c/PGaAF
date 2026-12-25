# Stage 5 — Initial Zoom Out & Inventive Catalyst Report

**Target:** `docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md` (Lines 1–275)

## Zoom Out (`egm-zoom-out`)

1. **[Major]** `axum` `/metrics` server and `opentelemetry-otlp` (`reqwest-rustls`) placed unconditionally in `crates/strata/src/telemetry.rs`, bloating `crates/bin/dba-ops`. Keep `TelemetrySink` atomic metrics + `render_prometheus()` in `crates/strata`, feature-gate `telemetry-otlp`, and host the `axum` `/metrics` listener in `crates/bin/gateway`.
2. **[Major]** `crates/strata/src/lib.rs` (lines 686–819) already implements `CausalReadRouter` with `50%`-capped `standby_wait_sem`, `WAIT FOR LSN ... NO_THROW`, `timeline_id` fencing, and `EpochAwareManager`. Evolve `CausalReadRouter` and compose `BoundedManager` around `EpochAwareManager` instead of creating a parallel `StrataCluster`, and correct §3/§6.
3. **[Major]** Single-database gateway (`desk`, `atelier`, `b3zl` are schemas in one DB): scope `C_global` and cross-pool eviction to the real pools (`primary_pool` + `standby_pool[0..N]`, plus optional per-app DB pools only if multi-DB DSNs are configured).
4. **[Major]** Conflation of `pgaaf_direct_operator` (read-only introspection) with `pgaaf_migration_owner` (partition DDL/detach) in §1, diagram, §4.4, §10.1; also clarify backward-compatible alias for `dba-ops idempotency ensure-partitions`.
5. **[Nit]** Place the `10s` `pg_notification_queue_usage()` poller inside existing `PolicyEpochCoordinator` (`crates/strata/src/lib.rs`) per `0319` §3.2.
6. **[Nit]** `sql/kernel/02_runtime_schema.sql` defines singular `runtime.ensure_idempotency_partition(p_day date)`; clarify active fencing on `'not in recovery'`.

## Inventive Catalyst (`egm-inventive-catalyst`)

1. **[Major]** Active standby ring quarantine: convert `tli_mismatch` / `not in recovery` responses into active slot quarantine inside `MultiStandbyRouter` with bounded background reprobe (`pg_is_in_recovery()` + `server_tli`) instead of wasting round-robin hits until manual pod reload.
2. **[Major]** Single-flight coalesced eviction coordinator (`tokio::sync::Notify`) instead of per-`create()` sweep storms across sibling pools under saturation.
3. **[Major]** Feature-gate `telemetry-otlp` / move `axum` `/metrics` to `gateway`, and configure `BatchSpanProcessor` with explicit `max_queue_size`, `export_timeout`, and fail-open drop-on-full accounting.
4. **[Nit]** Set default `lock_timeout` and `statement_timeout` session guards in `OperatorIntrospector` before `amcheck` / `pgstattuple` scans.
