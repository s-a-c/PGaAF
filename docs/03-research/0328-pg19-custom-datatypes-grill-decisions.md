---
type: research
title: PostgreSQL 19 custom datatypes grill decisions for PGaAF v3
description: Locked q1 through q8 decisions on PG 19 domains, enums, ranges, contract-seam composites, Archify 23-table remediation, ADT codegen, and migration seams.
tags: [research, postgresql, pg19, custom-datatypes, composite, grill, decisions, archify]
timestamp: 2026-12-18
provenance: mixed
status: ratified
related: [docs/0301, docs/0326, docs/0398, docs/0502, docs/0508]
---

# PostgreSQL 19 custom datatypes grill decisions for PGaAF v3

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked decisions](#4-locked-decisions)
  - [4.1. Composite type placement boundary (q1)](#41-composite-type-placement-boundary-q1)
  - [4.2. Schema remediation scope across the 23 Archify tables (q2)](#42-schema-remediation-scope-across-the-23-archify-tables-q2)
  - [4.3. Functional programming and ADT codegen depth (q3)](#43-functional-programming-and-adt-codegen-depth-q3)
  - [4.4. Canonical SHA-256 kernel domain (q4)](#44-canonical-sha-256-kernel-domain-q4)
  - [4.5. Meta-circular pg_type discovery under the Core MCP token budget (q5)](#45-meta-circular-pg_type-discovery-under-the-core-mcp-token-budget-q5)
  - [4.6. Contract-Seam Composite runtime.command_receipt and OID cache hygiene (q6)](#46-contract-seam-composite-runtimecommand_receipt-and-oid-cache-hygiene-q6)
  - [4.7. Enum evolution and SQLSTATE 55P04 migration ordering (q7)](#47-enum-evolution-and-sqlstate-55p04-migration-ordering-q7)
  - [4.8. Zero-sentinel absence modeling under A3 (q8)](#48-zero-sentinel-absence-modeling-under-a3-q8)
- [5. Routine choices](#5-routine-choices)
- [6. Verified facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open threads](#9-open-threads)

</details>

---

## 1. Summary

This record locks all eight durable decisions (`q1` through `q8`) from the interactive `/grill-with-ui` session grounded in [0326-pg19-custom-datatypes-research.md](0326-pg19-custom-datatypes-research.md) and the Archify 23-table schema audit (`HEAD f275fdc`). PGaAF v3 keeps stored table columns flat using `CREATE DOMAIN`, `CREATE TYPE ... AS ENUM`, and `tstzrange`, while restricting `CREATE TYPE ... AS (...)` strictly to **Contract-Seam Composites**. Both `FormaIR` apps (`desk`, `atelier`, `b3zl`) and the `runtime` kernel remediate together. `runtime.sha256_bytes` (`bytea` domain, `36 B`) unifies four divergent digest formats, and `runtime.no_null_jsonb_object` (`IS JSON OBJECT`) backs tagged-union Rust ADTs. `discover_surface()` emits scoped `pg_type` metadata into `foundation::TypeCatalog`. `runtime.command_receipt` replaces untyped `jsonb` commit returns alongside `client.clear_type_cache()`, `01_types.sql` commits before tables and routines to prevent `SQLSTATE 55P04`, and 1:1 `NOT NULL` companion tables eliminate empty-string sentinels under `A3`.

```mermaid
---
title: Locked PG 19 Custom Datatypes Architecture Across PGaAF v3 (q1-q8)
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#89b4fa"
    primaryTextColor: "#1e1e2e"
    primaryBorderColor: "#74c7ec"
    lineColor: "#74c7ec"
    secondaryColor: "#cba6f7"
    secondaryTextColor: "#1e1e2e"
    secondaryBorderColor: "#b4befe"
    tertiaryColor: "#94e2d5"
    tertiaryTextColor: "#1e1e2e"
    tertiaryBorderColor: "#89dceb"
    mainBkg: "#89b4fa"
    secondBkg: "#cba6f7"
    tertiaryBkg: "#94e2d5"
    textColor: "#cdd6f4"
    nodeBorder: "#74c7ec"
    clusterBkg: "#313244"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart TB
    IR["FormaIR::FormaTypeRef<br/>[enums] + structured [domains]"] --> T1["01_types.sql (Pre-Commit Tx, q7)<br/>CREATE TYPE AS ENUM / DOMAIN / Composite"]
    IR --> RS["Generated Rust (q3)<br/>enum + TryFrom newtypes + ADTs"]
    T1 --> TBL["Stored Tables (q1, q2, q4, q8)<br/>Flat Domains (0 B), Enums (4 B),<br/>sha256_bytes (36 B), 1:1 Companion Tables"]
    T1 --> RPC["Contract-Seam Composites (q1, q6)<br/>RETURNS runtime.command_receipt<br/>+ no_null_jsonb_object"]
    TBL --> CAT["discover_surface() Scoped pg_type (q5)"]
    RPC --> STR["crates/strata<br/>ToSql/FromSql + clear_type_cache()"]
    CAT --> FND["foundation::TypeCatalog<br/>(<= 4,000-token Core MCP)"]
```

Diagram summary: `FormaTypeRef` drives pre-committed `01_types.sql` DDL and generated Rust ADTs. Stored tables stay flat with 0-byte domains, 4-byte enums, `sha256_bytes`, and 1:1 companion tables. Composites stay at routine seams while `discover_surface()` projects scoped `pg_type` metadata into `foundation::TypeCatalog`.

## 2. Terms

- **Null-Impossible Domain:** A domain attribute that forbids `NULL` at both type and column level so absence projects explicitly through typed Rust wrappers. Avoid: `nullable core column`.
- **Sidecar Migration Table:** A 1:1 primary-keyed `NOT NULL` table in `migration_staging` used to backfill new attributes without introducing nullable domain columns. Avoid: `nullable staging column`.
- **Contract-Seam Composite:** A PostgreSQL 19 `CREATE TYPE AS (...)` composite used strictly at SQL routine, `DecisionSlice`, and wire seams rather than stored table columns. Avoid: `stored struct column`.
- **FormaTypeRef:** The unified type-resolution enum in `crates/forma` (`Builtin | Domain | Enum`) that verifies built-in types, domains, and enums against one declared type table (with `Contract-Seam Composites` remaining kernel-owned). Avoid: `raw type string`.
- **Surface Discovery Envelope:** The versioned JSON document returned by `runtime.discover_surface()` containing operations, referenced `pg_type` metadata, derived projections, and error mappings. Avoid: `OpenAPI dump`.
- **Baseline Acceptance:** A recorded Archify static-analysis baseline entry with an explicit reason for an intentional structural signal. Avoid: `ignored warning`.

## 3. Why

PGaAF v3 runs on server-only PostgreSQL 19.0 and a strict 19-crate Rust workspace governed by `archify.config.json`. Across the 7 schemas and 23 physical tables audited by Archify, only `runtime` defined 4 hand-authored enums and `Forma` emitted only 5 text domains. `codegen_rust.rs` mapped every domain and `tstzrange` to `String`. Five tables stored SHA-256 digests in 4 incompatible types, and 6 PL/pgSQL templates returned untyped `jsonb` receipts with an `'attempt_id'` sentinel. Locking `q1` through `q8` defines one consistent PG 19 and Rust type architecture before formal EGM synthesis and implementation.

## 4. Locked decisions

### 4.1. Composite type placement boundary (q1)

**Decision:** **Option A — Contract-seam only: flat domains, enums, and ranges on stored tables, with composites strictly at SQL routine, `DecisionSlice`, and wire seams.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Contract-seam only (flat tables, composites at seams)** | good | good | good | good |
| B: Stored composite columns with `num_nulls = 0` domain + expression indexes | mixed | mixed | poor | poor |
| C: Ban composite types everywhere | mixed | good | good | good |

- **Why A won:** Best on every axis (`92%` confidence). Flat columns keep 0-byte domains, 4-byte enums, full per-field `pg_stats`, and safe `A3` **Sidecar Migration Tables**, while **Contract-Seam Composites** give typed `BEGIN ATOMIC` and `plpgsql_check` contracts with zero on-disk bloat.
- **Why B lost:** Live PG 19.0 probes proved `+24 B/row` (`+64.4%` heap bloat), 20x planner selectivity underestimation without expression indexes, `0A000` lockout on `ALTER ATTRIBUTE TYPE CASCADE`, and silent `NULL` leakage on `ADD ATTRIBUTE`.
- **Why C lost:** Banning transient composites forfeits static `plpgsql_check` and `pg_catalog` verification on multi-field SQL routine contracts with zero storage gain.

### 4.2. Schema remediation scope across the 23 Archify tables (q2)

**Decision:** **Option A — Unified rollout: extend `FormaIR` + generated apps (`desk`, `atelier`, `b3zl`) and remediate `runtime` kernel (canonical SHA-256 domain, finite-state enums, `surface_kind[]` domain).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Unified rollout (`FormaIR` apps + `runtime` kernel)** | good | good | mixed | good |
| B: Phased rollout (`FormaIR` apps first, `runtime` frozen until Wave 2) | mixed | mixed | good | good |
| C: App-only permanent split | poor | poor | good | good |

- **Why A won (and weakest axis):** Unified rollout (`68%` confidence) ends the 4-way SHA-256 split and removes the `char(64)` `btrim()` workaround in `crates/strata`. It also lets `discover_surface()` project `runtime` and app types through one catalog seam. Its weakest axis is `risk`: coordinating `02_runtime_schema.sql` with Tier 1 and Tier 2 conformance fixtures creates a wider diff, though reversible before production data lands.
- **Why B lost:** Freezing `runtime` preserves the `char(64)` `btrim()` workaround and splits `discover_surface()` between `text[]` and `enum` conventions.
- **Why C lost:** Leaving `runtime` kernel tables permanently untyped retains `A1` holes on `subscription_tier`, `app_instances.status`, and `surface_visibility`.

### 4.3. Functional programming and ADT codegen depth (q3)

**Decision:** **Option A — Full ADT stack: `FormaIR` enums + validated domain newtypes + `core_axioms::PgTstzRange` + tagged-union event and outbox Rust ADTs backed by `runtime.no_null_jsonb_object`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Full ADT stack with `runtime.no_null_jsonb_object`** | good | good | mixed | good |
| B: Core value types only (leave `jsonb` payloads raw) | good | mixed | good | good |
| C: Pure relational subtype tables per event variant | poor | good | poor | poor |

- **Why A won (and weakest axis):** Full ADT stack (`74%` confidence) closes the `A3` nested-null JSONB gap using PG 19 `IS JSON OBJECT` domains with zero storage overhead. It also gives `crates/decisions/*` exhaustive Rust pattern matching. Its weakest axis is `risk`: existing test fixtures that emit raw `null` keys inside JSONB payloads will fail until cleaned up.
- **Why B lost:** Leaving `*_fact.payload` and `runtime.outbox.payload_json` as raw `jsonb` leaves append-only payloads outside `A3` null enforcement.
- **Why C lost:** Creating relational subtype tables per event variant multiplies physical table count and adds join overhead to every ledger replay.

### 4.4. Canonical SHA-256 kernel domain (q4)

**Decision:** **Option A — `runtime.sha256_bytes` (`CREATE DOMAIN ... AS bytea NOT NULL CHECK (octet_length(VALUE) = 32)`): `36 B` on disk, zero case or padding ambiguity, lowercase hex rendered at the Rust wire seam.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `runtime.sha256_bytes` (`bytea`, `36 B`)** | mixed | good | good | good |
| B: `runtime.sha256_hex` (`text`, `68 B`) | good | good | good | mixed |
| C: Keep both binary and hex domains | mixed | mixed | mixed | mixed |

- **Why A won (and weakest axis):** `runtime.sha256_bytes` (`64%` confidence) cuts digest storage by `47%` (`36 B` vs `68 B`), removes hex case ambiguity at `A1`, and matches `DecisionContext.request_sha256: [u8; 32]` directly. Its weakest axis is `ux`: operators running ad-hoc `psql` queries must wrap the column in `encode(col, 'hex')`.
- **Why B lost:** Storing 64-character hex text nearly doubles on-disk digest width (`68 B` vs `36 B`).
- **Why C lost:** Keeping two SHA-256 domains perpetuates conversion glue between `runtime` and `atelier`.

### 4.5. Meta-circular pg_type discovery under the Core MCP token budget (q5)

**Decision:** **Option A — Scoped referenced-types map: emit structured `arg_specs` plus only the `pg_type` entries referenced by the returned authorized operations, projected through `foundation::TypeCatalog`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Scoped referenced-types map -> `foundation::TypeCatalog`** | good | good | good | good |
| B: Full schema type catalog on every `discover_surface()` call | good | good | mixed | poor |
| C: Keep string parsing and hardcode lists in `foundation` | poor | poor | poor | good |

- **Why A won:** Best on every axis (`88%` confidence). Scoping `types` strictly to referenced authorized operations satisfies `A5` live discovery and auto-emits OpenAPI and MCP `enum` schemas via `foundation` (`COUP-b489c54c6a81`). It also protects the `<= 4,000`-token Core MCP Tier budget.
- **Why B lost:** Returning every schema type on every discovery call inflates Core MCP payloads and risks breaching the `4,000`-token cap.
- **Why C lost:** Keeping `pg_get_function_identity_arguments()` string-splitting preserves fragile parsing across 5 Leaf Surface Crates and violates `A5`.

### 4.6. Contract-Seam Composite runtime.command_receipt and OID cache hygiene (q6)

**Decision:** **Option A — Adopt `runtime.command_receipt` now across all 6 generated `Commit` templates + move `attempt_id` to a `NOT NULL` column + wire `client.clear_type_cache()` in `crates/strata`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Full `runtime.command_receipt` cutover + `clear_type_cache()`** | good | good | mixed | good |
| B: `attempt_id` column now, defer composite return | mixed | mixed | good | good |
| C: Keep untyped `RETURNS jsonb` and JSONB `attempt_id` sentinel | poor | poor | poor | good |

- **Why A won (and weakest axis):** Full cutover (`72%` confidence) puts every receipt field under `plpgsql_check` and `pg_catalog` verification and removes the `'attempt_id'` JSONB sentinel. It also satisfies Rejection Gate 3 and exercises `strata` OID-cache invalidation early. Its weakest axis is `risk`: all 6 codegen templates and gateway decoders cut over together, and `crates/strata` must clear cached OIDs reliably after type DDL.
- **Why B lost:** Deferring `runtime.command_receipt` leaves receipt keys inconsistent (`work_item_id`, `reservation_id`, `public_id`) and invisible to `plpgsql_check`.
- **Why C lost:** Keeping the temporary `'attempt_id'` sentinel inside `receipt_json` leaves concurrency replay logic buried in untyped JSONB mutations.

### 4.7. Enum evolution and SQLSTATE 55P04 migration ordering (q7)

**Decision:** **Option A — Dedicated pre-commit enum and type transaction unit (`01_types.sql`) for additive `ADD VALUE`, plus shadow-type swap via `Sidecar Migration Table` for removals.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pre-commit `01_types.sql` unit + shadow-type swap for removals** | good | good | good | good |
| B: Single-transaction DDL with manual operator splitting on `55P04` | poor | mixed | poor | good |
| C: Lookup tables with foreign keys instead of PG 19 enums | mixed | mixed | good | mixed |

- **Why A won:** Best on every axis (`86%` confidence). Committing `01_types.sql` before `02_tables_rls.sql` and `03_routines_metadata.sql` prevents `SQLSTATE 55P04` mechanically inside `dba-ops migrate apply` while keeping 4-byte OID storage and exhaustive Rust `enum` codegen.
- **Why B lost:** Leaving enum DDL inside the same transaction as routines causes avoidable `55P04` failures during additive migrations.
- **Why C lost:** Replacing enums with lookup tables adds join overhead, extra RLS policies, and loses native `pg_enum` meta-circular discovery.

### 4.8. Zero-sentinel absence modeling under A3 (q8)

**Decision:** **Option A — 1:1 `NOT NULL` pointer and companion tables (such as `atelier.model_project_latest_revision` and optional assignment tables) where absence is zero rows, projecting to Rust `Option<T>` with zero sentinels.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: 1:1 `NOT NULL` companion tables (zero sentinels)** | mixed | good | good | good |
| B: All-zero 32-byte digest sentinel and `''` text sentinels | good | poor | mixed | good |
| C: `A3` allowlist permitting nullable pointer columns | good | poor | poor | good |

- **Why A won (and weakest axis):** 1:1 `NOT NULL` companion tables (`76%` confidence) preserve `A3` (`100% attnotnull = true`, zero allowlists) without magic zero-byte or empty-string sentinels leaking into Rust domain logic. Its weakest axis is `ux`: queries reading optional latest revision or assignment must join the 1:1 companion table.
- **Why B lost:** Magic all-zero digests and empty strings reintroduce implicit null semantics that fail silently when callers forget sentinel guards.
- **Why C lost:** Adding an `A3` nullable-column allowlist weakens the catalog falsifier ratified in [0502](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) §4.1.

## 5. Routine choices

- **Archify CI layer compliance:** Keep `core_axioms` dependency-free (`archify.config.json` `allow: []`) so `Sha256Digest` and `PgTstzRange` share cleanly across `forma`, `strata`, `decisions/*`, and `foundation` with zero new crate edges.
- **Execution order:** Implement `FormaTypeRef`, `FormaIR` enums, and domain newtypes first. Then add `runtime.sha256_bytes`, `PgTstzRange`, and 1:1 companion tables, followed by `discover_surface()` `TypeCatalog` and `runtime.command_receipt` with `client.clear_type_cache()`.

## 6. Verified facts

- Local `PostgreSQL 19.0 (Homebrew)` (`127.0.0.1:5432`) live-verified all 7 probes in [0326-pg19-custom-datatypes-research.md](0326-pg19-custom-datatypes-research.md) §7. Probes measured `+24 B/row` composite heap tax, 20x planner underestimation, `ADD ATTRIBUTE` `NULL` leaks, `0A000` on `CASCADE`, `55P04` on enum reuse, and `IS JSON OBJECT` on domains.
- Archify ERD (`HEAD f275fdc`) verified 7 schemas, 23 tables, 184 `NOT NULL` columns, 4 hand-authored `runtime` enums, 5 `Forma` text domains, 1 `pgvector` type, and 0 composite types.

## 7. Risks

- **OID cache staleness in `crates/strata` (`q6`):** `deadpool-postgres` `RecyclingMethod::Clean` does not clear `tokio_postgres::Client`'s in-memory custom-type OID cache. Mitigation: call `client.clear_type_cache()` (or rotate the pool) after type DDL and test live DDL reload in Tier 1 conformance.
- **JSONB fixture cleanup (`q3`):** Enforcing `runtime.no_null_jsonb_object` will reject any test payload containing nested JSON `null`. Mitigation: audit existing conformance fixtures in the same PR before flipping the domain constraint.
- **Core MCP token budget (`q5`):** Large custom-type graphs could grow `discover_surface()` payloads. Mitigation: scope `types` strictly to referenced authorized operations and keep the existing `<= 4,000`-token conformance assertion blocking in CI.

## 8. Deferred

None. All eight branches (`q1` through `q8`) settled in this session.

## 9. Open threads

None. Next stage is the 7-lens EGM Goldfish stress-test (`build/egm_artefacts/concepts_brief.md`) over these locked decisions.
