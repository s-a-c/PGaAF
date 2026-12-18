# PostgreSQL 19 Custom Datatypes Architecture for PGaAF v3

* **Author:** s-a-c
* **Status:** Draft
* **Date:** 2026-12-18

---

## Overview

PGaAF (PostgreSQL-as-Application-Framework) v3 runs on server-only PostgreSQL 19.0 and a 19-crate Rust 2024 workspace. Eight axioms (`A1` through `A8`) and the five-gate Rejection Gate in [0502-axiom-core-rejection-gate-and-workspace-dag.md](../../docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) govern every crate and schema. `archify.config.json` enforces an 8-layer crate DAG where `pgaaf_core_axioms` has zero internal dependencies, `pgaaf_strata` is the sole runtime PostgreSQL driver owner, and `pgaaf_foundation` plus `crates/surfaces/*` carry zero database drivers.

This design defines one unified PostgreSQL 19.0 and Rust custom-datatype architecture across all seven PGaAF schemas (`runtime`, `desk`, `migration_staging`, `atelier`, `b3zl`, `seam_vector`, and `seam_partman`). Physical tables stay flat using 0-byte `CREATE DOMAIN` newtypes, 4-byte `CREATE TYPE ... AS ENUM` finite states, `runtime.sha256_bytes` (`36 B`), `runtime.bounded_tstzrange`, and existing `SidecarConvergence::VerticalExtension` permanent 1:1 `NOT NULL` tables. Composite types (`CREATE TYPE ... AS (...)`) stay at SQL routine and wire seams only (`runtime.command_receipt_v1`).

## The Problem

The Archify schema audit at `HEAD f275fdc` (7 schemas, 23 physical tables, 184 `NOT NULL` columns) and live PostgreSQL 19.0 probes ([0326-pg19-custom-datatypes-research.md](../../docs/03-research/0326-pg19-custom-datatypes-research.md)) exposed five systemic type-consistency gaps:

1. **Stringly-typed Rust erasure and duplicated validators:** `crates/forma/src/codegen_rust.rs` maps every domain and `tstzrange` to `String`. Each pure decision crate (`crates/decisions/{ledgerdesk,atelier,b3zl}`) must hand-duplicate allowlists, slug regexes, and `.trim().is_empty()` range guards, while six finite-state table columns remain unconstrained `text` in PostgreSQL 19.0.
2. **Four incompatible SHA-256 encodings across five tables:** `runtime.command_idempotency.request_sha256` uses `bytea`, `runtime.schema_migrations.package_sha256` uses `char(64)` (forcing `pg_catalog.btrim()` workarounds in `pgaaf_strata` and `tier1_axioms.rs`), `atelier.model_revision.forma_ir_sha256` uses `atelier.sha256_hex`, and `atelier.model_project.latest_ir_sha256` plus `seam_partman.audit_fact.payload_hash` use unconstrained `text`.
3. **Empty-string sentinels and nested JSONB nulls bypassing `A3`:** `atelier.model_project.latest_ir_sha256`, `desk.work_item.assignee`, and `b3zl.bead.owner` encode absence with `''` sentinels. Append-only fact ledgers (`*_fact.payload`) and `runtime.outbox.payload_json` store raw `jsonb` that admits nested JSON `null` values.
4. **Untyped command receipts and string-split surface discovery:** All six `CommandKind` PL/pgSQL commit templates return untyped `jsonb` with inconsistent keys (`work_item_id`, `reservation_id`, `public_id`). Four of those six write a temporary `'attempt_id'` sentinel into `receipt_json`. Meanwhile, `runtime.discover_surface()` flattens routine parameters via `pg_get_function_identity_arguments()`. That forces `pgaaf_foundation` and five Leaf Surface Crates to string-split SQL parameter text and flatten custom types to `"string"`.
5. **Hidden PostgreSQL 19.0 composite and migration hazards:** Live probes proved stored composite columns add `+24 B/row` (`+64.4%` heap bloat) and trigger 20x planner selectivity underestimation without expression indexes. Stored composites also fail with `0A000` on `ALTER ATTRIBUTE TYPE CASCADE` and silently insert `NULL` into `NOT NULL` domain attributes on `ALTER TYPE ... ADD ATTRIBUTE`. Adding enum labels in the same transaction as routines fails with `SQLSTATE 55P04`, and `deadpool-postgres` `RecyclingMethod::Clean` does not clear `tokio_postgres::Client` OID or prepared-statement caches.

## Goals

* **Enforce database-first relational and null safety (`A1`, `A3`):** Replace all six unconstrained `text` finite-state columns with PG 19 enums and unify all five SHA-256 columns on `runtime.sha256_bytes` (`36 B`). Enforce canonical `[)` `runtime.bounded_tstzrange`, enforce `runtime.no_null_jsonb_object` (`64 KiB` / depth-8 cap), and replace `''` sentinels using `SidecarConvergence::VerticalExtension` 1:1 `NOT NULL` tables.
* **Keep physical storage flat and fast:** Pass a Tier 1 catalog falsifier across all non-system schemas. Assert zero physical table columns (`relkind IN ('r', 'p')`) use `typtype = 'c'`, domain-over-composite, or composite arrays.
* **Deliver single-source functional programming across PG 19 and Rust (`A4`, `A7`):** Compile a 4-constraint `FormaTypeRef` algebra plus `[enums]` into PG 19 DDL, Rust ADTs, and JSON facets. Confine `postgres-types` to `pgaaf_strata` and `pgaaf-conformance`, enforced by `deny.toml` and `archify.config.json`.
* **Type the command-commit and discovery seams (`A5`):** Cut over all six `CommandKind` commit templates to immutable **Contract-Seam Composite** `runtime.command_receipt_v1` plus flat `attempt_id uuid NOT NULL`. Emit deduplicated referenced-types `$defs` from `runtime.discover_surface()` into `pgaaf_foundation::TypeCatalog` within `MCP_CORE_TOKEN_CAP = 4_000`.
* **Guarantee zero-downtime migration and pool cache hygiene:** Execute idempotent `01_types.sql` in Tx 1 under a session-scoped `dba-ops` advisory lock. Hide orphan `pg_enum` labels on Tx 2 rollback, and invalidate OID plus statement caches across `primary_pool` and `standby_pool` without reconnect storms.

