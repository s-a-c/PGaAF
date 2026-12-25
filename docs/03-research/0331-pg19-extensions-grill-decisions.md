---
type: research
title: PostgreSQL 19 extensions grill decisions for PGaAF v3
description: Locked decisions from the interactive grill session on PostgreSQL 19 extension tiers, supply-chain rules, Core contrib modules, Optional Adapter Seams, licensing, and CI packaging.
tags: [research, postgresql, pg19, extensions, grill, decisions, rejection-gate]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0301, docs/0323, docs/0398, docs/0502]
---

# PostgreSQL 19 extensions grill decisions for PGaAF v3

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked decisions](#4-locked-decisions)
  - [4.1. Extension inclusion tiers (q1)](#41-extension-inclusion-tiers-q1)
  - [4.2. Supply-chain policy for PG 19 extensions (q2)](#42-supply-chain-policy-for-pg-19-extensions-q2)
  - [4.3. Core PG 19 contrib extensions (q4)](#43-core-pg-19-contrib-extensions-q4)
  - [4.4. Optional Seam copyleft license boundary (q5)](#44-optional-seam-copyleft-license-boundary-q5)
  - [4.5. Wave 1 permissive Optional Adapter Seams (q6)](#45-wave-1-permissive-optional-adapter-seams-q6)
  - [4.6. Role privilege boundary for Core introspection (q7)](#46-role-privilege-boundary-for-core-introspection-q7)
  - [4.7. Container packaging and CI verification for Optional Seams (q8)](#47-container-packaging-and-ci-verification-for-optional-seams-q8)
- [5. Routine choices](#5-routine-choices)
- [6. Verified facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open threads](#9-open-threads)

</details>

---

## 1. Summary

This record locks all nine decisions (`q1` through `q9`) from the interactive extension grill backed by [0323-pg19-top-20-extensions-evaluation.md](0323-pg19-top-20-extensions-evaluation.md). PGaAF v3 adopts a three-tier extension model (`Core`, `Optional Seam`, `Rejected`) and adds four PG 19 `contrib` modules to `Core` (`pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`). Telemetry and integrity privileges stay scoped to `pgaaf_direct_operator`. Wave 1 defines four permissive Optional Adapter Seams (`pgaudit`, `pgvector`, `pg_partman`, and `auto_explain` / `pgcrypto` / `ltree`). Optional Seams allow `GPL-2.0+` (`PostGIS`) only in isolated layers while excluding `AGPL-3.0` (`pg_search`) and source-available (`TimescaleDB` TSL) everywhere. Third-party Optional Seams ship in a separate layered `Dockerfile.pg19-seams` CI lane.

## 2. Terms

- **Axiom Core:** The eight falsifiable PostgreSQL 19 and Rust invariants (`A1` through `A8`) that govern every PGaAF kernel and workspace crate. Avoid: `CORE profile`, `v2 baseline`.
- **Rejection Gate:** The five-step mechanical gate in [0502-axiom-core-rejection-gate-and-workspace-dag.md](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) §6.2 that blocks any capability outside the Axiom Core unless derivation, necessity, minimality, falsification, and containment pass. Avoid: `soft guideline`, `optional rule`.

## 3. Why

The baseline PGaAF v3 kernel installs only `btree_gist` and `plpgsql_check` v2.11.1 (`sql/kernel/01_roles_and_extensions.sql`). Before adding new PostgreSQL 19 extensions, PGaAF needed a primary-source evaluation of the top 20 candidates. It also needed locked rules for tiers, supply-chain pinning, licensing, `A2` privilege isolation, and `A8` container packaging.

## 4. Locked decisions

### 4.1. Extension inclusion tiers (q1)

**Decision:** **Option A: Three tiers: Core (in `A8` image), Optional Seam (opt-in Gate 5 layer), and Rejected.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Three tiers (Core, Optional Seam, Rejected)** | good | good | mixed | good |
| B: Two tiers (Core or Rejected only) | poor | good | good | good |
| C: Open per-app catalog without `A8` manifest pinning | good | poor | poor | mixed |

- **Why A won (and weakest axis):** Three tiers keep the default `A8` container minimal while letting consumer domains add specialized extensions behind Gate 5 containment. Its weakest axis is risk because optional seams can drift if CI does not build and test them.
- **Why B lost:** Banning optional seams forces adopters who need `pgaudit`, `pgvector`, or `PostGIS` to fork the harness or bypass PGaAF governance.
- **Why C lost:** An unpinned per-app catalog breaks `A8` reproducibility and weakens Rejection Gate supply-chain checks.

### 4.2. Supply-chain policy for PG 19 extensions (q2)

**Decision:** **Option A: Prefer PG 19 `contrib` first. Allow third-party C or Rust extensions only with a pinned tag, SHA-256 checksum, and permissive license (`PostgreSQL`, `MIT`, or `Apache-2.0`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: PG 19 `contrib` first, plus pinned permissive third-party builds** | good | good | mixed | mixed |
| B: In-tree PG 19 `contrib` only (zero new third-party extensions) | poor | good | good | good |
| C: PGDG apt packages without source pinning | good | mixed | poor | good |

- **Why A won (and weakest axis):** Preferring in-tree `contrib` avoids PG 19 ABI lag, while source-pinned permissive builds match the existing `plpgsql_check` v2.11.1 build in `Dockerfile.pg19`. Its weakest axes are risk and cost because third-party builds can lag PG 19 point releases and add Docker build time.
- **Why B lost:** Blocking all third-party extensions prevents adopters from using verified high-value seams such as `pgaudit`, `pgvector`, and `pg_partman`.
- **Why C lost:** Unpinned apt packages allow silent upstream drift and break reproducible `A8` container builds.

### 4.3. Core PG 19 contrib extensions (q4)

**Decision:** **Options A, B, C, and D: Add `pg_stat_statements`, `pg_trgm`, `pgstattuple`, and `amcheck` to Core (`A8` image and `sql/kernel/01_roles_and_extensions.sql`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `pg_stat_statements` (normalized query telemetry)** | good | good | good | mixed |
| **B: `pg_trgm` (trigram GIN and GiST fuzzy search)** | good | good | good | good |
| **C: `pgstattuple` (bloat measurement for PG 19 `REPACK CONCURRENTLY`)** | good | good | good | good |
| **D: `amcheck` (read-only B-tree and heap corruption checks)** | good | good | good | good |

- **Why A, B, C, and D won (and weakest axis):** All four ship in PG 19 `contrib` under the PostgreSQL License with zero third-party build risk. Each runs under `A2` non-superuser roles. The weakest axis is cost on `pg_stat_statements`. It requires `shared_preload_libraries = 'pg_stat_statements'` in `postgresql.conf` and uses fixed shared memory.
- **Rejected alternatives:** None within this multi-select set. All four modules cleared Gates 1 through 5 in [0323-pg19-top-20-extensions-evaluation.md](0323-pg19-top-20-extensions-evaluation.md) §4.

### 4.4. Optional Seam copyleft license boundary (q5)

**Decision:** **Option C: Allow `GPL-2.0+` (`PostGIS`) in opt-in Optional Seams, but exclude `AGPL-3.0` (`pg_search`) and source-available (`TimescaleDB` TSL) everywhere.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| A: Allow `GPL-2.0+` and `AGPL-3.0` in Optional Seams with exceptions | good | good | mixed | mixed |
| B: Permissive licenses only across both Core and Optional Seams | poor | good | good | good |
| **C: Allow `GPL-2.0+` (`PostGIS`) in Optional Seams, exclude `AGPL-3.0` and TSL** | mixed | good | good | good |

- **Why C won (and weakest axis):** Separating `GPL-2.0+` from `AGPL-3.0` lets geospatial adopters run `PostGIS` in an isolated image. Hosted PGaAF gateways stay free of AGPL network-use disclosure clauses and TSL restrictions. Its weakest axis is ux because teams wanting BM25 via ParadeDB `pg_search` must maintain that seam outside PGaAF.
- **Why A lost:** Including `AGPL-3.0` in official PGaAF profiles introduces network-use licensing risk for commercial SaaS adopters.
- **Why B lost:** Excluding `PostGIS` leaves geospatial PGaAF applications with no viable PostgreSQL alternative.

### 4.5. Wave 1 permissive Optional Adapter Seams (q6)

**Decision:** **Options A, B, C, and D: Scaffold `pgaudit`, `pgvector`, `pg_partman`, and the in-tree `contrib` opt-in bundle (`auto_explain`, `pgcrypto`, `ltree`) as Wave 1 Optional Adapter Seams.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `pgaudit` (compliance session and object audit logging)** | good | good | good | mixed |
| **B: `pgvector` (vector search with `SECURITY INVOKER` and iterative scans)** | good | good | mixed | mixed |
| **C: `pg_partman` (non-superuser partition automation with `A3` template triggers)** | good | good | mixed | good |
| **D: `contrib` opt-in bundle (`auto_explain`, `pgcrypto`, `ltree`)** | good | good | good | good |

- **Why A, B, C, and D won (and weakest axis):** Every option uses the permissive PostgreSQL License and matches the `q3` priority domains. All four stay behind Gate 5 seams so the default `A8` image stays minimal. The weakest axis is risk on `pgvector` and `pg_partman` because third-party C extensions need pinned Docker builds plus `A2` and `A3` conformance falsifiers.
- **Rejected alternatives:** None within this multi-select set. `hypopg` and `pg_ivm` stay outside Wave 1 until a concrete consumer workload triggers Gate 2.

### 4.6. Role privilege boundary for Core introspection (q7)

**Decision:** **Option A: Grant `pg_read_all_stats`, `pg_stat_scan_tables`, and `amcheck` `EXECUTE` solely to `pgaaf_direct_operator` (`crates/bin/dba-ops` over mTLS), leaving `pgaaf_gateway_role`, `pgaaf_outbox_worker`, and `pgaaf_kernel_exec` at zero introspection privileges.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Grant solely to `pgaaf_direct_operator` (`dba-ops` over mTLS)** | mixed | good | good | good |
| B: Grant `pg_read_all_stats` to both operator and `pgaaf_gateway_role` | good | mixed | poor | good |
| C: Keep all three superuser-only outside `dba-ops` | poor | mixed | mixed | good |

- **Why A won (and weakest axis):** Isolating telemetry and integrity privileges to `pgaaf_direct_operator` preserves `A2` least-privilege. Pooled gateway sessions cannot read cross-tenant query statistics or physical heap layout. Its weakest axis is ux because operators inspect telemetry through `dba-ops` instead of HTTP or MCP surfaces.
- **Why B lost:** Exposing `pg_stat_statements` to `pgaaf_gateway_role` risks leaking cross-tenant query shapes through a pooled application role.
- **Why C lost:** Requiring superuser access breaks repeatable non-superuser operator workflows in `crates/bin/dba-ops`.

### 4.7. Container packaging and CI verification for Optional Seams (q8)

**Decision:** **Option A: Keep `infra/pg19-harness/Dockerfile.pg19` strictly Core-only and add a layered `Dockerfile.pg19-seams` (pinned tags and SHA-256) tested in a separate optional CI lane.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Core-only `Dockerfile.pg19` plus layered `Dockerfile.pg19-seams` CI lane** | good | good | good | mixed |
| B: Compile `pgaudit`, `pgvector`, and `pg_partman` into default `Dockerfile.pg19` | good | mixed | mixed | mixed |
| C: Document Optional Seam builds in markdown only (no Dockerfile or CI) | poor | poor | poor | good |

- **Why A won (and weakest axis):** A layered `Dockerfile.pg19-seams` mirrors the `desktop-slint` GUI CI lane. It keeps the default `A8` container minimal while still proving Gate 4 falsifiers and Gate 5 removal containment in CI. Its weakest axis is cost because CI builds and caches a second PostgreSQL 19 image.
- **Why B lost:** Compiling third-party C extensions into the default image bloats `A8` builds and ties core CI availability to optional upstream repositories.
- **Why C lost:** Untested markdown instructions rot across PG 19 point releases and fail Gate 4 executable falsification.

## 5. Routine choices

- **Priority capability domains (`q3` -> Options A, B, C):** Focus Wave 1 extension work on security and auditing (`A`), observability and integrity operations (`B`), and search and vector retrieval (`C`). Exclude scheduling, queues, and time-series engines (`D`) that overlap `A4` or `A8`.
- **Immediate post-Finish scope (`q9` -> Option A):** Write this decision record (`0331`) and update `docs/03-research/` navigation only. Defer SQL changes, `Dockerfile.pg19-seams`, `0502` amendments, and Linear `rejection-gate` tickets to the next implementation session.

## 6. Verified facts

- **PG 19 license:** PostgreSQL 19 uses the permissive `PostgreSQL` License (SPDX `PostgreSQL`) with no copyleft obligations.
- **Workspace license policy:** `main/Cargo.toml` sets `license = "MIT OR Apache-2.0"`. `main/deny.toml` allows only permissive licenses (`MIT`, `Apache-2.0`, `BSD`, `ISC`, `Unicode-3.0`, `Zlib`) in headless `A8` CI. It isolates `slint` (`GPL-3.0-only`) to the GUI lane with explicit exceptions.
- **Baseline kernel extensions:** `main/sql/kernel/01_roles_and_extensions.sql` installs only `btree_gist` and `plpgsql_check`. `main/infra/pg19-harness/Dockerfile.pg19` compiles `plpgsql_check` v2.11.1 from a pinned GitHub tarball onto `postgres:19`.
- **Primary-source 20-extension triage:** [0323-pg19-top-20-extensions-evaluation.md](0323-pg19-top-20-extensions-evaluation.md) verified 4 Candidate Core modules, 10 Optional Adapter Seam candidates, and 6 Rejections (`citext`, `pg_repack`, `pg_cron`, `pgmq`, `timescaledb`, `pg_duckdb`) against official PostgreSQL 19 docs and upstream repositories.

## 7. Risks

- **PG 19 ABI lag on third-party seams:** Pin `pgaudit`, `pgvector`, `pg_partman`, and `PostGIS` to verified PG 19 tags with SHA-256 checksums in `Dockerfile.pg19-seams`. This stops point releases from breaking CI silently.
- **`pgvector` under `FORCE RLS`:** HNSW and IVFFlat approximate indexes can return fewer than `k` rows under tenant RLS unless wrapped in `SECURITY INVOKER` routines with `hnsw.iterative_scan` or `ivfflat.iterative_scan` enabled.
- **`pg_partman` under `A3` immutability:** Automated child partitions created by `pg_partman` must inherit `A3` `ENABLE ALWAYS TRIGGER` protections via template tables, verified by a Gate 4 falsifier.
- **`pg_stat_statements` preload restart:** Enabling `shared_preload_libraries = 'pg_stat_statements'` in `infra/pg19-harness/init-primary.sh` requires a PostgreSQL restart on existing data directories and consumes fixed shared memory.

## 8. Deferred

- **`hypopg` and `pg_ivm` Optional Seams:** Deferred past Wave 1 until a concrete consumer workload proves Gate 2 necessity (`pg_ivm` also requires strict `A2` RLS-policy change verification).
- **`PostGIS` Optional Seam profile:** Permitted under `q5` Option C (`GPL-2.0+` in opt-in Optional Seams), deferred until a geospatial domain requires it.
- **Core SQL, `Dockerfile.pg19-seams`, and Linear `rejection-gate` tickets:** Deferred to the next session per `q9` Option A. Reopen when starting implementation of `S-999` / `0502` extension amendments.

## 9. Open threads

None. Verified `Cargo.toml` and `deny.toml` facts answered the `q2` thread question on PostgreSQL 19 and copyleft licensing. Decisions `q2` (Option A) and `q5` (Option C) resolved it.
