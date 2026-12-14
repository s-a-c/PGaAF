---
type: plan
title: Stage 2 Grill Frontier and Stage 3 Linear Wayfinder Seed
description: Dependency-ordered Stage 2 grill-with-ui questions and Stage 3 Linear Initiative, project, and wayfinder:map blueprint for PGaAF v3.
tags: [research, plan, wayfinder, linear, grill]
timestamp: 2026-12-13
provenance: agent
status: draft
related: [docs/0301, docs/0302, docs/0304, docs/0307, docs/0308, docs/0311]
---

# Stage 2 Grill Frontier and Stage 3 Linear Wayfinder Seed

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Purpose and Handoff Boundary](#1-purpose-and-handoff-boundary)
- [2. Stage 2 Grill-With-UI Question Frontier](#2-stage-2-grill-with-ui-question-frontier)
  - [2.1. Dependency Graph of the Nine Decisions](#21-dependency-graph-of-the-nine-decisions)
  - [2.2. Full Nine-Question Frontier Table](#22-full-nine-question-frontier-table)
- [3. Stage 2 EGM Brainstorm Readiness Protocol](#3-stage-2-egm-brainstorm-readiness-protocol)
- [4. Stage 3 Linear Initiative and Wayfinder Map Blueprint](#4-stage-3-linear-initiative-and-wayfinder-map-blueprint)
  - [4.1. Linear Hierarchy Replacing v2 Split Trackers](#41-linear-hierarchy-replacing-v2-split-trackers)
  - [4.2. Initial Decision Tickets and Governance Rules](#42-initial-decision-tickets-and-governance-rules)

</details>

---

## 1. Purpose and Handoff Boundary

This document translates Stage 1's adversarial audit of `PGaAF-v2-archive` (`0302` through `0311`) into two executable next stages:

1. **Stage 2 (Interactive, 15–25 min):** Run `/grill-with-ui` over nine dependency-ordered architectural contradictions, then confirm the EGM Readiness Gate to dispatch `egm-synthesizer`.
2. **Stage 3 (Tracker charting, 10 min):** Create one new Linear Initiative holding all PGaAF v3 projects, the `wayfinder:map`, and every child decision ticket.

Stage 1 intentionally executes zero Linear writes and spawns zero EGM Goldfish reviewers until you review the anchored hypothesis in [0311-irreducible-axiom-core-and-concepts-brief.md](0311-irreducible-axiom-core-and-concepts-brief.md).

## 2. Stage 2 Grill-With-UI Question Frontier

### 2.1. Dependency Graph of the Nine Decisions

Questions `Q1` and `Q2` are independent root decisions that unlock the entire downstream design tree (`Q3` through `Q9`).

```mermaid
---
title: Dependency DAG for Stage 2 Grill-With-UI Decisions (Q1-Q9)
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
flowchart TD
    Q1["Q1: Execution Kernel Split (Rust vs PG 19 SQL vs WASI)"]
    Q2["Q2: Rust-Only vs Seven-Surface Wire Boundary"]
    Q3["Q3: 4 Core Primitives vs 7 Primitives"]
    Q4["Q4: 2-Plane Reactivity vs Plane-2 ElectricSQL"]
    Q5["Q5: Rust Pooler vs PgBouncer & DB Isolation"]
    Q6["Q6: Pragmatic Null-Impossible vs Strict 7-Monad"]
    Q7["Q7: Local PG 19 Template/SAVEPOINT Test Harness"]
    Q8["Q8: Forma Native PG 19 Compilation Target"]
    Q9["Q9: Proof-Slice Surface Rollout Wave"]
    Q1 --> Q3
    Q1 --> Q4
    Q1 --> Q5
    Q1 --> Q6
    Q1 --> Q7
    Q1 --> Q8
    Q2 --> Q4
    Q2 --> Q6
    Q2 --> Q9
    Q3 --> Q8
    Q3 --> Q9
    Q4 --> Q5
    Q4 --> Q9
    Q6 --> Q8
```

Diagram summary: Settling root decisions Q1 and Q2 unlocks seven downstream decisions. Those decisions cover primitives, reactivity, pooling, null safety, testing, compilation, and rollout order.

### 2.2. Full Nine-Question Frontier Table

Each row specifies the exact `/grill-with-ui` round, stakes level, options, and primary trade-off anchored to `ADR-055`, `ADR-057`, and `ADR-058`:

| ID | Round | Level | Question | Options (Recommended First) | Key Trade-off |
| --- | :---: | --- | --- | --- | --- |
| **Q1** | 1 | `careful` | **Execution Kernel Split:** Where does `Decide` logic run post-PGlite? | **A:** Native Rust `Gather-Decide-Commit` + PG 19 invariants. **B:** PG 19 SQL/PL/pgSQL-first. **C:** Keep `wasm32-wasip2` for `Model B` plugins only. | A keeps complex logic testable in Rust. B eliminates split-brain. C pays WIT cost for unproved plugins. |
| **Q2** | 1 | `careful` | **Rust-Only vs All UI Surfaces:** How are browser, mobile, and Rex hosts handled? | **A:** Rust-only for all PGaAF binaries + pure wire contracts (MCP, A2UI, Rex OSC/Lua, Web WASM/HTML). **B:** Allow thin non-Rust adapters. **C:** Drop Web/Mobile/Rex. | A keeps the Cargo workspace pure Rust while honoring all surfaces. Web needs either SSR HTML or `wasm-bindgen` JS glue. |
| **Q3** | 2 | `careful` | **Irreducible Primitives:** Four core primitives or seven (`ADR-057`)? | **A:** Four core (`Command`, `Query`, `Event`, `Policy`) with `Resource`, `Task`, `Schema` derived. **B:** Seven first-class primitives. | A prevents MCP-driven core bloat. B maps 1:1 to OpenAPI and MCP at higher ABI cost. |
| **Q4** | 2 | `careful` | **Reactivity Topology:** Drop Plane 2 (`ElectricSQL`) from core? | **A:** Two-plane core (`LISTEN/NOTIFY` + top-level `WAIT FOR LSN`). Plane 2 must pass Rejection Gate later. **B:** Keep three-plane `ElectricSQL`. | A stays 100% Rust + PG 19 and avoids the Elixir daemon and `A13` barrier. B adds rich client caching. |
| **Q5** | 3 | `check` | **Pooling and Isolation:** Rust pooler or `PgBouncer`? Per-app DB or shared? | **A:** Rust gateway pooler (`set_config(..., true)`) + PG 19 native `oauth` for direct CLI/TUI. Per-app DB in prod. **B:** External `PgBouncer`. **C:** Single-DB RLS. | A eliminates external C daemon while preserving `ADR-058` direct-vs-pooled security isolation. |
| **Q6** | 3 | `check` | **Null-Impossible Boundary:** Pragmatic PG 19 + Rust or strict 7-monad? | **A:** `NOT NULL` + `CREATE DOMAIN` (allowing nullable expand-migration staging) + Rust `Option`/`Result`. Isolate `{is_some, value}` to A2UI/Rex adapters. **B:** Universal zero-`NULL` + 7-monad SDK. | A fits PG 19 planner and Rust idioms cleanly. B fights composite types and `pgroll` expand steps. |
| **Q7** | 3 | `check` | **Local Fast Test Harness:** How to replace sub-5ms PGlite tests? | **A:** Local PG 19 + `CREATE DATABASE ... TEMPLATE` + `SAVEPOINT` rollback in `cargo test`. **B:** Ephemeral container per suite. **C:** Managed PG 19 binary. | A delivers sub-20ms isolation with 100% live PG 19 semantics (`FORCE RLS`, `WAIT FOR LSN`). |
| **Q8** | 4 | `check` | **Forma PG 19 Target:** Emit native PG 19 directly? | **A:** Target native PG 19 (`ON CONFLICT DO SELECT`, `base64url`, `error_on_null()`, `REPACK CONCURRENTLY`). Drop `pg18_wasm_compatible` and v1 dual-emit. **B:** Keep PG 18 subset. | A deletes an entire compatibility gate and 36% dead lowering code from v2. |
| **Q9** | 4 | `check` | **Proof-Slice Rollout:** Build sequentially or all seven surfaces at once? | **A:** Wave 1: CLI + MCP `2026-07-28`. Wave 2: TUI + Web. Wave 3: Slint + A2UI + Rex. Demote `Atelier` and `B3ZL` to consumers. **B:** Parallel seven-surface build. | A proves the axiom core on live PG 19 code before scaling surfaces, preventing v2's 0%-built spec sprawl. |

## 3. Stage 2 EGM Brainstorm Readiness Protocol

After `/grill-with-ui` locks `Q1` through `Q9` and exports its design record into `docs/03-research/`:

1. Update the anchored hypothesis in [0311-irreducible-axiom-core-and-concepts-brief.md](0311-irreducible-axiom-core-and-concepts-brief.md) with the locked decisions.
2. Present the single-select EGM Readiness Gate (`Review with Goldfishes` vs `Clarify additional constraints in chat`).
3. Once confirmed, dispatch `egm-synthesizer` across all seven Goldfish lenses (`egm-design`, `egm-codebase-details`, `egm-zoom-out`, `egm-comprehension`, `egm-implementation-readiness`, `egm-structural`, `egm-inventive-catalyst`) to stress-test the locked v3 baseline before Stage 3.

```mermaid
---
title: End-to-End Stage 1 to Stage 3 Execution Workflow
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
    [*] --> Stage1_Audit : Archive Audit + Unlazy Gates
    Stage1_Audit --> Stage2_Grill : 6/6 Gates Met
    Stage2_Grill --> Stage2_EGM : Q1-Q9 Locked in Browser UI
    Stage2_EGM --> Stage3_Linear : Goldfish Objections Resolved
    Stage3_Linear --> Build_M1 : Initiative + Projects + wayfinder:map Live
    Build_M1 --> [*]
```

Diagram summary: The workflow runs through gated Stage 1 audit, Stage 2 interactive grilling and Goldfish review, and Stage 3 Linear charting. Rust code starts only after Stage 3.

## 4. Stage 3 Linear Initiative and Wayfinder Map Blueprint

### 4.1. Linear Hierarchy Replacing v2 Split Trackers

v2 split planning between Linear (`ADR-053`) and GitHub Wayfinder maps (`ADR-054`). Under your locked direction, Stage 3 consolidates all project management and Wayfinder maps inside one new Linear Initiative:

```mermaid
---
title: Stage 3 Linear Initiative, Projects, and Wayfinder Map Hierarchy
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
    INIT["Linear Initiative: PGaAF v3 — Axiomatically Strict Rust + PG 19"]
    P1["Project 1: 01-Axiom-Core-and-Kernel"]
    P2["Project 2: 02-Forma-Compiler-and-Catalog"]
    P3["Project 3: 03-Surfaces-and-Reference-Apps"]
    MAP["wayfinder:map — PGaAF v3 Axiom Core & Frontiers"]
    T1["D-01: Ratify Axioms A1-A8 & Rejection Gate"]
    T2["D-02..D-08: Kernel, Surface, Reactivity, Auth, Test Decisions"]
    T3["E-01: Automated Axiom Falsification CI Suite"]
    T4["D-09: Forma Native PG 19 DDL Target"]
    T5["D-10: Surface Proof-Slice Rollout"]
    INIT --> P1
    INIT --> P2
    INIT --> P3
    P1 --> MAP
    MAP --> T1
    MAP --> T2
    MAP --> T3
    P2 --> T4
    P3 --> T5
```

Diagram summary: One Linear Initiative owns three ordered projects. Project 1 hosts the `wayfinder:map` issue and all blocking decision tickets before engineering starts.

### 4.2. Initial Decision Tickets and Governance Rules

1. **Create Linear labels (if absent):** `wayfinder:map`, `wayfinder:research`, `wayfinder:grilling`, `wayfinder:prototype`, `wayfinder:task`, `axiom-core`, `rejection-gate`, `pg19`, `rust-only`.
2. **Create `docs/agents/issue-tracker.md` in `PGaAF/main`:** Declare `linear` as the sole tracker profile for this repository (explicitly opting out of GitHub twin issues).
3. **Wire native Linear blocking edges:** `D-01` (Axiom Core) and `D-02` (`Q1`) block `D-04` through `D-09`. `D-03` (`Q2`) blocks `D-05`, `D-07`, and `D-10`. No engineering issue enters `In Progress` while any blocking decision ticket remains open.
4. **Enforce Rejection Gate traceability:** Any PR adding a capability outside `A1–A8` must reference a closed Linear `rejection-gate` issue documenting Gate 1–5 evidence.
