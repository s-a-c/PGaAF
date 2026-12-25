---
type: spec
title: Forma Input IR, Native PG 19 DDL Target, and NOT NULL Sidecar Migrations
description: Normative PGaAF v3 spec for Forma TOML IR, FormaPackage artifacts, dual PG 19 and Rust codegen, SQL 3VL linting, and NOT NULL sidecar migrations.
tags: [architecture, forma, postgresql-19, rust, codegen, sql-linter, migrations, s-1004]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0307, docs/0314, docs/0316, docs/0319, docs/0501, docs/0502, docs/0504, docs/0507, docs/0598]
---

# Forma Input IR, Native PG 19 DDL Target, and NOT NULL Sidecar Migrations

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Forma Declarative Input Format and Content-Addressed Package Schema (q1)](#41-forma-declarative-input-format-and-content-addressed-package-schema-q1)
  - [4.2. Dual Projection Coupling Between PG 19 Commit Routines and Rust DecisionSlice (q2)](#42-dual-projection-coupling-between-pg-19-commit-routines-and-rust-decisionslice-q2)
  - [4.3. Static SQL 3VL Linter Tool and Routine Verification Split (q3)](#43-static-sql-3vl-linter-tool-and-routine-verification-split-q3)
  - [4.4. TRIZ migration_staging 1:1 PK Sidecar Migration and Convergence Protocol (q4)](#44-triz-migration_staging-11-pk-sidecar-migration-and-convergence-protocol-q4)
  - [4.5. Native PG 19 Feature Target, Partitioned Ledger Triggers, and Idempotency Boundary DDL (q5)](#45-native-pg-19-feature-target-partitioned-ledger-triggers-and-idempotency-boundary-ddl-q5)
- [5. Routine Choices](#5-routine-choices)
- [6. Normative Forma IR, Dual Codegen, and Migration Reference](#6-normative-forma-ir-dual-codegen-and-migration-reference)
  - [6.1. Canonical TOML FormaIR and FormaPackage Manifest](#61-canonical-toml-formair-and-formapackage-manifest)
  - [6.2. Dual PG 19 DDL and Rust DecisionSlice Projection](#62-dual-pg-19-ddl-and-rust-decisionslice-projection)
  - [6.3. Static SQL 3VL Linter and Two-Stage Routine Verification](#63-static-sql-3vl-linter-and-two-stage-routine-verification)
  - [6.4. Four-Phase NOT NULL Sidecar Migration Protocol](#64-four-phase-not-null-sidecar-migration-protocol)
  - [6.5. Partitioned A3 Ledger Triggers, Idempotency Boundary DDL, and Apply Contract](#65-partitioned-a3-ledger-triggers-idempotency-boundary-ddl-and-apply-contract)
- [7. Verified Facts](#7-verified-facts)
- [8. Mechanical Falsification and CI Gates](#8-mechanical-falsification-and-ci-gates)
- [9. Risks](#9-risks)
- [10. Deferred](#10-deferred)
- [11. Open Threads](#11-open-threads)

</details>

---

## 1. Summary

This specification ratifies the compiler contract for `crates/forma` under Linear issue `S-1004` (Milestone `M2`). All six interactive interview decisions (`q1`–`q6`) accepted Option `A` on `2026-12-14`. `Forma` parses canonical TOML models into a typed `FormaIR` and compiles one deterministic `FormaPackage` projecting both native PostgreSQL 19.0 SQL and Rust `DecisionSlice` structs. It enforces a pure-Rust SQL 3VL AST linter, pairs `BEGIN ATOMIC` with `plpgsql_check v2.11+`, and automates four-phase `NOT NULL` sidecar migrations in `migration_staging`. This contract builds directly on [0502-axiom-core-rejection-gate-and-workspace-dag.md](0502-axiom-core-rejection-gate-and-workspace-dag.md), [0504-gather-decide-commit-abi-and-outbox-rls.md](0504-gather-decide-commit-abi-and-outbox-rls.md), [0507-contract-metadata-discover-surface-and-error-catalog.md](0507-contract-metadata-discover-surface-and-error-catalog.md), and [0319-gateway-semaphore-listen-and-causal-routing.md](../03-research/0319-gateway-semaphore-listen-and-causal-routing.md).

## 2. Terms

Canonical domain definitions also reside in [GLOSSARY.md](../../GLOSSARY.md):

- **FormaIR:** Canonical typed intermediate representation parsed from declarative model sources before PostgreSQL 19 SQL and Rust codegen. Avoid: `schema blob`, `raw AST`.
- **FormaPackage:** Content-addressed deterministic bundle containing a `sha256` manifest, ordered native PostgreSQL 19 SQL units, and generated Rust structs emitted by `crates/forma`. Avoid: `migration folder`, `SQL dump`.
- **Sidecar Migration Table:** A 1:1 primary-keyed `NOT NULL` table in the `migration_staging` schema used to backfill new attributes without nullable domain columns. Avoid: `nullable staging column`.

## 3. Why

Milestone `M0` locked the eight axioms (`A1`–`A8`), the `Gather-Decide-Commit` ABI, and `runtime.contract_metadata`, but left `crates/forma` unspecified. Without a locked input IR, dual-projection synchronization rule, static SQL 3VL enforcer, and sidecar migration protocol, `crates/decisions/*` and PostgreSQL 19 commit routines can drift. Locking `q1`–`q6` resolves Stage 2b Blocker `B4` (sidecar codegen) and delivers the single-source compiler baseline for Milestone `M2`.

## 4. Locked Decisions

### 4.1. Forma Declarative Input Format and Content-Addressed Package Schema (q1)

**Decision:** **Option A — Use canonical TOML model files (`forma.toml` and `models/*.toml`) with exported JSON Schema for editor completions. Parse them into typed `FormaIR` and compile one content-addressed `FormaPackage` (`sha256` manifest, ordered PG 19 SQL units, and generated Rust structs).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Canonical TOML + JSON Schema -> `FormaIR` -> `FormaPackage`** | mixed | good | good | good |
| B: Rust proc-macro DSL (`#[forma_model]`) + `build.rs` | good | mixed | poor | mixed |
| C: Custom `.forma` text DSL with hand-written parser | mixed | good | poor | mixed |

- **Why A won (and weakest axis):** Option A keeps `crates/forma` and `crates/decisions/*` strictly decoupled siblings under `crates/core-axioms` (`0502` `A7`). It produces deterministic `sha256` packages without proc-macro compile overhead and exports JSON Schema for IDE completions. Its weakest axis is UX: custom domain check expressions inside TOML strings rely on `forma check` rather than live `rustc` type checks.
- **Why B lost:** Proc-macro codegen inside `crates/decisions/*` violates the `A7` sibling DAG and increases compile times.
- **Why C lost:** A custom grammar requires parser, formatter, and editor maintenance before Wave 1 proves `A1`–`A8`.

### 4.2. Dual Projection Coupling Between PG 19 Commit Routines and Rust DecisionSlice (q2)

**Decision:** **Option A — Run deterministic `forma build` to emit both native PG 19 SQL units and committed Rust files (`src/generated/mod.rs` containing `FORMA_IR_SHA256`). Enforce synchronization via `forma check --drift` in Tier 1 CI and a gateway startup hash check against `runtime.schema_migrations`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Deterministic `forma build` + committed Rust + CI drift gate** | good | good | mixed | good |
| B: `build.rs` codegen into `OUT_DIR` at compile time | mixed | mixed | poor | mixed |
| C: Emit PG 19 SQL only and hand-write Rust `DecisionSlice` structs | poor | mixed | poor | good |

- **Why A won (and weakest axis):** Option A implements Stage 2b TRIZ Transform #1 from one source while keeping `crates/decisions/*` independent of `crates/forma`. Generated structs remain visible in code review and IDE navigation. Its weakest axis is risk: committed generated `.rs` files can go stale locally until `forma check --drift` fails in Tier 1 CI.
- **Why B lost:** Making `crates/decisions/*` depend on `crates/forma` as a build dependency breaks the `A7` sibling DAG and hides generated types inside `OUT_DIR`.
- **Why C lost:** Hand-writing `DecisionSlice` and `PreconditionProof` structs reintroduces `Decide`-vs-`Commit` schema drift.

### 4.3. Static SQL 3VL Linter Tool and Routine Verification Split (q3)

**Decision:** **Option A — Embed a pure-Rust SQL AST linter in `crates/forma` using `sqlparser` (`PostgreSqlDialect`, zero C FFI). Enforce the 3VL ban, dynamic `EXECUTE` ban, and reverted PG 19 Beta 4 ban. Pair it with Tier 1 live PG 19 checks (`BEGIN ATOMIC` + `pg_depend` for `LANGUAGE sql`, and `plpgsql_check v2.11+` with `fatal_errors => true` for `LANGUAGE plpgsql`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pure-Rust `sqlparser` AST linter + live PG 19 `pg_depend`/`plpgsql_check`** | good | good | mixed | good |
| B: Link `pg_query.rs` (C `libpg_query` FFI via `cc`) in `crates/forma` | good | good | poor | mixed |
| C: Token or regex scanner in `crates/forma` + live `plpgsql_check` only | good | poor | poor | good |

- **Why A won (and weakest axis):** Option A keeps `crates/forma` 100% pure Rust (`A8` clean, zero C compiler dependency). It parses SQL ASTs to reject `NOT IN`, unguarded outer joins, `CASE` without `ELSE`, dynamic `EXECUTE`, and reverted Beta 4 syntax. Its weakest axis is risk: `sqlparser` can lag new PG 19.0 utility DDL clauses such as `ON CONFLICT DO SELECT` or `WAIT FOR LSN`. `Forma` therefore runs AST linting on query and DML bodies and checks PG 19 utility DDL against live PG 19 in Tier 1.
- **Why B lost:** Linking C `libpg_query` adds a C toolchain dependency to the workspace and lags PG 19.0 grammar releases.
- **Why C lost:** Regex scanning cannot parse nested `CASE` expressions, CTEs, or aliased subqueries reliably.

### 4.4. TRIZ migration_staging 1:1 PK Sidecar Migration and Convergence Protocol (q4)

**Decision:** **Option A — Generate a four-phase protocol (`Expand -> Dual-Write + Chunked Backfill -> Converge -> Contract`) whenever an expand migration adds a `NOT NULL` attribute with no static domain default. Default convergence uses an atomic shadow-table swap (`lock_timeout = '2s'` + `BEGIN ATOMIC` cutover), with an explicit opt-in for permanent 1:1 vertical extension tables on large tables. Forbid `LEFT JOIN` reads of unbackfilled rows.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Four-phase sidecar + atomic shadow swap (or opt-in vertical extension)** | mixed | good | good | mixed |
| B: Permanent 1:1 vertical extension tables only | mixed | good | mixed | mixed |
| C: Online logical-replication shadow copy (`pg_logical`) | poor | mixed | poor | poor |

- **Why A won (and weakest axis):** Option A preserves `attnotnull = true` on 100% of domain and `migration_staging` tables at every instant. It supports zero-data-loss rollback before cutover and avoids unbounded join chains across repeated evolutions. Its weakest axes are UX and cost: an atomic shadow swap requires bounded `lock_timeout` retries under write load and temporary 2x storage during copy.
- **Why B lost:** Permanent extension tables accumulate multi-table join chains after repeated schema changes and degrade read latency.
- **Why C lost:** Logical replication slots bypass RLS and add replication-lag complexity outside Wave 1 core.

### 4.5. Native PG 19 Feature Target, Partitioned Ledger Triggers, and Idempotency Boundary DDL (q5)

**Decision:** **Option A — Emit verified PG 19.0 primitives directly (`ON CONFLICT DO SELECT`, `base64url`, `error_on_null()`, `VIRTUAL` generated columns, `WITHOUT OVERLAPS`, `FOREIGN KEY ... PERIOD` with `NO ACTION` added in `0544`/`0547`, `BEGIN ATOMIC`, and `REPACK (CONCURRENTLY)` in `dba-ops`). Generate `runtime.ensure_ledger_partition()` attaching `BEFORE UPDATE OR DELETE FOR EACH ROW` plus `BEFORE TRUNCATE FOR EACH STATEMENT` with `ENABLE ALWAYS TRIGGER` on every leaf partition (`0514` §5, `0538` §4.2). Probe the 7-day rolling UTC `bucket_day` partition window inside `Commit` before `ON CONFLICT DO SELECT` on `runtime.command_idempotency` (`0516` §4.1).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Direct PG 19.0 emit + per-leaf ledger triggers + 7-day idempotency probe** | good | good | good | good |
| B: Unpartitioned `runtime.command_idempotency` with `DELETE` + `REPACK` | good | good | mixed | mixed |
| C: Per-model opt-in flags for PG 19 features | mixed | mixed | mixed | good |

- **Why A won:** Best on every axis. Direct PG 19.0 emission removes dialect flags, and `runtime.ensure_ledger_partition()` guarantees `A3` statement-trigger coverage on every leaf partition (`0319` §5.2). Probing the active 7-day window before `ON CONFLICT DO SELECT` prevents midnight partition-boundary duplicates while preserving `0504` `DETACH PARTITION CONCURRENTLY` rotation.
- **Why B lost:** Periodic `DELETE` statements add WAL and vacuum bloat and contradict `0504` §4.4.
- **Why C lost:** Per-model dialect flags recreate the complexity removed by PGlite excision.

## 5. Routine Choices

- **Compiled `FormaPackage` layout and `dba-ops` apply contract (`q6` -> Option A):** Emit deterministic bundles under `forma/dist/<package_sha256>/` containing `manifest.json`, ordered `.sql` units (`01_types.sql` pre-commit enum-only unit per `0526`, `02_tables_rls.sql`, `03_routines_metadata.sql`, `04_migrations/*.sql`), and `rust/generated.rs`. Apply packages exclusively through `crates/bin/dba-ops migrate apply` as `pgaaf_migration_owner` (`sslmode=verify-full`), or `migrate apply-atelier` for a verified `Atelier` revision (where `--dsn` uses a non-superuser, non-bypassrls `LOGIN` role with `INHERIT` membership in `pgaaf_migration_owner` and `pgaaf_kernel_exec`, plus `GRANT CREATE ON DATABASE <db> TO <apply login>`). Record each applied checksum in append-only `NOT NULL` `runtime.schema_migrations` and gate transaction commit on zero-orphan `runtime.v_contract_realization` and zero-error `plpgsql_check`.

## 6. Normative Forma IR, Dual Codegen, and Migration Reference

### 6.1. Canonical TOML FormaIR and FormaPackage Manifest

Every domain workspace contains one root `forma.toml` and ordered model files under `models/*.toml`. `crates/forma` parses these sources into `FormaIR`, sorts all keys canonically, and computes `package_sha256` over the canonical IR bytes plus compiler version.

```toml
# forma.toml (structured domains/enums, extensions, and sidecars per 0526)
[package]
name = "ledgerdesk"
schema = "desk"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/ledgerdesk"

[domains.work_title]
base = "text"
trim = true
min_len = 1
max_len = 200

[domains.assignee_name]
base = "text"
trim = true
min_len = 1
max_len = 120

[enums.work_item_status]
labels = ["open", "in_progress", "done"]

[entities.work_item]
aggregate_head = true
columns = [
  { name = "title", domain = "desk.work_title" },
  { name = "status", enum = "desk.work_item_status", default = "'open'" }
]

[[entities.work_item.extensions]]
table_name = "work_item_assignment"
column_name = "assignee"
type_ref = { kind = "domain", name = "desk.assignee_name" }

[[entities.work_item.sidecars]]
attribute = "priority"
pg_type = "smallint"
default = "2"
check = "priority BETWEEN 0 AND 4"
convergence = "vertical_extension"
live_in_base = true

[entities.work_item.ledger]
table_name = "work_item_fact"
partition_interval = "yearly"
partitions = [
  { suffix = "2026", from = "2026-01-01 00:00:00+00", to = "2027-01-01 00:00:00+00" }
]

[commands.create_work_item]
summary = "Create a work item with strict NOT NULL invariants."
required_roles = ["desk_operator"]
mcp_tier = "core"
idempotent = true
precondition = { entity = "work_item", lock = "for_update" }
entity = "work_item"
kind = "create_work_item"
params = [
  { name = "p_title", domain = "desk.work_title" }
]
outbox_intent_type = "work_item.created"
```

Each `forma build` run writes one content-addressed `FormaPackage` manifest under `forma/dist/<package_sha256>/manifest.json` (with `pre_commit_tx: true` on `01_types.sql` per `0526` §7.4):

```json
{
  "forma_ir_version": "3.0",
  "compiler_version": "0.1.0",
  "package_sha256": "<64-hex>",
  "schema": "desk",
  "sql_units": [
    { "order": 1, "path": "01_types.sql", "sha256": "<64-hex>", "pre_commit_tx": true },
    { "order": 2, "path": "02_tables_rls.sql", "sha256": "<64-hex>" },
    { "order": 3, "path": "03_routines_metadata.sql", "sha256": "<64-hex>" }
  ],
  "rust_units": [
    { "crate": "crates/decisions/ledgerdesk", "path": "src/generated/mod.rs", "sha256": "<64-hex>" }
  ]
}
```

The `forma` CLI (`crates/forma/src/bin/forma.rs`) exposes `build`, `check --drift`, `compat`, `schema-export`, and `lint-sql`, backed by library modules including `ast_projection` (`0547`), `compat`, and `upgrade` (`0529`).

### 6.2. Dual PG 19 DDL and Rust DecisionSlice Projection

One `FormaIR` compiles in lockstep to PostgreSQL 19 DDL and Rust `PureDecide` structs (`0504` §6.1). Both targets embed the identical `FORMA_IR_SHA256` digest so `crates/bin/gateway` fails closed on startup if compiled Rust structs and `runtime.schema_migrations` diverge.

```mermaid
---
title: Forma Single-Source Dual Projection and Drift Verification Pipeline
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
    TOML["forma.toml + models/*.toml"] --> IR["FormaIR (Canonical Typed AST + sha256)"]
    IR --> LINT["Pure-Rust SQL 3VL AST Linter (sqlparser)"]
    LINT --> SQL["PG 19.0 SQL Units (Domains, FORCE RLS, Commit, Metadata)"]
    LINT --> RUST["Committed Rust Structs (DecisionSlice, PreconditionProof, FORMA_IR_SHA256)"]
    SQL --> APPLY["dba-ops migrate apply (pgaaf_migration_owner)"]
    APPLY --> PG["Live PG 19 (pg_depend + plpgsql_check + v_contract_realization)"]
    RUST --> CI["Tier 1 CI: forma check --drift + cargo test"]
    PG --> GW["Gateway Startup Hash Handshake"]
    RUST --> GW
```

Diagram summary: Canonical TOML compiles into `FormaIR` and passes pure-Rust SQL 3VL linting. It then emits synchronized PG 19 SQL and Rust structs checked by CI drift gates and gateway handshakes.

Generated Rust module contract (`crates/decisions/<app>/src/generated/mod.rs`):

```rust
// @generated by crates/forma — DO NOT EDIT.

pub const FORMA_IR_SHA256: &str = "<64-hex>";
pub const FORMA_SCHEMA_NAME: &str = "desk";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemSlice {
    pub tenant_id: pgaaf_core_axioms::TenantId,
    pub app_instance_id: pgaaf_core_axioms::AppInstanceId,
    pub internal_id: i64,
    pub public_id: uuid::Uuid,
    pub title: WorkTitle,
    pub status: WorkItemStatus,
    pub assignee: Option<AssigneeName>,
    pub priority: Option<WorkPriority>,
    pub ledger_seq: i64,
    pub created_by: pgaaf_core_axioms::PrincipalId,
}
```

Generated PostgreSQL 19 domain and commit invariants emit:

- Dual `CREATE DOMAIN ... NOT NULL CHECK (...)` plus explicit column `NOT NULL` (`A3`).
- `ENABLE` and `FORCE ROW LEVEL SECURITY` on every domain and staging table (`A2`).
- `BEGIN ATOMIC` (`LANGUAGE sql`) for read queries and view projections (`A5`).
- `SECURITY DEFINER` (`SET search_path = pg_catalog, pg_temp`, owned by `pgaaf_kernel_exec`) for commit routines using `error_on_null()`, `ON CONFLICT DO SELECT`, and `encode(..., 'base64url')`.
- Matching `INSERT INTO runtime.contract_metadata` rows (`0507` §5.2) so `runtime.v_contract_realization` has zero orphans.

### 6.3. Static SQL 3VL Linter and Two-Stage Routine Verification

`crates/forma` enforces static SQL safety in two ordered stages:

| Stage | Enforcer | Scope | Rejected Patterns |
| --- | --- | --- | --- |
| **Stage 1 (Compile-Time)** | Pure-Rust `sqlparser` (`PostgreSqlDialect`) inside `crates/forma` | All query, DML, check, and routine body SQL | `NOT IN`, unguarded `LEFT`/`RIGHT`/`FULL OUTER JOIN`, `CASE` without `ELSE`, dynamic `EXECUTE`, and reverted Beta 4 constructs (`SQL/PGQ`, `FOR PORTION OF`, `MERGE/SPLIT PARTITIONS`, `pg_get_*_ddl()`, online checksum toggling) |
| **Stage 2a (Live PG 19 `LANGUAGE sql`)** | PostgreSQL 19 parse-time binding (`BEGIN ATOMIC`) + `pg_depend` | All `LANGUAGE sql` queries and projections | Unresolved identifiers, missing schema qualification, broken object dependencies |
| **Stage 2b (Live PG 19 `LANGUAGE plpgsql`)** | `plpgsql_check_function(..., fatal_errors => true)` (`v2.11+`) | All `LANGUAGE plpgsql` commit and trigger routines | Type mismatches, dead variables, uninitialized records, missing columns |

### 6.4. Four-Phase NOT NULL Sidecar Migration Protocol

When an expand migration adds a `NOT NULL` column with a static domain default, `Forma` emits PG 19 `O(1)` `ALTER TABLE ... ADD COLUMN ... NOT NULL DEFAULT ...`. When no static default exists, `Forma` generates four explicit phases so `attnotnull = true` holds continuously across every domain and `migration_staging` table:

```mermaid
---
title: Four-Phase NOT NULL Sidecar Migration and Convergence Lifecycle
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
stateDiagram-v2
    [*] --> Expand : Create 1:1 PK NOT NULL sidecar in migration_staging + FORCE RLS
    Expand --> Backfill : Enable dual-write + chunked idempotent backfill (0 LEFT JOIN reads)
    Backfill --> RollbackPreCutover : Abort before cutover -> DROP sidecar (0 data loss)
    Backfill --> Verified : dba-ops asserts COUNT(base) == COUNT(sidecar)
    Verified --> ShadowSwap : Default: INNER JOIN shadow table + lock_timeout 2s rename + BEGIN ATOMIC cutover
    Verified --> VerticalExt : Opt-in (large tables): Promote 1:1 sidecar to permanent vertical extension
    ShadowSwap --> Contract : Retain old table for rollback window, then DROP sidecar + old table
    VerticalExt --> [*]
    Contract --> [*]
    RollbackPreCutover --> [*]
```

Diagram summary: Backfills populate a 1:1 primary-keyed `NOT NULL` sidecar table in `migration_staging` and check 100% row parity. Convergence then runs either an atomic shadow-table swap or an opt-in permanent vertical extension.

Mandatory protocol rules:

1. **Expand:** Create `migration_staging.<entity>__<attr>` with the exact primary key of the base entity, a `FOREIGN KEY ... ON DELETE RESTRICT`, `ENABLE` + `FORCE ROW LEVEL SECURITY`, and 100% `NOT NULL` columns.
2. **Dual-Write and Chunked Backfill:** New writes insert into both base and sidecar inside the same `Commit` transaction. `dba-ops backfill` populates historical rows in bounded keyset batches. Queries MUST NOT `LEFT JOIN` unbackfilled sidecars (`0502` `A3`).
3. **Converge:** After `COUNT(base) = COUNT(sidecar)` holds with zero missing keys, default convergence creates a shadow table via `INNER JOIN`. It acquires `ACCESS EXCLUSIVE` under `SET LOCAL lock_timeout = '2s'` with bounded retry, swaps table names atomically, and rebinds `BEGIN ATOMIC` routines. Huge tables may opt into `convergence = "vertical_extension"` to keep the 1:1 table permanently behind an `INNER JOIN` view.
4. **Contract and Rollback:** Before cutover, rollback drops `migration_staging.<entity>__<attr>` with zero data loss. After shadow swap, `dba-ops` keeps `<entity>__prev_<sha>` for a bounded rollback window before dropping both `<entity>__prev_<sha>` and the staging sidecar.

### 6.5. Partitioned A3 Ledger Triggers, Idempotency Boundary DDL, and Apply Contract

1. **Per-leaf `A3` immutability triggers (`0319` §5.2, `0514` §5, `0538` §4.2):** Parent-targeted DML on partitioned ledgers does not fire statement-level `BEFORE UPDATE OR DELETE` triggers on leaf partitions, and PostgreSQL does not clone `FOR EACH STATEMENT` triggers onto child partitions. `Forma` invokes `runtime.ensure_ledger_partition(p_parent regclass, p_leaf_schema text, p_leaf_table text, p_from timestamptz, p_to timestamptz)` which creates the range partition AND attaches `BEFORE UPDATE OR DELETE FOR EACH ROW` plus `BEFORE TRUNCATE FOR EACH STATEMENT` with `ENABLE ALWAYS TRIGGER` directly on the new leaf partition. (M2 codegen also incorporates the dual `BIGINT` identity PK + `pg_catalog.uuidv7()` external ID contract in `0538` §4.6 and the composite `(tenant_id, app_instance_id)` `FORCE RLS` + subscription quota contract in `0538` §4.7.)
2. **Idempotency 7-day rolling probe (`0504` §8, `0516` §4.1):** Because `runtime.command_idempotency` partitions by UTC `bucket_day`, generated `Commit` routines first probe `(tenant_id, app_instance_id, aggregate_key, idempotency_key)` with `bucket_day >= v_today - 7`. If a row exists across a midnight partition boundary, `Commit` compares `request_sha256` (returning the stored receipt or raising `P0010`) before executing `INSERT ... ON CONFLICT (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day) DO SELECT` into the current partition.
3. **Migration ledger (`runtime.schema_migrations`):** `crates/bin/dba-ops migrate apply` records every applied `FormaPackage` in an append-only `NOT NULL` table owned by `pgaaf_migration_owner`:

```sql
CREATE TYPE runtime.migration_action AS ENUM ('apply', 'upgrade', 'rollback');

CREATE TABLE runtime.schema_migrations (
    migration_seq   bigint                   GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    package_sha256  runtime.sha256_bytes     NOT NULL,
    schema_name     text                     NOT NULL,
    forma_ir_ver    text                     NOT NULL,
    action          runtime.migration_action NOT NULL DEFAULT 'apply',
    applied_by      text                     NOT NULL DEFAULT SYSTEM_USER,
    applied_at      timestamptz              NOT NULL DEFAULT clock_timestamp()
);
-- Non-unique package_sha256 + action column support append-only rollback rows (0526 §13.1.3, 0529 Q3).
```

## 7. Verified Facts

- PostgreSQL 19.0 live-verified `ON CONFLICT DO SELECT`, `encode(..., 'base64url')`, `error_on_null()`, `REPACK (CONCURRENTLY)`, `WITHOUT OVERLAPS`, `btree_gist 1.9`, and `plpgsql_check v2.11.1`, while reverting `SQL/PGQ`, `FOR PORTION OF`, `MERGE/SPLIT PARTITIONS`, `pg_get_*_ddl()`, and online checksum toggling ([0307-pg19-server-only-relational-invariants.md](../03-research/0307-pg19-server-only-relational-invariants.md) §2).
- PostgreSQL clones `FOR EACH ROW` triggers to child partitions, does NOT clone `FOR EACH STATEMENT` triggers ([0319-gateway-semaphore-listen-and-causal-routing.md](../03-research/0319-gateway-semaphore-listen-and-causal-routing.md) §5.2), and requires `FOR EACH ROW` leaf triggers to intercept parent-targeted `UPDATE`/`DELETE` on partitioned ledgers ([0514-two-tier-pg19-harness-and-axiom-falsification-ci.md](0514-two-tier-pg19-harness-and-axiom-falsification-ci.md) §5).
- `0502` `A7` requires `crates/forma` and `crates/decisions/*` to remain sibling library crates under `crates/core-axioms` ([0502-axiom-core-rejection-gate-and-workspace-dag.md](0502-axiom-core-rejection-gate-and-workspace-dag.md) §6.3).

## 8. Mechanical Falsification and CI Gates

| Check | Tier | Pass Criterion |
| --- | --- | --- |
| Dual-projection drift gate | Tier 1 | `forma check --drift` exits `0` with zero byte diff between `FormaPackage` Rust output and committed `crates/decisions/*/src/generated/mod.rs`. |
| Static SQL 3VL and Beta 4 ban | Tier 1 | `crates/forma` rejects fixtures containing `NOT IN`, unguarded `LEFT JOIN`, `CASE` without `ELSE`, dynamic `EXECUTE`, or `SQL/PGQ`. |
| Routine verification split | Tier 1 | All `LANGUAGE sql` routines register `pg_depend` links via `BEGIN ATOMIC`, and `plpgsql_check` reports zero errors on all `LANGUAGE plpgsql` routines. |
| Zero-orphan catalog gate | Tier 1 | `COUNT(runtime.contract_metadata) = COUNT(runtime.v_contract_realization)` after `dba-ops migrate apply`. |
| Continuous `NOT NULL` sidecar gate | Tier 1 | Across all four sidecar phases, `pg_attribute.attnotnull = true` and `convalidated = true` hold on 100% of domain and `migration_staging` columns. |
| Per-leaf partition trigger gate | Tier 1 | Every `pg_class` row with `relispartition = true` under an `A3` ledger holds `ENABLE ALWAYS` `BEFORE UPDATE OR DELETE FOR EACH ROW` plus `BEFORE TRUNCATE FOR EACH STATEMENT` triggers. |
| Midnight idempotency boundary test | Tier 2 | Replaying an `idempotency_key` across two adjacent daily partitions returns the original receipt with zero duplicate facts and raises `P0010` on payload mismatch. |

## 9. Risks

- **`sqlparser` lag on PG 19 utility DDL (`q3`):** Brand-new PG 19.0 utility clauses can parse as unmodeled statements in `sqlparser`. Mitigation: enforce AST linting on query, check, and DML bodies, and gate all emitted DDL on live PG 19 execution in Tier 1.
- **Shadow-table swap lock contention (`q4`):** Acquiring `ACCESS EXCLUSIVE` during table rename can time out on busy tables. Mitigation: enforce `SET LOCAL lock_timeout = '2s'` with exponential backoff retries and provide `convergence = "vertical_extension"` for hot large tables.
- **Stale local generated Rust files (`q2`):** Developers can edit TOML without rerunning `forma build`. Mitigation: fail Tier 1 CI on `forma check --drift` and fail `crates/bin/gateway` startup when `FORMA_IR_SHA256` disagrees with `runtime.schema_migrations`.

## 10. Deferred

- **Graphical schema designer or visual ERD editor:** Out of scope for Milestone `M2`. Authors edit canonical TOML files with JSON Schema completions.
- **Cross-database distributed schema migrations:** Out of scope. Each app database applies its own content-addressed `FormaPackage`.

## 11. Open Threads

None. All six decisions (`q1`–`q6`) settled cleanly via Option `A`.
