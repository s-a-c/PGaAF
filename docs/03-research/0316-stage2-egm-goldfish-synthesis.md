---
type: report
title: Stage 2 EGM Seven-Lens Goldfish Synthesis
description: Deduplicated seven-lens EGM Goldfish audit and TRIZ inventive transforms challenging the locked PGaAF v3 architecture before Stage 3 Linear charting.
tags: [research, egm, report, postgresql, rust, architecture]
timestamp: 2026-12-13
provenance: agent
status: draft
related: [docs/0301, docs/0302, docs/0304, docs/0307, docs/0308, docs/0311, docs/0313, docs/0314, docs/0398]
---

# Stage 2 EGM Seven-Lens Goldfish Synthesis

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Executive Severity Matrix](#1-executive-severity-matrix)
- [2. Deduplicated Blocker Objections](#2-deduplicated-blocker-objections)
  - [2.1. Direct PG 19 OAuth Gap and Axiom A7 Violation](#21-direct-pg-19-oauth-gap-and-axiom-a7-violation)
  - [2.2. Per-App Database Connection Explosion and Recycling Safety](#22-per-app-database-connection-explosion-and-recycling-safety)
  - [2.3. Causal LSN Pool Starvation and Failover Timeline Fencing](#23-causal-lsn-pool-starvation-and-failover-timeline-fencing)
  - [2.4. Missing Wave 1 Contracts and Outbox RLS Contradiction](#24-missing-wave-1-contracts-and-outbox-rls-contradiction)
  - [2.5. Unresolved Surface Sub-Options and A8 Container Boundary](#25-unresolved-surface-sub-options-and-a8-container-boundary)
- [3. Major Technical, YAGNI, and Structural Findings](#3-major-technical-yagni-and-structural-findings)
- [4. TRIZ Inventive Transforms Toward the Ideal Final Result](#4-triz-inventive-transforms-toward-the-ideal-final-result)
- [5. Resolution Options Before Stage 3 Linear Charting](#5-resolution-options-before-stage-3-linear-charting)

</details>

---

## 1. Executive Severity Matrix

Seven independent Goldfish lenses reviewed the locked Stage 2 PGaAF v3 hypothesis (`0311`, `0314`, `0307`, `0308`, `0302`, `0313`). Deduplicating overlapping critiques yields **5 Blocker clusters, 6 Major clusters, and 5 TRIZ inventive transforms**.

| Goldfish Lens | Core Target | Blockers | Majors | Minors | Top Convergent Defect |
| --- | --- | ---: | ---: | ---: | --- |
| `egm-design` | Scale, pooling, failover, economics | 3 | 4 | 3 | Per-app DB connection explosion and `WAIT FOR LSN` starvation. |
| `egm-codebase-details` | PG 19 and Rust crate reality | 3 | 6 | 3 | `tokio-postgres` lacks `OAUTHBEARER` SASL. `A2` collides with `A4` outbox. |
| `egm-zoom-out` | YAGNI and minimal core | 2 | 4 | 2 | Seven surfaces and mandatory CQRS still exceed minimal proof-slice scope. |
| `egm-comprehension` | Naive Rust and PG engineer | 3 | 5 | 3 | `A7` contradicts direct CLI/TUI drivers. `q2` leaves sub-options open. |
| `egm-implementation-readiness` | Wave 1 contract seams | 4 | 5 | 1 | `DecisionSlice` ABI, `discover_surface()` DDL, and `error_catalog` missing. |
| `egm-structural` | Cross-doc consistency (`0301`–`0398`) | 3 | 7 | 4 | `0308` vs `0314` crate DAG mismatch and `0313` missing HTTP in Wave 1. |
| `egm-inventive-catalyst` | TRIZ contradiction transforms | 0 | 5 | 0 | Five inventive transforms resolving split-brain, reactivity, pooling, UI, and staging. |

```mermaid
---
title: Seven-Lens Goldfish Convergence Map Across Five Blocker Clusters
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
    subgraph LENSES["Seven Independent Goldfish Lenses"]
        L1["Design Critic"]
        L2["Codebase Details"]
        L3["Zoom-Out YAGNI"]
        L4["Comprehension"]
        L5["Impl Readiness"]
        L6["Structural"]
        L7["TRIZ Catalyst"]
    end
    subgraph BLOCKERS["Five Convergent Blocker Clusters"]
        B1["B1: tokio-postgres OAuth + A7 Contradiction"]
        B2["B2: Per-App DB Pool Explosion + Fast Recycle"]
        B3["B3: WAIT FOR LSN Starvation + Timeline Fencing"]
        B4["B4: Missing Wave 1 ABIs + Outbox RLS + A3 Staging"]
        B5["B5: Unresolved Web/Rex/Mobile + A8 Slint CI"]
    end
    L2 --> B1
    L3 --> B1
    L4 --> B1
    L6 --> B1
    L1 --> B2
    L2 --> B2
    L7 --> B2
    L1 --> B3
    L2 --> B3
    L5 --> B3
    L1 --> B4
    L2 --> B4
    L4 --> B4
    L5 --> B4
    L7 --> B4
    L3 --> B5
    L4 --> B5
    L6 --> B5
    L7 --> B5
```

Diagram summary: Multiple independent Goldfish lenses converged on the same five blocker clusters across auth, pooling, causal reads, Wave 1 contracts, and surface boundaries.

## 2. Deduplicated Blocker Objections

### 2.1. Direct PG 19 OAuth Gap and Axiom A7 Violation

Four lenses (`egm-codebase-details`, `egm-comprehension`, `egm-structural`, `egm-zoom-out`) flagged two interlocking defects in `0314` §4.5 (`q5 -> A`), `0308` §3, and `0311` `A7`:

1. **`tokio-postgres` lacks RFC 7628 `OAUTHBEARER` SASL support.** Only C `libpq` 18+ supports native PG 19 `oauth`. Pure-Rust `tokio-postgres` supports only cleartext, MD5, and `SCRAM-SHA-256`.
2. **Direct CLI/TUI database drivers contradict Axiom `A7`.** `A7` requires `cargo metadata` to prove surface crates have zero PostgreSQL driver dependencies, yet `q5 -> A` and `0308` §3 assign `tokio-postgres` directly to CLI and PG 19 `LISTEN` to TUI.

**Required fix:** Route CLI and TUI through the Rust HTTP gateway (OAuth 2.1 Bearer) so `A7` holds cleanly and zero C `libpq` dependency enters the build. Keep direct PG 19 access strictly for operator DBA tooling using mTLS client certificates (`cert` auth plus `SYSTEM_USER`) inside a separate binary crate outside `crates/surfaces/*`.

### 2.2. Per-App Database Connection Explosion and Recycling Safety

Three lenses (`egm-design`, `egm-codebase-details`, `egm-inventive-catalyst`) flagged two production hazards in `0314` §4.5 (`q5 -> A`):

1. **Multiplicative backend growth:** Because `deadpool-postgres` pools per `dbname` per pod, `N` gateways across `M` app databases allocate `N * M * (primary + standby + LISTEN)` backends. Ten pods and 50 apps exhaust PG 19 `max_connections`.
2. **Unsafe default recycling:** `deadpool-postgres` defaults to `RecyclingMethod::Fast` (zero SQL reset). If Axum cancels an HTTP future mid-transaction, `Transaction::drop` queues an unawaited `ROLLBACK`, risking dirty session state.

**Required fix:** Enforce `RecyclingMethod::Clean` (discarding unclean connections on drop) and a global gateway connection semaphore with `min_idle = 0` and idle eviction. Isolate `LISTEN` into a sharded coordinator opening sessions only for active subscribers.

### 2.3. Causal LSN Pool Starvation and Failover Timeline Fencing

Three lenses (`egm-design`, `egm-codebase-details`, `egm-implementation-readiness`) identified four gaps in `0307` §4 and `0311` `A6`:

1. **Standby pool starvation and primary stampede:** Holding standby pool slots during `WAIT FOR LSN` stalls reads under lag, and unbounded primary fallback slams the primary.
2. **Missing timeline ID (`TLI`):** `pg_lsn` is monotonic only within one timeline. Failover promotion (`T -> T+1`) breaks bare `X-Pg-After-Lsn` comparisons.
3. **Wrong LSN function under `synchronous_commit = on`:** `0307` calls `pg_current_wal_insert_lsn()`, which can jump ahead of flushed WAL. Under `synchronous_commit = on`, call `pg_current_wal_lsn()`.
4. **Missing `'not in recovery'` handling and simple-query protocol:** `tokio-postgres` must execute `WAIT FOR LSN` via `Client::simple_query()` pinned to the same borrowed connection and handle `'not in recovery'` on primaries.

### 2.4. Missing Wave 1 Contracts and Outbox RLS Contradiction

Five lenses (`egm-implementation-readiness`, `egm-codebase-details`, `egm-comprehension`, `egm-design`, `egm-inventive-catalyst`) flagged four contract gaps that block Wave 1 coding:

1. **`A2` (`FORCE RLS` + `NOBYPASSRLS`) vs `A4` (cross-tenant outbox worker):** No document defines how `FOR UPDATE SKIP LOCKED` claims outbox rows across tenants without violating `A2`. Fix: define a narrow `pgaaf_outbox_worker` role (`NOBYPASSRLS`) with explicit `FORCE RLS` or `SECURITY DEFINER` claim/ack routines scoped strictly to `runtime.outbox`, plus `locked_until` lease and dead-letter rules.
2. **Undefined `Gather-Decide-Commit` ABI:** `DecisionSlice` types, optimistic concurrency token, conflict `SQLSTATE`, and bounded retry caps remain unspecified.
3. **Undefined `discover_surface()` and `runtime.error_catalog` DDL:** Wave 1 CLI, HTTP, and MCP adapters need exact catalog DDL, `Resource`/`Task` derivation annotations, and pruned `SQLSTATE` mappings.
4. **`A3` (`attnotnull = true`) vs `q6` (nullable staging columns):** Without a mechanical catalog discriminator, every zero-downtime expand migration breaks `A3`'s CI falsifier.

### 2.5. Unresolved Surface Sub-Options and A8 Container Boundary

Four lenses (`egm-zoom-out`, `egm-comprehension`, `egm-structural`, `egm-design`) exposed three scope contradictions:

1. **`q2 -> A` left Web, Rex, and Mobile sub-options open:** Pure zero-JS SSR HTML cannot consume Plane 1 SSE DOM updates without JS. Emitting `init.lua` from Rust strings still ships Lua.
2. **`A8` breaks when Wave 3 `slint` enters `cargo test --workspace`:** A clean Linux container holding only Rust and PG 19 lacks native GUI libraries (`wayland`, `x11`, `fontconfig`). Partition workspace `default-members` so headless core CI excludes GUI crates, and set `slint` licenses in `cargo-deny`.
3. **Cross-document DAG and Wave 1 drift:** `0308` §5 shows `foundation` and `strata` as siblings under `core-axioms`, whereas `0314` §1 draws `Foundation -> Strata`. `0313` Q9 omitted `HTTP` from Wave 1.

## 3. Major Technical, YAGNI, and Structural Findings

Six major findings require cleanup before Stage 3 ticketing:

1. **`A3` superuser immutability overclaim (`egm-codebase-details`, `egm-design`, `egm-comprehension`):** PostgreSQL superusers can bypass triggers via `session_replication_role = replica` or `DISABLE TRIGGER`. Require `BEFORE UPDATE OR DELETE OR TRUNCATE` with `ENABLE ALWAYS TRIGGER` and state `A3` as accidental-DML protection rather than an adversarial superuser wall.
2. **`plpgsql_check` scope correction (`egm-codebase-details`):** PostgreSQL parse-time binding and `pg_depend` verify `BEGIN ATOMIC` (`LANGUAGE SQL`) functions. `plpgsql_check v2.11+` verifies `LANGUAGE plpgsql` routines only.
3. **Pooled `SECURITY INVOKER` `discover_surface()` visibility (`egm-design`):** Under pooled `GATEWAY_ROLE`, `SECURITY INVOKER` cannot separate per-user permissions. Enforce `FORCE RLS` on `runtime.contract_metadata` over `app.*` GUCs identically to direct `SYSTEM_USER` sessions.
4. **Missing observability and operational budgets (`egm-design`, `egm-codebase-details`):** Propagate W3C `traceparent` into PG `application_name` and emit pool, LSN, notify, and outbox metrics. Enforce an MCP tool-list budget (`<= 4,000` tokens default) and A3 fact-ledger partitioning.
5. **Test harness tier split (`egm-implementation-readiness`, `egm-design`, `egm-codebase-details`):** `SAVEPOINT` rollbacks cannot test `LISTEN/NOTIFY`, top-level `WAIT FOR LSN`, or `REPACK (CONCURRENTLY)`. Split CI into Tier 1 (`TEMPLATE` + `SAVEPOINT` for schema/RLS) and Tier 2 (ephemeral DBs on a two-node PG 19 primary plus standby stack for outbox, `NOTIFY`, and `WAIT FOR LSN`).
6. **YAGNI pressure on `Forma` and Rejection Gate 3 (`egm-zoom-out`, `egm-comprehension`):** Replace the subjective "80% overlap" rule in Gate 3 with a falsifiable criterion. Prove Wave 1 on one minimal reference app before expanding `Forma` beyond the exact SQL patterns that app needs.

```mermaid
---
title: Tiered Verification and Auth Topology Resolving B1, B2, and B3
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
    CLI["CLI / TUI / MCP / Web (crates/surfaces/* — Zero PG Drivers)"] -->|"OAuth 2.1 Bearer"| GW["Rust Gateway (crates/bin/gateway)"]
    GW --> SEM["Global Conn Semaphore + min_idle=0 + RecyclingMethod::Clean"]
    SEM --> PG_P["PG 19 Primary (pg_current_wal_lsn + FORCE RLS)"]
    SEM -->|"Circuit-Broken (TLI, LSN) simple_query"| PG_S["PG 19 Standby"]
    COORD["Sharded Rust Listener Coordinator"] -->|"Active Subs Only"| PG_P
    COORD -->|"Coalesced Delta Wakeups"| GW
    OUT["pgaaf_outbox_worker (NOBYPASSRLS + Outbox Policy)"] --> PG_P
```

Diagram summary: Routing all surfaces through the Rust gateway preserves Axiom A7 and removes the `tokio-postgres` OAuth blocker. A global semaphore bounds PG 19 backends and isolates `LISTEN` and outbox workers.

## 4. TRIZ Inventive Transforms Toward the Ideal Final Result

`egm-inventive-catalyst` derived five TRIZ transforms that dissolve v3's remaining compromises instead of accepting them:

| Contradiction | TRIZ Principles | Inventive Transform | Ideal Final Result |
| --- | --- | --- | --- |
| **Rust `Decide` vs PG 19 `Commit` drift** | Preliminary Action + Inversion | `Forma` compiles one declarative spec into both PG 19 commit routines and Rust `DecisionSlice` + `PreconditionProof` structs. | `Decide` and `Commit` cannot drift because both project from one compiled source. |
| **Two-plane simplicity vs `NOTIFY` queue exhaustion and refetch storms** | Extraction + Intermediary + Dynamics | Keep `NOTIFY` to minimal wakeup pings, buffer recent `(entity_key, fact_seq, lsn)` deltas in the gateway, and query `WHERE fact_seq > $cursor`. | `COMMIT` stays immune to `NOTIFY` queue saturation and clients receive incremental deltas without Plane 2 Elixir. |
| **Per-app DB isolation vs `O(R*N)` backend explosion** | Dynamics + Cheap Dispensables + Segmentation | Use a global gateway connection semaphore with `min_idle = 0` and idle eviction, plus a sharded Listener Coordinator opening `LISTEN` only for active subscribers. | Connections scale with active load instead of total deployed app count. |
| **Rust-only (`A8`) vs interactive Web, Mobile, and Rex** | Inversion + Extraction | Use Server-Driven Hypermedia over SSE (`axum` + `maud`) for Web, and emit schema-tested foreign wire artifacts (`A2UI` JSON, `init.lua`) from Rust leaf crates. | Zero polyglot CI dependencies and zero surface leakage into `A1`–`A6`. |
| **`A3` (`attnotnull = true`) vs zero-downtime expand migrations** | Segmentation + Preliminary Action | Use PG 19 `ADD COLUMN NOT NULL DEFAULT` when a static default exists, or a 1:1 PK-keyed `NOT NULL` sidecar table in `migration_staging` during backfill. | `attnotnull = true` holds across 100% of domain and staging tables at every instant with zero falsifier allowlists. |

```mermaid
---
title: TRIZ Transform Eliminating Nullable Staging Columns (A3 vs q6)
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
    M["Schema Change: Add Column"] --> D{"Static Domain Default?"}
    D -- "Yes" --> FAST["PG 19 O(1) ADD COLUMN NOT NULL DEFAULT"]
    D -- "No (Needs Backfill)" --> SIDE["Create 1:1 PK Sidecar in migration_staging (All NOT NULL)"]
    SIDE --> FILL["Backfill Rows (Absence = Unbackfilled, Zero NULLs)"]
    FILL --> CUT["Atomic View Cutover + Drop Sidecar"]
    FAST --> INV["A3 Holds 100% Continuously (attnotnull = true)"]
    CUT --> INV
```

Diagram summary: Segmenting backfills into a `NOT NULL` sidecar table in `migration_staging` eliminates nullable staging columns completely, preserving `A3` without falsifier carve-outs.

## 5. Resolution Options Before Stage 3 Linear Charting

Every Blocker (`B1`–`B5`) has a clean resolution path ready to lock as Stage 3 Linear decision tickets (`D-01` through `D-10`) before Wave 1 coding starts:

1. **Adopt `B1` fix (Gateway-only surfaces):** Route CLI and TUI through the Rust HTTP gateway (OAuth 2.1 Bearer), removing the `tokio-postgres` `OAUTHBEARER` blocker and preserving `A7` strictly.
2. **Adopt `B2` + `B3` operational hardening:** Mandate `RecyclingMethod::Clean`, a global connection semaphore (`min_idle = 0`), and a sharded Listener Coordinator. Use `(timeline_id, lsn)` tokens, `pg_current_wal_lsn()`, `Client::simple_query()`, and `'not in recovery'` handling.
3. **Adopt `B4` Wave 1 contract lock + TRIZ sidecar staging:** Lock `DecisionSlice` ABI, `discover_surface()` DDL, `pgaaf_outbox_worker` RLS, pruned `runtime.error_catalog`, and `NOT NULL` `migration_staging` sidecars as Stage 3 `D-*` tickets.
4. **Adopt `B5` boundary fixes:** Use Server-Driven Hypermedia over SSE for Wave 2 Web UI and partition Cargo `default-members` for headless `A8` CI. Unify the crate DAG (`surfaces -> foundation -> core-axioms` wired in `crates/bin/*`) and keep `CLI + HTTP + Core MCP` in Wave 1.
5. **Defer YAGNI scope-cutting choice to operator:** Keep Waves 2 and 3 in Stage 3 Project 3 as planned future work. Gate all engineering on Wave 1 (`CLI + HTTP + Core MCP`) passing live PG 19 conformance.
