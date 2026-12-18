---
type: research
title: PostgreSQL 19 custom datatypes evaluation for PGaAF v3
description: Primary-source research and live PostgreSQL 19.0 evaluation of custom datatypes, composite types, functional programming, and performance across all 7 PGaAF v3 schemas.
tags: [research, postgresql, pg19, custom-datatypes, composite, domain, enum, functional-programming, performance, archify]
timestamp: 2026-12-18
provenance: agent
status: draft
related: [docs/0301, docs/0307, docs/0398, docs/0502, docs/0508]
---

# PostgreSQL 19 custom datatypes evaluation for PGaAF v3

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

* [1. Executive summary](#1-executive-summary)
* [2. PG 19.0 custom datatype taxonomy and Rejection Gate fit](#2-pg-190-custom-datatype-taxonomy-and-rejection-gate-fit)
* [3. Application consistency under axioms A1 through A5](#3-application-consistency-under-axioms-a1-through-a5)
  * [3.1. Three-valued logic composite NULL trap](#31-three-valued-logic-composite-null-trap)
  * [3.2. Schema evolution hazards and sidecar migrations](#32-schema-evolution-hazards-and-sidecar-migrations)
  * [3.3. Meta-circular catalog discovery under A5](#33-meta-circular-catalog-discovery-under-a5)
* [4. Functional programming across PG 19 and Rust](#4-functional-programming-across-pg-19-and-rust)
* [5. PostgreSQL 19.0 performance and wire protocol](#5-postgresql-190-performance-and-wire-protocol)
  * [5.1. Live-measured storage overhead](#51-live-measured-storage-overhead)
  * [5.2. Planner selectivity and indexing](#52-planner-selectivity-and-indexing)
  * [5.3. Rust driver OID cache and clean recycling](#53-rust-driver-oid-cache-and-clean-recycling)
* [6. Archify ERD schema audit at HEAD f275fdc](#6-archify-erd-schema-audit-at-head-f275fdc)
* [7. Live PG 19.0 SQL probe evidence](#7-live-pg-190-sql-probe-evidence)
* [8. Primary sources](#8-primary-sources)

</details>

---

## 1. Executive summary

This report evaluates PostgreSQL 19.0 custom datatypes against PGaAF v3 axioms `A1` through `A8`, the five-gate Rejection Gate in [0502-axiom-core-rejection-gate-and-workspace-dag.md](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md), and the Archify 23-table schema audit at `HEAD f275fdc`. Every technical claim cites primary PostgreSQL 19 documentation, `tokio-postgres` crate documentation, or live rolled-back SQL probes on local `PostgreSQL 19.0 (Homebrew)` (`server_version_num = 190000`). This report excludes all five reverted PG 19 Beta 4 features listed in [0307-pg19-server-only-relational-invariants.md](0307-pg19-server-only-relational-invariants.md) §2.2.

Live probes establish one architectural rule: split stored table columns from contract-seam types.

1. **Stored table columns stay flat:** Use `CREATE DOMAIN` (0 bytes overhead), `CREATE TYPE ... AS ENUM` (4 bytes), and `CREATE TYPE ... AS RANGE` / `tstzrange` (`WITHOUT OVERLAPS`). Flat columns preserve per-attribute planner statistics and zero-NULL `Sidecar Migration Tables` (`A3`).
2. **Composite types stay at contract seams:** Use `CREATE TYPE ... AS (...)` only for `BEGIN ATOMIC` SQL function interfaces, `DecisionSlice` batch calls, and `discover_surface()` wire contracts. Stored composite columns pay a 24-byte `HeapTupleHeaderData` tax per value, lose per-attribute planner statistics, and silently leak `NULL` values during `ALTER TYPE ... ADD ATTRIBUTE`.
3. **C base types fail Gate 3 and `A2`:** Creating C base types requires `SUPERUSER` and server-loaded C binaries, which violates `A2` (`NOSUPERUSER`) and `A8`.

```mermaid
---
title: Stored-Column vs Contract-Seam Placement for PG 19 Custom Datatypes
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
flowchart LR
    TYPES["PG 19 Custom Datatypes"] --> STORE["Stored Table Columns<br/>(Flat Storage)"]
    TYPES --> SEAM["Contract & Wire Seams<br/>(Transient Structs)"]
    TYPES --> REJ["Rejected by Gate 3 / A2"]
    STORE --> S1["CREATE DOMAIN (0 B tax)<br/>CREATE TYPE AS ENUM (4 B)<br/>Range / Multirange (GiST)"]
    SEAM --> C1["CREATE TYPE AS (...)<br/>Domain-over-Composite<br/>Composite[] UNNEST Batch"]
    REJ --> R1["C Base Types (SUPERUSER + C ABI)<br/>Stored Composite Columns (24 B tax + NULL leak)"]
```

Diagram summary: Domains, enums, and ranges belong on stored table columns. Composites and composite arrays belong strictly at function and wire seams. C base types and stored composite columns fail PGaAF invariants.

## 2. PG 19.0 custom datatype taxonomy and Rejection Gate fit

PostgreSQL 19.0 provides six SQL-defined custom type families plus C base types. Every SQL-defined type executes inside unmodified PG 19.0 with zero third-party extensions (`A8`).

| Type family | `pg_type.typtype` | Storage overhead | Primary PGaAF role | Rejection Gate verdict |
| --- | --- | --- | --- | --- |
| Domain (`CREATE DOMAIN`) | `'d'` | 0 B over base type | Stored columns and Rust newtypes | Core-native (`A1`, `A3`, `A5`) |
| Enum (`CREATE TYPE ... AS ENUM`) | `'e'` | 4 B OID | Closed finite state columns and Rust enums | Core-native (`A1`, `A5`) |
| Range and multirange | `'r'` / `'m'` | 9–25 B / 36 B+ | `WITHOUT OVERLAPS` temporal keys | Core-native (`A1`) |
| Composite (`CREATE TYPE ... AS (...)`) | `'c'` | +24 B per value | Function and wire contracts only | Core-native at seams, avoid in tables |
| Domain-over-composite | `'d'` -> `'c'` | +24 B per value | Null-safe function and wire contracts | Core-native at seams, avoid in tables |
| Composite array (`comp[]`) | `'b'` -> `'c'` | 24 B header + 32 B+/elem | Bulk `UNNEST` RPC parameters | Core-native at seams |
| C base type | `'b'` | Custom C layout | External extension types only | Rejected by Gate 3, `A2`, `A8` |

Live probes also verified three PG 19.0 runtime behaviors relevant to PGaAF:

1. **Cataloged `NOT NULL` rows (`pg_constraint.contype = 'n'`):** Both table column `NOT NULL` (`conrelid <> 0`) and domain `NOT NULL` (`contypid <> 0`) appear as validated `pg_constraint` rows. PostgreSQL 19 rejects `ALTER DOMAIN ... ADD CONSTRAINT ... NOT NULL NOT VALID`.
2. **`pg_catalog.error_on_null(anyelement)`:** This new PG 19 function raises `SQLSTATE 22004` on top-level `NULL`, but it allows `ROW(NULL, NULL)::my_comp` and `ROW(1, NULL)::my_comp`.
3. **`IS JSON` on domain types:** PostgreSQL 19 evaluates `IS JSON OBJECT` directly on `text` and `jsonb` domains without casts to the base type.

## 3. Application consistency under axioms A1 through A5

### 3.1. Three-valued logic composite NULL trap

`CREATE TYPE ... AS (...)` cannot declare per-attribute `NOT NULL` or `CHECK` constraints directly. Under SQL three-valued logic, `IS NULL`, `IS NOT NULL`, table `attnotnull`, domain `NOT NULL`, and `error_on_null()` behave inconsistently on composite values.

| Input value | `IS NULL` | `IS NOT NULL` | Table `NOT NULL` | `error_on_null()` | Domain `NOT NULL` only | Domain-typed attrs | Domain + `num_nulls = 0` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `NULL::my_comp` | `t` | `f` | Reject `23502` | Reject `22004` | Reject `23502` | Reject `23502` | Reject `23502` |
| `ROW(NULL, NULL)::my_comp` | `t` | `f` | **Allow** | **Allow** | **Allow** | Reject `23502` | Reject `23514` |
| `ROW(1, NULL)::my_comp` | **`f`** | **`f`** | **Allow** | **Allow** | **Allow** | Reject `23502` | Reject `23514` |
| `ROW(1, 'x')::my_comp` | `f` | `t` | Allow | Allow | Allow | Allow | Allow |

Only two patterns block partial and all-null composite inputs: domain-typed attributes (`NOT NULL` domains on each field) or a domain-over-composite enforcing `pg_catalog.num_nulls((VALUE).a, (VALUE).b) = 0`. In PL/pgSQL, declaring an uninitialized variable of a `NOT NULL` domain throws `23502` on block entry because PL/pgSQL initializes local variables to `NULL`. Prefer `LANGUAGE sql` `BEGIN ATOMIC` functions or initialize `NOT NULL` domain variables on declaration.

### 3.2. Schema evolution hazards and sidecar migrations

Live PG 19.0 probes expose two severe evolution defects on stored composite columns:

1. **Silent `A3` violation on `ALTER TYPE ... ADD ATTRIBUTE`:** Adding a field to a stored composite succeeds without rewriting existing rows and fills the new field with `NULL`. This leak occurs even when the composite sits inside a `CHECK (num_nulls = 0)` domain or when the added attribute uses a `NOT NULL` domain (`pg_temp.nn_int`).
2. **`0A000` lockout on `ALTER TYPE ... ALTER ATTRIBUTE TYPE`:** Changing an attribute type fails with `SQLSTATE 0A000` when any regular table column uses that composite, even with `CASCADE`. `CASCADE` applies only to typed tables (`CREATE TABLE ... OF type`).

Other SQL custom types evolve more predictably:

* **Enums (`ALTER TYPE ... ADD VALUE`):** PostgreSQL 19 permits `ADD VALUE` inside a transaction block, but a transaction cannot use the new value until commit (`SQLSTATE 55P04`) unless the same transaction created the enum. PostgreSQL cannot drop an enum value without rebuilding the type.
* **Domains (`ALTER DOMAIN`):** Adding a `CHECK` constraint supports `NOT VALID` followed by `VALIDATE CONSTRAINT` under a `SHARE UPDATE EXCLUSIVE` lock.
* **`BEGIN ATOMIC` dependencies:** `ALTER TYPE ... DROP ATTRIBUTE` fails with `SQLSTATE 2BP01` when a `BEGIN ATOMIC` SQL function references that attribute through `pg_depend`.

Because stored composites break `A3` on attribute addition and lock out attribute type changes, domain tables must keep flat columns and evolve through `migration_staging` **Sidecar Migration Tables**.

### 3.3. Meta-circular catalog discovery under A5

`runtime.discover_surface()` currently flattens routine arguments with `pg_get_function_identity_arguments()`. Under `A5`, PostgreSQL 19 exposes every custom type in `pg_catalog` for deterministic `BEGIN ATOMIC` discovery:

* `pg_type`: `typtype IN ('c', 'd', 'e', 'r', 'm')`, `typnotnull`, `typbasetype`, and `typrelid`.
* `pg_attribute`: composite field names and types joined on `pg_type.typrelid = pg_attribute.attrelid`.
* `pg_enum`: ordered enum labels via `enumtypid`, `enumsortorder`, and `enumlabel`.
* `pg_range`: range subtype and multirange OID via `rngtypid`, `rngsubtype`, and `rngmultitypid`.
* `pg_constraint`: domain `NOT NULL` (`contype = 'n'`) and `CHECK` (`contype = 'c'`) definitions via `contypid`.

## 4. Functional programming across PG 19 and Rust

PGaAF `A4` and `A7` separate pure `crates/decisions/*` logic from `crates/strata` database execution while `archify.config.json` enforces an 8-layer DAG where `core_axioms` has zero internal dependencies. Custom PG 19 types map directly to algebraic data types across that seam.

| Functional construct | PG 19 realization | Rust realization (`core-axioms` / generated) | Design rule |
| --- | --- | --- | --- |
| Newtype | `CREATE DOMAIN ... NOT NULL CHECK (...)` | Validated tuple struct (`TryFrom`) | Zero PG storage tax, parse-don't-validate constructor |
| Product type | Flat table columns at rest, composite at RPC seam | Generated Rust `struct` | Zero heap header tax on tables, typed RPC wire contract |
| Closed sum type | `CREATE TYPE ... AS ENUM (...)` | Generated Rust `enum` | 4-byte OID, exhaustive `match` in `decisions/*` |
| Tagged union with payload | Enum tag + `runtime.no_null_jsonb_object` domain | `#[serde(tag = "...")] enum` | Enforces `A3` zero-null JSONB on append-only ledgers |
| Total pure function | `LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE BEGIN ATOMIC` | Pure `crates/decisions/*` function | Parse-time `pg_depend` binding and inlineable plans |

## 5. PostgreSQL 19.0 performance and wire protocol

### 5.1. Live-measured storage overhead

Probe 2 measured exact byte sizes with `pg_column_size()` and 10,000-row heap sizes with `pg_relation_size()` on PG 19.0.

| Representation | Column size (B) | 10,000-row heap (B) | Measured delta |
| --- | --- | --- | --- |
| Two flat `int4` columns | 8 | 368,640 | Baseline (`36.86 B/row`) |
| Two `CREATE DOMAIN` (`int4`) columns | 8 | 368,640 | **0 B overhead** |
| One `pair_int` composite `(int4, int4)` | 32 | 606,208 | **+24 B/row (+64.4% heap)** |
| Nested composite `(pair_int, int4)` | 60 | — | **+24 B per nesting level** |
| `status_enum` vs `text` (`'in_progress'`) | 4 vs 15 | — | **-73% column width** |
| `sha256_bytes` (`bytea` domain) vs `sha256_hex` / `char(64)` | 36 vs 68 | — | **-47% digest width** |
| `surface_kind[]` (3 elems) vs `text[]` (3 elems) | 36 vs 48 | — | **-25% array width** |
| `tstzrange` / `int4multirange` (2 ranges) | 25 / 36 | — | Compact native GiST layout |

### 5.2. Planner selectivity and indexing

`ANALYZE` collects `pg_stats` (`most_common_vals` and `n_distinct`) for a composite column as a whole, never for its individual fields. In Probe 3 on 2,000 rows (`10` distinct values, `200` matching rows):

* `WHERE flat_a = 3` estimated **`rows=200`** (exact).
* `WHERE (comp).a = 3` without an expression index estimated **`rows=10`** (20x underestimation from default `0.005` selectivity).
* Adding `CREATE INDEX ON t (((comp).a))` followed by `ANALYZE` restored the estimate to **`rows=200`** (`Bitmap Index Scan`).

Extended statistics (`CREATE STATISTICS ... ON ((comp).a), ((comp).b)`) and GIN indexes on composite arrays work on PG 19.0, but both add maintenance cost that flat columns avoid completely.

### 5.3. Rust driver OID cache and clean recycling

`tokio-postgres` and `postgres-types` serialize custom enums, domains, and composites over PostgreSQL's binary extended query protocol. On first encounter of a custom OID, `tokio_postgres::Client` queries `pg_type` and caches that layout in Rust memory for the lifetime of the client.

`deadpool_postgres::RecyclingMethod::Clean` runs server-side `RESET ALL` and `DISCARD` statements. That server-side reset does **not** flush `tokio_postgres::Client`'s in-memory Rust OID cache. After any `ALTER TYPE` or `ALTER DOMAIN` migration, `crates/strata` must call `client.clear_type_cache()` or rotate the pool. Under `A2` pinned `search_path = pg_catalog, pg_temp`, all SQL type casts and `BEGIN ATOMIC` declarations must use schema-qualified names.

## 6. Archify ERD schema audit at HEAD f275fdc

The Archify schema audit (`erd-pgaaf-schemas-20261217-183529/candidate.json` and `explainer-pgaaf-db-schemas-20261217-183529/candidate.archify.md`) inventories **7 PG 19 schemas, 23 physical tables, and 184 `NOT NULL` columns**:

* **Existing custom types:** 4 hand-authored enums in `runtime` (`primitive_kind`, `mcp_tier`, `outbox_status`, `outbox_ordering`), 5 `Forma`-generated text domains (`desk.work_title`, `atelier.project_slug`, `atelier.sha256_hex`, `b3zl.bead_label`, `b3zl.relation_kind`), 1 opt-in extension type (`public.vector(3)`), and **0 composite types**.
* **Archify CI layer guard (`archify.config.json`):** `core_axioms` allows zero internal dependencies. `decisions`, `foundation`, `forma`, and `strata` depend only on `core_axioms`. `surfaces` depend only on `foundation` and `core_axioms`.

| Audit finding | Affected tables and columns | Recommended PG 19 custom type fix | Expected impact |
| --- | --- | --- | --- |
| 4 incompatible SHA-256 types | `runtime.command_idempotency.request_sha256` (`bytea`), `runtime.schema_migrations.package_sha256` (`char(64)`), `atelier.model_revision.forma_ir_sha256` (`atelier.sha256_hex`), `atelier.model_project.latest_ir_sha256` (`text`), `seam_partman.audit_fact.payload_hash` (`text`) | Unify on `runtime.sha256_bytes` (`bytea` domain, 36 B) or `runtime.sha256_hex` (`text` domain, 68 B) and remove `char(64)` `btrim()` glue | Eliminates 4-way digest drift and `''` sentinel leak |
| Untyped `text` finite states | `runtime.tenant_entitlements.subscription_tier`, `runtime.app_instances.status`, `runtime.error_catalog.surface_tier`, `desk.work_item.status`, `atelier.model_project.status`, `atelier.release_window.channel`, `b3zl.bead.state`, `b3zl.warp_window.strand` | Replace closed states with `CREATE TYPE ... AS ENUM` generated by `Forma` or defined in `runtime` | 4-byte OID, `A1` direct-`psql` rejection, exhaustive Rust `enum` |
| Untyped `text[]` closed-set arrays | `runtime.contract_metadata.surface_visibility`, `required_roles`, `resource_key_columns`, `runtime.principal_bindings.role_grants` | Use `DOMAIN` over `runtime.surface_kind[]` and `no_null_ident_array` (`array_position(VALUE, NULL) IS NULL`) | -25% width on `surface_visibility`, blocks `NULL` array elements |
| Untyped `jsonb` payloads and receipts | `*_fact.payload`, `runtime.outbox.payload_json`, `runtime.command_idempotency.receipt_json` | Use `runtime.no_null_jsonb_object` domain (`IS JSON OBJECT`, zero nested nulls) and contract-seam composite `runtime.command_receipt` | Closes `A3` JSONB null leaks and puts receipts under `plpgsql_check` |

## 7. Live PG 19.0 SQL probe evidence

All probes ran inside `BEGIN; ... ROLLBACK;` on local `PostgreSQL 19.0 (Homebrew)` (`127.0.0.1:5432`) with zero persistent changes.

| Probe | Tested invariant | Verbatim PG 19.0 result |
| --- | --- | --- |
| Probe 1 | 3VL `ROW(1, NULL)::my_comp` under `attnotnull` and `error_on_null()` | `is_null = f`, `is_not_null = f`. Table `NOT NULL` and `error_on_null()` both returned `ALLOWED`. `strict_comp` rejected with `23514`. |
| Probe 1b | Cataloged `pg_constraint` rows for table and domain `NOT NULL` | `t_comp_c_not_null`, `nn_int_not_null`, `strict_comp_not_null` all appeared with `contype = 'n'`, `convalidated = t`. |
| Probe 2 | Heap size for 10,000 rows: flat vs domain vs composite | `t_flat = 368,640 B`, `t_dom_flat = 368,640 B`, `t_comp_col = 606,208 B` (`+64.4%`). |
| Probe 3 | Planner estimate on `WHERE (comp).a = 3` (200 matching rows) | Without expression index: `rows=10` (20x low). With expression index + `ANALYZE`: `Bitmap Index Scan ... rows=200`. |
| Probe 4 | `ALTER TYPE` on stored composite and `ALTER DOMAIN NOT NULL NOT VALID` | `ADD ATTRIBUTE d nn_int` returned `ALLOWED` with `new_attr_is_null = t`. `ALTER ATTRIBUTE TYPE CASCADE` failed with `0A000`. `NOT NULL NOT VALID` failed with `ERROR`. |
| Probe 4b | `BEGIN ATOMIC` dependency on composite attribute | `DROP ATTRIBUTE a` failed with `2BP01` (`pg_depend` `deptype = 'n'`). |
| Probe 5 | PG 19 `IS JSON OBJECT` directly on domain types | `dom_text_is_json_obj = t`, `dom_jsonb_is_json_obj = t`. Nested JSON null rejected with `23514`. |

## 8. Primary sources

1. PostgreSQL 19 Release Notes (`error_on_null`, `IS JSON` on domains): https://www.postgresql.org/docs/19/release-19.html
2. PostgreSQL 19 Composite Types (`rowtypes`): https://www.postgresql.org/docs/19/rowtypes.html
3. PostgreSQL 19 `CREATE DOMAIN`: https://www.postgresql.org/docs/19/sql-createdomain.html
4. PostgreSQL 19 `ALTER DOMAIN`: https://www.postgresql.org/docs/19/sql-alterdomain.html
5. PostgreSQL 19 `CREATE TYPE`: https://www.postgresql.org/docs/19/sql-createtype.html
6. PostgreSQL 19 `ALTER TYPE`: https://www.postgresql.org/docs/19/sql-altertype.html
7. PostgreSQL 19 Enumerated Types: https://www.postgresql.org/docs/19/datatype-enum.html
8. PostgreSQL 19 Range Types: https://www.postgresql.org/docs/19/rangetypes.html
9. PostgreSQL 19 `CREATE FUNCTION` (`BEGIN ATOMIC`, volatility, parallel safety): https://www.postgresql.org/docs/19/sql-createfunction.html
10. PostgreSQL 19 Planner Statistics (`pg_statistic`, `pg_stats`): https://www.postgresql.org/docs/19/planner-stats.html
11. `postgres-types` crate (`ToSql` / `FromSql` derives): https://docs.rs/postgres-types/latest/postgres_types/
12. `tokio-postgres` crate (`Client::clear_type_cache`): https://docs.rs/tokio-postgres/latest/tokio_postgres/struct.Client.html#method.clear_type_cache
13. `deadpool-postgres` crate (`RecyclingMethod::Clean`): https://docs.rs/deadpool-postgres/latest/deadpool_postgres/enum.RecyclingMethod.html
