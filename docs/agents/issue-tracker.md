---
type: reference
title: PGaAF Issue Tracker Profile
description: Declares Linear as the sole project management and Wayfinder tracker profile for the PGaAF repository.
tags: [agents, linear, wayfinder, governance]
timestamp: 2026-12-29
provenance: agent
status: stable
related: [docs/0317, docs/0526, docs/0529, docs/0531, docs/0532, docs/0534, docs/0537, docs/0546, docs/0549, docs/0559, docs/0561, docs/0562, docs/0564, docs/0565, docs/0567, docs/0601, docs/0608]
---

# PGaAF Issue Tracker Profile

## 1. Declared Profile

- **Tracker profile:** `linear` (single-tracker mode, explicitly opting out of GitHub twin issues).
- **Team:** `S-a-c` (key `S`).
- **Completed Initiative:** [PGaAF v3 — Axiomatically Strict Rust + PostgreSQL 19](https://linear.app/s-a-c/initiative/pgaaf-v3-axiomatically-strict-rust-postgresql-19-269e1b2f0a8f) (`I-2`, `Completed` — `7/7` projects, `18/18` milestones, `124/124` issues `Done`).
- **Completed Initiative:** [PGaAF v3 — Documentation Portal, Interactive Architecture & Guides](https://linear.app/s-a-c/initiative/pgaaf-v3-documentation-portal-interactive-architecture-and-guides-80082c9fb75c) (`I-3`, `Completed` — `5/5` projects, `5/5` milestones, Wayfinder map [S-1130](https://linear.app/s-a-c/issue/S-1130/wayfinder-map-pgaaf-v3-documentation-portal-interactive-architecture) `Done`, `S-1131`–`S-1136` `Done`, live at `https://s-a-c.github.io/PGaAF/`).

## 2. Projects and Wayfinder Maps

### 2.1. Initiative I-2 (Completed)

1. [PGaAF-v3 / 01-Axiom-Core-and-Kernel](https://linear.app/s-a-c/project/pgaaf-v3-01-axiom-core-and-kernel-e64a5d0ce083) (`P-S-11`, `Completed`) — `M0`–`M1` maps: [Axiom Core & Wave 1](https://linear.app/s-a-c/issue/S-998/wayfinder-map-pgaaf-v3-axiom-core-wave-1-contracts-and-surface) (`S-998`, Done) and [PG 19 Custom Datatypes (0526)](https://linear.app/s-a-c/issue/S-1055/wayfinder-map-pg-19-custom-datatypes-cdt-strict-command-receipt-v1-and) (`S-1055`, Done). Children `S-1056`–`S-1061`, [CDT Delivery Summary](https://linear.app/s-a-c/document/pg-19-custom-datatypes-cdt-architecture-and-delivery-summary-0526-pr-4-56d6a4b877dd).
2. [PGaAF-v3 / 02-Forma-Compiler-and-Catalog](https://linear.app/s-a-c/project/pgaaf-v3-02-forma-compiler-and-catalog-f552cd71fd06) (`P-S-12`, `Completed`) — `M2`.
3. [PGaAF-v3 / 03-Surfaces-and-Reference-Apps](https://linear.app/s-a-c/project/pgaaf-v3-03-surfaces-and-reference-apps-15813c33c80d) (`P-S-13`, `Completed`) — `M3`–`M6` (100% Done, Wave 4 map [S-1019](https://linear.app/s-a-c/issue/S-1019/wayfinder-map-wave-4-first-party-consumer-apps-atelier-and-b3zl), Done, children `S-1020`–`S-1025`).
4. [PGaAF-v3 / 04-First-Party-Apps-Atelier-and-B3ZL](https://linear.app/s-a-c/project/pgaaf-v3-04-first-party-apps-atelier-and-b3zl-3cb1469d5519) (`P-S-14`, `Completed`) — `M7` ([Wave 5 Map](https://linear.app/s-a-c/issue/S-1026/wayfinder-map-wave-5-interactive-multi-app-surfaces-and-live-atelier), `S-1026`, Done), `M8` ([Wave 6 Map](https://linear.app/s-a-c/issue/S-1027/wayfinder-map-wave-6-deep-b3zl-domain-and-atelier-sql-ast-projections), `S-1027`, Done), and `M8.1` ([Atelier Self-Upgrade Map](https://linear.app/s-a-c/issue/S-1037/wayfinder-map-m81-atelier-self-upgrade-and-compatibility-reports-adr), `S-1037`, Done, `0529`, children `S-1067`–`S-1071`).
5. [PGaAF-v3 / 05-Operations-Failover-and-Observability](https://linear.app/s-a-c/project/pgaaf-v3-05-operations-failover-and-observability-8c54a72ae8f4) (`P-S-15`, `Completed`) — `M9` ([Wave 7 Map](https://linear.app/s-a-c/issue/S-1028/wayfinder-map-wave-7-production-ops-failover-and-telemetry-hardening), `S-1028`, Done, and [Archify Findings Resolution Map](https://linear.app/s-a-c/issue/S-1044/wayfinder-map-pgaaf-v3-archify-findings-resolution-and-ci-structural), `S-1044`, Done, `0546`, children `S-1045`–`S-1048`, spec `S-1049`), `M9.1` (`S-1082`, Done, `0531`, children `S-1083`–`S-1088`), and `M10` (`S-1089`, Done, `0532`, children `S-1090`–`S-1095`).
6. [PGaAF-v3 / 06-Optional-Adapter-Seams-and-Extensions](https://linear.app/s-a-c/project/pgaaf-v3-06-optional-adapter-seams-and-extensions-25855894ed74) (`P-S-16`, `Completed`) — `S1` (`0537`, `ADR-072`–`ADR-075`) and `S2` (`0559`, `ADR-076`–`ADR-080`, [Optional Seams Map](https://linear.app/s-a-c/issue/S-1029/wayfinder-map-optional-adapter-seams-pgaudit-pgvector-pg-partman), `S-1029` Done).
7. [PGaAF-v3 / 07-Developer-Experience-and-Distribution](https://linear.app/s-a-c/project/pgaaf-v3-07-developer-experience-and-distribution-14c69a36da6d) (`P-S-17`, `Completed`) — `DX1` ([DX & Distribution Map](https://linear.app/s-a-c/issue/S-1030/wayfinder-map-pgaaf-v3-developer-experience-packaging-and-distribution), `S-1030`, Done, `0561`, `ADR-081`–`ADR-085`, children `S-1110`–`S-1114`), `DX2` (`0562`, `ADR-086`–`ADR-090`, children `S-1115`, `S-1116`, `S-1118`–`S-1122`), `M11` (`0564`, `ADR-091`–`ADR-095`, children `S-1124`–`S-1128`), and [Graphify Modularity & Shared SSE Map (`0534`)](https://linear.app/s-a-c/issue/S-1096/wayfinder-map-graphify-modularity-shared-sse-extraction-and-file-cap) (`S-1096`, Done, children `S-1097`–`S-1101`).

### 2.2. Initiative I-3 (Completed)

1. [PGaAF-v3-Docs / 01-Portal-Foundation-and-Themes](https://linear.app/s-a-c/project/pgaaf-v3-docs-01-portal-foundation-and-themes-ad2c259d8475) (`P-S-19`, `Completed`) — `W1` foundation, Theme Token Matrix, audio bar shell, and Portal CI Lane. Hosts map [S-1130](https://linear.app/s-a-c/issue/S-1130/wayfinder-map-pgaaf-v3-documentation-portal-interactive-architecture) (`Done`) plus [S-1131](https://linear.app/s-a-c/issue/S-1131/research-astro-7-starlight-043-base-path-pgaaf-and-multi-theme-css) (`Done`) and [S-1132](https://linear.app/s-a-c/issue/S-1132/prototype-theme-token-matrix-switcher-wcag-aaa-contrast-and-muted) (`Done`).
2. [PGaAF-v3-Docs / 02-Layered-Docs-and-Role-Guides](https://linear.app/s-a-c/project/pgaaf-v3-docs-02-layered-docs-and-role-guides-bac10bf53e72) (`P-S-20`, `Completed`, blocked by `P-S-19`) — `W2` four sidebar lenses, role guides, and OKF parity. Hosts [S-1133](https://linear.app/s-a-c/issue/S-1133/research-docs06-guides-role-track-gap-audit-and-starlight-frontmatter) (`Done`).
3. [PGaAF-v3-Docs / 03-20-Animated-Diagrams-and-Explainers](https://linear.app/s-a-c/project/pgaaf-v3-docs-03-20-animated-diagrams-and-explainers-153211a6022d) (`P-S-21`, `Completed`, blocked by `P-S-19`) — `W3` 20 v3 Accessible Diagram Pairs, 10 Explainer Episodes, and 3 Infographic Sheets. Hosts [S-1134](https://linear.app/s-a-c/issue/S-1134/prototype-accessible-diagram-pair-harness-archify-story-svg-astro) (`Done`).
4. [PGaAF-v3-Docs / 04-Archify-Graphify-and-UA-Apps](https://linear.app/s-a-c/project/pgaaf-v3-docs-04-archify-graphify-and-ua-apps-a753d5709685) (`P-S-22`, `Completed`, blocked by `P-S-19`) — `W4` dual-mode `/archify/`, `/graphify/`, and `/understand/` viewers. Hosts [S-1135](https://linear.app/s-a-c/issue/S-1135/task-curate-pgaafmainarchify-packs-benchmark-graphify-chunking-and) (`Done`).
5. [PGaAF-v3-Docs / 05-Audio-Narration-A11y-and-Pages](https://linear.app/s-a-c/project/pgaaf-v3-docs-05-audio-narration-a11y-and-pages-80382f4c7e2b) (`P-S-23`, `Completed`, blocked by `P-S-20`, `P-S-21`, `P-S-22`) — `W5` narration bundles, WCAG audits, and GitHub Pages deploy. Hosts [S-1136](https://linear.app/s-a-c/issue/S-1136/task-verify-uvx-edge-tts-ffmpeg-opusmp3-webvtt-pipeline-and-github) (`Done`).

## 3. Working Rules

1. Track completed PGaAF v3 work under Initiatives `I-2` and `I-3` (both `Completed`).
2. Keep `wayfinder:*` labels as the sole labels on every `wayfinder:map` issue (`S-998`, `S-1019`, `S-1026`–`S-1030`, `S-1037`, `S-1044`, `S-1055`, `S-1082`, `S-1089`, `S-1096`, `S-1130`) and its child decision tickets (`S-1131`–`S-1136`).
3. Move a ticket to `In Progress` before work starts, post a one-sentence decision comment on resolution, and close it.
4. Keep `git add`, `git commit`, and `git push` gated on explicit operator authorization.
5. When closing the final milestone map of a project, move the parent Linear project (`P-S-*`) to `Completed` in the same step.
