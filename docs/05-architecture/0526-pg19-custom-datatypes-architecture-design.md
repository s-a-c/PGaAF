---
type: spec
title: PostgreSQL 19 Custom Datatypes Architecture for PGaAF v3
description: Unified PostgreSQL 19.0 and Rust custom-datatype architecture across all seven PGaAF schemas, FormaTypeRef codegen, Contract-Seam Composites, PgWire, and TypeCatalog discovery.
tags: [architecture, postgresql, pg19, custom-datatypes, forma, strata, mcp]
timestamp: 2026-12-18
provenance: agent
status: ratified
related: [docs/0307, docs/0326, docs/0328, docs/0329, docs/0501, docs/0502, docs/0508, docs/0598]
---

# PostgreSQL 19 Custom Datatypes Architecture for PGaAF v3

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Overview](#1-overview)
- [2. The Problem](#2-the-problem)
- [3. Goals](#3-goals)
- [4. Non-Goals](#4-non-goals)
- [5. Open Questions](#5-open-questions)
- [6. Critical User Journeys (CUJs)](#6-critical-user-journeys-cujs)
  - [6.1. CUJ 1: Domain Author Evolves Enum and Domain Types Without SQLSTATE 55P04 or Duplicated Validators](#61-cuj-1-domain-author-evolves-enum-and-domain-types-without-sqlstate-55p04-or-duplicated-validators)
  - [6.2. CUJ 2: Gateway Executes and Replays Idempotent Commands via Typed Contract-Seam Receipts](#62-cuj-2-gateway-executes-and-replays-idempotent-commands-via-typed-contract-seam-receipts)
  - [6.3. CUJ 3: Surface and Core MCP Clients Discover Live Custom Type Constraints Within 4,000 Tokens](#63-cuj-3-surface-and-core-mcp-clients-discover-live-custom-type-constraints-within-4000-tokens)
- [7. Technical Plan (Architecture)](#7-technical-plan-architecture)
  - [7.1. PostgreSQL 19.0 Kernel and Domain Type Contracts](#71-postgresql-190-kernel-and-domain-type-contracts)
  - [7.2. Contract-Seam Composite runtime.command_receipt_v1 and Flat Idempotency](#72-contract-seam-composite-runtimecommand_receipt_v1-and-flat-idempotency)
  - [7.3. Permanent Optional Extension Tables and Linter Guardrails](#73-permanent-optional-extension-tables-and-linter-guardrails)
  - [7.4. Minimal FormaTypeRef Algebra and Two-Transaction 01_types.sql](#74-minimal-formatyperef-algebra-and-two-transaction-01_typessql)
  - [7.5. Zero-Driver Rust Wire Seam and Pool Cache Invalidation](#75-zero-driver-rust-wire-seam-and-pool-cache-invalidation)
  - [7.6. Single A5 discover_surface() to pgaaf_foundation::TypeCatalog](#76-single-a5-discover_surface-to-pgaaf_foundationtypecatalog)
- [8. Alternatives Considered](#8-alternatives-considered)
  - [8.1. Alternative A: Stored Composite Columns With num_nulls Domain and Expression Indexes](#81-alternative-a-stored-composite-columns-with-num_nulls-domain-and-expression-indexes)
  - [8.2. Alternative B: Ban Composite Types Everywhere (Flat Scalar Returns or no_null_jsonb_object Receipts)](#82-alternative-b-ban-composite-types-everywhere-flat-scalar-returns-or-no_null_jsonb_object-receipts)
  - [8.3. Alternative C: Phased App-Only Rollout Keeping runtime Kernel Tables Frozen](#83-alternative-c-phased-app-only-rollout-keeping-runtime-kernel-tables-frozen)
  - [8.4. Alternative D: Unconstrained jsonb Payloads or Per-Event Relational Subtype Tables](#84-alternative-d-unconstrained-jsonb-payloads-or-per-event-relational-subtype-tables)
  - [8.5. Alternative E: Canonical runtime.sha256_hex (68 B) and Custom Kernel Hex Wrappers](#85-alternative-e-canonical-runtimesha256_hex-68-b-and-custom-kernel-hex-wrappers)
  - [8.6. Alternative F: Full 10-Operator FormaTypeRef AST or Unscoped Catalog Discovery](#86-alternative-f-full-10-operator-formatyperef-ast-or-unscoped-catalog-discovery)
  - [8.7. Alternative G: Single-Transaction Enum DDL, pg_advisory_xact_lock, or Overloaded SidecarDef](#87-alternative-g-single-transaction-enum-ddl-pg_advisory_xact_lock-or-overloaded-sidecardef)
  - [8.8. Alternative H: Dynamic Atelier Binary Codecs Now or Pool-Wide Swap on NOTIFY](#88-alternative-h-dynamic-atelier-binary-codecs-now-or-pool-wide-swap-on-notify)
- [9. Non-Functional Requirements](#9-non-functional-requirements)
- [10. Risks and Limits](#10-risks-and-limits)
- [11. Additional Resources](#11-additional-resources)
- [12. Future Improvements](#12-future-improvements)
- [13. Detailed Implementation Plan](#13-detailed-implementation-plan)
  - [13.1. Target Files (Waves 1–5)](#131-target-files-waves-15)
    - [13.1.1. Wave 1: Core Value Types, Wire Seams, deny.toml, and Catalog Falsifiers](#1311-wave-1-core-value-types-wire-seams-denytoml-and-catalog-falsifiers)
    - [13.1.2. Wave 2: Kernel Type/Facet DDL, Minimal FormaTypeRef, Linter Guardrails, and 01_types.sql](#1312-wave-2-kernel-typefacet-ddl-minimal-formatyperef-linter-guardrails-and-01_typessql)
    - [13.1.3. Wave 3: runtime Kernel Remediation and Call-Site Cutover](#1313-wave-3-runtime-kernel-remediation-and-call-site-cutover)
    - [13.1.4. Wave 4: App Schemas (desk, atelier, b3zl), seam_partman, and Optional Extensions](#1314-wave-4-app-schemas-desk-atelier-b3zl-seam_partman-and-optional-extensions)
    - [13.1.5. Wave 5: runtime.command_receipt_v1, Pool Cache Invalidation, and TypeCatalog](#1315-wave-5-runtimecommand_receipt_v1-pool-cache-invalidation-and-typecatalog)
  - [13.2. Verification Plan](#132-verification-plan)

</details>

---

## 1. Overview

PGaAF (PostgreSQL-as-Application-Framework) v3 runs on server-only PostgreSQL 19.0 and a 19-crate Rust 2024 workspace. Eight axioms (`A1`–`A8`) and the five-gate Rejection Gate in [0502-axiom-core-rejection-gate-and-workspace-dag.md](0502-axiom-core-rejection-gate-and-workspace-dag.md) govern every crate and schema. Archify (the static-architecture analyzer configured in `archify.config.json`) enforces an 8-layer crate DAG. `pgaaf_core_axioms` has zero internal dependencies, and `pgaaf_strata` owns all runtime PostgreSQL drivers. `pgaaf_foundation` and all eight Leaf Surface Crates carry zero database drivers (`A7`).

This specification defines a unified PostgreSQL 19.0 and Rust custom-datatype architecture across all seven PGaAF schemas. Those schemas are `runtime`, `desk` (owned by `ledgerdesk`), `migration_staging`, `atelier` (model authoring), `b3zl` (bead scheduling), `seam_vector` (opt-in `pgvector`, already compliant with zero schema changes), and `seam_partman` (opt-in `pg_partman`). Physical tables stay flat using 0-byte `CREATE DOMAIN` newtypes, 4-byte enums, `runtime.sha256_bytes` (`36 B`), and `runtime.bounded_tstzrange`. Optional 1:1 attributes use permanent `0..1` `NOT NULL` extension tables in the owning domain schema. Composite types (`CREATE TYPE ... AS (...)`) stay at SQL routine and wire seams only (`runtime.command_receipt_v1`).

Four PostgreSQL roles enforce `A2` trust boundaries across this design: `pgaaf_migration_owner` (DDL owner), `pgaaf_kernel_exec` (`SECURITY DEFINER` routine executor), `pgaaf_gateway_role` (pooled gateway caller), and `pgaaf_direct_operator` (direct SQL operator). `runtime.contract_metadata` is the existing per-operation catalog table storing `proc_oid`, `surface_visibility`, `required_roles`, and `resource_key_columns`.

## 2. The Problem

The Archify schema audit at `HEAD f275fdc` (7 schemas, 23 tables, 184 `NOT NULL` columns) and live PG 19.0 probes ([0326](../03-research/0326-pg19-custom-datatypes-research.md)) exposed five gaps:

1. **String-typed Rust codegen and duplicated validators:** `Forma` ([0508](0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md)) currently emits `01_domains.sql` and maps every domain and `tstzrange` to `String` in `crates/forma/src/codegen_rust.rs`. Pure decision crates (`ledgerdesk`, `atelier`, `b3zl`) duplicate allowlists, slug regexes, and range guards. Five finite-state app columns stay unconstrained `text`, and `b3zl.relation_kind` uses a text domain instead of an enum.
2. **Four incompatible SHA-256 encodings across five tables:**
   - `runtime.command_idempotency.request_sha256` uses raw `bytea`.
   - `runtime.schema_migrations.package_sha256` uses `char(64)`, forcing `pg_catalog.btrim()` workarounds in `pgaaf_strata` and `tier1_axioms.rs`.
   - `atelier.model_revision.forma_ir_sha256` uses `atelier.sha256_hex`.
   - `atelier.model_project.latest_ir_sha256` and `seam_partman.audit_fact.payload_hash` use unconstrained `text`.
3. **Empty-string sentinels and nested JSONB nulls bypassing `A3` (zero-NULL relational core):** `atelier.model_project.latest_ir_sha256`, `desk.work_item.assignee`, and `b3zl.bead.owner` encode absence with `''` sentinels. Append-only fact ledgers (`*_fact.payload`) and `runtime.outbox.payload_json` store raw `jsonb` that admits nested JSON `null` values.
4. **Untyped command receipts and string-split surface discovery:** All six `CommandKind` PL/pgSQL templates (`CreateWorkItem`, `AssignWorkItem`, `ReserveSlot`, `CreateEntity`, `UpdateEntity`, `InsertTemporal`) return untyped `jsonb` with inconsistent keys. Four of those six write a temporary `'attempt_id'` sentinel into `receipt_json`. `runtime.discover_surface()` flattens routine parameters via `pg_get_function_identity_arguments()`. That forces `pgaaf_foundation` and the Leaf Surface Crates to string-split SQL signatures and flatten custom types to `"string"`.
5. **PostgreSQL 19.0 composite and migration hazards:** Live probes measured `+24 B/row` (`+64.4%` heap bloat) and 20x planner selectivity underestimation on stored composite columns without expression indexes. Stored composites fail with `SQLSTATE 0A000` (`feature_not_supported`) on `ALTER ATTRIBUTE TYPE CASCADE`. They also leak `NULL` into `NOT NULL` domain fields on `ALTER TYPE ... ADD ATTRIBUTE`. Adding enum labels in the same transaction as routines fails with `SQLSTATE 55P04` (`unsafe_new_enum_value_usage`). `deadpool-postgres` `RecyclingMethod::Clean` leaves client OID and statement caches stale.

## 3. Goals

- **Enforce database-first relational and null safety (`A1`, `A3`):** Replace five unconstrained `text` app columns, `b3zl.relation_kind`, and three existing kernel `text` columns with PG 19 enums. Add two new enums for `surface_visibility` and `contract_type_facets`. Unify all five SHA-256 columns on `runtime.sha256_bytes` (`36 B`). Enforce canonical `[)` `runtime.bounded_tstzrange` and `runtime.no_null_jsonb_object`. Replace `''` sentinels using permanent optional extension tables.
- **Keep physical storage flat with zero composite heap tax:** Pass a Tier 1 (single-node local PG 19) catalog falsifier across all non-system schemas. Assert zero physical table columns (`relkind IN ('r', 'p')`) use `typtype = 'c'`, domain-over-composite, or composite arrays.
- **Deliver single-source functional programming across PG 19 and Rust (`A4`, `A7`):** Compile a 4-constraint `FormaTypeRef` algebra plus `[enums]` into PG 19 DDL, Rust ADTs, and JSON facets. Confine `postgres-types` to `pgaaf-strata`, `pgaaf-conformance`, and `tokio-postgres` via `deny.toml` and `archify.config.json`.
- **Type the command-commit and discovery seams (`A5` meta-circular discovery):** Switch all six `CommandKind` templates to immutable **Contract-Seam Composite** `runtime.command_receipt_v1` plus flat `attempt_id uuid NOT NULL`. Emit deduplicated `$defs` from `runtime.discover_surface()` into `pgaaf_foundation::TypeCatalog` within `MCP_CORE_TOKEN_CAP = 4_000`.
- **Prevent `SQLSTATE 55P04` migration failures and stale-cache `0A000` errors:** Execute enum-only `01_types.sql` in Tx 1 under a session-scoped advisory lock in `dba-ops` (the operator migration CLI). Hide orphan `pg_enum` labels on Tx 2 rollback, and invalidate OID plus statement caches lazily across `primary_pool` and `standby_pool`.

## 4. Non-Goals

- **Stored composite columns on physical tables:** [0328 §4.1](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#41-composite-type-placement-boundary-q1) and Tier 1 CI permanently prohibit stored composite columns.
- **Custom C base types (`CREATE TYPE` with C I/O functions):** Rejection Gate 3 (minimal kernel), `A2` (`NOSUPERUSER`), and `A8` (single-toolchain Rust and PG 19 boundary) reject C base types.
- **Dynamic `Atelier` binary wire codecs:** [0329 §4.5](../03-research/0329-pg19-custom-datatypes-egm-resolution.md#45-b-05-and-b-08-pool-cache-invalidation-and-dynamic-atelier-codecs-q5) defers dynamic codecs until `crates/bin/gateway` adds dynamic `DomainRegistry` (the gateway's runtime schema dispatch table) routing for runtime-deployed `Atelier` apps.
- **Kernel hex wrapper functions (`runtime.sha256_to_hex`/`from_hex`):** [0329 §4.6](../03-research/0329-pg19-custom-datatypes-egm-resolution.md#46-b-06-and-b-07-sha256_bytes-completeness-and-no_null_jsonb_object-bounds-q6) excludes custom hex wrappers under Gate 3 in favor of built-in `pg_catalog.encode`/`decode`.
- **Per-event relational subtype tables and reverted PG 19 Beta 4 features:** [0328 §4.3](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#43-functional-programming-and-adt-codegen-depth-q3) and [0307 §2.2](../03-research/0307-pg19-server-only-relational-invariants.md#22-reverted-beta-4-features-and-unverified-extensions) exclude per-event subtype tables and reverted Beta 4 features. Excluded items include `SQL/PGQ`, `FOR PORTION OF`, `MERGE/SPLIT PARTITIONS`, `pg_get_*_ddl()`, and online checksum toggling.

## 5. Open Questions

None. Decision records [0328](../03-research/0328-pg19-custom-datatypes-grill-decisions.md) (`q1`–`q8`) and [0329](../03-research/0329-pg19-custom-datatypes-egm-resolution.md) (`q1`–`q6`) lock all 14 architectural decisions. This specification records two explicit refinements of `0329`: §7.3 separates permanent optional `0..1` `OptionalExtensionDef` tables from existing mandatory `SidecarDef` (`0329 §4.3`), and §7.4 keeps `bundle_core_sql()` complete for fresh-DB bootstrap (`0329 §4.4`).

## 6. Critical User Journeys (CUJs)

### 6.1. CUJ 1: Domain Author Evolves Enum and Domain Types Without SQLSTATE 55P04 or Duplicated Validators

- **Given:** A developer defines a new enum label and a constrained domain in a `Forma` model (`desk`, `atelier`, or `b3zl`). The developer runs `forma build` and `dba-ops migrate apply`.
- **When:** `pgaaf_forma` compiles `FormaIR` (the canonical parsed TOML model) through `FormaTypeRef`, and `dba-ops` applies the generated package against PostgreSQL 19.0.
- **Then:** `pgaaf_forma` emits enum-only `01_types.sql` plus generated Rust `enum` and `TryFrom` newtypes with zero duplicated validators in `crates/decisions/*`. `dba-ops` holds a session-scoped `pg_advisory_lock` and commits `01_types.sql` in Tx 1. It applies domains, tables, and routines in Tx 2 with zero `SQLSTATE 55P04` errors, then records a post-commit epoch update in `runtime.schema_type_epoch`. If Tx 2 rolls back, `discover_surface()` hides any newly committed `pg_enum` label until `runtime.contract_type_facets` commits.

### 6.2. CUJ 2: Gateway Executes and Replays Idempotent Commands via Typed Contract-Seam Receipts

- **Given:** A client submits an idempotent command (`create_work_item`, `assign_work_item`, or `reserve_slot`) to `crates/bin/gateway` backed by pooled `pgaaf_strata` primary and standby connections.
- **When:** Pure Rust `Decide` logic in `crates/decisions/*` evaluates the typed `DecisionSlice` (read-only state snapshot). `pgaaf_strata` then calls the transactional PG 19 `Commit` routine over `PgWire<T>` binary codecs.
- **Then:** PostgreSQL 19.0 stores flat `NOT NULL` columns in `runtime.command_idempotency` (including `attempt_id uuid NOT NULL`) and returns `runtime.strict_command_receipt_v1` checked statically by `plpgsql_check`. A duplicate retry returns the identical receipt with `replayed = true` and zero dead tuples. After a type migration, pooled connections lazily flush OID and statement caches on recycle, backed by one bounded cache-refresh retry.

### 6.3. CUJ 3: Surface and Core MCP Clients Discover Live Custom Type Constraints Within 4,000 Tokens

- **Given:** An authenticated client on any of the eight Leaf Surface Crates (`cli`, `http`, `mcp`, `web`, `tui`, `a2ui` agent-UI protocol, `rex` terminal host, `desktop-slint`) calls `runtime.discover_surface()` under `FORCE RLS`.
- **When:** PostgreSQL 19.0 joins `pg_type`, `pg_enum`, `pg_range`, and parity-checked `runtime.contract_type_facets` for the caller's authorized operations.
- **Then:** `pgaaf_foundation::TypeCatalog` projects deduplicated `$defs` JSON Schema (`enum`, `minLength`, `maxLength`, `pattern`, `minimum`, `maximum`) to all eight surfaces without SQL string splitting. The Core MCP Tier (the default subset of operations returned by `tools/list`) passes `pgaaf_foundation::estimate_mcp_tokens <= 4_000`.

---

## 7. Technical Plan (Architecture)

```mermaid
---
title: PG 19 Custom Datatypes Data Flow and Crate Seams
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
    IR["pgaaf_forma::FormaTypeRef<br/>4-op app domains + [enums]"] --> T1["01_types.sql (Tx 1, Session Lock)<br/>Enum-Only DDL"]
    IR --> T2["02_tables_rls + 03_routines (Tx 2)<br/>Domains + Flat Tables + Optional Extensions + Facets"]
    IR --> GEN["Generated Rust ADTs<br/>crates/decisions/*/src/generated/mod.rs"]
    T1 --> PG["PostgreSQL 19.0 Kernel<br/>sha256_bytes, bounded_tstzrange,<br/>no_null_jsonb_object, command_receipt_v1"]
    T2 --> PG
    PG --> DISC["runtime.discover_surface()<br/>pg_type + active pg_enum + contract_type_facets"]
    DISC --> FND["pgaaf_foundation::TypeCatalog<br/>Deduplicated $defs (<= 4,000 tokens)"]
    FND --> SURF["All 8 Leaf Surface Crates (Zero PG Drivers)<br/>cli, http, mcp, web, tui, a2ui, rex, desktop-slint"]
    PG <--> STR["pgaaf_strata::PgWire / PgEnumWire / PgDomainWire<br/>primary + standby pools + PolicyEpochCoordinator"]
    AX["pgaaf_core_axioms (Zero Internal Deps)<br/>Sha256Digest, PgTstzRange, CommandReceiptV1"] --> STR
    AX --> GEN
    AX --> FND
```

Diagram summary: `pgaaf_forma::FormaTypeRef` emits enum-only `01_types.sql` (Tx 1), atomic domains plus flat tables and routines (Tx 2), and generated Rust ADTs. PostgreSQL 19.0 exposes active types through `runtime.discover_surface()` to `pgaaf_foundation::TypeCatalog` and all eight driver-free Leaf Surface Crates. `pgaaf_strata` bridges binary wire codecs to `pgaaf_core_axioms` value types (zero internal dependencies).

### 7.1. PostgreSQL 19.0 Kernel and Domain Type Contracts

All physical tables across `runtime`, `desk`, `atelier`, `b3zl`, `migration_staging`, `seam_vector`, and `seam_partman` keep flat scalar, domain, enum, or range columns. Kernel types live in `sql/kernel/02_runtime_schema.sql`:

- **`runtime.sha256_bytes` (`36 B`):** `CREATE DOMAIN runtime.sha256_bytes AS bytea NOT NULL CHECK (pg_catalog.octet_length(VALUE) = 32)`. This domain replaces `char(64)`, `atelier.sha256_hex`, bare `text`, and raw `bytea` across all five digest columns. Ad-hoc SQL uses built-in `pg_catalog.encode(col, 'hex')` and `pg_catalog.decode(hex, 'hex')`.
- **`runtime.bounded_tstzrange` (`25 B`):** `CREATE DOMAIN runtime.bounded_tstzrange AS tstzrange NOT NULL CHECK (NOT pg_catalog.isempty(VALUE) AND NOT pg_catalog.lower_inf(VALUE) AND NOT pg_catalog.upper_inf(VALUE) AND pg_catalog.lower_inc(VALUE) AND NOT pg_catalog.upper_inc(VALUE))`. It enforces canonical finite half-open `[start, end)` bounds so JSON `{"start","end"}` is lossless.
- **`runtime.no_null_jsonb_object`:** This domain enforces `A1` `64 KiB` UTF-8 text bounds, 0-indexed depth-8 nesting bounds, and `A3` nested-null prohibition across `*_fact.payload`, `runtime.outbox.payload_json`, and `runtime.command_idempotency.detail` ([0326](../03-research/0326-pg19-custom-datatypes-research.md)):

  ```sql
  CREATE DOMAIN runtime.no_null_jsonb_object AS jsonb NOT NULL
      CHECK (
          VALUE IS JSON OBJECT
          AND pg_catalog.octet_length(VALUE::text) <= 65536
          AND NOT pg_catalog.jsonb_path_exists(VALUE, '$.**{9}')
          AND NOT pg_catalog.jsonb_path_exists(VALUE, '$.** ? (@ == null)')
      );
  ```

  Root `$` is level 0, so eight nested keys pass and nine nested keys fail `$.**{9}`. Direct SQL violations raise `SQLSTATE 23514` (`check_violation`). At gateway ingress, `pgaaf_core_axioms::validate_jsonb_payload` rejects non-objects, nested `null`, depth `> 8`, and compact UTF-8 size `> 49152` (`48 KiB`, reserving 25% headroom for PG `jsonb::text` spacing) with `SQLSTATE P0013` (`RATE_OR_BUDGET_EXCEEDED`, HTTP `429`).
- **Kernel finite-state enums and non-null arrays:**
  - `runtime.surface_kind`: `ENUM ('cli', 'http', 'mcp', 'web', 'tui', 'desktop-slint', 'a2ui', 'rex')` (used by `runtime.surface_visibility_list`).
  - `runtime.surface_visibility_list`: `DOMAIN AS runtime.surface_kind[] NOT NULL CHECK (pg_catalog.cardinality(VALUE) > 0 AND pg_catalog.array_position(VALUE, NULL) IS NULL)` (`runtime.contract_metadata.surface_visibility`).
  - `runtime.no_null_ident_array`: `DOMAIN AS text[] NOT NULL CHECK (pg_catalog.array_position(VALUE, NULL) IS NULL)` (`contract_metadata.{required_roles,resource_key_columns}`, `principal_bindings.role_grants`).
  - `runtime.subscription_tier`: `ENUM ('starter', 'free', 'pro', 'enterprise')` (`runtime.tenant_entitlements.subscription_tier`).
  - `runtime.instance_status`: `ENUM ('active', 'suspended', 'archived')` (`runtime.app_instances.status`).
  - `runtime.surface_tier`: `ENUM ('kernel', 'gateway', 'domain')` (`runtime.error_catalog.surface_tier`).
  - `runtime.contract_type_kind`: `ENUM ('domain', 'enum', 'range')` (`runtime.contract_type_facets.type_kind`).
  - `runtime.migration_action`: `ENUM ('apply', 'upgrade', 'rollback')` (`runtime.schema_migrations.action`, added in `0529`).

### 7.2. Contract-Seam Composite runtime.command_receipt_v1 and Flat Idempotency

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

- **Flat idempotency columns:** `runtime.command_idempotency` stores `attempt_id uuid NOT NULL`, `public_id uuid NOT NULL`, `ledger_seq bigint NOT NULL`, and `detail runtime.no_null_jsonb_object NOT NULL`. These columns replace `receipt_json jsonb` and remove the temporary `'attempt_id'` sentinel from four of six templates.
- **Atomic `Commit` statement order:** Every `Commit` routine first probes the 7-day UTC `bucket_day` window ([0508 §4.5](0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md#45-native-pg-19-feature-target-partitioned-ledger-triggers-and-idempotency-boundary-ddl-q5)). A hit with matching `request_sha256` returns `replayed = true`, and a mismatch raises `SQLSTATE P0010` (`IDEMPOTENCY_PAYLOAD_MISMATCH`, HTTP `409`). Next, the routine pre-computes deterministic receipt fields before any entity write:
  - `attempt_id`: fresh `uuidv7()`.
  - `public_id`: fresh `uuidv7()` for create and `insert_temporal`, or `p_entity_id` for update.
  - `ledger_seq`: `1` for create on an `aggregate_head = true` entity (owning optimistic-concurrency `ledger_seq` and `*_fact`). Updates use `p_expected_ledger_seq + 1`, and `aggregate_head = false` create or `insert_temporal` commands use `0`.
  - `detail`: `jsonb_build_object('receipt_digest', receipt_digest, 'entity', '<entity_name>')`, where `receipt_digest` equals `pg_catalog.encode(request_sha256, 'base64url')` computed before mutation.

  The routine runs `INSERT INTO runtime.command_idempotency (...) ON CONFLICT ... DO SELECT` and compares the returned `attempt_id` against its own. Concurrent losers check `returned_request_sha256 = request_sha256`, raise `P0010` on mismatch, and otherwise return `replayed = true` with zero side effects. Only the winning writer mutates entity, ledger, and outbox rows before returning `replayed = false`.
- **Non-null return construction and evolution:** Generated PL/pgSQL routines never declare uninitialized `runtime.strict_command_receipt_v1` locals, because entry initialization raises `SQLSTATE 23502` (`not_null_violation`). Future breaking envelope changes add `runtime.command_receipt_v2` with dual-published `_v1`/`_v2` routines before switching `runtime.contract_metadata.proc_oid` and dropping `_v1`. That sequence avoids `SQLSTATE 42P13` (`invalid_function_definition`) and `SQLSTATE 2BP01` (`dependent_objects_still_exist`).

### 7.3. Permanent Optional Extension Tables and Linter Guardrails

To keep illegal migration-vs-extension states unrepresentable (refining `0329 §4.3`), `EntityDef` adds `extensions: Vec<OptionalExtensionDef>`. Each `OptionalExtensionDef` carries `{ table_name: String, column_name: String, type_ref: FormaTypeRef }`. Existing `SidecarDef` (`SidecarConvergence::ShadowSwap | VerticalExtension` in [0508](0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md), including `desk.work_item.priority`) remains unchanged for mandatory `1:1` backfills in `migration_staging`.

- **Schema, RLS reuse, and grants:** `pgaaf_forma` emits each `OptionalExtensionDef` (`atelier.model_project_latest_revision`, `desk.work_item_assignment`, `b3zl.bead_ownership`) in `02_tables_rls.sql` inside the owning domain schema. Each extension table shares the parent's `(tenant_id, app_instance_id, id)` primary key with `ON DELETE RESTRICT`. `pgaaf_forma` calls existing `runtime.ensure_tenant_instance_rls()` to enforce parent-identical `ENABLE` and `FORCE ROW LEVEL SECURITY` policies. `pgaaf_forma` grants `SELECT, INSERT, UPDATE, DELETE` to `pgaaf_kernel_exec`, and `SELECT` to `pgaaf_gateway_role` and `pgaaf_direct_operator`. A Tier 1 CI falsifier compares `pg_policies` expressions between parent and extension tables.
- **Upsert and `DELETE`-to-clear mutations:** `CommandDef` adds `extension_mutation: Option<ExtensionMutationDef>`. `ExtensionMutationDef` carries `{ extension, parent_entity, parent_id_param, mode: Upsert { param } | Clear }`. `Upsert` emits `INSERT ... ON CONFLICT (tenant_id, app_instance_id, id) DO UPDATE`, and `Clear` emits `DELETE` on the parent key. When `parent_entity` differs from `cmd.entity` (such as `atelier.register_revision` updating `atelier.model_project_latest_revision`), `commands.rs` resolves `id` from `parent_entity` by `parent_id_param` (`public_id`) and raises `SQLSTATE P0002` (`RESOURCE_NOT_FOUND`) if missing. `commands.rs` excludes `extension_mutation` parameters from base-table `INSERT`/`UPDATE` statements.
- **Bare-projection `LEFT JOIN` linter rule:** `crates/forma/src/linter.rs` (reusing `sqlparser = "0.53"`) exposes `lint_single_statement_with_extensions(context, sql, allowed_ext_tables: &BTreeSet<String>)`. `lint_sql` and `forma lint-sql` pass an empty set, while `FormaPackage::compile_ir` passes declared `OptionalExtensionDef` table names. The linter exempts `OuterJoinForbidden` only when right-side columns appear strictly as bare `SELECT` projections. It rejects right-side expressions, operators, `WHERE`, `CASE`, `GROUP BY`, `HAVING`, `ORDER BY`, window clauses, `migration_staging` **Sidecar Migration Tables**, and undeclared outer joins. Filtering queries use `INNER JOIN` (present) or `NOT EXISTS` (absent). `QueryDef.returns` adds `nullable: bool` on `ParamDef` so `gateway` decodes `Option<T>`.

### 7.4. Minimal FormaTypeRef Algebra and Two-Transaction 01_types.sql

- **Minimal `FormaTypeRef` (`Builtin | Domain | Enum`):** `ColumnDef` retains three optional TOML fields (`pg_type`, `domain`, `enum_ref`) resolved into a single `FormaTypeRef` (`Builtin | Domain | Enum`) via `ColumnDef::resolved_type_ref()` (`crates/forma/src/ir.rs`). `runtime.bounded_tstzrange` resolves as a `Domain`, and `runtime.command_receipt_v1` is a fixed kernel return type.
- **4-constraint app domain algebra and `[enums]`:** App-authored `[domains]` support `base`, `trim: bool` (default `false`), `min_len`, `max_len`, `ascii_pattern`, and inclusive `int_range = [min, max]`. Setting `trim = true` rejects leading or trailing 4-char ASCII whitespace on both sides (`VALUE = pg_catalog.btrim(VALUE, E' \t\n\r')` vs Rust `s.trim_matches([' ', '\t', '\n', '\r'])`) and stays server/Rust-enforced (not projected into JSON Schema). Length bounds use Unicode scalar counts (`pg_catalog.char_length` / `.chars().count()`). `ascii_pattern` permits `^...$` anchors, explicit ASCII classes (`[a-z0-9_-]`), quantifiers (`{m,n}`, `+`, `*`, `?`), and alternation (`|`). It bans unescaped `.`, `[^...]`, `[:...:]`, `\A`, `\z`, `(?...)`, `\w`, `\d`, backreferences, and lookaround. `crates/forma/src/ir.rs` checks `ascii_pattern` with a hand-written validator (zero `regex` dependency in `pgaaf-forma`).
- **Enum-only Tx 1 (`01_types.sql`) and atomic Tx 2 domains:** `SQLSTATE 55P04` applies strictly to `ALTER TYPE ... ADD VALUE` on enums, never to `CREATE DOMAIN`. `pgaaf_forma` renames `01_domains.sql` to `01_types.sql` (`pre_commit_tx = true`) containing only `CREATE SCHEMA IF NOT EXISTS`, `CREATE TYPE ... AS ENUM` (`pg_type`-guarded), and `ALTER TYPE ... ADD VALUE IF NOT EXISTS`. `CREATE DOMAIN` stays in `02_tables_rls.sql` (Tx 2) so domains commit or roll back atomically with tables, routines, and `runtime.contract_type_facets`. Refining `0329 §4.4`, `bundle_core_sql()` keeps all three units concatenated in `sql/kernel/03..05_*.sql` because fresh installs execute `CREATE TYPE ... AS ENUM` rather than `ADD VALUE`.
- **Session-locked `dba-ops` execution:** `dba-ops` connects directly (no transaction-mode pooler) and acquires a session-scoped `pg_advisory_lock` keyed on target schema name under `lock_timeout = '30s'`. An unlock cleanup guard releases the lock on exit. `dba-ops` commits `01_types.sql` in Tx 1 and applies `02_tables_rls.sql` plus `03_routines_metadata.sql` in Tx 2. After Tx 2 commits, a follow-up explicit `BEGIN`/`COMMIT` transaction atomically updates `runtime.schema_type_epoch` (`epoch + 1`, `ddl_timeline_id`, `ddl_lsn = pg_catalog.pg_current_wal_lsn()`) and emits `pg_notify('pgaaf_schema_type_epoch', ...)`. Enum value removals use a **shadow-type swap** (create a replacement enum, backfill via `migration_staging`, swap, and drop the old enum).

### 7.5. Zero-Driver Rust Wire Seam and Pool Cache Invalidation

- **Driver-free core types (`pgaaf_core_axioms`):** `crates/core-axioms` (`archify.config.json` `allow: []`) adds `time` (`default-features = false` to preserve `A4` purity without `OffsetDateTime::now_utc()`) and exports:
  - `DomainValidationError` (`EmptyValue`, `LengthOutOfBounds`, `PatternMismatch`, `IntOutOfRange`, `InvalidRangeBounds`, `InvalidDigestHex`, `NonObjectJson`, `NullJsonValue`, `JsonSizeExceeded`, `JsonDepthExceeded`, `UnknownEnumLabel`).
  - `Sha256Digest([u8; 32])` (`from_hex`, `from_bytes`, `as_bytes`, lowercase hex serde). `DecisionContext` (the pure command metadata passed to `Decide`) keeps `request_sha256: [u8; 32]` permanently.
  - `PgTstzRange` (`new` enforcing microsecond-truncated `start < end`, canonical `[)` RFC 3339 `{"start","end"}` serde).
  - `CommandReceiptV1 { public_id: Uuid, ledger_seq: i64, replayed: bool, detail: serde_json::Value }`.
  - `PgEnumLabel` (`const TYPE_SCHEMA`, `const TYPE_NAME`, `as_pg_label`, `from_pg_label`).
  - `PgDomainValue` (`const TYPE_SCHEMA`, `const TYPE_NAME`, `type Base`, `as_base`, `try_from_base`).
  - `validate_jsonb_payload(v: &serde_json::Value) -> Result<(), DomainValidationError>` (enforces object root, zero `Value::Null`, compact UTF-8 `<= 49152` bytes, and 0-indexed depth `<= 8`).
- **Coherent wire wrappers (`pgaaf_strata`):** `crates/strata` declares `postgres-types`, `bytes`, and `deadpool` directly. It avoids blanket-impl coherence conflicts (`E0119`) via three `#[repr(transparent)]` wrappers: `PgWire<T>` (concrete `ToSql`/`FromSql` with `Kind::Domain` unwrapping for `Sha256Digest`, `PgTstzRange`, `CommandReceiptV1`), `PgEnumWire<T: PgEnumLabel>`, and `PgDomainWire<T: PgDomainValue>`. Root `deny.toml` bans `postgres-types` outside `pgaaf-strata`, `pgaaf-conformance`, and `tokio-postgres`.
- **Post-commit durable epoch (`runtime.schema_type_epoch`):** Singleton `runtime.schema_type_epoch (id smallint PRIMARY KEY CHECK (id = 1), epoch bigint NOT NULL DEFAULT 1, ddl_timeline_id integer NOT NULL DEFAULT 1, ddl_lsn pg_lsn NOT NULL DEFAULT '0/0'::pg_lsn)` enforces `ENABLE` and `FORCE ROW LEVEL SECURITY`. Base `GRANT`s and RLS policies allow `SELECT` for `pgaaf_gateway_role` and `pgaaf_direct_operator`, and `ALL` for `pgaaf_migration_owner`. After Tx 2 commits, `dba-ops` atomically increments `epoch`, captures post-commit `(ddl_timeline_id, ddl_lsn)` (honoring `A6` Causal Token parity), and emits `pg_notify('pgaaf_schema_type_epoch', '{"epoch":...,"ddl_timeline_id":...,"ddl_lsn":...}')`.
- **Standby-safe pool invalidation and retry:** `PolicyEpochCoordinator` (the sharded `LISTEN` coordinator for principal policy revocations) gains a bounded exponential-backoff reconnect loop (`1s..30s`). It updates a shared `SchemaTypeEpochHandle` on startup and reconnect. `CausalReadRouter` (owning `primary_pool` and `standby_pool` with `WAIT FOR LSN` primary fallback) accepts `SchemaTypeEpochHandle` via a custom `PoolManager` wrapper. On recycle, trailing primary connections call `tokio_postgres::Client::clear_type_cache()` and `deadpool_postgres::StatementCache::clear()` and advance `local_epoch`. Lagging standby connections skip advancing `local_epoch` and skip clearing until `NOT pg_catalog.pg_is_in_recovery() OR (current_timeline = target_timeline_id AND pg_catalog.pg_last_wal_replay_lsn() >= target_ddl_lsn)`. On timeline mismatch, they force a clear. `pgaaf_strata::execute_with_type_cache_retry(pool, safety, f)` wraps the full transaction boundary on `SQLSTATE 0A000` (`cached plan must not change result type`, rolling back and clearing both caches before one retry). Under `RetrySafety::ReadOnlyOrIdempotent`, it also allows one post-execution retry on client-side OID/enum decode mismatch (note: a post-commit `Commit` retry returns `replayed = true`).

### 7.6. Single A5 discover_surface() to pgaaf_foundation::TypeCatalog

Type metadata lives in one dedicated table in `sql/kernel/02_runtime_schema.sql` with explicit `GRANT`s and `FORCE RLS` policies:

```sql
CREATE TABLE runtime.contract_type_facets (
    type_schema           text                         NOT NULL,
    type_name             text                         NOT NULL,
    type_kind             runtime.contract_type_kind   NOT NULL,
    facets_json           runtime.no_null_jsonb_object NOT NULL,
    active_enum_labels    runtime.no_null_ident_array  NOT NULL DEFAULT '{}',
    constraint_def_sha256 runtime.sha256_bytes         NOT NULL,
    PRIMARY KEY (type_schema, type_name)
);

ALTER TABLE runtime.contract_type_facets ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.contract_type_facets FORCE ROW LEVEL SECURITY;

GRANT SELECT ON TABLE runtime.contract_type_facets TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT ALL ON TABLE runtime.contract_type_facets TO pgaaf_migration_owner;

CREATE POLICY contract_type_facets_read ON runtime.contract_type_facets
    FOR SELECT TO pgaaf_gateway_role, pgaaf_direct_operator USING (true);
CREATE POLICY contract_type_facets_write ON runtime.contract_type_facets
    FOR ALL TO pgaaf_migration_owner USING (true) WITH CHECK (true);
```

- **Canonical `constraint_def_sha256` and 1-row view grain:** `03_routines_metadata.sql` and `runtime.v_contract_realization` (the 1-row-per-`proc_oid` diagnostic view asserted in `tier1_axioms` CI) compute the identical digest (yielding `sha256('')` for enums and ranges):

  ```sql
  pg_catalog.sha256(
      pg_catalog.convert_to(
          COALESCE(
              (SELECT pg_catalog.string_agg(
                  pg_catalog.pg_get_constraintdef(c.oid), E'\n'
                  ORDER BY pg_catalog.pg_get_constraintdef(c.oid)
              )
               FROM pg_catalog.pg_constraint c
               WHERE c.contypid = t.oid AND c.contype IN ('c', 'n')),
              ''
          ),
          'UTF8'
      )
  )
  ```

  `v_contract_realization` unwraps true arrays (`t.typlen = -1 AND t.typelem <> 0 AND t.typcategory = 'A'`) and domain base types (`typbasetype` when `typtype = 'd'`). It fails closed (`false`) if any non-`runtime` app domain or enum lacks a `contract_type_facets` row, mismatches `constraint_def_sha256`, or mismatches `pg_enum` labels.
- **No manual kernel seeding:** `discover_surface()` applies `active_enum_labels` intersection only for non-`runtime` schemas (where `contract_type_facets` rows exist). Kernel enums in `runtime` execute in single-transaction DDL and read live `pg_enum` directly.
- **Preserved 3-parameter `discover_surface()` and `TypeCatalog`:** `runtime.discover_surface(p_surface text DEFAULT 'all', p_client_major integer DEFAULT 3, p_mcp_tier text DEFAULT 'core')` preserves its exact signature and increments `schema_minor` from `2` to `3`. It adds `"types"` (camelCase JSON Schema `facets`: `minLength`, `maxLength`, `pattern`, `minimum`, `maximum`) and `"arg_specs"` (`{ name, type_ref, required }` with `required` derived from `pronargs - pronargdefaults`). `DiscoveryEnvelope` deserializes `"types"` into `TypeCatalog`, and `OperationArgSpec` replaces `CommandArgSpec`. `TypeCatalog` exposes four methods within `MCP_CORE_TOKEN_CAP = 4_000` (enforced by `pgaaf_foundation::estimate_mcp_tokens` in CI and MCP `tools/list` handling):
  - `to_json_schema(&self, type_ref: &str) -> serde_json::Value`
  - `defs_for_operations(&self, ops: &[DiscoveredOperation]) -> serde_json::Map<String, serde_json::Value>`
  - `coerce_arg(&self, type_ref: &str, raw: &str) -> Result<serde_json::Value, SurfaceError>` (superseding `coerce_sql_arg_value`, parsing `{"start","end"}` or `[start,end)` for `bounded_tstzrange` and 64-char hex for `sha256_bytes`)
  - `enum_labels(&self, type_ref: &str) -> Option<&[String]>`

---

## 8. Alternatives Considered

### 8.1. Alternative A: Stored Composite Columns With num_nulls Domain and Expression Indexes

- **Pros:** Groups related fields inside one table column and rejects partial nulls on construction.
- **Cons:** Adds `+24 B/row` (`+64.4%` heap bloat on 10,000 rows) and loses per-field `pg_stats` (20x planner selectivity underestimation without expression indexes). It also hits `SQLSTATE 0A000` on `ALTER ATTRIBUTE TYPE CASCADE` and leaks `NULL` into `NOT NULL` domain fields on `ALTER TYPE ... ADD ATTRIBUTE`.
- **Reason for Rejection:** Physical storage penalties and silent `A3` evolution leaks outweigh grouping convenience ([0328 §4.1](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#41-composite-type-placement-boundary-q1)).

### 8.2. Alternative B: Ban Composite Types Everywhere (Flat Scalar Returns or no_null_jsonb_object Receipts)

- **Pros:** Eliminates composite OID cache invalidation and `SQLSTATE 42P13` return-type upgrade coordination.
- **Cons:** Forfeits static `plpgsql_check` and `pg_catalog` verification on the four core command-receipt envelope fields (`public_id`, `ledger_seq`, `replayed`, `detail`).
- **Reason for Rejection:** Transient seam composites carry zero on-disk storage overhead, and extensible fields stay inside `detail` ([0328 §4.1](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#41-composite-type-placement-boundary-q1), [0329 §4.1](../03-research/0329-pg19-custom-datatypes-egm-resolution.md#41-b-01-runtimecommand_receipt_v1-and-42p13-upgrades-q1)).

### 8.3. Alternative C: Phased App-Only Rollout Keeping runtime Kernel Tables Frozen

- **Pros:** Narrower initial migration diff with fewer Tier 1 and Tier 2 (two-node replication) conformance fixture edits.
- **Cons:** Keeps four incompatible SHA-256 column types, retains the `char(64)` `btrim()` workaround in `pgaaf_strata` and `tier1_axioms.rs`, and leaves `runtime.contract_metadata.surface_visibility` as untyped `text[]`.
- **Reason for Rejection:** Remediating `runtime` and app schemas across five vertical-slice PR waves delivers one consistent catalog without a monolithic diff ([0328 §4.2](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#42-schema-remediation-scope-across-the-23-archify-tables-q2)).

### 8.4. Alternative D: Unconstrained jsonb Payloads or Per-Event Relational Subtype Tables

- **Pros:** Raw `jsonb` requires zero fixture cleanup. Relational subtype tables normalize every event field into typed columns.
- **Cons:** Raw `jsonb` allows nested `null` values that violate `A3`, whereas per-event subtype tables cause per-event table proliferation and add replay joins.
- **Reason for Rejection:** `runtime.no_null_jsonb_object` enforces `A3` zero-null semantics with zero extra event tables ([0328 §4.3](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#43-functional-programming-and-adt-codegen-depth-q3)).

### 8.5. Alternative E: Canonical runtime.sha256_hex (68 B) and Custom Kernel Hex Wrappers

- **Pros:** Human-readable in ad-hoc `psql` queries without calling `pg_catalog.encode(col, 'hex')`.
- **Cons:** Nearly doubles on-disk digest width (`68 B` vs `36 B`), adds hex case validation overhead, and duplicates built-in `encode`/`decode`.
- **Reason for Rejection:** `runtime.sha256_bytes` saves `47%` width, and built-in `encode`/`decode` satisfies Gate 3 minimality ([0328 §4.4](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#44-canonical-sha-256-kernel-domain-q4), [0329 §4.6](../03-research/0329-pg19-custom-datatypes-egm-resolution.md#46-b-06-and-b-07-sha256_bytes-completeness-and-no_null_jsonb_object-bounds-q6)).

### 8.6. Alternative F: Full 10-Operator FormaTypeRef AST or Unscoped Catalog Discovery

- **Pros:** Expresses both kernel and app domains in one DSL. Unscoped discovery avoids per-caller filtering SQL.
- **Cons:** Six of ten operators belong only to hand-authored `runtime` SQL, dual-generating `$defs` violates `A5`, and unscoped dumps risk breaching `MCP_CORE_TOKEN_CAP = 4_000`.
- **Reason for Rejection:** A 4-constraint app algebra plus parity-checked `contract_type_facets` keeps `discover_surface()` authoritative and compact ([0328 §4.5](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#45-meta-circular-pg_type-discovery-under-the-core-mcp-token-budget-q5), [0329 §4.2](../03-research/0329-pg19-custom-datatypes-egm-resolution.md#42-b-04-formatyperef-scope-and-typecatalog-single-source-of-truth-q2)).

### 8.7. Alternative G: Single-Transaction Enum DDL, pg_advisory_xact_lock, or Overloaded SidecarDef

- **Pros:** Avoids splitting `01_types.sql` into Tx 1 or adding `EntityDef.extensions`.
- **Cons:** Single-transaction enum DDL fails with `SQLSTATE 55P04`, and `pg_advisory_xact_lock` drops between Tx 1 and Tx 2. Overloading `SidecarDef` mixes mandatory `migration_staging` backfills (`default` required, `INNER JOIN`) with permanent optional `0..1` domain tables (`default` forbidden, `LEFT JOIN`, `DELETE`-to-clear), creating illegal state combinations.
- **Reason for Rejection:** Two-transaction execution under a session advisory lock and dedicated `OptionalExtensionDef` (refining [0329 §4.3](../03-research/0329-pg19-custom-datatypes-egm-resolution.md#43-b-02-verticalextension-unification-and-linterrs-left-join-rule-q3) while reusing `runtime.ensure_tenant_instance_rls()`) keep illegal states unrepresentable ([0328 §4.7–§4.8](../03-research/0328-pg19-custom-datatypes-grill-decisions.md#47-enum-evolution-and-sqlstate-55p04-migration-ordering-q7)).

### 8.8. Alternative H: Dynamic Atelier Binary Codecs Now or Pool-Wide Swap on NOTIFY

- **Pros:** Enables binary decoding for runtime-deployed `Atelier` apps immediately. Swapping pools clears caches without per-connection generation tags.
- **Cons:** `DomainRegistry` currently returns `404` for unknown dynamic schemas, leaving a dynamic codec as dead code. Swapping whole pools on ephemeral `NOTIFY` risks missed signals and TLS reconnect storms.
- **Reason for Rejection:** Deferring dynamic codecs avoids unused code, and durable post-commit epoch tracking with lazy per-connection clearing avoids reconnect storms ([0329 §4.5](../03-research/0329-pg19-custom-datatypes-egm-resolution.md#45-b-05-and-b-08-pool-cache-invalidation-and-dynamic-atelier-codecs-q5)).

---

## 9. Non-Functional Requirements

- **Security and Privacy (`A2`, `A3`):** Every optional extension table enforces `ENABLE` and `FORCE ROW LEVEL SECURITY` via `runtime.ensure_tenant_instance_rls()`. All SQL casts and `jsonb_path_exists` calls use `pg_catalog.` or explicit schema qualification under `search_path = pg_catalog, pg_temp`. `runtime.no_null_jsonb_object` enforces both the `64 KiB` UTF-8 cap and depth-8 cap inside PostgreSQL (`A1`), mirrored by `pgaaf_core_axioms::validate_jsonb_payload` (`48 KiB` compact headroom).
- **Performance and Latency:** Physical table columns pay `0 B` overhead for domains, `4 B` for enums, and `36 B` for `runtime.sha256_bytes` (`-47%` vs `68 B`), with `0 B` composite tax. A Wave 3 PG 19.0 microbenchmark (`200` inserts in one transaction on `pg_temp`) gates merge at `< 2.0 ms` p99 for both worst-case depth-8 and wide `64 KiB` node-count payloads. Lazy per-connection cache clearing avoids pool-wide TLS reconnect storms.
- **Rollout and Bootstrap Upgrade:** Rollout delivers five independently passing vertical-slice PR waves. Greenfield deployments apply `runtime.no_null_jsonb_object` directly on `*_fact` tables. Populated databases run a manual operator `ALTER DOMAIN ... ADD CONSTRAINT ... NOT VALID` step for forward-only enforcement. `runtime.schema_migrations.package_sha256` upgrades idempotently in Wave 3 by dropping its legacy regex `CHECK` before converting `char(64)` to `runtime.sha256_bytes`.

---

## 10. Risks and Limits

- **Wave 3/Wave 5 Rollback Limits:** Converting `runtime.schema_migrations.package_sha256` (`char(64)` -> `bytea`) and `runtime.command_idempotency` (`receipt_json` -> flat columns) is forward-only. Rollback requires restoring a pre-wave PG 19 snapshot (`pg_dump` or volume snapshot) before redeploying the previous gateway binary.
- **Orphan `pg_enum` Labels on Tx 2 Rollback:** If Tx 1 commits a new `pg_enum` label and Tx 2 rolls back, `discover_surface()` hides the label via `contract_type_facets.active_enum_labels`. Direct SQL writes could still insert that label while compiled Rust ADTs reject it. Operator recovery re-runs `dba-ops migrate apply` to complete Tx 2 or removes the label via a shadow-type swap.
- **Post-Tx-2 Epoch Crash Window and Standby WAL Lag:** If `dba-ops` crashes after Tx 2 commits before updating `runtime.schema_type_epoch`, pools keep stale caches until recovery. Operator recovery runs idempotent `dba-ops epoch-sync` to bump `(epoch, ddl_timeline_id, ddl_lsn)` and emit `NOTIFY`. On standbys, gating advancement on `NOT pg_is_in_recovery() OR (current_timeline = target_timeline_id AND pg_last_wal_replay_lsn() >= target_ddl_lsn)` prevents cache poisoning. `CausalReadRouter` and `execute_with_type_cache_retry` cover transient in-flight reads (a post-commit decode retry returns `replayed = true`).
- **Legacy `*_fact` Replay Under `NOT VALID`:** On populated databases upgraded forward-only with `NOT VALID`, historical `*_fact` rows may still contain nested JSON `null`. Decision-crate event replay decoders strip or default unknown legacy null keys via `Option<T>` when reading historical ledgers.
- **Core MCP Tier Token Ceiling (`<= 4,000` tokens):** If domain growth pushes deduplicated `$defs` over `MCP_CORE_TOKEN_CAP = 4_000`, `pgaaf_foundation::estimate_mcp_tokens` fails CI, and `crates/surfaces/mcp/src/lib.rs` returns JSON-RPC `-32603` with HTTP `500` at runtime (server catalog budget violation, ratified in `2026-12-21_DRIFT_RESOLUTION_DECISIONS.md` `q3`). Mitigation: demote non-essential operations from `mcp_tier = 'core'` to `'extended'`.
- **Session-Scoped `pg_advisory_lock` Requirements:** `dba-ops` must connect directly to PostgreSQL without transaction-mode pooling (PgBouncer) so the session lock survives across Tx 1 and Tx 2. Setting `lock_timeout = '30s'` prevents operator hangs.

---

## 11. Additional Resources

- [0307-pg19-server-only-relational-invariants.md](../03-research/0307-pg19-server-only-relational-invariants.md) — Verified PG 19.0 features vs reverted Beta 4 exclusions.
- [0326-pg19-custom-datatypes-research.md](../03-research/0326-pg19-custom-datatypes-research.md) — Live PostgreSQL 19.0 probes and Archify 23-table schema audit.
- [0328-pg19-custom-datatypes-grill-decisions.md](../03-research/0328-pg19-custom-datatypes-grill-decisions.md) — Locked `q1`–`q8` architecture decisions.
- [0329-pg19-custom-datatypes-egm-resolution.md](../03-research/0329-pg19-custom-datatypes-egm-resolution.md) — Locked `q1`–`q6` resolutions closing all 8 Elephant-Goldfish Model (EGM) review blockers.
- [0502-axiom-core-rejection-gate-and-workspace-dag.md](0502-axiom-core-rejection-gate-and-workspace-dag.md) — Ratified Axiom Core (`A1`–`A8`), Rejection Gate, and Cargo workspace DAG.
- [0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md](0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md) — `FormaIR`, native PG 19 DDL target, and **Sidecar Migration Table** rules.
- [0514-two-tier-pg19-harness-and-axiom-falsification-ci.md](0514-two-tier-pg19-harness-and-axiom-falsification-ci.md) — Two-tier local PG 19 Docker Compose harness (`55432`/`55433`/`55434`).

## 12. Future Improvements

- **Dynamic `Atelier` binary wire codec:** Once `crates/bin/gateway` adds dynamic `DomainRegistry` dispatch for runtime-deployed `Atelier` apps, unify `pgaaf_strata` on a single `pg_type` `Kind`-driven wire engine.
- **Batch `UNNEST` composite RPC inputs:** When bulk command ingestion workloads emerge, expose typed **Contract-Seam Composite** array parameters (`my_cmd_v1[]`) at routine seams while keeping physical tables flat.

---

## 13. Detailed Implementation Plan

### 13.1. Target Files (Waves 1–5)

#### 13.1.1. Wave 1: Core Value Types, Wire Seams, deny.toml, and Catalog Falsifiers

1. **`crates/core-axioms/Cargo.toml`**, **`crates/core-axioms/src/lib.rs`**, and **`Cargo.lock`** (`Modify`)
   - **Type / Scope:** Root zero-internal-dep crate (`pgaaf-core-axioms`)
   - **Proposed Changes:** Add `time = { version = "0.3", default-features = false, features = ["formatting", "parsing", "serde"] }` to `Cargo.toml`. Export `DomainValidationError`, `Sha256Digest([u8; 32])`, `PgTstzRange`, `CommandReceiptV1`, `PgEnumLabel`, `PgDomainValue`, and `validate_jsonb_payload`. Keep `#![forbid(unsafe_code)]`, zero DB deps, and `DecisionContext.request_sha256: [u8; 32]`.

2. **`crates/strata/Cargo.toml`**, **`crates/strata/src/wire.rs`** (`Create`), and **`crates/strata/src/lib.rs`** (`Modify`)
   - **Type / Scope:** PostgreSQL binary wire codec module (`pgaaf-strata`)
   - **Proposed Changes:** Declare `postgres-types = { version = "0.2", features = ["with-uuid-1", "with-serde_json-1"] }`, `bytes = "1"`, and `deadpool = "0.12"` in `crates/strata/Cargo.toml`. Implement `PgWire<T>` (encoding `PgTstzRange` PG-epoch microseconds via `bytes`, unwrapping `Kind::Domain` for `Sha256Digest`, `PgTstzRange`, and `CommandReceiptV1`/`strict_command_receipt_v1`), `PgEnumWire<T: PgEnumLabel>`, and `PgDomainWire<T: PgDomainValue>` in `wire.rs`. Re-export all three from `src/lib.rs` and test binary composite round-trips against `pg_temp`.

3. **`deny.toml`** (`Modify`)
   - **Type / Scope:** Workspace dependency guardrail
   - **Proposed Changes:** Ban `postgres-types` outside `wrappers = ["pgaaf-strata", "pgaaf-conformance", "tokio-postgres"]` so Cargo feature unification cannot leak driver crates across `A7`.

4. **`crates/conformance/tests/tier1_axioms.rs`**, **`crates/conformance/tests/static_dag_and_purity.rs`**, and **`crates/conformance/tests/wave1_surfaces.rs`** (`Modify`)
   - **Type / Scope:** Tier 1 live PG 19 and static workspace conformance tests
   - **Proposed Changes:** Load `04_atelier_app.sql` and `05_b3zl_app.sql` in `tier1_axioms.rs`. Add a catalog falsifier asserting zero columns on `relkind IN ('r', 'p')` across non-system schemas use `typtype = 'c'`, domain-over-composite, or composite arrays. Add `"postgres-types"` to `FORBIDDEN_PG_DRIVERS` in both `static_dag_and_purity.rs` (all 19 crates including Slint) and `wave1_surfaces.rs`.

5. **`GLOSSARY.md`** (`Modify`)
   - **Type / Scope:** Project domain glossary
   - **Proposed Changes:** Add **Contract-Seam Composite** and **FormaTypeRef**. Update **Surface Discovery Envelope** for scoped `pg_type` `$defs`, and distinguish permanent optional extension tables from temporary `migration_staging` **Sidecar Migration Tables**.

#### 13.1.2. Wave 2: Kernel Type/Facet DDL, Minimal FormaTypeRef, Linter Guardrails, and 01_types.sql

6. **`sql/kernel/02_runtime_schema.sql`** (`Modify`)
   - **Type / Scope:** Pre-requisite kernel domains, epoch table, and facet table
   - **Proposed Changes:** Create `runtime.contract_type_kind`, `runtime.sha256_bytes`, `runtime.no_null_jsonb_object`, and `runtime.no_null_ident_array`. Create `runtime.schema_type_epoch` (`id`, `epoch`, `ddl_timeline_id`, `ddl_lsn`) and `runtime.contract_type_facets`. Add `ENABLE` + `FORCE ROW LEVEL SECURITY`, base `GRANT SELECT` (`pgaaf_gateway_role`, `pgaaf_direct_operator`), `GRANT ALL` (`pgaaf_migration_owner`), and matching RLS policies on both tables.

7. **`crates/forma/src/ir.rs`** and **`crates/forma/src/lib.rs`** (`Modify`)
   - **Type / Scope:** `FormaIR` model, validator, and unit tests (`pgaaf-forma`)
   - **Proposed Changes:** Add `FormaTypeRef` (`Builtin | Domain | Enum`), `[enums.<name>]` (`labels = [...]`), and `[domains.<name>]` (`base`, `trim`, `min_len`, `max_len`, `ascii_pattern`, inclusive `int_range = [min, max]`). Keep legacy `pg_type`/`check` parsing temporarily until Wave 4 item 17 removes it. Support `enum = "schema.name"` on `ColumnDef`/`ParamDef`, `nullable: bool` on `ParamDef`, and hand-written `ascii_pattern` checks (banning `.`, `[^...]`, `[:...:]`). Add `EntityDef.extensions: Vec<OptionalExtensionDef>` (`{ table_name, column_name, type_ref }`) and `CommandDef.extension_mutation: Option<ExtensionMutationDef>`, and update `sample_ir()` literals in `crates/forma/src/lib.rs`.

8. **`crates/forma/src/linter.rs`** (`Modify`)
   - **Type / Scope:** Static SQL 3VL linter (`pgaaf-forma`, reusing `sqlparser = "0.53"`)
   - **Proposed Changes:** Add `lint_single_statement_with_extensions(context, sql, allowed_ext_tables: &BTreeSet<String>)` (while `lint_sql` / `forma lint-sql` pass an empty set). Permit `LEFT JOIN` only for declared `OptionalExtensionDef` tables whose right-side columns appear strictly as bare `SELECT` projections. Reject right-side expressions, `WHERE`, `CASE`, `GROUP BY`, `HAVING`, `ORDER BY`, window clauses, `migration_staging` tables, and undeclared outer joins, with unit tests.

9. **`crates/forma/src/codegen_sql/mod.rs`**, **`crates/forma/src/codegen_sql/tables.rs`**, **`crates/forma/src/codegen_sql/sidecars.rs`**, **`crates/forma/src/codegen_sql/routines.rs`**, **`crates/forma/src/codegen_sql/commands.rs`**, and **`crates/forma/src/codegen_sql/helpers.rs`** (`Modify`)
   - **Type / Scope:** Native PG 19 SQL generator (`pgaaf-forma`)
   - **Proposed Changes:** Emit enum-only `01_types.sql` (`CREATE SCHEMA`, `CREATE TYPE ... AS ENUM`, `ADD VALUE IF NOT EXISTS`), keeping `CREATE DOMAIN` in `02_tables_rls.sql` and `bundle_core_sql()` complete. Adapt `sidecars.rs` (`c.resolved_pg_type()`) to `FormaTypeRef`. Emit `OptionalExtensionDef` tables in `02_tables_rls.sql` calling `runtime.ensure_tenant_instance_rls()` with `SELECT, INSERT, UPDATE, DELETE` grants to `pgaaf_kernel_exec`. Emit `Upsert`/`Clear` SQL (plus cross-entity `parent_id_param` `P0002` lookup, excluding extension params from base `INSERT`/`UPDATE`) in `commands.rs`. Emit `runtime.contract_type_facets` upserts with camelCase `facets_json` keys and canonical PG-computed `constraint_def_sha256`.

10. **`crates/forma/src/codegen_rust.rs`** and **`crates/forma/src/package.rs`** (`Modify`)
    - **Type / Scope:** Rust ADT generator and package manifest (`pgaaf-forma`)
    - **Proposed Changes:** Generate Rust `enum`s (`PgEnumLabel`, `#[serde(rename = "...")]`) and `TryFrom` domain newtypes (`PgDomainValue`, `#[serde(try_from = "String", into = "String")]`, `trim_matches([' ', '\t', '\n', '\r'])`). Emit `regex::Regex` / `OnceLock` imports conditionally only when `ascii_pattern` domains exist. Emit `Option<T>` on `<Entity>Slice` for `OptionalExtensionDef` and `#[serde(skip_serializing_if = "Option::is_none")]`. In `package.rs`, add `pub pre_commit_tx: bool` on `GeneratedSqlUnit`/`ManifestSqlUnit`, pass declared extension tables to `lint_single_statement_with_extensions`, and synthesize check linting for structured domains.

11. **`crates/bin/dba-ops/src/main.rs`** and **`crates/conformance/tests/tier1_axioms.rs`** (`Modify`)
    - **Type / Scope:** Operator migration CLI (`pgaaf-bin-dba-ops`) and Wave 2 migration tests
    - **Proposed Changes:** Add session-scoped `pg_advisory_lock(pg_catalog.hashtextextended('pgaaf:migrate:' || $1, 0))` (`$1` = target schema) to `cmd_migrate_apply`. Switch `cmd_migrate_apply_atelier` from `pg_advisory_xact_lock` to the same session lock (`lock_timeout = '30s'`, unlock guard). Commit `01_types.sql` in Tx 1 and `02_tables_rls.sql` + `03_routines_metadata.sql` in Tx 2. Run post-commit explicit `BEGIN`/`COMMIT` `UPDATE runtime.schema_type_epoch` (`epoch + 1`, `ddl_timeline_id`, `ddl_lsn = pg_current_wal_lsn()`) plus `pg_notify('pgaaf_schema_type_epoch', ...)` and add idempotent `dba-ops epoch-sync`. Update `GeneratedSqlUnit` literals and `B3ZL_IR_SHA256` (the hardcoded `b3zl` verification digest in `dba-ops`), update `FormaIR`/`ColumnDef` literals in `tier1_axioms.rs`, and add `55P04` + lock-cleanup tests.

12. **`forma/dist/**`** (`Modify`/`Delete` superseded hash dirs), **`sql/kernel/03_ledgerdesk_reference.sql`**, **`sql/kernel/04_atelier_app.sql`**, **`sql/kernel/05_b3zl_app.sql`**, **`crates/decisions/ledgerdesk/src/generated/mod.rs`**, **`crates/decisions/atelier/src/generated/mod.rs`**, and **`crates/decisions/b3zl/src/generated/mod.rs`** (`Modify`, regenerated)
    - **Type / Scope:** Regenerated Wave 2 artifacts
    - **Proposed Changes:** Regenerate all packages after renaming `01_domains.sql` -> `01_types.sql` and remove superseded `forma/dist/<old_sha256>/` directories so `static_dag_and_purity` passes.

#### 13.1.3. Wave 3: runtime Kernel Remediation and Call-Site Cutover

13. **`sql/kernel/02_runtime_schema.sql`**, **`crates/forma/src/codegen_sql/helpers.rs`**, **`crates/forma/src/codegen_sql/routines.rs`**, **`forma/dist/**`** (`Modify`/`Delete` superseded hash dirs), **`sql/kernel/03_ledgerdesk_reference.sql`**, **`sql/kernel/04_atelier_app.sql`**, and **`sql/kernel/05_b3zl_app.sql`** (`Modify`)
    - **Type / Scope:** PostgreSQL 19.0 kernel DDL, SQL codegen helpers, and regenerated bundles
    - **Proposed Changes:** Define `runtime.bounded_tstzrange`, `runtime.surface_kind`, `runtime.surface_visibility_list`, `runtime.subscription_tier` (`starter`, `free`, `pro`, `enterprise`), `runtime.instance_status`, and `runtime.surface_tier`. Upgrade `runtime.schema_migrations.package_sha256` inside an `atttypid = 'pg_catalog.bpchar'::regtype` `DO` block that drops any `pg_constraint` `CHECK` before `ALTER COLUMN ... USING pg_catalog.decode(pg_catalog.btrim(package_sha256), 'hex')`. Migrate `command_idempotency.request_sha256`, `outbox.payload_json`, `tenant_entitlements.subscription_tier`, `app_instances.status`, `error_catalog.surface_tier`, `contract_metadata.surface_visibility` (`runtime.surface_visibility_list` + `DEFAULT` cast), and `contract_metadata.{required_roles,resource_key_columns}` + `principal_bindings.role_grants` (`runtime.no_null_ident_array`). Update `discover_surface()` (`p_surface = 'all' OR p_surface::runtime.surface_kind = ANY(v.surface_visibility)`), add `format_pg_surface_kind_array` in `helpers.rs` for `routines.rs`, update `format_ledger_payload_jsonb`, and regenerate bundles.

14. **`crates/strata/src/lib.rs`**, **`crates/bin/dba-ops/Cargo.toml`**, **`crates/bin/dba-ops/src/main.rs`**, **`crates/bin/gateway/src/lib.rs`**, **`crates/bin/gateway/src/backend.rs`**, **`crates/conformance/Cargo.toml`**, **`crates/conformance/src/harness.rs`**, **`crates/conformance/tests/tier1_axioms.rs`**, and **`crates/conformance/tests/wave1_surfaces.rs`** (`Modify`)
    - **Type / Scope:** Kernel digest/enum callers and conformance fixtures
    - **Proposed Changes:** Add `pgaaf-core-axioms` to `dba-ops/Cargo.toml` and move `pgaaf-core-axioms`/`pgaaf-strata` to `[dependencies]` in `conformance/Cargo.toml`. Remove `btrim(package_sha256)` workarounds and bind `PgWire<Sha256Digest>` across `verify_schema_hash`, `dba-ops`, `gateway/src/lib.rs`, `harness.rs`, `tier1_axioms.rs`, and `wave1_surfaces.rs`. Cast `required_roles::text[]` in `gateway/src/backend.rs` (`verify_contract_roles`, `subscribe_events`), call `validate_jsonb_payload` (`P0013` / HTTP `429`), and remove nested JSON `null` keys from fixtures. Add the 6-case `no_null_jsonb_object` test, depth-9 rejection test, and `< 2.0 ms` p99 microbenchmark (200 inserts on `pg_temp`, both depth-8 and wide `64 KiB` node-count payloads).

#### 13.1.4. Wave 4: App Schemas (desk, atelier, b3zl), seam_partman, and Optional Extensions

15. **`forma/ledgerdesk/forma.toml`**, **`forma/ledgerdesk/models/work_item.toml`**, **`forma/atelier/forma.toml`**, **`forma/atelier/models/atelier.toml`**, **`forma/b3zl/forma.toml`**, and **`forma/b3zl/models/b3zl.toml`** (`Modify`)
    - **Type / Scope:** Declarative Forma domain models
    - **Proposed Changes:** Convert `[domains]` to the 4-constraint algebra: `desk.work_title` (`trim = true, min_len = 1, max_len = 200`), `desk.work_priority` (`base = "smallint", int_range = [0, 4]`), `desk.assignee_name` (`trim = true, min_len = 1, max_len = 120`), `atelier.project_slug` (`ascii_pattern = "^[a-z][a-z0-9_-]{1,63}$"`), `b3zl.bead_label` (`trim = true, min_len = 1, max_len = 160`), and `b3zl.owner_name` (`trim = true, min_len = 1, max_len = 120`). Declare `[enums]`: `desk.work_item_status` (`open`, `assigned`, `in_progress`, `done`, `archived`), `atelier.project_status` (`draft`, `verified`, `published`, `archived`), `atelier.release_channel` (`canary`, `beta`, `stable`), `b3zl.bead_state` (`open`, `active`, `done`, `archived`), `b3zl.relation_kind` (`depends_on`, `blocks`, `refines`, `relates_to`), and `b3zl.warp_strand` (`primary`, `main`, `experiment`, `hotfix`). Convert `atelier.model_revision.forma_ir_sha256` to `runtime.sha256_bytes`, temporal columns to `runtime.bounded_tstzrange`, and `*_fact.payload` to `runtime.no_null_jsonb_object`. Move `latest_ir_sha256`, `assignee`, and `owner` off base tables into `[[entities.<e>.extensions]]` (`atelier.model_project_latest_revision.latest_ir_sha256`, `desk.work_item_assignment.assignee`, `b3zl.bead_ownership.owner`). Configure `extension_mutation` on `assign_work_item`, `register_revision` (cross-entity `parent_id_param = "project_id"`), `create_bead`, and `transition_bead`. Drop `latest_ir_sha256` from `update_project_status`. Add `unassign_work_item` (`UpdateEntity`, `set_columns = { status = "'open'" }`, `Clear`, `desk_operator`, `core`) and `clear_bead_owner` (`UpdateEntity`, `Clear`, `b3zl_operator`, `core`). Switch `list_*`/`get_*` queries to bare `LEFT JOIN` projections (`nullable = true`) and remove `::text` casts.

16. **`forma/dist/**`** (`Modify`/`Delete` superseded hash dirs), **`sql/kernel/03_ledgerdesk_reference.sql`**, **`sql/kernel/04_atelier_app.sql`**, **`sql/kernel/05_b3zl_app.sql`**, **`crates/decisions/ledgerdesk/src/generated/mod.rs`**, **`crates/decisions/atelier/src/generated/mod.rs`**, and **`crates/decisions/b3zl/src/generated/mod.rs`** (`Modify`, regenerated)
    - **Type / Scope:** Committed generated SQL and Rust artifacts
    - **Proposed Changes:** Regenerate deterministically from updated Forma models, remove superseded hash directories, and check zero drift.

17. **`crates/forma/src/ir.rs`**, **`crates/decisions/atelier/Cargo.toml`**, **`Cargo.lock`**, **`crates/decisions/ledgerdesk/src/lib.rs`**, **`crates/decisions/atelier/src/lib.rs`**, **`crates/decisions/b3zl/src/lib.rs`**, **`crates/bin/gateway/src/registry.rs`**, **`crates/bin/dba-ops/src/main.rs`**, **`crates/conformance/tests/static_dag_and_purity.rs`**, and **`crates/conformance/tests/wave4_consumer_apps.rs`** (`Modify`)
    - **Type / Scope:** Legacy parser cleanup, pure decision crates (`A4`), Wave 4 callers, and Wave 4 tests
    - **Proposed Changes:** Remove the temporary Wave 2 legacy `pg_type`/`check` parser shim from `crates/forma/src/ir.rs`. Add `regex = "1"` to `crates/decisions/atelier/Cargo.toml`. Remove duplicated validators in decision crates and consume generated enums, newtypes, `PgTstzRange`, `Sha256Digest`, and `Option<T>`. In `gateway/src/registry.rs`, decode `Option<T>` query projections and omit `None` keys (`#[serde(skip_serializing_if = "Option::is_none")]`, keeping `tui` `WorkItemRow` compatible). In `dba-ops/src/main.rs`, update `atelier.list_revisions`, cast `rw.channel::text = $2` in `cmd_migrate_apply_atelier` (`atelier.list_releases()`), and sync `B3ZL_IR_SHA256`. Update `static_dag_and_purity.rs` and add `FORCE RLS` parity, `DELETE`-to-clear (`unassign_work_item`, `clear_bead_owner`), and `bounded_tstzrange` tests in `wave4_consumer_apps.rs`.

18. **`sql/seams/04_pg_partman_a3_seam.sql`** and **`crates/conformance/tests/optional_seams.rs`** (`Modify`)
    - **Type / Scope:** Opt-in `pg_partman` seam (Gate 5 optional extension lane)
    - **Proposed Changes:** Convert `seam_partman.audit_fact.payload_hash` from `text` to `runtime.sha256_bytes` and update `optional_seams.rs` assertions.

#### 13.1.5. Wave 5: runtime.command_receipt_v1, Pool Cache Invalidation, and TypeCatalog

19. **`sql/kernel/02_runtime_schema.sql`** (`Modify`)
    - **Type / Scope:** Receipt composite, flat idempotency, and `discover_surface()` DDL
    - **Proposed Changes:** Define `runtime.command_receipt_v1` and `runtime.strict_command_receipt_v1`. Migrate `runtime.command_idempotency` to flat `NOT NULL` columns (`attempt_id`, `public_id`, `ledger_seq`, `detail`). Update `runtime.v_contract_realization` with correlated `bool_and(...)` `constraint_hash_matches` unwrapping true arrays (`typlen = -1 AND typelem <> 0 AND typcategory = 'A'`) and `typbasetype`, failing closed on missing app `contract_type_facets` rows. Update `runtime.discover_surface(text DEFAULT 'all', integer DEFAULT 3, text DEFAULT 'core')` to emit `schema_minor = 3`, `"types"`, and `"arg_specs"` (`type_ref` + `required` via `pronargs - pronargdefaults`).

20. **`crates/forma/src/codegen_sql/routines.rs`**, **`crates/forma/src/codegen_sql/commands.rs`**, **`forma/dist/**`** (`Modify`/`Delete` superseded hash dirs), **`sql/kernel/03_ledgerdesk_reference.sql`**, **`sql/kernel/04_atelier_app.sql`**, **`sql/kernel/05_b3zl_app.sql`**, **`crates/decisions/ledgerdesk/src/generated/mod.rs`**, **`crates/decisions/atelier/src/generated/mod.rs`**, and **`crates/decisions/b3zl/src/generated/mod.rs`** (`Modify`)
    - **Type / Scope:** Generated `Commit` routine templates (`pgaaf-forma`) and regenerated outputs
    - **Proposed Changes:** Switch all six `CommandKind` templates to `RETURNS runtime.strict_command_receipt_v1`. Emit the 7-day `bucket_day` probe plus atomic `attempt_id` `ON CONFLICT DO SELECT` flow in §7.2 (including concurrent-loser `request_sha256` `P0010` check, `ledger_seq = 0` for non-aggregate/temporal, deterministic `detail`). Remove `receipt_json` and `'attempt_id'` sentinel, and regenerate all outputs.

21. **`crates/strata/src/lib.rs`** and **`crates/bin/gateway/src/lib.rs`** (`Modify`)
    - **Type / Scope:** Pool lifecycle, `PolicyEpochCoordinator`, and `CausalReadRouter` wiring
    - **Proposed Changes:** Define `SchemaTypeEpochHandle` (storing `(epoch, ddl_timeline_id, ddl_lsn)`) and construct it before `CausalReadRouter::new(..., epoch_handle)` and `PolicyEpochCoordinator::start(..., epoch_handle)` in `gateway/src/lib.rs`. Add bounded exponential-backoff reconnect (`1s..30s`) to `PolicyEpochCoordinator::start`, subscribing to `pgaaf_schema_type_epoch` and hydrating on startup and reconnect. Wrap `deadpool::managed::Manager` in a custom `PoolManager` preserving `clear_type_cache()` and `statement_cache.clear()`, advancing standby `local_epoch` only when `NOT pg_is_in_recovery() OR (current_timeline = target_timeline_id AND pg_last_wal_replay_lsn() >= target_ddl_lsn)`. Add `execute_with_type_cache_retry(pool, RetrySafety::{PreExecutionOnly, ReadOnlyOrIdempotent}, f)` matching `0A000` `cached plan must not change result type` and client-side OID/enum decode mismatches.

22. **`crates/foundation/src/lib.rs`**, **`crates/bin/gateway/src/registry.rs`**, **`crates/bin/gateway/src/backend.rs`**, **`crates/bin/cli/src/contract.rs`**, and **`crates/bin/cli/src/main.rs`** (`Modify`)
    - **Type / Scope:** Surface discovery hub, gateway decoders, and CLI contract/tests
    - **Proposed Changes:** Add `#[serde(default, rename = "types")] pub type_catalog: TypeCatalog` on `DiscoveryEnvelope`, replace `CommandArgSpec` with `OperationArgSpec`, implement `to_json_schema`, `defs_for_operations`, `coerce_arg` (superseding `coerce_sql_arg_value`), and `enum_labels`, and remove `split_top_level_commas` / `parse_operation_args_with_options`. Decode `PgWire<CommandReceiptV1>` in `gateway/src/{registry,backend}.rs` (keeping `atelier.register_revision` top-level `forma_ir_sha256` and `compiled_sql_units` JSON keys intact) and call `execute_with_type_cache_retry`. Pass `&TypeCatalog` into `pgaaf_surface_cli::coerce_arg_value` from `bin/cli/src/contract.rs` (mapping `Err` to exit code `64` / `INVALID_ARGUMENT`), and update `DiscoveryEnvelope`/`DiscoveredOperation` test literals in `bin/cli/src/main.rs`.

23. **`crates/surfaces/http/src/openapi.rs`**, **`crates/surfaces/http/src/lib.rs`**, **`crates/surfaces/mcp/src/types.rs`**, **`crates/surfaces/mcp/src/lib.rs`**, **`crates/surfaces/mcp/src/tests.rs`**, **`crates/surfaces/cli/src/lib.rs`**, **`crates/surfaces/web/src/router.rs`**, **`crates/surfaces/web/src/views.rs`**, **`crates/surfaces/web/src/lib.rs`**, **`crates/surfaces/tui/src/ui.rs`**, **`crates/surfaces/tui/src/lib.rs`**, **`crates/surfaces/a2ui/src/lib.rs`**, **`crates/surfaces/rex/src/lib.rs`**, and **`crates/surfaces/desktop-slint/src/lib.rs`** (`Modify`)
    - **Type / Scope:** All eight Leaf Surface Crates
    - **Proposed Changes:** Project `$defs` from `TypeCatalog::defs_for_operations` and remove duplicated `match base_type` switches in `http/src/openapi.rs`, `mcp/src/types.rs`, `cli/src/lib.rs` (`coerce_arg_value` taking `&TypeCatalog`), `web/src/views.rs`, and `tui/src/ui.rs`. Update `operation_to_mcp_tool` callers in `mcp/src/lib.rs` and `DiscoveryEnvelope`/`DiscoveredOperation` literals in `http/src/lib.rs`, `mcp/src/tests.rs`, `web/src/{router,lib}.rs`, `tui/src/lib.rs`, `a2ui/src/lib.rs`, `rex/src/lib.rs`, and `desktop-slint/src/lib.rs`.

24. **`crates/conformance/tests/tier1_axioms.rs`**, **`crates/conformance/tests/wave1_surfaces.rs`**, and **`crates/conformance/tests/tier2_distributed.rs`** (`Modify`)
    - **Type / Scope:** End-to-end Tier 1, surface, and Tier 2 replication conformance suites
    - **Proposed Changes:** Update `tier1_axioms.rs` receipt decoders to `PgWire<CommandReceiptV1>` and `schema_version` assertion to `"3.3"`. Test `strict_command_receipt_v1` partial-null rejection, concurrent-loser `P0010` mismatch, replay (`replayed = true`), and Tx 2 orphan `pg_enum` hiding. Test `estimate_mcp_tokens <= 4_000` with `$defs`, `64 KiB` / depth-8 rejection (`P0013` / HTTP `429`), and live pooled DDL reload across primary and standby (`CausalReadRouter` WAL-lag safety) with zero `0A000` failures.

---

### 13.2. Verification Plan

- **Per-Wave Checkpoints (every wave must pass independently before merging):**
  - **Wave 1:** `cargo test`, `cargo deny --exclude pgaaf-surface-desktop-slint check`, `static_dag_and_purity`, `wave1_surfaces`, and `tier1_axioms` stored-composite falsifier.
  - **Wave 2:** `cargo test`, `forma check --drift` on all three apps, `static_dag_and_purity`, `linter.rs` 3VL unit tests, and `tier1_axioms` `55P04` + lock-cleanup + `FORCE RLS` tests.
  - **Wave 3:** `cargo test`, `tier1_axioms` (6-case `no_null_jsonb_object`, depth-9 rejection, `< 2.0 ms` p99 depth-8 + wide `64 KiB` benchmark, `schema_migrations` bootstrap idempotency), and `wave1_surfaces`.
  - **Wave 4:** `cargo test`, `forma check --drift` on all three apps, `static_dag_and_purity`, `wave4_consumer_apps` (optional extension `FORCE RLS` parity, `DELETE`-to-clear, `bounded_tstzrange` bounds), and opt-in `optional_seams`.
  - **Wave 5:** Full suite below across all 19 workspace crates and Tier 2 two-node primary/standby replication.
- **Compilation, Static Analysis, and Drift Gates:**
  - `cargo build --workspace`, `cargo test` (18 headless `default-members` under `A8`), and `cargo test -p pgaaf-surface-desktop-slint`.
  - `cargo clippy --all-targets -- -D warnings` (`A4` pure decision crate check).
  - `cargo deny --exclude pgaaf-surface-desktop-slint check` (excludes GUI Slint crate per `A8` headless CI). `static_dag_and_purity` enforces `A7` across all 19 crates including Slint.
  - `cargo test --package pgaaf-conformance --test static_dag_and_purity` and blocking Archify check (`node <archify.mjs> code-analysis check . --language rust --config archify.config.json --baseline analysis-baseline.json --fail-on warning`, wired in `.github/workflows/ci.yml` and `scripts/local-ci.sh`).
  - `cargo run --bin forma -- check --drift --manifest forma/<app>/forma.toml --out forma/dist --rust-out crates/decisions/<app>/src/generated/mod.rs --sql-bundle-out sql/kernel/<bundle>.sql` for `ledgerdesk`, `atelier`, and `b3zl`.
- **Tier 1 Live PG 19 Conformance (Local harness in [0514](0514-two-tier-pg19-harness-and-axiom-falsification-ci.md), default `PGAAF_PRIMARY_DSN` on `127.0.0.1:55432`, overridable to `5432`):**
  - `cargo test --package pgaaf-conformance --test tier1_axioms -- --nocapture` (stored-composite ban, 6-case `no_null_jsonb_object`, depth-9 cap, `< 2.0 ms` p99 benchmark, `bounded_tstzrange` bounds, optional extension `pg_policies` parity, `55P04` rollout + Tx 2 orphan hiding, `v_contract_realization` hash/enum parity).
  - `PGAAF_SEAMS_DSN=postgres://...@127.0.0.1:55434/... cargo test --package pgaaf-conformance --test optional_seams -- --ignored --nocapture` (opt-in PG 19 instance with `pg_partman` and `pgvector` installed).
  - `cargo test --package pgaaf-conformance --test wave1_surfaces -- --test-threads=1 --nocapture` and `--test wave4_consumer_apps` (`TypeCatalog` `$defs` and `MCP_CORE_TOKEN_CAP <= 4_000`).
- **Tier 2 Distributed Conformance (`PGAAF_PRIMARY_DSN` on `55432` + `PGAAF_STANDBY_DSN` streaming standby on `55433`):**
  - `cargo test --package pgaaf-conformance --test tier2_distributed -- --test-threads=1 --nocapture` (live `ALTER TYPE` / `ALTER DOMAIN` reload across `primary_pool` and `standby_pool` with zero `0A000` errors and intact `(timeline_id, lsn)` causal reads).

---

<!-- Provenance: Indicates initial structural drafting via EGM. -->

*Drafted with EGM*
