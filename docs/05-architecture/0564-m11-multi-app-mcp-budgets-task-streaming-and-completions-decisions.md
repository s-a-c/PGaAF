---
type: decision
title: Milestone M11 Multi-App MCP Budgets, Task Streaming, and Shell Completions Decisions (ADR-091 to ADR-095)
description: Locked M11 decisions for 4,000-token MCP packing, Atelier task streaming, shell completions, disjoint Rust modules, and P-S-17 closeout.
tags: [architecture, m11, mcp, tasks, sse, completions, cli, clap]
timestamp: 2026-12-27
provenance: mixed
status: stable
related: [docs/0501, docs/0502, docs/0511, docs/0534, docs/0561, docs/0562, docs/0598, docs/0601]
---

# Milestone M11 Multi-App MCP Budgets, Task Streaming, and Shell Completions Decisions (ADR-091 to ADR-095)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked decisions](#4-locked-decisions)
  - [4.1. Dynamic 4,000-token MCP tier budgeting across N mounted apps (q1, ADR-091)](#41-dynamic-4000-token-mcp-tier-budgeting-across-n-mounted-apps-q1-adr-091)
  - [4.2. Live MCP 2026-07-28 Task streaming for Atelier builds (q2, ADR-092)](#42-live-mcp-2026-07-28-task-streaming-for-atelier-builds-q2-adr-092)
  - [4.3. Hybrid clap_complete shell completions for static and dynamic subcommands (q3, ADR-093)](#43-hybrid-clap_complete-shell-completions-for-static-and-dynamic-subcommands-q3-adr-093)
  - [4.4. Rust module boundaries and file-cap plan (q4, ADR-094)](#44-rust-module-boundaries-and-file-cap-plan-q4-adr-094)
  - [4.5. M11 guide, conformance suite, and P-S-17 closeout criteria (q5, ADR-095)](#45-m11-guide-conformance-suite-and-p-s-17-closeout-criteria-q5-adr-095)
- [5. Routine choices](#5-routine-choices)
- [6. Verified facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This decision record locks five decisions (`q1` through `q5`, `ADR-091` through `ADR-095`) for Milestone `M11` under Project `P-S-17` and Wayfinder Map `S-1030`. The operator accepted Option `A` on all five questions. The grill session produced no visual diagram. `pgaaf-surface-mcp` adds schema-fair round-robin packing inside `budget.rs` to keep `tools/list` within `4,000` tokens across `N` mounted apps. Overflow tools move to `pgaaf_discover_tools` with `_meta["pgaaf.mcpBudget"]` metadata instead of HTTP `500`. `tasks.rs`, `gateway/src/mcp_routes.rs`, and `cli/src/mcp_proxy.rs` deliver staged `Atelier` build notifications, `atelier.preview_revision` task execution, `foundation::sse_router` eviction, and concurrent SSE-to-stdio relay. `crates/bin/cli/src/completions.rs` adds `clap_complete` 4 with `unstable-dynamic` for static and live `surface.json`-backed Tab completion. `docs/06-guides/0608-mcp-budgets-task-streaming-and-shell-completions.md`, an updated `0604` reference, and `m11_mcp_tasks_and_completions.rs` close `S-1030` and transition `P-S-17` to `Completed`.

```mermaid
---
title: Milestone M11 MCP Budgets, Task Stage Streaming, and Shell Completions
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
    HOST["MCP Host (stdio or HTTP)"]
    PROXY["cli/src/mcp_proxy.rs (POST + SSE Relay)"]
    GW["gateway/src/mcp_routes.rs (foundation::sse_router)"]
    BUD["mcp/src/budget.rs (<= 4,000 Tokens Round-Robin)"]
    TASK["mcp/src/tasks.rs (Atelier Build Stages + Cancel)"]
    COMP["cli/src/completions.rs (clap_complete + surface.json)"]
    CACHE["<state_dir>/surface.json"]
    VER["0608 Guide + m11_mcp_tasks_and_completions.rs"]

    HOST --> PROXY
    PROXY --> GW
    HOST --> GW
    GW --> BUD
    GW --> TASK
    COMP --> CACHE
    VER -. "verifies" .-> BUD
    VER -. "verifies" .-> TASK
    VER -. "verifies" .-> COMP
```

Diagram summary: MCP hosts connect directly to `gateway/src/mcp_routes.rs` or through `cli/src/mcp_proxy.rs`. The gateway routes tool listings through `mcp/src/budget.rs` and task lifecycle calls through `mcp/src/tasks.rs`. It closes streams on revocation through `foundation::sse_router`. The CLI serves static and live shell completions from `surface.json`. Conformance tests verify all three modules.

## 2. Terms

Full platform vocabulary lives in [GLOSSARY.md](../../GLOSSARY.md).

- **Dynamic MCP Core Budget:** Deterministic per-app packing algorithm in `pgaaf-surface-mcp` that keeps `tools/list` within `4,000` tokens across `N` mounted apps and demotes overflow to `pgaaf_discover_tools`. Avoid: `hard 500 cap`, `unbounded tool dump`.
- **MCP Task Stage Stream:** Live `notifications/tasks/status` stream over `GET /v3/mcp` SSE (reusing `foundation::sse_router`) and `pgaaf mcp serve --stdio` reporting build stages, cancellation, and `policy_epoch` eviction. Avoid: `polling-only task`, `unscoped broadcast`.
- **Hybrid Shell Completions:** `pgaaf completions <shell>` static script generation plus live `surface.json`-backed dynamic completion for `<schema> <proc>` subcommands and `--arg` flags. Avoid: `gateway-polling tab complete`, `static-only completion`.

## 3. Why

Milestones `DX1` ([0561](0561-dx1-app-scaffolding-and-atelier-tutorials-decisions.md)) and `DX2` ([0562](0562-dx2-signed-releases-oci-images-and-sboms-decisions.md)) are complete under Project `P-S-17`. Only Milestone `M11` remains open on Wayfinder Map `S-1030`. Three gaps block closeout. First, `tools/list` returns HTTP `500` when combined `core` tools exceed `4,000` tokens. Second, `GET /v3/mcp` ignores `Lagged` and wildcard `Uuid::nil()` revocations, and `pgaaf mcp serve --stdio` does not relay SSE task notifications. Third, `pgaaf` lacks `clap_complete` shell completions for static and dynamic `<schema> <proc>` commands.

## 4. Locked decisions

### 4.1. Dynamic 4,000-token MCP tier budgeting across N mounted apps (q1, ADR-091)

**Decision:** **Option A: Reserve built-in meta-tools first. Run schema-fair round-robin packing inside `crates/surfaces/mcp/src/budget.rs` using `ceil(utf8_bytes / 3.5)`. Prioritize `desk` first to match `DiscoveryEnvelope::discovered_schemas()`, then sort remaining schemas alphabetically. Order operations within each schema by `(is_resource desc, contract_id asc)`. Demote overflow operations to `pgaaf_discover_tools` (with `schema` and `limit` filters) and emit `_meta["pgaaf.mcpBudget"]` metadata instead of HTTP `500`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Schema-fair round-robin packing with meta-tools reserved and overflow metadata** | good | good | good | good |
| B: Flat alphabetical packing by `contract_id` with overflow metadata | mixed | mixed | mixed | good |
| C: Strip tool descriptions and `$defs` schemas without overflow demotion | poor | poor | poor | good |

- **Why A won:** Option A is best on every axis. It costs nothing extra at runtime. It keeps packing 100% schema-agnostic for `b3zl_vocabulary_isolation_from_core` compliance. Every mounted app keeps core tool representation with zero HTTP `500` errors.
- **Why B lost:** Flat alphabetical order allows one early-letter app to starve later schemas out of the `4,000`-token window.
- **Why C lost:** Removing descriptions and `$defs` schemas breaks LLM parameter accuracy and fails to handle unbounded app counts.

### 4.2. Live MCP 2026-07-28 Task streaming for Atelier builds (q2, ADR-092)

**Decision:** **Option A: Keep existing `is_task = true` `Atelier` commands unchanged to avoid `FORMA_IR_SHA256` churn. Add a task-capable `atelier.preview_revision` built-in backed by `SurfaceBackend::preview_forma_revision`. Emit staged `notifications/tasks/status` updates (`validating_ir` -> `compiling_sql` -> `committing` -> terminal) from `crates/surfaces/mcp/src/tasks.rs`. Reuse `foundation::sse_router` in `GET /v3/mcp` (`crates/bin/gateway/src/mcp_routes.rs`). Add a concurrent SSE-to-stdio relay in `crates/bin/cli/src/mcp_proxy.rs`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Existing `is_task` commands, `atelier.preview_revision` built-in, stages, `sse_router`, stdio relay** | good | good | good | good |
| B: Add persisted `atelier.build_revision` command in `atelier.toml` with SQL regeneration | good | mixed | mixed | mixed |
| C: Keep two-state (`working` -> terminal) notifications with `sse_router` and stdio relay only | mixed | mixed | good | good |

- **Why A won:** Option A is best on every axis. Pre-commit stages let `tasks/cancel` abort builds before database commit. The preview built-in reuses `SurfaceBackend::preview_forma_revision` with zero `04_atelier_app.sql` churn. Reusing `foundation::sse_router` fixes `Lagged` and wildcard `Uuid::nil()` `policy_epoch` eviction gaps.
- **Why B lost:** Adding a persisted command forces `forma/dist` and `04_atelier_app.sql` regeneration with no extra runtime guarantee.
- **Why C lost:** Two-state notifications omit build stage visibility for operators and agents.

### 4.3. Hybrid clap_complete shell completions for static and dynamic subcommands (q3, ADR-093)

**Decision:** **Option A: Add `clap_complete` 4 (`MIT` or `Apache-2.0`) with the `unstable-dynamic` feature to `crates/bin/cli/Cargo.toml`. Implement `pgaaf completions <shell>` for `bash`, `zsh`, `fish`, `powershell`, and `elvish`. Emit a static script augmented from cached `surface.json` by default. Support `--dynamic` to emit a `CompleteEnv` shell hook that reads `surface.json` on Tab with zero network calls.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `clap_complete` 4 with `unstable-dynamic`, static default and `--dynamic` hook** | good | good | mixed | good |
| B: Stable `clap_complete` 4 plus custom `completions dynamic --words` helper | mixed | good | good | good |
| C: Static-only completions over reserved subcommands | poor | poor | good | good |

- **Why A won (and weakest axis):** Option A provides fast static completions and live Tab completion for `<schema> <proc>` commands. It skips script reinstalls and gateway calls. Its weakest axis is risk because `clap_complete`'s `unstable-dynamic` API can change across minor releases. `Cargo.lock` pinning and isolating all `CompleteEnv` code inside `crates/bin/cli/src/completions.rs` reduce that risk.
- **Why B lost:** A custom word-completion helper forces maintenance of per-shell shim scripts.
- **Why C lost:** Static-only completions omit dynamic `<schema> <proc>` subcommands required by `M11`.

### 4.4. Rust module boundaries and file-cap plan (q4, ADR-094)

**Decision:** **Option A: Split `M11` into four disjoint module ownership slices. `mcp-budget` owns `crates/surfaces/mcp/src/budget.rs`. `mcp-tasks` owns `crates/surfaces/mcp/src/tasks.rs`, `crates/bin/gateway/src/mcp_routes.rs`, and `crates/bin/cli/src/mcp_proxy.rs`. `cli-completions` owns `crates/bin/cli/src/completions.rs` and `crates/surfaces/cli/src/completions.rs`. `docs-conformance` owns `crates/conformance/tests/m11_mcp_tasks_and_completions.rs` and documentation updates. Wire tiny `lib.rs` re-exports during one integration pass.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Four disjoint modules plus one `lib.rs` integration pass** | good | good | good | good |
| B: Keep MCP routes in `gateway/src/lib.rs` and tasks in `mcp/src/lib.rs` | mixed | mixed | mixed | good |

- **Why A won:** Option A is best on every axis. It moves `cli/src/lib.rs`, `gateway/src/lib.rs`, and `mcp/src/lib.rs` well below the `1,500`-line `archify` cap. Disjoint files prevent merge conflicts across concurrent `workspace:"share"` swarm workers.
- **Why B lost:** Leaving routes and task logic inline grows `gateway/src/lib.rs` and `mcp/src/lib.rs` toward the `1,500`-line limit.

### 4.5. M11 guide, conformance suite, and P-S-17 closeout criteria (q5, ADR-095)

**Decision:** **Option A: Publish `docs/06-guides/0608-mcp-budgets-task-streaming-and-shell-completions.md` and add a short completions section to `0604-local-dev-bootstrap-and-cli-reference.md`. Update `0501`, `0598`, `0601`, `0698`, `01`, and `98` navigation pages for parity. Add live PostgreSQL 19 tests in `crates/conformance/tests/m11_mcp_tasks_and_completions.rs` and wire them into `scripts/local-ci.sh --lane pg19` and `.github/workflows/ci.yml`. Close all `M11` child tasks, close `S-1030`, update `docs/agents/issue-tracker.md`, and mark `P-S-17` `Completed` after `GATES.md` reaches `ALL MET`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: New `0608` guide, `0604` update, nav parity, live PG 19 suite, `P-S-17` closeout** | good | good | good | good |
| B: Update `0604` only without a dedicated `0608` guide | mixed | mixed | good | good |
| C: Create `0608` only without updating `0604` CLI reference | mixed | mixed | mixed | good |

- **Why A won:** Option A is best on every axis. Operators get a dedicated `M11` playbook while `0604` stays accurate for CLI flags. Wiring `m11_mcp_tasks_and_completions.rs` into CI guards regressions before closing `P-S-17`.
- **Why B lost:** Folding multi-app MCP budgets and task streaming into `0604` weakens topic focus.
- **Why C lost:** Omitting `completions` from `0604` leaves the CLI flag reference incomplete.

## 5. Routine choices

None. All five grill questions (`q1` through `q5`) are durable architecture decisions recorded in Section 4.

## 6. Verified facts

- `crates/surfaces/mcp/src/lib.rs` (`970` lines) fails `tools/list` with HTTP `500` and JSON-RPC `-32603` when `core` tools exceed `4,000` tokens.
- `crates/bin/gateway/src/lib.rs` (`1,016` lines) ignores `Lagged` and wildcard `Uuid::nil()` revocations in `handle_mcp_get_sse`.
- `crates/bin/cli/src/lib.rs` (`1,469` lines) proxies `POST /v3/mcp` concurrently but does not open `GET /v3/mcp` SSE to relay task notifications.
- `forma/atelier/models/atelier.toml` already sets `task_event` (`is_task = true`) on `create_project`, `register_revision`, and `publish_release`.
- `crates/foundation/src/sse_router.rs` already provides `match_eviction_epoch()`, `poll_pending_eviction()`, and `next_matching_eviction()` with `saturating_add(1)`.
- `docs/05-architecture/0564` and `docs/06-guides/0608` are the next valid non-3/5-divisible file prefixes (`0563` is divisible by `3`).
- `crates/conformance/tests/static_dag_and_purity.rs` scans `crates/surfaces/mcp/` for `b3zl` vocabulary isolation.

## 7. Risks

- **`unstable-dynamic` API drift (`q3`):** Future `clap_complete` minor releases could change `CompleteEnv`. Mitigation: pin via `Cargo.lock` and confine `CompleteEnv` calls to `crates/bin/cli/src/completions.rs`.
- **File-size cap on `crates/bin/cli/src/lib.rs` (`q4`):** `lib.rs` starts at `1,469` lines, only `31` lines below `1,500`. Mitigation: move `mcp serve` proxy code to `mcp_proxy.rs` and completion code to `completions.rs` so `lib.rs` shrinks substantially.
- **Unbounded SSE lag on stdio relay (`q2`):** Slow stdout writers or dropped SSE connections could miss task updates. Mitigation: reuse `foundation::sse_router` eviction rules and close cleanly on revocation or `Lagged`.
- **Core vocabulary leaks in `budget.rs` (`q1`):** Mentioning `b3zl` in comments or tests inside `crates/surfaces/mcp/` fails `b3zl_vocabulary_isolation_from_core`. Mitigation: use neutral schema names such as `alpha`, `beta`, and `gamma` in unit tests.

## 8. Deferred

- **Live gateway polling during shell Tab completion:** Excluded by `ADR-093`. Completions read `<state_dir>/surface.json` locally with zero network calls.
- **Persisted `atelier.build_revision` SQL command:** Deferred by `ADR-092` unless a future milestone requires persisted build-artifact rows separate from `model_revision`.

## 9. Open threads

None. The operator accepted Option `A` on all five questions (`q1` through `q5`) with zero unresolved threads.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Milestone DX2 Signed Release Binaries, OCI Images, and SBOM Decisions (ADR-086 to ADR-090)](0562-dx2-signed-releases-oci-images-and-sboms-decisions.md)
- Related: [Guides Documentation Contents](../06-guides/0601-contents.md), [Graphify Modularity Redesign Decisions](0534-graphify-modularity-redesign-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
