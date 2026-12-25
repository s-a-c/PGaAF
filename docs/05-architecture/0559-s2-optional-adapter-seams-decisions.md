---
type: decision
title: Milestone S2 Optional Adapter Seams and Rejection Gate Decisions (ADR-076 to ADR-080)
description: Locked S2 decisions for opt-in PostGIS 3.7.x isolation, hypopg, pg_ivm, pure-Rust Plane 2 sync, CI lane guards, and S-1029 / P-S-16 closure.
tags: [architecture, s2, optional-seams, postgis, hypopg, pg_ivm, plane-2, rejection-gate]
timestamp: 2026-12-25
provenance: mixed
status: stable
related: [docs/0323, docs/0331, docs/0501, docs/0502, docs/0537, docs/0598]
---

# Milestone S2 Optional Adapter Seams and Rejection Gate Decisions (ADR-076 to ADR-080)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked decisions](#4-locked-decisions)
  - [4.1. Opt-in PostGIS 3.7.x GPL-2.0+ isolated container profile (q1, ADR-076)](#41-opt-in-postgis-37x-gpl-20-isolated-container-profile-q1-adr-076)
  - [4.2. hypopg v1.4.6 Gate 2 deferral (q2, ADR-077)](#42-hypopg-v146-gate-2-deferral-q2-adr-077)
  - [4.3. pg_ivm v1.17 Gate 2 and A2 hazard deferral (q3, ADR-078)](#43-pg_ivm-v117-gate-2-and-a2-hazard-deferral-q3-adr-078)
  - [4.4. Pure-Rust Plane 2 read-shape sync Gate 2 and Gate 3 deferral (q4, ADR-079)](#44-pure-rust-plane-2-read-shape-sync-gate-2-and-gate-3-deferral-q4-adr-079)
  - [4.5. CI lane isolation, static guards, and S-1029 / P-S-16 closure (q5, ADR-080)](#45-ci-lane-isolation-static-guards-and-s-1029--p-s-16-closure-q5-adr-080)
- [5. Routine choices](#5-routine-choices)
- [6. Verified facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This decision record locks all five decisions (`q1` through `q5`, `ADR-076` through `ADR-080`) for Milestone `S2` (Linear Wayfinder Map `S-1029`, Project `P-S-16`). The grill session produced no visual diagram. `S2` adds one isolated `GPL-2.0+` optional seam (`PostGIS 3.7.1`, built `--without-raster --without-topology --without-sfcgal` in `infra/pg19-harness/Dockerfile.pg19-postgis`). It keeps both Core `Dockerfile.pg19` and permissive `Dockerfile.pg19-seams` free of copyleft native dependencies. It records formal Rejection Gate deferrals for `hypopg` v1.4.6, `pg_ivm` v1.17, and Pure-Rust Plane 2 Read-Shape Sync, each with explicit reopen criteria. It also adds an isolated `postgis` CI lane, extends `static_dag_and_purity.rs` to guard Core and permissive layers, and defines closure criteria for `S-1029` and `P-S-16`.

```mermaid
---
title: Milestone S2 Optional Adapter Seams and Rejection Gate Architecture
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
    CORE["Core A8 Image (Dockerfile.pg19 + sql/kernel/)"]
    SEAMS["Permissive Wave 1 Image (Dockerfile.pg19-seams)"]
    PGIS["Isolated GPL-2.0+ Image (Dockerfile.pg19-postgis)"]
    SP["seam_spatial (postgis 3.7.1, --without-raster, ADR-076)"]
    GATE["Static Core & Permissive Guards (ADR-080)"]
    DEF["Rejection Gate Deferrals (No Code in S2)"]
    HYP["hypopg v1.4.6 — Gate 2 (ADR-077)"]
    IVM["pg_ivm v1.17 — Gate 2 + A2 (ADR-078)"]
    P2["Plane 2 Sync — Gate 2 + Gate 3 (ADR-079)"]

    CORE --> SEAMS
    CORE --> PGIS
    PGIS --> SP
    GATE -. "guards" .-> CORE
    GATE -. "guards" .-> SEAMS
    DEF --> HYP
    DEF --> IVM
    DEF --> P2
```

Diagram summary: Core `Dockerfile.pg19` remains unmodified and branches into two separate optional images. The permissive Wave 1 image stays free of `GPL-2.0+` binaries, while `Dockerfile.pg19-postgis` isolates `postgis 3.7.1` (`seam_spatial`). Three extensions (`hypopg`, `pg_ivm`, and Plane 2 Read-Shape Sync) remain formally deferred with no code added in `S2`.

## 2. Terms

Full platform vocabulary lives in [GLOSSARY.md](../../GLOSSARY.md).

- **Optional Adapter Seam:** An opt-in extension layer isolated outside Core (`Dockerfile.pg19`, `sql/kernel/`) so Gate 5 removal leaves Core `A1` through `A8` green. Avoid: `core extension`, `default plugin`.
- **GPL-2.0+ Isolation Layer:** A dedicated container profile (`Dockerfile.pg19-postgis`) that keeps `GPL-2.0-or-later` native binaries strictly outside both Core `Dockerfile.pg19` and permissive `Dockerfile.pg19-seams`. Avoid: `mixed seams image`, `shared C bundle`.
- **Gate 2 Deferral:** A formal Rejection Gate record deferring an extension when no unmodified `A1` through `A8` workload failure proves necessity, paired with concrete reopen criteria. Avoid: `silent skip`, `backlog wish`.

## 3. Why

Milestone `S1` ([0537-s1-optional-adapter-seams-decisions.md](0537-s1-optional-adapter-seams-decisions.md)) completed the permissive Wave 1 optional seams and left `S-1029` open for `S2`. `S2` resolves the remaining items in [0323-pg19-top-20-extensions-evaluation.md](../03-research/0323-pg19-top-20-extensions-evaluation.md) §5.7–§5.9, [0331-pg19-extensions-grill-decisions.md](../03-research/0331-pg19-extensions-grill-decisions.md) (`q5`, §8), and [0502-axiom-core-rejection-gate-and-workspace-dag.md](0502-axiom-core-rejection-gate-and-workspace-dag.md) §9. Those items are opt-in `PostGIS 3.7.x`, `hypopg`, `pg_ivm`, and pure-Rust Plane 2 Read-Shape Sync, plus CI lane isolation and `P-S-16` closure criteria.

## 4. Locked decisions

### 4.1. Opt-in PostGIS 3.7.x GPL-2.0+ isolated container profile (q1, ADR-076)

**Decision:** **Option A: Build a dedicated `infra/pg19-harness/Dockerfile.pg19-postgis` layering source-pinned `postgis-3.7.1` (`--without-raster --without-topology --without-sfcgal`, SHA-256 verified) onto Core `Dockerfile.pg19`. Pair it with `docker-compose.postgis.yml` (port `55435`), `sql/seams/06_postgis_spatial_seam.sql` (`seam_spatial`, `FORCE RLS`, composite `btree_gist` plus GiST index, `SECURITY INVOKER` `ST_DWithin`/`ST_Intersects` wrappers), and Gate 4/5 falsifiers.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dedicated `Dockerfile.pg19-postgis` with source-pinned `postgis-3.7.1` (`--without-raster`)** | good | good | good | mixed |
| B: Dedicated `Dockerfile.pg19-postgis` using Debian/PGDG `postgresql-19-postgis-3` apt packages | good | mixed | poor | good |
| C: Compile `PostGIS 3.7.1` directly into `Dockerfile.pg19-seams` | mixed | poor | poor | mixed |

- **Why A won (and weakest axis):** Option A satisfies `0331 q2` (source-pinned SHA-256 builds) and `0331 q5` (strict `GPL-2.0+` isolation from Core and permissive Wave 1 seams). Passing `--without-raster` removes ~200 MB of GDAL dependencies and out-of-database raster attack surface while keeping full GEOS/PROJ vector geometry and GiST spatial queries. Its weakest axis is cost because CI builds and caches a dedicated PostGIS image.
- **Why B lost:** Unpinned apt packages allow silent upstream version drift and weaken `A8` reproducibility.
- **Why C lost:** Compiling `PostGIS` into `Dockerfile.pg19-seams` mixes `GPL-2.0+` native binaries into the permissive Wave 1 layer.

### 4.2. hypopg v1.4.6 Gate 2 deferral (q2, ADR-077)

**Decision:** **Option A: Record a formal Rejection Gate 2 deferral for `hypopg` v1.4.6 with no code or Docker additions in `S2`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Formal Gate 2 deferral (no code or Docker additions now)** | mixed | good | good | good |
| B: Implement opt-in `hypopg` v1.4.6 seam inside `Dockerfile.pg19-seams` | good | mixed | mixed | mixed |
| C: Permanently reject `hypopg` at Gate 1 | poor | mixed | good | good |

- **Why A won (and weakest axis):** Option A enforces `0502 §6.2` Gate 2 strictly. Ergonomics alone do not justify expanding the pinned C extension matrix in `Dockerfile.pg19-seams` without a failing consumer test. Its weakest axis is user experience because operators must wait for a real index-advisor workload before using hypothetical indexes.
- **Why B lost:** Neither `dba-ops` nor `forma` CI currently has a failing Gate 2 test requiring hypothetical index simulation.
- **Why C lost:** Ephemeral `TEMPLATE` databases with real `CREATE INDEX` carry disk and build cost that makes permanent Gate 1 rejection premature.

**Reopen criteria (`ADR-077`):**

1. **Gate 1 (Derivation):** Verify native `EXPLAIN` or ephemeral `TEMPLATE` `CREATE INDEX` cannot satisfy the target latency or disk budget.
2. **Gate 2 (Necessity):** Attach a failing `dba-ops` index-advisor or `forma` CI plan-regression test against unmodified `A1` through `A8`.
3. **Gate 3 (Minimality):** Pin `hypopg` v1.4.6+ (PostgreSQL License, SHA-256 verified) in `Dockerfile.pg19-seams` with zero preload and zero background workers.
4. **Gate 4 (Falsifier):** Prove hypothetical `EXPLAIN` plan change, `DISCARD ALL` cleanup, zero WAL writes, and `pgaaf_direct_operator`-only access.
5. **Gate 5 (Containment):** Prove clean `DROP EXTENSION hypopg` leaves Core `A1` through `A8` green.

### 4.3. pg_ivm v1.17 Gate 2 and A2 hazard deferral (q3, ADR-078)

**Decision:** **Option A: Record a formal Rejection Gate 2 and `A2` hazard deferral for `pg_ivm` v1.17. Exclude `pg_ivm` from `Dockerfile.pg19-seams` and `shared_preload_libraries`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Formal Gate 2 + `A2` hazard deferral** | mixed | good | good | good |
| B: Implement guarded opt-in `pg_ivm` v1.17 seam in `Dockerfile.pg19-seams` | good | mixed | poor | mixed |
| C: Permanently reject `pg_ivm` at Gate 3 | poor | mixed | good | good |

- **Why A won (and weakest axis):** Option A keeps `shared_preload_libraries` minimal and avoids introducing `A2` RLS-policy-drift risk and synchronous write-path `ExclusiveLock` amplification without consumer demand. Its weakest axis is user experience because read-heavy CQRS projections stay on indexed tables or `REFRESH MATERIALIZED VIEW CONCURRENTLY`.
- **Why B lost:** Option B adds preload overhead and synchronous write-lock risk with no failing Gate 2 benchmark.
- **Why C lost:** Permanent rejection blocks future read-heavy workloads that can satisfy a strict `A2` recompute guard.

**Reopen criteria (`ADR-078`):**

1. **Gate 1 (Derivation):** Show indexed tables and `REFRESH MATERIALIZED VIEW CONCURRENTLY` fail target read-projection freshness or latency.
2. **Gate 2 (Necessity):** Attach a failing benchmark on unmodified `A1` through `A8`.
3. **Gate 3 (Minimality):** Pin `pg_ivm` v1.17+ (PostgreSQL License, SHA-256 verified) in an opt-in seam profile.
4. **Gate 4 (Falsifier):** Prove tenant-keyed `FORCE RLS` on every IMMV and bounded write-lock contention. Also require a full recompute hook after any RLS policy change.
5. **Gate 5 (Containment):** Prove clean extension and IMMV schema removal leaves Core `A1` through `A8` green.

### 4.4. Pure-Rust Plane 2 read-shape sync Gate 2 and Gate 3 deferral (q4, ADR-079)

**Decision:** **Option A: Record a formal Rejection Gate 2 and Gate 3 deferral for Pure-Rust Plane 2 Read-Shape Sync. Add no new crate or logical-replication sync daemon in `S2`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Formal Gate 2 + Gate 3 deferral** | mixed | good | good | good |
| B: Implement minimal pure-Rust logical-replication shape cache in `S2` | good | poor | poor | poor |

- **Why A won (and weakest axis):** Option A avoids speculative logical-replication WAL retention and cache-invalidation drift. No app currently fails Gate 2 on `A6` `(TLI, LSN)` routing plus `M10` (`0532`) shared SSE reconnect backfill. Its weakest axis is user experience because offline-first local read caching stays deferred.
- **Why B lost:** Option B introduces a new replication slot lifecycle, WAL-retention risk, and `principal_policy_epoch` eviction risk without a concrete failing client workload.

**Reopen criteria (`ADR-079`):**

1. **Gate 1 (Derivation):** Prove `A6` causal routing and `M10` (`0532`) shared SSE reconnect backfill cannot meet the target read-sync contract.
2. **Gate 2 (Necessity):** Attach a failing offline-first or local-first read-cache workload test against unmodified `A1` through `A8`.
3. **Gate 3 (Minimality):** Use a pure-Rust `A7` adapter seam with zero second database engine in `A8` CI (`ElectricSQL` remains barred by `0502 §9`).
4. **Gate 4 (Falsifier):** Prove fail-closed `FORCE RLS` filtering and immediate cache eviction on `principal_policy_epoch` increments and role revocations.
5. **Gate 5 (Containment):** Prove removing the sync adapter leaves all headless surfaces and Core `A1` through `A8` green.

### 4.5. CI lane isolation, static guards, and S-1029 / P-S-16 closure (q5, ADR-080)

**Decision:** **Option A: Add an isolated `postgis` lane (`--lane postgis` in `scripts/local-ci.sh`, `optional-postgis-lane` job in `.github/workflows/ci.yml`, `docker-compose.postgis.yml` on port `55435`, and `crates/conformance/tests/optional_postgis.rs`). Extend `static_dag_and_purity.rs` to guard both Core and permissive Wave 1 layers. Close S2 Linear child tasks, `S-1029`, and move `P-S-16` to `Completed` after all verification gates pass.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Isolated `postgis` CI lane, Core + permissive static guards, and full closure** | good | good | good | mixed |
| B: Run `PostGIS` inside `optional-seams-lane` as a second compose step | mixed | mixed | mixed | good |
| C: Keep `PostGIS` local-only without a `.github/workflows/ci.yml` job | poor | poor | poor | good |

- **Why A won (and weakest axis):** Option A keeps permissive Wave 1 CI fast and license-clean. It enforces Core and permissive-layer boundaries mechanically in `static_dag_and_purity.rs`, runs Gate 4/5 `PostGIS` tests in CI, and follows `docs/agents/issue-tracker.md` §3.5 for `P-S-16` closure. Its weakest axis is cost because CI executes one additional `PostGIS` job.
- **Why B lost:** Sharing `optional-seams-lane` couples permissive Wave 1 runtime failures to `GPL-2.0+` `PostGIS` image builds.
- **Why C lost:** A local-only lane violates Gate 4 executable CI falsification.

## 5. Routine choices

None. All five grill questions (`q1` through `q5`) are durable architecture decisions recorded in Section 4.

## 6. Verified facts

- `infra/pg19-harness/Dockerfile.pg19` uses `postgres:19` (Debian 13 `trixie`) with pinned `plpgsql_check` v2.11.1 only.
- `infra/pg19-harness/Dockerfile.pg19-seams` layers only permissive Wave 1 seams (`pgaudit 19.0`, `pgvector 1.0.0`, `pg_partman 5.5.1`).
- OSGeo publishes upstream `postgis-3.7.1.tar.gz` at `download.osgeo.org/postgis/source/` with PostgreSQL 14 through 19 support.
- Upstream `hypopg` latest verified release is `1.4.6` and `pg_ivm` latest verified release is `v1.17`.
- `crates/conformance/tests/static_dag_and_purity.rs` currently enforces `core_dockerfile_and_kernel_have_zero_optional_seam_deps()` for Wave 1 seam names only.
- Linear Project `P-S-16` has two milestones: `S1` (done, 100%) and `S2` (reopened `S-1029` in `In Progress`).
- Live PostgreSQL 19.0 + `PostGIS 3.7.1` sets `proleakproof = false` on `&&` (`geometry_overlaps`, `public.overlaps_2d`), `st_dwithin`, and `st_intersects`. Under `FORCE RLS`, PostgreSQL prunes `(tenant_id, app_instance_id)` in `Index Cond` and evaluates spatial predicates in `Filter` after the RLS barrier.

## 7. Risks

- **Debian 13 `trixie` build libraries for `PostGIS 3.7.1`:** Source builds require `libgeos-dev`, `libproj-dev`, `libxml2-dev`, `libjson-c-dev`, `libprotobuf-c-dev`, `protobuf-c-compiler`, `libpcre2-dev`, `pkg-config`, and `postgresql-server-dev-19`. Mitigation: verify the exact package list during the Docker build in `S2`.
- **`FORCE RLS` planner behavior on spatial GiST indexes:** PostGIS marks `&&`, `st_dwithin`, and `st_intersects` as `proleakproof = false`. PostgreSQL 19 refuses to push `geom &&` into `Index Cond` under `FORCE RLS`, even on `(tenant_id, app_instance_id, geom)`. Never mark PostGIS operators `LEAKPROOF`. Keep strict `FORCE RLS` pruning on `(tenant_id, app_instance_id)` and post-barrier `Filter` evaluation. Workloads needing `geom &&` in `Index Cond` must use schema-per-tenant or database-per-tenant isolation.
- **GPL-2.0+ boundary drift:** A future contributor might accidentally reference `postgis` or `seam_spatial` inside `Dockerfile.pg19-seams` or `sql/seams/01..05`. Mitigation: enforce a static negative test in `static_dag_and_purity.rs`.
- **Deferred extension drift:** Deferred items (`hypopg`, `pg_ivm`, Plane 2 sync) may be cited as approved without passing Gate 2. Mitigation: ban their names from Core `Dockerfile.pg19`, `sql/kernel/`, and `Dockerfile.pg19-seams` until reopened via a Gate 1–5 Linear ticket.

## 8. Deferred

- **`hypopg` v1.4.6 (`ADR-077`):** Deferred at Gate 2. Reopen only when a concrete `dba-ops` or `forma` workload fails on unmodified `A1` through `A8`.
- **`pg_ivm` v1.17 (`ADR-078`):** Deferred at Gate 2 and `A2` RLS-policy-drift hazard. Reopen only with a failing read-projection benchmark and a mandatory policy-change recompute contract.
- **Pure-Rust Plane 2 Read-Shape Sync (`ADR-079`):** Deferred at Gate 2 and Gate 3. Reopen only with a failing offline-first workload beyond `A6` and `M10` (`0532`), pure-Rust `A7` isolation, and `principal_policy_epoch` eviction falsification.

## 9. Open threads

None. The operator accepted Option A on all five decisions (`q1` through `q5`) with zero unresolved threads.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Milestone S1 Optional Adapter Seams Decisions (ADR-072 to ADR-075)](0537-s1-optional-adapter-seams-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
