---
type: spec
title: Documentation Initiative Orchestrator Design Decisions
description: Exhaustive design record from the grill-with-ui interview locking the PGaAF v3 Documentation Portal, 20-diagram v3 remapping, Theme Token Matrix, audio narration, and Portal CI Lane.
tags: [documentation, architecture, astro, bun, github-pages, archify, graphify, accessibility, linear]
timestamp: 2026-12-28
provenance: mixed
status: stable
related: [docs/0501, docs/0502, docs/0507, docs/0508, docs/0526, docs/0531, docs/0532, docs/0537, docs/0547, docs/0549, docs/0559, docs/0561, docs/0562, docs/0564, docs/0598]
---

# Documentation Initiative Orchestrator Design Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Remap 20 Diagrams to Verified PGaAF v3 (q1)](#41-remap-20-diagrams-to-verified-pgaaf-v3-q1)
  - [4.2. Isolated portal/ Workspace and GitHub Pages Topology (q2)](#42-isolated-portal-workspace-and-github-pages-topology-q2)
  - [4.3. Five-Stage Orchestrator Lifecycle and Linear Single-Tracker Rule (q3)](#43-five-stage-orchestrator-lifecycle-and-linear-single-tracker-rule-q3)
  - [4.4. Single Unified Portal with Catppuccin and Archify Themes (q4)](#44-single-unified-portal-with-catppuccin-and-archify-themes-q4)
  - [4.5. Dual-Mode Graph Viewer for Archify, Graphify, and Understand-Anything (q5)](#45-dual-mode-graph-viewer-for-archify-graphify-and-understand-anything-q5)
  - [4.6. Single OKF Source of Truth with Four Sidebar Lenses (q6)](#46-single-okf-source-of-truth-with-four-sidebar-lenses-q6)
  - [4.7. Default Theme and WCAG Contrast Enforcement (q7)](#47-default-theme-and-wcag-contrast-enforcement-q7)
  - [4.8. Hybrid Archify-First Animation Engine (q8)](#48-hybrid-archify-first-animation-engine-q8)
  - [4.9. Pre-Rendered Narration Bundles and Web Audio Cues (q9)](#49-pre-rendered-narration-bundles-and-web-audio-cues-q9)
  - [4.10. Blocking Unlazy Verification Gates in Portal CI Lane (q12)](#410-blocking-unlazy-verification-gates-in-portal-ci-lane-q12)
- [5. Routine Choices](#5-routine-choices)
- [6. Canonical 20-Diagram v3 Remapping Table](#6-canonical-20-diagram-v3-remapping-table)
- [7. Verified Facts](#7-verified-facts)
- [8. Risks](#8-risks)
- [9. Deferred](#9-deferred)
- [10. Open Threads](#10-open-threads)

</details>

---

## 1. Summary

This specification records the twelve decisions locked during the `grill-with-ui` interview for the PGaAF v3 Documentation Initiative (`I-3`). It defines the target architecture for the isolated `portal/` Astro 7, Starlight, and Bun site deployed to `https://s-a-c.github.io/PGaAF/`. It remaps all 20 required diagrams from excised v2 terms onto verified PGaAF v3 reality. It also governs the executable prompt at [documentation-initiative-orchestrator-prompt.md](../agents/documentation-initiative-orchestrator-prompt.md). The session did not request a visual prototype.

```mermaid
---
title: PGaAF v3 Documentation Portal and A8 Boundary Architecture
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
flowchart LR
    subgraph SRC["Verified Source Artifacts (Read-Only Inputs)"]
        DOCS["docs/ (OKF Markdown)"]
        ARCH[".archify/ (Packs & Stories)"]
        GRAPH["graphify-out/ (graph.json)"]
        UA[".ua/ (knowledge-graph.json)"]
    end
    subgraph PORTAL["portal/ (Isolated Bun + Astro 7 + Starlight Workspace)"]
        THEME["Theme Token Matrix (4 Catppuccin + 8 Archify + HC AAA)"]
        PAGES["Docs, Role Guides, Explainers & Infographics"]
        DIAGS["20 Animated v3 Diagrams (Archify + Islands)"]
        VIEWERS["Dual-Mode Graph Viewers"]
        AUDIO["Narration Bundles (Opus/MP3 + VTT + Transcript)"]
    end
    subgraph CI["Separated CI Lanes"]
        A8["Axiom A8 Rust + PG 19 CI (Zero Bun/Node)"]
        PCI["Portal CI Lane (Build, Axe, STE100, Budgets)"]
    end
    GHP["GitHub Pages (s-a-c.github.io/PGaAF/)"]
    DOCS --> PAGES
    ARCH --> DIAGS
    ARCH --> VIEWERS
    GRAPH --> VIEWERS
    UA --> VIEWERS
    THEME --> PAGES
    THEME --> DIAGS
    THEME --> VIEWERS
    AUDIO --> PAGES
    PORTAL --> PCI --> GHP
    A8 -. "Fenced out" .- PORTAL
```

Diagram summary: Verified PGaAF v3 documentation and graph artifacts feed the isolated `portal/` workspace. The Portal CI Lane builds and deploys `portal/` to GitHub Pages outside the Axiom `A8` Rust CI boundary.

## 2. Terms

- **A8 Boundary:** The Axiom Core `A8` and Rejection Gate 3 rule. It keeps non-Rust toolchains such as Bun and Astro out of the core Rust workspace and headless CI image. _Avoid:_ `docs-in-core`.
- **Accessible Diagram Pair:** An animated interactive diagram delivered with a `prefers-reduced-motion` static fallback, keyboard-navigable steps, and a text or ARIA summary. _Avoid:_ `animation-only diagram`, `mouse-only SVG`.
- **Canonical v3 Architecture:** The verified server-only PostgreSQL 19.0 and 19-crate Rust 2024 PGaAF v3 platform in `PGaAF/main` delivered under completed Linear Initiative `I-2`. _Avoid:_ `v2 polyglot stack`, `PGlite architecture`.
- **Documentation Portal:** The Astro and Bun static site and interactive companion apps publishing PGaAF v3 docs, Archify, Graphify, Understand-Anything, explainers, and infographics to GitHub Pages. _Avoid:_ `core runtime`, `v2 wiki`.
- **Dual-Mode Graph Viewer:** A graph or architecture view published statically on GitHub Pages. It adds an optional local Bun command for live updates or large-graph queries. _Avoid:_ `Vite-only viewer`, `localhost-only docs`.
- **Narration Bundle:** A paired Opus/MP3 audio file, WebVTT caption file, and STE100 transcript generated from one source script and bounded by a repository size budget. _Avoid:_ `raw WAV audio`, `uncaptioned clip`.
- **Orchestrator Prompt:** The ASD-STE100 Strict-mode execution prompt governing discussion, design, Linear initiative creation, Wayfinder charting, Unlazy build waves, and final verification. _Avoid:_ `loose brief`, `one-shot prompt`.
- **Portal CI Lane:** A dedicated GitHub Actions workflow for Bun, Astro, accessibility, media-budget, and Pages checks. It stays isolated from the Axiom `A8` Rust CI lane. _Avoid:_ `A8 docs step`.
- **Theme Token Matrix:** A single CSS custom-property contract for all portal styles. It supports 4 Catppuccin flavors (`Latte`, `Frappe`, `Macchiato`, `Mocha`) and 8 Archify presets (`blueprint`, `classic`, `editorial`, `notebook`, `pastel`, `playbook`, `signal-flow`, `sketch`). It also adds high-contrast WCAG AA and AAA overrides. _Avoid:_ `per-page theme`, `hardcoded hex`.
- **Unified Portal:** A single Astro 7 + Starlight + Bun workspace under `portal/` serving docs, Archify, Graphify, Understand-Anything, explainers, and infographics under one theme and base path. _Avoid:_ `multi-site sprawl`, `disconnected viewers`.

## 3. Why

PGaAF v3 completed Linear Initiative `I-2` (`7/7` projects, `124/124` issues) with architecture specs, Archify packs, and Graphify output. It still lacks a unified documentation portal, an Understand-Anything graph, role-based navigation, narrated explainers, and GitHub Pages deployment. The user requested an ASD-STE100 orchestrator prompt to design, plan, and implement Linear Initiative `I-3`. The initiative covers comprehensive documentation, Bun-hosted apps, 20 animated diagrams, infographics, WCAG compliance, sound, and narration.

## 4. Locked Decisions

### 4.1. Remap 20 Diagrams to Verified PGaAF v3 (q1)

**Decision:** **Option A — Remap all 20 diagrams 1-to-1 onto verified PGaAF v3 reality.** Keep all 4 categories and 20 slots mapped to actual crates, SQL schemas, `Atelier`/`B3ZL`, 8 surfaces, two-plane reactivity, and Gate 5 seams.

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Remap all 20 diagrams 1-to-1 to PGaAF v3** | good | good | good | good |
| B: Remap 20 to v3 + separate v2-to-v3 evolution chapter | good | good | mixed | mixed |
| C: Keep pasted v2 diagram specs literally | poor | poor | poor | good |

- **Why A won:** Best on every axis. It costs nothing extra here. Every diagram matches `PGaAF/main`, `GLOSSARY.md`, `archify.config.json`, and `graphify-out/` with zero v2 vocabulary leakage.
- **Why B lost:** Extra authoring effort and risk of excised v2 terminology confusing new readers.
- **Why C lost:** Publishes inaccurate documentation describing excised technologies (`PGlite`, `Effect v4`, `ElectricSQL`, `pgroll`, `builder.*`, `work.*`).
- **Thread amendment (`q1`):** User added `ui-ux-pro-max` (`/Users/s-a-c/.gemini/config/skills/ui-ux-pro-max/SKILL.md`) to the Orchestrator Prompt required skills list.

### 4.2. Isolated portal/ Workspace and GitHub Pages Topology (q2)

**Decision:** **Option A — Isolated `portal/` Bun and Astro workspace inside `s-a-c/PGaAF`.** Fence it out of `A8` Rust CI. Read `docs/`, `.archify/`, and `graphify-out/` directly and deploy to `https://s-a-c.github.io/PGaAF/` via a dedicated Pages workflow.

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Isolated `portal/` inside `s-a-c/PGaAF`** | good | good | mixed | good |
| B: Dedicated sibling repo `s-a-c/pgaaf-docs` | mixed | good | good | mixed |
| C: Dual publish to `~/infra/docs-site` + separate Pages export | mixed | mixed | poor | poor |

- **Why A won (and weakest axis):** Code, Markdown `docs/`, diagrams, and portal changes stay atomic in single PRs. They also deploy directly to `s-a-c/PGaAF` GitHub Pages. Its weakest axis is risk. Co-located Bun and Astro code could leak into Rust CI without explicit path filters and `A8` checks. We can extract `portal/` into its own repository later if needed.
- **Why B lost:** Introduces cross-repo SHA pinning and breaks single-PR updates between code and docs.
- **Why C lost:** Maintains two divergent publishing pipelines and increases drift risk.

### 4.3. Five-Stage Orchestrator Lifecycle and Linear Single-Tracker Rule (q3)

**Decision:** **Option A — Full 5-stage end-to-end orchestrator.** Run Inventory, Grill and Domain Model, Linear Initiative `I-3` with Wayfinder Map, Unlazy Build Waves, and Verification with Pages Deploy. Keep Linear as sole issue tracker while tying PRs, workflows, and Pages to `s-a-c/PGaAF`.

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Full 5-stage orchestrator, Linear sole tracker** | good | good | mixed | mixed |
| B: 5-stage orchestrator with paired GitHub Issues | mixed | mixed | mixed | poor |
| C: Planning-only orchestrator (Stages 1–3 only) | mixed | mixed | good | good |

- **Why A won (and weakest axes):** It delivers the full discuss-design-plan-implement contract and keeps `docs/agents/issue-tracker.md` single-tracker discipline. Its weakest axes are risk and cost. A 5-stage prompt spans multiple sessions and can drift without Wayfinder checkpoints and Unlazy `GATES.md` wave boundaries. You can stop after Stage 3 if needed.
- **Why B lost:** Overrides repository tracker policy and creates ongoing dual-sync maintenance cost between Linear and GitHub Issues.
- **Why C lost:** Leaves execution unspecified, contrary to the user's request to cover implementation.

### 4.4. Single Unified Portal with Catppuccin and Archify Themes (q4)

**Decision:** **Option A (amended by user text) — Single Unified Portal (`portal/`) with all official Catppuccin themes and all Archify presets.** Run one Astro 7, Starlight, and Bun app with routes `/docs/`, `/architecture/`, `/diagrams/`, `/explainers/`, `/infographics/`, `/archify/`, `/graphify/`, and `/understand/`. Share one theme engine, navigation, search, and persistent audio bar across every route. Include 4 Catppuccin flavors (`Latte`, `Frappe`, `Macchiato`, `Mocha`) and 8 Archify presets (`blueprint`, `classic`, `editorial`, `notebook`, `pastel`, `playbook`, `signal-flow`, `sketch` in light and dark).

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Single Unified Portal (`portal/`)** | good | good | good | good |
| B: Bun workspace monorepo (`portal/apps/*`) | mixed | good | mixed | poor |
| C: Starlight `/docs/` + raw HTML iframe drops | poor | mixed | mixed | good |

- **Why A won:** Best on every axis. It costs nothing extra here. One theme token set, one contrast toggle, one narration player, one `bun run build`, and one `astro check` serve every route.
- **Why B lost:** Multi-app stitching and cross-package version drift add cost without separate team ownership.
- **Why C lost:** Iframe wrappers break consistent theming, keyboard focus traversal, and persistent narration state.

### 4.5. Dual-Mode Graph Viewer for Archify, Graphify, and Understand-Anything (q5)

**Decision:** **Option A — Dual-Mode Graph Viewer.** Publish static, token-free exports inside `portal/` on GitHub Pages. Embed Archify outputs, a compressed and split Graphify explorer, and a static Understand-Anything viewer. Keep `bun run serve` and `bun run refresh-graphs` local commands in `portal/`.

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dual-Mode Graph Viewer (static Pages + local Bun)** | good | good | mixed | mixed |
| B: Static-only GitHub Pages export | good | good | good | good |
| C: Defer Understand-Anything to local Vite launcher | mixed | mixed | good | good |

- **Why A won (and weakest axes):** Matches both prompt goals ("supported `bun`-hosted apps" and "available via GitHub Pages"). It removes Understand-Anything's `?token=` Vite gate and splits the 7.2 MB `graph.json` for fast loads. Its weakest axes are risk and cost. Maintaining a static Understand-Anything viewer and keeping three graph artifacts fresh adds CI time and size-budget checks.
- **Why B lost:** Drops the local Bun companion workflow requested by the user.
- **Why C lost:** Leaves Understand-Anything unavailable on GitHub Pages.

### 4.6. Single OKF Source of Truth with Four Sidebar Lenses (q6)

**Decision:** **Option A — Keep `docs/` as the single OKF-compliant source of truth.** Ingest `docs/` into `portal/` by symlink or content loader. Expose four curated sidebar lenses: Layered Architecture, Admin Guides, Developer Guides, and User Guides. Expand `docs/06-guides/` with missing role tracks.

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Single `docs/` source + 4 curated sidebar lenses** | good | good | good | good |
| B: Standalone MDX pages inside `portal/src/content/docs/` | good | poor | poor | poor |
| C: Raw `docs/` numeric folder mirror in sidebar | mixed | good | good | good |

- **Why A won:** Best on every axis. It costs nothing extra here. It eliminates drift between `docs/` and `portal/`, preserves `s-a-c-doc-format-parity` frontmatter checks, and gives Admins, Developers, and Users direct navigation.
- **Why B lost:** Forks documentation into two drifting trees.
- **Why C lost:** Hides role guides behind numeric prefix directories.

### 4.7. Default Theme and WCAG Contrast Enforcement (q7)

**Decision:** **Option A — Default to `Catppuccin Mocha` (or `Latte` for `prefers-color-scheme: light`).** Tune text and edge tokens so every Catppuccin and Archify theme meets WCAG AA (`>= 4.5:1` text, `>= 3:1` graphics). Add an explicit High-Contrast toggle (`HC Dark` and `HC Light`, `>= 7:1` AAA) stored in `localStorage`.

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Mocha/Latte default + AA on all themes + HC AAA toggle** | good | good | good | good |
| B: Raw upstream palettes + AA/AAA only in HC modes | mixed | mixed | mixed | good |
| C: Default directly to HC Dark/Light | mixed | good | good | good |

- **Why A won:** Best on every axis. It costs nothing extra here. First-time readers get the Catppuccin aesthetic, CI axe audits pass on every theme, and AAA contrast is one click away.
- **Why B lost:** Fails automated WCAG AA checks on default themes.
- **Why C lost:** Sacrifices the signature Catppuccin/Archify visual identity on initial load.

### 4.8. Hybrid Archify-First Animation Engine (q8)

**Decision:** **Option A — Hybrid Archify-first stack.** Use Archify native diagrams plus `story svg` and `story stage` for topology, sequence, ERD, and lifecycle walkthroughs. Use lightweight Astro Islands (inline SVG, CSS, Web Animations API, and `motion`) for interactive explainers, matrices, and infographics with zero WebGL bloat.

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Archify `story svg`/`stage` + lightweight Astro Islands** | good | good | good | good |
| B: Custom React/D3/GSAP islands for all 20 diagrams | good | mixed | mixed | poor |
| C: Mermaid static diagrams + CSS transitions only | mixed | good | good | good |

- **Why A won:** Best on every axis and reuses existing `archify.config.json` and `.archify/` investments. `story svg` generates theme-synced animated SVGs with built-in `.still.svg` reduced-motion fallbacks.
- **Why B lost:** Duplicates Archify's choreography engine and increases bundle size and maintenance cost.
- **Why C lost:** Falls short of the interactive explainer and animation requirements.

### 4.9. Pre-Rendered Narration Bundles and Web Audio Cues (q9)

**Decision:** **Option A — Pre-rendered compact Opus/MP3 narration clips.** Generate clips once from locked STE100 scripts using a repeatable script. Pair each clip with WebVTT captions, an expandable transcript, and a persistent muted-by-default audio bar. Synthesize optional UI cues with the Web Audio API.

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pre-rendered Opus/MP3 + VTT + Web Audio cues** | good | good | mixed | mixed |
| B: Client-side Web Speech API only | mixed | mixed | good | good |
| C: External Release/CDN audio + Web Speech fallback | good | good | good | mixed |

- **Why A won (and weakest axes):** Gives consistent narration across browsers with WebVTT captions and zero broken external links. Synthesized Web Audio API cues require zero audio files. Its weakest axes are risk and cost. Committed audio increases repository and Pages size, so enforce bitrate caps and the `<= 25 MB` total budget gate.
- **Why B lost:** Browser TTS voices vary widely and lack deterministic caption synchronization.
- **Why C lost:** Adds external release-asset getting complexity before total audio size justifies it. Reopen Option C if audio exceeds `25 MB`.

### 4.10. Blocking Unlazy Verification Gates in Portal CI Lane (q12)

**Decision:** **Multi-select `A + B + C + D` — Require all four automated gate groups in the Portal CI Lane** before Initiative `I-3` closes:

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `astro check` + `astro build` + `/PGaAF/` link validator** | good | good | good | good |
| **B: Axe/Playwright WCAG (AA all themes, AAA HC) + keyboard + reduced-motion** | good | good | good | mixed |
| **C: `ste-lint.py` (0 hard violations) + `s-a-c-doc-format-parity` frontmatter** | good | good | good | good |
| **D: Narration/media size budgets (`<= 25 MB` audio) + `A8` Rust CI isolation check** | good | good | good | good |

- **Why all four won (and weakest axis):** Together they check build correctness, theme accessibility, reduced-motion safety, and `A8` isolation. They also check STE100 quality, OKF parity, audio parity, and size budgets. The only cost trade-off is Playwright and axe CI runtime on `B`. Mitigate that by checking representative pages in parallel.

## 5. Routine Choices

- **Orchestrator Prompt file path (`q10` -> Option A):** Store the executable ASD-STE100 Strict-mode prompt at [documentation-initiative-orchestrator-prompt.md](../agents/documentation-initiative-orchestrator-prompt.md) inside the `docs/agents/` working directory (exempt from prefix grammar per `AGENTS.md`).
- **Linear Initiative `I-3` project decomposition (`q11` -> Option A):** Split `I-3` into 5 projects mirroring `I-2` granularity: `01-Portal-Foundation-and-Themes`, `02-Layered-Docs-and-Role-Guides`, `03-20-Animated-Diagrams-and-Explainers`, `04-Archify-Graphify-and-UA-Apps`, and `05-Audio-Narration-A11y-and-Pages`.

## 6. Canonical 20-Diagram v3 Remapping Table

Every diagram slot maps 1-to-1 to verified `PGaAF/main` components (`crates/*`, `sql/kernel/*`, `sql/seams/*`, `forma/*`).

| # | Category | Verified PGaAF v3 Diagram Subject | Primary Repo Anchors |
| --- | --- | --- | --- |
| 1 | Architecture | **C4 Context Diagram** — PGaAF v3 transactional platform, Operators, AI Agents (MCP/CLI/A2UI), CI/Webhooks, and PG 19 kernel boundary | `docs/0502`, `crates/bin/*` |
| 2 | Architecture | **Concentric Layer / Onion Architecture** — `core-axioms` -> `runtime.*` kernel -> `Forma`/`Strata`/`decisions/*` -> `foundation` -> 8 Leaf Surfaces -> `sql/seams/*` | `archify.config.json`, `sql/kernel/`, `sql/seams/` |
| 3 | Architecture | **C4 Container Diagram (Single-Toolchain Spine)** — PG 19.0 primary/standby, `pgaaf-bin-gateway` (Axum/HTTP/MCP/Web/SSE/Outbox), `pgaaf-bin-cli` (CLI/TUI/Rex), `pgaaf-bin-dba-ops` (mTLS), `pgaaf-desktop` | `Cargo.toml`, `crates/bin/*`, `infra/pg19-harness/` |
| 4 | Architecture | **Deployment & Network Topology** — `sslmode=verify-full` mTLS (`pgaaf_direct_operator`), `BoundedManager` pooled gateway, `LISTEN` coordinator, streaming standbys with `WAIT FOR LSN`, distroless OCI images | `docs/0549`, `docs/0562`, `infra/` |
| 5 | Architecture | **Eight-Surface Projection Fan-Out** — `pg_catalog` + `runtime.contract_metadata` -> `runtime.discover_surface()` (`3.3`, `TypeCatalog` `$defs`) -> `CLI`, `HTTP`, `MCP`, `Web`, `TUI`, `Desktop-Slint`, `A2UI`, `Rex` | `docs/0507`, `docs/0511`, `docs/0513`, `docs/0519` |
| 6 | Data & Types | **ERD — Atelier Metamodel (`atelier.*`)** — `model_project`, `model_project_latest_revision`, `model_project_fact`, `model_revision`, `release_window`, and 4 read-only `revision_*_proj` tables | `sql/kernel/04_atelier_app.sql`, `forma/atelier/` |
| 7 | Data & Types | **ERD — B3ZL Work & Graph Ledger (`b3zl.*`)** — `bead`, `bead_ownership`, `bead_fact`, `lattice_link`, `warp_link`, `warp_window` (`WITHOUT OVERLAPS`, `FOREIGN KEY ... PERIOD`) | `sql/kernel/05_b3zl_app.sql`, `forma/b3zl/` |
| 8 | Data & Types | **DAG & Temporal Topology (`b3zl.lattice_link` & `warp_link`)** — Acyclic DAG guard with advisory-locked recursive cycle check, dual `PERIOD` containment, `pg_trgm` + optional `pgvector` search | `docs/0547`, `sql/kernel/05_b3zl_app.sql` |
| 9 | Data & Types | **Null-Impossible Type & Wire Mapping** — `FormaTypeRef` (`Builtin | Domain | Enum`), `runtime.strict_command_receipt_v1` contract-seam composite, `Optional Extension Tables`, Rust `Option<T>`/`Result<T, E>`, `TypeCatalog` JSON Schema `$defs` | `docs/0526`, `crates/forma/`, `crates/foundation/` |
| 10 | Data & Types | **Compiler Pipeline (`FormaIR` to Artifacts)** — TOML models -> `FormaIR` -> 3VL SQL AST linter -> `FormaPackage` (`01_types.sql`..`05`) + Rust ADTs -> `plpgsql_check` -> `discover_surface()` `3.3` + OpenAPI 3.1 + MCP manifests | `docs/0508`, `crates/forma/`, `forma/dist/` |
| 11 | Reactivity | **Sequence — Gather-Decide-Commit & Read-Your-Writes** — OAuth 2.1 Bearer -> `Gather` (`DecisionSlice`) -> pure `Decide` -> `Commit` (`set_config`, `ledger_seq`, `runtime.command_idempotency`) -> `(timeline_id, lsn)` -> standby `WAIT FOR LSN ... NO_THROW` | `docs/0504`, `docs/0511`, `crates/strata/` |
| 12 | Reactivity | **Event-Driven Two-Plane Reactivity (+ Deferred Plane 2)** — Plane 1 (`pg_notify` -> `CoalescedEventStream` 50ms -> SSE/MCP/Rex OSC `7501`/`7577` + `SseBackfillCursor`) and Plane 3 (`runtime.outbox` -> `FOR UPDATE SKIP LOCKED` -> `pgaaf_outbox_worker`). Plane 2 sync stays Gate 2 deferred. | `docs/0532`, `docs/0541`, `docs/0559` |
| 13 | Reactivity | **State Machine — Bead Lifecycle, Fact Ledger & Optimistic Conflict** — `b3zl.bead` transitions, `ledger_seq` `PreconditionProof`, `P0009` `ConflictContext` UX, `P0007` immutable `ENABLE ALWAYS` triggers, `P0010` idempotency mismatch | `sql/kernel/02_runtime_schema.sql`, `docs/0532` |
| 14 | Reactivity | **Four-Phase Sidecar & Two-Transaction Upgrade Swimlane** — Tx 1 enum-only `01_types.sql` -> Tx 2 DDL/facets + `schema_type_epoch` bump. `migration_staging` 1:1 `NOT NULL` sidecar Expand -> Backfill -> Cutover -> Contract + `REPACK (CONCURRENTLY)`. | `docs/0508`, `docs/0526`, `docs/0529`, `docs/0531` |
| 15 | Reactivity | **Sequence — Policy Epoch Revocation, MCP Task Streaming & Offboarding** — `runtime.principal_bindings` bump -> `pgaaf_policy_epoch` `LISTEN` -> `match_eviction_epoch()` SSE/MCP eviction (`P0004`), staged `Atelier` `McpTask` streaming, `P0016` tenant offboarding crypto-shredding | `docs/0531`, `docs/0534`, `docs/0564` |
| 16 | Security & Ops | **Security & Trust Boundary (Dual-Path Session Trust)** — 5 least-privilege PG roles (`pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_outbox_worker`, `pgaaf_migration_owner`, `pgaaf_direct_operator`), OAuth 2.1 JWKS, `is_trusted_pooled_session()`, mTLS `SYSTEM_USER`, `FORCE RLS`, `KekRing` | `sql/kernel/01_roles_and_extensions.sql`, `docs/0502`, `docs/0532` |
| 17 | Security & Ops | **Core `A8` vs. Gate 5 Optional Seams Boundary** — Core PG 19 (`btree_gist`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`, `plpgsql_check`) vs. permissive `sql/seams/` (`pgcrypto`, `ltree`, `pgaudit`, `pgvector`, `pg_partman`) vs. isolated `GPL-2.0+` `PostGIS` | `docs/0537`, `docs/0559`, `sql/seams/` |
| 18 | Security & Ops | **UI Architecture & Component Trees** — Ratatui TUI (`Schema Switcher`, discovery-driven views), `axum` + `maud` hypermedia Web UI (`<= 2 KB` SSE swapper), `A2UI v1.0` router, `RexLivePane` (OSC `7501`/`7577`), `Desktop-Slint` Skia | `docs/0513`, `docs/0519`, `docs/0523`, `docs/0532` |
| 19 | Security & Ops | **CI/CD & Local Dev-Loop Flowchart** — `forma new` / `pgaaf init` -> `dba-ops dev-bootstrap` -> `scripts/local-ci.sh` 7 lanes (`static`, `archify`, `gui-slint`, `pg19`, `seams`, `chaos`, `pitr`) -> `release.yml` (CycloneDX SBOM, `cosign`, SLSA v1) + Portal CI Lane | `docs/0561`, `docs/0562`, `scripts/local-ci.sh` |
| 20 | Security & Ops | **Architecture Decision & Rejection Gate Flowchart** — 5-Gate Mechanical Rejection Gate (Derivation, Falsifiable Necessity, Binary Minimality, Executable Falsifier, Containment), Core vs. Gate 5 Seam choice, Surface selection (`CLI`/`HTTP`/`MCP`/`Web`/`TUI`/`Slint`/`A2UI`/`Rex`) | `docs/0502`, `docs/0559` |

## 7. Verified Facts

- `PGaAF/main` has Linear Initiative `I-2` `Completed` (`7/7` projects `P-S-11`–`P-S-17`, `124/124` issues) on team `S-a-c`.
- Local toolchain verified: `bun 1.5.0`, `node v26.13.0`, and reference Astro stack at `~/infra/docs-site` (Astro 7 + Starlight 0.43 + `@catppuccin/starlight`).
- Existing graph artifacts: `archify.config.json` and `.archify/` packs exist. `graphify-out/graph.json` (`7.2 MB`) and `graphify-out/graph.html` (`703 KB`) exist. No `.understand-anything/` or `.ua/` directory exists yet.
- Verified Archify presets from `~/.gemini/config/skills/archify/assets/template.html`: `blueprint`, `classic`, `editorial`, `notebook`, `pastel`, `playbook`, `signal-flow`, `sketch` (with `light`/`dark`).
- GitHub Pages on `s-a-c/PGaAF` currently returns `404` (not enabled).
- `ui-ux-pro-max` skill verified at `/Users/s-a-c/.gemini/config/skills/ui-ux-pro-max/SKILL.md`.
- Verified `docs/06-guides/` already contains `0602`, `0604`, `0607`, and `0608`.

## 8. Risks

- **Bun/Astro bleed into `A8` Rust CI (`q2`):** Co-locating `portal/` inside `s-a-c/PGaAF` risks accidental coupling. Mitigation: explicit workflow path filters, Cargo workspace exclusion, and a blocking `A8` isolation check in `GATES.md`.
- **Audio asset growth in Git (`q9`):** Pre-rendered Opus/MP3 narration clips grow repository history. Mitigation: strict bitrate caps, `<= 25 MB` total budget gate, and fallback option to move assets to GitHub Releases.
- **Large `graph.json` browser load (`q5`):** Loading `7.2 MB` raw JSON degrades first-load latency. Mitigation: build-time compression/chunking and lazy loading inside the `/graphify/` route.
- **Multi-session orchestrator drift (`q3`):** A 5-stage prompt spans multiple agent sessions. Mitigation: mandatory Wayfinder decision checkpoints and Unlazy `GATES.md` wave boundaries.

## 9. Deferred

- **External CDN / GitHub Release hosting for Narration Bundles:** Reopen only if total compressed narration audio exceeds the `25 MB` budget gate.
- **v2-to-v3 Historical Evolution Chapter (`q1` Option B):** Reopen if onboarding feedback shows readers ask why the team excised `PGlite`, `Effect v4`, `ElectricSQL`, and `pgroll`.
- **GitHub Issues 1:1 twin tracking (`q3` Option B):** Reopen only if `docs/agents/issue-tracker.md` changes from `linear` single-tracker mode.

## 10. Open Threads

None. All twelve interview decisions resolved cleanly and feed [documentation-initiative-orchestrator-prompt.md](../agents/documentation-initiative-orchestrator-prompt.md).
