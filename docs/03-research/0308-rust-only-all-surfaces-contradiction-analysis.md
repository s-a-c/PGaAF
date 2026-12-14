---
type: research
title: Rust-Only and All-UI-Surfaces Contradiction Analysis
description: Adversarial audit of polyglot excision, Model A WASM removal, Rust-only trade-offs across all seven UI surfaces, and single Cargo workspace consolidation.
tags: [research, rust, ui, wasm, architecture]
timestamp: 2026-12-13
provenance: agent
status: draft
related: [docs/0301, docs/0302, docs/0304, docs/0307, docs/0311, docs/0313]
---

# Rust-Only and All-UI-Surfaces Contradiction Analysis

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Polyglot Excision Inventory](#1-polyglot-excision-inventory)
- [2. Verdict on the wasm32-wasip2 Dual-Kernel](#2-verdict-on-the-wasm32-wasip2-dual-kernel)
- [3. Surface-by-Surface Audit Across All Seven Surfaces](#3-surface-by-surface-audit-across-all-seven-surfaces)
- [4. The Meta-Contradiction Between Minimal Axioms and Seven Surfaces](#4-the-meta-contradiction-between-minimal-axioms-and-seven-surfaces)
- [5. Excising the 7-Monad SDK and Ten-Repo Layout](#5-excising-the-7-monad-sdk-and-ten-repo-layout)

</details>

---

## 1. Polyglot Excision Inventory

PGaAF v2 is a three-language stack where TypeScript/Bun owns database hosts, reactivity, and surface adapters, while Python owns conformance and build scripts. Enforcing Rust-only deletes roughly 70% of the archive codebase:

| Stack to Delete | Exact Archive Paths (`PGaAF-v2-archive/dev/`) | Role in v2 |
| --- | --- | --- |
| **Python 3.12** | `repos/pgaaf-{forma,strata,foundation,reference}/pgaaf_*`, `conformance-adapter/adapter*.py`, `rust/build.py`, `repos/pgaaf-pgaak/{conformance/*.py,scripts/dev/*.py}` | Frozen v1 oracles (`ADR-056`), stdio conformance runner, and build scripts. |
| **Bun / Effect-TS Hosts** | `repos/pgaaf-{forma,strata,foundation,reference}/host/`, `repos/pgaaf-libraries/packages/`, `repos/pgaaf-sample-hub/` | All real DB coordination, outbox workers, LSN routing, `NOTIFY` dispatchers, and MCP/CLI/A2UI/Rex adapters. |
| **`jco` + PGlite WASM** | `repos/pgaaf-reference/pglite-helper.mjs`, `repos/pgaaf-ateliers/packages/web/src/worker-*.ts`, `host/wasm-*.ts` | Browser `PGlite` (`OpfsAhpFS`) and JS/WASM transpilation bridge. |
| **React 19 / Vite / TanStack DB** | `repos/b3zl-gemini/`, `repos/pgaaf-ateliers/packages/web/`, `repos/b3zl/packages/weft-html/`, `0201` §7.1–7.2 | Web Studio, HTML renderer, and spec-only Plane-2 client store. |
| **TS OpenTUI & B3ZL TS** | `repos/b3zl/packages/` (13 TS packages), `repos/pgaaf-ateliers/packages/{core,tui}` | Terminal UI drivers and B3ZL runtime engine. |
| **Non-Rust Mobile & Lua** | `repos/pgaaf-foundation/adapters/{a2ui,mcp-apps,rex}/`, `pgapp/src/main.rs` `cmd_rex_emit`, `0201` §7.2 | Flutter/SwiftUI/Kotlin A2UI renderers, `@a2ui/catalog-mcp`, and Rex `init.lua` codegen. |
| **Go & Node Helpers** | `repos/pgaaf-pgaak/prototypes/go-contract/`, `scripts/archify-rust-workspace.mjs` | Prototype HTTP contract and synthetic Cargo workspace builder. |

Deleting these files leaves zero working database host, zero outbox worker, and zero LSN router. It also leaves zero HTTP server, zero MCP server, and zero Web UI.

## 2. Verdict on the wasm32-wasip2 Dual-Kernel

`031507-wasm-topologies-and-toolchain-matrix.md` and `031504-immutability-null-safety-and-reducers.md` prove that 90% of `wasm32-wasip2` justification depended on PGlite and polyglot hosts:

1. Running identical `.wasm` bytes via `jco` in browser `PGlite` and `wasmtime` on `SERVER` dies without PGlite.
2. Offline browser `Minimal Atelier` compilation dies without browser PGlite.
3. Cross-language RPC between an Effect-TS host and Rust kernel dies when the host itself is Rust.
4. Avoiding `PGlite` `_runExclusiveTransaction` deadlocks is irrelevant on pooled PG 19.

**Keep the pure `Gather -> Decide -> Commit` pattern in native Rust.** Pure functions over `&DecisionSlice` with `#![forbid(unsafe_code)]` make `SERIALIZABLE` retries safe and keep PG 19 lock hold times short without WASM overhead.

**Delete `Model A` (`forma.wasm`, `strata.wasm`, `foundation.wasm`).** Compiling trusted first-party Rust into `wasm32-wasip2` just to invoke it from a Rust server through `wasmtime` and `cabi_realloc` adds pure tax and forced three duplicate `#![no_std]` JSON parsers (`forma-json`, `strata-json`, `foundation-json`).

**Keep `wasmtime` only if Stage 2 admits untrusted third-party runtime plugins (`Model B`).** If the axiom core restricts applications to declarative models and PG 19 SQL, WASI has zero irreducible justification.

```mermaid
---
title: Dual-Kernel WASM Decision Tree Post-PGlite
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
    Q["Does v3 allow untrusted runtime-uploaded imperative plugins (Model B)?"]
    Q -- "No (Declarative + PG 19 SQL)" --> DEL["Delete Wasmtime, WIT, and Model A WASM"]
    DEL --> NAT["Link forma, strata, and foundation as Native Rust Crates"]
    Q -- "Yes (Passes Rejection Gate)" --> KEEP["Delete Model A WASM; Isolate Model B Only in Wasmtime"]
    KEEP --> FUEL["Enforce 64 MiB Cap, Fuel Metering, and Zero Ambient Imports"]
```

Diagram summary: First-party Model A WASM has no justification in a Rust-only server, and `wasmtime` survives only if untrusted Model B plugins pass the Rejection Gate.

## 3. Surface-by-Surface Audit Across All Seven Surfaces

Keeping all seven surfaces under strict Rust-only produces three clean fits, one partial contradiction, and three severe contradictions:

| Surface | What Breaks Under Rust-Only + PG 19 | Rust-Only Architecture Options | Contradiction Verdict |
| --- | --- | --- | --- |
| **CLI** | TS `cli-adapter.ts` deleted. `pgapp` lacks a real PG driver. | Native Rust `clap` + `tokio-postgres` OAuth 2.1 + `reqwest` reading `discover_surface()`. | **None.** Pure gain. |
| **TUI** | Bun host and `@opentui/core` deleted. | Native Rust `ratatui` + `crossterm` linked directly over HTTP/SSE or PG 19 `LISTEN`. | **None.** Deletes awkward Bun-to-Ratatui IPC. |
| **HTTP / OpenAPI** | Effect-TS `lsn-router.ts` and `notify-dispatcher.ts` deleted. | Native Rust `axum` + `deadpool-postgres` + generated JSON Schema 2020-12. | **None.** Rust outperforms Bun on session pooling. |
| **MCP** | TS `mcp-adapter.ts` deleted. `SEP-1865` `ui://` iframes need browser `postMessage` JS. | Core MCP in Rust (`rmcp`, stdio + Streamable HTTP). `SEP-1865` needs server HTML or `wasm-bindgen` JS glue. | **Partial.** Core MCP is pure Rust. `ui://` apps need browser JS glue. |
| **Web UI** | React, Vite, JS/TS, `PGlite`, and `TanStack DB` all deleted. | Option A: Zero-JS SSR HTML forms (`axum` + `maud`). Option B: Rust-WASM (`leptos`/`dioxus`) with generated `wasm-bindgen` JS loader. | **Severe.** Zero JS and Plane-2 optimistic client reactivity are mutually exclusive. |
| **Native UI** | Flutter, SwiftUI, Kotlin, and `@a2ui/catalog-mcp` deleted. `atelier-slint-workbench` is a stub. | Desktop via real Rust `slint`/`iced`. Mobile via `slint` (needs thin iOS/Android OS glue) or wire-only A2UI JSON output. | **Severe.** First-party mobile A2UI cannot run without non-Rust OS entry glue. |
| **Rex** | `Rex` extensibility (`rex.action`, `rex.ui.pick`, `init.lua`) is a Lua runtime. | Option A: OSC `7501`/`7577` escape codes only in Rust. Option B: Rust emits `init.lua` text as foreign config data. | **Severe.** Without Lua, Rex shrinks to two terminal escape codes. |

```mermaid
---
title: Seven-Surface Contradiction Map Under Strict Rust-Only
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
    CORE["PG 19 + Rust Axiom Core"] --> CAT["discover_surface() Wire Contract"]
    subgraph CLEAN["Pure Rust Native Surfaces"]
        S1["CLI (clap)"]
        S2["TUI (ratatui)"]
        S3["HTTP / OpenAPI (axum)"]
        S4["Core MCP (rmcp)"]
    end
    subgraph TENSION["Contradiction Surfaces (Need Stage 2 Boundary Rule)"]
        S5["Web UI (SSR vs wasm-bindgen JS)"]
        S6["Native / A2UI (Slint vs External Mobile Hosts)"]
        S7["Rex (OSC-Only vs Emitted init.lua)"]
    end
    CAT --> CLEAN
    CAT --> TENSION
```

Diagram summary: CLI, TUI, HTTP, and Core MCP run natively in Rust. Web UI, Native A2UI, and Rex require explicit Stage 2 boundary rules for foreign hosts.

## 4. The Meta-Contradiction Between Minimal Axioms and Seven Surfaces

In v2, supporting all seven surfaces leaked vendor quirks directly into core specifications (`0201` §4.6, §7.2, `2026-12-08-d5-r12w3-frontiers-a2ui-slint-mcp-grill.md`):

- `{is_some, value}` wire encoding existed to avoid A2UI JSON `null` deletion and Rex Lua `nil`.
- `portable_client_regex` (`<= 256` RE2-safe code points) existed for A2UI clients.
- `A06` six-field accessibility metadata and `A17` three-rung widget ladders bloated every model node.
- `runtime.handles` TTL tokens existed for stateless MCP `2026-07-28`.
- `OSC7577_TOKEN` env scrubbing existed for Rex child commands.

To preserve a minimal irreducible axiom core, **expel every surface from the core**. No surface (`Web`, `Slint`, `A2UI`, `MCP`, or `Rex`) may add fields, types, or constraints to core tables or core axioms.

## 5. Excising the 7-Monad SDK and Ten-Repo Layout

Two v2 structural abstractions fail both Rust ergonomics and minimal-core discipline:

1. **Delete the 7-Monad SDK (`pgaaf-libraries`):** `0201` §4.6 claimed a generic seven-monad and Kleisli (`>=>`) library, yet `repos/pgaaf-libraries/Cargo.toml` contains zero monad code. Rust lacks Higher-Kinded Types and already provides `Option<T>`, `Result<T, E>`, `&Context`, `(A, Vec<Fact>)`, `&mut S`, `Vec<T>`, and `async fn`.
2. **Replace ten `repos/` directories (`ADR-054`) with one Cargo workspace:** v2 maintained 8 separate Rust workspaces, 12 `Cargo.lock` files, 3 duplicate JSON parser crates, and a fake workspace generator (`scripts/archify-rust-workspace.mjs`). One root `Cargo.toml` with `cargo-deny` enforces strict downward crate DAGs with zero lockfile drift.

```mermaid
---
title: Single Rust Cargo Workspace DAG Replacing ADR-054 Ten-Repo Layout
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
    AX["crates/core-axioms (Types, SqlState, Codecs)"]
    FM["crates/forma (Model Validator & PG 19 DDL Compiler)"]
    ST["crates/strata (PG 19 Runtime, RLS, Outbox, LSN)"]
    FN["crates/foundation (discover_surface & Presentation Protocol)"]
    SF["crates/surfaces/* (Leaf Adapters: CLI, TUI, HTTP, MCP, Web, Desktop, Rex)"]
    CF["crates/conformance (Live PG 19 Falsification Suite)"]
    FM --> AX
    ST --> AX
    FN --> AX
    SF --> FN
    CF --> FM
    CF --> ST
    CF --> FN
    CF --> SF
```

Diagram summary: One Cargo workspace enforces semantic ownership through an acyclic crate graph. Leaf surface crates depend only on `foundation` and never on database drivers or `forma`.
