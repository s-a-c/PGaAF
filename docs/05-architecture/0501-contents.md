---
type: contents
title: Architecture Documentation Contents
description: Structural contents page and reading order for ratified PGaAF v3 architecture specifications.
tags: [architecture, documentation, contents]
timestamp: 2026-12-28
provenance: agent
status: stable
related: [docs/01, docs/0502, docs/0504, docs/0507, docs/0508, docs/0511, docs/0513, docs/0514, docs/0516, docs/0517, docs/0519, docs/0522, docs/0523, docs/0526, docs/0528, docs/0529, docs/0531, docs/0532, docs/0534, docs/0537, docs/0538, docs/0541, docs/0543, docs/0544, docs/0546, docs/0547, docs/0549, docs/0559, docs/0561, docs/0562, docs/0564, docs/0565, docs/0567, docs/0598]
---

# Architecture Documentation Contents

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Purpose and Parent Navigation](#1-purpose-and-parent-navigation)
- [2. Direct Children in Reading Order](#2-direct-children-in-reading-order)

</details>

---

## 1. Purpose and Parent Navigation

This folder stores ratified normative architecture specifications for PGaAF v3.

Parent folder: [PGaAF Documentation Contents](../01-contents.md).

## 2. Direct Children in Reading Order

1. [Ratified Axiom Core (A1-A8), Rejection Gate, and Cargo Workspace DAG](0502-axiom-core-rejection-gate-and-workspace-dag.md) — Normative wording, falsification tiers, five-gate Rejection Gate, and single Cargo workspace DAG (`S-999`).
2. [Gather-Decide-Commit ABI, Outbox RLS, and Optimistic Concurrency](0504-gather-decide-commit-abi-and-outbox-rls.md) — Ratified Rust and PG 19 ABIs for pure `Decide`, `ledger_seq` concurrency, `ON CONFLICT DO SELECT` idempotency, and outbox `FORCE RLS` (`S-1000`).
3. [Runtime Contract Metadata, Surface Discovery, and Pruned Error Catalog DDL](0507-contract-metadata-discover-surface-and-error-catalog.md) — Normative PG 19 DDL for `contract_metadata`, `v_contract_realization`, `discover_surface()`, `principal_bindings`, and `error_catalog` (`S-1001`).
4. [Forma Input IR, Native PG 19 DDL Target, and NOT NULL Sidecar Migrations](0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md) — Normative `Forma` TOML IR, `FormaPackage`, dual codegen, static 3VL linter, and four-phase `NOT NULL` sidecar migrations (`S-1004`).
5. [Wave 1 Surface Contracts: CLI, HTTP/OpenAPI, and Core MCP 2026-07-28](0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md) — Normative Wave 1 OAuth 2.1 auth, HTTP/OpenAPI 3.1, CLI `clap`, Core MCP `2026-07-28`, and `LedgerDesk` (`S-1005`).
6. [Wave 2 Server-Driven Hypermedia Web UI and Ratatui TUI](0513-wave2-hypermedia-web-ui-and-ratatui-tui.md) — Ratified Wave 2 `axum` + `maud` hypermedia contract (`<= 2 KB` SSE swapper) and wrapped `ratatui` TUI (`S-1006`).
7. [Two-Tier Live PG 19 Test Harness and Axiom Falsification CI](0514-two-tier-pg19-harness-and-axiom-falsification-ci.md) — Ratified 19-crate Cargo workspace (18 headless `default-members` plus `surfaces/desktop-slint`). Covers the two-node PG 19.0 Docker Compose harness and executable `A1`–`A8` falsification suites (`S-1003`, `0522`).
8. [Milestone M2 Forma Implementation Seam Decisions](0516-m2-forma-implementation-decisions.md) — Ratified `S-1009` seams for UTC `bucket_day` idempotency partitions, composite dual-key PK/FKs, zero-`NULL` `contract_task_bindings`, the `forma` CLI seam, and `FORCE RLS` hardening.
9. [Milestone M3 Wave 1 Implementation Seam Decisions](0517-m3-wave1-implementation-decisions.md) — Ratified `S-1010` seams for pure-Rust MCP `2026-07-28`, headless Ed25519 JWKS + `TokenStore`, shared `SurfaceBackend`, and `LedgerDesk` Wave 1 ops.
10. [Milestone M5 Wave 3 Implementation Seam Decisions](0519-m5-wave3-implementation-decisions.md) — Ratified `S-1012` seams for `3.2` discovery, `build_a2ui_router`, `pgaaf rex emit-lua`, env scrubbing, Slint Skia, and `pgaaf-desktop`.
11. [Wave 4 First-Party Consumer Apps Design Decisions (Atelier and B3ZL)](0522-wave4-atelier-b3zl-design-decisions.md) — Locked Wave 4 scope (`Atelier` building `B3ZL`), generic `Forma` codegen, `DomainModule` registry, and `atelier`/`b3zl` domain slices.
12. [Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring Decisions](0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md) — Locked Wave 5 (`M7`, `S-1026`) capability-gated `TUI` and `Desktop-Slint` schema switchers, schema-scoped `Web` SSE + `Forma Preview Seam`, `dba-ops migrate apply-atelier`, and `M8`/`M8.1` boundaries.
13. [PostgreSQL 19 Custom Datatypes Architecture for PGaAF v3](0526-pg19-custom-datatypes-architecture-design.md) — Unified PG 19 and Rust custom-datatype design covering flat tables and `runtime.strict_command_receipt_v1`. Covers `OptionalExtensionDef`, `FormaTypeRef`, two-transaction `01_types.sql`, `PgWire<T>`, and `TypeCatalog` `$defs`.
14. [GLOSSARY.md Domain Model and ADR Reconciliation Decisions](0528-glossary-and-adr-reconciliation-decisions.md) — Multi-context `GLOSSARY-MAP.md` topology (`GLOSSARY.md`, `forma/atelier/GLOSSARY.md`, `forma/b3zl/GLOSSARY.md`), term disambiguation, Waves 1–6 glossary parity, and active `05xx`/`03xx` drift reconciliation.
15. [Milestone M8.1 Atelier Self-Upgrade and Compatibility Reports Decisions (ADR-022, ADR-032, ADR-033)](0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md) — Locked `M8.1` (`S-1037`) diff-driven expand/contract upgrades and pure-Rust `pgaaf_forma::compat` gates. Covers append-only `migration_action` rollback ledger, guarded `Atelier` self-upgrades, and dry-run verification reports.
16. [Milestone M9.1 Automated PITR Drills, REPACK Runbooks, Quotas, and Tenant Offboarding Decisions](0531-m9-1-pitr-repack-and-tenant-offboarding-decisions.md) — Locked `M9.1` (`ADR-064`–`ADR-067`) decisions for PITR drills, `REPACK (CONCURRENTLY)` runbooks, hybrid quotas, and `A3` crypto-shredding.
17. [Milestone M10 Wave 8 Conflict Resolution UX, SSE Reconnect Backfill, Rex Live Panes, and Online KEK Rotation Decisions](0532-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions.md) — Locked `M10` (`ADR-068`–`ADR-071`) decisions for `P0009` conflict UX, SSE backfill, live Rex panes, and KEK rotation.
18. [Graphify Modularity and Bridge Audit Redesign Decisions](0534-graphify-modularity-redesign-decisions.md) — Locked Graphify audit decisions keeping DAG spine types intact, splitting `web/router.rs`, `web/tests.rs`, and `dba-ops/partition.rs`, and extracting shared SSE router helpers into non-globbed `foundation::sse_router`.
19. [Milestone S1 Optional Adapter Seams Decisions (ADR-072 to ADR-075)](0537-s1-optional-adapter-seams-decisions.md) — Locked `S1` (`S-1029`, `P-S-16`, `ADR-072`–`ADR-075`) decisions for `pgvector` iterative RLS scans, `pg_partman` template `A3` triggers without `pg_partman_bgw`, `pgaudit` plus `contrib` opt-in seams, and Gate 4/5 falsifiers.
20. [PGaAF v3 Architecture, Tracker, and EGM Alignment Decisions](0538-alignment-and-reconciliation-decisions.md) — Ratified reconciliation across Linear `I-2`, `docs/05-architecture/`, live M1 code, and EGM contracts. Covers local Homebrew `postgresql@19` Tier 1, dual `BIGINT` + `uuidv7()` keys, and `(tenant_id, app_instance_id)` tenancy (`S-1008`).
21. [Milestone M4 Wave 2 Implementation Seam Decisions](0541-m4-wave2-implementation-decisions.md) — Ratified `S-1011` seams for `pgaaf_session` cookie auth, `pgaaf_work_item_created` notifications, shared 50ms `CoalescedEventStream`, `build_web_router`, and `pgaaf tui --smoke`.
22. [PGaAF v3 Architecture Drift Reconciliation Decisions](0543-drift-reconciliation-decisions.md) — Ratified reconciliation closing 13 spec-vs-code drift clusters (`rustls` TLS/mTLS, `foundation`-only edges, Wave 1 wire fixes, and partition maintenance).
23. [Post-M5 Backlog Wave Design Decisions (S-1015 to S-1018)](0544-post-m5-backlog-wave-decisions.md) — Locked seams for OAuth 2.1 CLI auth + OS keyring (`S-1015`), dynamic `clap` (`S-1016`), MCP Tasks (`S-1017`), and `PERIOD` FKs (`S-1018`).
24. [Archify Findings Resolution Design](0546-archify-findings-resolution-design.md) — Structural remediation and `analysis-baseline.json` acceptance policy for the blocking Archify Rust boundary gate.
25. [Wave 6 Deep B3ZL Domain and Atelier SQL AST Projections Decisions (M8)](0547-wave6-b3zl-domain-and-atelier-ast-projections-decisions.md) — Locked Wave 6 (`M8`, `S-1027`) read-only derived `Atelier` SQL AST projections and dual-layer `B3ZL` DAG cycle detection. Covers `b3zl.warp_link` dual `PERIOD` constraints, `pg_trgm` + `pgvector` search, and generic `FormaIR` seams.
26. [Wave 7 Production Ops, Failover, and Telemetry Hardening Decisions (M9)](0549-wave7-production-ops-failover-and-telemetry-decisions.md) — Locked `M9` (`S-1028`, `ADR-059`–`ADR-063`) decisions for `TelemetrySink`, `dba-ops inspect`, 3-node chaos failover, Core partition rollover, and `Strata` `BoundedManager`.
27. [Wave 7 Production Ops Companion Visual (HTML)](0552-wave7-production-ops-failover-and-telemetry-decisions-visual.html) — Interactive architecture diagram companion for `0549`.
28. [Milestone M9.1 Companion Visual (HTML)](0553-m9-1-pitr-repack-and-tenant-offboarding-decisions-visual.html) — Interactive architecture diagram companion for `0531`.
29. [Milestone M10 Wave 8 Companion Visual (HTML)](0556-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions-visual.html) — Interactive architecture diagram companion for `0532`.
30. [Milestone S2 Optional Adapter Seams and Rejection Gate Decisions (ADR-076 to ADR-080)](0559-s2-optional-adapter-seams-decisions.md) — Locked `S2` (`S-1029`, `P-S-16`, `ADR-076`–`ADR-080`) decisions for isolated `GPL-2.0+` `PostGIS 3.7.1`, formal Rejection Gate deferrals (`hypopg`, `pg_ivm`, Plane 2 sync), CI lane isolation, and `P-S-16` closure.
31. [Milestone DX1 App Scaffolding, Local PG 19 Bootstrap, and Atelier Tutorials Decisions (ADR-081 to ADR-085)](0561-dx1-app-scaffolding-and-atelier-tutorials-decisions.md) — Locked `DX1` (`S-1030`, `P-S-17`, `ADR-081`–`ADR-085`) decisions for `forma new`, zero-driver `pgaaf init`, fail-closed `dba-ops dev-bootstrap`, `docs/06-guides/` tutorials, and partial-milestone handoff.
32. [Milestone DX2 Signed Release Binaries, OCI Images, and SBOM Decisions (ADR-086 to ADR-090)](0562-dx2-signed-releases-oci-images-and-sboms-decisions.md) — Locked `DX2` (`S-1030`, `P-S-17`, `ADR-086`–`ADR-090`) decisions for binary aliases, stripped release profile, `cargo-auditable` CycloneDX 1.5 SBOMs, keyless `cosign` and SLSA v1 attestations, distroless OCI images, and release dry-run verification.
33. [Milestone M11 Multi-App MCP Budgets, Task Streaming, and Shell Completions Decisions (ADR-091 to ADR-095)](0564-m11-multi-app-mcp-budgets-task-streaming-and-completions-decisions.md) — Locked `M11` (`S-1030`, `P-S-17`, `ADR-091`–`ADR-095`) decisions for schema-fair `4,000`-token MCP packing, staged `Atelier` task streaming over SSE and stdio, `foundation::sse_router` eviction, hybrid `clap_complete` shell completions, disjoint module boundaries, and `P-S-17` closeout criteria.
34. [Documentation Initiative Orchestrator Design Decisions](0565-documentation-initiative-orchestrator-design.md) — Locked `grill-with-ui` decisions for Linear Initiative `I-3`: isolated `portal/` Astro 7 + Starlight + Bun site, 20-diagram v3 remapping, Theme Token Matrix, Dual-Mode Graph Viewers, Narration Bundles, and Portal CI Lane.
35. [Portal UI, Editorial, Narration, and Token Design Decisions](0567-portal-ui-and-editorial-design-decisions.md) — Locked Stage 2 `grill-with-ui` decisions for `I-3`: 10-episode two-tier Explainer Episode arc, three-view Infographic Sheets, `uvx edge-tts` Opus/MP3 narration pipeline, `HC Dark`/`HC Light` WCAG AAA tokens, lean `portal/` dependency pins, and `PGaAF/main/.archify/` tracking.
36. [Architecture Semantic Index and Glossary](0598-index.md) — Alphabetical topic index and glossary for ratified architecture specifications.