## Non-Goals

* **Stored composite columns on physical tables:** Permanently prohibited by `0328` §4.1 and enforced in Tier 1 CI.
* **Custom C base types (`CREATE TYPE` with C I/O functions):** Rejected by Rejection Gate 3, `A2` (`NOSUPERUSER`), and `A8` (single-toolchain Rust and PG 19 boundary).
* **Dynamic `Atelier` binary wire codecs:** Deferred until `crates/bin/gateway` adds dynamic `DomainRegistry` dispatch for runtime-deployed `Atelier` apps (`0329` §4.5).
* **Kernel hex wrapper functions (`runtime.sha256_to_hex`/`from_hex`):** Excluded under Gate 3 minimality in favor of built-in `pg_catalog.encode`/`decode` (`0329` §4.6).
* **Per-event relational subtype tables and reverted PG 19 Beta 4 features:** Excluded by `0328` §4.3 and `0307` §2.2 (`SQL/PGQ`, `FOR PORTION OF`, `MERGE/SPLIT PARTITIONS`, `pg_get_*_ddl()`, online checksum toggling).

## Open Questions

None. All 14 architectural decisions (`0328` `q1`–`q8` and `0329` `q1`–`q6`) are locked. Exact SQL definitions, wire traits, file allowlists, and verification benchmarks are specified in the Technical Plan and Detailed Implementation Plan sections below.

## Critical User Journeys (CUJs)

### CUJ 1: Domain Author Evolves Enum and Domain Types Without SQLSTATE 55P04 or Duplicated Validators

* **Given:** A developer defines a new enum label and a constrained domain attribute in a `Forma` model (`desk`, `atelier`, or `b3zl`) and runs `forma build` followed by `dba-ops migrate apply`.
* **When:** `pgaaf_forma` compiles `FormaIR` through `FormaTypeRef` and `dba-ops` applies the generated package against PostgreSQL 19.0.
* **Then:** `pgaaf_forma` emits an idempotent `01_types.sql` plus generated Rust `enum` and `TryFrom` newtype modules with zero duplicated validator code in `crates/decisions/*`. `dba-ops` holds a session-scoped `pg_advisory_lock`, commits `01_types.sql` in Tx 1, applies tables and routines in Tx 2 with zero `SQLSTATE 55P04` errors, and updates `schema_type_epoch`. If Tx 2 rolls back, `discover_surface()` hides any newly committed `pg_enum` label until `runtime.contract_metadata` commits.

### CUJ 2: Gateway Executes and Replays Idempotent Commands via Typed Contract-Seam Receipts

* **Given:** A client submits an idempotent command (`create_work_item`, `assign_work_item`, or `reserve_slot`) to `crates/bin/gateway` backed by pooled `pgaaf_strata` primary and standby connections.
* **When:** `crates/decisions/*` evaluates the typed `DecisionSlice` and `pgaaf_strata` invokes the generated PG 19 `Commit` routine over `PgWire<T>` binary codecs.
* **Then:** PostgreSQL 19.0 stores flat `NOT NULL` columns in `runtime.command_idempotency` (including `attempt_id uuid NOT NULL`) and returns `runtime.command_receipt_v1` verified statically by `plpgsql_check`. A duplicate retry returns the identical receipt with `replayed = true` and zero dead tuples. After a type migration, pooled connections lazily flush both OID and `StatementCache` entries on recycle (with one bounded pre-execution `0A000` retry), preventing stale-plan failures.

### CUJ 3: Surface and Core MCP Clients Discover Live Custom Type Constraints Within 4,000 Tokens

* **Given:** An authenticated CLI, HTTP/OpenAPI, Web, TUI, or MCP client calls `runtime.discover_surface()` under `FORCE RLS`.
* **When:** PostgreSQL 19.0 joins `pg_type`, `pg_enum`, `pg_range`, and parity-checked `runtime.contract_metadata` facets for the caller's authorized operations.
* **Then:** `pgaaf_foundation::TypeCatalog` projects deduplicated `$defs` JSON Schema (`enum`, `minLength`, `maxLength`, `pattern`, `minimum`, `maximum`) to all five Leaf Surface Crates without SQL string splitting, and the Core MCP Tier discovery response passes `pgaaf_foundation::estimate_mcp_tokens <= 4_000`.


---

## Technical Plan (Architecture)

```mermaid
---
title: PG 19 Custom Datatypes Data Flow and Crate Seams (Step 3 Architecture)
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
    fontSize: 15px
---
flowchart TB
    IR["pgaaf_forma::FormaTypeRef<br/>4-op app domains + [enums]"] --> T1["01_types.sql (Tx 1, Session Lock)<br/>Idempotent ENUM + DOMAIN DDL"]
    IR --> T2["02_tables_rls + 03_routines (Tx 2)<br/>Flat Tables + VerticalExtension + Facets"]
    IR --> GEN["Generated Rust ADTs<br/>crates/decisions/*/src/generated/mod.rs"]
    T1 --> PG["PostgreSQL 19.0 Kernel<br/>sha256_bytes, bounded_tstzrange,<br/>no_null_jsonb_object, command_receipt_v1"]
    T2 --> PG
    PG --> DISC["runtime.discover_surface()<br/>pg_type + active pg_enum + facets"]
    DISC --> FND["pgaaf_foundation::TypeCatalog<br/>Deduplicated $defs (<= 4,000 tokens)"]
    FND --> SURF["Leaf Surface Crates (Zero PG Drivers)<br/>cli, http, mcp, web, tui, a2ui, rex, slint"]
    PG <--> STR["pgaaf_strata::PgWire&lt;T&gt;<br/>primary + standby pools + PolicyEpochCoordinator"]
    AX["pgaaf_core_axioms (Zero Deps)<br/>Sha256Digest, PgTstzRange, CommandReceiptV1"] --> STR
    AX --> GEN
    AX --> FND
```

