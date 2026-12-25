---
type: architecture
title: Milestone M3 Wave 1 Implementation Seam Decisions
description: Ratified implementation seams for S-1010 covering pure-Rust MCP 2026-07-28, headless Ed25519 JWKS and TokenStore, the foundation SurfaceBackend seam, and LedgerDesk Wave 1 ops.
tags: [architecture, wave1, cli, http, openapi, mcp, oauth21, ledgerdesk, s-1010]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0501, docs/0502, docs/0507, docs/0508, docs/0511, docs/0516, docs/0538, docs/0598]
---

# Milestone M3 Wave 1 Implementation Seam Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Pure-Rust MCP 2026-07-28 Protocol Module (q1)](#41-pure-rust-mcp-2026-07-28-protocol-module-q1)
  - [4.2. Headless Ed25519 JWKS Verification and CLI TokenStore Seam (q2)](#42-headless-ed25519-jwks-verification-and-cli-tokenstore-seam-q2)
  - [4.3. Shared SurfaceBackend Seam Across Leaf Surface Crates (q3)](#43-shared-surfacebackend-seam-across-leaf-surface-crates-q3)
  - [4.4. LedgerDesk Wave 1 Forma Operations and Outbox Worker Placement (q4)](#44-ledgerdesk-wave-1-forma-operations-and-outbox-worker-placement-q4)
- [5. Verified Facts](#5-verified-facts)
- [6. Risks](#6-risks)
- [7. Deferred](#7-deferred)
- [8. Open Threads](#8-open-threads)
- [9. Navigation](#9-navigation)

</details>

---

## 1. Summary

This record locks four implementation seams (`q1` through `q4`) for Linear issue `S-1010` (Milestone `M3`). Every decision accepted Option `A` on `2026-12-14`. It specifies a lean pure-Rust MCP `2026-07-28` JSON-RPC 2.0 module in `crates/surfaces/mcp`. It defines local Ed25519 JWKS verification plus a pluggable CLI `TokenStore` for headless CI. It places a shared `SurfaceBackend` seam in `crates/foundation`, extends `forma/ledgerdesk` with `reserve_slot` and `get_work_item`, and hosts the `pgaaf_outbox_worker` loop inside `crates/bin/gateway`.

## 2. Terms

- **Leaf Surface Crate:** A replaceable surface adapter under `crates/surfaces/*` that carries zero database driver dependencies. Avoid: `adapter host`, `fat client`.
- **Core MCP Tier:** The default subset of authorized operations returned by `tools/list` within `<= 4,000` tokens, paired with `pgaaf_discover_tools` and `pgaaf_invoke_tool`. Avoid: `full tool dump`, `unbounded MCP catalog`.
- **Causal Token:** The `(timeline_id, lsn)` watermark (`<tli>:<lsn>`) returned after writes and attached to reads for Read-Your-Writes across transports. Avoid: `bare LSN`, `read timestamp`.
- **Seam:** The location where a module interface lives so behavior can vary without editing callers. Avoid: `boundary`.

## 3. Why

Spec `0511` locked Wave 1 wire contracts across OAuth 2.1, HTTP/OpenAPI 3.1, Core MCP `2026-07-28`, dynamic `clap` CLI, and `LedgerDesk`. Before coding `S-1010`, four implementation seams needed explicit choices to preserve Axiom `A7`, keep `deny.toml` clean, test OAuth 2.1 headlessly in CI, and avoid hand-written SQL drift.

## 4. Locked Decisions

### 4.1. Pure-Rust MCP 2026-07-28 Protocol Module (q1)

**Decision:** **Option A — Implement a lean pure-Rust MCP `2026-07-28` JSON-RPC 2.0 module inside `crates/surfaces/mcp` depending only on `pgaaf-foundation`, `serde`, `serde_json`, `tokio`, and `uuid`. Serve Streamable HTTP at `/v3/mcp` inside `crates/bin/gateway` and proxy `stdio` through `crates/bin/cli`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Lean pure-Rust JSON-RPC 2.0 MCP module in `crates/surfaces/mcp`** | good | good | good | good |
| B: Depend on external `rmcp` crate inside `crates/surfaces/mcp` | good | mixed | mixed | mixed |

- **Why A won:** Best on every axis. It costs nothing here. Owning the compact JSON-RPC 2.0 protocol module avoids external SDK churn, keeps `deny.toml` clean, and gives exact control over the `4,000`-token cap, `Mcp-Session-Id`, and `_meta["pgaaf.causalToken"]`.
- **Why B lost:** External MCP SDK releases can lag `2026-07-28` rules and pull unvetted transitive dependencies.

### 4.2. Headless Ed25519 JWKS Verification and CLI TokenStore Seam (q2)

**Decision:** **Option A — Verify EdDSA (`Ed25519`) JWTs locally in `crates/bin/gateway` against a cached `JwksCache` (`<= 5m` TTL). Place CLI token storage behind a `TokenStore` trait with an ephemeral in-memory CI adapter and zero plaintext files on disk. Run an in-process Ed25519 JWKS mock IdP in `crates/conformance`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Local Ed25519 JWKS verifier + `TokenStore` trait + in-process CI mock IdP** | good | good | good | good |
| B: Containerized OIDC IdP (Dex or Keycloak) inside `docker-compose.yml` | mixed | good | mixed | poor |

- **Why A won:** Best on every axis. It costs nothing here. An in-process ephemeral Ed25519 JWKS server verifies real signatures, claim bindings, `RFC 9728` metadata, and `policy_epoch` eviction with zero container overhead.
- **Why B lost:** Running an external IdP container slows every Tier 1 and Tier 2 CI cycle and adds operational fragility.

### 4.3. Shared SurfaceBackend Seam Across Leaf Surface Crates (q3)

**Decision:** **Option A — Define a shared async `SurfaceBackend` trait in `crates/foundation`. Make `crates/surfaces/http`, `crates/surfaces/mcp`, and `crates/surfaces/cli` deep testable modules over that seam, and supply the live PG 19 `strata` adapter in `crates/bin/gateway`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Shared `SurfaceBackend` seam in `crates/foundation` + deep surface crates** | good | good | good | good |
| B: Implement HTTP, MCP, and CLI directly inside `crates/bin/*` | mixed | mixed | poor | good |

- **Why A won:** Best on every axis. It costs nothing here. One `SurfaceBackend` seam lets every surface crate run unit tests against an in-memory fake. It also plugs directly into the live PG 19 gateway with zero PG drivers across Axiom `A7`.
- **Why B lost:** Collapsing protocol logic into binaries leaves surface crates as shallow pass-throughs that fail the deletion test.

### 4.4. LedgerDesk Wave 1 Forma Operations and Outbox Worker Placement (q4)

**Decision:** **Option A — Model `desk.reserve_slot`, `desk.get_work_item`, and `desk_viewer`/`desk_operator` roles directly inside `forma/ledgerdesk`. Host the `pgaaf_outbox_worker` FIFO dispatcher inside `crates/bin/gateway`. Probe PG 19.0 `WAIT FOR LSN` `MODE 'standby_replay'` live, and execute `S-1010` on branch `s1010_wave1_surfaces`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Single-source `forma/ledgerdesk` ops + `gateway` worker mode + branch `s1010_wave1_surfaces`** | good | good | good | good |
| B: Hand-write new SQL outside `FormaIR` and add an 18th binary crate | mixed | mixed | poor | mixed |

- **Why A won:** Best on every axis. It costs nothing here. Keeping every `LedgerDesk` operation inside `forma/ledgerdesk` preserves zero-drift single-source compilation, and hosting the worker mode in `crates/bin/gateway` preserves the 17-crate workspace DAG.
- **Why B lost:** Hand-written SQL breaks `forma check --drift`, and an 18th crate alters the verified workspace topology.

## 5. Verified Facts

- Branch `main` is at `a0a679e` with all 8 Milestone `M2` gates verified on live two-node PostgreSQL 19.0.
- `crates/surfaces/{cli,http,mcp}` and `crates/bin/cli` currently hold zero PostgreSQL driver dependencies under `static_dag_and_purity`.

## 6. Risks

- **HTTP client TLS crate licenses:** Adding `reqwest` with native or `ring` TLS features can pull transitive licenses outside `deny.toml`. Mitigation: disable default features on `reqwest`, avoid `ring` for local HTTP transport, and audit `Cargo.lock` licenses immediately.

## 7. Deferred

- **Wave 2 and Wave 3 surfaces (`S-1011`, `S-1012`):** Remain scoped to Milestones `M4` and `M5` after `S-1010` passes all seven live PG 19 verifications.

## 8. Open Threads

None.

## 9. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Milestone M2 Forma Implementation Seam Decisions](0516-m2-forma-implementation-decisions.md)
- Next: [Milestone M4 Wave 2 Implementation Seam Decisions](0541-m4-wave2-implementation-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
