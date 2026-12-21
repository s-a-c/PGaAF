---
description: Ratified S-1012 decisions for schema 3.2 discovery, A2UI gateway mounting, Rex env scrubbing, Slint Skia defaults, and desktop client structure.
provenance: mixed
related: [docs/0501, docs/0502, docs/0322, docs/0518, docs/0598]
status: ratified
tags: [architecture, wave3, slint, a2ui, rex, wire-contracts, s-1012]
timestamp: 2026-12-15
title: Milestone M5 Wave 3 Implementation Seam Decisions
type: architecture
---

# Milestone M5 Wave 3 Implementation Seam Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Wave 3 Surface Visibility and Schema 3.2 Discovery (Q1)](#41-wave-3-surface-visibility-and-schema-32-discovery-q1)
  - [4.2. A2UI V1.0 Deep-Module Gateway Router (Q2)](#42-a2ui-v10-deep-module-gateway-router-q2)
  - [4.3. Rex CLI Wiring and Pre-Runtime Env Scrubbing (Q3)](#43-rex-cli-wiring-and-pre-runtime-env-scrubbing-q3)
  - [4.4. Slint Unconditional Skia Renderer and License Isolation (Q4)](#44-slint-unconditional-skia-renderer-and-license-isolation-q4)
  - [4.5. Self-Contained Desktop-Slint Client and Binary Target (Q5)](#45-self-contained-desktop-slint-client-and-binary-target-q5)
- [5. Verified Facts](#5-verified-facts)
- [6. Risks](#6-risks)
- [7. Deferred](#7-deferred)
- [8. Open Threads](#8-open-threads)
- [9. Navigation](#9-navigation)

</details>

---

## 1. Summary

This record locks five implementation seam decisions (`q1` through `q5`) for Linear issue `S-1012` (Milestone `M5`). On `2026-12-15`, the operator selected Option `A` for `q1`, `q2`, `q3`, and `q5`, and Option `B` for `q4`. It bridges [0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md](../03-research/0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md) into the live 17-crate workspace. It locks `surface_visibility` expansion with `schema_version` `'3.2'`, `build_a2ui_router(A2uiSurfaceState)` mounted in `crates/bin/gateway`, `pgaaf rex emit-lua` with audited pre-runtime `scrub_process_env()`, unconditional `renderer-skia` in `desktop-slint` and `gui-slint-lane`, and a self-contained `pgaaf-desktop` binary inside `crates/surfaces/desktop-slint`.

## 2. Terms

- **A2uiSurfaceState:** Deep-module state struct passed to `crates/surfaces/a2ui::build_a2ui_router` containing a `SurfaceBackend` and `BearerTokenVerifier`. Avoid: `a2ui context`, `emitter bag`.
- **RexSecretHygiene:** Startup token capture into `Zeroizing<String>` plus pre-runtime process-env scrub and `Command::env_remove` enforcement for `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and `PGPASSWORD`. Avoid: `env cleanup`, `token wrapper`.

## 3. Why

Auditing `0322` against the live repository after Wave 2 (`4130da5`) exposed five concrete seams. `work_item.toml` omitted `"desktop-slint"`, `"a2ui"`, and `"rex"` from `surface_visibility`. `crates/surfaces/a2ui` needed a gateway mount decision matching Wave 2's deep-module pattern. Rust 2024 makes `std::env::remove_var` unsafe, conflicting with `#![forbid(unsafe_code)]` in `crates/surfaces/rex`. Finally, `desktop-slint` needed an explicit renderer default (`renderer-skia` vs software) and client packaging boundary.

## 4. Locked Decisions

### 4.1. Wave 3 Surface Visibility and Schema 3.2 Discovery (Q1)

**Decision:** **Option A — Add `"desktop-slint"`, `"a2ui"`, and `"rex"` to `surface_visibility` in `forma/ledgerdesk/models/work_item.toml` and `sql/kernel/02_runtime_schema.sql`, bump `schema_version` to `'3.2'`, and regenerate `forma/dist/*` and `sql/kernel/03_ledgerdesk_reference.sql`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Add Wave 3 surfaces to `surface_visibility`, bump to `'3.2'`, regenerate Forma** | good | good | mixed | good |
| B: Leave `surface_visibility` at `'3.1'` and query `'all'` | good | poor | good | good |
| C: Use short SQL aliases `"desktop"`/`"slint"` while crate `surface_id()` stays `"desktop-slint"` | mixed | mixed | mixed | good |

- **Why A won (and weakest axis):** Matches crate `surface_id()` names verbatim, enforces per-surface discovery per `0322` §5, and keeps `Forma` as the single source of truth. Its weakest axis is risk: regenerating `forma/dist/*` updates `FORMA_IR_SHA256` and requires updating `3.1` assertions in `tier1_axioms` and `wave2_surfaces`.
- **Why B lost:** Weakens per-surface visibility filtering and diverges from `0322` §5 minor version `3.2`.
- **Why C lost:** Introduces a naming mismatch between SQL catalog rows and crate surface identifiers.

### 4.2. A2UI V1.0 Deep-Module Gateway Router (Q2)

**Decision:** **Option A — Implement `crates/surfaces/a2ui` as a deep module with a pure v1.0 frame codec/emitter. Mount `build_a2ui_router(A2uiSurfaceState)` in `crates/bin/gateway` for `/v3/a2ui/stream` SSE and `POST /v3/a2ui/action`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pure v1.0 codec/emitter + `build_a2ui_router(A2uiSurfaceState)` mounted in gateway** | good | good | good | good |
| B: Pure codec and golden-byte emitter library only, unmounted | mixed | mixed | good | good |
| C: Thin JSON formatter in `a2ui` with handlers in `crates/bin/gateway` | good | poor | mixed | good |

- **Why A won:** Best on every axis. It costs nothing here. Mirrors Wave 2's `build_web_router` seam, keeps `crates/surfaces/a2ui` testable via `tower::ServiceExt` with zero PG drivers (`A7`), and proves live A2UI streaming and `@call` execution in Tier 2.
- **Why B lost:** Leaves `pgaaf-surface-a2ui` unwired in `crates/bin/gateway`.
- **Why C lost:** Creates a shallow surface crate, conflicting with `0518` `q4`.

### 4.3. Rex CLI Wiring and Pre-Runtime Env Scrubbing (Q3)

**Decision:** **Option A — Wire `pgaaf rex emit-lua` and OSC 7501 hooks in `crates/bin/cli`, and enforce `Command::env_remove(...)` on every child command. Switch `crates/surfaces/rex` to `#![deny(unsafe_code)]` with one audited pre-runtime `scrub_process_env()` called before Tokio starts.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: CLI wiring + audited pre-runtime `scrub_process_env()` + `Command::env_remove`** | good | good | mixed | good |
| B: Keep `#![forbid(unsafe_code)]` workspace-wide using only `Command::env_remove` | good | mixed | good | good |
| C: Pure library only in `crates/surfaces/rex` with no CLI subcommand | poor | poor | good | good |

- **Why A won (and weakest axis):** Satisfies `0322` §4.1 verbatim for process-env removal and child-process isolation. It also wires `pgaaf rex emit-lua` into `crates/bin/cli`. Its weakest axis is risk: `scrub_process_env()` contains one localized `unsafe` block that MUST execute single-threaded before Tokio starts.
- **Why B lost:** Leaves `OSC7577_TOKEN` and `PGAAF_OAUTH_BEARER` readable inside the parent process environment.
- **Why C lost:** Omits the `0322` §4.2 `pgaaf rex emit-lua` operator command.

### 4.4. Slint Unconditional Skia Renderer and License Isolation (Q4)

**Decision:** **Option B — Enable `std`, `backend-winit`, `renderer-skia`, `renderer-software`, `accessibility`, and `compat-1-2` (with direct `skia-safe` `textlayout` unification) unconditionally in `crates/surfaces/desktop-slint` and `gui-slint-lane` CI, isolating all Slint licenses strictly via `[[licenses.exceptions]]` in `deny.toml`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| A: Default `backend-winit` + `renderer-software`, opt-in `skia` feature | good | good | good | good |
| **B: Unconditional `renderer-skia` in default features and `gui-slint-lane` CI** | good | good | mixed | poor |
| C: `renderer-software` and `i-slint-backend-testing` only, no `backend-winit` | poor | mixed | good | good |

- **Why B won (and weakest axis):** Matches `0322` §2.2 verbatim. The GPU-accelerated Skia renderer compiles and tests on every `gui-slint-lane` run rather than drifting behind an optional feature. Its weakest axis is cost: Skia C++ compilation adds build time in `gui-slint-lane`, while headless `a8-headless-ci` remains unaffected because `desktop-slint` stays excluded from `default-members`.
- **Why A lost:** Leaves `renderer-skia` unexercised by default in `gui-slint-lane`.
- **Why C lost:** Produces a non-runnable desktop crate without `backend-winit`.

### 4.5. Self-Contained Desktop-Slint Client and Binary Target (Q5)

**Decision:** **Option A — Keep `crates/surfaces/desktop-slint` self-contained outside `default-members` with `.slint` UI (including `AboutSlint`), pure `DesktopState`, async `DesktopClient` (wrapping `pgaaf_foundation::GatewayHttpClient` via `pgaaf-foundation`'s `http-client` feature with no direct `reqwest` dependency, handling HTTP/SSE + Bearer + `(TLI, LSN)`), `i-slint-backend-testing` mock-time tests, and an optional `pgaaf-desktop` binary target.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Self-contained `desktop-slint` with UI, `DesktopClient`, mock-time tests, and `pgaaf-desktop` bin** | good | good | good | good |
| B: Pure `.slint` UI and `DesktopState` callbacks only | mixed | mixed | good | good |
| C: Add a new 18th crate `crates/bin/desktop` outside `default-members` | good | poor | mixed | good |

- **Why A won:** Best on every axis. It costs nothing here. Preserves the exact 17-crate `0502` §6.3 workspace DAG while proving the gateway HTTP/SSE wire contract and `AboutSlint` attribution with zero PG drivers (`A7`).
- **Why B lost:** Leaves the Slint gateway HTTP/SSE wire contract untested.
- **Why C lost:** Breaks the locked 17-crate workspace DAG in `0502` §6.3.

## 5. Verified Facts

- `Cargo.toml` keeps `pgaaf-surface-a2ui` and `pgaaf-surface-rex` inside `default-members`, while excluding `pgaaf-surface-desktop-slint` (`A8`).
- `Cargo.lock` already includes `base64`, `sha2`, `zeroize`, `axum`, `reqwest`, and `futures-util`.
- `deny.toml` defines 14 `[[licenses.exceptions]]` entries across 11 Slint crates plus `clipboard-win`, `error-code`, and `libfuzzer-sys` without adding GPL or Slint licenses to global `[licenses] allow`.

## 6. Risks

- **Skia native build time (`q4`):** Unconditional `renderer-skia` requires C++/clang and Linux GUI headers in `gui-slint-lane`. Mitigation: isolate `desktop-slint` outside `default-members` so headless CI stays fast, and cache Skia build artifacts in CI.
- **Pre-runtime `scrub_process_env()` thread safety (`q3`):** Calling `std::env::remove_var` after spawning worker threads triggers Rust 2024 UB. Mitigation: call `scrub_process_env()` synchronously as the first statement of `crates/bin/cli/src/main.rs` before building the Tokio runtime (`fn main()`, not `#[tokio::main]`).

## 7. Deferred

None. All five `S-1012` implementation seams are locked for Milestone `M5` execution.

## 8. Open Threads

None.

## 9. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Milestone M4 Wave 2 Implementation Seam Decisions](0518-m4-wave2-implementation-decisions.md)
- Next: [PGaAF v3 Architecture Drift Reconciliation Decisions](0520-drift-reconciliation-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
