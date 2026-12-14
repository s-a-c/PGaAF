---
type: report
title: Stage 3 Linear Initiative and Wayfinder Map Report
description: Live Linear Initiative I-2, three Projects, six Milestones, canonical wayfinder:map S-998, and nine verified blocking decision tickets for PGaAF v3.
tags: [research, linear, wayfinder, plan, report]
timestamp: 2026-12-13
provenance: agent
status: draft
related: [docs/0301, docs/0311, docs/0313, docs/0314, docs/0316, docs/0398]
---

# Stage 3 Linear Initiative and Wayfinder Map Report

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Linear Initiative, Projects, and Milestones](#1-linear-initiative-projects-and-milestones)
- [2. Canonical Wayfinder Map and Nine Decision Tickets](#2-canonical-wayfinder-map-and-nine-decision-tickets)
- [3. Verified Blocking DAG and Execution Flow](#3-verified-blocking-dag-and-execution-flow)
- [4. Repository Tracker Configuration and Closeout State](#4-repository-tracker-configuration-and-closeout-state)

</details>

---

## 1. Linear Initiative, Projects, and Milestones

Stage 3 consolidated all PGaAF v3 project management and Wayfinder maps into one new workspace Initiative on Linear team `S-a-c` (key `S`).

| Object | Linear ID | Name | Status |
| --- | --- | --- | --- |
| **Initiative** | `I-2` | [PGaAF v3 — Axiomatically Strict Rust + PostgreSQL 19](https://linear.app/s-a-c/initiative/pgaaf-v3-axiomatically-strict-rust-postgresql-19-269e1b2f0a8f) | Active |
| **Project 1** | `P-S-11` | [PGaAF-v3 / 01-Axiom-Core-and-Kernel](https://linear.app/s-a-c/project/pgaaf-v3-01-axiom-core-and-kernel-e64a5d0ce083) | In Progress |
| **Project 2** | `P-S-12` | [PGaAF-v3 / 02-Forma-Compiler-and-Catalog](https://linear.app/s-a-c/project/pgaaf-v3-02-forma-compiler-and-catalog-f552cd71fd06) | Planned |
| **Project 3** | `P-S-13` | [PGaAF-v3 / 03-Surfaces-and-Reference-Apps](https://linear.app/s-a-c/project/pgaaf-v3-03-surfaces-and-reference-apps-15813c33c80d) | Planned |

Six milestones divide the three projects:

- `P-S-11`: `M0 — Axioms & Wave 1 Contracts Locked`, `M1 — PG 19 + Rust Kernel Passing A1-A8`.
- `P-S-12`: `M2 — Forma Native PG 19 DDL & discover_surface()`.
- `P-S-13`: `M3 — Wave 1: CLI + HTTP + Core MCP`, `M4 — Wave 2: Ratatui TUI + Web Hypermedia`, `M5 — Wave 3: Slint + A2UI + Rex`.

```mermaid
---
title: Live Linear Initiative I-2 Hierarchy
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
    I2["I-2: PGaAF v3 — Axiomatically Strict Rust + PG 19"]
    P1["P-S-11: 01-Axiom-Core-and-Kernel (In Progress)"]
    P2["P-S-12: 02-Forma-Compiler-and-Catalog (Planned)"]
    P3["P-S-13: 03-Surfaces-and-Reference-Apps (Planned)"]
    M0["M0: Axioms & Wave 1 Contracts"]
    M1["M1: PG 19 + Rust Kernel Passing A1-A8"]
    M2["M2: Forma Native PG 19 DDL"]
    M3["M3: Wave 1 CLI + HTTP + Core MCP"]
    M4["M4: Wave 2 Ratatui + Web"]
    M5["M5: Wave 3 Slint + A2UI + Rex"]
    I2 --> P1
    I2 --> P2
    I2 --> P3
    P1 --> M0
    P1 --> M1
    P2 --> M2
    P3 --> M3
    P3 --> M4
    P3 --> M5
```

Diagram summary: Linear Initiative `I-2` anchors three projects and six ordered milestones from `M0` through `M5`.

## 2. Canonical Wayfinder Map and Nine Decision Tickets

Canonical map: [Wayfinder Map: PGaAF v3 Axiom Core, Wave 1 Contracts, and Surface Frontiers](https://linear.app/s-a-c/issue/S-998/wayfinder-map-pgaaf-v3-axiom-core-wave-1-contracts-and-surface) (`S-998`, label `wayfinder:map`).

All nine child decision tickets carry `parentId: S-998` and their single `wayfinder:<type>` label:

| ID | Decision Ticket | Label | Project / Milestone | Blocked By | State |
| --- | --- | --- | --- | --- | --- |
| `S-999` | [Ratify Axiom Core (A1-A8), Rejection Gate, and Cargo Workspace DAG](https://linear.app/s-a-c/issue/S-999/ratify-axiom-core-a1-a8-rejection-gate-and-cargo-workspace-dag) | `wayfinder:grilling` | `P-S-11` / `M0` | None | **Frontier (Ready)** |
| `S-1000` | [Specify Gather-Decide-Commit ABI, Outbox RLS, and Optimistic Concurrency](https://linear.app/s-a-c/issue/S-1000/specify-gather-decide-commit-abi-outbox-rls-and-optimistic-concurrency) | `wayfinder:grilling` | `P-S-11` / `M0` | `S-999` | Blocked |
| `S-1001` | [Specify runtime.contract_metadata, discover_surface(), and Pruned error_catalog DDL](https://linear.app/s-a-c/issue/S-1001/specify-runtimecontract-metadata-discover-surface-and-pruned-error) | `wayfinder:grilling` | `P-S-11` / `M0` | `S-999` | Blocked |
| `S-1002` | [Design Gateway Connection Semaphore, Sharded LISTEN Coordinator, and (TLI, LSN) Causal Routing](https://linear.app/s-a-c/issue/S-1002/design-gateway-connection-semaphore-sharded-listen-coordinator-and-tli) | `wayfinder:research` | `P-S-11` / `M0` | `S-999` | Blocked |
| `S-1003` | [Provision Two-Tier Live PG 19 Test Harness and Axiom Falsification CI](https://linear.app/s-a-c/issue/S-1003/provision-two-tier-live-pg-19-test-harness-and-axiom-falsification-ci) | `wayfinder:task` | `P-S-11` / `M1` | `S-999`, `S-1000`, `S-1001`, `S-1002` | Blocked |
| `S-1004` | [Specify Forma Input IR, Native PG 19 DDL Target, and NOT NULL Sidecar Migrations](https://linear.app/s-a-c/issue/S-1004/specify-forma-input-ir-native-pg-19-ddl-target-and-not-null-sidecar) | `wayfinder:grilling` | `P-S-12` / `M2` | `S-999`, `S-1000`, `S-1001` | Blocked |
| `S-1005` | [Specify Wave 1 Surface Contracts: CLI, HTTP/OpenAPI, and Core MCP 2026-07-28](https://linear.app/s-a-c/issue/S-1005/specify-wave-1-surface-contracts-cli-httpopenapi-and-core-mcp-2026-07) | `wayfinder:grilling` | `P-S-13` / `M3` | `S-1001`, `S-1002` | Blocked |
| `S-1006` | [Validate Wave 2 Server-Driven Hypermedia Web UI and Ratatui TUI](https://linear.app/s-a-c/issue/S-1006/validate-wave-2-server-driven-hypermedia-web-ui-and-ratatui-tui) | `wayfinder:prototype` | `P-S-13` / `M4` | `S-1005` | Blocked |
| `S-1007` | [Define Wave 3 Foreign-Host Wire Contracts for Slint Desktop, A2UI v1.0, and Rex](https://linear.app/s-a-c/issue/S-1007/define-wave-3-foreign-host-wire-contracts-for-slint-desktop-a2ui-v10) | `wayfinder:research` | `P-S-13` / `M5` | `S-1005` | Blocked |

## 3. Verified Blocking DAG and Execution Flow

Read-back verification on `S-999`, `S-1003`, and `S-1005` verified every native Linear `blocks` and `blockedBy` edge.

```mermaid
---
title: Verified Native Linear Blocking DAG (S-999 to S-1007)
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
    S999["S-999 (Frontier): Ratify Axioms A1-A8, Rejection Gate & Crate DAG"]
    S1000["S-1000: Gather-Decide-Commit ABI & Outbox RLS"]
    S1001["S-1001: contract_metadata, discover_surface() & error_catalog DDL"]
    S1002["S-1002: Gateway Semaphore, LISTEN Coordinator & (TLI, LSN) Routing"]
    S1003["S-1003: Two-Tier Live PG 19 Harness & Falsification CI"]
    S1004["S-1004: Forma Input IR, Native PG 19 DDL & Sidecar Migrations"]
    S1005["S-1005: Wave 1 CLI, HTTP/OpenAPI & Core MCP Contracts"]
    S1006["S-1006: Wave 2 Hypermedia Web UI & Ratatui TUI Prototype"]
    S1007["S-1007: Wave 3 Slint, A2UI v1.0 & Rex Wire Contracts"]
    S999 --> S1000
    S999 --> S1001
    S999 --> S1002
    S999 --> S1003
    S999 --> S1004
    S1000 --> S1003
    S1000 --> S1004
    S1001 --> S1003
    S1001 --> S1004
    S1001 --> S1005
    S1002 --> S1003
    S1002 --> S1005
    S1005 --> S1006
    S1005 --> S1007
```

Diagram summary: Closing root frontier ticket `S-999` unblocks `S-1000`, `S-1001`, and `S-1002`, which in turn unlock the live PG 19 CI harness, Forma DDL, and Wave 1 surface contracts.

```mermaid
---
title: Complete Stage 1 to Wave 1 Execution Pipeline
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
    [*] --> Stage1_Done : Archive Audit (0302-0313)
    Stage1_Done --> Stage2a_Done : Grill-With-UI q1-q9 (0314)
    Stage2a_Done --> Stage2b_Done : 7-Lens Goldfish Review (0316)
    Stage2b_Done --> Stage3_Done : Linear I-2 + S-998 Map (0317)
    Stage3_Done --> Frontier_S999 : Claim S-999 Next
    Frontier_S999 --> Wave1_Build : M0-M1 Green
```

Diagram summary: Stages 1, 2a, 2b, and 3 are complete, leaving `S-999` as the single active Wayfinder frontier ticket before Wave 1 engineering starts.

## 4. Repository Tracker Configuration and Closeout State

- Declared `linear` as the sole tracker profile in [issue-tracker.md](../agents/issue-tracker.md), opting out of GitHub twin issues.
- All research documents (`docs/01-contents.md`, `docs/98-index.md`, `docs/03-research/0301-contents.md` through `0398-index.md`, and `docs/agents/issue-tracker.md`) remain uncommitted in `main/` awaiting explicit git authorization.
- Keep `.unlazy/` untracked and outside git commits.
