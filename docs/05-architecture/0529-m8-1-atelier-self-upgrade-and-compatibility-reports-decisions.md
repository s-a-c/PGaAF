---
description: Locked design decisions for Milestone M8.1 Atelier side-by-side self-upgrade, Forma compatibility diff gates, and rollback verification proofs.
provenance: mixed
related: [docs/0304, docs/0501, docs/0502, docs/0508, docs/0523, docs/0526, docs/0547, docs/0598]
status: ratified
tags: [architecture, m8-1, atelier, forma, dba-ops, migrations, compatibility, rollback, adr-022, adr-032, adr-033]
timestamp: 2026-12-21
title: Milestone M8.1 Atelier Self-Upgrade and Compatibility Reports Decisions (ADR-022, ADR-032, ADR-033)
type: architecture
---

# Milestone M8.1 Atelier Self-Upgrade and Compatibility Reports Decisions (ADR-022, ADR-032, ADR-033)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Diff-Driven Expand/Contract Upgrade Engine and Atelier Self-Upgrade (Q1)](#41-diff-driven-expandcontract-upgrade-engine-and-atelier-self-upgrade-q1)
  - [4.2. Pure-Rust Forma Compatibility Module and Breaking-Change Gates (Q2)](#42-pure-rust-forma-compatibility-module-and-breaking-change-gates-q2)
  - [4.3. Append-Only Rollback Ledger and Dry-Run Verification Proofs (Q3)](#43-append-only-rollback-ledger-and-dry-run-verification-proofs-q3)
  - [4.4. Baseline FormaIR Resolution for Upgrades (Q4)](#44-baseline-formair-resolution-for-upgrades-q4)
  - [4.5. Atelier Self-Upgrade Safety Guard and ShadowSwap Rebind Scope (Q5)](#45-atelier-self-upgrade-safety-guard-and-shadowswap-rebind-scope-q5)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This specification locks all six design decisions (`q1` through `q6`) for Milestone `M8.1` (Linear Wayfinder Map `S-1037`, Project `P-S-14`). On `2026-12-21`, the operator accepted Option `A` across every question. `crates/forma` adds a pure-Rust compatibility engine (`pgaaf_forma::compat`) and a diff-driven **Expand/Contract Upgrade Plan** compiler (`plan_upgrade(from_ir, to_ir)`) that preserves `A1` through `A8`, `0526` two-transaction `55P04` enum ordering, and `FORCE RLS`. `crates/bin/dba-ops` enforces compatibility pre-flight gates and resolves baseline `from_ir` from `Atelier` or `--from-manifest`. It unlocks upgrades via `--allow-upgrade` and guarded `atelier` self-upgrades via `--allow-self-upgrade`. It also adds `migrate upgrade`, `migrate rollback`, and `migrate verify-upgrade --dry-run` with `--contract`, `--allow-tx1-dry-run`, and `--report-out`. `runtime.schema_migrations` drops `UNIQUE(package_sha256)` idempotently and adds an `action` column typed with `runtime.migration_action` (`apply | upgrade | rollback`). Rollback appends an immutable ledger row that `pgaaf_strata::verify_schema_hash` reads immediately.

```mermaid
---
title: Milestone M8.1 Expand/Contract Self-Upgrade, Compatibility Gate, and Rollback Verification Flow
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
    ATL_RO["Atelier Read-Only Snapshot (--atelier-dsn, SYSTEM_USER FORCE RLS)"]
    FRM["crates/forma (compat::diff_ir + plan_upgrade)"]
    GATE["Compatibility Report Gate (Compatible | ExpandContractRequired | Breaking)"]
    TX1["Tx 1: Enum-Only 01_types.sql (55P04 Safe)"]
    TX2["Tx 2: Expand/Backfill/Cutover + Full Rebind + Gate 1 & Gate 2"]
    LEDGER["runtime.schema_migrations (apply | upgrade | rollback) + schema_type_epoch"]
    RBK["dba-ops migrate rollback / verify-upgrade --dry-run -> Rollback Verification Report"]

    ATL_RO -- "Closed REPEATABLE READ tx" --> FRM
    FRM --> GATE
    GATE -- "Pass" --> TX1
    TX1 --> TX2
    TX2 --> LEDGER
    LEDGER --> RBK
```

Diagram summary: `dba-ops` reads `from_ir` and `to_ir` in a closed read-only transaction, then runs `pgaaf_forma::compat` and `plan_upgrade`. It executes Tx 1 enum DDL and Tx 2 atomic cutover under Gate 1 and Gate 2. Finally, it appends to `runtime.schema_migrations`, bumps `runtime.schema_type_epoch`, and proves rollback with a machine-readable report.

## 2. Terms

- **Expand/Contract Upgrade Plan:** A deterministic multi-phase DDL sequence computed from two `FormaIR` versions that preserves `NOT NULL`, `FORCE RLS`, and two-transaction PG 19 enum rules. Avoid: `in-place ALTER script`, `ad-hoc migration`.
- **Compatibility Report:** A deterministic versioned JSON verdict emitted by `pgaaf-forma` comparing two `FormaIR` snapshots across types, entities, operations, and views. Avoid: `SQL text diff`, `policy matrix`.
- **Rollback Verification Report:** A machine-readable proof artifact recording Gate 1, Gate 2, `A3` `attnotnull`, row parity, and `schema_type_epoch` checks across both forward cutover and rollback. Avoid: `manual rollback notes`, `reversible SQL guess`.

## 3. Why

Wave 5 (`0523`, `M7`) shipped the live `Atelier` authoring and `dba-ops migrate apply-atelier` deployment loop. Wave 6 (`0547`, `M8`) shipped deep `B3ZL` domain features and derived read-only `Atelier` SQL AST projections. Three seams remained in `Not yet specified` fog on `S-1037` (`M8.1`): side-by-side expand/contract `Atelier` self-upgrades (`ADR-022`), deterministic machine-readable `Forma` compatibility diffs with breaking-change gates (`ADR-029`, `ADR-032`), and live PG 19 rollback verification reports (`ADR-033`). Code inspection uncovered that `runtime.schema_migrations.package_sha256` holds a `UNIQUE` constraint that blocks appending a rollback row back to `sha_v1`. Inspection also showed that `sidecars.rs` `ShadowSwap` does not yet rebind incoming sibling FKs, views, or indexes. This interview locked all six decisions before writing acceptance gates and code.

## 4. Locked Decisions

### 4.1. Diff-Driven Expand/Contract Upgrade Engine and Atelier Self-Upgrade (Q1)

**Decision:** **Option A — Build a diff-driven `Forma` upgrade planner (`plan_upgrade(from_ir, to_ir)`) emitting Tx 1 enum-only `01_types.sql` plus Tx 2 atomic Expand, Backfill, Cutover, and Contract units. Rebind all FKs, indexes, views, queries, metadata, and facets. Execute upgrades via `dba-ops migrate apply-atelier --allow-upgrade` or `dba-ops migrate upgrade` (with optional `--contract` and `--report-out`) after closing the `--atelier-dsn` read transaction.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Diff-driven `plan_upgrade(from_ir, to_ir)` + atomic Tx 1 / Tx 2 cutover** | good | good | mixed | good |
| B: Blue/green parallel schema deployment (`atelier_v2` + `ALTER SCHEMA` rename) | mixed | poor | poor | mixed |
| C: Idempotent `CREATE IF NOT EXISTS` units + manual `dba-ops backfill` | poor | mixed | poor | good |

- **Why A won (and weakest axis):** Option A generalizes `ADR-022` to every PGaAF application schema. It safely unlocks `atelier` self-upgrade because `--atelier-dsn` commits and closes its `REPEATABLE READ READ ONLY` snapshot before `--dsn` acquires DDL locks. It preserves OID stability for `BEGIN ATOMIC` functions and append-only fact ledgers without duplicating partition history. Its weakest axis is risk because rebinding incoming FKs, views, and `runtime.contract_metadata` during `ShadowSwap` requires thorough live PG 19 conformance coverage.
- **Why B lost:** Renaming schemas breaks `pg_depend` OID references in `BEGIN ATOMIC` functions, `runtime.contract_metadata.proc_oid`, and `runtime.contract_type_facets.type_schema`, and forces copying entire append-only fact ledgers on every upgrade.
- **Why C lost:** `CREATE IF NOT EXISTS` silently ignores column, domain, and constraint drift between `v1` and `v2`, cannot prune removed contracts, and forces manual operator sequencing of sidecar phases.

### 4.2. Pure-Rust Forma Compatibility Module and Breaking-Change Gates (Q2)

**Decision:** **Option A — Add a pure-Rust `pgaaf_forma::compat` module (`diff_ir(&from, &to) -> CompatibilityReport`) emitting deterministic versioned JSON (`Compatible | ExpandContractRequired | Breaking`, plus directional rollback verdict), exposed through `forma compat` and enforced automatically as a pre-flight gate inside `dba-ops`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pure-Rust `pgaaf_forma::compat` module + `forma compat` + `dba-ops` gate** | good | good | good | good |
| B: Separate `crates/forma-compat` crate diffing rendered SQL strings | mixed | poor | mixed | mixed |
| C: PostgreSQL 19 SQL diff queries joining `atelier.v_project_ast_*` views | mixed | poor | poor | mixed |

- **Why A won:** Option A is best on every axis and preserves both the `A7` crate DAG and the `ADR-044` zero-daemon boundary. Diffing typed `FormaIR` structures detects domain tightenings, enum label removals, column or parameter mutations, and AST view breaks deterministically. One deep module serves CLI, CI, and `dba-ops`.
- **Why B lost:** Diffing rendered SQL text cannot reliably separate domain widening from tightening or parameter reorderings. Adding a new crate also fails Rejection Gate 3 minimality.
- **Why C lost:** Derived `v_project_ast_*` views intentionally store flat summaries (`column_count`, `detail_summary`) and omit domain constraints, defaults, and temporal FKs.

### 4.3. Append-Only Rollback Ledger and Dry-Run Verification Proofs (Q3)

**Decision:** **Option A — Drop `UNIQUE(package_sha256)` on `runtime.schema_migrations` idempotently and add an `action` column typed `runtime.migration_action` (`apply | upgrade | rollback`). Add `dba-ops migrate rollback` and `dba-ops migrate verify-upgrade --dry-run` (with `--allow-tx1-dry-run` and `--report-out`) emitting a machine-readable `RollbackVerificationReport` JSON. Prove forward and rollback Gate 1, Gate 2, `A3` `attnotnull`, row parity, and `schema_type_epoch` bumps, while classifying Tx 1 enum additions as catalog-retained and facet-hidden.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Append-only `migration_action` ledger + `migrate rollback` + `verify-upgrade --dry-run`** | good | good | mixed | good |
| B: Keep `UNIQUE(package_sha256)` and `DELETE` the `v2` row on rollback | good | poor | poor | good |
| C: Static rollback analysis in `pgaaf-forma` without live PG 19 proof | mixed | poor | poor | good |

- **Why A won (and weakest axis):** Option A preserves append-only migration auditability (`0508` §6.5) and fixes the `verify_schema_hash` rollback bug without changing gateway startup code. It also satisfies `ADR-033` by verifying both cutover and rollback against live PG 19. Its weakest axis is risk. `--dry-run` proof runs must isolate Tx 1 enum DDL (using an ephemeral database or explicit Tx 1 classification). That isolation prevents stray enum labels on production databases.
- **Why B lost:** Deleting rows from `runtime.schema_migrations` destroys audit history for failed upgrades and breaks append-only ledger discipline.
- **Why C lost:** Static analysis alone violates `ADR-033` because reversible SQL does not prove safe data rollback, zero-orphan `v_contract_realization`, or `plpgsql_check` survival.

### 4.4. Baseline FormaIR Resolution for Upgrades (Q4)

**Decision:** **Option A — Resolve the deployed `package_sha256` against `atelier.list_revisions(project_id)` inside the existing `--atelier-dsn` read transaction. Also support `--from-manifest` on disk for local CLI upgrades and the initial bootstrapped `atelier` v1 self-upgrade.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `atelier.list_revisions` lookup by `package_sha256` + `--from-manifest` fallback** | good | good | good | good |
| B: Store serialized `FormaIR` JSON inside `runtime.schema_migrations` | good | mixed | poor | mixed |
| C: Reverse-engineer `from_ir` from `pg_catalog` at upgrade time | good | poor | poor | mixed |

- **Why A won:** Option A is best on every axis. It reuses `Atelier` as the single source of verified revisions without inflating `runtime.schema_migrations` or risking the `64 KiB` `runtime.no_null_jsonb_object` ceiling. `--from-manifest` handles local CLI upgrades and the first self-upgrade from bootstrapped `forma/atelier/forma.toml`.
- **Why B lost:** Storing full `FormaIR` JSON inside `runtime.schema_migrations` duplicates revision storage and risks breaching the `64 KiB` JSONB domain bound on large models.
- **Why C lost:** Treating `pg_catalog` as design intent violates `ADR-038` and loses Forma domain, command, and sidecar semantics.

### 4.5. Atelier Self-Upgrade Safety Guard and ShadowSwap Rebind Scope (Q5)

**Decision:** **Option A — Require an explicit `--allow-self-upgrade` flag to target `atelier` while keeping `runtime`, `desk`, `public`, `migration_staging`, `information_schema`, and `pg_*` permanently blocked. Implement full diff-driven `ShadowSwap` rebinding in `crates/forma/src/upgrade.rs` to preserve indexes, unique and check constraints, temporal keys, incoming sibling-entity FKs, and `CREATE OR REPLACE VIEW` rebinds. Emit paired rollback units (`01_rollback_routines_views.sql`, `02_rollback_cutover_tables.sql`, `03_rollback_restore_from_contracts.sql`) plus `contract_metadata` upsert or prune and `contract_type_facets` restoration, keeping `sidecars.rs` and `routines.rs` static to preserve `LedgerDesk` `FORMA_IR_SHA256`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Explicit `--allow-self-upgrade` + full `ShadowSwap` rebind + paired rollback SQL** | good | good | good | good |
| B: Unconditional `atelier` unlock with existing minimal `ShadowSwap` rebinding | good | poor | poor | good |
| C: Additive-only `atelier` self-upgrades forbidding `ShadowSwap` sidecars | poor | mixed | good | good |

- **Why A won:** Option A is best on every axis. Requiring `--allow-self-upgrade` prevents accidental overwrites of the authoring schema during ordinary deployments, while full `ShadowSwap` rebinding keeps `v_project_ast_*` views, incoming FKs, and `v_contract_realization` valid across both cutover and rollback.
- **Why B lost:** Leaving incoming FKs, views, and indexes unbound after `ALTER TABLE RENAME` leaves `atelier.v_project_ast_*` pointed at `__prev_<sha>` and breaks `v_contract_realization`.
- **Why C lost:** Forbidding sidecars on `atelier` prevents `Atelier` from adding non-default `NOT NULL` attributes under `A3`.

## 5. Routine Choices

- **Delivery, Conformance, and Linear `P-S-14` Closeout Scope (`q6` -> Option A):** Publish this specification at `docs/05-architecture/0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md` (`ste-lint.py --disable synonym-rotation` 0 violations). File disjoint implementation child tickets under `S-1037` while preserving `wayfinder:map` as the sole label on `S-1037`. Gate implementation with `.unlazy/m8-1-atelier-self-upgrade/GATES.md`, add `crates/conformance/tests/m8_1_self_upgrade_compat.rs` wired into `scripts/local-ci.sh --lane pg19`, and update `docs/agents/issue-tracker.md` upon completion.

## 6. Verified Facts

Pre-M8.1 baseline facts verified on `2026-12-21` before implementation:

- `crates/bin/dba-ops/src/main.rs` (lines 151–157, 205–207, 223–228) blocks `atelier` as a reserved target schema, rejects `SchemaHashError::HashMismatch` upgrades, and rejects `04_migrations/` sidecar units with explicit M8.1 deferral messages.
- `sql/kernel/02_runtime_schema.sql` (lines 1003–1010) declares `package_sha256 runtime.sha256_bytes NOT NULL UNIQUE` on `runtime.schema_migrations`, while `crates/strata/src/lib.rs` (`verify_schema_hash`) queries `ORDER BY migration_seq DESC LIMIT 1`.
- `crates/forma/src/codegen_sql/sidecars.rs` (`ShadowSwap`) currently rebinds only sibling sidecars, `entity.extensions`, and `ir.queries`, omitting incoming FKs from other entities, `ir.views`, `entity.indexes`, `entity.unique_constraints`, `entity.check_constraints`, and `entity.temporal_key`.
- `crates/forma/src/codegen_sql/routines.rs` uses `ON CONFLICT (contract_id) DO NOTHING` for `runtime.contract_metadata`, which leaves updated summaries, roles, or `proc_oid` values stale during upgrades.
- `crates/forma/src/lib.rs` (`ledgerdesk_forma_ir_sha256_is_unchanged`) pins `LedgerDesk` `FORMA_IR_SHA256` to `ba71a46918b6d5fb72bf94ef34fd189e65d5655642f3961ab619a0f0a6ebb250`.
- Linear issue `S-1038` was already closed (`Done` on `2026-12-21T07:58:08Z`).

## 7. Risks

- **ShadowSwap OID and constraint rebind gaps (`q1`, `q5`):** Missing an incoming FK, temporal key, or view rebind during `ALTER TABLE RENAME` leaves references pointing to `__prev_<sha>`. Mitigation: generate deterministic rebind DDL for all entity constraints, indexes, incoming FKs, views, and routines, and verify `v_contract_realization` and `plpgsql_check` in live PG 19 conformance.
- **Tx 1 enum persistence across dry-run or rollback (`q3`):** PostgreSQL 19 cannot roll back `ALTER TYPE ... ADD VALUE` after Tx 1 commits. Mitigation: hide unactivated enum labels through `runtime.contract_type_facets.active_enum_labels` (`0526` §7.6), classify them explicitly in `RollbackVerificationReport`, and isolate `--dry-run` enum checks from production catalogs.
- **`LedgerDesk` `FORMA_IR_SHA256` drift (`q1`, `q2`):** Modifying `FormaIR` structs or `FormaPackage` core SQL output could shift existing package digests. Mitigation: keep `compat` and `plan_upgrade` additive without altering canonical `FormaIR` JSON serialization, verified by `ledgerdesk_forma_ir_sha256_is_unchanged` and `forma check --drift`.
- **Accidental `B3ZL` vocabulary leakage (`q1`, `q2`):** Using `B3ZL` terms in `crates/forma` or `crates/bin/dba-ops` tests breaks vocabulary isolation. Mitigation: use neutral test fixtures and keep `wave4_b3zl_vocabulary_isolation_from_core` green.

## 8. Deferred

- **Multi-standby failover chaos testing and OTel telemetry hardening (`M9`, `S-1028`):** Stays out of scope for `M8.1`.
- **Dynamic runtime-loaded `Decide` execution for newly deployed schemas (`0523` `q5`):** Gateway mutation execution stays bound to compiled `DomainModule`s (`A4`).

## 9. Open Threads

None. All six questions (`q1` through `q6`) settled with explicit operator acceptance on `2026-12-21`.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Glossary and ADR Reconciliation Decisions](0528-glossary-and-adr-reconciliation-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
