---
description: Locked design seam decisions for Wave 4 first-party consumer applications (Atelier and B3ZL), generic Forma command codegen, and multi-app gateway and surface projection.
provenance: mixed
related: [docs/0501, docs/0502, docs/0504, docs/0507, docs/0508, docs/0511, docs/0513, docs/0519, docs/0544, docs/0598]
status: ratified
tags: [architecture, wave4, atelier, b3zl, forma, gateway, surfaces, domain-module]
timestamp: 2026-12-15
title: Wave 4 First-Party Consumer Apps Design Decisions (Atelier and B3ZL)
type: architecture
---

# Wave 4 First-Party Consumer Apps Design Decisions (Atelier and B3ZL)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Wave 4 Scope and Atelier-to-B3ZL Build Chain (Q1)](#41-wave-4-scope-and-atelier-to-b3zl-build-chain-q1)
  - [4.2. Forma Generic Command Codegen Seam (Q2)](#42-forma-generic-command-codegen-seam-q2)
  - [4.3. Multi-App Gateway Dispatch and Surface Projection Seam (Q3)](#43-multi-app-gateway-dispatch-and-surface-projection-seam-q3)
  - [4.4. Atelier Domain Model and Self-Hosting Depth (Q4)](#44-atelier-domain-model-and-self-hosting-depth-q4)
  - [4.5. B3ZL Domain Model and Vocabulary Isolation (Q5)](#45-b3zl-domain-model-and-vocabulary-isolation-q5)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This specification locks six design decisions (`q1` through `q6`) for Wave 4 (`Atelier` and `B3ZL`). On `2026-12-15`, the operator accepted Option `A` on all six questions and clarified that `Atelier` builds `B3ZL` end-to-end. `crates/forma` adds declarative generic `CommandKind` variants (`CreateEntity`, `UpdateEntity`, `InsertTemporal`) while keeping the `LedgerDesk` `FORMA_IR_SHA256` digest unchanged. `crates/bin/gateway` introduces a pluggable `DomainModule` registry with dynamic role checks and multi-schema hash verification, and `Web`, `TUI`, and `A2UI` generalize to render any discovered application schema. `Atelier` (`atelier` schema) and `B3ZL` (`b3zl` schema) ship as ordinary **Leaf Consumer Apps** alongside `desk`, with `Atelier` authoring, linting, compiling, and publishing `B3ZL` over public PostgreSQL 19 contracts.

## 2. Terms

- **Leaf Consumer App:** A first-party domain application (`Atelier`, `B3ZL`) compiled by `Forma` and executed solely over public PG 19 `A1`–`A8` contracts without core backdoors or glossary leakage. Avoid: `core module`, `kernel plugin`.
- **DomainModule:** The deep-module gateway seam encapsulating a compiled consumer app's `FORMA_IR_SHA256`, pure `Decide` dispatch, and PG 19 routine bindings behind one uniform interface. Avoid: `app controller`, `route handler`.
- **Generic Forma Command:** A declarative `FormaIR` mutation primitive (`create_entity`, `update_entity`, `insert_temporal`) that generates `A1`–`A5` idempotency, precondition, ledger, outbox, and `NOTIFY` SQL without domain-specific compiler variants. Avoid: `CRUD macro`, `raw SQL escape`.

## 3. Why

Milestones `M0`–`M5` and the Post-M5 Backlog Wave (`S-1015`–`S-1018`) completed the PGaAF v3 kernel, `Forma` compiler, and all eight surfaces against `LedgerDesk`. Wayfinder Map `S-998` explicitly deferred `Atelier` and `B3ZL` under `Not yet specified`. Code inspection showed that `crates/forma` hardcoded `CommandKind` to `LedgerDesk`, `PgGatewayBackend` hardcoded `desk.*` dispatch and roles, and `Web`, `TUI`, `A2UI`, and `Desktop-Slint` hardcoded `desk.list_work_items`. This interview locked the generic seams and consumer domain slices before Wave 4 implementation begins.

## 4. Locked Decisions

### 4.1. Wave 4 Scope and Atelier-to-B3ZL Build Chain (Q1)

**Decision:** **Option A — Ship both `Atelier` (primary `Forma` authoring consumer) and `B3ZL` (decoupled consumer vertical slice built using `Atelier`) in Wave 4. Prove three-app coexistence (`desk` + `atelier` + `b3zl`) and zero `B3ZL` vocabulary leakage into core `GLOSSARY.md`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Ship Atelier + B3ZL together (B3ZL built using Atelier)** | good | good | mixed | good |
| B: Ship Atelier in Wave 4 (M6) and defer B3ZL to Wave 5 (M7) | mixed | good | good | good |
| C: Ship Atelier end-to-end plus B3ZL Forma IR and Decide crate only | poor | mixed | mixed | good |

- **Why A won (and weakest axis):** Option A matches the Wave 4 scope directly and proves `ADR-020` by using `Atelier` to author, lint, and package `B3ZL`. It also proves three-app coexistence and `B3ZL` glossary isolation in one wave while parallelizing cleanly across swarm workers. Its weakest axis is risk because implementing two consumer domains in one branch enlarges the review surface and verification scope.
- **Why B lost:** Deferring `B3ZL` leaves the `Atelier`-to-consumer build chain unproved in Wave 4.
- **Why C lost:** Splitting `B3ZL` between pure crates and unmounted SQL leaves an incomplete consumer slice.

### 4.2. Forma Generic Command Codegen Seam (Q2)

**Decision:** **Option A — Add declarative generic `CommandKind` variants (`CreateEntity`, `UpdateEntity`, `InsertTemporal`) with backward-compatible `LedgerDesk` serde aliases so `Forma` generates 100% of idempotency, `ledger_seq` `FOR UPDATE`, outbox, and `NOTIFY` SQL while preserving `LedgerDesk`'s `FORMA_IR_SHA256`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Declarative generic CommandKind variants + LedgerDesk aliases** | good | good | good | good |
| B: Raw `sql_body` PL/pgSQL command escape hatch in TOML | mixed | mixed | poor | good |
| C: Generic CommandKind variants plus optional custom `sql_body` | good | good | mixed | good |

- **Why A won:** Best on every axis. Declarative generic commands keep `Forma` as a deep module that enforces `A1`–`A5` invariants mechanically for every consumer app. `Atelier` can also author and validate `B3ZL` models cleanly without raw PL/pgSQL strings or `LedgerDesk` digest drift.
- **Why B lost:** Raw PL/pgSQL command bodies duplicate idempotency, ledger, and outbox boilerplate across consumer apps and increase defect risk.
- **Why C lost:** Adding a custom SQL escape hatch weakens mechanical `A3`/`A4` guarantees without a proved Wave 4 need.

### 4.3. Multi-App Gateway Dispatch and Surface Projection Seam (Q3)

**Decision:** **Option A — Add a pluggable `DomainModule` registry in `crates/bin/gateway` with dynamic role checks from `runtime.contract_metadata` and multi-schema `FORMA_IR_SHA256` verification. Generalize `Web`, `TUI`, and `A2UI` to render any discovered app schema while keeping `LedgerDesk` default routes and golden tests green.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pluggable DomainModule registry + schema-driven Web/TUI/A2UI** | good | good | mixed | good |
| B: Pluggable DomainModule registry + Wave 1 and Rex generic surfaces only | mixed | good | good | good |
| C: Separate gateway binaries per consumer app | poor | mixed | poor | mixed |

- **Why A won (and weakest axis):** A `DomainModule` registry turns `PgGatewayBackend` into a multi-app host with zero `desk.*` hardcoding. Schema-driven `Web`, `TUI`, and `A2UI` projection proves `A5` meta-circularity across all headless surfaces without per-app UI glue. Its weakest axis is risk because generalizing `Web`, `TUI`, and `A2UI` must preserve existing Wave 2 and Wave 3 golden-byte tests.
- **Why B lost:** Leaving `Web`, `TUI`, and `A2UI` locked to `LedgerDesk` prevents viewing `Atelier` and `B3ZL` on Wave 2 and Wave 3 surfaces.
- **Why C lost:** Separate gateway binaries duplicate runtime wiring and add workspace maintenance cost.

### 4.4. Atelier Domain Model and Self-Hosting Depth (Q4)

**Decision:** **Option A — Use a three-entity `atelier` schema (`model_project` with `model_project_fact` ledger, `model_revision` with canonical `Forma` TOML and `forma_ir_sha256`, and `release_window` with `WITHOUT OVERLAPS`). Keep `crates/decisions/atelier` pure (`core-axioms` only) and run in-memory `pgaaf-forma` compile and 3VL-lint checks inside `AtelierDomainModule` before PG 19 commit. Expose `create_project`, `register_revision`, and `publish_release` under `atelier_viewer` and `atelier_author`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Three-entity atelier schema + pure Decide + in-memory Forma verify** | good | good | good | good |
| B: Two-entity raw TOML store with external `forma` CLI only | mixed | mixed | good | good |
| C: Fine-grained 8+ table AST IDE schema in PostgreSQL | good | mixed | poor | mixed |

- **Why A won:** Best on every axis. Three entities cover the `ADR-013`/`ADR-020`/`ADR-031` lifecycle (project, content-addressed revision, temporal release window). Keeping `crates/decisions/atelier` dependent only on `core-axioms` preserves `A4` purity and the `A7` sibling DAG. Invoking `pgaaf-forma` in memory inside `AtelierDomainModule` guarantees every committed `B3ZL` revision passes 3VL linting and digest verification before PG 19 commit.
- **Why B lost:** Storing unverified TOML strings breaks `Atelier`'s guarantee that persisted revisions compile cleanly.
- **Why C lost:** Mirroring every `FormaIR` AST node across normalized SQL tables creates dual-AST drift and forces incomplete draft states against strict `A1`/`A3` `NOT NULL` constraints.

### 4.5. B3ZL Domain Model and Vocabulary Isolation (Q5)

**Decision:** **Option A — Focused three-entity `b3zl` schema authored via `Atelier` (`bead` aggregate head + `bead_fact` ledger, `lattice_link` connecting beads with typed relation kinds, and `warp_window` temporal schedule using `WITHOUT OVERLAPS`). Expose commands `create_bead`, `transition_bead`, `link_beads`, and `schedule_warp`, queries `list_beads`, `get_bead`, and `list_links`, and roles `b3zl_viewer` and `b3zl_operator`. Add a conformance check proving zero `B3ZL` terms leak into root `GLOSSARY.md` or core crates.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Three-entity b3zl schema authored via Atelier + glossary isolation test** | good | good | good | good |
| B: Minimal single-entity `bead` schema only | mixed | good | good | good |
| C: Full 13-package v2 B3ZL ontology | poor | poor | poor | poor |

- **Why A won:** Best on every axis. Three entities prove that `Atelier` authors, lints, compiles, and publishes a multi-entity relational and temporal consumer app end-to-end. Mechanical conformance keeps `B3ZL` vocabulary strictly inside `forma/b3zl`, `crates/decisions/b3zl`, and `b3zl` documentation.
- **Why B lost:** A single table does not test relational links or temporal constraints across the `Atelier`-to-`B3ZL` pipeline.
- **Why C lost:** Porting 13 unproved v2 packages violates Karpathy simplicity and reintroduces glossary bloat (`0304` §4).

## 5. Routine Choices

- **Linear Wayfinder Structure and Unlazy Verification Gates (`q6` -> Option A):** Create Milestone `M6 — Wave 4: Atelier and B3ZL Consumer Apps`, a Wave 4 Wayfinder Map (`wayfinder:map`), and child implementation tickets in `P-S-13`. Track completion via orchestrated `.unlazy/wave4-atelier-b3zl/` gates covering `cargo test`, `cargo deny check`, live Tier 1 PG 19 `A1`–`A8` falsification, the `Atelier`-to-`B3ZL` build-and-mount proof, `ste-lint.py`, and two-axis `/code-review`.

## 6. Verified Facts

- `crates/forma/src/ir.rs` currently defines `CommandKind { CreateWorkItem, AssignWorkItem, ReserveSlot }` and serializes `FormaIR` deterministically into `FORMA_IR_SHA256`.
- `crates/bin/gateway/src/backend.rs` and `crates/bin/gateway/src/lib.rs` currently import `pgaaf_decision_ledgerdesk` directly and hardcode `desk.*` dispatch and `desk_operator`/`desk_viewer` role checks.
- `crates/surfaces/{cli,http,mcp,rex}` already dispatch dynamically from `DiscoveryEnvelope`, whereas `crates/surfaces/{web,tui,a2ui,desktop-slint}` reference `desk.list_work_items` and `WorkItemRow`.
- `crates/conformance/tests/static_dag_and_purity.rs` enforces `A4` decision purity and `A7` zero-PG-driver constraints via `cargo metadata` and must cover `crates/decisions/atelier` and `crates/decisions/b3zl`.
- Linear `S-998` (`M0`–`M5`) and Post-M5 Backlog issues `S-1015`–`S-1018` are `Done`.

## 7. Risks

- **Wave 2 and Wave 3 golden-byte regressions (`q3`):** Generalizing `Web`, `TUI`, and `A2UI` to render arbitrary discovered schemas can alter existing `LedgerDesk` HTML or A2UI frame bytes. Mitigation: keep `LedgerDesk` default routes and exact A2UI golden bytes intact while adding schema-parameterized render paths.
- **Multi-app `FORMA_IR_SHA256` drift (`q1`, `q2`):** Changing `FormaIR` serialization for generic commands could shift `LedgerDesk`'s digest. Mitigation: keep `LedgerDesk` TOML fields backward-compatible with `skip_serializing_if` and verify `FORMA_IR_SHA256` stays `f40d8e35a12432cc4e6a1356613ff72b32dabd9bbe6bbd6dff1b6fb60190753b`.
- **Two-app review surface (`q1`):** Shipping both `Atelier` and `B3ZL` in one branch increases diff size. Mitigation: partition work cleanly across non-overlapping swarm workers and enforce `.unlazy/wave4-atelier-b3zl/` plus two-axis `/code-review`.

## 8. Deferred

- **Fine-grained SQL AST projection tables in `Atelier` (`q4` Option C):** Reopen only if multi-user concurrent field-level editing or cross-project SQL AST queries become an active requirement.
- **Desktop-Slint multi-app switcher beyond `LedgerDesk` (`q3`):** `desktop-slint` stays in the separate GUI CI lane (`A8`) and may adopt the generic multi-app view after headless surfaces prove it.

## 9. Open Threads

None. All six questions (`q1`–`q6`) settled with explicit operator acceptance.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Post-M5 Backlog Wave Design Decisions (S-1015 to S-1018)](0544-post-m5-backlog-wave-decisions.md)
- Next: [Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring Decisions](0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
