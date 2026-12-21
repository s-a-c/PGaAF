---
type: reference
title: PGaAF Issue Tracker Profile
description: Declares Linear as the sole project management and Wayfinder tracker profile for the PGaAF repository.
tags: [agents, linear, wayfinder, governance]
timestamp: 2026-12-21
provenance: agent
status: stable
related: [docs/0317, docs/0526, docs/0529]
---

# PGaAF Issue Tracker Profile

## 1. Declared Profile

- **Tracker profile:** `linear` (single-tracker mode, explicitly opting out of GitHub twin issues).
- **Team:** `S-a-c` (key `S`).
- **Initiative:** [PGaAF v3 — Axiomatically Strict Rust + PostgreSQL 19](https://linear.app/s-a-c/initiative/pgaaf-v3-axiomatically-strict-rust-postgresql-19-269e1b2f0a8f) (`I-2`).

## 2. Projects and Wayfinder Maps

1. [PGaAF-v3 / 01-Axiom-Core-and-Kernel](https://linear.app/s-a-c/project/pgaaf-v3-01-axiom-core-and-kernel-e64a5d0ce083) (`P-S-11`, `Completed`) — `M0`–`M1`, canonical [Wayfinder Map: PGaAF v3 Axiom Core, Wave 1 Contracts, and Surface Frontiers](https://linear.app/s-a-c/issue/S-998/wayfinder-map-pgaaf-v3-axiom-core-wave-1-contracts-and-surface) (`S-998`, Done), and [Wayfinder Map: PG 19 Custom Datatypes (CDT), strict_command_receipt_v1, and discover_surface 3.3 (0526)](https://linear.app/s-a-c/issue/S-1055/wayfinder-map-pg-19-custom-datatypes-cdt-strict-command-receipt-v1-and) (`S-1055`, Done; children `S-1056`–`S-1061`; [CDT Delivery Summary](https://linear.app/s-a-c/document/pg-19-custom-datatypes-cdt-architecture-and-delivery-summary-0526-pr-4-56d6a4b877dd)).
2. [PGaAF-v3 / 02-Forma-Compiler-and-Catalog](https://linear.app/s-a-c/project/pgaaf-v3-02-forma-compiler-and-catalog-f552cd71fd06) (`P-S-12`, `Completed`) — `M2`.
3. [PGaAF-v3 / 03-Surfaces-and-Reference-Apps](https://linear.app/s-a-c/project/pgaaf-v3-03-surfaces-and-reference-apps-15813c33c80d) (`P-S-13`, `Completed`) — `M3`–`M6` (100% Done, Wave 4 map [S-1019](https://linear.app/s-a-c/issue/S-1019/wayfinder-map-wave-4-first-party-consumer-apps-atelier-and-b3zl)).
4. [PGaAF-v3 / 04-First-Party-Apps-Atelier-and-B3ZL](https://linear.app/s-a-c/project/pgaaf-v3-04-first-party-apps-atelier-and-b3zl-3cb1469d5519) (`P-S-14`, `Completed`) — `M7` ([Wave 5 Map](https://linear.app/s-a-c/issue/S-1026/wayfinder-map-wave-5-interactive-multi-app-surfaces-and-live-atelier), `S-1026`, Done), `M8` ([Wave 6 Map](https://linear.app/s-a-c/issue/S-1027/wayfinder-map-wave-6-deep-b3zl-domain-and-atelier-sql-ast-projections), `S-1027`, Done), and `M8.1` ([Atelier Self-Upgrade Map](https://linear.app/s-a-c/issue/S-1037/wayfinder-map-m81-atelier-self-upgrade-and-compatibility-reports-adr), `S-1037`, Done; `0529`; children `S-1067`–`S-1071`).
5. [PGaAF-v3 / 05-Operations-Failover-and-Observability](https://linear.app/s-a-c/project/pgaaf-v3-05-operations-failover-and-observability-8c54a72ae8f4) (`P-S-15`, `Planned`) — `M9` ([Wave 7 Map](https://linear.app/s-a-c/issue/S-1028/wayfinder-map-wave-7-production-ops-failover-and-telemetry-hardening), `S-1028`), `M9.1`, and `M10`.
6. [PGaAF-v3 / 06-Optional-Adapter-Seams-and-Extensions](https://linear.app/s-a-c/project/pgaaf-v3-06-optional-adapter-seams-and-extensions-25855894ed74) (`P-S-16`, `Planned`) — `S1` ([Optional Seams Map](https://linear.app/s-a-c/issue/S-1029/wayfinder-map-optional-adapter-seams-pgaudit-pgvector-pg-partman), `S-1029`) and `S2`.
7. [PGaAF-v3 / 07-Developer-Experience-and-Distribution](https://linear.app/s-a-c/project/pgaaf-v3-07-developer-experience-and-distribution-14c69a36da6d) (`P-S-17`, `Planned`) — `DX1` ([DX & Distribution Map](https://linear.app/s-a-c/issue/S-1030/wayfinder-map-pgaaf-v3-developer-experience-packaging-and-distribution), `S-1030`), `DX2`, and `M11`.

## 3. Working Rules

1. File all PGaAF v3 initiatives, projects, milestones, Wayfinder maps, and decision tickets in Linear under Initiative `I-2`.
2. Keep `wayfinder:*` labels as the sole labels on every `wayfinder:map` issue (`S-998`, `S-1019`, `S-1026`–`S-1030`, `S-1037`, `S-1055`) and its child decision tickets.
3. Move a ticket to `In Progress` before work starts, post a one-sentence decision comment on resolution, and close it.
4. Keep `git add`, `git commit`, and `git push` gated on explicit operator authorization.
5. When closing the final milestone map of a project, move the parent Linear project (`P-S-*`) to `Completed` in the same step.
