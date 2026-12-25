---
type: contents
title: Research Documentation Contents
description: Structural contents page and reading order for the PGaAF v2 adversarial review and v3 research suite.
tags: [research, documentation, contents]
timestamp: 2026-12-25
provenance: agent
status: draft
related: [docs/01, docs/0302, docs/0304, docs/0307, docs/0308, docs/0311, docs/0313, docs/0314, docs/0316, docs/0317, docs/0319, docs/0322, docs/0323, docs/0326, docs/0328, docs/0329, docs/0331, docs/0398]
---

# Research Documentation Contents

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Purpose and Parent Navigation](#1-purpose-and-parent-navigation)
- [2. Direct Children in Reading Order](#2-direct-children-in-reading-order)

</details>

---

## 1. Purpose and Parent Navigation

This folder stores the Stage 1 adversarial review of `PGaAF-v2-archive` and the seed artifacts for Stage 2 grilling and Stage 3 Linear Wayfinder charting.

Parent folder: [PGaAF Documentation Contents](../01-contents.md).

## 2. Direct Children in Reading Order

1. [PGaAF v2 Archive Adversarial Audit](0302-v2-archive-adversarial-audit.md) — Quantitative reality check, six recurring v2 failure modes, and v3 CI guardrails.
2. [PGaAF v2 ADR Survival and Elimination Matrix](0304-v2-adr-survival-and-elimination-matrix.md) — Complete 58-ADR triage (`KEEP`, `REDUCE`, `REPLACE`, `DROP`) and cross-ADR contradictions.
3. [PostgreSQL 19 Server-Only Relational Invariants and PGlite Excision](0307-pg19-server-only-relational-invariants.md) — Excised PGlite compromises, verified vs reverted PG 19 features, relational invariant architecture, and remaining hazards.
4. [Rust-Only and All-UI-Surfaces Contradiction Analysis](0308-rust-only-all-surfaces-contradiction-analysis.md) — Polyglot excision inventory, Model A WASM verdict, seven-surface contradiction audit, and Cargo workspace DAG.
5. [Irreducible Axiom Core and EGM Concepts Brief](0311-irreducible-axiom-core-and-concepts-brief.md) — Candidate eight-axiom core (`A1–A8`), five-gate Rejection Gate, v2 concept triage, and EGM brief.
6. [Stage 2 Grill Frontier and Stage 3 Linear Wayfinder Seed](0313-stage2-grill-and-wayfinder-seed.md) — Nine dependency-ordered `/grill-with-ui` decisions and the Linear Initiative and `wayfinder:map` blueprint.
7. [Stage 2 Architecture Grill Decisions](0314-stage2-architecture-grill-decisions.md) — Locked `q1`–`q9` architectural decisions from the interactive Stage 2 grill session.
8. [Stage 2 EGM Seven-Lens Goldfish Synthesis](0316-stage2-egm-goldfish-synthesis.md) — Deduplicated seven-lens Goldfish objections, severity matrix, and TRIZ inventive transforms.
9. [Stage 3 Linear Initiative and Wayfinder Map Report](0317-stage3-linear-initiative-and-wayfinder-map.md) — Live Linear Initiative `I-2`, Projects `P-S-11`–`P-S-13`, `wayfinder:map` `S-998`, and verified blocking DAG `S-999`–`S-1007`.
10. [Gateway Connection Semaphore, Sharded LISTEN Coordinator, and Causal Routing](0319-gateway-semaphore-listen-and-causal-routing.md) — Primary-source design for `deadpool-postgres` recycling, global connection semaphore, sharded `LISTEN` coordinator, `(TLI, LSN)` causal routing, telemetry, and `A3` ledger partitioning (`S-1002`).
11. [Wave 3 Foreign-Host Wire Contracts for Slint Desktop, A2UI v1.0, and Rex](0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md) — Primary-source `cargo-deny` Slint license/target isolation, `A2UI v1.0` wire schema and golden-byte checks, and Rex `OSC 7501`/`7577` hygiene and `init.lua` emission (`S-1007`).
12. [Top 20 PostgreSQL 19 extensions evaluation for PGaAF v3](0323-pg19-top-20-extensions-evaluation.md) — Primary-source evaluation of 20 PostgreSQL extensions against `A1`–`A8` and the five-gate Rejection Gate (4 Candidate Core, 10 Optional Adapter Seam, 6 Reject).
13. [PostgreSQL 19 custom datatypes evaluation for PGaAF v3](0326-pg19-custom-datatypes-research.md) — Primary-source evaluation and live PG 19.0 SQL probes for domains, enums, composites, ranges, functional programming alignment, storage/planner performance, and Archify 23-table schema remediation.
14. [PostgreSQL 19 custom datatypes grill decisions for PGaAF v3](0328-pg19-custom-datatypes-grill-decisions.md) — Locked `q1`–`q8` decisions on contract-seam composites, unified 23-table remediation, full ADT codegen, `runtime.sha256_bytes`, scoped `discover_surface()` `pg_type` discovery, `runtime.command_receipt`, pre-commit `01_types.sql`, and 1:1 `NOT NULL` companion tables.
15. [PostgreSQL 19 custom datatypes EGM review resolution decisions](0329-pg19-custom-datatypes-egm-resolution.md) — Locked `q1`–`q6` resolutions closing all 8 Blocker clusters from the 8-lens EGM review of `concepts_brief.md`.
16. [PostgreSQL 19 extensions grill decisions for PGaAF v3](0331-pg19-extensions-grill-decisions.md) — Locked `q1`–`q9` decisions on extension tiers, supply-chain pinning, Core `contrib` modules, Wave 1 Optional Seams, licensing, privileges, and CI packaging.
17. [Research Semantic Index and Glossary](0398-index.md) — Alphabetical topic index and normative definitions for this folder.