### 1. PostgreSQL 19.0 Kernel and Domain Type Contracts

All physical tables across `runtime`, `desk`, `atelier`, `b3zl`, `migration_staging`, `seam_vector`, and `seam_partman` keep flat scalar, domain, enum, or range columns. Kernel types live in `sql/kernel/02_runtime_schema.sql`:

* **`runtime.sha256_bytes` (`36 B`):** `CREATE DOMAIN runtime.sha256_bytes AS bytea NOT NULL CHECK (pg_catalog.octet_length(VALUE) = 32);`. Replaces `char(64)` (`runtime.schema_migrations.package_sha256`), `atelier.sha256_hex`, bare `text` (`atelier.model_project.latest_ir_sha256`, `seam_partman.audit_fact.payload_hash`), and raw `bytea` (`runtime.command_idempotency.request_sha256`). Ad-hoc SQL and JSON projections use built-in `pg_catalog.encode(col, 'hex')` and `pg_catalog.decode(hex, 'hex')`.
* **`runtime.bounded_tstzrange` (`25 B`):** `CREATE DOMAIN runtime.bounded_tstzrange AS tstzrange NOT NULL CHECK (NOT pg_catalog.isempty(VALUE) AND NOT pg_catalog.lower_inf(VALUE) AND NOT pg_catalog.upper_inf(VALUE) AND pg_catalog.lower_inc(VALUE) AND NOT pg_catalog.upper_inc(VALUE));`. Enforces canonical finite half-open `[start, end)` bounds so JSON `{"start","end"}` is lossless.
* **`runtime.no_null_jsonb_object`:** `CREATE DOMAIN runtime.no_null_jsonb_object AS jsonb NOT NULL CHECK (VALUE IS JSON OBJECT AND NOT pg_catalog.jsonb_path_exists(VALUE, '$.** ? (@ == null)'));`. Enforces `A3` nested-null prohibition across `*_fact.payload`, `runtime.outbox.payload_json`, and `runtime.command_idempotency.detail`, paired with a `64 KiB` / depth-8 ingress cap.
* **Kernel finite-state enums and non-null arrays:** Define `runtime.surface_kind` (`cli`, `http`, `mcp`, `web`, `tui`, `desktop-slint`, `a2ui`, `rex`), `runtime.surface_visibility_list` (`DOMAIN AS runtime.surface_kind[] NOT NULL CHECK (pg_catalog.cardinality(VALUE) > 0 AND pg_catalog.array_position(VALUE, NULL) IS NULL)`), `runtime.no_null_ident_array` (`DOMAIN AS text[] NOT NULL CHECK (pg_catalog.array_position(VALUE, NULL) IS NULL)`), `runtime.subscription_tier`, `runtime.instance_status`, and `runtime.surface_tier`.

### 2. Contract-Seam Composite `runtime.command_receipt_v1` and Flat Idempotency

Generated `Commit` routines return one immutable **Contract-Seam Composite** while storing idempotency rows flat:

```sql
CREATE TYPE runtime.command_receipt_v1 AS (
    public_id  uuid,
    ledger_seq bigint,
    replayed   boolean,
    detail     runtime.no_null_jsonb_object
);

CREATE DOMAIN runtime.strict_command_receipt_v1 AS runtime.command_receipt_v1
    NOT NULL
    CHECK (pg_catalog.num_nulls(
        (VALUE).public_id,
        (VALUE).ledger_seq,
        (VALUE).replayed,
        (VALUE).detail
    ) = 0);
```

* `runtime.command_idempotency` stores flat `NOT NULL` columns: `attempt_id uuid NOT NULL`, `public_id uuid NOT NULL`, `ledger_seq bigint NOT NULL`, and `detail runtime.no_null_jsonb_object NOT NULL` (replacing `receipt_json jsonb` and removing the temporary `'attempt_id'` sentinel from 4 of 6 templates).
* Generated PL/pgSQL routines never declare uninitialized `runtime.strict_command_receipt_v1` local variables (which throw `23502` on block entry). They construct and return `ROW(v_public_id, v_ledger_seq, v_replayed, v_detail)::runtime.strict_command_receipt_v1`.
* Any future breaking envelope change introduces `runtime.command_receipt_v2` with dual-published `_v1`/`_v2` routines before updating `runtime.contract_metadata.proc_oid` and dropping `_v1`, avoiding `SQLSTATE 42P13` and `2BP01`.

### 3. Unified `VerticalExtension` Tables and `linter.rs` Exemption

Optional 1:1 attributes (`atelier.model_project_latest_revision`, `desk.work_item_assignment`, `b3zl.bead_ownership`) reuse `FormaIR`'s existing `SidecarConvergence::VerticalExtension` permanent tables in the owning domain schema:

* Each extension table uses the parent's composite `(tenant_id, app_instance_id, id)` primary key with `ON DELETE RESTRICT` foreign key and auto-generated parent-identical `ENABLE` + `FORCE ROW LEVEL SECURITY` policies.
* `crates/forma/src/linter.rs` (`walk_table_with_joins`) exempts `LEFT JOIN` targets declared as permanent `VerticalExtension` tables in the active `FormaIR`, while keeping `OuterJoinForbidden` active for all `migration_staging` **Sidecar Migration Tables** and undeclared joins.
* A Tier 1 CI falsifier compares `pg_policies` expressions between every parent table and its `VerticalExtension` tables to prevent silent `Option::None` fail-open on policy drift.

### 4. Minimal `FormaTypeRef` Algebra and Two-Transaction `01_types.sql`

