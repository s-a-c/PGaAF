---
type: decision
title: Stage 2 Architecture Grill Decisions
description: Locked PGaAF v3 architecture decisions from the Stage 2 grill-with-ui session covering kernel execution, seven surfaces, primitives, reactivity, auth, null safety, and Forma compilation.
tags: [research, decision, grill, postgresql, rust, architecture]
timestamp: 2026-12-13
provenance: mixed
status: draft
related: [docs/0301, docs/0302, docs/0304, docs/0307, docs/0308, docs/0311, docs/0313]
---

# Stage 2 Architecture Grill Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Execution Kernel Split (q1)](#41-execution-kernel-split-q1)
  - [4.2. Rust-Only vs Seven UI Surfaces Boundary (q2)](#42-rust-only-vs-seven-ui-surfaces-boundary-q2)
  - [4.3. Irreducible Contract Primitives (q3)](#43-irreducible-contract-primitives-q3)
  - [4.4. Reactivity Topology (q4)](#44-reactivity-topology-q4)
  - [4.5. Pooling, Isolation, and Dual-Principal Auth (q5)](#45-pooling-isolation-and-dual-principal-auth-q5)
  - [4.6. Null-Impossible and Algebraic Boundary (q6)](#46-null-impossible-and-algebraic-boundary-q6)
  - [4.7. Forma Native PG 19 Compilation Target (q8)](#47-forma-native-pg-19-compilation-target-q8)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)

</details>

---

## 1. Summary

This record locks all nine foundational architecture decisions (`q1` through `q9`) for PGaAF v3 after the Stage 1 adversarial audit of `PGaAF-v2-archive`. PGaAF v3 runs native Rust `Gather-Decide-Commit` crates inside one Cargo workspace over server-only PostgreSQL 19.0. It keeps four irreducible core primitives, two-plane native reactivity, Rust gateway pooling, and `FORCE ROW LEVEL SECURITY`. It also adopts pragmatic Null-Impossible domains, native PG 19 Forma compilation, and wire-contract projection across all seven surfaces.

```mermaid
---
title: Locked PGaAF v3 Architecture from Stage 2 Grill (q1-q9)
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
    FM["Forma Native PG 19 Compiler (q8=A)"] --> PG["PG 19.0 Kernel: FORCE RLS, NOT NULL Domains, 4 Primitives (q3=A, q6=A)"]
    ST["Native Rust Gather-Decide-Commit + Gateway Pooler + LISTEN/WAIT FOR LSN (q1=A, q4=A, q5=A)"] --> PG
    FN["Foundation Wire Contracts: discover_surface() (q2=A)"] --> ST
    W1["Wave 1: CLI + HTTP + Core MCP (q9=A)"] --> FN
    W2["Wave 2: Ratatui TUI + Web (q9=A)"] --> FN
    W3["Wave 3: Slint Desktop + A2UI + Rex (q9=A)"] --> FN
    TS["Local PG 19 TEMPLATE + SAVEPOINT Harness (q7=A)"] -. "Falsifies" .-> PG
```

Diagram summary: Locked decisions `q1` through `q9` converge on one Rust Cargo workspace over PostgreSQL 19.0, projecting four core primitives across three sequential surface rollout waves.

## 2. Terms

- **Axiom Core:** The minimal set of eight falsifiable PostgreSQL 19 and Rust invariants (`A1`–`A8`) governing every kernel and crate. Avoid: `CORE profile`, `v2 baseline`.
- **Rejection Gate:** The five-step mechanical gate that rejects any proposed capability outside the Axiom Core unless impossibility, minimality, falsifiability, and containment pass. Avoid: `soft guideline`, `optional rule`.
- **Model A WASM:** Compiling trusted first-party Forma, Strata, or Foundation Rust crates into `wasm32-wasip2` modules. Avoid: `Engine-Once WASM`, `first-party WASM`.
- **Model B WASM:** Sandboxed third-party runtime plugins executed under Wasmtime fuel and memory caps. Avoid: `ambient plugin`.
- **Null-Impossible Domain:** A PostgreSQL 19 `CREATE DOMAIN NOT NULL CHECK` paired with explicit column `NOT NULL` so `pg_attribute.attnotnull` stays true. Avoid: `nullable core column`.
- **FORCE ROW LEVEL SECURITY:** PostgreSQL table enforcement that applies row policies even to table owners and `SECURITY DEFINER` routines owned by `NOBYPASSRLS` roles. Avoid: `app-level tenancy check`.
- **WAIT FOR LSN:** PostgreSQL 19 top-level pre-snapshot statement guaranteeing causal Read-Your-Writes on standbys. Avoid: `sleep polling`, `LOCAL no-op`.

## 3. Why

Lock the nine foundational architecture decisions separating the minimal PG 19 and Rust axiom core from unproved v2 extensions. Complete this before EGM Goldfish review and Stage 3 Linear charting.

## 4. Locked Decisions

### 4.1. Execution Kernel Split (q1)

**Decision:** **Option A — Native Rust `Gather-Decide-Commit` plus PG 19 relational invariants and `SECURITY DEFINER` commit (delete `Model A WASM`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Native Rust Gather-Decide-Commit + PG 19 invariants** | good | good | mixed | good |
| B: PG 19 SQL/PLpgSQL-first (`BEGIN ATOMIC` + `plpgsql_check`) | mixed | good | good | good |
| C: Native Rust + Wasmtime for untrusted `Model B` plugins | mixed | good | mixed | poor |

- **Why A won (and weakest axis):** Native Rust `Decide` functions give algebraic `enum` types, offline property tests, and short PG 19 locks. PG 19 enforces every relational and `FORCE RLS` invariant. Its weakest axis is risk: Rust `Decide` logic and PG 19 commit preconditions can drift unless live PG 19 tests verify rollback paths.
- **Why B lost:** PL/pgSQL lacks real sum types, cannot run offline unit tests, and `plpgsql_check` cannot inspect dynamic `EXECUTE`.
- **Why C lost:** Paying Wasmtime and WIT overhead for `Model B` plugins fails the Rejection Gate until untrusted runtime plugins prove necessary.

### 4.2. Rust-Only vs Seven UI Surfaces Boundary (q2)

**Decision:** **Option A — Rust-only for all PGaAF-owned binaries and crates, emitting pure wire contracts for foreign hosts.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Rust-only owned binaries + pure wire contracts for foreign hosts** | mixed | good | good | good |
| B: Rust-only core + thin non-Rust adapters outside core workspace | good | mixed | poor | mixed |
| C: Strict zero-foreign-runtime policy dropping Web JS/WASM, Mobile A2UI, Rex Lua | poor | good | good | good |

- **Why A won (and weakest axis):** Every PGaAF-owned binary and crate (`CLI`, `Ratatui`, `Axum`, `rmcp`, `Slint`, Web) stays 100% Rust in one Cargo workspace. Foreign hosts (`MCP`, `A2UI`, `Rex`, browsers) consume pure wire contracts. Its weakest axis is UX: browser and mobile UX carry higher friction than native JS/Swift/Kotlin stacks.
- **Why B lost:** Reintroduces polyglot Bun, Node, or mobile toolchains into CI and maintenance.
- **Why C lost:** Violates the requirement to keep all seven UI surfaces in scope.

### 4.3. Irreducible Contract Primitives (q3)

**Decision:** **Option A — Four irreducible core primitives (`Command`, `Query`, `Event`, `Policy`), deriving `Resource`, `Task`, and `Schema & Error`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Four irreducible core primitives** | good | good | good | good |
| B: All seven first-class primitives (`ADR-057`) | good | mixed | mixed | poor |

- **Why A won:** Best or tied on every axis. `Resource` projects from a keyed `Query`, `Task` projects from a `Command` and `Event` state machine, and `Schema & Error` projects from `pg_catalog` plus `runtime.error_catalog`.
- **Why B lost:** Widens every core ABI and conformance fixture for MCP-specific constructs such as `runtime.handles` TTL tokens.

### 4.4. Reactivity Topology (q4)

**Decision:** **Option A — Two-plane core (`LISTEN/NOTIFY` Rust dispatcher plus top-level PG 19 `WAIT FOR LSN`), keeping Plane 2 outside core.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Two-plane PG 19 + Rust core** | mixed | good | good | good |
| B: Three-plane with `ElectricSQL` Shape Proxy in core | good | mixed | poor | poor |

- **Why A won (and weakest axis):** Two-plane reactivity keeps the stack 100% Rust and PG 19. It avoids logical-replication RLS bypasses and the unsolved `A13` watermark barrier. Its weakest axis is UX: clients refetch shapes on wakeup instead of keeping an offline local read cache.
- **Why B lost:** Pulls an Elixir daemon (`ElectricSQL`) and non-Rust sync stack into the minimal core before a consumer proves necessity.

### 4.5. Pooling, Isolation, and Dual-Principal Auth (q5)

**Decision:** **Option A — Rust gateway pooler (`deadpool-postgres`), dedicated Rust `LISTEN` dispatcher, PG 19 native `oauth`/`SYSTEM_USER` for direct CLI/TUI, and per-app DB in production.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Rust gateway pooler + native PG 19 oauth + per-app prod DB** | good | good | good | good |
| B: External `PgBouncer` + `pg_hosts.conf` SNI | mixed | good | mixed | mixed |
| C: Single shared PG 19 database with multi-tenant RLS | good | mixed | poor | good |

- **Why A won:** Best or tied on every axis. Deletes an external C daemon while preserving strict `session_user` pooled-vs-direct isolation and preventing noisy-neighbor vacuum contention in production.
- **Why B lost:** Adds external C daemon operations when Rust pooling satisfies the same transaction boundary.
- **Why C lost:** Exposes production apps to noisy-neighbor vacuum and lock contention.

### 4.6. Null-Impossible and Algebraic Boundary (q6)

**Decision:** **Option A — `NOT NULL` plus `CREATE DOMAIN` in PG 19 (allowing nullable expand-migration staging columns), native Rust `Option`/`Result`, zero 7-monad SDK, and `{is_some, value}` isolated to A2UI/Rex adapters.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pragmatic PG 19 domains + Rust Option/Result + adapter-local wire encoding** | good | good | good | good |
| B: Universal zero-`NULL` SQL + universal `{is_some, value}` + 7-monad Rust SDK | poor | mixed | mixed | poor |

- **Why A won:** Best or tied on every axis. Works cleanly with PG 19's planner, expand-and-contract migrations, and idiomatic Rust while isolating foreign null quirks to leaf adapters.
- **Why B lost:** Fights PostgreSQL composite-type rules, zero-downtime expand migrations, and missing Higher-Kinded Types in Rust.

### 4.7. Forma Native PG 19 Compilation Target (q8)

**Decision:** **Option A — Compile directly to native PG 19.0 SQL and delete `pg18_wasm_compatible` and v1 dual-emit.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Direct native PG 19.0 compilation** | good | good | good | good |
| B: Conservative PostgreSQL 18 SQL subset | mixed | mixed | mixed | mixed |

- **Why A won:** Best on every axis. Unlocks verified PG 19.0 features (`ON CONFLICT DO SELECT`, `base64url`, `error_on_null()`, `REPACK CONCURRENTLY`, `VIRTUAL` generated columns) while still excluding reverted Beta 4 features.
- **Why B lost:** Retains dead compatibility gates and 36% lowering overhead after `PGlite` excision.

## 5. Routine Choices

- **Local Fast Test Harness (`q7` -> A):** Use a local PG 19 server with a migrated `TEMPLATE` database and per-test `SAVEPOINT` rollbacks. Use separate databases only for concurrent or LSN tests.
- **Surface Rollout Waves (`q9` -> A):** Ship Wave 1 (`CLI`, `HTTP`, Core `MCP 2026-07-28`), Wave 2 (`Ratatui`, `Web`), and Wave 3 (`Slint`, `A2UI`, `Rex`). Keep `Atelier` and `B3ZL` as leaf consumers.

## 6. Verified Facts

- `PGaAF-v2-archive/dev` (`237b530`) is 68.3% TypeScript/JS, 18.0% Python, and 13.6% Rust with zero Rust PostgreSQL drivers across 40 `Cargo.toml` files ([0302-v2-archive-adversarial-audit.md](0302-v2-archive-adversarial-audit.md)).
- `PGaAF-v2-archive` live-verified `plpgsql_check v2.11.1`, `btree_gist 1.9`, `WITHOUT OVERLAPS`, `WAIT FOR LSN`, `ON CONFLICT DO SELECT`, and `base64url` on `postgres:19.0`, and excluded reverted Beta 4 features (`SQL/PGQ`, `FOR PORTION OF`, `MERGE/SPLIT PARTITIONS`, `pg_get_*_ddl()`) ([0307-pg19-server-only-relational-invariants.md](0307-pg19-server-only-relational-invariants.md)).

## 7. Risks

- **Rust `Decide` vs PG 19 commit drift (`q1`):** Mitigate with mandatory live PG 19 bypass and rollback conformance tests.
- **Browser and mobile surface friction (`q2`):** Mitigate by keeping wire contracts strictly decoupled from the Axiom Core and sequencing GUI surfaces into Waves 2 and 3.
- **PG 19.0 `pg_current_wal_insert_lsn()` page-boundary edge case:** Mitigate by defaulting to `synchronous_commit = on` for strict causal guarantees until PostgreSQL patches the edge case.

## 8. Deferred

- **Plane 2 Read-Shape Sync (`ElectricSQL` / client read cache):** Reopen only when a live consumer passes Gates 1–5 of the Rejection Gate. That proof must show two-plane reactivity cannot meet its SLA.
- **Untrusted third-party `Model B WASM` plugins:** Reopen only when multi-tenant runtime-uploaded imperative plugins pass the five-gate Rejection Gate.

## 9. Open Threads

None. The single thread on `q1` (comparing Option A vs Option B) resolved when the operator locked `q1 -> A`.
