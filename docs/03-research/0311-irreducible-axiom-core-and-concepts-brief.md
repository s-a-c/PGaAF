---
type: concept
title: Irreducible Axiom Core and EGM Concepts Brief
description: Candidate eight-axiom core, mechanical unproved-extension rejection gate, v2 concept triage, and EGM concepts brief for PGaAF v3.
tags: [research, axioms, egm, architecture, postgresql, rust]
timestamp: 2026-12-13
provenance: agent
status: archived
related: [docs/0301, docs/0302, docs/0304, docs/0307, docs/0308, docs/0313, docs/0314, docs/0316, docs/0502]
---

# Irreducible Axiom Core and EGM Concepts Brief

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Overview](#1-overview)
- [2. Candidate Minimal Irreducible Axiom Core](#2-candidate-minimal-irreducible-axiom-core)
  - [2.1. The Eight Falsifiable Axioms](#21-the-eight-falsifiable-axioms)
  - [2.2. Mechanical Unproved-Extension Rejection Gate](#22-mechanical-unproved-extension-rejection-gate)
- [3. Analysis](#3-analysis)
  - [3.1. Classification of v2 Concepts](#31-classification-of-v2-concepts)
  - [3.2. Five Counter-Arguments Against the Target Constraints](#32-five-counter-arguments-against-the-target-constraints)
- [4. Goals vs Non-Goals](#4-goals-vs-non-goals)
- [5. Alternatives Weighed](#5-alternatives-weighed)
- [6. Key Decisions and Staging for Next Steps](#6-key-decisions-and-staging-for-next-steps)

</details>

---

## 1. Overview

- **Author:** `s-a-c`
- **Date:** `2026-12-13`
- **Status:** Historical Stage 1–2 hypothesis. Ratified normative wording, falsification tiers, Rejection Gate 3, and Cargo workspace DAG now live in [0502-axiom-core-rejection-gate-and-workspace-dag.md](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md).

PGaAF v3 is an axiomatically strict application platform built exclusively on server-only PostgreSQL 19 and Rust. PostgreSQL 19 enforces every relational and security invariant directly inside ACID transactions. One Rust Cargo workspace owns compilation, runtime coordination, causal observation, and wire-protocol projection across all seven UI surfaces.

Unlike PGaAF v2 (`PGaAF-v2-archive/dev`, commit `237b530`, `ADR-055` to `ADR-058`), v3 defines a small irreducible axiom core and rejects every unproved extension by default.

## 2. Candidate Minimal Irreducible Axiom Core

### 2.1. The Eight Falsifiable Axioms

Every axiom below is non-overlapping and testable against live PostgreSQL 19 or `rustc`/`cargo`:

| ID | Axiom | Strict Invariant | Mechanical Falsification Test |
| --- | --- | --- | --- |
| **A1** | **PG 19 Relational Authority** | PostgreSQL 19 owns all writes and enforces every `CHECK`, `FOREIGN KEY`, `UNIQUE`, and `EXCLUDE`/`WITHOUT OVERLAPS` rule inside ACID transactions. | Direct `psql` writes bypassing Rust fail with `SQLSTATE 23xxx` on 100% of invalid inputs. |
| **A2** | **Non-Superuser Fail-Closed RLS** | Every runtime role and `SECURITY DEFINER` owner uses `NOSUPERUSER NOBYPASSRLS`. Every domain table enforces `FORCE ROW LEVEL SECURITY`. | Catalog query returns 0 superuser/bypass `SECURITY DEFINER` routines. Direct `set_config` fails to elevate visibility. |
| **A3** | **Append-Only Fact Ledger and Null-Impossible Domain** | Accepted writes append immutable facts and update `NOT NULL` domain columns. Absence projects through Rust `Option<T>` and `Result<T, E>`. | `BEFORE UPDATE OR DELETE OR TRUNCATE` (`ENABLE ALWAYS TRIGGER`) blocks accidental DML. `pg_attribute.attnotnull` is true on every domain and staging column. |
| **A4** | **Pure Decision, Atomic Commit, Outbox Effect** | Mutations split into pure deterministic decision, single-transaction PG 19 commit with optimistic precondition verification, and post-commit `FOR UPDATE SKIP LOCKED` outbox worker. | Decision crate forbids `std::net`, `std::fs`, and async runtime deps. Rollback leaves zero outbox rows. |
| **A5** | **Single Live Meta-Circular Catalog** | Every operation, type, policy, and error maps from `pg_catalog` joined with relational contract metadata. Surfaces never execute raw SQL strings. | Emitted surface manifest matches `discover_surface()` with zero diff. `to_regtype()` and `plpgsql_check` gate all DDL. |
| **A6** | **Commit-Monotonic Causal Observation** | Reads observe committed transactions only, advance monotonically by LSN, enforce Read-Your-Writes via top-level `WAIT FOR LSN`, and resync on LSN gaps or policy-epoch increments. | Concurrency suite injects uncommitted writes, standby lag, and role revocations with zero leaks or regressions. |
| **A7** | **One-Way State Ownership** | Authority flows one way: `Domain State` -> `Application State` -> `Presentation Model` -> `Renderer State`. Surfaces stay replaceable protocol adapters. | `cargo metadata` proves surface crates have zero dependency on PostgreSQL drivers or domain write tables. |
| **A8** | **Single-Toolchain Rust and PG 19 Boundary** | All PGaAF-owned kernel, compiler, gateway, test, and first-party surface code builds and passes conformance with only `cargo` and PostgreSQL 19. | Clean container holding only Rust and PG 19 runs `cargo test --workspace` and live PG 19 conformance with exit 0. |

```mermaid
---
title: Eight-Axiom Dependency Architecture (A1-A8)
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
flowchart TB
    A1["A1: PG 19 Relational Authority"]
    A2["A2: Non-Superuser FORCE RLS"]
    A3["A3: Immutable Facts & Null-Impossible"]
    A4["A4: Pure Decide / Atomic Commit / Outbox"]
    A5["A5: Single Meta-Circular Catalog"]
    A6["A6: Commit-Monotonic LSN Observation"]
    A7["A7: One-Way State & Leaf Surfaces"]
    A8["A8: Rust-Only + PG 19 Toolchain"]
    A1 --> A2
    A1 --> A3
    A2 --> A4
    A3 --> A4
    A1 --> A5
    A4 --> A6
    A5 --> A7
    A6 --> A7
    A8 -. "Governs All" .-> A1
    A8 -. "Governs All" .-> A7
```

Diagram summary: Axioms A1 through A6 anchor relational authority, security, immutability, purity, catalog truth, and causal reads in PostgreSQL 19. Axioms A7 and A8 constrain Rust surfaces and the toolchain.

### 2.2. Mechanical Unproved-Extension Rejection Gate

Any proposed feature, crate, daemon, or protocol primitive outside **A1–A8** fails closed unless it passes all five gates in order:

1. **Gate 1 (Derivation Test):** If a model, SQL view, policy, or replaceable surface adapter can express the requirement using A1–A8, reject it from the core.
2. **Gate 2 (Falsifiable Necessity Proof):** Provide a minimal failing test proving the requirement is impossible without the extension. Ergonomics alone fails this gate.
3. **Gate 3 (Minimality Test):** Verify no existing axiom already satisfies the requirement and that no second language or database enters the core.
4. **Gate 4 (Executable Falsifier):** Ship a live PG 19 SQL test or `cargo test` invariant that fails when the extension violates its contract.
5. **Gate 5 (Containment Test):** Place the extension behind an explicit adapter seam (`A7`) with zero blast radius on A1–A6 if deleted.

```mermaid
---
title: Five-Gate Mechanical Rejection Pipeline for Unproved Extensions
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
    PROP["Proposed Extension"] --> G1{"G1: Expressible via A1-A8?"}
    G1 -- "Yes" --> REJ["REJECT: Build in User or Adapter Space"]
    G1 -- "No" --> G2{"G2: Minimal Failing Proof?"}
    G2 -- "No" --> REJ
    G2 -- "Yes" --> G3{"G3: No 2nd Language or DB?"}
    G3 -- "No" --> REJ
    G3 -- "Yes" --> G4{"G4: Executable Falsifier?"}
    G4 -- "No" --> REJ
    G4 -- "Yes" --> G5{"G5: Zero Blast Radius on A1-A6?"}
    G5 -- "No" --> REJ
    G5 -- "Yes" --> ADM["ADMIT Behind Capability Seam"]
```

Diagram summary: The pipeline rejects every proposed feature outside A1–A8 by default. An extension enters only after passing all five ordered mechanical gates.

## 3. Analysis

### 3.1. Classification of v2 Concepts

Evaluating v2 concepts from `0201-pgaaf-architecture.md` and `ADR-055` to `ADR-058` against A1–A8 separates derived core capabilities from unproved extensions:

| v2 Concept | Classification | Verdict |
| --- | --- | --- |
| **Strata** | Derived (A1–A6) | Keep PG 19 runtime stripped of `PGlite` and `LOCAL` profile. |
| **Forma** | Derived (A1, A3, A5) | Keep compiler targeting native PG 19 directly. Delete `pg18_wasm_compatible`. |
| **Foundation** | Partially Derived (A7) | Keep `Presentation Model` and `Application Protocol`. Delete legacy shims and plugin hosts. |
| **Seven-Primitive Contract** | Split | Locked (`q3 -> A`): Keep four core primitives (`Command`, `Query`, `Event`, `Policy`). Derive `Resource`, `Task`, and `Schema & Error`. |
| **Dual-Kernel (`wasm32-wasip2`)** | Unproved Extension | Reject `Model A` WASM from core. Admit `Model B` only if Gate 1–5 passes. |
| **Dual-Principal Auth** | Derived (A2) | Keep PG 19 `NOSUPERUSER NOBYPASSRLS`, `SYSTEM_USER`, and OAuth claims. |
| **Three-Plane Reactivity** | Split | Keep Plane 1 (`NOTIFY`) and Plane 3 (`WAIT FOR LSN`). Reject Plane 2 (`ElectricSQL`/`TanStack DB`) from core. |
| **Self-Hosting Atelier** | Consumer App | Demote to ordinary leaf consumer. Never warp core axioms for offline browser editing. |
| **Federated Registry** | Unproved Extension | Reject. Single-cluster `pg_catalog` and `contract_metadata` suffice. |
| **Extension Points (`ADR-023..027`)** | Unproved Extension | Reject until core apps ship and prove necessity. |
| **7-Monad SDK (`pgaaf-libraries`)** | Unproved Extension | Reject. Use native Rust `Option`, `Result`, structs, and `async fn`. |
| **B3ZL (`Bed`/`Lattice`/`Warp`)** | Consumer App | Decouple completely from core glossary and axioms. |

### 3.2. Five Counter-Arguments Against the Target Constraints

Strict EGM stress-testing exposes five genuine contradictions inside the target constraints themselves:

1. **Rust-only conflicts with all seven UI surfaces.** Web browsers need JS glue for WASM or SSE DOM patching. Mobile A2UI targets Flutter, SwiftUI, and Kotlin. Rex extensibility requires Lua. Either define Rust-only as Rust-owned binaries emitting foreign wire contracts, or narrow the surface set.
2. **A minimal axiom core conflicts with seven simultaneous surface quirks.** Supporting A2UI regex limits, SEP-1865 `ui://` CSP headers, MCP `runtime.handles`, and Rex `OSC7577_TOKEN` inside core tables recreates v2's unbuilt bloat (`0201` §16.1).
3. **Excising PGlite forces a binary kernel choice.** Without PGlite, `Engine-Once WASM` dies, exposing a direct choice between native Rust `Gather-Decide-Commit` and PG 19 SQL/PL/pgSQL-first transitions. It also requires a fast local PG 19 `TEMPLATE`/`SAVEPOINT` test harness to replace sub-5ms PGlite tests.
4. **Keeping Plane 2 (`ElectricSQL` + `TanStack DB` + `PgBouncer`) violates Rust-only.** Plane 2 pulls Elixir, TypeScript, and C daemons plus an unsolved multi-shape LSN barrier (`A13`) into the stack.
5. **Dogmatic zero-`NULL` SQL fights PostgreSQL 19.** PostgreSQL forbids `NOT NULL` on composite type attributes (`0201` §4.6), yields `NULL` on `LEFT JOIN`, and needs nullable staging columns for zero-downtime `pgroll` expand migrations (`0201` §5.2).

```mermaid
---
title: Ideal Final Result vs Core Tensions to Resolve in Stage 2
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
flowchart TB
    IFR["Ideal Final Result: Tiny PG 19 + Rust Core + Zero Unproved Extensions"]
    T1["Tension 1: Rust-Only vs Browser, Mobile, and Lua Hosts"]
    T2["Tension 2: Native Rust Decide vs PG 19 SQL-First Kernel"]
    T3["Tension 3: 4 Core Primitives vs 7-Primitive MCP/OpenAPI Surface"]
    T4["Tension 4: 2-Plane Reactivity vs Plane-2 ElectricSQL Sync"]
    T5["Tension 5: Zero-NULL Domains vs Expand-Contract Migrations"]
    T1 --> GRILL["Stage 2: /grill-with-ui + EGM Goldfish Review"]
    T2 --> GRILL
    T3 --> GRILL
    T4 --> GRILL
    T5 --> GRILL
    GRILL --> IFR
```

Diagram summary: Five concrete architectural tensions sit between the current hypothesis and the Ideal Final Result, forming the exact agenda for Stage 2 grilling.

## 4. Goals vs Non-Goals

- **In-Scope Goals:**
  1. Ratify a falsifiable eight-axiom core (`A1–A8`) enforced mechanically by PostgreSQL 19 and Cargo CI.
  2. Enforce database-level relational, temporal, immutability, and `FORCE RLS` invariants on server-only PG 19.
  3. Build one Rust Cargo workspace with live PG 19 conformance and zero polyglot host glue.
  4. Project the single meta-circular contract across all seven UI surfaces through strictly isolated leaf adapters.
- **Out-of-Scope Non-Goals:**
  1. `PGlite`, `LOCAL` profile parity, `pg18_wasm_compatible` SQL subsets, and offline browser databases.
  2. Python v1 oracles, Bun/Effect-TS hosts, `jco`, React/Vite, `TanStack DB`, `OpenTUI`, and 7-monad SDKs.
  3. Speculative extension-point frameworks (`ADR-023` to `ADR-027`), federated registries (`ADR-035` to `ADR-036`), and per-directory `EGM.md` AST mirrors.
  4. Reverted PG 19 Beta 4 features (`SQL/PGQ`, `FOR PORTION OF`, `MERGE/SPLIT PARTITIONS`, `pg_get_*_ddl()`).

## 5. Alternatives Weighed

- **Evolve `PGaAF-v2-archive` in place (`ADR-057`/`058`):** Rejected. v2 carries 117,067 LOC of TypeScript and Python, zero Rust PG drivers, 12 `Cargo.lock` files, and PGlite compromises.
- **SQL-only framework with no Rust runtime:** Deferred to Stage 2 (`Q1`). PG 19 still needs a Rust gateway for top-level `WAIT FOR LSN`, `LISTEN`, OAuth pooling, and protocol framing.
- **Keep `Model A` `wasm32-wasip2` for first-party crates:** Rejected because server-only PG 19 and Rust-only end browser parity and cross-language RPC. First-party WASM adds pure serialization overhead.
- **Drop non-Rust-friendly surfaces (Web, Mobile, Rex):** Rejected by author constraint because all UI surfaces stay in scope. Stage 2 (`Q2`) resolves their exact wire-contract boundaries.

## 6. Key Decisions and Staging for Next Steps

Stage 2 `/grill-with-ui` locked all nine architecture decisions (`q1`–`q9` -> Option A) in [0314-stage2-architecture-grill-decisions.md](0314-stage2-architecture-grill-decisions.md). Seven independent EGM Goldfish lenses then audited the locked baseline in [0316-stage2-egm-goldfish-synthesis.md](0316-stage2-egm-goldfish-synthesis.md). Those reviews found five Blocker clusters across auth, pooling, causal LSNs, Wave 1 ABIs, and `A8` Slint CI. They also delivered five TRIZ transforms. Next step: accept the Stage 2b blocker fixes and start Stage 3 Linear Initiative charting.
