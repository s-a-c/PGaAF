---
description: Locked design decisions for Wave 6 (M8) deep B3ZL features, read-only Atelier SQL AST projections, and generic FormaIR compiler extensions.
provenance: mixed
related: [docs/0331, docs/0501, docs/0502, docs/0508, docs/0522, docs/0523, docs/0526, docs/0598]
status: ratified
tags: [architecture, wave6, m8, b3zl, atelier, forma, ast-projections, temporal, pg_trgm, pgvector]
timestamp: 2026-12-20
title: Wave 6 Deep B3ZL Domain and Atelier SQL AST Projections Decisions (M8)
type: architecture
---

# Wave 6 Deep B3ZL Domain and Atelier SQL AST Projections Decisions (M8)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Atelier Derived SQL AST Projection Architecture (Q1)](#41-atelier-derived-sql-ast-projection-architecture-q1)
  - [4.2. B3ZL Graph Cycle Detection and Link Integrity (Q2)](#42-b3zl-graph-cycle-detection-and-link-integrity-q2)
  - [4.3. B3ZL FOREIGN KEY PERIOD Temporal Links (Q3)](#43-b3zl-foreign-key-period-temporal-links-q3)
  - [4.4. B3ZL Core pg_trgm and Optional pgvector Search Seam (Q4)](#44-b3zl-core-pg_trgm-and-optional-pgvector-search-seam-q4)
  - [4.5. Generic FormaIR Compiler Seams and Vocabulary Isolation (Q5)](#45-generic-formair-compiler-seams-and-vocabulary-isolation-q5)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This specification locks all six design decisions (`q1` through `q6`) for Wave 6 (`M8`, Linear Wayfinder Map `S-1027`). On `2026-12-20`, the operator accepted Option `A` across every question. `Atelier` materializes read-only derived SQL AST projection tables atomically inside `atelier.register_revision` from verified canonical `FormaIR` snapshots. Canonical TOML stays the sole source of truth. `B3ZL` adds dual-layer DAG cycle detection (pure Rust `Decide` plus a PG 19 recursive-CTE `CYCLE` guard) and a `b3zl.warp_link` entity with dual `FOREIGN KEY ... PERIOD` (`NO ACTION`) constraints. It also adds Core `pg_trgm` fuzzy search and an isolated Gate 5 `pgvector` seam in `seam_vector`. `crates/forma` expresses all new DDL through generic, domain-agnostic `FormaIR` fields so `LedgerDesk` `FORMA_IR_SHA256` stays unchanged and zero `B3ZL` vocabulary leaks into core crates.

```mermaid
---
title: Wave 6 (M8) Deep B3ZL Domain and Atelier SQL AST Projections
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
    FRM["crates/forma (Generic FormaIR: FKs, Unique, Indexes, Views, DAG Guard)"]
    ATL_MOD["AtelierDomainModule (In-Memory FormaIR Verify + AST Extract)"]
    ATL_PG["atelier Schema (model_revision + Read-Only AST Projection Tables/Views)"]
    B3_DEC["crates/decisions/b3zl (Pure Decide DAG Check + WarpLink)"]
    B3_PG["b3zl Schema (DAG Cycle CTE, warp_link PERIOD FKs, pg_trgm Search)"]
    VEC["seam_vector Schema (Gate 5 Optional pgvector HNSW Seam)"]

    FRM --> ATL_MOD
    FRM --> B3_PG
    ATL_MOD -- "Atomic Commit" --> ATL_PG
    B3_DEC --> B3_PG
    B3_PG -. "Opt-In Gate 5 Reference" .-> VEC
```

Diagram summary: `crates/forma` compiles generic DDL for both `atelier` and `b3zl`. `AtelierDomainModule` extracts verified AST rows and writes read-only projection tables atomically during `register_revision`. `B3ZL` enforces DAG acyclicity across pure `Decide` and PG 19 `Commit`, links scheduled beads with `FOREIGN KEY ... PERIOD`, runs Core `pg_trgm` search, and isolates optional `pgvector` search in `seam_vector`.

## 2. Terms

- **Derived AST Projection:** Read-only relational tables or SQL views in the `atelier` schema populated strictly from verified canonical `FormaIR` snapshots on `model_revision` commit. Avoid: `mutable AST`, `dual source of truth`.
- **Temporal Link:** A `B3ZL` link entity whose `valid_during` range stays constrained inside parent `warp_window` intervals via PG 19 `FOREIGN KEY ... PERIOD` with `NO ACTION`. Avoid: `unconstrained range link`, `soft temporal FK`.
- **Gate 5 Optional Seam:** An opt-in PostgreSQL extension and isolated SQL schema whose removal via `DROP SCHEMA` and `DROP EXTENSION CASCADE` leaves `A1`–`A6` and all core consumer schemas intact. Avoid: `core extension`, `hard dependency`.

## 3. Why

Wave 5 (`0523`, `M7`, `S-1026`) completed the live `Atelier` authoring and `dba-ops migrate apply-atelier` deployment loop, and `0526` (`S-1055`, PR #4) shipped PostgreSQL 19 custom datatypes, `strict_command_receipt_v1`, and `discover_surface()` `TypeCatalog`. Linear Wayfinder Map `S-1027` held two `Not yet specified` areas for `M8`. The first deepens `B3ZL` with cycle detection, `FOREIGN KEY ... PERIOD` links, `0526` custom datatypes, and `pg_trgm`/`pgvector` search. The second adds read-only `Atelier` SQL AST projections for cross-project schema queries. This interview locked every `M8` design seam before authoring acceptance gates and code.

## 4. Locked Decisions

### 4.1. Atelier Derived SQL AST Projection Architecture (Q1)

**Decision:** **Option A — Materialize normalized, read-only derived projection tables (`revision_entity_proj`, `revision_column_proj`, `revision_type_proj`, `revision_operation_proj`) atomically inside `atelier.register_revision` from verified `FormaIR` snapshots. Revoke `INSERT`/`UPDATE`/`DELETE` from gateway and operator roles, and expose cross-project `BEGIN ATOMIC` queries and SQL views.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Normalized read-only derived tables populated atomically in `register_revision` + cross-project views** | good | good | mixed | good |
| B: Compact zero-null AST JSONB extension + PG 19 `JSON_TABLE` views | good | mixed | mixed | mixed |
| C: Asynchronous outbox worker populating derived AST tables out-of-band | mixed | mixed | poor | mixed |

- **Why A won (and weakest axis):** Option A stores flat `NOT NULL` rows under `FORCE RLS` with B-tree indexes across projects and revisions, zero `64 KiB` JSONB ceiling, and immediate read-your-writes. Canonical TOML stays the sole source of truth because only `register_revision` writes immutable projection rows and can deterministically rebuild them from TOML. Its weakest axis is risk because adding four derived tables expands the `atelier` migration surface when AST fields evolve.
- **Why B lost:** Compact JSONB risks hitting the `64 KiB` `runtime.no_null_jsonb_object` ceiling on large multi-entity models and re-parses JSONB on every cross-project scan.
- **Why C lost:** An asynchronous outbox worker breaks read-your-writes after `register_revision` and introduces an extra operational daemon lifecycle.

### 4.2. B3ZL Graph Cycle Detection and Link Integrity (Q2)

**Decision:** **Option A — Enforce dual-layer acyclicity and link integrity. Pure `LinkBeads::decide` checks DAG acyclicity over a gathered tenant edge slice (`A4`). PG 19 `Commit` enforces acyclicity under a per-tenant transaction advisory lock with `WITH RECURSIVE ... CYCLE` on `depends_on`, `blocks`, and `refines`. Symmetric `relates_to` stays allowed alongside bead FKs and a unique edge constraint.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dual-layer enforcement (Pure `Decide` DAG check + PG 19 advisory-locked `WITH RECURSIVE ... CYCLE` guard)** | good | good | good | mixed |
| B: Pure Rust `LinkBeads::decide` graph check only | good | poor | poor | good |
| C: PostgreSQL 19 `BEFORE INSERT` trigger only | mixed | mixed | mixed | good |

- **Why A won (and weakest axis):** Option A satisfies both `A4` pure-decision unit testability and `A1` database-enforced invariants. The transaction-scoped advisory lock closes the TOCTOU race window when two concurrent `link_beads` transactions try to close a cycle (`A -> B` and `B -> A`). Its weakest axis is cost because each `link_beads` call gathers the tenant edge slice and acquires a short per-tenant advisory lock during commit.
- **Why B lost:** Pure Rust checks alone admit concurrent cycle races and allow direct-SQL operators to bypass acyclicity.
- **Why C lost:** Trigger-only enforcement leaves cycle rules untestable inside pure Rust `crates/decisions/b3zl`.

### 4.3. B3ZL FOREIGN KEY PERIOD Temporal Links (Q3)

**Decision:** **Option A — Add a dedicated `b3zl.warp_link` entity (`source_bead_id`, `target_bead_id`, `relation`, `valid_during runtime.bounded_tstzrange`) with dual `FOREIGN KEY ... PERIOD` (`NO ACTION`) constraints referencing `warp_window(bead_id, PERIOD scheduled_during)` for both endpoints, keeping timeless `b3zl.lattice_link` backward-compatible.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dedicated `b3zl.warp_link` entity with dual `FOREIGN KEY ... PERIOD` (`NO ACTION`) constraints** | good | good | good | good |
| B: Single-parent `b3zl.warp_checkpoint` child entity with one `PERIOD` FK | mixed | good | good | good |
| C: Retrofit `valid_during` and `PERIOD` FKs directly onto `b3zl.lattice_link` | poor | mixed | poor | good |

- **Why A won:** Option A is best on every axis. It exercises PG 19 `FOREIGN KEY ... PERIOD` (`NO ACTION`) on two-bead temporal links using existing `crates/forma` codegen (`S-1018`) while keeping Wave 4 and Wave 5 `b3zl.lattice_link` contracts untouched.
- **Why B lost:** A single-bead checkpoint entity models sub-intervals rather than temporal links between scheduled beads.
- **Why C lost:** Retrofitting `valid_during` onto `lattice_link` forces every timeless dependency link to pre-schedule warp windows and breaks existing `link_beads` callers.

### 4.4. B3ZL Core pg_trgm and Optional pgvector Search Seam (Q4)

**Decision:** **Option A — Split Core `pg_trgm` fuzzy search in `b3zl` (`gin_trgm_ops` index on `bead.label` and `b3zl.search_beads`) from an isolated Gate 5 `pgvector` seam. Keep `sql/seams/05_b3zl_vector_seam.sql` in `seam_vector` (`SECURITY INVOKER`, `FORCE RLS`, `hnsw.iterative_scan = relaxed_order`), verified by Gate 4 and Gate 5 `DROP CASCADE` falsifiers in `--lane seams`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Core `pg_trgm` search in `b3zl` + isolated Gate 5 `pgvector` seam in `seam_vector`** | good | good | good | mixed |
| B: Core `pg_trgm` search in `b3zl` only (no `b3zl`-linked `pgvector` seam) | mixed | good | good | good |
| C: Optional `vector` column or table inside `b3zl` schema | good | poor | poor | mixed |

- **Why A won (and weakest axis):** Option A provides trigram fuzzy search on every Core PG 19 deployment using the already-installed Core `pg_trgm` extension (`0331` `q4`). It also proves `B3ZL` semantic search inside `seam_vector` so `DROP SCHEMA seam_vector CASCADE` and `DROP EXTENSION vector CASCADE` leave `b3zl` and `A1`–`A6` intact (`0331` `q6`). Its weakest axis is cost because maintaining a `gin_trgm_ops` index adds minor write overhead on bead mutations and adds a `b3zl` seam test case to `--lane seams`.
- **Why B lost:** Leaving `pgvector` unlinked to `b3zl` leaves semantic bead retrieval unproved.
- **Why C lost:** Placing `vector` objects inside `b3zl` breaks Gate 5 removal containment and `A8` Core image minimality.

### 4.5. Generic FormaIR Compiler Seams and Vocabulary Isolation (Q5)

**Decision:** **Option A — Extend `crates/forma` with generic declarative IR fields (`unique_constraints`, `foreign_keys`, `indexes`, `dag_guard`, `views`, and derived read-only projection hooks). Mark every new optional field with `#[serde(default, skip_serializing_if = "...")]` so `LedgerDesk` `FORMA_IR_SHA256` stays unchanged and all `atelier` and `b3zl` SQL stays compiler-generated.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Generic declarative `FormaIR` extensions + 100% compiler-generated DDL** | good | good | mixed | good |
| B: Minimal `FormaIR` additions + hand-authored SQL side files outside `forma/dist` | mixed | mixed | mixed | good |
| C: Hand-edit `sql/kernel/04_atelier_app.sql` and `05_b3zl_app.sql` after `forma build` | poor | poor | poor | good |

- **Why A won (and weakest axis):** Option A keeps `Forma` as the single deep-module DDL compiler so `Atelier` compiles, lints, and deploys `B3ZL` via `dba-ops migrate apply-atelier` with zero drift. Zero `B3ZL` vocabulary enters `crates/forma`. Its weakest axis is risk because adding optional `FormaIR` fields requires strict `skip_serializing_if` discipline so `LedgerDesk` `FORMA_IR_SHA256` never shifts. `forma check --drift` verifies that invariant mechanically in CI.
- **Why B lost:** Splitting DDL across `forma/dist` and manual side files prevents `Atelier` from deploying full `B3ZL` packages.
- **Why C lost:** Hand-editing generated kernel SQL files fails `forma check --drift`.

## 5. Routine Choices

- **0526 Custom Datatypes Polish and Delivery Governance (`q6` -> Option A):** Tighten the remaining three bare `text` columns in `atelier` (`project_title`, `schema_ident`, `version_label`) with `0526` domains. Type all new M8 fields (`b3zl.search_query`, `atelier.ast_type_kind`, `atelier.ast_operation_kind`) with `0526` domains and enums. Place new inspection and search queries on the `extended` MCP tier so Core MCP stays within `MCP_CORE_TOKEN_CAP <= 4_000`. Track implementation through Linear `S-1027` child tickets and `.unlazy/wave6-m8/GATES.md`.

## 6. Verified Facts

- `crates/forma/src/ir.rs` and `crates/forma/src/codegen_sql/tables.rs` already implement `EntityDef.temporal_foreign_keys`, validating PG 19 `NO ACTION` only (`validate_fk_action`).
- `forma/b3zl/forma.toml` and `forma/b3zl/models/b3zl.toml` already define `bead_label`, `owner_name`, `bead_state`, `relation_kind`, `warp_strand`, `bead_ownership`, and `warp_window` with `temporal_key = (bead_id, scheduled_during WITHOUT OVERLAPS)`.
- `crates/decisions/b3zl/src/lib.rs` currently checks only `source_bead_id == target_bead_id` in `LinkBeads::decide`.
- `forma/atelier/models/atelier.toml` currently uses bare `text` for `model_project.title`, `model_project.target_schema`, and `model_revision.version_label`.
- `crates/bin/gateway/src/registry.rs` (`verify_atelier_revision_forma`) already parses, compiles, and 3VL-lints `FormaIR` in memory before `atelier.register_revision` commits.
- `sql/kernel/01_roles_and_extensions.sql` already installs `pg_trgm` in Core (`0331` `q4`), and `sql/seams/03_pgvector_rls_seam.sql` isolates `pgvector` in `seam_vector` (`0331` `q6`).
- `crates/conformance/tests/wave4_consumer_apps.rs` (`wave4_b3zl_vocabulary_isolation_from_core`) scans `GLOSSARY.md` and `crates/{core-axioms,forma,strata,foundation,surfaces}` for forbidden `B3ZL` terms.

## 7. Risks

- **LedgerDesk `FORMA_IR_SHA256` drift (`q5`):** Adding fields to `FormaIR`, `EntityDef`, or `CommandDef` can shift canonical JSON serialization. Mitigation: annotate every new optional field with `#[serde(default, skip_serializing_if = "...")]` and assert exact `LedgerDesk` digest parity in `forma check --drift`.
- **PostgreSQL 63-byte identifier collisions (`q3`, `q5`):** Generated constraint and index names for dual `FOREIGN KEY ... PERIOD` or composite unique constraints can exceed `NAMEDATALEN - 1`. Mitigation: route all new constraint and index name builders through deterministic SHA-256 suffix truncation (`CODING_STANDARDS.md` §3).
- **MCP Core token budget overflow (`q6`):** Exposing new AST projection or graph traversal queries on the `core` tier could exceed `4,000` tokens. Mitigation: mark all new secondary inspection and search operations `mcp_tier = "extended"` and verify `estimate_mcp_tokens <= 4_000` in CI.
- **Accidental `B3ZL` vocabulary leakage into `crates/forma` (`q5`):** Naming DAG or temporal hooks after `bead` or `lattice` breaks `wave4_b3zl_vocabulary_isolation_from_core`. Mitigation: use strictly neutral graph and AST terms (`dag_guard`, `source_column`, `target_column`, `projection_writers`) in `crates/forma`.
- **Gate 5 `pgvector` seam coupling (`q4`):** Any direct `b3zl` dependency on `seam_vector` breaks Gate 5 removal containment. Mitigation: keep all `vector` DDL in `sql/seams/05_b3zl_vector_seam.sql` and assert `DROP SCHEMA seam_vector CASCADE` leaves `b3zl` and `runtime.contract_metadata` green in `--lane seams`.

## 8. Deferred

- **`Atelier` side-by-side self-upgrade and compatibility or rollback reports (`M8.1`, `S-1037`):** Stays out of scope for `M8`.
- **Multi-standby failover chaos testing and `dba-ops` telemetry dashboards (`M9`, `S-1028`):** Stays out of scope for `M8`.
- **Mutable normalized AST editing in `Atelier`:** Permanently excluded. Canonical TOML `FormaIR` stays the sole source of truth.

## 9. Open Threads

None. All six questions (`q1`–`q6`) settled with explicit operator acceptance on `2026-12-20`.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [PostgreSQL 19 Custom Datatypes Architecture for PGaAF v3](0526-pg19-custom-datatypes-architecture-design.md)
- Next: [GLOSSARY.md Domain Model and ADR Reconciliation Decisions](0528-glossary-and-adr-reconciliation-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
