---
description: Locked Milestone M9 Wave 7 decisions for production ops, multi-standby failover chaos testing, dba-ops PG 19 introspection, partition rollover, and pure-Rust telemetry export.
provenance: mixed
related: [docs/0319, docs/0324, docs/0501, docs/0502, docs/0514, docs/0528, docs/0529, docs/0598]
status: ratified
tags: [architecture, m9, wave7, failover, chaos, dba-ops, telemetry, opentelemetry, prometheus, partitioning]
timestamp: 2026-12-21
title: Wave 7 Production Ops, Failover, and Telemetry Hardening Decisions (M9)
type: architecture
---

# Wave 7 Production Ops, Failover, and Telemetry Hardening Decisions (M9)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Pure-Rust OTel Trace and Prometheus Metrics Export (q1, ADR-059)](#41-pure-rust-otel-trace-and-prometheus-metrics-export-q1-adr-059)
  - [4.2. Direct Operator PG 19 Introspection CLI Surface (q2, ADR-060)](#42-direct-operator-pg-19-introspection-cli-surface-q2-adr-060)
  - [4.3. Multi-Standby Failover and 503 Chaos Harness Topology (q3, ADR-061)](#43-multi-standby-failover-and-503-chaos-harness-topology-q3-adr-061)
  - [4.4. Core Partition Rollover Seam and Gate 5 pg_partman Boundary (q4, ADR-062)](#44-core-partition-rollover-seam-and-gate-5-pg_partman-boundary-q4-adr-062)
  - [4.5. BoundedManager Global Semaphore, Multi-Standby Ring, and 503 Circuit Breaker (q5, ADR-063)](#45-boundedmanager-global-semaphore-multi-standby-ring-and-503-circuit-breaker-q5-adr-063)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Detailed Implementation Plan](#10-detailed-implementation-plan)
  - [10.1. Workspace Wiring and Module Seams](#101-workspace-wiring-and-module-seams)
  - [10.2. BoundedManager, Failover Ring, and Telemetry Contracts](#102-boundedmanager-failover-ring-and-telemetry-contracts)
  - [10.3. Operator CLI Help Strings, JSON Schemas, and Error Messages (Strict STE100)](#103-operator-cli-help-strings-json-schemas-and-error-messages-strict-ste100)
    - [10.3.1. Help Strings](#1031-help-strings)
    - [10.3.2. JSON Output Fields and Exit Codes](#1032-json-output-fields-and-exit-codes)
    - [10.3.3. Error Messages](#1033-error-messages)
  - [10.4. Operator Runbook Procedures (Strict STE100)](#104-operator-runbook-procedures-strict-ste100)
    - [10.4.1. Failover and Pool Saturation Recovery](#1041-failover-and-pool-saturation-recovery)
    - [10.4.2. Core Partition Rollover and Expired Archival](#1042-core-partition-rollover-and-expired-archival)
    - [10.4.3. Core PG 19 Introspection Triage](#1043-core-pg-19-introspection-triage)
  - [10.5. Chaos Harness Topology and Verification Commands](#105-chaos-harness-topology-and-verification-commands)
- [11. Navigation](#11-navigation)

</details>

---

## 1. Summary

This specification locks all six architecture decisions (`q1` through `q6`) for Milestone `M9` (Linear Wayfinder Map `S-1028`, Project `P-S-15`). An interactive architecture diagram accompanies this document at [0530-wave7-production-ops-failover-and-telemetry-decisions-visual.html](0530-wave7-production-ops-failover-and-telemetry-decisions-visual.html). `crates/strata` composes `BoundedManager` around existing `EpochAwareManager` and evolves `CausalReadRouter` with a pod-wide global semaphore, single-flight cross-pool LRU idle eviction, and a `Pool::retain` sweeper. It adds a multi-standby pool ring with active timeline quarantine, a `PolicyEpochCoordinator` queue-usage poller, and a token-bucket primary fallback circuit breaker returning HTTP `503` with `Retry-After: 1`. `crates/strata` also provides a pure-Rust `TelemetrySink` recording bounded-cardinality Prometheus `0.0.4` metrics, while `crates/bin/gateway` serves the admin `/metrics` listener and enables feature-gated `opentelemetry-otlp` over `reqwest-rustls`. `crates/bin/dba-ops` adds `dba-ops inspect <statements|bloat|integrity>` under `pgaaf_direct_operator` ([0324](../03-research/0324-pg19-extensions-grill-decisions.md) `q7`) and `dba-ops partition <rollover|detach|status>` under `pgaaf_migration_owner` for mutating DDL, with zero Core dependency on optional `pg_partman` (`P-S-16`, `S-1029`). A dedicated 3-node Compose overlay (`docker-compose.chaos.yml`) and `--lane chaos` CI job verify live `pg_promote()` timeline fencing and `503` shedding across `desk`, `atelier`, and `b3zl` on all 7 headless surfaces.

```mermaid
---
title: Wave 7 (M9) Production Ops, Multi-Standby Failover, and Telemetry Seams
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart LR
    SURF["7 Headless Surfaces (desk, atelier, b3zl)"]
    GW["Gateway + OutboxFifoWorker + Admin /metrics + OTLP (feature)"]
    BM["Strata BoundedManager + CausalReadRouter + PolicyEpochCoordinator"]
    TS["Strata TelemetrySink (Atomic Prometheus 0.0.4 Registry)"]
    PG["3-Node PG 19 Chaos Cluster (primary + standby-1 + standby-2)"]
    DBA_RO["dba-ops over mTLS (pgaaf_direct_operator): inspect + partition status"]
    DBA_RW["dba-ops over mTLS (pgaaf_migration_owner): partition rollover + detach"]
    SEAM["Gate 5 Optional Seam: seam_partman (P-S-16 / S-1029)"]

    SURF --> GW
    GW --> BM
    GW --> TS
    BM --> TS
    BM --> PG
    DBA_RO --> PG
    DBA_RW --> PG
    DBA_RW -. "--partman-adapter (fail-closed)" .-> SEAM
```

Diagram summary: Seven headless surfaces route through `Gateway`, `BoundedManager`, and `CausalReadRouter` into the 3-node PostgreSQL 19 cluster while `TelemetrySink` exports Prometheus metrics and OTLP spans. `dba-ops` uses `pgaaf_direct_operator` for read-only introspection and `pgaaf_migration_owner` for partition DDL, keeping `seam_partman` behind an opt-in Gate 5 adapter.

## 2. Terms

Full platform vocabulary lives in [GLOSSARY.md](../../GLOSSARY.md). Terms locked or clarified in `M9`:

- **A3 Fact Ledger:** An append-only, range-partitioned audit table guarded by `ENABLE ALWAYS` leaf triggers (`P0007`) under Axiom `A3` ([0502](0502-axiom-core-rejection-gate-and-workspace-dag.md)). Avoid: `mutable audit table`.
- **BoundedManager:** The pod-wide physical-connection pool manager in `Strata` wrapping `EpochAwareManager` with a global `tokio::sync::Semaphore`, single-flight cross-pool LRU idle eviction, and `Pool::retain` sweeping. Avoid: `unbounded pool`, `per-request connection`.
- **Direct Operator Introspection:** Least-privilege PostgreSQL 19 telemetry and integrity inspection executed solely by `pgaaf_direct_operator` through `dba-ops` over mTLS, keeping gateway and worker roles at zero introspection access. Avoid: `gateway telemetry query`, `superuser diagnostic`.
- **Gate 5 Optional Seam:** An isolated extension schema (`seam_*`) verified under the Rejection Gate ([0502](0502-axiom-core-rejection-gate-and-workspace-dag.md)) so `DROP ... CASCADE` leaves Core intact. Avoid: `core contrib extension`.
- **Partition Rollover Seam:** The Core `dba-ops` orchestration interface that creates future idempotency and `A3` Fact Ledger partitions with `ENABLE ALWAYS` leaf triggers. It also detaches expired partitions via `DETACH PARTITION CONCURRENTLY`, with zero Core dependency on optional `pg_partman`. Avoid: `pg_partman hard dependency`, `manual DROP TABLE rotation`.
- **pgaaf_migration_owner:** The dedicated `NOLOGIN` schema and table owner role that executes DDL and partition rollover or detachment under `A2` separation. Avoid: `pgaaf_direct_operator DDL`.
- **TelemetrySink:** The pure-Rust observability seam in `Strata` recording bounded-cardinality Prometheus metrics, paired with `Gateway` admin `/metrics` serving and feature-gated `opentelemetry-otlp` export over `reqwest-rustls`. Avoid: `telemetry sidecar`, `unbounded metric registry`.

## 3. Why

Waves 1 through 6 and Milestone `M8.1` shipped the 19-crate workspace, all eight surfaces, and three live applications (`desk`, `atelier`, and `b3zl`). Four production-hardening seams stayed open on `S-1028`. They cover multi-standby failover and `503` pool-saturation chaos testing (`A6`), plus least-privilege `dba-ops` introspection ([0324](../03-research/0324-pg19-extensions-grill-decisions.md) `q7`). They also cover Core partition rollover separated from Gate 5 `pg_partman` (`P-S-16`) and pure-Rust OpenTelemetry plus Prometheus export inside `A8`. Code inspection showed `crates/strata` already provides `CausalReadRouter` (50% `standby_wait_sem`), `EpochAwareManager`, and `PolicyEpochCoordinator`. It still lacked `BoundedManager`, multi-standby routing, and a fallback circuit breaker. `crates/bin/gateway` accepted only one `PGAAF_STANDBY_DSN` with zero metrics or OTel export, and `crates/bin/dba-ops` lacked `inspect` and Fact Ledger rollover subcommands. This specification locks all six decisions before Session 2 implementation begins.

## 4. Locked Decisions

### 4.1. Pure-Rust OTel Trace and Prometheus Metrics Export (q1, ADR-059)

**Decision:** **Option D — Build `TelemetrySink` in `crates/strata` with an in-process atomic Prometheus `0.0.4` registry. Host the admin `/metrics` listener in `crates/bin/gateway`, and enable official `opentelemetry` and `opentelemetry-otlp` (`http-json` over `reqwest-rustls`) behind a `telemetry-otlp` Cargo feature used by `gateway`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| A: Custom atomic Prometheus + custom OTLP/HTTP JSON serializer | good | good | mixed | good |
| B: Official `opentelemetry-otlp` + `prometheus-client` + `tracing-opentelemetry` | good | good | mixed | mixed |
| C: Prometheus `/metrics` only, defer OTLP push export to `M10` | mixed | mixed | good | good |
| **D: Hybrid A+B (atomic Prometheus `/metrics` + feature-gated `opentelemetry-otlp` over `reqwest-rustls`)** | good | good | good | mixed |

- **Why D won (and weakest axis):** Hybrid A+B eliminates custom OTLP wire-format drift by using official Apache-2.0 `opentelemetry` and `opentelemetry-otlp` crates over `reqwest-rustls` (zero `openssl-sys`). Feature-gating `telemetry-otlp` and hosting the `axum` `/metrics` listener in `gateway` keeps `dba-ops` free of HTTP server and OTLP transport crates, while chaos tests assert the four bounded-cardinality [0319](../03-research/0319-gateway-semaphore-listen-and-causal-routing.md) metrics directly. Its weakest axis is cost because `opentelemetry-sdk` and `opentelemetry-otlp` increase `gateway` compile time and binary size.
- **Why A lost:** A custom OTLP JSON serializer adds wire-format maintenance risk across collector upgrades.
- **Why B lost:** Adding `prometheus-client` metric-family boilerplate duplicates what a small atomic registry handles with lower surface area.
- **Why C lost:** Deferring OTLP export leaves `S-1028` OpenTelemetry trace export incomplete.

### 4.2. Direct Operator PG 19 Introspection CLI Surface (q2, ADR-060)

**Decision:** **Option A — Add grouped `dba-ops inspect <statements|bloat|integrity>` subcommands with JSON-by-default output (`--format json|table`), mandatory pre-flight `current_user = 'pgaaf_direct_operator' AND session_user = 'pgaaf_direct_operator'` and mTLS checks, bounded `--limit` and `--schema` filters, default `lock_timeout` and `statement_timeout` guards, and low-lock defaults (`pgstattuple_approx`, `bt_index_check` with opt-in `--heapallindexed`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Grouped `dba-ops inspect <statements|bloat|integrity>` with JSON default and safe bounds** | good | good | good | good |
| B: Flat top-level extension-named subcommands with raw SQL dumps | mixed | mixed | mixed | good |
| C: Single combined `dba-ops health-report` running full table scans and heap checks together | mixed | poor | poor | poor |

- **Why A won:** Option A scores `good` on every axis. Grouping under `dba-ops inspect` builds one operator introspection seam with uniform [0324](../03-research/0324-pg19-extensions-grill-decisions.md) `q7` role and mTLS verification. Checking both `current_user` and `session_user` prevents `SET ROLE` spoofing, while low-lock defaults (`AccessShareLock` via `bt_index_check`, `pgstattuple_approx` by default) and session timeouts protect live workloads.
- **Why B lost:** Flat extension-named commands scatter role checks and produce brittle raw SQL text dumps.
- **Why C lost:** Combining full `pgstattuple` scans and `amcheck` heap verification into one pass creates avoidable production I/O and lock pressure.

### 4.3. Multi-Standby Failover and 503 Chaos Harness Topology (q3, ADR-061)

**Decision:** **Option A — Add a dedicated 3-node Compose overlay (`infra/pg19-harness/docker-compose.chaos.yml`: `pg19-primary`, `pg19-standby-1`, `pg19-standby-2`) and a dedicated `--lane chaos` CI job. Stop `pg19-primary` before running `pg_promote()` on `pg19-standby-1` to prevent split-brain, then verify timeline fencing on `pg19-standby-2` and `503` pool-saturation chaos across `desk`, `atelier`, and `b3zl` on all 7 headless surfaces.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dedicated 3-node `docker-compose.chaos.yml` overlay + `--lane chaos` CI job** | good | good | good | mixed |
| B: Expand base `docker-compose.yml` to 3 nodes and run destructive promotion inside `a8-headless-ci` | good | mixed | poor | poor |
| C: Keep 2 nodes and simulate multi-standby failover with fake Rust timeline counters | mixed | poor | poor | good |

- **Why A won (and weakest axis):** A dedicated 3-node Compose overlay and isolated `--lane chaos` job verify live PostgreSQL 19 `pg_promote()`, `timeline_id` fencing, multi-standby failover, and `503` shedding. That isolation protects the shared 2-node cluster used by Tier 1, Tier 2, and Waves 1 through 6. Its weakest axis is cost because CI boots a 3-node PG 19 cluster in the chaos job alongside the 2-node headless job.
- **Why B lost:** Destructive `pg_promote()` mutations inside `a8-headless-ci` risk polluting shared harness state and slow every core PR run.
- **Why C lost:** Simulated timeline counters violate [0514](0514-two-tier-pg19-harness-and-axiom-falsification-ci.md) live-PG-19 falsification rules.

### 4.4. Core Partition Rollover Seam and Gate 5 pg_partman Boundary (q4, ADR-062)

**Decision:** **Option A — Add a Core `dba-ops partition <rollover|detach|status>` seam with zero Core dependency on `pg_partman`. Execute `rollover` and non-transactional `detach` under `pgaaf_migration_owner` (`$MIGRATION_DSN`), and execute read-only `status` under `pgaaf_direct_operator` (`$OPERATOR_DSN`). Create `runtime.command_idempotency` UTC day partitions and `A3` Fact Ledger range partitions with `BEFORE UPDATE OR DELETE FOR EACH ROW` and `BEFORE TRUNCATE FOR EACH STATEMENT` `ENABLE ALWAYS` triggers. Detach expired partitions via `DETACH PARTITION CONCURRENTLY` (with `--finalize` for `PENDING DETACH`). Delegate to `partman.run_maintenance()` plus `seam_partman.enforce_leaf_immutability_triggers()` only when `--partman-adapter` finds Gate 5 `seam_partman` (`P-S-16`, `S-1029`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Core `dba-ops partition <rollover|detach|status>` + opt-in fail-closed `--partman-adapter`** | good | good | good | good |
| B: Keep Core rollover limited to idempotency and require `pg_partman` for Fact Ledgers | poor | poor | poor | good |
| C: Promote `pg_partman` into Core `Dockerfile.pg19` | good | poor | poor | mixed |

- **Why A won:** Option A scores `good` on every axis. Core deployments rotate both idempotency and `A3` Fact Ledger partitions under `pgaaf_migration_owner` with zero third-party C extension dependency. That keeps `A2` role separation and Gate 5 removal containment intact for `P-S-16` (`S-1029`) while giving `seam_partman` adopters one consistent operator CLI.
- **Why B lost:** Requiring an optional extension to rotate Core `A3` Fact Ledgers breaks standalone Core deployments.
- **Why C lost:** Promoting a third-party C extension into Core violates [0324](../03-research/0324-pg19-extensions-grill-decisions.md) `q4` and `q8`.

### 4.5. BoundedManager Global Semaphore, Multi-Standby Ring, and 503 Circuit Breaker (q5, ADR-063)

**Decision:** **Option A — Compose `BoundedManager` around existing `EpochAwareManager` and evolve `CausalReadRouter` in `crates/strata` with a pod-wide `tokio::sync::Semaphore` (`C_global = 32`, primary floor `>= 8`) and per-node pool cap `min(16, C_global / 2)`. Add single-flight `tokio::sync::Notify` cross-pool LRU idle eviction over `Weak<Pool>` handles and a `15s` `Pool::retain` sweeper (`idle_ttl = 60s`, `max_lifetime = 30m`). Add a multi-standby pool ring (`PGAAF_STANDBY_DSNS` with active slot quarantine on `tli_mismatch` or `not in recovery`) and ordered primary failover candidates (`PGAAF_PRIMARY_DSNS`). Add a `10s` `PolicyEpochCoordinator` `pg_notification_queue_usage()` poller and a token-bucket primary fallback circuit breaker (`capacity = 8`, `refill = 4/s`) returning HTTP `503` with `Retry-After: 1`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Full `0319` `BoundedManager`, multi-standby ring, active quarantine, and `503` breaker** | good | good | mixed | good |
| B: Global semaphore on primary only, unbounded standby waits, no `503` shedding | mixed | poor | poor | good |
| C: Defer `BoundedManager` and multi-standby routing to `M10` | poor | poor | mixed | good |

- **Why A won (and weakest axis):** Option A evolves the existing `EpochAwareManager`, `CausalReadRouter`, and `PolicyEpochCoordinator` seams to complete [0319](../03-research/0319-gateway-semaphore-listen-and-causal-routing.md) §2 through §4. `M9` chaos tests therefore verify live pool exhaustion, single-flight eviction, multi-standby failover, and `503 Retry-After` shedding. Its weakest axis is risk because coordinating single-flight cross-pool eviction with `EpochAwareManager` requires strict lock ordering and `Weak<Pool>` handles to avoid deadlocks or reference leaks.
- **Why B lost:** Unbounded standby waits and uncapped primary fallback let standby lag cascades saturate the primary during failover.
- **Why C lost:** Deferring `BoundedManager` leaves `S-1028` pool-saturation and multi-standby chaos tests unable to verify `0319`.

## 5. Routine Choices

- **ADR format and 7-headless-surface chaos scope (`q6` -> Option A):** Record locked `M9` ADRs (`ADR-059` through `ADR-063`) inside `docs/05-architecture/0530-wave7-production-ops-failover-and-telemetry-decisions.md` per [0528](0528-glossary-and-adr-reconciliation-decisions.md) `q3` with no parallel `docs/adr/` directory. Scope `M9` chaos verification to `desk`, `atelier`, and `b3zl` across all 7 headless surfaces (`cli`, `http`, `mcp`, `web`, `tui`, `a2ui`, and `rex`), documenting `desktop-slint` as the 8th GUI surface isolated in `gui-slint-lane`.

## 6. Verified Facts

- `sql/kernel/01_roles_and_extensions.sql` already installs `pg_stat_statements`, `pg_trgm`, `pgstattuple`, and `amcheck`, and grants `pg_read_all_stats`, `pg_stat_scan_tables`, `pg_stat_statements` `SELECT`, and `amcheck` `EXECUTE` solely to `pgaaf_direct_operator`.
- `sql/kernel/02_runtime_schema.sql` already defines singular `runtime.ensure_idempotency_partition(p_day date)` (line 840) and `runtime.ensure_ledger_partition(p_parent regclass, p_leaf_schema text, p_leaf_table text, p_from timestamptz, p_to timestamptz)` (line 944, attaching `BEFORE UPDATE OR DELETE FOR EACH ROW` and `BEFORE TRUNCATE FOR EACH STATEMENT` with `ENABLE ALWAYS`).
- `sql/kernel/03_ledgerdesk_reference.sql` partitions `desk.work_item_fact` yearly (`work_item_fact_2025`, `work_item_fact_2026`, `work_item_fact_2027`).
- `crates/strata/src/lib.rs` already provides `EpochAwareManager`, `CausalReadRouter` (with 50% `standby_wait_sem`), `PolicyEpochCoordinator`, `format_wait_for_lsn`, `format_application_name`, and `OutboxFifoWorker`.
- `crates/bin/gateway/src/main.rs` currently reads a single `PGAAF_STANDBY_DSN`, routes all three app schemas (`desk`, `atelier`, `b3zl`) through one database, and exports no Prometheus `/metrics` endpoint or OTLP spans.
- `crates/bin/dba-ops/Cargo.toml` defines package `pgaaf-bin-dba-ops` without `[[bin]] name = "dba-ops"`, and `crates/bin/dba-ops/src/main.rs` runs `SET LOCAL ROLE pgaaf_migration_owner` for `idempotency ensure-partitions`.
- `sql/seams/04_pg_partman_a3_seam.sql` isolates optional `pg_partman` in `partman` and `seam_partman` with grants solely to `pgaaf_migration_owner`.
- `deny.toml` allows `MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Unicode-3.0`, and `Zlib`, and denies `libpq-sys`, `pq-sys`, `libdbus-sys`, and `openssl-sys`.

## 7. Risks

- **Lock ordering and leaks under cross-pool LRU eviction:** `BoundedManager` stores `Weak<Pool>` handles and signals a single-flight `Notify` evictor. It never holds a registry lock while awaiting `global_sem.acquire_owned()` or calling `Pool::retain`.
- **Transitive crate licenses in `opentelemetry-otlp`:** Run `cargo deny --exclude pgaaf-surface-desktop-slint check` immediately after adding `opentelemetry`, `opentelemetry-sdk`, and `opentelemetry-otlp` (`default-features = false`, `reqwest-rustls`) under feature `telemetry-otlp`.
- **OTLP collector outage backpressure:** Configure `BatchSpanProcessor` with `max_queue_size = 2048` and `export_timeout = 5s`, dropping spans fail-open on full queues so collector stalls never block gateway requests.
- **Standby-2 timeline divergence during `pg_promote()`:** The chaos harness stops `pg19-primary` before promoting `pg19-standby-1`. Keeping `pg19-standby-2` on the old timeline verifies fencing and quarantine without hanging `WAIT FOR LSN`.
- **`amcheck` lock impact on live production tables:** `dba-ops inspect integrity` defaults to `bt_index_check` (`AccessShareLock`, which does not block concurrent DML writers) with `lock_timeout = '5s'` and `statement_timeout = '30s'`, requiring `--parent-check` for `ShareLock`.

## 8. Deferred

- **Productionizing `pg_partman`, `pgvector` RLS, and `pgaudit` Optional Adapter Seams:** Owned by `P-S-16` / `S1` (`S-1029`), behind the Gate 5 `--partman-adapter` boundary locked in `ADR-062`.
- **Desktop GUI (`desktop-slint`) chaos execution:** Remains isolated in `gui-slint-lane` under Axiom `A8`.
- **Multi-region active-active write topologies:** Out of scope for `S-1028` and `A1` through `A8`.

## 9. Open Threads

None. The `q1` thread proposal ("how about A+B") resolved into Option `D` (`ADR-059`).

## 10. Detailed Implementation Plan

This section specifies the module seams, file targets, numeric budgets, operator CLI strings, error messages, runbook procedures, and verification commands for Session 2 (`/implement-spec`).

### 10.1. Workspace Wiring and Module Seams

| Action | File Target | Responsibility |
| --- | --- | --- |
| `Create` | `crates/strata/src/pool.rs` | `BoundedManager` wrapping `EpochAwareManager`, global `Semaphore` (`C_global`), `Weak<Pool>` registry, single-flight `Notify` LRU evictor, `15s` `Pool::retain` sweeper, `MultiStandbyRing` with slot quarantine/reprobe, and token-bucket fallback circuit breaker |
| `Create` | `crates/strata/src/telemetry.rs` | `TelemetrySink` atomic Prometheus `0.0.4` registry (`render_prometheus() -> String`) plus `#[cfg(feature = "telemetry-otlp")]` OTLP/HTTP JSON `BatchSpanProcessor` over `reqwest-rustls` |
| `Modify` | `crates/strata/Cargo.toml` and `crates/strata/src/lib.rs` | Add optional `telemetry-otlp` feature (`opentelemetry`, `opentelemetry-sdk`, `opentelemetry-otlp` with `default-features = false`, `http-json`, `reqwest-rustls`), evolve `CausalReadRouter` to use `MultiStandbyRing` and circuit breaker, and add `10s` `pg_notification_queue_usage()` polling to `PolicyEpochCoordinator` |
| `Modify` | `crates/bin/gateway/Cargo.toml`, `crates/bin/gateway/src/{main,lib,backend}.rs` | Enable `pgaaf-strata/telemetry-otlp`, parse `PGAAF_PRIMARY_DSNS` / `PGAAF_STANDBY_DSNS` (with legacy `PGAAF_STANDBY_DSN` fallback) and `PGAAF_METRICS_BIND`, serve admin `/metrics` on `axum` (`127.0.0.1` default), map pool/breaker exhaustion to HTTP `503` + `Retry-After: 1`, and propagate `pgaaf:<traceparent>` |
| `Create` | `crates/bin/dba-ops/src/inspect.rs` | `OperatorIntrospector` implementing `inspect statements`, `inspect bloat`, and `inspect integrity` with `current_user AND session_user = 'pgaaf_direct_operator'` + mTLS pre-flight and `lock_timeout`/`statement_timeout` guards |
| `Create` | `crates/bin/dba-ops/src/partition.rs` | `PartitionRollover` implementing `partition rollover`, `partition detach` (non-transactional, `--finalize`), and `partition status` using singular `runtime.ensure_idempotency_partition(p_day)` and `runtime.ensure_ledger_partition(p_parent, p_leaf_schema, p_leaf_table, p_from, p_to)` plus opt-in `--partman-adapter` |
| `Modify` | `crates/bin/dba-ops/Cargo.toml` and `crates/bin/dba-ops/src/main.rs` | Add `[[bin]] name = "dba-ops"` alongside `pgaaf-bin-dba-ops` compatibility, register `inspect` and `partition` subcommands, and delegate legacy `idempotency ensure-partitions` to `partition rollover` |
| `Create` | `infra/pg19-harness/docker-compose.chaos.yml` and `crates/conformance/tests/wave7_ops_failover_telemetry.rs` | 3-node PG 19 chaos overlay (`pg19-primary:55442`, `pg19-standby-1:55443`, `pg19-standby-2:55444`) and live chaos suite with an in-process Rust `axum` OTLP/HTTP JSON mock collector |
| `Modify` | `scripts/local-ci.sh` and `.github/workflows/ci.yml` | Add `--lane chaos` and isolated `chaos-failover-lane` CI job running `wave7_ops_failover_telemetry` and `cargo deny --exclude pgaaf-surface-desktop-slint check` |

### 10.2. BoundedManager, Failover Ring, and Telemetry Contracts

1. **Pool and Circuit-Breaker Budgets (env-overridable for chaos tests):**
   - `PGAAF_POOL_GLOBAL_MAX`: `C_global = 32` permits across `primary_pool` (reserved floor `>= 8`) and `standby_pool[0..N]` (each capped at `min(16, C_global / 2)`).
   - `PGAAF_POOL_ACQUIRE_TIMEOUT_MS`: `500ms`. `PGAAF_POOL_IDLE_TTL_SECS`: `60s`. `PGAAF_POOL_MAX_LIFETIME_SECS`: `1800s`. Sweeper interval: `15s`.
   - `PGAAF_WAIT_FOR_LSN_TIMEOUT_MS`: `250ms`. `standby_wait_sem`: `50%` of each standby pool's `max_size`.
   - Primary fallback token bucket: `PGAAF_FALLBACK_BURST = 8`, `PGAAF_FALLBACK_REFILL_PER_SEC = 4`. When `standby_wait_sem` or `WAIT FOR LSN` times out, consume one token to fall back to primary. When empty, fail closed with HTTP `503 Service Unavailable` and `Retry-After: 1`.
   - `PolicyEpochCoordinator` polls `SELECT pg_notification_queue_usage()` every `10s` and updates `pgaaf_notify_queue_usage_ratio` (logging warning at `>= 0.25` and critical at `>= 0.50`, telemetry-only with no automatic connection drop).
2. **Primary Cutover and Standby Quarantine:**
   - `PGAAF_PRIMARY_DSNS` accepts comma-separated candidate DSNs (falling back to `PGAAF_PRIMARY_DSN`). On primary connection failure, `Strata` probes candidates for `pg_is_in_recovery() = false` and switches writes to the promoted primary.
   - `PGAAF_STANDBY_DSNS` accepts comma-separated standby DSNs (falling back to `PGAAF_STANDBY_DSN`). When a standby returns `tli_mismatch` (`client_tli != server_tli`) or `'not in recovery'`, `MultiStandbyRing` quarantines that slot immediately, routes the read to primary (or returns `ERR_STANDBY_TIMELINE_FENCED` if `client_tli > primary_tli`), and reprobes quarantined slots every `5s` (`pg_is_in_recovery()` + `pg_control_checkpoint().timeline_id`).
3. **Prometheus Metrics (`PGAAF_METRICS_BIND`, default unset/disabled, bind `127.0.0.1:9090` when enabled, header `Content-Type: text/plain; version=0.0.4; charset=utf-8`):**

| Metric Name | Type | Bounded Labels (Closed Enums) | Buckets |
| --- | --- | --- | --- |
| `pgaaf_wait_for_lsn_outcome_total` | Counter | `outcome` (`success`, `timeout`, `not_in_recovery`, `tli_mismatch`, `fallback_503`, `slot_exhausted`), `role` (`primary`, `standby`) | None |
| `pgaaf_pool_wait_ms` | Histogram | `pool_role` (`primary`, `standby`), `outcome` (`acquired`, `timeout`, `evicted_retry`) | `[0.5, 1, 2.5, 5, 10, 25, 50, 100, 250, 500, 1000, 5000]` |
| `pgaaf_notify_queue_usage_ratio` | Gauge | `cluster` (`primary`) | None |
| `pgaaf_outbox_lag_seconds` | Histogram | `app_db` (allowlisted `desk`, `atelier`, `b3zl`), `state` (`pending`, `in_flight`, `dlq`) | `[0.01, 0.05, 0.1, 0.5, 1, 5, 15, 60, 300]` |

4. **OTLP Trace Export (`OTEL_EXPORTER_OTLP_ENDPOINT`):**
   - Disabled (no-op) when unset. When set, exports W3C spans via `opentelemetry-otlp` (`http-json`, `reqwest-rustls`, `BatchSpanProcessor` `max_queue_size = 2048`, `export_timeout = 5s`, fail-open drop-on-full counter `pgaaf_otel_spans_dropped_total`) and sets `SELECT set_config('application_name', format_application_name(traceparent), true)` per transaction.

### 10.3. Operator CLI Help Strings, JSON Schemas, and Error Messages (Strict STE100)

#### 10.3.1. Help Strings

- `dba-ops inspect statements --dsn DSN [--limit N] [--min-calls N] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]` — Read normalized query statistics from `pg_stat_statements` as `pgaaf_direct_operator`. Defaults: `--limit 25`, `--min-calls 1`, sorted by `total_exec_time DESC`.
- `dba-ops inspect bloat --dsn DSN [--schema NAME] [--min-dead-pct N] [--exact] [--format json|table]` — Measure table bloat with `pgstattuple_approx` and flag `REPACK (CONCURRENTLY)` candidates. Defaults: all app schemas, `--min-dead-pct 10`.
- `dba-ops inspect integrity --dsn DSN [--schema NAME] [--heapallindexed] [--parent-check] [--format json|table]` — Verify B-tree index integrity with `bt_index_check` under `AccessShareLock`. Exit `2` when corruption is found.
- `dba-ops partition rollover --dsn MIGRATION_DSN [--days-ahead N] [--months-ahead N] [--partman-adapter] [--format json|table]` — Create future idempotency (`--days-ahead 14`) and Fact Ledger partitions (`--months-ahead 2` or next year) as `pgaaf_migration_owner`.
- `dba-ops partition detach --dsn MIGRATION_DSN --table SCHEMA.TABLE --partition NAME [--finalize] [--format json|table]` — Detach an expired Fact Ledger partition concurrently outside any transaction block using `SET ROLE pgaaf_migration_owner` and `RESET ROLE`. Pass `--finalize` to finish a `PENDING DETACH` state.
- `dba-ops partition status --dsn DSN [--schema NAME] [--format json|table]` — Report active, upcoming, and overdue partitions with `tgenabled = 'A'` leaf trigger coverage as JSON.

#### 10.3.2. JSON Output Fields and Exit Codes

- Every command outputs `{"command": "...", "ok": true, "rows": [...]}` by default (`exit 0` ok, `exit 1` operational or pre-flight error, `exit 2` `inspect integrity` corruption detected).
- `partition rollover` discovers all partitioned Fact Ledger tables via `pg_partitioned_table` joined to `pg_class` and `pg_namespace` (`desk`, `atelier`, `b3zl`), inspecting existing leaf bounds to match yearly or monthly intervals.
- `partition detach` verifies zero `DEFAULT` partition on the parent and checks `pg_trigger` for both `tgenabled = 'A'` row `UPDATE/DELETE` and statement `TRUNCATE` triggers before detaching.
- Pre-flight mTLS validation checks `sslmode=verify-full` plus `sslcert`/`sslkey`/`sslrootcert` pre-connect on non-loopback DSNs and verifies `pg_stat_ssl.ssl = true` post-connect.

#### 10.3.3. Error Messages

- `ERR_OPERATOR_ROLE_REQUIRED`: `Session role '<session_user>' or current role '<current_user>' is not 'pgaaf_direct_operator'. Connect as pgaaf_direct_operator and retry.`
- `ERR_MIGRATION_ROLE_REQUIRED`: `Partition DDL requires 'pgaaf_migration_owner'. Connect with $MIGRATION_DSN and retry.`
- `ERR_OPERATOR_MTLS_REQUIRED`: `Non-loopback operator connections require sslmode=verify-full and client certificates. Configure mTLS parameters in --dsn and retry.`
- `ERR_PG_STAT_STATEMENTS_UNLOADED`: `Extension pg_stat_statements is not preloaded in shared_preload_libraries (SQLSTATE 55000). Preload it and restart PostgreSQL.`
- `ERR_PARTMAN_SEAM_ABSENT`: `Gate 5 seam_partman is absent from this database. Remove --partman-adapter for Core rollover, or install seam_partman first.`
- `ERR_DETACH_TRIGGER_MISSING`: `Partition '<name>' lacks required A3 ENABLE ALWAYS triggers (tgenabled='A'). Attach leaf immutability triggers before detaching.`
- `ERR_GATEWAY_POOL_SATURATED`: `Database connection budget is exhausted. Retry the request after the Retry-After interval.`
- `ERR_STANDBY_TIMELINE_FENCED`: `Standby timeline '<standby_tli>' does not match client token timeline '<client_tli>'. Route the read to primary.`

### 10.4. Operator Runbook Procedures (Strict STE100)

#### 10.4.1. Failover and Pool Saturation Recovery

1. Open the admin metrics endpoint on `PGAAF_METRICS_BIND` and read `pgaaf_wait_for_lsn_outcome_total` and `pgaaf_pool_wait_ms_count`.
2. Confirm that `pgaaf_wait_for_lsn_outcome_total{outcome="tli_mismatch"}` stops increasing across two consecutive scrape intervals after primary promotion completes.
3. Update `PGAAF_STANDBY_DSNS` to remove the promoted node from the standby list and reload the gateway pod.
4. Confirm that `pgaaf_pool_wait_ms_count{outcome="timeout"}` stops increasing across two consecutive scrape intervals before closing the incident.

#### 10.4.2. Core Partition Rollover and Expired Archival

1. Run `dba-ops partition status --dsn "$OPERATOR_DSN"` to inspect upcoming partitions and trigger coverage.
2. Run `dba-ops partition rollover --dsn "$MIGRATION_DSN" --days-ahead 14 --months-ahead 2` to create future partitions.
3. Run `dba-ops partition detach --dsn "$MIGRATION_DSN" --table desk.work_item_fact --partition work_item_fact_2025` to detach an expired partition concurrently.
4. Export and checksum the detached table to WORM archive storage before `pgaaf_migration_owner` drops the detached table.

#### 10.4.3. Core PG 19 Introspection Triage

1. Run `dba-ops inspect statements --dsn "$OPERATOR_DSN" --limit 20` to find the highest total-time queries.
2. Run `dba-ops inspect bloat --dsn "$OPERATOR_DSN" --min-dead-pct 20` to identify `REPACK (CONCURRENTLY)` candidates.
3. Run `dba-ops inspect integrity --dsn "$OPERATOR_DSN" --schema desk` to verify B-tree integrity without blocking concurrent DML writers.

### 10.5. Chaos Harness Topology and Verification Commands

- **3-Node Overlay (`infra/pg19-harness/docker-compose.chaos.yml`):** Boots `pg19-primary` (`:55442`), `pg19-standby-1` (`:55443`), and `pg19-standby-2` (`:55444`) with `pg_isready` + `pg_is_in_recovery()` healthchecks.
- **Failover & 7-Surface Assertion Matrix (`wave7_ops_failover_telemetry.rs`):**
  1. Boots an in-process Rust `axum` OTLP/HTTP JSON receiver (`OTEL_EXPORTER_OTLP_ENDPOINT`) and gateway with `PGAAF_METRICS_BIND=127.0.0.1:0`.
  2. Saturates `C_global` and the fallback token bucket, asserting HTTP `503` + `Retry-After: 1` across `desk`, `atelier`, and `b3zl` on all 7 headless surfaces. Also verifies `/metrics` counter increments and OTLP span `traceparent` capture.
  3. Stops `pg19-primary`, executes `SELECT pg_promote()` on `pg19-standby-1`, verifies primary cutover and `pg19-standby-2` timeline quarantine/fencing, and runs `dba-ops inspect` and `dba-ops partition` positive and negative role controls.

```bash
cargo deny --exclude pgaaf-surface-desktop-slint check
cargo clippy --all-targets -- -D warnings
cargo test --package pgaaf-conformance --test static_dag_and_purity
./scripts/local-ci.sh --lane static --lane archify --lane pg19
./scripts/local-ci.sh --lane chaos
```

## 11. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Milestone M8.1 Atelier Self-Upgrade and Compatibility Reports Decisions (ADR-022, ADR-032, ADR-033)](0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
