---
type: report
title: PGaAF v2 Archive Adversarial Audit
description: Forensic adversarial review of PGaAF-v2-archive against server-only PostgreSQL 19, Rust-only, and strict axiom constraints.
tags: [research, architecture, audit, postgresql, rust]
timestamp: 2026-12-13
provenance: agent
status: draft
related: [docs/0301, docs/0304, docs/0307, docs/0308, docs/0311, docs/0313]
---

# PGaAF v2 Archive Adversarial Audit

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Audit Verdict and Scope](#1-audit-verdict-and-scope)
- [2. Quantitative Reality of v2-final-dev](#2-quantitative-reality-of-v2-final-dev)
- [3. Six Recurring Failure Modes in v2](#3-six-recurring-failure-modes-in-v2)
  - [3.1. Prose Inflation and Paper-Only Crates](#31-prose-inflation-and-paper-only-crates)
  - [3.2. Silent Test Blind Spots and Mock Gaps](#32-silent-test-blind-spots-and-mock-gaps)
  - [3.3. Polyglot Glue and Dialect Drift](#33-polyglot-glue-and-dialect-drift)
  - [3.4. Ten-Repo Ceremony and Split Workspaces](#34-ten-repo-ceremony-and-split-workspaces)
  - [3.5. Chronic Documentation Drift](#35-chronic-documentation-drift)
  - [3.6. Unwired Contracts and Silent Error Envelopes](#36-unwired-contracts-and-silent-error-envelopes)
- [4. Architectural Delta from v2 to Strict v3](#4-architectural-delta-from-v2-to-strict-v3)
- [5. Mechanical Guardrails for the New Repository](#5-mechanical-guardrails-for-the-new-repository)

</details>

---

## 1. Audit Verdict and Scope

PGaAF v2 (`PGaAF-v2-archive/dev`, tag `v2-final-dev`, commit `237b530`) is an unbuilt specification stack wrapped around a TypeScript and Python prototype. It is not a Rust database platform.

This audit evaluates three archive sources against the new PGaAF target constraints:

1. The `dev` worktree (`237b530`): 93 normative documents in `repos/pgaaf-pgaak/docs/`, 36 plans and retrospectives in `docs/`, `2026-11-10_DRIFT_REPORT.md`, `goldfish_review_report.md`, and ten component trees under `repos/`.
2. The `research-pg19-extensions-nobypassrls` worktree (`5d14604`), including its EGM artefacts and architecture grill record.
3. The `prototype-three-plane-reactivity` worktree (`dfa798b`).

The new PGaAF repository enforces four strict boundaries:

1. A minimal irreducible axiom core that rejects every unproved extension.
2. Database-enforced relational invariants inside PostgreSQL 19.
3. Server-only PostgreSQL 19 with zero PGlite and zero `LOCAL` profile.
4. Rust-only code with all seven UI surfaces kept in scope.

```mermaid
---
title: PGaAF v2 Archive Composition vs Strict v3 Target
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
    subgraph V2["PGaAF v2 Archive (237b530)"]
        V2TS["TypeScript & JS (92,657 LOC / 68.3%)"]
        V2PY["Python (24,410 LOC / 18.0%)"]
        V2RS["Rust WASI Stubs (18,412 LOC / 13.6%)"]
        V2MD["Markdown Prose (237,910 LOC / 774 files)"]
    end
    subgraph V3["PGaAF v3 Strict Target"]
        V3PG["PostgreSQL 19 Server Kernel"]
        V3RS["Single Rust Cargo Workspace"]
        V3AX["8 Irreducible Axioms + Rejection Gate"]
    end
    V2TS -- "Delete 100%" --> V3RS
    V2PY -- "Delete 100%" --> V3RS
    V2RS -- "Strip WASI Model A" --> V3RS
    V2MD -- "Distill 58 ADRs" --> V3AX
    V3AX --> V3PG
    V3RS --> V3PG
```

Diagram summary: PGaAF v2 is 86.3% TypeScript and Python by code volume with 237,910 lines of Markdown. Strict v3 uses one Rust Cargo workspace over PostgreSQL 19.

## 2. Quantitative Reality of v2-final-dev

Tracked file and line counts from `git -C dev ls-files` at commit `237b530` expose a stark gap between v2 documentation claims and actual code.

| Component (`dev/repos/*`) | `.rs` Files / LOC | `.py` Files / LOC | `.ts/.tsx/.mjs` Files / LOC | `.sql` Files / LOC | `.md` Files / LOC |
| --- | ---: | ---: | ---: | ---: | ---: |
| `b3zl` | 1 / 560 | 1 / 273 | 113 / 38,067 | 0 / 0 | 223 / 26,601 |
| `b3zl-gemini` | 0 / 0 | 0 / 0 | 18 / 3,880 | 1 / 148 | 5 / 392 |
| `pgaaf-ateliers` | 3 / 970 | 5 / 308 | 51 / 13,268 | 0 / 0 | 23 / 578 |
| `pgaaf-forma` | 10 / 10,323 | 12 / 1,830 | 8 / 683 | 0 / 0 | 25 / 552 |
| `pgaaf-foundation` | 7 / 1,962 | 14 / 2,647 | 46 / 14,403 | 0 / 0 | 29 / 715 |
| `pgaaf-libraries` | 8 / 2,569 | 0 / 0 | 12 / 866 | 0 / 0 | 27 / 411 |
| `pgaaf-pgaak` | 1 / 123 | 35 / 16,570 | 4 / 292 | 0 / 0 | 115 / 9,282 |
| `pgaaf-reference` | 1 / 271 | 10 / 1,855 | 17 / 3,597 | 0 / 0 | 11 / 436 |
| `pgaaf-sample-hub` | 0 / 0 | 0 / 0 | 25 / 5,530 | 0 / 0 | 13 / 184 |
| `pgaaf-strata` | 7 / 1,634 | 9 / 927 | 34 / 12,071 | 0 / 0 | 24 / 581 |
| **Total (`dev/repos/*`)** | **38 / 18,412** | **86 / 24,410** | **328 / 92,657** | **1 / 148** | **495 / 39,732** |

Four empirical facts contradict v2's stated architecture in `repos/pgaaf-pgaak/docs/02-architecture/0201-pgaaf-architecture.md`:

1. **Zero Rust PostgreSQL drivers exist.** Across all 40 `Cargo.toml` files, no crate depends on `tokio-postgres`, `sqlx`, `postgres`, `diesel`, or `tokio`.
2. **Paper-only Rust desktop and CLI crates.** `repos/pgaaf-ateliers/desktop/Cargo.toml` (`atelier-slint-workbench`, 195 LOC) does not depend on `slint`. `repos/pgaaf-libraries/crates/pgapp/Cargo.toml` (640 LOC) depends only on `ratatui`, `serde`, and `serde_json` with zero PostgreSQL client code.
3. **One dead SQL file.** `repos/b3zl-gemini/src/kernel/bootstrap.sql` (148 LOC) is the sole `.sql` file in the archive, and `dev/2026-11-10_DRIFT_REPORT.md` verifies `KernelEngine` never executes it.
4. **Zero v2 security or surface primitives shipped.** `0201-pgaaf-architecture.md` §16.1 admits that zero `CREATE POLICY` (`FORCE RLS`), `runtime.contract_metadata`, `discover_surface()`, `NOTIFY` dispatchers, `ElectricSQL` proxies, MCP servers, A2UI emitters, or Rex bridges exist in code.

## 3. Six Recurring Failure Modes in v2

```mermaid
---
title: Causal Chain of v2 Failure Modes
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
    PGL["PGlite + PG19 Parity Goal"] --> WASI["WASM Dual-Kernel + Polyglot Glue"]
    PGL --> DIAL["pg18_wasm_compatible Dialect Wall"]
    REPOS["10 Component Dirs (ADR-054)"] --> LOCK["40 Cargo.toml + 31 package.json"]
    WASI --> BUGS["BigInt, SQLSTATE, toSnake Drift"]
    LOCK --> GAPS["Unwired CI + Manual Workspace Env"]
    SPEC["58 ADRs + 237k LOC Markdown"] --> MOCK["Mock-Only Conformance + Facade Crates"]
    BUGS --> MINI["59 Deferred Notes / 8 Mini-Wave PRs"]
    GAPS --> MINI
    MOCK --> MINI
```

Diagram summary: PGlite parity, ten-repo topology, and unchecked specification growth compounded into polyglot boundary bugs, unwired CI gates, and 59 deferred review notes in R15.

### 3.1. Prose Inflation and Paper-Only Crates

Across `dev/`, Markdown totals 237,910 lines across 774 files against 140,895 lines of code (a 1.69:1 prose-to-code ratio). `dev/docs/superpowers/plans/` alone contains 29 files (760 KB), and R15 Wave 3 produced 333 KB of specs and plans while Wave 3b (`#262`) and Wave 3c (`#263`) never shipped (`dev/docs/superpowers/plans/2026-12-12-r15-mini-wave-plan.md`).

### 3.2. Silent Test Blind Spots and Mock Gaps

Green CI hid broken subsystems across three separate waves:

1. **R12 Wave 1C (`dev/docs/retrospectives/2026-12-08-r12-wave-1c-retro.md`):** `just verify` passed while `pgaaf-foundation` and `pgaaf-strata` TypeScript `typecheck` and `bun test` never ran, allowing three JSON Schema bugs into PR `#236`.
2. **R15 Wave 2 (`dev/docs/superpowers/retros/2026-12-10-r15-wave-2-retro.md`):** GitHub Actions triggered on `repos/pgaaf-sample-hub/**` without executing its tests in `verify-fast`.
3. **R15 Mini-Wave (`2026-12-12-r15-mini-wave-plan.md`):** `test_stale_evidence_is_not_reused` passed even when a test deleted its clearing line, and `wrapper-roles.test.ts` passed on empty arrays.
4. **Harness-only conformance (`08-roadmap/0801-implementation-roadmap.md`):** `Strata`, `Forma`, and `Foundation` suites set `certifies_runtime_semantics: false` while claiming `75/75` conformance passes in `07-conformance/0701-conformance-baseline.md`.

### 3.3. Polyglot Glue and Dialect Drift

Bridging Rust `no_std` WASI, Effect-TS, Bun, Python 3.12, PGlite 0.5.17, and PostgreSQL 19 caused constant boundary failures:

- `toSnake` diverged between Rust and TypeScript on control characters (`2026-12-12-r15-mini-wave-plan.md`).
- Nested `bigint` values broke surface normalization, and Bun buried PostgreSQL `SQLSTATE` inside `errno`, mis-mapping errors to `P0018`.
- `Effect` `Redacted` broke across Bun 1.4.3 and 1.4.5 hoisting (`2026-12-11-r15-wave-3-plan.md`).
- PGlite silently ignored `RESET SESSION AUTHORIZATION` and lacked PG 19 `ON CONFLICT ... DO SELECT`, forcing dual-dialect lowering that inflated `forma.wasm` by 36%.

### 3.4. Ten-Repo Ceremony and Split Workspaces

`dev/repos/*` holds 40 `Cargo.toml`, 12 `Cargo.lock`, 31 `package.json`, and 10 `bun.lock` files. Because `ADR-054` forbade a root `Cargo.toml`, static Rust analysis required a synthetic staging script (`scripts/archify-rust-workspace.mjs`) to build a fake Cargo workspace (`2026-12-09-rust-workspace-vs-adr054-grill.md`). Three crates (`forma-json`, `strata-json`, `foundation-json`) duplicated `#![no_std]` JSON parsing.

### 3.5. Chronic Documentation Drift

`dev/2026-11-10_DRIFT_REPORT.md` and `dev/goldfish_review_report.md` recorded 41 drifted `README.md` contracts out of 77 audited (4 Blockers, 8 Majors). Within weeks, 19 of 143 per-directory `EGM.md` files drifted (`2026-12-09-egm-drift-triage-grill.md`), listing phantom Python files and forcing manual tracking of trivial script constants. Even `04-decisions/0401-adr-index.md` disagrees with `adr-038` and `adr-044` on their amendment status.

### 3.6. Unwired Contracts and Silent Error Envelopes

R15 Wave 2 emitted contract descriptors whose executable SQL targets did not match (`VoidOrder`, `RETURNS TABLE` mismatches). In `b3zl-gemini`, `LinkEntities` logged `COMMITTED` as a no-op (`dev/2026-11-10_DRIFT_REPORT.md`). In `apply-core`, cleanup errors overwrote primary transaction errors, and Sample Hub's diagnostic test passed on silent non-ok envelopes (`2026-12-12-r15-mini-wave-plan.md`).

## 4. Architectural Delta from v2 to Strict v3

```mermaid
---
title: Subsystem Disposition from PGaAF v2 to Strict v3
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
    subgraph KEEP["Keep and Tighten"]
        K1["PG 19 Relational Kernel (ADR-001)"]
        K2["FORCE RLS + NOBYPASSRLS (ADR-057/058)"]
        K3["Null-Impossible Domains + Fact Ledger"]
        K4["Contract vs Surface Separation (ADR-003)"]
        K5["Single Meta-Circular Catalog (ADR-057)"]
    end
    subgraph REPLACE["Replace in Pure Rust + PG 19"]
        R1["Single Cargo Workspace (Replaces ADR-054)"]
        R2["Native PG 19 Forma Target (No pg18 Gate)"]
        R3["Rust Option/Result (No 7-Monad SDK)"]
        R4["Live PG 19 Rust Conformance Harness"]
    end
    subgraph DROP["Excise Completely"]
        D1["PGlite + LOCAL Profile + jco"]
        D2["Python v1 Oracle + Bun/Effect-TS Hosts"]
        D3["Model A Engine-Once WASM"]
        D4["Extension Points + Federated Registry"]
    end
    KEEP --> REPLACE
    DROP -. "Removed" .- REPLACE
```

Diagram summary: Strict v3 keeps v2's PostgreSQL relational core and contract-surface split. It replaces polyglot plumbing with one Rust Cargo workspace and deletes PGlite, Python, TypeScript, and Model A WASM.

## 5. Mechanical Guardrails for the New Repository

Every v2 failure mode maps to one executable CI gate in the new repository:

| v2 Failure Mode | Mechanical v3 Guardrail |
| --- | --- |
| Ten-repo / 12-lockfile ceremony | Single root `Cargo.toml` and `Cargo.lock` with `cargo-deny` enforcing crate DAG boundaries. |
| Polyglot drift (`toSnake`, `BigInt`, `SQLSTATE`) | Single Rust `pgaaf-core` crate owning identifiers, types, canonical codecs, and `SqlState` enums. |
| Paper-only facade crates | Reject any crate whose `Cargo.toml` lacks the database or UI driver it claims to implement. |
| Mock-only conformance and silent tests | Execute every emitted DDL, function, and `FORCE RLS` policy against live PG 19 with mutation-tested negative tests. |
| Unwired descriptors and dead SQL | Invoke every `discover_surface()` target against `pg_proc` and verify `proretset`, `SECURITY INVOKER`, and `search_path`. |
| Prose bloat and `EGM.md` drift | Ban hand-maintained per-directory `EGM.md` mirrors. Enforce `cargo doc -D rustdoc::broken_intra_doc_links` and `ste-lint.py`. |
