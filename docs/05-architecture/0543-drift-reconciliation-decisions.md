---
description: Ratified reconciliation decisions resolving all 13 spec-vs-code drift clusters identified in build/egm_artefacts/2026-12-15_DRIFT_REPORT.md.
provenance: mixed
related: [docs/0501, docs/0502, docs/0504, docs/0507, docs/0508, docs/0511, docs/0513, docs/0514, docs/0516, docs/0517, docs/0519, docs/0538, docs/0541, docs/0598]
status: ratified
tags: [architecture, drift, reconciliation, tls, dag, cli, dba-ops, documentation]
timestamp: 2026-12-15
title: PGaAF v3 Architecture Drift Reconciliation Decisions
type: architecture
---

# PGaAF v3 Architecture Drift Reconciliation Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Pure-Rust TLS and mTLS in crates/strata (Q1)](#41-pure-rust-tls-and-mtls-in-cratesstrata-q1)
  - [4.2. Strict Foundation-Only Surface Edges and Allowlist Check (Q2)](#42-strict-foundation-only-surface-edges-and-allowlist-check-q2)
  - [4.3. Wave 1 Wire Fixes and Deferred Auth Scope (Q3)](#43-wave-1-wire-fixes-and-deferred-auth-scope-q3)
  - [4.4. Partition Maintenance Command and PG 19 Spec Alignment (Q4)](#44-partition-maintenance-command-and-pg-19-spec-alignment-q4)
  - [4.5. Direct Back-Port of 0538-0519 into 0502-0514 and Index Sync (Q5)](#45-direct-back-port-of-0538-0519-into-0502-0514-and-index-sync-q5)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This record locks six reconciliation decisions (`q1` through `q6`) resolving all 13 spec-vs-code drift clusters audited in `build/egm_artefacts/2026-12-15_DRIFT_REPORT.md`. On `2026-12-15`, the operator accepted Option `A` for `q1`, `q2`, `q4`, `q5`, and `q6`, and Option `C` for `q3`. Code fixes wire pure-Rust `tokio-postgres-rustls` TLS/mTLS in `crates/strata`, enforce strict `pgaaf-foundation`-only edges across all eight surface crates, add `--after-token`/`--no-causal`, `202` task responses, and `surface refresh`, and add `dba-ops idempotency ensure-partitions`. Documentation fixes back-port all ratified `0538`–`0519` changes into `0502`–`0514`, fix `0519` inaccuracies, restore missing `Next` navigation links, and update `0598-index.md`.

## 2. Terms

- **Normative Baseline:** An early ratified specification (`0502`, `0504`, `0507`, `0508`, `0511`, `0513`, `0514`) that defines target invariants and wire contracts. Avoid: `old doc`, `legacy spec`.
- **Implementation Seam Record:** A milestone decision doc (`0538`–`0519`) that locks concrete implementation adaptations against live PG 19 and workspace constraints. Avoid: `patch note`, `override memo`.

## 3. Why

An EGM drift audit across all 14 files in `docs/05-architecture/` found 1 clean file (`0501-contents.md`) and 13 files with verified drift against the live workspace. The drift included real runtime gaps (`NoTls` in `crates/strata`, missing `dba-ops` partition maintenance, unguarded `A7` direct `pgaaf-core-axioms` edges, and minor HTTP/CLI wire mismatches) plus stale Normative Baseline documents superseded by `0538`–`0519`. Locking `q1`–`q6` establishes one unambiguous reconciliation plan before editing code or documentation.

## 4. Locked Decisions

### 4.1. Pure-Rust TLS and mTLS in crates/strata (Q1)

**Decision:** **Option A — Wire pure-Rust TLS/mTLS (`tokio-postgres-rustls` + `rustls`) in `crates/strata` now, keeping `NoTls` only for loopback harnesses.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Wire `tokio-postgres-rustls` + `rustls` in `crates/strata` now (loopback `NoTls` only)** | good | good | mixed | good |
| B: Reject non-loopback DSNs at runtime and file a Linear issue for mTLS | mixed | mixed | good | good |
| C: Relax `0502` and `0504` to make `NoTls` the baseline | good | poor | poor | good |

- **Why A won (and weakest axis):** Wiring `tokio-postgres-rustls` closes a real security gap while keeping zero C `libpq` dependencies (`A8`) and satisfying `0502` and `0504` verbatim. Its weakest axis is risk: adding `rustls` requires checking transitive crypto crate licenses against `deny.toml`.
- **Why B lost:** Deferring TLS leaves non-loopback deployments unusable despite `check_dsn_tls` claiming `sslmode=verify-full` enforcement.
- **Why C lost:** Weakening `0502` `A2` and `0504` §4.6 sacrifices transport authentication and `SYSTEM_USER` mTLS bindings.

### 4.2. Strict Foundation-Only Surface Edges and Allowlist Check (Q2)

**Decision:** **Option A — Re-export needed `core-axioms` types through `pgaaf-foundation`, remove direct `pgaaf-core-axioms` edges from all 7 surface crates, and add the exact-edge allowlist check to `static_dag_and_purity.rs`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Re-export through `pgaaf-foundation`, remove direct surface edges, enforce allowlist** | good | good | good | good |
| B: Update `0502`, `0513`, and `0517` to permit direct `pgaaf-core-axioms` edges | good | mixed | mixed | good |

- **Why A won:** Best on every axis. It costs nothing here. `crates/surfaces/rex` already proves a surface crate needs only `pgaaf-foundation`. Re-exporting the shared wire types from `pgaaf-foundation` removes 7 direct `Cargo.toml` dependencies and enforces the exact `A7` seam mechanically.
- **Why B lost:** Weakens the `A7` single-seam rule in `0502` §6.1 and `0513` §2.1 without technical necessity.

### 4.3. Wave 1 Wire Fixes and Deferred Auth Scope (Q3)

**Decision:** **Option C — Fix quick wire mismatches now (`--after-token`/`--no-causal`, `202` for `is_task`, `surface refresh`) and defer OAuth interactive flows, OS keychain, dynamic `<schema> <proc>` subcommands, and MCP Tasks to Linear.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| A: Update `0511` to match `0517` as-is and defer all gaps to Linear | good | good | mixed | good |
| B: Implement all missing `0511` CLI auth, dynamic clap, `202`, and MCP Tasks now | good | good | mixed | poor |
| **C: Fix quick wire mismatches now and defer interactive auth, keychain, and MCP Tasks** | good | good | good | mixed |

- **Why C won (and weakest axis):** Option C closes cheap HTTP and CLI wire mismatches immediately without blocking on an external IdP or OS keychain. Its weakest axis is cost: it requires small code edits across `crates/surfaces/http` and `crates/bin/cli` plus updating `0511` for deferred auth and MCP Tasks.
- **Why A lost:** Leaves trivial CLI flag (`--after-token`, `--no-causal`) and HTTP `202` task status mismatches unfixed.
- **Why B lost:** Blocks drift reconciliation on full interactive OAuth PKCE/Device flows, OS keychain integration, and MCP Tasks.

### 4.4. Partition Maintenance Command and PG 19 Spec Alignment (Q4)

**Decision:** **Option A — Implement `dba-ops idempotency ensure-partitions` now, and update `0502`/`0508` to match live PG 19 `WAIT FOR LSN` syntax, `foundation` SQLSTATE strings, and `WITHOUT OVERLAPS`-only Forma codegen.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Add `dba-ops idempotency ensure-partitions` now and align `0502`/`0508` to live PG 19** | good | good | good | good |
| B: Implement all four items in code (`dba-ops`, `MODE 'standby_replay'`, `PERIOD` FKs, `SqlState`) | good | good | mixed | poor |
| C: Make zero code changes and document all four as deferred | mixed | mixed | poor | good |

- **Why A won:** Best on every axis. It costs nothing here. `dba-ops` partition maintenance prevents runtime insert failures once the 15-day bootstrap window expires. Meanwhile, `WAIT FOR LSN` already passes Tier 2 live PG 19 tests, `foundation` resolves SQLSTATE strings cleanly, and no domain entity uses `FOREIGN KEY ... PERIOD` yet.
- **Why B lost:** Adds speculative `FOREIGN KEY ... PERIOD` codegen and a redundant `SqlState` wrapper with no active caller.
- **Why C lost:** Leaves `runtime.command_idempotency` without an operator partition-provisioning command after day 7.

### 4.5. Direct Back-Port of 0538-0519 into 0502-0514 and Index Sync (Q5)

**Decision:** **Option A — Back-port all ratified `0538`–`0519` changes directly into `0502`–`0514`, fix `0519` nits, add missing `Next` links, and update `0598-index.md`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Back-port `0538`–`0519` into `0502`–`0514`, fix `0519`, add `Next` links, sync `0598`** | good | good | mixed | mixed |
| B: Freeze `0502`–`0514` with amendment banners and fix only `0519`, `Next` links, and `0598` | mixed | good | good | good |
| C: Update only `0598-index.md` and `0519` | poor | mixed | mixed | good |

- **Why A won (and weakest axes):** Option A makes future `/egm-drift-report` runs on `docs/05-architecture/` clean and gives every reader one accurate normative spec per subject. Its weakest axes are risk and cost: updating 12 documents requires careful review to preserve historical rationale while updating normative DDL and Rust blocks.
- **Why B lost:** Forces every reader and agent to chase amendments across five separate milestone files.
- **Why C lost:** Leaves known contradictions across `0502`–`0541` unresolved.

## 5. Routine Choices

- **README retention scope (`q6` -> Option A):** Keep all 16 existing `README.md` files (recognizing `crates/forma` as a deep module) and update `0538` §4.1 to document the actual 16-file contract set. _(Amended 2026-12-21 via `build/egm_artefacts/2026-12-21_DRIFT_RESOLUTION_DECISIONS.md` `q7`: full-tree EGM `README.md` coverage — 58 project READMEs across implemented crates and `sql/`, `.egmignore` excluding `build/`, `docs/`, and `forma/dist/` — is now the ratified convention.)_

## 6. Verified Facts

- `build/egm_artefacts/2026-12-15_DRIFT_REPORT.md` audited all 14 Markdown files in `docs/05-architecture/` against live Rust, SQL, Forma, and CI files and passed `ste-lint.py --disable synonym-rotation` with zero violations.
- `crates/strata/src/lib.rs:112-132` checks DSNs for `sslmode=verify-full` but passes `NoTls` to `tokio_postgres::connect` and `deadpool_postgres::Manager::from_config`.
- Seven of eight surface manifests (`a2ui`, `cli`, `desktop-slint`, `http`, `mcp`, `tui`, `web`) depend directly on `pgaaf-core-axioms`, while `crates/surfaces/rex/Cargo.toml` depends only on `pgaaf-foundation`.
- `crates/bin/dba-ops/src/main.rs:25-39` implements `migrate apply`, `outbox replay`, `outbox skip`, `backfill`, and `repack`, with no idempotency partition command.
- `sql/kernel/02_runtime_schema.sql:510` returns `schema_version` `'3.2'`, seeds 20 rows in `runtime.error_catalog`, and uses `runtime.contract_task_bindings` plus `bucket_day` idempotency partitions.

## 7. Risks

- **`rustls` crypto provider licenses (`q1`):** Adding `tokio-postgres-rustls` pulls a crypto backend (`aws-lc-rs` or `ring`) that can trip `deny.toml` license checks. Mitigation: verify `cargo deny check --exclude pgaaf-surface-desktop-slint` and `cargo deny check --workspace` immediately after adding the dependency.
- **Documentation churn during back-port (`q5`):** Editing 12 specifications risks overwriting historical decision context. Mitigation: preserve original decision tables and append explicit reconciliation notes where `0538`–`0543` updated normative DDL or Rust blocks.

## 8. Deferred

- **OAuth 2.1 interactive PKCE/Device/M2M login and OS `keyring` storage (`q3`):** Reopen when integrating an external interactive IdP. Track in a post-M5 Linear issue.
- **Dynamic `clap` `<schema> <proc>` subcommands (`q3`):** Reopen when interactive CLI ergonomics require generated subcommands beyond `pgaaf run <contract_id>`. Track in Linear.
- **MCP Tasks protocol methods (`q3`):** Reopen when MCP hosts require long-running task polling endpoints beyond `tools/call` and `resources/read`. Track in Linear.
- **`FOREIGN KEY ... PERIOD` Forma codegen (`q4`):** Reopen when a domain model introduces temporal foreign-key relationships.

## 9. Open Threads

None. All six decisions (`q1`–`q6`) settled cleanly.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Milestone M5 Wave 3 Implementation Seam Decisions](0519-m5-wave3-implementation-decisions.md)
- Next: [Post-M5 Backlog Wave Design Decisions (S-1015 to S-1018)](0544-post-m5-backlog-wave-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