* `FormaTypeRef` replaces the split `ColumnDef.pg_type`/`domain` strings and `is_bare_pg_type()` checks with one resolved enum (`Builtin | Domain | Enum | Composite | Range`).
* App-authored `[domains]` support a closed 4-constraint algebra (`min_len`, `max_len`, `ascii_pattern`, `int_range`) plus `[enums]`, reusing existing `sqlparser = "0.53"` in `crates/forma`. Length bounds use Unicode scalar counts (`pg_catalog.char_length` / Rust `.chars().count()`), and `ascii_pattern` enforces an anchored ASCII-safe regex subset with no backreferences or lookaround for PG/Rust/ECMA-262 parity.
* `pgaaf_forma` emits idempotent `01_types.sql` (`ALTER TYPE ... ADD VALUE IF NOT EXISTS` and `pg_type`-guarded `DO` blocks) separated from `bundle_core_sql()` single-transaction `batch_execute()`.
* `crates/bin/dba-ops` replaces `pg_advisory_xact_lock` with session-scoped `pg_advisory_lock` / `pg_advisory_unlock` (released in an explicit cleanup guard), commits `01_types.sql` in Tx 1, applies `02_tables_rls.sql` + `03_routines_metadata.sql` in Tx 2, and bumps `runtime.schema_type_epoch`. Enum value removals use a shadow-type swap via **Sidecar Migration Table**.

### 5. Zero-Driver Rust Wire Seam and Pool Cache Invalidation

* `pgaaf_core_axioms` (`archify.config.json` `allow: []`) exports `Sha256Digest([u8; 32])`, `PgTstzRange { start, end }`, `CommandReceiptV1`, and driver-free traits `PgEnumLabel`, `PgDomainValue`, and `PgBytes32`.
* `pgaaf_strata` declares `postgres-types` and `bytes` directly and exposes `#[repr(transparent)] pub struct PgWire<T>(pub T)` implementing `ToSql` and `FromSql`. Root `deny.toml` bans `postgres-types` outside `pgaaf-strata` and `pgaaf-conformance`, preventing Cargo feature unification leaks across `A7`.
* A durable singleton table `runtime.schema_type_epoch (id smallint PRIMARY KEY CHECK (id = 1), epoch bigint NOT NULL DEFAULT 1)` records type DDL generations. `dba-ops` increments `epoch` and emits `pg_notify('pgaaf_schema_type_epoch', epoch::text)`. Existing `pgaaf_strata::PolicyEpochCoordinator` receives the hint and updates an atomic `Arc<AtomicU64>` target epoch shared by both `primary_pool` and `standby_pool` (`CausalReadRouter`). Connections carry a local generation counter and call `client.clear_type_cache()` plus `statement_cache.clear()` lazily on recycle when behind, backed by one bounded pre-execution `SQLSTATE 0A000` retry.

### 6. Single `A5` `discover_surface()` -> `pgaaf_foundation::TypeCatalog`

* `pgaaf_forma` persists pre-compiled JSON Schema facets (`minLength`, `maxLength`, `pattern`, `minimum`, `maximum`), committed active enum labels, and a `constraint_def_sha256` hash in `runtime.contract_metadata` (or a sibling `runtime.contract_type_facets` table joined in the **Contract Realization View**). Any out-of-band `ALTER DOMAIN` mismatches the live `pg_get_constraintdef()` hash and fails closed in Tier 1 CI.
* `runtime.discover_surface()` joins live `pg_type`, `pg_enum` (intersected with committed active labels to hide rolled-back Tx 2 labels), `pg_range`, and those facets only for the caller's authorized operations.
* `pgaaf_foundation::TypeCatalog` projects deduplicated `$defs` into `DiscoveryEnvelope` and `operation_to_mcp_tool` within `MCP_CORE_TOKEN_CAP = 4_000` (`estimate_mcp_tokens`). Extended operator discovery exposes raw `pg_get_constraintdef()` only outside the Core MCP Tier.

---

## Alternatives Considered

### Alternative A: Stored composite columns with `num_nulls = 0` domain and expression indexes

