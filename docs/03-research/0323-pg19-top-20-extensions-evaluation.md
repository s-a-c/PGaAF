---
description: Primary-source evaluation of the top 20 PostgreSQL extensions against PGaAF v3 axioms A1-A8 and the five-gate Rejection Gate on server-only PostgreSQL 19.0.
provenance: agent
related: [docs/0301, docs/0307, docs/0398, docs/0502]
status: draft
tags: [research, postgresql, pg19, extensions, rejection-gate, security, architecture]
timestamp: 2026-12-14
title: Top 20 PostgreSQL 19 extensions evaluation for PGaAF v3
type: research
---

# Top 20 PostgreSQL 19 extensions evaluation for PGaAF v3

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

* [1. Executive summary](#1-executive-summary)
* [2. Native PG 19 baseline and evaluation method](#2-native-pg-19-baseline-and-evaluation-method)
* [3. Summary comparison table](#3-summary-comparison-table)
* [4. Candidate core extensions](#4-candidate-core-extensions)
  * [4.1. pg_stat_statements](#41-pg_stat_statements)
  * [4.2. pg_trgm](#42-pg_trgm)
  * [4.3. pgstattuple](#43-pgstattuple)
  * [4.4. amcheck](#44-amcheck)
* [5. Optional adapter seam extensions](#5-optional-adapter-seam-extensions)
  * [5.1. auto_explain](#51-auto_explain)
  * [5.2. pgcrypto](#52-pgcrypto)
  * [5.3. ltree](#53-ltree)
  * [5.4. pgaudit](#54-pgaudit)
  * [5.5. pg_partman](#55-pg_partman)
  * [5.6. pgvector](#56-pgvector)
  * [5.7. postgis](#57-postgis)
  * [5.8. hypopg](#58-hypopg)
  * [5.9. pg_ivm](#59-pg_ivm)
  * [5.10. pg_search](#510-pg_search)
* [6. Rejected extensions](#6-rejected-extensions)
  * [6.1. citext](#61-citext)
  * [6.2. pg_repack](#62-pg_repack)
  * [6.3. pg_cron](#63-pg_cron)
  * [6.4. pgmq](#64-pgmq)
  * [6.5. timescaledb](#65-timescaledb)
  * [6.6. pg_duckdb](#66-pg_duckdb)
* [7. Primary sources](#7-primary-sources)

</details>

---

## 1. Executive summary

This report evaluates the top 20 PostgreSQL extensions for PGaAF v3 against axioms `A1` through `A8` and the five-gate Rejection Gate in [0502-axiom-core-rejection-gate-and-workspace-dag.md](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md). The baseline container already installs `btree_gist` (PG 19 contrib) and `plpgsql_check` v2.11.1 (`sql/kernel/01_roles_and_extensions.sql`). Those two modules stay out of scope here.

Primary-source triage places the 20 extensions into three tiers:

1. **Candidate Core (4 extensions):** `pg_stat_statements`, `pg_trgm`, `pgstattuple`, and `amcheck`. All four ship inside PG 19 contrib with zero third-party build risk.
2. **Optional Adapter Seam (10 extensions):** `auto_explain`, `pgcrypto`, `ltree`, `pgaudit`, `pg_partman`, `pgvector`, `postgis`, `hypopg`, `pg_ivm`, and `pg_search`. Each adds real capability for specific domains or compliance profiles, but fails universal core minimality or adds external C, Rust, or license weight.
3. **Reject (6 extensions):** `citext`, `pg_repack`, `pg_cron`, `pgmq`, `timescaledb`, and `pg_duckdb`. PG 19 native features supersede `citext` and `pg_repack`. PGaAF `A4` supersedes `pg_cron` and `pgmq`. Gate 3 blocks `timescaledb` and `pg_duckdb`.

```mermaid
---
title: PGaAF v3 Top 20 PostgreSQL Extension Triage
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
    ALL["20 Evaluated Extensions"] --> CC["Candidate Core (4)<br/>PG 19 contrib only"]
    ALL --> OAS["Optional Adapter Seam (10)<br/>Opt-in A7 seam + separate profile"]
    ALL --> REJ["Reject (6)<br/>Superseded or Gate 3 failure"]
    CC --> CC1["pg_stat_statements, pg_trgm,<br/>pgstattuple, amcheck"]
    OAS --> OAS1["Contrib: auto_explain, pgcrypto, ltree<br/>3P: pgaudit, pg_partman, pgvector,<br/>postgis, hypopg, pg_ivm, pg_search"]
    REJ --> REJ1["PG 19 native: citext, pg_repack<br/>A4 overlap: pg_cron, pgmq<br/>Gate 3 / TSL: timescaledb, pg_duckdb"]
```

Diagram summary: Only four zero-build PG 19 contrib modules qualify as Candidate Core. Ten belong behind explicit `A7` adapter seams, and six fail the Rejection Gate.

## 2. Native PG 19 baseline and evaluation method

PostgreSQL 19.0 (released November 19, 2026) removes the need for several legacy third-party extensions ([0307-pg19-server-only-relational-invariants.md](0307-pg19-server-only-relational-invariants.md) §2.1). Do not adopt extensions that duplicate these built-in PG 19 capabilities:

* **Online table compaction:** Native `REPACK (CONCURRENTLY)` with `pg_stat_progress_repack` replaces `pg_repack`.
* **Time-ordered identifiers:** Native `uuidv7()` replaces `pg_uuidv7` and `uuid-ossp`.
* **Causal standby reads:** Native `WAIT FOR LSN` handles read-after-write consistency across primary and streaming standbys (`A6`).
* **Temporal constraints:** Native `WITHOUT OVERLAPS` and `FOREIGN KEY ... PERIOD` cover temporal keys alongside `btree_gist` (`A1`).
* **Case-insensitive text:** Native ICU nondeterministic collations replace `citext`.
* **Idempotent writes and encodings:** Native `INSERT ... ON CONFLICT ... DO SELECT RETURNING` and RFC 4648 `base64url` remove custom shims.

Every extension below faces five mechanical checks from [0502](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) §6.2:

1. **Gate 1 (Derivation):** Reject if PG 19 core or `A1` through `A8` already expresses the capability.
2. **Gate 2 (Necessity):** Require a concrete workload failure on unmodified `A1` through `A8`.
3. **Gate 3 (Minimality and zero-new-runtime):** Reject second database engines, non-Rust runtimes, or unpinned third-party C builds in core `A8`.
4. **Gate 4 (Falsifier):** Require an executable SQL or `cargo test` invariant.
5. **Gate 5 (Containment):** Isolate behind an `A7` seam so removal leaves `A1` through `A6` green.

## 3. Summary comparison table

| Extension | Origin | License | PG 19 status | Preload / BGW | A2 non-superuser / RLS | Triage | Target subsystem |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `pg_stat_statements` | PG 19 contrib | PostgreSQL | Verified (in-tree) | Preload: Yes / BGW: No | Safe via `pg_read_all_stats` | **Candidate Core** | `dba-ops`, `strata` |
| `pg_trgm` | PG 19 contrib | PostgreSQL | Verified (in-tree) | Preload: No / BGW: No | Full RLS compliance | **Candidate Core** | `forma`, domain templates |
| `pgstattuple` | PG 19 contrib | PostgreSQL | Verified (in-tree) | Preload: No / BGW: No | Safe via `pg_stat_scan_tables` | **Candidate Core** | `dba-ops` (`REPACK` trigger) |
| `amcheck` | PG 19 contrib | PostgreSQL | Verified (in-tree) | Preload: No / BGW: No | Restricted to `dba-ops` | **Candidate Core** | `dba-ops` (integrity checks) |
| `auto_explain` | PG 19 contrib | PostgreSQL | Verified (in-tree) | Preload: Optional / BGW: No | Log parameter leak risk | **Optional Adapter Seam** | `dba-ops` (staging diagnostics) |
| `pgcrypto` | PG 19 contrib | PostgreSQL | Verified (in-tree) | Preload: No / BGW: No | Safe, keys risk SQL logs | **Optional Adapter Seam** | Domain templates (DB hashing) |
| `ltree` | PG 19 contrib | PostgreSQL | Verified (in-tree) | Preload: No / BGW: No | Full RLS compliance | **Optional Adapter Seam** | `forma`, domain templates |
| `pgaudit` | Third-party C | PostgreSQL | Verified (v19.x line) | Preload: Yes / BGW: No | Safe, logs SQL under RLS | **Optional Adapter Seam** | `dba-ops` (compliance profile) |
| `pg_partman` | Third-party C/SQL | PostgreSQL | Verified (PGDG pg19) | Preload: Optional / BGW: Optional | Safe with non-superuser role | **Optional Adapter Seam** | `strata`, `dba-ops` (`A3` ledgers) |
| `pgvector` | Third-party C | PostgreSQL | Verified (PG 15-19) | Preload: No / BGW: No | Safe under `SECURITY INVOKER` | **Optional Adapter Seam** | `forma`, AI/RAG templates |
| `postgis` | Third-party C | GPL-2.0-or-later | Verified (v3.7.0) | Preload: No / BGW: No | Full RLS compliance | **Optional Adapter Seam** | Spatial domain templates |
| `hypopg` | Third-party C | PostgreSQL | Verified (v1.4.6) | Preload: No / BGW: No | Session-local, zero writes | **Optional Adapter Seam** | `dba-ops`, `forma` CI tuning |
| `pg_ivm` | Third-party C | PostgreSQL | Verified (v1.17+) | Preload: Recommended / BGW: No | View-owner RLS policy drift | **Optional Adapter Seam** | `strata`, read-heavy projections |
| `pg_search` | Third-party Rust `pgrx` | AGPL-3.0 | Verified (PG 15-19) | Preload: Yes / BGW: Yes | AGPL-3.0 + index sync seam | **Optional Adapter Seam** | Search domain templates |
| `citext` | PG 19 contrib | PostgreSQL | Verified (in-tree) | Preload: No / BGW: No | Safe, superseded by ICU | **Reject** | None (use ICU collations) |
| `pg_repack` | Third-party C | BSD-3-Clause | Community PG 19 | Preload: No / BGW: No | Needs superuser, fights `A3` | **Reject** | None (use PG 19 `REPACK`) |
| `pg_cron` | Third-party C | PostgreSQL | Verified (v1.6.8+) | Preload: Yes / BGW: Yes | Single-DB bgworker, bypasses `A4` | **Reject** | None (use `dba-ops` / outbox) |
| `pgmq` | Third-party SQL | PostgreSQL | Compatible (SQL) | Preload: No / BGW: No | Separate schema, bypasses `A2`/`A5` | **Reject** | None (use `runtime.outbox`) |
| `timescaledb` | Third-party C | Apache-2.0 / TSL | Lagging / coupled | Preload: Yes / BGW: Yes | Deep core hooks, TSL limits | **Reject** | None (use PG 19 partitions) |
| `pg_duckdb` | Third-party C++ | MIT | Verified (PG 14-19) | Preload: Yes / BGW: No | External scans bypass `A2`/`A6` | **Reject** | None (violates Gate 3) |

## 4. Candidate core extensions

All four Candidate Core extensions ship inside PostgreSQL 19 contrib. They add zero third-party compilation, zero external C libraries, and zero license friction to the `A8` container.

### 4.1. pg_stat_statements

* **Origin and license:** PG 19 in-tree contrib. PostgreSQL License.
* **PG 19 compatibility:** Verified in-tree with PG 19.0.
* **Operational footprint:** Requires `shared_preload_libraries = 'pg_stat_statements'`. Uses no background workers. Works independently on primary and standby nodes (`A6`). Grant `pg_read_all_stats` only to the dedicated `dba-ops` monitoring role, never to runtime roles (`A2`).
* **Rejection Gate triage:** **Candidate Core.** Passes Gate 1 and Gate 2 because `A1` through `A8` cannot aggregate normalized per-`queryid` latency, buffer, and WAL telemetry. Passes Gate 3 (in-tree contrib, zero new runtime), Gate 4 (verify `pg_stat_statements` view returns rows for `dba-ops` and denies `pgaaf_gateway_role`), and Gate 5 (removing preload leaves `A1` through `A6` intact).
* **PGaAF subsystem:** `crates/bin/dba-ops` and `crates/strata` observability.
* **Primary source:** <https://www.postgresql.org/docs/current/pgstatstatements.html>

### 4.2. pg_trgm

* **Origin and license:** PG 19 in-tree contrib. PostgreSQL License.
* **PG 19 compatibility:** Verified in-tree with PG 19.0.
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. GIN and GiST trigram indexes write standard WAL records and replicate cleanly to streaming standbys (`A6`). Respects `ENABLE` and `FORCE ROW LEVEL SECURITY` with zero privilege elevation (`A2`).
* **Rejection Gate triage:** **Candidate Core.** Passes Gate 1 and Gate 2 because B-tree and `tsvector` indexes cannot accelerate arbitrary substring `ILIKE`, regex, or typo-tolerant similarity queries. Passes Gate 3 (in-tree contrib), Gate 4 (EXPLAIN plan asserts GIN trigram index scan under `FORCE RLS`), and Gate 5 (drop extension without affecting kernel tables).
* **PGaAF subsystem:** `crates/forma` index codegen and domain search templates.
* **Primary source:** <https://www.postgresql.org/docs/current/pgtrgm.html>

### 4.3. pgstattuple

* **Origin and license:** PG 19 in-tree contrib. PostgreSQL License.
* **PG 19 compatibility:** Verified in-tree with PG 19.0.
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. By default, PostgreSQL restricts execution to the predefined `pg_stat_scan_tables` role, avoiding superuser access (`A2`). Runs read-only scans on primary or standby nodes (`A6`).
* **Rejection Gate triage:** **Candidate Core.** Passes Gate 1 and Gate 2 because PG 19 native `REPACK (CONCURRENTLY)` requires accurate dead-tuple and free-space thresholds (`pgstattuple_approx`) to avoid blind table rewrites. Passes Gate 3 (in-tree contrib), Gate 4 (assert `dba-ops` reads bloat metrics while runtime roles receive `42501`), and Gate 5.
* **PGaAF subsystem:** `crates/bin/dba-ops` automated compaction policy.
* **Primary source:** <https://www.postgresql.org/docs/current/pgstattuple.html>

### 4.4. amcheck

* **Origin and license:** PG 19 in-tree contrib. PostgreSQL License.
* **PG 19 compatibility:** Verified in-tree with PG 19.0.
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. Runs `bt_index_check` and `verify_heapam` on primary or standby nodes (`A6`). Never grant execute rights to runtime roles because corruption messages can leak structural metadata (`A2`).
* **Rejection Gate triage:** **Candidate Core.** Passes Gate 1 and Gate 2 because no SQL query in `A1` through `A8` can verify physical B-tree key ordering or heap tuple visibility invariants. Passes Gate 3 (in-tree contrib), Gate 4 (`dba-ops` integrity check job passes on Tier 2 standby), and Gate 5.
* **PGaAF subsystem:** `crates/bin/dba-ops` backup and replica verification.
* **Primary source:** <https://www.postgresql.org/docs/current/amcheck.html>

## 5. Optional adapter seam extensions

These ten extensions deliver high value for specific workloads or compliance regimes. None belong in the minimal `A8` default container. Each requires a tracked `rejection-gate` issue, an explicit `A7` seam, and an opt-in container profile.

### 5.1. auto_explain

* **Origin and license:** PG 19 in-tree contrib. PostgreSQL License.
* **PG 19 compatibility:** Verified in-tree with PG 19.0.
* **Operational footprint:** Can preload via `shared_preload_libraries` or load per-session. Uses no background workers. Enabling `auto_explain.log_analyze` adds per-node timing overhead. Logging plans with bound parameters risks leaking tenant data into server logs if unguarded (`A2`).
* **Rejection Gate triage:** **Optional Adapter Seam.** Fails Gate 2 for always-on production core because `pg_stat_statements` covers baseline telemetry without plan-logging overhead. Valuable as an opt-in `dba-ops` diagnostic profile in staging and load tests.
* **PGaAF subsystem:** `crates/bin/dba-ops` staging diagnostics.
* **Primary source:** <https://www.postgresql.org/docs/current/auto-explain.html>

### 5.2. pgcrypto

* **Origin and license:** PG 19 in-tree contrib. PostgreSQL License.
* **PG 19 compatibility:** Verified in-tree with PG 19.0.
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. Runs safely under `NOSUPERUSER` and `FORCE RLS` (`A2`). Passing encryption keys as SQL parameters risks leaking secrets into `pg_stat_statements`, `auto_explain`, or WAL logs.
* **Rejection Gate triage:** **Optional Adapter Seam.** Fails Gate 1 for general application crypto because PGaAF `A4` performs hashing and encryption in pure Rust (`crates/decisions/*` or `crates/bin/gateway`). Keep as an optional seam only when a DB-enforced `CHECK` or ledger hash chain requires in-SQL `digest()` or `hmac()`.
* **PGaAF subsystem:** Domain templates requiring DB-side hash chains.
* **Primary source:** <https://www.postgresql.org/docs/current/pgcrypto.html>

### 5.3. ltree

* **Origin and license:** PG 19 in-tree contrib. PostgreSQL License.
* **PG 19 compatibility:** Verified in-tree with PG 19.0.
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. GiST and GIN `ltree` indexes are fully WAL-logged (`A6`) and honor `FORCE RLS` (`A2`).
* **Rejection Gate triage:** **Optional Adapter Seam.** Fails Gate 2 for universal core because recursive CTEs handle occasional trees. Passes Gates 1 through 5 for hierarchy-heavy domains (org charts, category taxonomies, hierarchical RBAC scopes) where indexed ancestor/descendant operators (`<@`, `@>`) are mandatory.
* **PGaAF subsystem:** `crates/forma` type catalog and domain templates.
* **Primary source:** <https://www.postgresql.org/docs/current/ltree.html>

### 5.4. pgaudit

* **Origin and license:** Third-party C extension (`pgaudit/pgaudit`). PostgreSQL License.
* **PG 19 compatibility:** Verified via the `pgaudit` v19.x release line targeting PG 19.
* **Operational footprint:** Requires `shared_preload_libraries = 'pgaudit'`. Uses no background workers. Logs `SESSION` and `OBJECT` audit records (including `SELECT` reads and DDL) to the PostgreSQL server log on both primary and standby nodes (`A6`). Works with non-superuser roles and `FORCE RLS` (`A2`).
* **Rejection Gate triage:** **Optional Adapter Seam.** Passes Gate 1 and Gate 2 for regulated deployments (HIPAA, SOC 2, PCI-DSS) because `A3` fact ledgers record writes, not read queries or ad-hoc DDL. Fails core Gate 3 because it requires third-party C pinning in `A8` and adds log-volume overhead to non-regulated apps.
* **PGaAF subsystem:** `crates/bin/dba-ops` compliance container profile.
* **Primary source:** <https://github.com/pgaudit/pgaudit/releases>

### 5.5. pg_partman

* **Origin and license:** Third-party C and SQL extension (`pgpartman/pg_partman`). PostgreSQL License.
* **PG 19 compatibility:** Verified via `pg_partman` v5.x (native declarative partitioning only) and PGDG `postgresql-19-partman` packages.
* **Operational footprint:** Optional background worker (`pg_partman_bgw`) requires `shared_preload_libraries`. Runs safely under a dedicated non-superuser role (`pg_partman_bgw.role`) granted ownership of partitioned tables (`A2`). Alternatively, `crates/bin/dba-ops` can invoke `partman.run_maintenance_proc()` on a schedule without loading `pg_partman_bgw`. DDL replicates to standbys via WAL (`A6`).
* **Rejection Gate triage:** **Optional Adapter Seam.** High fit for large `A3` append-only fact ledgers that require automated leaf-partition pre-creation and retention. Note: `Forma` template tables must propagate `A3` `ENABLE ALWAYS TRIGGER` rules to every new leaf partition. Fails universal core Gate 2 for small deployments and adds a third-party dependency to `A8`.
* **PGaAF subsystem:** `crates/strata` and `crates/bin/dba-ops` (`A3` fact-ledger lifecycle).
* **Primary source:** <https://github.com/pgpartman/pg_partman>

### 5.6. pgvector

* **Origin and license:** Third-party C extension (`pgvector/pgvector`). PostgreSQL License.
* **PG 19 compatibility:** Verified for PostgreSQL 15 through 19.
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. HNSW and IVFFlat indexes are WAL-logged and replicate cleanly to read standbys (`A6`). Enforces RLS when wrapped in `SECURITY INVOKER` queries (`A2`). Iterative index scans (v0.8.0+) mitigate RLS overfiltering on HNSW queries. HNSW graphs demand high RAM residency on standbys.
* **Rejection Gate triage:** **Optional Adapter Seam.** Passes Gate 1 and Gate 2 for AI, RAG, and semantic-search domains because native PG 19 cannot run approximate nearest-neighbor vector search. Fails universal core Gate 3 because it adds third-party C compilation and heavy memory tuning to non-AI apps.
* **PGaAF subsystem:** `crates/forma` vector types and AI/RAG domain templates.
* **Primary source:** <https://github.com/pgvector/pgvector/releases>

### 5.7. postgis

* **Origin and license:** Third-party C extension (`postgis/postgis`). GNU GPL v2 or later (`GPL-2.0-or-later`).
* **PG 19 compatibility:** Verified in PostGIS 3.7.0 (supports PostgreSQL 14 through 19).
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. Pulls large native C dependencies (`GEOS`, `PROJ`, `GDAL`, `libxml2`). Spatial GiST and SP-GiST indexes replicate over WAL (`A6`) and respect `FORCE RLS` (`A2`). Per PostGIS licensing FAQ, querying PostGIS over SQL does not trigger GPL copyleft on client apps, though redistributing modified PostGIS binaries does.
* **Rejection Gate triage:** **Optional Adapter Seam.** Passes Gate 1 and Gate 2 for GIS and logistics domains. Fails core `A8` Gate 3 because its native C dependency tree bloats the minimal Rust + PG 19 container and introduces GPLv2+ binary redistribution duties.
* **PGaAF subsystem:** Spatial domain templates (dedicated spatial container image).
* **Primary source:** <https://postgis.net/> and <https://github.com/postgis/postgis>

### 5.8. hypopg

* **Origin and license:** Third-party C extension (`HypoPG/hypopg`). PostgreSQL License.
* **PG 19 compatibility:** Verified in HypoPG v1.4.3 through v1.4.6.
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. Stores hypothetical indexes strictly in backend-private memory with zero disk writes, zero WAL generation, and zero standby impact (`A6`). Safe for non-superuser `dba-ops` sessions (`A2`).
* **Rejection Gate triage:** **Optional Adapter Seam.** Passes Gate 1 and Gate 2 for automated index advising and `Forma` query-plan regression checks without mutating production catalogs. Kept out of core `A8` as a third-party C module used only in `dba-ops` and CI tuning lanes.
* **PGaAF subsystem:** `crates/bin/dba-ops` and `crates/forma` CI plan advisor.
* **Primary source:** <https://github.com/HypoPG/hypopg/releases>

### 5.9. pg_ivm

* **Origin and license:** Third-party C extension (`sraoss/pg_ivm`). PostgreSQL License.
* **PG 19 compatibility:** Verified starting with `pg_ivm` v1.17 (supports PostgreSQL 13 through 19).
* **Operational footprint:** Recommended in `shared_preload_libraries`. Uses synchronous `AFTER` triggers on the primary node, storing Incrementally Maintainable Materialized Views (IMMVs) as regular tables that replicate to standbys (`A6`). Carries sharp `A2` RLS hazards: maintenance runs under the view owner's privileges, and later RLS policy changes do not recompute existing IMMV rows. Historical CVE-2023-22847 also affected complex CTE and MERGE paths before v1.5.1.
* **Rejection Gate triage:** **Optional Adapter Seam.** Useful for read-heavy CQRS projections where full `REFRESH MATERIALIZED VIEW` is too slow. Blocked from core by `A2` RLS-policy-drift risk, synchronous write-path lock amplification, and third-party C pinning (`A8`). Any opt-in use must enforce tenant-keyed `FORCE RLS` directly on the IMMV table.
* **PGaAF subsystem:** `crates/strata` read-projection adapter seam.
* **Primary source:** <https://github.com/sraoss/pg_ivm>

### 5.10. pg_search

* **Origin and license:** Third-party Rust `pgrx` extension (`paradedb/paradedb`). GNU AGPL v3.0 (`AGPL-3.0`).
* **PG 19 compatibility:** Verified via ParadeDB prebuilt releases and `cargo pgrx --pg19` support (PostgreSQL 15 through 19).
* **Operational footprint:** Requires `shared_preload_libraries = 'pg_search'` and runs background indexing tasks over Tantivy. Embeds a Rust Tantivy index engine inside the PostgreSQL backend. Its `AGPL-3.0` license creates network-copyleft compliance duties for hosted SaaS deployments unless commercially licensed.
* **Rejection Gate triage:** **Optional Adapter Seam.** Passes Gate 1 and Gate 2 for applications requiring true BM25 relevance ranking and faceted full-text search beyond PG native `tsvector` and `pg_trgm`. Blocked from core by `AGPL-3.0` licensing, `shared_preload_libraries` background indexing, and heavy `pgrx` build pinning in `A8`.
* **PGaAF subsystem:** Search domain templates (opt-in profile with explicit `AGPL-3.0` sign-off).
* **Primary source:** <https://github.com/paradedb/paradedb>

## 6. Rejected extensions

These six extensions fail one or more Rejection Gates against PG 19.0 and `A1` through `A8`. Do not install them in PGaAF v3.

### 6.1. citext

* **Origin and license:** PG 19 in-tree contrib. PostgreSQL License.
* **PG 19 compatibility:** Verified in-tree with PG 19.0.
* **Operational footprint:** Zero preload, zero background workers, RLS-safe. Converts strings via `lower()` on every comparison.
* **Rejection Gate triage:** **Reject (Gate 1).** Official PostgreSQL 19 documentation explicitly advises using native ICU nondeterministic collations (`provider = icu, deterministic = false`) instead of `citext`. `citext` also complicates `Forma` `text` domain composability and `A5` type mappings.
* **PGaAF subsystem:** None. Use native PG 19 ICU nondeterministic collations in `crates/forma`.
* **Primary source:** <https://www.postgresql.org/docs/current/citext.html>

### 6.2. pg_repack

* **Origin and license:** Third-party C extension (`reorg/pg_repack`). BSD-3-Clause License.
* **PG 19 compatibility:** Community packages track PG 19.
* **Operational footprint:** Requires superuser privileges (`A2` violation). Creates temporary shadow tables, log tables, and triggers that conflict with `A3` immutable fact-ledger triggers (`ENABLE ALWAYS TRIGGER`).
* **Rejection Gate triage:** **Reject (Gate 1 and Gate 3).** PostgreSQL 19.0 natively provides `REPACK (CONCURRENTLY)` with `pg_stat_progress_repack` ([0307](0307-pg19-server-only-relational-invariants.md) §2.1). Third-party `pg_repack` is redundant and breaks `A2` non-superuser rules.
* **PGaAF subsystem:** None. Use native PG 19 `REPACK (CONCURRENTLY)` in `crates/bin/dba-ops`.
* **Primary source:** <https://github.com/reorg/pg_repack/tags>

### 6.3. pg_cron

* **Origin and license:** Third-party C extension (`citusdata/pg_cron`). PostgreSQL License.
* **PG 19 compatibility:** Verified in `pg_cron` v1.6.8 (released September 8, 2026).
* **Operational footprint:** Requires `shared_preload_libraries = 'pg_cron'` and runs a persistent background worker bound to one metadata database (`cron.database_name`). Jobs execute directly inside PostgreSQL without passing through Rust `Decide` crates or OAuth/RLS request context (`A2`, `A4`). Standby promotion requires careful HA job-state coordination (`A6`).
* **Rejection Gate triage:** **Reject (Gate 1 and Gate 2).** PGaAF `A4` already owns scheduled and asynchronous side effects through `pgaaf_outbox_worker` and `crates/bin/dba-ops`. Running an in-database cron daemon duplicates scheduling outside the Rust decision boundary.
* **PGaAF subsystem:** None. Use `crates/bin/dba-ops` or `pgaaf_outbox_worker`.
* **Primary source:** <https://github.com/citusdata/pg_cron>

### 6.4. pgmq

* **Origin and license:** Third-party SQL/PLpgSQL extension (`pgmq/pgmq`, historically packaged with `pgrx`). PostgreSQL License.
* **PG 19 compatibility:** Compatible via SQL extension scripts and `pgrx` v0.20+ packaging.
* **Operational footprint:** Needs no `shared_preload_libraries` and no background workers. Creates a dedicated `pgmq` schema and spawns separate queue/archive tables per queue via dynamic DDL, bypassing `A2` `FORCE RLS` policies and `A5` `runtime.contract_metadata`.
* **Rejection Gate triage:** **Reject (Gate 1).** PGaAF `A4` already implements transactional queuing via `runtime.outbox` with `FOR UPDATE SKIP LOCKED`, `FORCE RLS`, and PG 19 scalable `NOTIFY` wakeups. Adding `pgmq` creates a second, ungoverned queue subsystem.
* **PGaAF subsystem:** None. Use `runtime.outbox` (`A4`).
* **Primary source:** <https://github.com/pgmq/pgmq>

### 6.5. timescaledb

* **Origin and license:** Third-party C extension (`timescale/timescaledb`). Dual-licensed: Apache-2.0 (core) and Timescale License (TSL for compression, continuous aggregates, and automation).
* **PG 19 compatibility:** Tightly coupled to PostgreSQL internal C APIs. Major-version releases lag PG GA availability.
* **Operational footprint:** Requires `shared_preload_libraries = 'timescaledb'`. Injects deep planner, executor, and background-worker hooks. TSL prohibits offering TSL features inside a managed DBaaS without a commercial license.
* **Rejection Gate triage:** **Reject (Gate 3 and `A8`).** Fails Gate 3 due to intrusive core hooks, tight PG-internal version lock-in, and TSL commercial restrictions. Standard PG 19 declarative partitioning paired with optional `pg_partman` covers time-series fact ledgers cleanly.
* **PGaAF subsystem:** None. Use native PG 19 declarative partitioning and optional `pg_partman`.
* **Primary source:** <https://github.com/timescale/timescaledb>

### 6.6. pg_duckdb

* **Origin and license:** Third-party C++ extension (`duckdb/pg_duckdb`). MIT License.
* **PG 19 compatibility:** Verified for PostgreSQL 14 through 19 (including PGDG/Pigsty `postgresql-19-pg-duckdb` packages).
* **Operational footprint:** Requires `shared_preload_libraries = 'pg_duckdb'`. Embeds the full DuckDB C++ analytical engine inside PostgreSQL backend memory. External object-store reads (Parquet, Iceberg, MotherDuck) operate outside PostgreSQL MVCC, `FORCE RLS` (`A2`), and `(TLI, LSN)` causal routing (`A6`).
* **Rejection Gate triage:** **Reject (Gate 3).** Directly violates Gate 3's binary zero-new-runtime rule ("zero second databases enter the core workspace or `A8` CI container"). Keep OLAP analytics isolated in a downstream read pipeline consuming `runtime.outbox` or logical replication, never embedded inside the transactional PG 19 engine.
* **PGaAF subsystem:** None. Keep OLAP outside the transactional PG 19 kernel.
* **Primary source:** <https://github.com/duckdb/pg_duckdb>

## 7. Primary sources

1. PostgreSQL 19 contrib documentation (`pg_stat_statements`, `auto_explain`, `pg_trgm`, `pgcrypto`, `ltree`, `citext`, `pgstattuple`, `amcheck`): <https://www.postgresql.org/docs/current/contrib.html>
2. `pg_stat_statements`: <https://www.postgresql.org/docs/current/pgstatstatements.html>
3. `auto_explain`: <https://www.postgresql.org/docs/current/auto-explain.html>
4. `pg_trgm`: <https://www.postgresql.org/docs/current/pgtrgm.html>
5. `pgcrypto`: <https://www.postgresql.org/docs/current/pgcrypto.html>
6. `ltree`: <https://www.postgresql.org/docs/current/ltree.html>
7. `citext`: <https://www.postgresql.org/docs/current/citext.html>
8. `pgstattuple`: <https://www.postgresql.org/docs/current/pgstattuple.html>
9. `amcheck`: <https://www.postgresql.org/docs/current/amcheck.html>
10. `pgaudit` releases and license: <https://github.com/pgaudit/pgaudit/releases>
11. `pg_partman` v5 and non-superuser BGW docs: <https://github.com/pgpartman/pg_partman>
12. `pgvector` releases and license: <https://github.com/pgvector/pgvector/releases>
13. `pg_cron` v1.6.8+ PG 19 support: <https://github.com/citusdata/pg_cron>
14. `pg_repack` tags and BSD-3-Clause license: <https://github.com/reorg/pg_repack/tags>
15. PostGIS 3.7.0 PG 19 release and GPL FAQ: <https://postgis.net/> and <https://github.com/postgis/postgis>
16. TimescaleDB repository and dual license (Apache-2.0 / TSL): <https://github.com/timescale/timescaledb>
17. HypoPG v1.4.6 PG 19 releases: <https://github.com/HypoPG/hypopg/releases>
18. `pg_ivm` v1.17+ PG 19 support and RLS docs: <https://github.com/sraoss/pg_ivm>
19. `pg_duckdb` PG 14-19 support and MIT license: <https://github.com/duckdb/pg_duckdb>
20. ParadeDB `pg_search` (`pgrx`, AGPL-3.0): <https://github.com/paradedb/paradedb>
21. PGMQ repository and PostgreSQL License: <https://github.com/pgmq/pgmq>
