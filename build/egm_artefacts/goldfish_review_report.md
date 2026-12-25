# Goldfish Annotated Review Report

**Status:** resolved
**Target:** `docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md` (`full file`, lines 1–275)

## Prioritized Findings & AI Suggestions

### [Issue 1] [`egm-design` / `egm-zoom-out` / `egm-codebase-details` / `egm-implementation-readiness`] - Severity: Blocker
*   **Affected Scope:** [Lines 42–255](docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md#L42-L255) (`§1`, Diagram, `§4.4`, `§10.1`, `§10.4`)
*   **Discrepancy Description:** `0549` assigns `dba-ops partition rollover|detach` to `pgaaf_direct_operator` (`$OPERATOR_DSN`), contradicting `A2`, `01_roles_and_extensions.sql`, `04_pg_partman_a3_seam.sql`, and PostgreSQL 19 `DETACH PARTITION CONCURRENTLY` ownership/non-transactional semantics.
*   **Rationale:** `pgaaf_direct_operator` is read-only introspection (`0331 q7`); `pgaaf_migration_owner` owns partition DDL and `partman.*`, and `DETACH PARTITION CONCURRENTLY` cannot run in a transaction block or `SECURITY DEFINER` wrapper.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Valid codebase and PG 19 bug. Separating `$OPERATOR_DSN` (`pgaaf_direct_operator` for `inspect` and read-only `partition status`) from `$MIGRATION_DSN` (`pgaaf_migration_owner` for `partition rollover|detach`, non-transactional for `detach`) preserves `A2` and `0331 q7` cleanly.
*   ***Proposed Edit:***
    *   Location: `§1`, Mermaid diagram, `§4.4`, `§10.1`, `§10.2`, `§10.4`
    *   Change: Split role binding explicitly: `inspect` + `partition status` use `pgaaf_direct_operator` (`$OPERATOR_DSN`); `partition rollover|detach` use `pgaaf_migration_owner` (`$MIGRATION_DSN`, non-transactional for `detach`).

### [Issue 2] [`egm-codebase-details` / `egm-design` / `egm-implementation-readiness`] - Severity: Blocker
*   **Affected Scope:** [Lines 140–255](docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md#L140-L255) (`§4.4`, `§10.1`, `§10.4`)
*   **Discrepancy Description:** `§10.1` cites non-existent plural `runtime.ensure_idempotency_partitions(days_ahead)`, omits `runtime.ensure_ledger_partition` exact parameters and `0514` §5 `FOR EACH ROW` + `FOR EACH STATEMENT` trigger predicate, omits `PENDING DETACH` `FINALIZE` / no-`DEFAULT`-partition guards, and uses monthly `work_item_fact_2026_09` instead of yearly `work_item_fact_2025`.
*   **Rationale:** Verified directly in `sql/kernel/02_runtime_schema.sql:840,942` and `sql/kernel/03_ledgerdesk_reference.sql:134-154`.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Every detail verified against live SQL files in `<worktree>`.
*   ***Proposed Edit:***
    *   Location: `§4.4`, `§10.1`, `§10.2`, `§10.4`
    *   Change: Cite singular `runtime.ensure_idempotency_partition(p_day date)` loop, exact `runtime.ensure_ledger_partition(...)` signature, `tgenabled = 'A'` (`BEFORE UPDATE OR DELETE FOR EACH ROW` + `BEFORE TRUNCATE FOR EACH STATEMENT`), no-`DEFAULT` check + `--finalize` for `PENDING DETACH`, yearly `desk.work_item_fact_2025` example, and backward-compatible `idempotency ensure-partitions` alias.

### [Issue 3] [`egm-design` / `egm-zoom-out` / `egm-inventive-catalyst` / `egm-implementation-readiness` / `egm-style`] - Severity: Blocker
*   **Affected Scope:** [Lines 151–215](docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md#L151-L215) (`§3`, `§4.5`, `§6`, `§7`, `§10.1`)
*   **Discrepancy Description:** `crates/strata/src/lib.rs` already implements `CausalReadRouter` (with `50%` `standby_wait_sem`), `EpochAwareManager`, and `PolicyEpochCoordinator`. `§10.1` contradicts `§7` by calling eviction `"lock-free"`, omits `Weak<Pool>` + single-flight eviction, leaves `C_global` scope ambiguous for a single-DB gateway, and omits numeric budgets (`acquire_timeout`, `WAIT FOR LSN TIMEOUT`, token-bucket capacity/refill).
*   **Rationale:** Reusing `CausalReadRouter`, `EpochAwareManager`, and `PolicyEpochCoordinator` eliminates duplicate routers and prevents `Pool -> Manager -> Registry -> Pool` leaks and eviction storms.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Verified in `crates/strata/src/lib.rs:686-819`. Evolving the existing types is simpler and strictly deeper.
*   ***Proposed Edit:***
    *   Location: `§3`, `§4.5`, `§6`, `§7`, `§10.1`
    *   Change: Compose `BoundedManager` around `EpochAwareManager` and evolve `CausalReadRouter`; move `10s` `pg_notification_queue_usage()` poller into `PolicyEpochCoordinator`; scope `C_global = 32` across actual pools (`primary` floor `>= 8` + `standby[0..N]`); specify `Weak<Pool>` + single-flight `tokio::sync::Notify` eviction; lock `acquire_timeout = 500ms`, `WAIT FOR LSN TIMEOUT = 250ms`, `standby_wait_sem = 50%` of each standby pool, and token-bucket `capacity = 8, refill = 4/s` (all env-overridable for chaos tests).

### [Issue 4] [`egm-design` / `egm-inventive-catalyst` / `egm-implementation-readiness`] - Severity: Blocker
*   **Affected Scope:** [Lines 132–275](docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md#L132-L275) (`§4.3`, `§4.5`, `§10.1`, `§10.4`)
*   **Discrepancy Description:** 3-node chaos failover leaves split-brain fencing (`pg19-primary` stop before `pg_promote()`), primary endpoint cutover, active standby ring quarantine/reprobe, `docker-compose.chaos.yml` ports/healthchecks, in-process OTLP mock receiver, and 7-surface `503` assertion contract unspecified.
*   **Rationale:** Session 2 implementer would have to invent primary failover cutover and chaos harness topology.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Locking split-brain stop, ordered `PGAAF_PRIMARY_DSNS` read-write probe, active ring slot quarantine on `tli_mismatch`/`not in recovery`, Compose ports (`55442`/`55443`/`55444`), in-process `axum` OTLP test receiver, and the 7-surface assertion table makes Session 2 unambiguous.
*   ***Proposed Edit:***
    *   Location: `§4.3`, `§4.5`, `§10.1`, `§10.4`
    *   Change: Add primary stop-before-promote rule, `PGAAF_PRIMARY_DSNS` cutover + standby slot quarantine/reprobe, Compose chaos port/healthcheck spec, in-process `axum` OTLP receiver, and 7-surface `503 Retry-After: 1` assertion table.

### [Issue 5] [`egm-zoom-out` / `egm-design` / `egm-inventive-catalyst` / `egm-implementation-readiness` / `egm-codebase-details`] - Severity: Blocker
*   **Affected Scope:** [Lines 73–221](docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md#L73-L221) (`§4.1`, `§10.1`)
*   **Discrepancy Description:** Placing `axum` `/metrics` and unconditional `opentelemetry-otlp` (`reqwest-rustls`) inside `crates/strata` bloats `pgaaf-bin-dba-ops`; `§10.1` omits the full `Create`/`Modify` file list, `[[bin]] name = "dba-ops"`, exact `0319` §5.1 metric schemas/buckets, `PGAAF_METRICS_BIND` default (`127.0.0.1:9090` / disabled when unset), and `BatchSpanProcessor` fail-open drop-on-full bounds.
*   **Rationale:** `crates/strata/Cargo.toml` has zero `axum`/`reqwest` deps today, and `crates/bin/dba-ops` depends on `pgaaf-strata`.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Keeping atomic Prometheus metrics + `render_prometheus()` in `crates/strata`, feature-gating `telemetry-otlp` (`BatchSpanProcessor` `max_queue_size = 2048`, `export_timeout = 5s`, drop-on-full counter), and hosting the `axum` admin `/metrics` listener (`127.0.0.1`) in `crates/bin/gateway` preserves Option D (`ADR-059`) with zero `dba-ops` bloat.
*   ***Proposed Edit:***
    *   Location: `§4.1`, `§10.1`
    *   Change: Move `axum` `/metrics` listener to `crates/bin/gateway`, feature-gate `telemetry-otlp` in `crates/strata`, add complete `Create`/`Modify` wiring table (including `[[bin]] name = "dba-ops"`), and inline the exact 4-metric table (names, types, closed label enums including `pool_role`, and histogram buckets).

### [Issue 6] [`egm-design` / `egm-inventive-catalyst` / `egm-implementation-readiness`] - Severity: Major
*   **Affected Scope:** [Lines 122–238](docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md#L122-L238) (`§4.2`, `§10.1`–`§10.3`)
*   **Discrepancy Description:** `dba-ops inspect` pre-flight check (`current_user` only) is bypassable via `SET ROLE`, lacks default `lock_timeout`/`statement_timeout` guards, omits SQLSTATE `55000` (`pg_stat_statements` not preloaded) error handling, and omits JSON output schemas / exit codes / flag defaults.
*   **Rationale:** Hardening pre-flight to `current_user AND session_user` + `pg_stat_ssl` and defining JSON fields/defaults prevents `A2` bypass and Session 2 guesswork.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Straightforward, surgical addition to `§4.2` and `§10.1`–`§10.3`.
*   ***Proposed Edit:***
    *   Location: `§4.2`, `§10.1`, `§10.2`, `§10.3`
    *   Change: Require `current_user = 'pgaaf_direct_operator' AND session_user = 'pgaaf_direct_operator'`, default `lock_timeout = '5s'` and `statement_timeout = '30s'`, add `ERR_PG_STAT_STATEMENTS_UNLOADED` (`55000`), and list JSON fields, flag defaults, and exit codes (`0` ok, `1` error, `2` integrity corruption).

### [Issue 7] [`egm-comprehension` / `egm-style` / `egm-codebase-details`] - Severity: Major
*   **Affected Scope:** [Lines 1–275](docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md#L1-L275)
*   **Discrepancy Description:** Bare 4-digit doc IDs (`0319`, `0331`, `0514`, `0528`) lack markdown links; `A3` Fact Ledger, Gate 5, and `pgaaf_migration_owner` need brief inline definitions; `"prove"` → `"verify"`, `"never block writers"` → `"do not block concurrent DML writers"`, and runbook histogram check `pgaaf_pool_wait_ms{outcome="timeout"} returns to zero` is inaccurate for cumulative histograms.
*   **Rationale:** Fixes self-containment and technical accuracy in operator runbooks.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Improves both human readability and Strict STE100 runbook accuracy.
*   ***Proposed Edit:***
    *   Location: `§1`, `§2`, `§4`, `§7`, `§10.4`
    *   Change: Add relative links to `0319`, `0331`, `0502`, `0514`, `0528`, `GLOSSARY.md`; add concise `Terms` definitions; calibrate `"verify"`, `"concurrent DML writers"`, and `pgaaf_pool_wait_ms_count{outcome="timeout"}` across two consecutive scrape intervals.

### [Issue 8] [`egm-structural` / `egm-comprehension` / `egm-style`] - Severity: Major
*   **Affected Scope:** [Lines 30–35, 207](docs/05-architecture/0549-wave7-production-ops-failover-and-telemetry-decisions.md#L30-L35)
*   **Discrepancy Description:** TOC links `[10. Detailed Implementation Plan](#detailed-implementation-plan)` while line 207 is `## Detailed Implementation Plan` (omitting `10.`) and TOC omits `10.1`–`10.5`.
*   **Rationale:** `/egm-review` Step 3 scans for `## Detailed Implementation Plan` verbatim, so keeping the H2 text `## Detailed Implementation Plan` is intentional for tool compatibility, while updating the TOC label to `[Detailed Implementation Plan](#detailed-implementation-plan)` (and adding `10.1`–`10.5`) removes the numbering mismatch cleanly!
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Keeps `/egm-review` semantic split detection working while fixing TOC/heading symmetry.
*   ***Proposed Edit:***
    *   Location: TOC lines 30–34 and `§11. Navigation`
    *   Change: Add `10.1`–`10.5` under TOC `[10. Detailed Implementation Plan]` and align heading to `## 10. Detailed Implementation Plan` (with `#10-detailed-implementation-plan`), OR drop numeric prefix on TOC entry — prefer `## 10. Detailed Implementation Plan` so `1`–`11` sequence is unbroken.

### [Issue 9] [`egm-structural` / `egm-style`] - Severity: Nit
*   **Affected Scope:** Throughout `0549`
*   **Discrepancy Description:** Decision ID casing (`q1`–`q6` vs `Q1`–`Q5`), `"cold"` vs `"expired"` partitions, `"best on every axis"` where ties exist, and filler modifiers (`lean`, `real`, `cleanly`, `exact`).
*   **Rationale:** Minor consistency polish.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Worth applying alongside the Blockers/Majors in one clean pass.
*   ***Proposed Edit:***
    *   Location: Throughout `0549`
    *   Change: Standardize `q1`–`q6` (or `Q1`–`Q6`), standardize `"expired"` partitions, calibrate `"scores good on every axis"`, and trim filler modifiers.
