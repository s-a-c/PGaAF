---
description: Locked design seam decisions for Wave 5 interactive multi-app surfaces (TUI, Desktop-Slint, Web), in-browser Atelier TOML preview, and live Atelier-to-dba-ops deployment.
provenance: mixed
related: [docs/0501, docs/0502, docs/0504, docs/0507, docs/0508, docs/0511, docs/0513, docs/0519, docs/0522, docs/0541, docs/0598]
status: ratified
tags: [architecture, wave5, tui, desktop-slint, web, sse, atelier, dba-ops, wayfinder]
timestamp: 2026-12-15
title: Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring Decisions
type: architecture
---

# Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. TUI Multi-App Runtime Seam (Q1)](#41-tui-multi-app-runtime-seam-q1)
  - [4.2. Desktop-Slint Multi-App Switcher Layout (Q2)](#42-desktop-slint-multi-app-switcher-layout-q2)
  - [4.3. Web Live SSE and In-Browser Atelier TOML Preview (Q3)](#43-web-live-sse-and-in-browser-atelier-toml-preview-q3)
  - [4.4. Live Atelier-to-dba-ops Deployment Seam (Q4)](#44-live-atelier-to-dba-ops-deployment-seam-q4)
  - [4.5. Post-Deploy Gateway Scope for Atelier Packages (Q5)](#45-post-deploy-gateway-scope-for-atelier-packages-q5)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This specification locks six design decisions (`q1` through `q6`) for Wave 5 (`M7`, Linear map `S-1026`). On `2026-12-15`, the operator locked capability-gated `A+B` for `q1` and `q2` and accepted Option `A` for `q3` through `q6`. `TUI` and `Desktop-Slint` add a **Schema Switcher** that defaults non-`desk` schemas to a read-only live SSE view and reveals command controls only when `DiscoveryEnvelope` authorizes commands. `Web` adds schema-scoped SSE (`GET /web/events?schema=<schema>`) and in-browser `Atelier` 3VL-lint preview over a **Forma Preview Seam** in `crates/foundation` within `A7` exact edges and the `2,048`-byte inline JS cap. `crates/bin/dba-ops` adds **Atelier Deployment Pull** (`migrate apply-atelier`) under `A2` `SYSTEM_USER` RLS isolation and `ADR-044`.

```mermaid
---
title: Wave 5 Interactive Multi-App Surfaces and Live Atelier Deployment Loop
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
    TUI["crates/surfaces/tui (Schema Switcher + Capability-Gated Commands)"]
    DSK["crates/surfaces/desktop-slint (A8 GUI Lane + GenericRowView)"]
    WEB["crates/surfaces/web (Schema SSE + Atelier TOML Preview)"]
    FND["crates/foundation (SurfaceBackend + Forma Preview Seam)"]
    GW["crates/bin/gateway (DomainRegistry + verify_atelier_revision_forma)"]
    OPS["crates/bin/dba-ops (migrate apply-atelier)"]
    PG["PostgreSQL 19 (FORCE RLS + v_contract_realization + schema_migrations)"]

    TUI --> FND
    DSK --> FND
    WEB --> FND
    FND --> GW
    GW -- "OAuth 2.1 + DomainModule + Forma Preview" --> PG
    OPS -- "1. SYSTEM_USER RLS Read (atelier-dsn)" --> PG
    OPS -- "2. In-Memory pgaaf-forma Compile + SHA-256 Check" --> OPS
    OPS -- "3. pgaaf_migration_owner DDL Apply (dsn)" --> PG
```

Diagram summary: All leaf surfaces depend only on `crates/foundation` (`A7`). `Web` previews `Atelier` TOML through `crates/bin/gateway`, and `dba-ops` pulls verified revisions under `SYSTEM_USER` RLS before applying DDL as `pgaaf_migration_owner`.

## 2. Terms

- **Schema Switcher:** Surface control that selects an active discovered schema from `DiscoveryEnvelope` and rebinds list queries, command dispatch, and SSE refresh without per-app hardcoding. Avoid: `hardcoded tab`, `app router`.
- **Forma Preview Seam:** A `crates/foundation` trait or method allowing `Web` to run `pgaaf-forma` parse, 3VL-lint, and digest checks through `crates/bin/gateway` without adding `pgaaf-forma` to any leaf surface crate (`A7`). Avoid: `browser compiler`, `direct forma dep`.
- **Atelier Deployment Pull:** Explicit `dba-ops` CLI command that reads a verified `atelier.model_revision` or `release_window` under `A2` `SYSTEM_USER` RLS, compiles its `FormaPackage` in memory, verifies `forma_ir_sha256`, and applies DDL transactionally under `pgaaf_migration_owner`. Avoid: `auto-DDL daemon`, `RLS bypass migration`.

## 3. Why

Wave 4 (`0522`) shipped `Atelier` and `B3ZL` as **Leaf Consumer Apps**, added `DomainRegistry`, and added `GenericAppView` and `/web/apps/{schema}`. Code inspection exposed four unfinished interactive seams: `TuiConfig`, `run_interactive`, and `run_smoke` still targeted `desk.list_work_items`. `Desktop-Slint` still hardcoded `desk` queries and commands. `GET /web/events` refreshed only `#board-region` with `desk.list_work_items` while `/web/apps/{schema}` rendered `#app-region` with single-line `<input>` controls for TOML. `crates/bin/dba-ops` applied only local directory packages rather than pulling verified revisions from `Atelier`. This interview locked all four seams and the boundary into `M8` and `M8.1`.

## 4. Locked Decisions

### 4.1. TUI Multi-App Runtime Seam (Q1)

**Decision:** **Combined `A+B` (Capability-Gated) — Add `TuiConfig::schema: Option<String>` (`pgaaf tui --schema <schema>`, defaulting to `desk` when present else the first discovered schema). Keep `LedgerDesk` specialized rendering and `[n]`/`[a]` bindings on `desk`. Add `[Tab]`/`[Shift-Tab]` **Schema Switcher** cycling to a default read-only `GenericAppView` with active-schema SSE filtering on non-`desk` schemas. Reveal the interactive `[c]` command picker with typed `op.args` prompts only when `DiscoveryEnvelope` authorizes at least one command for the active schema. Support `--schema` in `run_smoke` while keeping default `desk` smoke green.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A+B: Capability-gated Schema Switcher + conditional `[c]` command picker** | good | good | good | good |
| A: Always-visible `[c]` command picker on all non-`desk` schemas | good | good | mixed | good |
| B: Read-only `GenericAppView` Schema Switcher only | mixed | good | good | good |
| C: Replace `LedgerDesk` specialized `TuiState`/`render` with `GenericAppView` | poor | mixed | poor | good |

- **Why A+B won:** Capability gating aligns directly with `A5` (`FORCE RLS` hides unauthorized commands from `DiscoveryEnvelope`). Viewer principals get a clean read-only browser, while authors and operators get interactive `[c]` command dispatch with `ESC` cancellation. Existing Wave 2 `LedgerDesk` wrap tests remain untouched.
- **Why pure A lost:** Showing mutation controls when `DiscoveryEnvelope` returns zero commands adds unnecessary UI state for read-only roles.
- **Why pure B lost:** Blocking all non-`desk` mutations in `pgaaf tui` leaves the interactive multi-app loop incomplete for operators.
- **Why C lost:** Replacing `LedgerDesk` `render` breaks Wave 2 `[n]`/`[a]` workflows and golden narrow-terminal tests.

### 4.2. Desktop-Slint Multi-App Switcher Layout (Q2)

**Decision:** **Combined `A+B` (Capability-Gated) — Extend `LedgerDeskWindow` additively with a **Schema Switcher** bar (`discovered-schemas`, `active-schema`, `select-schema(string)`) and a default read-only generic table (`generic-headers: [string]`, `generic-rows: [GenericRowView { cells: [string] }]`) with live SSE refresh. Render the collapsible generic command bar (`discovered-commands`, JSON payload `LineEdit`, `run-generic-command(string, string)`) only when `DiscoveryEnvelope` exposes authorized commands for `active-schema`, collapsed by default. Keep typed `WorkItemView` on `desk`, preserve `AboutSlint`, add `execute_query_raw`/`execute_command_raw` to `DesktopClient`, and test both read-only and read-write states under `i-slint-backend-testing`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A+B: Additive `LedgerDeskWindow` + capability-gated collapsible command bar** | good | good | good | good |
| A: Always-visible generic command bar on non-`desk` schemas | good | good | mixed | good |
| B: Read-only Schema Switcher only | mixed | good | good | good |
| C: Replace `LedgerDeskWindow` with a dynamic per-field `MultiAppWindow` | good | mixed | poor | mixed |

- **Why A+B won:** Viewer roles see a clean read-only `GenericRowView` table without mutation clutter, while authorized roles toggle the command bar on demand. Extending `LedgerDeskWindow` additively preserves `AboutSlint`, `A8` GUI lane isolation, and `cargo-deny` compliance.
- **Why pure A lost:** Always displaying JSON command inputs for read-only schemas adds visual clutter and error states.
- **Why pure B lost:** Operators cannot execute non-`desk` mutations from `pgaaf-desktop`.
- **Why C lost:** Building a dynamic per-field Slint form generator increases layout fragility and breaks `LedgerDeskWindow` compatibility.

### 4.3. Web Live SSE and In-Browser Atelier TOML Preview (Q3)

**Decision:** **Option A — Parameterize `GET /web/events?schema=<schema>` (default `desk`) to re-query `default_list_query(schema)` on matching coalesced deltas and stream `event: app` (`#app-region`) plus `event: state` via `body[data-schema]` inside `INLINE_JS` (`<= 2,048` B). Render `<textarea>` for `*_toml` command fields and add `POST /web/apps/atelier/preview` backed by a **Forma Preview Seam** default method (`preview_forma_revision`) on `SurfaceBackend` in `crates/foundation`. Implement the seam in `PgGatewayBackend` via `verify_atelier_revision_forma` with `atelier_viewer`/`atelier_author` RBAC checks, returning 3VL-lint diagnostics, compiled SQL unit count, and computed `forma_ir_sha256` with pure-HTML form fallback.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Schema-scoped SSE + `Forma Preview Seam` + HTML/progressive preview** | good | good | good | good |
| B: Schema-scoped SSE + `Forma Preview Seam` with strict full-page POST only | mixed | good | good | good |
| C: PG `atelier.preview_revision` contract or direct `pgaaf-forma` dep in `web` | mixed | poor | poor | mixed |

- **Why A won:** Best on every axis. It preserves `A7` exact edges (`crates/surfaces/web` depends only on `crates/foundation`), avoids `atelier` `FORMA_IR_SHA256` churn, enforces `atelier_viewer`/`atelier_author` RBAC, preserves zero-JS form POST fallback, and stays well inside the `2,048`-byte `INLINE_JS` cap (`0513`).
- **Why B lost:** Strict full-page reload on every lint check slows iterative TOML authoring compared with progressive inline preview within the existing JS budget.
- **Why C lost:** Adding `pgaaf-forma` to `crates/surfaces/web` fails `check_a7_surface_exact_edges`, and PostgreSQL cannot execute `pgaaf-forma` inside PL/pgSQL.

### 4.4. Live Atelier-to-dba-ops Deployment Seam (Q4)

**Decision:** **Option A — Add `dba-ops migrate apply-atelier --dsn <MIGRATION_DSN> --atelier-dsn <OPERATOR_DSN> --project <UUID> (--revision <UUID> | --channel <CHANNEL>)`. Client certificates are optional on `--atelier-dsn` (declared deviation from `<OPERATOR_MTLS_DSN>`). Read `manifest_toml`, `models_toml`, and `forma_ir_sha256` on `--atelier-dsn` through `atelier.list_revisions` or `atelier.list_releases` under `A2` `SYSTEM_USER` `FORCE RLS` without any RLS bypass for `pgaaf_migration_owner`. Compile in memory via `pgaaf-forma`, fail closed if computed `package_sha256 != forma_ir_sha256`, and apply the compiled SQL units transactionally on `--dsn` (`pgaaf_migration_owner`, `sslmode=verify-full`) through Gate 1 (`v_contract_realization`), Gate 2 (`plpgsql_check`), and `runtime.schema_migrations`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dual-DSN `dba-ops migrate apply-atelier` (SYSTEM_USER read + migration apply)** | good | good | good | good |
| B: Gateway HTTP pull (`reqwest`) in `dba-ops` + PG migration apply | good | good | mixed | good |
| C: Two-step `pgaaf atelier export` CLI + existing `dba-ops migrate apply --package` | mixed | good | good | good |

- **Why A won:** Best on every axis. `crates/bin/dba-ops` stays pure `pgaaf-forma` plus `pgaaf-strata` with zero HTTP client dependency. It enforces `A2` separation between `SYSTEM_USER` tenant reads and `pgaaf_migration_owner` DDL writes, respects `ADR-044` with zero runtime daemon, and reuses the exact Gate 1 and Gate 2 apply pipeline.
- **Why B lost:** Adding `reqwest` and OAuth bearer handling to `dba-ops` widens the privileged operator binary's attack surface and dependency graph.
- **Why C lost:** Requiring manual disk export between pull and apply adds operator friction and extra temp-file cleanup steps.

### 4.5. Post-Deploy Gateway Scope for Atelier Packages (Q5)

**Decision:** **Option A — Keep Wave 5 gateway command and query execution bound to compiled `DomainModule`s (`A4`). Prove `dba-ops migrate apply-atelier` end-to-end by deploying an `Atelier`-published `FormaPackage` into PG 19 (both `b3zl` and a freshly authored schema). Verify Gate 1 (`v_contract_realization`), Gate 2 (`plpgsql_check`), `runtime.schema_migrations`, and live `discover_surface()` visibility across `Web`, `TUI`, and `Desktop` with zero manual `cargo` edits.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Compiled `DomainModule` execution (`A4`) + live PG 19 `discover_surface()` (`A5`)** | good | good | good | good |
| B: Generic SQL-routine fallback executor bypassing Rust `PureDecide` | good | poor | poor | good |
| C: Hide deployed schemas from `discover_surface()` until Rust `DomainModule` exists | poor | mixed | mixed | good |

- **Why A won:** Best on every axis. It preserves `A4` (every gateway mutation passes pure Rust `Decide`) and `A5` (live `pg_catalog` discovery exposes deployed contracts immediately) without compromising axioms.
- **Why B lost:** Executing arbitrary SQL mutations without pure Rust `Decide` violates `A4`.
- **Why C lost:** Suppressing live catalog discovery contradicts `A5` meta-circularity.

## 5. Routine Choices

- **Linear `P-S-14` Charting Boundary (`q6` -> Option A):** Update `S-1026` (`M7`) with locked `0523` decisions and create disjoint implementation child tickets under `S-1026` ready for `/swarm`. Leave `wayfinder:*` labels off implementation tickets and wire native `blockedBy` edges. Keep `S-1027` (`M8`) in `Not yet specified` fog with a handoff note, and create one coarse `wayfinder:map` issue in `M8.1` (blocked by `S-1027`) holding `ADR-022`, `ADR-032`, and `ADR-033` fog.

## 6. Verified Facts

- `crates/conformance/tests/static_dag_and_purity.rs` (`check_a7_surface_exact_edges`) enforces that every `crates/surfaces/*` crate depends directly only on `pgaaf-foundation`, and `pgaaf-foundation` depends directly only on `pgaaf-core-axioms`.
- `crates/surfaces/tui/src/ui.rs` defines `GenericAppView` and `render_generic_app`, and `crates/surfaces/tui/src/client.rs` defines `execute_query_raw` and `execute_command_raw`, while `TuiConfig`, `run_interactive`, and `run_smoke` still target `desk.list_work_items`.
- `crates/surfaces/desktop-slint` stays excluded from root `Cargo.toml` `default-members` (`A8`), exports `LedgerDeskWindow` with `AboutSlint`, and passes headless tests via `i-slint-backend-testing`.
- `crates/surfaces/web/src/views.rs` keeps `INLINE_JS` at ~530 bytes (`INLINE_SCRIPT_MAX_BYTES = 2_048`) with zero JS toolchain artifacts (`A8`), while `handle_web_events` hardcodes `desk.list_work_items` and `#board-region`.
- `crates/bin/dba-ops/Cargo.toml` links `pgaaf-forma` and `pgaaf-strata`. `sql/kernel/04_atelier_app.sql` enforces `FORCE RLS` on `atelier.model_revision` and `atelier.release_window` and grants `EXECUTE` on `atelier.list_revisions` and `atelier.list_releases` to `pgaaf_direct_operator`.
- `crates/conformance/tests/wave4_consumer_apps.rs` (`wave4_b3zl_vocabulary_isolation_from_core`) enforces zero `B3ZL` vocabulary in `GLOSSARY.md` and all `.rs` files under `crates/{core-axioms,forma,strata,foundation,surfaces}`.

## 7. Risks

- **TUI stateful input mode regressions (`q1`):** Adding the `[c]` command picker and parameter input prompt could interfere with `[q]` quit or narrow-terminal wrapping. Mitigation: keep `[c]` gated on authorized commands, cancel cleanly on `ESC`, and add `TestBackend::new(60, 20)` tests for both read-only and command-prompt states.
- **Slint dynamic row sizing (`q2`):** Rendering arbitrary cell counts in `GenericRowView` inside `ListView` can clip wide schemas. Mitigation: bound column widths cleanly and verify schema switching, `AboutSlint`, and revocation under `i-slint-backend-testing`.
- **Web inline JS byte budget (`q3`):** Adding schema-aware SSE and progressive preview could approach `2,048` bytes. Mitigation: enforce `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES` in unit tests and keep preview functional via pure HTML form POST.
- **SSE cross-tenant or cross-contract leakage (`q1`–`q3`):** Multiplexed `"all"` streams must remain filtered per subscriber. Mitigation: keep `PgGatewayBackend::spawn_scoped_event_receiver` enforcing `(tenant_id, app_instance_id)` and `FORCE RLS`-visible contracts, and add only client-side or route-side active-schema filtering on top.
- **Accidental `B3ZL` term leakage (`q1`–`q3`):** Generic surface code or tests could accidentally mention `b3zl` or `bead`. Mitigation: use neutral schema fixtures (such as `catalog`) in surface unit tests and keep `wave4_b3zl_vocabulary_isolation_from_core` green.

## 8. Deferred

- **Dynamic runtime-loaded `Decide` execution for newly deployed schemas (`q5`):** Wave 5 proves live DDL deployment and `discover_surface()` visibility via `dba-ops migrate apply-atelier` while keeping gateway execution bound to compiled `DomainModule`s (`A4`).
- **Deep `B3ZL` domain expansion and derived `Atelier` SQL AST views (`M8`, `S-1027`):** Remains in `Not yet specified` fog until `M7` completes.
- **`Atelier` side-by-side self-upgrade and compatibility/rollback reports (`M8.1`, `ADR-022`, `ADR-032`, `ADR-033`):** Anchored as a coarse `wayfinder:map` blocked by `S-1027`.

## 9. Open Threads

None. All six questions (`q1`–`q6`) settled with explicit operator confirmation.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Wave 4 First-Party Consumer Apps Design Decisions (Atelier and B3ZL)](0522-wave4-atelier-b3zl-design-decisions.md)
- Next: [Archify Findings Resolution Design](0546-archify-findings-resolution-design.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
