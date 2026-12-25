---
type: architecture
title: PGaAF v3 Architecture, Tracker, and EGM Alignment Decisions
description: Ratified reconciliation decisions across Linear Initiative I-2, docs/05-architecture specifications, live M1 Rust and PostgreSQL 19 code, and generated EGM README contracts.
tags: [architecture, alignment, linear, postgres19, multi-tenancy, uuidv7, codebase-design]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0501, docs/0502, docs/0504, docs/0507, docs/0508, docs/0511, docs/0513, docs/0514, docs/0598]
---

# PGaAF v3 Architecture, Tracker, and EGM Alignment Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. EGM README Scope (q1)](#41-egm-readme-scope-q1)
  - [4.2. Spec-vs-Code Reconciliation Strategy (q2)](#42-spec-vs-code-reconciliation-strategy-q2)
  - [4.3. Linear Initiative I-2 Milestone Repair (q3)](#43-linear-initiative-i-2-milestone-repair-q3)
  - [4.4. Local PostgreSQL 19 Development Topology (q4)](#44-local-postgresql-19-development-topology-q4)
  - [4.5. Deep-Module Refactoring and Stub Retention (q5)](#45-deep-module-refactoring-and-stub-retention-q5)
  - [4.6. Entity Key Strategy: Dual BIGINT PK + Universal UUIDv7 (q7)](#46-entity-key-strategy-dual-bigint-pk--universal-uuidv7-q7)
  - [4.7. Multi-Tenant Multi-Instance Database Architecture (q8)](#47-multi-tenant-multi-instance-database-architecture-q8)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This record locks eight reconciliation decisions (`q1` through `q8`). They resolve divergences across Linear Initiative `I-2`, `docs/05-architecture/`, live M1 code, and EGM `README.md` contracts. It keeps EGM contracts on root and deep modules only, and back-ports proven PostgreSQL 19 findings into `0502`, `0507`, and `0508`. It restores honest Linear tracking across `M0`–`M5`, and pairs local Homebrew `postgresql@19` (`:5432`) Tier 1 runs with Docker Compose for Tier 2 and CI. It also deepens `strata`, `foundation`, and `sql/kernel`, locks dual `BIGINT` identity PKs plus universal `uuidv7()` external IDs, and adds composite `(tenant_id, app_instance_id)` `FORCE RLS` with subscription quotas.

## 2. Terms

- **Module:** Anything with an interface and an implementation, such as a function, crate, SQL schema, or vertical slice. Avoid: `component`, `service`.
- **Interface:** Everything a caller must know to use a module, including type signatures, invariants, error modes, and required configuration. Avoid: `API`, `signature`.
- **Seam:** The location where a module interface lives so behavior can vary without editing callers. Avoid: `boundary`.
- **Adapter:** A concrete implementation that satisfies an interface at a seam. Avoid: `driver`, `wrapper`.
- **Depth:** The behavior a caller or test exercises per unit of interface they must learn. Avoid: `LOC ratio`.

## 3. Why

A four-way comparison checked Linear `I-2`, `docs/05-architecture/`, `build/egm_artefacts/2026-12-14_DRIFT_REPORT.md`, `build/egm_artefacts/goldfish_review_report.md`, and live code. It uncovered tracker progress distortions, seven spec-vs-code divergences, five M1 standards breaches, and shallow stub modules. It also surfaced missing contracts for local Homebrew `postgresql@19` ergonomics, universal `uuidv7()` dual keys, and multi-instance tenancy. Locking these decisions establishes one consistent execution plan before Milestone `M2` (`Forma`) implementation begins.

## 4. Locked Decisions

### 4.1. EGM README Scope (q1)

**Decision:** **Option B — Keep root `README.md` plus contracts for deep modules (`sql/kernel`, `infra/pg19-harness`, `core-axioms`, `forma`, `strata`, `decisions/ledgerdesk`, `conformance`, plus parent index and `src/` READMEs — 16 retained files per `0543` §5) and delete shallow stub READMEs.** _(Amended 2026-12-21 via `build/egm_artefacts/2026-12-21_DRIFT_RESOLUTION_DECISIONS.md` `q7`: full-tree EGM `README.md` coverage — 58 project READMEs across workspace crates and `sql/`, with `.egmignore` excluding `build/`, `docs/`, and `forma/dist/` — is ratified now that all 19 crates are implemented.)_

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| A: Keep all 43 `README.md` files and patch all 8 verified drift items | mixed | good | mixed | poor |
| **B: Keep root `README.md` plus deep-module contracts only and delete shallow stub READMEs** | good | good | mixed | good |
| C: Delete all 42 nested `README.md` files and keep only a concise root `README.md` | good | mixed | good | good |

- **Why B won (and weakest axis):** Preserves high-leverage contracts on modules with real behavior (`sql/kernel`, `infra/pg19-harness`, core crates) while eliminating maintenance churn across 25+ shallow placeholder crates. Its weakest axis is risk: a future full-tree `egm-bootstrap` run will recreate stub READMEs unless `.egmignore` excludes them.
- **Why A lost:** Keeping 43 contracts forces ongoing synchronization across 12 placeholder crates that fail the deletion test.
- **Why C lost:** Deleting `sql/kernel/README.md` and `infra/pg19-harness/README.md` discards verified DDL and container contracts that carry real operational value.

### 4.2. Spec-vs-Code Reconciliation Strategy (q2)

**Decision:** **Option A — Back-port proven PG 19 findings (`0514` §5 `FOR EACH ROW` triggers and `pgaaf_migration_owner` policy) into `0502`/`0507`/`0508`, and track the other 6 divergences as M2/M3 implementation issues in Linear.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Back-port proven PG 19 findings into `0502`/`0507`/`0508` and track the remaining 6 divergences in M2/M3 Linear issues** | good | good | mixed | good |
| B: Rewrite `docs/05-architecture/` to lock the simplified M1 code and SQL as the canonical v3 contract | good | poor | poor | good |
| C: Pause M2/M3 work and immediately refactor M1 Rust and SQL to match `0504` and `0507` in full | mixed | good | good | poor |

- **Why A won (and weakest axis):** Corrects proven PostgreSQL 19 runtime contradictions in ratified specs. It keeps the full `0504` and `0507` target design and avoids stalling M2 delivery. Its weakest axis is risk: M1 code stays simplified until M2 and M3 implementation issues close the ABI and DDL gaps.
- **Why B lost:** Downgrades the ratified architecture to match temporary M1 test scaffolds (untyped `schema_json`, missing `DecisionSlice`, missing `SYSTEM_USER` RLS, missing outbox FIFO fencing).
- **Why C lost:** Blocks Forma (`M2`) and Wave 1 (`M3`) progress behind a full M1 rewrite before the Forma compiler exists to generate DDL and `DecisionSlice` types.

### 4.3. Linear Initiative I-2 Milestone Repair (q3)

**Decision:** **Option A — Close `S-998` to complete `M0` at 100%. File implementation issues under `M2`–`M5`, and add one M1 hygiene issue for `cargo-deny`, `uuid/v4`, `clippy.toml`, and test passwords.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Close `S-998`, file M2–M5 implementation issues, and add one M1 hygiene issue** | good | good | good | good |
| B: Close `S-998` only and leave `M2`–`M5` at 100% as specification milestones, creating `M2-Impl` through `M5-Impl` later | mixed | mixed | mixed | good |
| C: Leave Linear untouched until M2 Forma implementation starts | good | poor | mixed | good |

- **Why A won:** Best on every axis. It resolves the `M0` 80% / `M2`–`M5` 100% status inversion across `P-S-11`, `P-S-12`, and `P-S-13` with zero code churn.
- **Why B lost:** Duplicates milestones across projects and leaves `M2`–`M5` displaying false 100% completion.
- **Why C lost:** Leaves project tracking misleading for anyone inspecting `I-2` progress.

### 4.4. Local PostgreSQL 19 Development Topology (q4)

**Decision:** **Option A — Use local Homebrew `postgresql@19` (`:5432`) via `PGAAF_PRIMARY_DSN` for fast Tier 1 runs, and keep Docker Compose (`infra/pg19-harness`) for two-node Tier 2 replication tests and CI.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Local Homebrew `postgresql@19` (`:5432`) for Tier 1 + Docker Compose (`infra/pg19-harness`) for Tier 2 and CI** | good | good | mixed | good |
| B: Docker Compose (`infra/pg19-harness`) exclusively for both Tier 1 and Tier 2 locally and in CI | mixed | good | good | mixed |
| C: Two local-native Homebrew `postgresql@19` clusters (primary `:5432` + streaming standby) locally, Docker Compose for CI only | mixed | good | mixed | good |

- **Why A won (and weakest axis):** Eliminates Docker startup overhead on the Tier 1 inner loop by reusing local Homebrew `postgresql@19`. That server is the sole native PostgreSQL instance on the host after retiring Postgres.app and Laravel Herd PG 18. It keeps `infra/pg19-harness` for two-node Tier 2 replication parity with CI. Its weakest axis is risk: local Homebrew `postgresql@19` must have `plpgsql_check` and `btree_gist` installed for Axiom A5, and local minor versions can drift from the CI container image.
- **Why B lost:** Requires running Docker containers for every local Tier 1 test cycle.
- **Why C lost:** Maintaining a local native streaming standby cluster adds host setup fragility for a problem Docker Compose already solves deterministically.

### 4.5. Deep-Module Refactoring and Stub Retention (q5)

**Decision:** **Option A — Keep all 17 crates for A7/A8 DAG checks, deepen `strata` (`build_pool`), extract `runtime.ensure_tenant_instance_rls` in `sql/kernel`, and move `accepts_envelope` onto `SurfaceEnvelope`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Keep all 17 crates, deepen `strata`, extract `ensure_tenant_rls`, and move `accepts_envelope` onto `SurfaceEnvelope`** | good | good | good | good |
| B: Delete shallow stub crates now and recreate them when M2–M5 implementation starts | mixed | poor | poor | good |
| C: Leave shallow stubs, `strata`, and duplicated RLS policies untouched until M2 implementation starts | good | mixed | mixed | good |

- **Why A won:** Best on every axis. It preserves the verified `A7` and `A8` Cargo workspace DAG while increasing module depth and locality in `strata`, `foundation`, and `sql/kernel` through small surgical changes.
- **Why B lost:** Breaks `0502` §6.3 and `static_dag_and_purity.rs` immediately.
- **Why C lost:** Leaves duplicated RLS boilerplate across seven SQL tables, unused dependencies in `strata`, and pass-through helpers unaddressed.

### 4.6. Entity Key Strategy: Dual BIGINT PK + Universal UUIDv7 (q7)

**Decision:** **Option A — Dual keys on all entity tables: `BIGINT GENERATED ALWAYS AS IDENTITY` internal PK plus `NOT NULL DEFAULT pg_catalog.uuidv7()` unique external ID, and ban `uuid/v4` workspace-wide (`core-axioms` `serde`-only, `v7` only in gateway/tests).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dual keys (`BIGINT` identity internal PK + `uuidv7()` unique external ID) and workspace-wide `uuid/v4` ban** | good | good | mixed | mixed |
| B: Universal `pg_catalog.uuidv7()` PK on entity tables plus `BIGINT` identity strictly for `outbox_seq` and `ledger_seq`, with workspace-wide `uuid/v4` ban | good | good | good | mixed |

- **Why A won (and weakest axes):** Gives compact 8-byte internal joins, monotonic PK ordering, and non-enumerable `uuidv7()` wire identifiers. It also keeps pure `Decide` crates free of ambient RNG and wall-clock access. Its weakest axes are risk and cost: `Forma` must project both keys across 1:1 `migration_staging` sidecars. Every entity table also maintains one extra unique index on `(tenant_id, app_instance_id, public_id)`.
- **Why B lost:** Keeps 16-byte UUID foreign keys across all entity and sidecar relationships and exposes primary keys directly on wire contracts.

### 4.7. Multi-Tenant Multi-Instance Database Architecture (q8)

**Decision:** **Option A — Shared app schema with composite `(tenant_id, app_instance_id)` `FORCE RLS`, plus `runtime.tenant_entitlements` (subscription tier limits) and `runtime.app_instances` enforcing instance and resource caps transactionally.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Shared app schema with composite `(tenant_id, app_instance_id)` `FORCE RLS` + `runtime.tenant_entitlements` and `runtime.app_instances`** | good | good | mixed | good |
| B: Schema-per-tenant or schema-per-instance inside the app database, cloning app DDL per instance | mixed | mixed | poor | poor |
| C: Keep `tenant_id`-only shared schema for M2/M3 and defer multi-instance tenancy and subscription quotas | good | mixed | poor | good |

- **Why A won (and weakest axis):** Preserves `O(1)` `Forma` migrations, avoids `pg_catalog` bloat, keeps `deadpool-postgres` prepared-statement caching intact, and enforces subscription capacity limits atomically inside PostgreSQL 19 transactions. Its weakest axis is risk: every domain table, pooled session context (`app.instance_id`), and `Forma` DDL template must carry `app_instance_id` from M2 onward.
- **Why B lost:** Cloning schemas per tenant or per instance bloats `pg_catalog`, turns every migration into `O(N)` DDL execution, and breaks static `runtime.v_contract_realization` catalog joins.
- **Why C lost:** Retrofitting `app_instance_id` into every composite PK, FK, partition key, and `FORCE RLS` policy after M2 and M3 tables exist creates a high-risk breaking migration.

## 5. Routine Choices

- **M1 Hygiene Bundle (`q6` — selected A, B, C, D):** Bundle four standards fixes into the M1 hygiene issue before M2 starts. (A) Remove unused `uuid/v4` from `crates/core-axioms/Cargo.toml` and fix stale `DecisionContext.logical_clock_ms` in `crates/decisions/ledgerdesk/clippy.toml`. (B) Align `.github/workflows/ci.yml` with `deny.toml` (`--exclude pgaaf-surface-desktop-slint` on headless CI, `--workspace` on `gui-slint-lane`). (C) Parameterize hardcoded role passwords in `sql/kernel/01_roles_and_extensions.sql` and `ci.yml` via environment variables. (D) Trim `p_title` in `desk.create_work_item` (`sql/kernel/03_ledgerdesk_reference.sql`) to match Rust `CreateWorkItem::decide`.

## 6. Verified Facts

- Root `Cargo.toml` lists 17 `members` and 16 `default-members`, excluding `crates/surfaces/desktop-slint` under Axiom A8. `cargo test --package pgaaf-conformance --test static_dag_and_purity` passes 7 of 7 tests on `HEAD`.
- Linear Initiative `I-2` contains three projects (`P-S-11` In Progress, `P-S-12` Planned, `P-S-13` Planned). `S-998` remains in `Backlog` (`M0` at 80%), while `M1`–`M5` report 100% progress with zero implementation issues in `P-S-12` or `P-S-13`.
- Live `sql/kernel/` already uses PG 19 `pg_catalog.uuidv7()` in `02_runtime_schema.sql` and `03_ledgerdesk_reference.sql`.
- Live M1 code diverges from `docs/05-architecture/` on seven points. These cover `A3` leaf trigger granularity (`0502`/`0508` vs `0514` §5), `PureDecide` ABI (`0504` §4.1), and `outbox`/`command_idempotency` DDL (`0504` §6.2–6.3). They also cover `contract_metadata` `schema_json` and missing `SYSTEM_USER` RLS (`0504` §6.4, `0507`), `LedgerDesk` column names and `WAIT FOR LSN` (`0511`), unconditional `pgaaf_kernel_exec` RLS bypass, and `ci.yml` vs `deny.toml`.
- `build/egm_artefacts/2026-12-14_DRIFT_REPORT.md` and `build/egm_artefacts/goldfish_review_report.md` audited generated `README.md` contracts against stub code (5 minor items) plus 3 additional README items (`README.md:14` `PgLsn` lowercase hex, `README.md:26` 16-crate `cargo test` scope, and restored `default-members` exclusion notes).

## 7. Risks

- **Local Homebrew `postgresql@19` extension parity:** Running Tier 1 against local Homebrew `postgresql@19` on `:5432` requires `plpgsql_check` and `btree_gist` compiled for PostgreSQL 19 on the host. Missing `plpgsql_check` will fail `A5` locally even when CI passes.
- **Dual-key and `app_instance_id` schema width:** Adding `BIGINT` identity PKs, `uuidv7()` unique external IDs, and `app_instance_id` to every domain table and `migration_staging` sidecar increases `Forma` codegen complexity in M2.
- **Unresolved M1-to-M2 ABI gap:** Deferring the full `0504`/`0507` Rust and SQL alignment to M2/M3 leaves M1 tests validating a simplified contract until those implementation tickets close.

## 8. Deferred

None.

## 9. Open Threads

None. We promoted all user discussion threads (`q3` local Homebrew `postgresql@19`, `q6` universal `uuidv7()` + `BIGINT` PK, and `q7` multi-tenant multi-instance architecture) into locked decisions `q4`, `q7`, and `q8`.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Two-Tier Live PG 19 Test Harness and Axiom Falsification CI](0514-two-tier-pg19-harness-and-axiom-falsification-ci.md)
- Next: [Milestone M2 Forma Implementation Seam Decisions](0516-m2-forma-implementation-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
