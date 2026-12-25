---
type: design
title: PGaAF v3 Archify Findings Resolution Design
description: Locked decisions for resolving all 34 Archify Rust findings via four subsystem slices, Linear Wayfinder mapping, CI gating, and Baseline Acceptance.
tags: [architecture, archify, refactoring, wayfinder, ci]
timestamp: 2026-12-16
provenance: agent
status: stable
related: [docs/0501, docs/0598, docs/agents/issue-tracker.md, GLOSSARY.md]
---

# PGaAF v3 Archify Findings Resolution Design

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Terms](#1-terms)
- [2. Why](#2-why)
- [3. Locked Decisions](#3-locked-decisions)
  - [3.1. Q1. Definition of "resolved" for the 34 findings](#31-q1-definition-of-resolved-for-the-34-findings)
  - [3.2. Q2. Linear tracker home and deliverable boundary](#32-q2-linear-tracker-home-and-deliverable-boundary)
  - [3.3. Q4. Subsystem slicing of the 9 warning refactors](#33-q4-subsystem-slicing-of-the-9-warning-refactors)
  - [3.4. Q5. Verification seams for zero behavior regression](#34-q5-verification-seams-for-zero-behavior-regression)
  - [3.5. Q6. CI enforcement policy for Archify code-analysis check](#35-q6-ci-enforcement-policy-for-archify-code-analysis-check)
- [4. Routine Choices](#4-routine-choices)
- [5. Verified Facts](#5-verified-facts)
- [6. Risks](#6-risks)
- [7. Deferred](#7-deferred)
- [8. Open Threads](#8-open-threads)
- [9. Navigation](#9-navigation)

</details>

---

This design resolves all 34 static Rust findings reported by Archify at commit `033dc8020f35571bdbf7e71e0229d468b8eb1e3a` (0 errors, 10 warnings, 24 info). It preserves the **Axiom Core** and avoids splitting clean SQL AST walkers. The effort decomposes 9 real complexity and file-size hotspots across four subsystem slices. It commits `archify.config.json` and `overlay-map.json` with a blocking CI `--fail-on warning` check. It records **Baseline Acceptance** for intentional structural signals, tracks decisions in Linear project `P-S-15`, and verifies behavior through existing Cargo test seams.

## 1. Terms

- **Axiom Core**: The eight falsifiable PostgreSQL 19 and Rust invariants (`A1`–`A8`) governing every kernel and workspace crate. _Avoid_: CORE profile, v2 baseline.
- **Leaf Surface Crate**: A replaceable surface adapter that depends only on `pgaaf-foundation` and carries zero PostgreSQL driver dependencies. _Avoid_: adapter host, fat client.
- **Composition Binary**: A runnable binary crate that connects **Leaf Surface Crates** and runtime libraries for deployment or operator tasks. _Avoid_: monolith, surface driver.
- **Baseline Acceptance**: A recorded Archify baseline entry with an explicit reason for an intentional structural signal that should not trigger code edits. _Avoid_: ignored warning, silenced lint.

## 2. Why

Archify analyzed 51 Rust source files across 22 Cargo library and binary targets and reported 34 findings: 0 errors, 10 warnings, and 24 info signals. Nine warnings identify real maintenance hotspots such as `crates/bin/cli/src/main.rs::async_main` (CC 94, 616 lines) and `crates/surfaces/tui/src/client.rs::run_interactive` (CC 70, nesting 7, 342 lines). Two more warnings flag large files: `crates/forma/src/codegen_sql.rs` (1,944 lines) and `crates/surfaces/mcp/src/lib.rs` (1,722 lines). Other signals represent intentional architecture (such as `pgaaf_foundation` at 62% reach across 21 other modules) or Rust-adapter defaults (such as `internal-leak` expecting `index.ts` instead of `src/lib.rs`). Without a disciplined triage map, a blanket cleanup risks churning clean AST match code or splitting intentional Axiom boundaries.

## 3. Locked Decisions

### 3.1. Q1. Definition of "resolved" for the 34 findings

**Decision:** **Option A.** Refactor the 9 real warning hotspots, ignore the false-positive `"coupling/internal-leak"` rule in `archify.config.json` (`"ignore": ["coupling/internal-leak"]`), and record **Baseline Acceptance** in `analysis-baseline.json` (`COUP-b489c54c6a81` for the intentional `pgaaf_foundation` `coupling/concentration` boundary).

| Option | User experience | Technical correctness | Risk | Cost |
|---|---|---|---|---|
| **A. Refactor 9 warning hotspots + config + Baseline Acceptance** | **good** | **good** | **mixed** | **good** |
| B. Refactor all 27 complexity and file-size findings below info thresholds | mixed | mixed | poor | poor |
| C. Refactor 9 warning hotspots only without config or baseline | mixed | mixed | mixed | good |

**Why alternatives lost:** Option B forces speculative splits of inherent SQL AST walkers (`walk_expr`, `walk_statement`, `is_bare_pg_type`) and flat CLI routers (`bin/dba-ops::main`, `bin/gateway::main`). Those splits add churn for synthetic metric gains. Option C leaves `pgaaf_foundation`, Rust `lib.rs` entry-file mismatches, and info signals unconfigured, which prevents a clean automated CI gate. Option A's weakest axis is risk: a committed baseline file can drift if CI does not enforce it on pull requests.

### 3.2. Q2. Linear tracker home and deliverable boundary

**Decision:** **Option A — Create a dedicated Wayfinder map (`wayfinder:map`) and child decision tickets in Linear `P-S-15`, then publish a `ready-for-agent` `/to-spec` issue and local Unlazy `GATES.md`.**

| Option | User experience | Technical correctness | Risk | Cost |
|---|---|---|---|---|
| **A. Dedicated Wayfinder map in Linear `P-S-15` + `/to-spec` + Unlazy `GATES.md`** | **good** | **good** | **good** | **good** |
| B. Attach child tickets to existing Wave 7 map `S-1028` in `P-S-15` | mixed | mixed | mixed | good |
| C. Keep map and spec local in `docs/` and `.unlazy/` only | good | poor | good | good |

**Why alternatives lost:** Option B mixes code-health refactoring decisions into Wave 7 failover and observability tickets (`S-1028`). Option C violates PGaAF's declared Linear-only tracker contract in `docs/agents/issue-tracker.md` (Team `S-a-c`, Initiative `I-2`). Option A is best on every axis and costs nothing extra here.

### 3.3. Q4. Subsystem slicing of the 9 warning refactors

**Decision:** **Option A.** Split the 9 warning refactors into four cohesive slices. The slices cover CLI and TUI handlers, Forma `codegen_sql` and `FormaIR::validate`, MCP/A2UI/conformance cleanup, and Archify config/baseline/CI.

| Option | User experience | Technical correctness | Risk | Cost |
|---|---|---|---|---|
| **A. Four cohesive subsystem slices** | **good** | **good** | **good** | **good** |
| B. Nine one-warning-per-ticket slices plus config and CI slice | mixed | good | good | poor |
| C. One single refactor PR across all 6 crates and CI | poor | mixed | poor | good |

**Why alternatives lost:** Option B creates ten-ticket coordination overhead for closely coupled edits inside the same crate (such as `cli::async_main` and `cli::run_contract`). Option C produces an oversized cross-crate diff that is hard to review and bisect. Option A aligns each slice to crate boundaries and is best on every axis.

### 3.4. Q5. Verification seams for zero behavior regression

**Decision:** **Option A — Reuse both existing Cargo test seams (`cargo test` for the 18 headless `default-members` plus `cargo test -p pgaaf-surface-desktop-slint`) plus `archify code-analysis check --language rust --config archify.config.json --baseline analysis-baseline.json --fail-on warning` as the single structural gate.**

| Option | User experience | Technical correctness | Risk | Cost |
|---|---|---|---|---|
| **A. Existing Cargo test seams + Archify `--fail-on warning` check** | **good** | **good** | **good** | **good** |
| B. Add new unit tests for every extracted internal helper function | mixed | mixed | mixed | poor |

**Why alternatives lost:** Option B tests internal implementation details and couples tests to private helper signatures. Option A verifies external behavior at the highest existing seams and uses Archify mechanically to confirm zero unbaselined warnings. Option A is best on every axis.

### 3.5. Q6. CI enforcement policy for Archify `code-analysis check`

**Decision:** **Option A.** Fail CI on any unbaselined error or warning (`--fail-on warning`) once the team resolves the 9 hotspots and commits the baseline.

| Option | User experience | Technical correctness | Risk | Cost |
|---|---|---|---|---|
| **A. Blocking CI gate (`--fail-on warning`) after cleanup** | **good** | **good** | **mixed** | **good** |
| B. Advisory CI job (`--fail-on never`) for one wave first | good | mixed | good | good |

**Why alternatives lost:** Option B allows new god-functions or layer boundary violations to merge silently during the advisory wave. Option A's weakest axis is risk: CI runners must cache or download Archify's locked Rust `syn` helper crates reliably. Network failures could otherwise cause transient job errors.

## 4. Routine Choices

- **Q3 (Archify config and overlay mapping):** Commit `archify.config.json` (declaring Axiom layer boundaries and `"ignore": ["coupling/internal-leak"]`) plus `overlay-map.json` for diagram alignment, and wire `archify code-analysis check` into CI (Option A).

## 5. Verified Facts

- Commit `033dc8020f35571bdbf7e71e0229d468b8eb1e3a` contains 19 workspace crates (18 headless `default-members` plus `pgaaf-surface-desktop-slint`).
- Archify Rust adapter (`rust-syn@2.0.119`) analyzed 51 Rust files across 22 Cargo library and binary targets with 45 directed edges. The run reported 0 parse errors, 0 error-level findings, 10 warnings, and 24 info findings.
- The 9 refactorable warning hotspots are:
  1. `crates/bin/cli/src/main.rs:366` (`async_main`, CC 94, 616 lines)
  2. `crates/bin/cli/src/main.rs:1019` (`run_contract`, CC 26, 132 lines)
  3. `crates/surfaces/tui/src/client.rs:476` (`client::run_interactive`, CC 70, nesting 7, 342 lines)
  4. `crates/surfaces/tui/src/ui.rs:390` (`ui::wrapped_line_count`, nesting 6, 55 lines)
  5. `crates/forma/src/codegen_sql.rs` (1,944 lines, threshold 1,500)
  6. `crates/forma/src/ir.rs:405` (`ir::FormaIR::validate`, CC 43, 216 lines)
  7. `crates/surfaces/mcp/src/lib.rs` (1,722 lines, threshold 1,500)
  8. `crates/surfaces/a2ui/src/regex.rs:104` (`regex::validate_portable_client_regex`, CC 28, 100 lines)
  9. `crates/conformance/src/harness.rs:293` (`harness::spawn_sse_reader`, nesting 6, 42 lines)
- The 10th warning is `pgaaf_foundation` concentration (62% reach, fan-in 11), which is the intentional Axiom-enforced **Leaf Surface Crate** boundary.
- The 24 info findings include 18 moderate complexity functions (CC 15–22 or nesting 5) and 1 shared kernel concentration (`pgaaf_core_axioms`, 100% reach). They also include 3 standard Rust intra-crate `mod` cycles (`conformance`, `foundation`, `rex`) and 2 `coupling/internal-leak` items (`forma`, `rex`) from Archify's default `index.*` rule.
- Non-Rust files in `main/` (12 TypeScript and 14 Python files) fall outside the Rust adapter scope.

## 6. Risks

- **CI helper bootstrap flakiness:** Archify's Rust adapter compiles a locked `syn` helper crate on first use. CI must cache Cargo dependencies or vendor/warm the helper so network hiccups do not break builds.
- **Baseline staleness:** `analysis-baseline.json` records accepted structural signals by evidence digest. Renaming or editing baselined functions requires refreshing the baseline with explicit review reasons.
- **Accidental behavior drift during decomposition:** Splitting `async_main`, `run_interactive`, `codegen_sql.rs`, and `mcp/src/lib.rs` must preserve CLI flags, exit codes, SQL byte output (`FORMA_IR_SHA256`), and MCP wire responses identically.

## 7. Deferred

- None. The user answered all 6 frontier questions in Rounds 1 and 2.

## 8. Open Threads

None.

## 9. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring Decisions](0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md)
- Next: [PostgreSQL 19 Custom Datatypes Architecture for PGaAF v3](0526-pg19-custom-datatypes-architecture-design.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)

- None.
