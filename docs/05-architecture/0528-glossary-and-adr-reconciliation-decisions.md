---
description: Locked decisions from the grill-with-docs review of GLOSSARY.md, multi-context GLOSSARY-MAP.md topology, term disambiguation, and active ADR drift reconciliation.
provenance: mixed
related: [docs/0328, docs/0331, docs/0501, docs/0502, docs/0508, docs/0522, docs/0526, docs/0547, docs/0598]
status: ratified
tags: [architecture, glossary, domain-modeling, adr, reconciliation, decisions]
timestamp: 2026-12-20
title: GLOSSARY.md Domain Model and ADR Reconciliation Decisions
type: architecture
---

# GLOSSARY.md Domain Model and ADR Reconciliation Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Multi-Context Glossary Topology (Q1)](#41-multi-context-glossary-topology-q1)
  - [4.2. Glossary Abstraction Bar and Thematic Grouping (Q2)](#42-glossary-abstraction-bar-and-thematic-grouping-q2)
  - [4.3. Active ADR and Documentation Drift Scope (Q3)](#43-active-adr-and-documentation-drift-scope-q3)
  - [4.4. Term Disambiguation and Factual Corrections (Q4)](#44-term-disambiguation-and-factual-corrections-q4)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)

</details>

---

## 1. Summary

This specification records six locked decisions (`q1` through `q6`) from the `grill-with-docs` review of [GLOSSARY.md](../../GLOSSARY.md) on `2026-12-20`. The platform adopts a multi-context glossary topology anchored by [GLOSSARY-MAP.md](../../GLOSSARY-MAP.md). Root [GLOSSARY.md](../../GLOSSARY.md) defines the PGaAF v3 Platform context with 50 terms in 5 thematic clusters and zero `B3ZL` vocabulary leakage. [forma/atelier/GLOSSARY.md](../../forma/atelier/GLOSSARY.md) and [forma/b3zl/GLOSSARY.md](../../forma/b3zl/GLOSSARY.md) define bounded-context terms beside each app's canonical `Forma` model. This pass reconciles seven factual errors, four medium drift items, three term collisions, and active inconsistencies across `0501`, `0502`, `0508`, `0522`, `0526`, `0598`, `0331`, `0328`, and `sql/kernel/README.md`.

## 2. Terms

- **Axiom Core:** The minimal set of eight falsifiable PostgreSQL 19 and Rust invariants (`A1`–`A8`) governing every kernel and workspace crate. Avoid: `CORE profile`, `v2 baseline`.
- **Derived Surface Projection:** A surface concept (`Resource` from a keyed query, or `Task` from a command and event) projected in the **Surface Discovery Envelope**. Avoid: `fifth primitive`, `ad-hoc JSONB hint`, `Read-Only Projection`.
- **Gate 5 Optional Seam:** An opt-in PostgreSQL extension in an isolated `seam_*` schema whose `DROP ... CASCADE` leaves the **Axiom Core** and core consumer schemas intact. Avoid: `core contrib extension`, `Optional Extension Table`, `Sidecar Migration Table`.
- **Leaf Consumer App:** A domain application compiled by `Forma` and hosted exclusively over public **Axiom Core** contracts (`A1`–`A8`) with zero kernel backdoors. Avoid: `core plugin`, `privileged app`.
- **Read-Only Projection:** A normalized derived table and invoker-scoped view materialized atomically from a canonical source of truth, with direct writes revoked. Avoid: `mutable cache table`, `secondary source of truth`, `Derived Surface Projection`.
- **Rejection Gate:** The five-step mechanical gate requiring derivation, falsifiable necessity/impossibility, binary minimality, an executable falsifier, and containment outside the **Axiom Core**. Avoid: `soft guideline`, `optional rule`, `four-step gate`.

## 3. Why

Six delivery waves (`0502`–`0547`) expanded PGaAF v3 from a 17-crate Wave 1 kernel into a 19-crate, 8-surface, 3-app platform. Those waves added custom PostgreSQL 19 datatypes (`0526`), read-only `Atelier` SQL AST projections, and deep `B3ZL` graph and temporal features (`0547`). Root [GLOSSARY.md](../../GLOSSARY.md) drifted from live code and ADRs, leaving seven factual errors and missing core terms like `Atelier`, `3VL`, `Gather-Decide-Commit`, and `TypeCatalog`. `B3ZL` also lacked a bounded-context glossary because CI enforces zero `B3ZL` terms in root [GLOSSARY.md](../../GLOSSARY.md).

## 4. Locked Decisions

### 4.1. Multi-Context Glossary Topology (Q1)

**Decision:** **Option A — Keep root `GLOSSARY.md` as the PGaAF v3 Platform context (with zero `B3ZL` terms) and add `GLOSSARY-MAP.md` linking `forma/atelier/GLOSSARY.md` and `forma/b3zl/GLOSSARY.md`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Root platform glossary + `GLOSSARY-MAP.md` + app glossaries** | good | good | mixed | good |
| B: Single root `GLOSSARY.md` only, leaving `B3ZL` terms in `0522`/`0547` | mixed | good | good | good |
| C: Evict `Atelier` from root `GLOSSARY.md` into `forma/atelier/GLOSSARY.md` | mixed | mixed | mixed | good |

- **Why A won (and weakest axis):** Option A matches bounded-context domain modeling and gives `Atelier` and `B3ZL` dedicated glossaries outside `wave4_b3zl_vocabulary_isolation_from_core`. It also keeps real platform seams (`Atelier Deployment Pull`, `Forma Preview Seam`) visible at the root. Its weakest axis is risk: three glossary files can drift if future waves skip updating app glossaries.
- **Why B lost:** Option B leaves `B3ZL` domain terms buried inside design specs instead of a dedicated glossary.
- **Why C lost:** Option C severs real platform seams hosted inside `crates/bin/dba-ops` and `crates/foundation` from the platform glossary.

### 4.2. Glossary Abstraction Bar and Thematic Grouping (Q2)

**Decision:** **Option A — Define what each concept is with concise anchors, drop `Baseline Acceptance`, bold all cross-referenced glossary terms, and group entries under five thematic subheadings.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Conceptual prose + concise anchors + 5 thematic clusters + drop CI tooling term** | good | good | good | good |
| B: Zero-identifier prose + flat alphabetical list | mixed | good | good | good |
| C: Keep current flat list and SQL/Rust/CLI snippets, fixing factual errors only | mixed | poor | mixed | good |

- **Why A won:** Option A is best or tied on every axis. It keeps definitions tight and conceptual, removes non-domain CI tooling noise (`Baseline Acceptance` stays in `0546`), preserves concise anchors, and makes 50 terms scannable.
- **Why B lost:** Option B removes helpful orientation anchors and keeps a long flat list.
- **Why C lost:** Option C leaves implementation snippets inside ubiquitous-language definitions and keeps tooling noise in the domain glossary.

### 4.3. Active ADR and Documentation Drift Scope (Q3)

**Decision:** **Option A — Reconcile `GLOSSARY.md`, the new context glossaries, and active reference/index docs (`0501`, `0598`, `0502`, `0508`, `0522`, `0526`/`0331`/`0328` status, `sql/kernel/README.md`), leaving historical wave logs (`0514`–`0519`) untouched.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Fix glossaries + active reference/index docs, keeping historical wave logs immutable** | good | good | mixed | good |
| B: Fix glossaries + `0501`/`0598` indexes only | mixed | mixed | good | good |
| C: Rewrite historical wave logs + add parallel `docs/adr/` folder | mixed | poor | poor | mixed |

- **Why A won (and weakest axis):** Option A eliminates every active contradiction between `GLOSSARY.md`, living architecture specs, and live PG 19 and Rust code. It also preserves point-in-time wave records and the repository's `05xx` numbering. Its weakest axis is risk: editing living specs requires surgical care so ratified decisions remain intact.
- **Why B lost:** Option B leaves active contradictions (5-variant `FormaTypeRef`, 4-step Rejection Gate, `3.0` vs `3.3`, `draft` status on shipped specs) unresolved.
- **Why C lost:** Option C rewrites historical point-in-time records and creates a duplicate ADR tree outside `docs/05-architecture/`.

### 4.4. Term Disambiguation and Factual Corrections (Q4)

**Decision:** **Option A — Rename `Derived Projection` to `Derived Surface Projection`, reserve `Read-Only Projection` and `Derived AST Projection`, add mutual `_Avoid_` guards across extension/staging tables, and apply all factual fixes.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Rename to `Derived Surface Projection` + mutual `_Avoid_` guards + all factual fixes** | good | good | good | good |
| B: Keep `Derived Projection` name + add `_Avoid_` note + factual fixes | mixed | mixed | mixed | good |

- **Why A won:** Option A is best or tied on every axis. It removes the live collision between surface `Resource`/`Task` derivation and Wave 6 read-only SQL AST projections. It also separates the three extension and staging patterns and aligns every existing definition with live PG 19 and Rust code.
- **Why B lost:** Option B leaves two distinct projection mechanisms sharing the same overloaded phrase.

## 5. Routine Choices

- **Missing platform term clusters (`q5` -> Options `A`, `B`, `C`, `D`):** Added all four clusters to root [GLOSSARY.md](../../GLOSSARY.md). The new entries cover execution and tenancy (`Gather-Decide-Commit`, `Fact Ledger`, `Event Outbox`, `Multi-Instance Tenancy`, `Gateway`, `Strata`), type system and compiler (`TypeCatalog`, `Three-Valued Logic Linter`, `Two-Transaction Type Upgrade`, `Temporal Constraint`, `Generic Forma Command`, `DAG Guard`, `Read-Only Projection`), app boundaries (`Surface`, `DomainModule`, `Leaf Consumer App`, `Atelier`, `Gate 5 Optional Seam`), and runtime mechanics (`Dual-Path Session Trust`, `Schema Type Epoch`, `CoalescedEventStream`, `McpTask`).
- **Bounded-context glossary placement (`q6` -> Option `A`):** Colocated [forma/atelier/GLOSSARY.md](../../forma/atelier/GLOSSARY.md) and [forma/b3zl/GLOSSARY.md](../../forma/b3zl/GLOSSARY.md) beside each app's `forma.toml` source and linked both from [GLOSSARY-MAP.md](../../GLOSSARY-MAP.md).

## 6. Verified Facts

- `crates/conformance/tests/wave4_consumer_apps.rs:723-782` scans root `GLOSSARY.md` and core crates (`core-axioms`, `forma`, `strata`, `foundation`, `surfaces`) and rejects `b3zl`, `lattice_link`, `warp_window`, `bead`, and `beads`.
- `sql/kernel/02_runtime_schema.sql:819-832` keys `runtime.command_idempotency` on `(tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)` and validates `request_sha256` separately (`P0010`).
- `sql/kernel/02_runtime_schema.sql:47-61` wraps `runtime.command_receipt_v1` in `runtime.strict_command_receipt_v1` (`num_nulls(...) = 0`).
- `sql/kernel/02_runtime_schema.sql:630-808` emits `schema_version = '3.3'` with `types`. `crates/foundation/src/lib.rs:212-236` projects JSON Schema `$defs` in `TypeCatalog::defs_for_operations`.
- `sql/kernel/02_runtime_schema.sql:414-417` stores `Task` derivation in 1:1 `NOT NULL` `runtime.contract_task_bindings`.
- `crates/forma/src/ir.rs:68-72` defines `FormaTypeRef` with three variants: `Builtin`, `Domain`, and `Enum`.
- `Cargo.toml:3-43` defines a 19-crate workspace (18 headless `default-members` plus `pgaaf-surface-desktop-slint`) serving 8 surfaces (`cli`, `http`, `mcp`, `web`, `tui`, `desktop-slint`, `a2ui`, `rex`).

## 7. Risks

- **Multi-file glossary drift:** Three glossary files (`GLOSSARY.md`, `forma/atelier/GLOSSARY.md`, `forma/b3zl/GLOSSARY.md`) require updates in future waves when domain models change.
- **Core vocabulary isolation regression:** Any accidental `B3ZL` term in root `GLOSSARY.md` fails `wave4_b3zl_vocabulary_isolation_from_core` immediately in CI.

## 8. Deferred

None. Every branch of the review settled in Rounds 1 and 2.

## 9. Open Threads

None.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Wave 6 Deep B3ZL Domain and Atelier SQL AST Projections Decisions (M8)](0547-wave6-b3zl-domain-and-atelier-ast-projections-decisions.md)
- Next: [Milestone M8.1 Atelier Self-Upgrade and Compatibility Reports Decisions (ADR-022, ADR-032, ADR-033)](0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
