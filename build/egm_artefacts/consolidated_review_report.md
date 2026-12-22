# Consolidated Goldfish Review Report — `0530`

**Target:** `docs/05-architecture/0530-wave7-production-ops-failover-and-telemetry-decisions.md` (`FeatureRange`: 1–206, `DetailedRange`: 207–275)

## Deduplicated Findings by Priority

### 🔴 Blockers (5 Consolidated)
- **B1 — Role Separation for `partition rollover|detach` vs `inspect` (`A2` / `DETACH PARTITION CONCURRENTLY`):** `pgaaf_direct_operator` is read-only introspection; `partition rollover|detach` requires `pgaaf_migration_owner` (`$MIGRATION_DSN`, non-transactional for `DETACH PARTITION CONCURRENTLY`), while `inspect` and `partition status` use `pgaaf_direct_operator` (`$OPERATOR_DSN`).
- **B2 — Singular SQL Function & Fact Ledger Partition Contract:** Fix `runtime.ensure_idempotency_partition(p_day date)` (singular), document `runtime.ensure_ledger_partition(...)` exact signature from `02_runtime_schema.sql:942-985`, specify `BEFORE UPDATE OR DELETE FOR EACH ROW` + `BEFORE TRUNCATE FOR EACH STATEMENT` (`ENABLE ALWAYS`, `tgenabled = 'A'`) + `PENDING DETACH` `FINALIZE` recovery, and fix yearly `desk.work_item_fact_2025` example.
- **B3 — `BoundedManager` / `CausalReadRouter` Reuse, Semaphore Scope, Eviction & Numeric Budgets:** Evolve existing `CausalReadRouter` + compose `BoundedManager` around `EpochAwareManager` (not a parallel `StrataCluster`), place the `10s` `pg_notification_queue_usage()` poller in `PolicyEpochCoordinator`, scope `C_global` to actual pools (`primary_pool` + `standby_pool[0..N]`), use `Weak<Pool>` + single-flight `tokio::sync::Notify` eviction (remove `"lock-free"`), and lock numeric budgets (`acquire_timeout = 500ms`, `WAIT FOR LSN TIMEOUT = 250ms`, `standby_wait_sem = 50%` of each standby pool, token-bucket capacity/refill).
- **B4 — 3-Node Chaos Primary Failover Cutover, Split-Brain Fencing & Active Ring Quarantine:** Lock `docker stop pg19-primary` before `pg_promote()` on `standby-1`, primary candidate cutover (`PGAAF_PRIMARY_DSNS` probe/reload), active `MultiStandbyRouter` quarantine + reprobe on `tli_mismatch`/`not in recovery`, `docker-compose.chaos.yml` ports/healthchecks, in-process `axum` OTLP mock collector, and 7-surface `503` assertion matrix.
- **B5 — Complete Workspace Wiring, `TelemetrySink` Feature/Crate Boundary & Exact Metric Definitions:** Keep `axum` `/metrics` (`127.0.0.1:<port>`) in `crates/bin/gateway` and feature-gate `telemetry-otlp` (`BatchSpanProcessor` fail-open drop-on-full) so `dba-ops` stays free of `axum`/`reqwest`; add explicit `Create`/`Modify` file list (`Cargo.toml`, `strata`, `gateway`, `dba-ops` `[[bin]] name = "dba-ops"`, `local-ci.sh`, `ci.yml`); list all 4 `0319` §5.1 metrics, closed label enums (`pool_role`, etc.), and histogram buckets.

### 🟡 Majors (4 Consolidated)
- **M1 — `dba-ops inspect` Hardening & Schemas:** Enforce `current_user = 'pgaaf_direct_operator' AND session_user = 'pgaaf_direct_operator'` + pre-connect mTLS DSN + `pg_stat_ssl`, default `lock_timeout = '5s'` / `statement_timeout = '30s'`, SQLSTATE `55000` handling, JSON schemas, defaults, and exit codes.
- **M2 — Self-Containment & Inline Cross-Links:** Link `0319`, `0324`, `0502`, `0514`, `0528`, and `GLOSSARY.md`; define `A3` Fact Ledger, Gate 5, and `pgaaf_migration_owner` concisely inline.
- **M3 — Style & Runbook Calibration:** Replace `"prove"` → `"verify"`, `"never block writers"` → `"do not block concurrent DML writers"`, fix runbook histogram check (`pgaaf_pool_wait_ms_count` stops increasing across two consecutive scrape intervals).
- **M4 — Heading Symmetry & Legacy Alias:** Keep `## Detailed Implementation Plan` (or `## 10. Detailed Implementation Plan` — note `/egm-review` matches `## Detailed Implementation Plan` literally, so check TOC anchor!), add `10.1`–`10.5` to TOC, and document `idempotency ensure-partitions` backward-compatible delegation.

### 🟢 Nits (3 Consolidated)
- **N1:** Standardize decision ID casing (`q1`–`q6` vs `Q1`–`Q6`).
- **N2:** Standardize `"expired"` vs `"cold"` partitions; drop subjective fillers (`lean`, `real`, `cleanly`, `exact`).
- **N3:** Calibrate `"best on every axis"` where ties exist (`scores good on every axis`).

## Traceability Matrix

| Consolidated ID | Source Reviewers |
| --- | --- |
| B1 | `egm-design` #1, `egm-zoom-out` #4, `egm-implementation-readiness` #3, `egm-codebase-details` #2 |
| B2 | `egm-codebase-details` #1/#5, `egm-implementation-readiness` #3, `egm-design` #4, `egm-zoom-out` #6 |
| B3 | `egm-design` #3, `egm-zoom-out` #2/#3/#5, `egm-inventive-catalyst` #2, `egm-implementation-readiness` #1, `egm-comprehension` #3/#4, `egm-style` #1 |
| B4 | `egm-design` #2/#7, `egm-inventive-catalyst` #1, `egm-implementation-readiness` #6 |
| B5 | `egm-zoom-out` #1, `egm-design` #6, `egm-inventive-catalyst` #3, `egm-implementation-readiness` #2/#4, `egm-codebase-details` #3/#4/#6 |
| M1 | `egm-design` #5, `egm-inventive-catalyst` #4, `egm-implementation-readiness` #5 |
| M2 | `egm-comprehension` #1/#2 |
| M3 | `egm-style` #2/#3/#4, `egm-codebase-details` #7 |
| M4 | `egm-structural` #1/#2, `egm-comprehension` #5, `egm-implementation-readiness` #7/#8 |
| N1–N3 | `egm-structural` #3, `egm-style` #5/#6/#7/#8/#9 |
