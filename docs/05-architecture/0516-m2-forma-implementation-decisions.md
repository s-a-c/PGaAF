---
type: architecture
title: Milestone M2 Forma Implementation Seam Decisions
description: Ratified implementation decisions for S-1009 covering idempotency partitions, dual-key PK/FK shapes, zero-NULL contract task bindings, Forma CLI seams, and multi-instance RLS quotas.
tags: [architecture, forma, postgres19, idempotency, multi-tenancy, uuidv7, rls, s-1009]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0501, docs/0504, docs/0507, docs/0508, docs/0538, docs/0598]
---

# Milestone M2 Forma Implementation Seam Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Seven-Day Range-Partitioned Command Idempotency and ON CONFLICT DO SELECT (q1)](#41-seven-day-range-partitioned-command-idempotency-and-on-conflict-do-select-q1)
  - [4.2. Composite Dual-Key Entity PKs and Sidecar FKs (q2)](#42-composite-dual-key-entity-pks-and-sidecar-fks-q2)
  - [4.3. Zero-NULL Contract Task Bindings Table (q3)](#43-zero-null-contract-task-bindings-table-q3)
  - [4.4. Forma CLI Seam and Single-Source LedgerDesk SQL (q4)](#44-forma-cli-seam-and-single-source-ledgerdesk-sql-q4)
  - [4.5. Domain FORCE RLS Hardening and Transactional Instance Quotas (q5)](#45-domain-force-rls-hardening-and-transactional-instance-quotas-q5)
- [5. Verified Facts](#5-verified-facts)
- [6. Risks](#6-risks)
- [7. Deferred](#7-deferred)
- [8. Open Threads](#8-open-threads)
- [9. Navigation](#9-navigation)

</details>

---

## 1. Summary

This record locks five implementation seam decisions (`q1` through `q5`) for Linear issue `S-1009` (Milestone `M2`). Every decision accepted Option `A` on `2026-12-14`. It resolves five concrete contradictions across [0504-gather-decide-commit-abi-and-outbox-rls.md](0504-gather-decide-commit-abi-and-outbox-rls.md), [0507-contract-metadata-discover-surface-and-error-catalog.md](0507-contract-metadata-discover-surface-and-error-catalog.md), [0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md](0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md), and [0538-alignment-and-reconciliation-decisions.md](0538-alignment-and-reconciliation-decisions.md). It specifies UTC `bucket_day` partitioning for `runtime.command_idempotency`, composite `(tenant_id, app_instance_id, id)` primary and foreign keys, a zero-`NULL` `runtime.contract_task_bindings` companion table, the `forma` binary seam inside `crates/forma`, and removal of the `pgaaf_kernel_exec` domain RLS bypass.

## 2. Terms

- **FormaIR:** Canonical typed intermediate representation parsed from declarative TOML models before PG 19 SQL and Rust codegen. Avoid: `schema blob`, `raw AST`.
- **FormaPackage:** Content-addressed deterministic bundle containing a `sha256` manifest, ordered PG 19 SQL units, and generated Rust structs. Avoid: `migration folder`, `SQL dump`.
- **Sidecar Migration Table:** A 1:1 primary-keyed `NOT NULL` table in `migration_staging` used to backfill new attributes without nullable columns. Avoid: `nullable staging column`.
- **Seam:** The location where a module interface lives so behavior can vary without editing callers. Avoid: `boundary`.

## 3. Why

Auditing `0504`, `0507`, `0508`, and `0538` against live PostgreSQL 19 rules and the 17-crate workspace exposed five hard constraints. Raw `created_at` timestamps in a partitioned primary key prevent `ON CONFLICT DO SELECT` from deduplicating retries. Dual-key entities under multi-instance tenancy needed an explicit composite PK and FK shape. Nullable `task_event_proc` in `0507` contradicted Axiom `A3` (`attnotnull = true`). Finally, `S-1009` required an explicit binary seam for `forma` and removal of the temporary M1 `pgaaf_kernel_exec` RLS bypass.

## 4. Locked Decisions

### 4.1. Seven-Day Range-Partitioned Command Idempotency and ON CONFLICT DO SELECT (q1)

**Decision:** **Option A — Partition `runtime.command_idempotency` by UTC `bucket_day date` with `PRIMARY KEY (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)`. Inside `Commit`, probe the 7-day window (`bucket_day >= current_utc_day - 7`) before executing `INSERT ... ON CONFLICT (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day) DO SELECT FOR UPDATE`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: UTC `bucket_day` range partitions + 7-day pre-probe + `ON CONFLICT DO SELECT`** | good | good | mixed | good |
| B: `HASH (tenant_id)` partitions + batch `DELETE` + `REPACK (CONCURRENTLY)` | good | good | good | mixed |

- **Why A won (and weakest axis):** Preserves `0504` §4.4 `DETACH PARTITION CONCURRENTLY` rotation with zero dead tuples and makes same-day `ON CONFLICT DO SELECT FOR UPDATE` genuinely atomic while the 7-day probe prevents cross-midnight duplicates. Its weakest axis is risk: `runtime.ensure_idempotency_partition()` must keep upcoming daily partitions provisioned ahead of UTC midnight.
- **Why B lost:** Periodic `DELETE` statements write WAL per expired row and create vacuum and `REPACK` load, contradicting `0504` §4.4.

### 4.2. Composite Dual-Key Entity PKs and Sidecar FKs (q2)

**Decision:** **Option A — Use composite internal `PRIMARY KEY (tenant_id, app_instance_id, id)` (`id BIGINT GENERATED ALWAYS AS IDENTITY`) plus `UNIQUE (tenant_id, app_instance_id, public_id)` (`public_id UUID NOT NULL DEFAULT pg_catalog.uuidv7()`). Sidecars in `migration_staging` copy `(tenant_id, app_instance_id, id)` with `FOREIGN KEY (tenant_id, app_instance_id, id) REFERENCES ... ON DELETE RESTRICT`. Partitioned ledgers use `PRIMARY KEY (tenant_id, app_instance_id, fact_seq, occurred_at)`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Composite `(tenant_id, app_instance_id, id)` PK/FK + unique `public_id`** | good | good | good | mixed |
| B: Bare `id` PK/FK with separate `tenant_id` and `app_instance_id` RLS columns | good | mixed | mixed | good |

- **Why A won (and weakest axis):** Enforces tenant and instance isolation structurally inside every foreign key. No backfill or routine can link an internal `id` across instances. It also aligns with `WITHOUT OVERLAPS` temporal primary keys. Its weakest axis is cost: every internal PK and FK index stores 40 bytes instead of 8 bytes.
- **Why B lost:** Bare `FOREIGN KEY (id)` cannot reject cross-instance references at constraint time and relies solely on RLS and routine logic.

### 4.3. Zero-NULL Contract Task Bindings Table (q3)

**Decision:** **Option A — Keep `runtime.contract_metadata` 100% `NOT NULL` and extract a 1:1 100% `NOT NULL` table `runtime.contract_task_bindings (command_proc_oid regprocedure PRIMARY KEY REFERENCES runtime.contract_metadata(proc_oid), event_proc_oid regprocedure NOT NULL REFERENCES runtime.contract_metadata(proc_oid))` with `FORCE RLS`. Compute `is_task` in `runtime.v_contract_realization` via `EXISTS` with zero `LEFT JOIN`s.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Zero-`NULL` `runtime.contract_task_bindings` companion table + `EXISTS`** | good | good | good | good |
| B: Keep nullable `task_event_proc` and exempt it from Axiom `A3` | good | mixed | mixed | good |

- **Why A won:** Best on every axis. It costs nothing here. Preserves 100% `attnotnull = true` across every schema, keeps a real foreign key to `runtime.contract_metadata(proc_oid)`, and avoids 3VL `LEFT JOIN`s.
- **Why B lost:** Weakens the Axiom `A3` catalog gate with a special-case column exemption.

### 4.4. Forma CLI Seam and Single-Source LedgerDesk SQL (q4)

**Decision:** **Option A — Expose `[[bin]] name = "forma"` inside `crates/forma` (`build`, `check --drift`, `schema-export`, `lint-sql`), and wire `crates/bin/dba-ops` for live PG 19 `migrate apply` and `outbox replay|skip`. Compile `forma/ledgerdesk/forma.toml` as the single source of truth so its generated SQL replaces hand-written `sql/kernel/03_ledgerdesk_reference.sql` in CI.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `[[bin]] name = "forma"` in `crates/forma` + single-source generated LedgerDesk SQL** | good | good | good | good |
| B: Fold `forma` into `crates/bin/dba-ops` and keep hand-written `03_ledgerdesk_reference.sql` | mixed | mixed | poor | good |

- **Why A won:** Best on every axis. It costs nothing here. Preserves the exact 17-crate workspace DAG and Axiom `A7` zero-PG-driver guarantee on `crates/forma`, while proving `Forma`-generated DDL end-to-end in live PG 19 CI.
- **Why B lost:** Couples offline compilation to `dba-ops` PG drivers and leaves `03_ledgerdesk_reference.sql` vulnerable to hand-written drift.

### 4.5. Domain FORCE RLS Hardening and Transactional Instance Quotas (q5)

**Decision:** **Option A — Remove `current_user = 'pgaaf_kernel_exec'` from domain and sidecar `FORCE RLS` policies. Keep `pgaaf_kernel_exec` cross-tenant access scoped strictly to `runtime.outbox` worker routines and `runtime.principal_bindings` lookup. Enforce `max_app_instances` atomically in `runtime.provision_app_instance()` via `SELECT ... FOR UPDATE` on `runtime.tenant_entitlements` raising `SQLSTATE P0013` on quota breach.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Drop domain `pgaaf_kernel_exec` RLS bypass + `FOR UPDATE` `P0013` quota cap** | good | good | good | good |
| B: Retain `pgaaf_kernel_exec` bypass on all tables + unlocked `COUNT(*)` quota check | good | poor | poor | good |

- **Why A won:** Best on every axis. It costs nothing here. Because `session_user` stays `pgaaf_gateway_role` inside `SECURITY DEFINER` commit routines, `FORCE RLS` isolates `(tenant_id, app_instance_id)` even inside commit procedures, and `FOR UPDATE` prevents concurrent provisioning races.
- **Why B lost:** Leaves `0538` divergence #6 open and permits race conditions to exceed subscription limits.

## 5. Verified Facts

- Local Homebrew `postgresql@19` (`:5432`, sole native PostgreSQL server on the host after retiring Postgres.app and Laravel Herd PG 18) runs PostgreSQL 19.0 with `btree_gist 1.9` available but lacks `plpgsql_check`. The cached Docker image `pgaaf/postgres19-plpgsql-check:19.0-2.11.1` provides both `btree_gist 1.9` and `plpgsql_check v2.11.1` for full Tier 1 and Tier 2 verification.
- `crates/core-axioms` carries `uuid` with `serde` only (no `v4` or `v7`), preserving Axiom `A4` determinism across pure decision crates.

## 6. Risks

- **Daily partition provisioning (`q1`):** Commands executed on a UTC day without a provisioned `runtime.command_idempotency` partition fail insert until `runtime.ensure_idempotency_partition()` creates that day's partition. Mitigation: kernel bootstrap pre-creates a 15-day window (`-7..+7` days) and `dba-ops` maintains future partitions.
- **Composite key width (`q2`):** 40-byte composite PK/FK entries increase B-tree index size relative to bare 8-byte `BIGINT` keys. Mitigation: acceptable trade-off for structural cross-instance referential safety under `0538` `q8`.

## 7. Deferred

None. All five `S-1009` implementation seams are locked for immediate Milestone `M2` execution.

## 8. Open Threads

None.

## 9. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [PGaAF v3 Architecture, Tracker, and EGM Alignment Decisions](0538-alignment-and-reconciliation-decisions.md)
- Next: [Milestone M3 Wave 1 Implementation Seam Decisions](0517-m3-wave1-implementation-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
