---
description: Locked design seam decisions for the Post-M5 Backlog Wave covering S-1015 OAuth CLI auth, S-1016 dynamic clap, S-1017 MCP Tasks, and S-1018 Forma PERIOD FKs.
provenance: mixed
related: [docs/0501, docs/0508, docs/0511, docs/0517, docs/0520, docs/0598]
status: ratified
tags: [architecture, oauth21, cli, mcp, forma, temporal, post-m5, s-1015, s-1016, s-1017, s-1018]
timestamp: 2026-12-15
title: Post-M5 Backlog Wave Design Decisions (S-1015 to S-1018)
type: architecture
---

# Post-M5 Backlog Wave Design Decisions (S-1015 to S-1018)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. OS Keyring TokenStore Seam and OAuth 2.1 Discovery (Q1 — S-1015)](#41-os-keyring-tokenstore-seam-and-oauth-21-discovery-q1--s-1015)
  - [4.2. Dynamic Nested Clap Subcommands and Stale-Cache Refresh (Q2 — S-1016)](#42-dynamic-nested-clap-subcommands-and-stale-cache-refresh-q2--s-1016)
  - [4.3. MCP 2026-07-28 Tasks Orchestration in McpServer (Q3 — S-1017)](#43-mcp-2026-07-28-tasks-orchestration-in-mcpserver-q3--s-1017)
  - [4.4. Forma TemporalForeignKey IR Shape and Live PG 19 Fixture (Q4 — S-1018)](#44-forma-temporalforeignkey-ir-shape-and-live-pg-19-fixture-q4--s-1018)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This document locks four design decisions (`q1` through `q4`) for the Post-M5 Backlog Wave (`S-1015`, `S-1016`, `S-1017`, `S-1018`). On `2026-12-15`, the operator accepted Option `A` on all four questions. `crates/bin/cli` adds `KeyringTokenStore`, OAuth 2.1 login flows (PKCE `S256`, Device Code `RFC 8628`, Client Credentials), `pgaaf config` profiles, and nested dynamic `<schema> <proc>` `clap` subcommands from `surface.json`. `crates/surfaces/mcp` adds MCP `2026-07-28` Tasks orchestration in `McpServer` memory with `policy_epoch` eviction. `crates/forma` adds optional `temporal_foreign_keys` (`FOREIGN KEY ... PERIOD`) codegen without altering the `LedgerDesk` `FORMA_IR_SHA256` digest.

## 2. Terms

- **TokenStore:** The pluggable CLI credential seam in `crates/surfaces/cli` that stores OAuth tokens without plaintext files on disk. Avoid: `token file`, `credential cache`.
- **McpTask (`McpTaskStatus` / `McpTaskRecord`):** An MCP `2026-07-28` asynchronous task handle (`pub enum McpTaskStatus`, `pub(crate) struct McpTaskRecord` in `crates/surfaces/mcp/src/types.rs`) exposed by `McpServer` for operations marked `is_task = true`. Avoid: `background job`, `worker queue`.
- **TemporalForeignKey:** A `FormaIR` entity constraint emitting a PostgreSQL 19 `FOREIGN KEY (..., PERIOD <range_col>) REFERENCES ... (..., PERIOD <ref_range_col>)` temporal referential check. Avoid: `range join`, `soft period link`.

## 3. Why

Commit `8c6296c` closed all original `M0`–`M5` milestones and reconciled `docs/05-architecture/` drift (`0520`). Four capabilities deferred in `0520` §8 became Linear Backlog issues `S-1015` through `S-1018`. Before editing workspace code, this interview locked the module seams, license boundaries, and test strategies for all four issues.

## 4. Locked Decisions

### 4.1. OS Keyring TokenStore Seam and OAuth 2.1 Discovery (Q1 — S-1015)

**Decision:** **Option A — Keep `TokenStore` pure in `crates/surfaces/cli` and add `KeyringTokenStore` in `crates/bin/cli` with `--no-keyring` and `PGAAF_OAUTH_BEARER` fallback. Store non-secret profile metadata in `config.json`. Auto-discover IdP endpoints via `RFC 9728` with explicit flag overrides.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pure `TokenStore` in surface, `KeyringTokenStore` in `bin/cli`, RFC 9728 discovery** | good | good | mixed | good |
| B: Mandatory `keyring` in `crates/surfaces/cli` with manual OAuth URL flags | mixed | mixed | poor | good |
| C: `MemoryTokenStore` only plus encrypted local token file under `state_dir` | mixed | poor | poor | good |

- **Why A won (and weakest axis):** Placing `KeyringTokenStore` in `crates/bin/cli` keeps `crates/surfaces/cli` free of OS keychain dependencies and easy to test with `MemoryTokenStore`. Auto-discovering OAuth metadata from the gateway `RFC 9728` endpoint removes login friction while explicit flags keep tests deterministic. Its weakest axis is risk because the `keyring` crate pulls platform-native dependencies whose licenses must pass `deny.toml`.
- **Why B lost:** Making OS keychain a mandatory dependency in `crates/surfaces/cli` bloats the surface crate and degrades headless testability.
- **Why C lost:** Storing tokens on disk contradicts `0511` §6.1 and `S-1015`.

### 4.2. Dynamic Nested Clap Subcommands and Stale-Cache Refresh (Q2 — S-1016)

**Decision:** **Option A — Merge nested `<schema>` -> `<proc>` subcommands (with kebab-case aliases and `--input -`) directly onto `Cli::command()` at startup from `surface.json`, reserve static names (`auth`, `config`, `surface`, `run`, `mcp`, `tui`, `rex`), and auto-refresh `surface.json` once on `404` or `P0004`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Merge nested `<schema>` -> `<proc>` onto root `Command`, reserve static names, auto-refresh** | good | good | good | good |
| B: Static `Cli::parse()` with `external_subcommand` fallback parser | mixed | good | good | good |

- **Why A won:** Best on every axis. Merging nested subcommands onto the root `clap::Command` surfaces discovered operations in top-level `pgaaf --help` with typed flags and kebab-case aliases. Reserving static bootstrap names prevents collisions, and a single retry after refreshing `surface.json` handles stale caches cleanly.
- **Why B lost:** External subcommands stay hidden from top-level `pgaaf --help` output.

### 4.3. MCP 2026-07-28 Tasks Orchestration in McpServer (Q3 — S-1017)

**Decision:** **Option A — Manage `McpTaskRecord` / `McpTaskStatus` state (`crates/surfaces/mcp/src/types.rs`) in gateway-scoped `McpServer` memory keyed by `(tenant_id, app_instance_id, principal_id)`. Execute commands via `SurfaceBackend::execute_command` in background Tokio tasks, evict on `policy_epoch` bump, and keep PG kernel DDL unchanged.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Gateway-scoped `McpServer` task registry with `policy_epoch` eviction** | good | good | mixed | good |
| B: New `SurfaceBackend` task methods backed by a `runtime.mcp_tasks` PG table | good | good | mixed | mixed |

- **Why A won (and weakest axis):** `McpServer` already owns `McpSession` state with `policy_epoch` eviction. Each task-enabled command persists its receipt and outbox intent in PostgreSQL via `SurfaceBackend::execute_command`. Keeping `McpTask` orchestration inside `McpServer` avoids a new SQL table and keeps `SurfaceBackend` minimal. Its weakest axis is risk because in-flight task handles do not survive a gateway process restart, although idempotency keys still protect command execution.
- **Why B lost:** Adding a new PostgreSQL table increases migration and Rejection Gate scope without a multi-process task-polling requirement.

### 4.4. Forma TemporalForeignKey IR Shape and Live PG 19 Fixture (Q4 — S-1018)

**Decision:** **Option A — Add optional `temporal_foreign_keys: Vec<TemporalForeignKeyDef>` to `EntityDef` with `skip_serializing_if = "Vec::is_empty"` to preserve `LedgerDesk` `FORMA_IR_SHA256`. Validate target `temporal_key` in `FormaIR::validate` and prove live PG 19 enforcement in a rolled-back conformance transaction.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Optional `temporal_foreign_keys` with `skip_serializing_if` and isolated PG 19 fixture** | good | good | good | good |
| B: Add a temporal child entity directly into `forma/ledgerdesk/forma.toml` | mixed | good | mixed | mixed |

- **Why A won:** Best on every axis. Skipping empty `temporal_foreign_keys` during serialization keeps the ratified `LedgerDesk` `FORMA_IR_SHA256` and generated SQL/Rust artifacts unchanged while proving live PostgreSQL 19 `FOREIGN KEY ... PERIOD` enforcement in Tier 1 conformance.
- **Why B lost:** Mutating `LedgerDesk` adds unneeded schema churn to the ratified reference domain.

## 5. Routine Choices

None. All four questions carried durable architectural seam decisions.

## 6. Verified Facts

- `crates/surfaces/cli/src/lib.rs` defines `TokenStore`, `MemoryTokenStore`, `CausalTokenCache`, and `build_dynamic_cli`.
- `crates/surfaces/mcp/src/types.rs` (split from `lib.rs` in `0524` Q4) emits `execution: { taskSupport: "optional" }` for `is_task = true` operations and defines `McpSession`, `McpTaskStatus`, and `McpTaskRecord` with `policy_epoch` eviction in `McpServer`.
- `crates/forma/src/ir.rs` serializes `FormaIR` deterministically into `FORMA_IR_SHA256`, verified by `crates/conformance/tests/static_dag_and_purity.rs`.
- Local PostgreSQL 19 (`127.0.0.1:5432`) and `cargo-deny` are available for Tier 1 verification.

## 7. Risks

- **`keyring` crate transitive licenses (`q1`):** Verify `cargo deny check --exclude pgaaf-surface-desktop-slint` and `cargo deny check --workspace` immediately after adding `keyring` to `crates/bin/cli`.
- **In-memory `McpTask` restart loss (`q3`):** Clients polling a task after a gateway restart receive `-32602` / task-not-found and can safely retry with the same `Idempotency-Key`.

## 8. Deferred

None. All four Backlog issues (`S-1015`–`S-1018`) enter implementation immediately.

## 9. Open Threads

None.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [PGaAF v3 Architecture Drift Reconciliation Decisions](0520-drift-reconciliation-decisions.md)
- Next: [Wave 4 First-Party Consumer Apps Design Decisions (Atelier and B3ZL)](0522-wave4-atelier-b3zl-design-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
