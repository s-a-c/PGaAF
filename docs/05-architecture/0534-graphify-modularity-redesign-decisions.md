---
type: decision
title: Graphify Modularity and Bridge Audit Redesign Decisions
description: Separates DAG spines and AST leaves from file bloat, splits web/router, web/tests, and dba-ops/partition_exec, and adds non-globbed foundation::sse_router.
tags: [architecture, graphify, modularity, sse, refactoring]
timestamp: 2026-12-25
provenance: mixed
status: stable
related: [docs/0501, docs/0502, docs/0519, docs/0532, docs/0541, docs/0598]
---

# Graphify Modularity and Bridge Audit Redesign Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Scope of Code Refactoring (Initial Grill Q1)](#41-scope-of-code-refactoring-initial-grill-q1)
  - [4.2. Non-Globbed foundation::sse_router and Unified Eviction Classifier (Goldfish Resolve Q2)](#42-non-globbed-foundationsse_router-and-unified-eviction-classifier-goldfish-resolve-q2)
  - [4.3. Shared SSE Items and Reuse of Existing foundation Symbols (Initial Q5, Goldfish Issues 1 and 2)](#43-shared-sse-items-and-reuse-of-existing-foundation-symbols-initial-q5-goldfish-issues-1-and-2)
  - [4.4. Separate Bug Ticket for Live a2ui Defects (Goldfish Resolve Q3)](#44-separate-bug-ticket-for-live-a2ui-defects-goldfish-resolve-q3)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

A Graphify structural audit of PGaAF `main` (`4,980` nodes, `13,729` edges, `208` communities) flagged seven questions covering three bridge types, 422 isolated symbols, and three low-cohesion communities. Code inspection separates intentional DAG Spine Types (`FormaIR`, `SurfaceError`, `CausalToken`) and AST Variant Leaves (`Json`, `Table`, `Pkce`) from real file bloat. This specification keeps spine types intact and splits `crates/surfaces/web/src/router.rs` (`1,281` lines) into `router/`. It splits `crates/surfaces/web/src/tests.rs` (`2,225` lines) into `tests/mod.rs` plus two cohesive test files. It extracts `PartitionRollover` from `crates/bin/dba-ops/src/partition.rs` (`1,302` lines) into `partition_exec.rs` (`581` lines). It also moves shared SSE router helpers into non-globbed `foundation::sse_router` backed by pure `match_eviction_epoch()` (`saturating_add(1)`). The grill session produced no visual diagram.

## 2. Terms

Canonical vocabulary lives in [GLOSSARY.md](../../GLOSSARY.md).

| Term | Definition | Avoid |
|---|---|---|
| **DAG Spine Type** | A foundational contract type intentionally shared across crate layers in `archify.config.json` (`CausalToken`, `SurfaceError`, `FormaIR`). | god class, accidental coupling |
| **AST Variant Leaf** | A Rust enum variant extracted by tree-sitter as a degree-1 node linked only by a `case_of` edge to its parent enum. | dead code, undocumented orphan |
| **Cohesion-Split Module** | A private Rust submodule extracted to keep implementation files below the `1,500`-line cap without changing crate exports. | new crate, layer split |
| **SSE Eviction Classifier** | Pure `match_eviction_epoch()` helper in `foundation::sse_router` mapping `(principal_id, initial_epoch, recv_result)` to an eviction epoch with `saturating_add(1)`. | inline epoch math |

## 3. Why

The user requested an explanation, audit, and redesign plan for seven Graphify-found questions generated against the local SQL-enabled graph (`main/graphify-out/graph.json`, `4,980` nodes, commit `b5a54641`):

1. Why does `FormaIR` connect `Forma Codegen Rust` to 12 other communities? (`0.035` betweenness)
2. What connects `Json`, `Table`, and `Pkce` to the rest of the system? (`422` weakly-connected nodes)
3. Should `Web Surface Router` be split into smaller modules? (`0.046` cohesion)
4. Why does `SurfaceError` connect `Web Surface Tests` to 19 other communities? (`0.032` betweenness)
5. Should `Web Surface Tests` be split into smaller modules? (`0.051` cohesion)
6. Why does `CausalToken` connect `A2UI Surface Router` to 20 other communities? (`0.031` betweenness)
7. Should `DBA-Ops Partition` be split into smaller modules? (`0.048` cohesion)

The goal is to separate intentional architecture and AST noise from real maintainability pressure before editing Rust code.

## 4. Locked Decisions

### 4.1. Scope of Code Refactoring (Initial Grill Q1)

**Decision: Option B** — Split the three flagged modules (`web/router.rs`, `web/tests.rs`, `dba-ops/partition.rs`) and extract shared SSE backfill and eviction helpers from `web`, `a2ui`, and `http` into `pgaaf_foundation`.

| Option | User experience | Technical correctness | Risk | Cost |
|---|---|---|---|---|
| A: Split only the 3 bloated modules | good | good | good | good |
| **B: Split the 3 bloated modules and extract shared SSE helpers** | good | good | mixed | good |
| C: Broad refactor including `foundation/src/lib.rs` and `dba-ops/src/inspect.rs` | mixed | good | poor | mixed |
| D: Document audit findings only with zero Rust code changes | mixed | mixed | good | good |

**Rationale:** Option B fixes `1,500`-line headroom in all three flagged files and deletes triple-duplicated SSE policy-epoch eviction logic without changing the Axiom Core DAG. Its weakest axis is **risk**: changing shared SSE helpers affects three surface crates and requires conformance verification. Option A kept the triple-duplicated eviction logic. Option C widened blast radius across eight surface crates even though `foundation/src/lib.rs` has only `941` production lines (`372` test lines) and `dba-ops/src/inspect.rs` has `1,007` production lines (`390` test lines). Option D left `web/src/tests.rs` over the `1,500`-line cap.

### 4.2. Non-Globbed `foundation::sse_router` and Unified Eviction Classifier (Goldfish Resolve Q2)

**Decision: Option A** — Extract one pure `match_eviction_epoch()` helper (`saturating_add(1)`) used by `coalesce_event_stream`, `poll_pending_eviction()`, and `next_matching_eviction()`. Place shared SSE router items in an explicit non-globbed submodule `foundation::sse_router` (`pub mod sse_router;` in `crates/foundation/src/lib.rs`, never glob-re-exported) so the other five surface crates gain zero root exports.

| Option | User experience | Technical correctness | Risk | Cost |
|---|---|---|---|---|
| **A: `foundation::sse_router` (non-globbed) plus `match_eviction_epoch()`** | good | good | good | good |
| B: Add helpers to glob-re-exported `foundation::sse` | good | good | mixed | good |
| C: Keep `next_matching_eviction()` local in `web/router/sse.rs` | mixed | mixed | good | good |

**Rationale:** `crates/foundation/src/lib.rs:12` glob-re-exports `sse::*` into every surface crate. Putting router-specific helpers in non-globbed `foundation::sse_router` keeps root APIs clean across `cli`, `mcp`, `tui`, `rex`, and `desktop-slint`. One pure classifier deletes duplicate wildcard and `Lagged` branches across `web`, `a2ui`, `http`, and both `select!` loops inside `coalesce_event_stream`.

### 4.3. Shared SSE Items and Reuse of Existing `foundation` Symbols (Initial Q5, Goldfish Issues 1 and 2)

**Decision:** Reuse existing `pgaaf_foundation` symbols instead of duplicating them:

- Reuse `pub const DEFAULT_SSE_CONTRACT_ID: &str = "all"` from `crates/foundation/src/gateway_client.rs:6` (re-exported at root) and delete local `DEFAULT_EVENTS_CONTRACT` constants in `web` and `a2ui` plus the literal `"all"` in `http/src/router.rs:388`.
- Delegate `batch_max_event_id()` to `EventNotification::sse_event_id()` (`crates/foundation/src/sse.rs:44-48`) and compare events by `(tok.timeline_id, tok.lsn, outbox_seq)` rather than `outbox_seq` alone.
- Export `MAX_SSE_BACKFILL_EVENTS: u32 = 256`, `COALESCE_WINDOW: Duration = Duration::from_millis(50)`, `batch_max_event_id()`, `match_eviction_epoch()`, `poll_pending_eviction()`, and `next_matching_eviction()` from `foundation::sse_router`.
- Replace the hardcoded `Duration::from_millis(50)` in `crates/surfaces/http/src/router.rs:423` with `foundation::sse_router::COALESCE_WINDOW`.
- Normalize all eviction fallback math to `saturating_add(1)` (fixing unchecked `auth_epoch + 1` in `web/src/router.rs:791-825`) and add an `i64::MAX` unit test covering wildcard `nil` UUID and `Lagged` branches.

### 4.4. Separate Bug Ticket for Live `a2ui` Defects (Goldfish Resolve Q3)

**Decision: Option A** — Track both live `a2ui` defects in a separate child ticket under `S-1096`, document `2 * N_connections` broadcast fan-out under Risks, and keep `S-1097` a pure structural refactor.

| Option | User experience | Technical correctness | Risk | Cost |
|---|---|---|---|---|
| **A: Separate Linear bug ticket under `S-1096`, keep `S-1097` pure** | good | good | good | good |
| B: Fix both `a2ui` bugs inside `S-1097` | good | good | mixed | good |
| C: Defer with no ticket | mixed | poor | poor | good |

**Rationale:** Keeping behavioral fixes separate from `S-1097` keeps the refactor diff reviewable and easy to bisect. Both bugs (`a2ui/src/router.rs:480-496` dropping `evict_watch` before `execute_query` and `a2ui/src/router.rs:433-443` missing the `schema_prefix` filter) remain tracked immediately under `S-1096`.

## 5. Routine Choices

- **Q2/Q4 (initial) plus Goldfish Q4 (`web` layout):** Selected **Option A** (Goldfish resolve). Keep nested `crates/surfaces/web/src/router/` (`mod.rs`, `pages.rs`, `commands.rs`, `sse.rs`), keeping `build_web_router` and `WebSurfaceState` exports unchanged. Place `router_tests` (`router.rs:1203-1281`) into `router/commands.rs` and `router/sse.rs` so helpers remain private. Trim `crates/surfaces/web/src/tests/` to `mod.rs` plus two cohesive files (`http_pages_commands.rs`, `sse_events_conflicts.rs`). Update child imports from `use super::*` to `use crate::*` and `use super::common::*` (or shared fixtures in `tests/mod.rs`).
- **Q6 (`dba-ops/src/partition.rs` layout, Goldfish Issue 3):** Extract `PartitionRollover` (`partition.rs:682-1262`, `581` lines) into `crates/bin/dba-ops/src/partition_exec.rs` to match sibling `partition_tests.rs`. Leave `721` lines in `partition.rs`. Mount with `#[path = "partition_exec.rs"] mod partition_exec;` and `pub use partition_exec::PartitionRollover;`. Mark `err_connect_failed` and `err_query_failed` as `pub(super)`.
- **Q3 (governance artifacts):** Delivered four artifacts: this ADR with [GLOSSARY.md](../../GLOSSARY.md), EGM brief [0534-graphify-modularity-concepts-brief.md](../../build/egm_artefacts/0534-graphify-modularity-concepts-brief.md), resolve report [0534-goldfish-review-report.md](../../build/egm_artefacts/0534-goldfish-review-report.md), Linear map `S-1096` (`S-1097`–`S-1101`), and Unlazy [GATES.md](../../GATES.md).

## 6. Verified Facts

- **Audit baseline (local SQL-enabled graph, `main/graphify-out/graph.json`, commit `b5a54641`):** `4,980` nodes, `13,729` edges, `208` communities (`157` SQL AST nodes and `538` SQL edges across `13/13` `.sql` files).
- **Hosted MCP graph (`s-a-c/PGaAF`, commit `b5a54641`):** `4,233` nodes, `11,443` edges, `197` communities.
- **Gateway entry point:** `main()` in `crates/bin/gateway/src/main.rs:17-24` dispatches `worker` to `run_worker()`, `serve` to `run_serve()`, or default to `run_verify_schema()`.
- **DAG Spine Types:** `FormaIR` (`97` edges, `crates/forma/src/ir.rs`), `SurfaceError` (`153` edges, `crates/foundation/src/lib.rs`), and `CausalToken` (`85` edges, `crates/core-axioms/src/lib.rs`) are intentional cross-layer contracts allowed by `archify.config.json`.
- **AST Variant Leaves:** `Json` (`CliFormat::Json`), `Table` (`RepackTarget::Table`, `CliFormat::Table`, `OutputFormat::Table`), and `Pkce` (`AuthFlow::Pkce`) are degree-1 Rust enum variants linked by `case_of` edges.
- **File sizes on disk:**
  - `crates/surfaces/web/src/tests.rs`: `2,225` lines (exceeds `1,500`-line cap).
  - `crates/surfaces/web/src/router.rs`: `1,281` lines (`1,202` production lines plus `79` lines in `mod router_tests`).
  - `crates/bin/dba-ops/src/partition.rs`: `1,302` lines (`PartitionRollover` spans lines `682-1262`, `581` lines, leaving `721` lines).
  - `crates/foundation/src/lib.rs`: `1,313` lines (`941` production lines plus `372` test lines starting at line `942`).
  - `crates/bin/dba-ops/src/inspect.rs`: `1,397` lines (`1,007` production lines plus `390` test lines starting at line `1008`).
- **Actual SSE helper distribution:**
  - All three routers (`web`, `a2ui`, `http`): `MAX_SSE_BACKFILL_EVENTS = 256`, `batch_max_event_id()`, and `poll_*_eviction()`.
  - `web` and `a2ui` only: `COALESCE_WINDOW = 50ms` and `DEFAULT_EVENTS_CONTRACT = "all"`. `http/src/router.rs` hardcodes `Duration::from_millis(50)` at line `423` and literal `"all"` at line `388`.
  - Existing `pgaaf_foundation` symbols: `DEFAULT_SSE_CONTRACT_ID = "all"` (`crates/foundation/src/gateway_client.rs:6`) and `EventNotification::sse_event_id()` (`crates/foundation/src/sse.rs:44-48`).
  - Overflow discrepancy: `web/src/router.rs:791-825` uses unchecked `auth_epoch + 1`, whereas `a2ui`, `http`, and `foundation/src/sse.rs` use `saturating_add(1)`.

## 7. Risks

- **Double broadcast fan-out (`2 * N_connections`):** Each SSE stream in `web`, `a2ui`, and `http` calls `subscribe_policy_evictions()` twice (`evictions_rx` plus `evict_watch`), doubling receiver slots on the global broadcast channel and raising lag-induced revocation risk. Monitor lag counters before consolidating to a single receiver in a follow-up ticket.
- **Shared SSE eviction regression:** Updating `web`, `a2ui`, `http`, and `coalesce_event_stream` together could change subtle revocation behavior. Mitigate with full conformance tests plus an `i64::MAX` unit test covering wildcard and `Lagged` branches.
- **Module visibility drift during `router/` and `partition_exec.rs` splits:** Keep helper functions `pub(super)` inside `router/` and `partition.rs`. Only `crates/foundation/src/lib.rs` gains a new `pub mod sse_router;` declaration.
- **Out-of-scope file pressure:** `crates/conformance/tests/tier1_axioms.rs` (`2,303` lines), `crates/conformance/tests/m10_wave8_ux_sse_rex_kek.rs` (`1,702` lines), and `crates/forma/tests/upgrade_plan.rs` (`1,642` lines) also exceed `1,500` lines.

## 8. Deferred

- Splitting inline `mod tests` out of `crates/foundation/src/lib.rs` (`372` lines) and `crates/bin/dba-ops/src/inspect.rs` (`390` lines) — revisit if either nears `1,500` lines.
- Splitting oversized conformance test files (`tier1_axioms.rs`, `m10_wave8_ux_sse_rex_kek.rs`, `upgrade_plan.rs`).
- Consolidating `evictions_rx` and `evict_watch` into one broadcast receiver per SSE stream.
- Declarative Graphify triage filter deriving allowed DAG Spine Types from `archify.config.json` and excluding degree-1 `case_of` variant leaves at query time.

## 9. Open Threads

- **Initial grill Q1 thread (`how about b+c?`):** Explained that Option C already includes Option B and reported inline test line counts (`foundation/src/lib.rs`: `941` prod + `372` tests, `dba-ops/src/inspect.rs`: `1,007` prod + `390` tests). User accepted Option B.
- **Goldfish Resolve (11 findings):** All 8 `PROPOSE FIX` fixes applied and all 3 `ESCALATE` decisions answered `A` (`foundation::sse_router`, separate `a2ui` bug ticket, trimmed 2-file `web/tests/`). See [0534-goldfish-review-report.md](../../build/egm_artefacts/0534-goldfish-review-report.md).

## 10. Navigation

- Contents: [Architecture Documentation Contents](0501-contents.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
- Previous: [Milestone M10 Wave 8 Decisions](0532-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions.md)
- Related: [Axiom Core and Workspace DAG](0502-axiom-core-rejection-gate-and-workspace-dag.md), [Wave 2 Web UI](0541-m4-wave2-implementation-decisions.md), [Wave 3 A2UI](0519-m5-wave3-implementation-decisions.md)