* **Pros:** Groups related fields inside one table column and rejects partial nulls on construction.
* **Cons:** Adds `+24 B/row` (`+64.4%` heap bloat on 10,000 rows), loses per-field `pg_stats` (20x planner selectivity underestimation without expression indexes), hits `SQLSTATE 0A000` on `ALTER ATTRIBUTE TYPE CASCADE`, and silently leaks `NULL` into `NOT NULL` domain fields on `ALTER TYPE ... ADD ATTRIBUTE`.
* **Reason for Rejection:** Rejected by author ([0328 §4.1](../../docs/03-research/0328-pg19-custom-datatypes-grill-decisions.md#41-composite-type-placement-boundary-q1)). Physical storage penalties and silent `A3` evolution leaks outweigh grouping convenience.

### Alternative B: Ban composite types everywhere (flat scalar returns or `no_null_jsonb_object` receipts)

* **Pros:** Eliminates composite OID cache invalidation and `SQLSTATE 42P13` return-type upgrade coordination.
* **Cons:** Forfeits static `plpgsql_check` and `pg_catalog` verification on the four core command-receipt envelope fields (`public_id`, `ledger_seq`, `replayed`, `detail`).
* **Reason for Rejection:** Rejected by author ([0328 §4.1](../../docs/03-research/0328-pg19-custom-datatypes-grill-decisions.md#41-composite-type-placement-boundary-q1), [0329 §4.1](../../docs/03-research/0329-pg19-custom-datatypes-egm-resolution.md#41-b-01-runtimecommand_receipt_v1-and-42p13-upgrades-q1)). Transient seam composites carry zero on-disk storage overhead, and keeping extensible fields inside `detail` makes breaking `_v2` envelope changes rare.

### Alternative C: Phased app-only rollout keeping `runtime` kernel tables frozen

* **Pros:** Narrower initial migration diff with fewer Tier 1 and Tier 2 conformance fixture edits.
* **Cons:** Keeps four incompatible SHA-256 column types, retains the `char(64)` `btrim()` workaround in `pgaaf_strata` and `tier1_axioms.rs`, and leaves `runtime.contract_metadata.surface_visibility` as untyped `text[]`.
* **Reason for Rejection:** Rejected by author ([0328 §4.2](../../docs/03-research/0328-pg19-custom-datatypes-grill-decisions.md#42-schema-remediation-scope-across-the-23-archify-tables-q2)). Remediating `runtime` and app schemas across five vertical-slice PR waves delivers one consistent catalog without a monolithic diff.

### Alternative D: Unconstrained `jsonb` payloads or per-event relational subtype tables

* **Pros:** Raw `jsonb` requires zero fixture cleanup. Relational subtype tables normalize every event field into typed columns.
* **Cons:** Raw `jsonb` allows nested `null` values that violate `A3`, whereas per-event subtype tables multiply physical tables beyond the 23-table footprint and add replay joins.
* **Reason for Rejection:** Rejected by author ([0328 §4.3](../../docs/03-research/0328-pg19-custom-datatypes-grill-decisions.md#43-functional-programming-and-adt-codegen-depth-q3)). `runtime.no_null_jsonb_object` enforces `A3` zero-null semantics with zero extra tables.

### Alternative E: Canonical `runtime.sha256_hex` (`68 B`) and custom kernel hex wrappers

* **Pros:** Directly human-readable in ad-hoc `psql` queries without calling `pg_catalog.encode(col, 'hex')`.
* **Cons:** Nearly doubles on-disk digest width (`68 B` vs `36 B`), introduces hex case validation overhead, and adds redundant kernel wrapper functions that duplicate built-in `encode`/`decode`.
* **Reason for Rejection:** Rejected by author ([0328 §4.4](../../docs/03-research/0328-pg19-custom-datatypes-grill-decisions.md#44-canonical-sha-256-kernel-domain-q4), [0329 §4.6](../../docs/03-research/0329-pg19-custom-datatypes-egm-resolution.md#46-b-06-and-b-07-sha256_bytes-completeness-and-no_null_jsonb_object-bounds-q6)). `runtime.sha256_bytes` saves `47%` width and built-in `encode`/`decode` satisfies Gate 3 minimality.

### Alternative F: Full 10-operator `FormaTypeRef` AST or unscoped catalog discovery

* **Pros:** Expresses both kernel and app domains in one DSL. Unscoped discovery avoids per-caller filtering SQL.
* **Cons:** Six of ten operators belong only to hand-authored `runtime` SQL, dual-generating `$defs` violates `A5`, and unscoped catalog dumps risk breaching `MCP_CORE_TOKEN_CAP = 4_000`.
* **Reason for Rejection:** Rejected by author ([0328 §4.5](../../docs/03-research/0328-pg19-custom-datatypes-grill-decisions.md#45-meta-circular-pg_type-discovery-under-the-core-mcp-token-budget-q5), [0329 §4.2](../../docs/03-research/0329-pg19-custom-datatypes-egm-resolution.md#42-b-04-formatyperef-scope-and-typecatalog-single-source-of-truth-q2)). A 4-constraint app algebra plus parity-checked `contract_metadata` facets keeps `discover_surface()` authoritative and compact.

### Alternative G: Single-transaction enum DDL, `pg_advisory_xact_lock`, or separate companion tables

* **Pros:** Avoids splitting `01_types.sql` into Tx 1 or changing `crates/forma/src/linter.rs`.
* **Cons:** Single-transaction enum DDL fails with `SQLSTATE 55P04` on additive migrations, `pg_advisory_xact_lock` releases prematurely between Tx 1 and Tx 2, and a separate companion concept duplicates `SidecarConvergence::VerticalExtension`.
* **Reason for Rejection:** Rejected by author ([0328 §4.7–§4.8](../../docs/03-research/0328-pg19-custom-datatypes-grill-decisions.md#47-enum-evolution-and-sqlstate-55p04-migration-ordering-q7), [0329 §4.3–§4.4](../../docs/03-research/0329-pg19-custom-datatypes-egm-resolution.md#43-b-02-verticalextension-unification-and-linterrs-left-join-rule-q3)).

### Alternative H: Dynamic `Atelier` binary codecs now or pool-wide swap on `NOTIFY`

* **Pros:** Enables binary decoding for runtime-deployed `Atelier` apps immediately. Swapping pools clears caches without per-connection generation tags.
* **Cons:** `DomainRegistry` currently returns `404` for unknown dynamic schemas, making a dynamic binary codec unreachable dead code. Swapping whole pools on ephemeral `NOTIFY` risks missed signals and TLS reconnect storms.
* **Reason for Rejection:** Rejected by author ([0329 §4.5](../../docs/03-research/0329-pg19-custom-datatypes-egm-resolution.md#45-b-05-and-b-08-pool-cache-invalidation-and-dynamic-atelier-codecs-q5)).

---

## Non-Functional Requirements

* **Security and Privacy (`A2`, `A3`):** Every generated `VerticalExtension` table enforces `ENABLE` + `FORCE ROW LEVEL SECURITY` identical to its parent table, verified by a Tier 1 `pg_policies` parity falsifier. All SQL type casts and `jsonb_path_exists` calls use `pg_catalog.` or explicit schema qualification under pinned `search_path = pg_catalog, pg_temp`. Ingress enforces a `64 KiB` / depth-8 JSONB cap to prevent recursive `$.**` CPU exhaustion.
* **Performance and Latency:** Physical table columns pay `0 B` overhead for domains, `4 B` for enums, `36 B` for `runtime.sha256_bytes` (`-47%` vs `68 B` hex), and `0 B` composite heap tax. A PG 19.0 microbenchmark gates `runtime.no_null_jsonb_object` worst-case `64 KiB` / depth-8 `INSERT` latency before Wave 3 merges. Lazy per-connection cache clearing avoids pool-wide TLS reconnect storms.
* **Rollout and Rollback:** Rollout executes across five independently passing vertical-slice PR waves. Wave 1 ships core types and falsifiers, Wave 2 ships `FormaTypeRef` and `01_types.sql`, and Wave 3 remediates `runtime`. Wave 4 migrates app schemas and `seam_partman`, and Wave 5 lands `command_receipt_v1`, pool invalidation, and `TypeCatalog`. Append-only `*_fact` tables use greenfield pre-production cutover (or `ALTER DOMAIN ... ADD CONSTRAINT ... NOT VALID` forward-only if existing rows exist). `runtime.schema_migrations` upgrades `package_sha256` via an explicit idempotent `ALTER TABLE ... ALTER COLUMN package_sha256 TYPE runtime.sha256_bytes USING pg_catalog.decode(pg_catalog.btrim(package_sha256), 'hex')` bootstrap step.


---

### Additional Resources

* [0326-pg19-custom-datatypes-research.md](../../docs/03-research/0326-pg19-custom-datatypes-research.md) — Live PostgreSQL 19.0 probes and Archify 23-table schema audit.
* [0328-pg19-custom-datatypes-grill-decisions.md](../../docs/03-research/0328-pg19-custom-datatypes-grill-decisions.md) — Locked `q1`–`q8` architecture decisions.
* [0329-pg19-custom-datatypes-egm-resolution.md](../../docs/03-research/0329-pg19-custom-datatypes-egm-resolution.md) — Locked `q1`–`q6` resolutions closing all 8 EGM review blockers.
* [0502-axiom-core-rejection-gate-and-workspace-dag.md](../../docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) — Ratified Axiom Core (`A1`–`A8`), Rejection Gate, and Cargo workspace DAG.
* [0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md](../../docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md) — `FormaIR`, native PG 19 DDL target, and `Sidecar Migration Table` rules.

### Future Improvements

* **Dynamic `Atelier` binary wire codec:** Once `crates/bin/gateway` adds dynamic `DomainRegistry` dispatch for runtime-deployed `Atelier` apps, unify `pgaaf_strata` on a single `pg_type` `Kind`-driven wire engine for both compiled and runtime-deployed schemas.
* **Batch `UNNEST` composite RPC inputs:** When bulk command ingestion workloads emerge, expose typed **Contract-Seam Composite** array parameters (`my_cmd_v1[]`) at routine seams while keeping physical tables flat.


---

## Detailed Implementation Plan

### Target Files (Waves 1–5)

#### Wave 1 — Core Value Types, `PgWire<T>` Seam, `deny.toml`, and Catalog Falsifiers

1. **`crates/core-axioms/src/lib.rs`** (`Modify`)
   * **Type / Scope:** Core Rust library (`pgaaf_core_axioms`, zero internal deps)
   * **Proposed Changes:** Add `Sha256Digest([u8; 32])` (lowercase 64-char hex serde), `PgTstzRange` (canonical finite `[)` half-open RFC 3339 `{"start","end"}` serde), `CommandReceiptV1 { public_id, ledger_seq, replayed, detail }`, and driver-free traits `PgEnumLabel`, `PgDomainValue`, and `PgBytes32`. Keep `#![forbid(unsafe_code)]` and zero database dependencies.

2. **`crates/strata/Cargo.toml`** (`Modify`)
   * **Type / Scope:** Crate manifest (`pgaaf_strata`)
   * **Proposed Changes:** Declare `postgres-types` and `bytes` directly alongside `tokio-postgres` so `PgWire<T>` does not depend on transitive re-exports.

3. **`crates/strata/src/wire.rs`** (`Create`) and **`crates/strata/src/lib.rs`** (`Modify`)
   * **Type / Scope:** PostgreSQL binary wire codec module (`pgaaf_strata`)
   * **Proposed Changes:** Implement `#[repr(transparent)] pub struct PgWire<T>(pub T)` with `ToSql` and `FromSql` for `Sha256Digest`, `PgTstzRange`, `CommandReceiptV1`, `PgEnumLabel`, and `PgDomainValue`. Re-export `PgWire` from `crates/strata/src/lib.rs` and test binary composite round-trips against a `pg_temp` composite.

4. **`deny.toml`** (`Modify`)
   * **Type / Scope:** Workspace dependency guardrail
   * **Proposed Changes:** Add `postgres-types` to the banned-crate rule outside `pgaaf-strata` and `pgaaf-conformance` so Cargo workspace feature unification cannot leak driver crates across `A7`.

5. **`crates/conformance/tests/tier1_axioms.rs`** (`Modify`) and **`crates/conformance/tests/static_dag_and_purity.rs`** (`Modify`)
   * **Type / Scope:** Tier 1 live PG 19 and static workspace conformance tests
   * **Proposed Changes:** Extend `tier1_axioms.rs` to load `04_atelier_app.sql` and `05_b3zl_app.sql`. Add a catalog falsifier asserting zero columns on `relkind IN ('r', 'p')` across all non-system schemas use `typtype = 'c'`, domain-over-composite (`typtype = 'd'` over `'c'`), or composite arrays (`typelem` of `'c'`). Assert `postgres-types` exclusion in `static_dag_and_purity.rs`.

6. **`GLOSSARY.md`** (`Modify`)
   * **Type / Scope:** Project domain glossary
   * **Proposed Changes:** Add **Contract-Seam Composite** and **FormaTypeRef**, update **Surface Discovery Envelope** to include scoped `pg_type` `$defs`, and clarify permanent **VerticalExtension** tables vs temporary **Sidecar Migration Tables**.

#### Wave 2 — Minimal `FormaTypeRef`, `linter.rs` Exemption, and Two-Transaction `01_types.sql`

7. **`crates/forma/src/ir.rs`** (`Modify`)
   * **Type / Scope:** `FormaIR` model and validator (`pgaaf_forma`)
   * **Proposed Changes:** Add `FormaTypeRef` (`Builtin | Domain | Enum | Composite | Range`), `[enums]` definitions, and the closed 4-constraint app domain algebra (`min_len`, `max_len`, `ascii_pattern`, `int_range`). Replace split `ColumnDef.pg_type`/`domain` validation and `is_bare_pg_type()` checks with single-table lookup against declared package and kernel types.

8. **`crates/forma/src/linter.rs`** (`Modify`)
   * **Type / Scope:** Static SQL 3VL linter (`pgaaf_forma`, reusing `sqlparser = "0.53"`)
   * **Proposed Changes:** Update `walk_table_with_joins` (`OuterJoinForbidden`) to permit `LEFT JOIN` only for declared permanent `SidecarConvergence::VerticalExtension` tables in the active `FormaIR`. Keep `migration_staging` **Sidecar Migration Tables** and undeclared outer joins rejected.

9. **`crates/forma/src/codegen_sql/mod.rs`**, **`tables.rs`**, **`sidecars.rs`**, **`routines.rs`**, **`commands.rs`** (`Modify`)
   * **Type / Scope:** Native PG 19 SQL generator (`pgaaf_forma`)
   * **Proposed Changes:** Rename `01_domains.sql` to idempotent `01_types.sql` (`ALTER TYPE ... ADD VALUE IF NOT EXISTS`, `pg_type`-guarded `DO` blocks) and separate it from `bundle_core_sql()`. Emit parent-identical `FORCE RLS` policies on `VerticalExtension` tables. Emit pre-compiled JSON facets plus committed active enum labels into `runtime.contract_metadata` with a `constraint_def_sha256` parity check.

10. **`crates/forma/src/codegen_rust.rs`** (`Modify`) and **`crates/forma/src/package.rs`** (`Modify`)
    * **Type / Scope:** Rust ADT generator and package manifest (`pgaaf_forma`)
    * **Proposed Changes:** Generate concrete Rust `enum`s implementing `PgEnumLabel`, `TryFrom` checked domain newtypes implementing `PgDomainValue`, `PgTstzRange` fields for `runtime.bounded_tstzrange`, `Sha256Digest` fields for `runtime.sha256_bytes`, and `#[serde(skip_serializing_if = "Option::is_none")]` on optional fields. Update `FormaPackage` unit ordering to tag `01_types.sql` as a pre-commit transaction unit.

11. **`crates/bin/dba-ops/src/main.rs`** (`Modify`)
    * **Type / Scope:** Operator migration CLI (`pgaaf-bin-dba-ops`)
    * **Proposed Changes:** Switch `cmd_migrate_apply` and `cmd_migrate_apply_atelier` from `pg_advisory_xact_lock` to session-scoped `pg_advisory_lock` / `pg_advisory_unlock` (with explicit cleanup guard). Commit `01_types.sql` in Tx 1, apply `02_tables_rls.sql` and `03_routines_metadata.sql` in Tx 2, and increment `runtime.schema_type_epoch`.

#### Wave 3 — `runtime` Kernel Remediation

12. **`sql/kernel/02_runtime_schema.sql`** (`Modify`)
    * **Type / Scope:** PostgreSQL 19.0 kernel DDL
    * **Proposed Changes:** Define `runtime.sha256_bytes`, `runtime.bounded_tstzrange`, `runtime.no_null_jsonb_object`, `runtime.surface_kind`, `runtime.surface_visibility_list`, `runtime.no_null_ident_array`, `runtime.subscription_tier`, `runtime.instance_status`, `runtime.surface_tier`, and durable `runtime.schema_type_epoch`. Migrate `runtime.schema_migrations.package_sha256`, `runtime.command_idempotency.request_sha256`, `runtime.outbox.payload_json`, and `runtime.contract_metadata.surface_visibility` / `required_roles` / `resource_key_columns` / `runtime.principal_bindings.role_grants` to those domains and enums, with an idempotent `USING pg_catalog.decode(pg_catalog.btrim(package_sha256), 'hex')` bootstrap migration for `schema_migrations`.

13. **`crates/strata/src/lib.rs`**, **`crates/bin/dba-ops/src/main.rs`**, **`crates/conformance/tests/tier1_axioms.rs`** (`Modify`)
    * **Type / Scope:** Kernel digest call sites and conformance fixtures
    * **Proposed Changes:** Remove all `pg_catalog.btrim(package_sha256)` workarounds and hex `String` binds in `verify_schema_hash`, `dba-ops`, and `tier1_axioms.rs` in favor of `Sha256Digest` (`PgWire<Sha256Digest>`). Audit and clean any nested JSON `null` keys in existing conformance fixtures, add the 6-case `runtime.no_null_jsonb_object` test, and add the `64 KiB` / depth-8 PG 19.0 microbenchmark.

#### Wave 4 — App Schemas (`desk`, `atelier`, `b3zl`), `seam_partman`, and `VerticalExtension`

14. **`forma/{ledgerdesk,atelier,b3zl}/{forma.toml,models/*.toml}`** (`Modify`)
    * **Type / Scope:** Declarative Forma domain models
    * **Proposed Changes:** Declare `[enums]` for `desk.work_item.status`, `atelier.model_project.status`, `atelier.release_window.channel`, `b3zl.bead.state`, `b3zl.warp_window.strand`, and `b3zl.lattice_link.relation`. Convert `atelier.model_revision.forma_ir_sha256` to `runtime.sha256_bytes`, temporal columns to `runtime.bounded_tstzrange`, `*_fact.payload` to `runtime.no_null_jsonb_object`, and optional pointers (`atelier.model_project_latest_revision`, `desk.work_item_assignment`, `b3zl.bead_ownership`) to permanent `VerticalExtension` tables. Remove manual `::text` casts from query bodies.

15. **`sql/kernel/{03_ledgerdesk_reference,04_atelier_app,05_b3zl_app}.sql`** and **`crates/decisions/{ledgerdesk,atelier,b3zl}/src/generated/mod.rs`** (`Modify`, regenerated via `forma build`)
    * **Type / Scope:** Committed generated SQL and Rust artifacts
    * **Proposed Changes:** Regenerate deterministically from updated Forma models and check zero drift via `forma check`.

16. **`crates/decisions/{ledgerdesk,atelier,b3zl}/src/lib.rs`** (`Modify`)
    * **Type / Scope:** Pure business-logic decision crates (`A4`)
    * **Proposed Changes:** Remove duplicated `ALLOWED_BEAD_STATES`, `ALLOWED_RELATION_KINDS`, `is_valid_project_slug`, `is_valid_sha256_hex`, and `.trim().is_empty()` temporal checks. Consume generated Rust `enum`s, checked domain newtypes, `PgTstzRange`, `Sha256Digest`, and tagged-union event ADTs directly.

17. **`sql/seams/04_pg_partman_a3_seam.sql`** and **`crates/conformance/tests/optional_seams.rs`** (`Modify`)
    * **Type / Scope:** Opt-in `pg_partman` seam (Gate 5)
    * **Proposed Changes:** Convert `seam_partman.audit_fact.payload_hash` from `text` to `runtime.sha256_bytes` and update `optional_seams.rs` assertions.

#### Wave 5 — `runtime.command_receipt_v1`, Pool Cache Invalidation, and `TypeCatalog`

18. **`sql/kernel/02_runtime_schema.sql`** (`Modify`)
    * **Type / Scope:** Receipt composite, flat idempotency, and `discover_surface()` DDL
    * **Proposed Changes:** Define `runtime.command_receipt_v1` and `runtime.strict_command_receipt_v1`. Migrate `runtime.command_idempotency` to flat `NOT NULL` columns (`attempt_id`, `public_id`, `ledger_seq`, `detail`). Update `runtime.v_contract_realization` to check `constraint_def_sha256` against `pg_get_constraintdef()`, and update `runtime.discover_surface()` to join `pg_type`, active-label-intersected `pg_enum`, `pg_range`, and pre-compiled facets for authorized operations only.

19. **`crates/forma/src/codegen_sql/{routines,commands}.rs`** (`Modify`)
    * **Type / Scope:** Generated `Commit` routine templates (`pgaaf_forma`)
    * **Proposed Changes:** Cut over all six `CommandKind` templates to `RETURNS runtime.strict_command_receipt_v1` using flat `runtime.command_idempotency` columns (removing the `'attempt_id'` JSONB sentinel and `receipt_json` mutations).

20. **`crates/strata/src/lib.rs`** (`Modify`)
    * **Type / Scope:** Pool lifecycle and `PolicyEpochCoordinator` (`pgaaf_strata`)
    * **Proposed Changes:** Subscribe `PolicyEpochCoordinator` to `pgaaf_schema_type_epoch` and share an `Arc<AtomicU64>` target epoch across `primary_pool` and `standby_pool` (`CausalReadRouter`). Lazily clear `client.clear_type_cache()` and `statement_cache.clear()` on recycle when a connection trails, and add one bounded pre-execution `SQLSTATE 0A000` retry.

21. **`crates/foundation/src/lib.rs`**, **`crates/bin/gateway/src/{registry,backend}.rs`**, and **`crates/surfaces/{http/src/openapi,mcp/src/types,cli/src/lib,web/src/router,tui/src/ui}.rs`** (`Modify`)
    * **Type / Scope:** Surface discovery hub, gateway decoders, and five Leaf Surface Crates
    * **Proposed Changes:** Add `pgaaf_foundation::TypeCatalog` inside `DiscoveryEnvelope` projecting deduplicated `$defs` (`to_json_schema()`, `coerce_arg()`, `enum_labels()`). Remove SQL parameter string-splitting (`split_top_level_commas`, `parse_operation_args_with_options`) and duplicated `match base_type` switches across `http`, `mcp`, `cli`, `web`, and `tui`. Update `gateway/src/{registry,backend}.rs` to decode `PgWire<CommandReceiptV1>` and remove runtime `$3::text::tstzrange` casts.

22. **`crates/conformance/tests/{wave1_surfaces,wave4_consumer_apps,tier2_distributed}.rs`** (`Modify`)
    * **Type / Scope:** End-to-end surface, consumer-app, and two-node replication conformance suites
    * **Proposed Changes:** Add live tests for `VerticalExtension` `FORCE RLS` parity (`None` vs `Some`), `55P04` additive enum migration, and `estimate_mcp_tokens <= 4_000` with `$defs`. Test `64 KiB`/depth-8 JSONB cap rejection and live pooled DDL reload across primary and standby with zero `0A000` failures.

---

### Verification Plan

* **Compilation and Build:** `cargo build --workspace` and `cargo test` (18 headless `default-members` under `A8`), plus `cargo test -p pgaaf-surface-desktop-slint` (GUI lane).
* **Static Analysis, License, and Archify Gates:**
  * `cargo clippy --all-targets -- -D warnings` (verifies `A4` disallowed-I/O purity in `crates/decisions/*`).
  * `cargo deny check` (verifies `postgres-types` stays confined to `pgaaf-strata` and `pgaaf-conformance`).
  * `cargo test --package pgaaf-conformance --test static_dag_and_purity` and blocking Archify CI check against `archify.config.json` (zero new crate edges).
  * `forma check` across `forma/{ledgerdesk,atelier,b3zl}` (zero SQL/Rust codegen drift).
* **Tier 1 Live PG 19 Conformance (Local `postgresql@19` on `127.0.0.1:5432`):**
  * `cargo test --package pgaaf-conformance --test tier1_axioms -- --nocapture` (verifies zero stored `typtype = 'c'` / domain-over-composite / composite-array columns across all non-system schemas, 6-case `runtime.no_null_jsonb_object` rejection, `64 KiB`/depth-8 cap, PG 19.0 microbenchmark, `VerticalExtension` `pg_policies` parity, `55P04` two-transaction `01_types.sql` rollout, and `Contract Realization View` hash parity).
  * `cargo test --package pgaaf-conformance --test optional_seams -- --nocapture` (verifies `seam_partman.audit_fact.payload_hash` on `runtime.sha256_bytes`).
  * `cargo test --package pgaaf-conformance --test wave1_surfaces -- --test-threads=1 --nocapture` and `--test wave4_consumer_apps` (verifies `TypeCatalog` `$defs` projection and `MCP_CORE_TOKEN_CAP <= 4_000`).
* **Tier 2 Distributed Conformance (Two-Node PG 19 Primary + Streaming Standby):**
  * `cargo test --package pgaaf-conformance --test tier2_distributed -- --test-threads=1 --nocapture` (verifies live `ALTER TYPE` / `ALTER DOMAIN` reload across `primary_pool` and `standby_pool` with zero `0A000` errors and intact `(timeline_id, lsn)` causal reads).

---

<!-- Provenance: Indicates initial structural drafting via EGM. -->

*Drafted with EGM*
