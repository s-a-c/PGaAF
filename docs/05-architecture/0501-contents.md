---
type: contents
title: Architecture Documentation Contents
description: Structural contents page and reading order for ratified PGaAF v3 architecture specifications.
tags: [architecture, documentation, contents]
timestamp: 2026-12-20
provenance: agent
status: stable
related: [docs/01, docs/0502, docs/0504, docs/0507, docs/0508, docs/0511, docs/0513, docs/0514, docs/0515, docs/0516, docs/0517, docs/0518, docs/0519, docs/0520, docs/0521, docs/0522, docs/0523, docs/0524, docs/0526, docs/0527, docs/0528, docs/0529, docs/0598]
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

1. [Ratified Axiom Core (A1-A8), Rejection Gate, and Cargo Workspace DAG](0502-axiom-core-rejection-gate-and-workspace-dag.md) — Final normative wording, mechanical falsification tiers, five-gate Rejection Gate, and single Cargo workspace crate DAG (`S-999`).
2. [Gather-Decide-Commit ABI, Outbox RLS, and Optimistic Concurrency](0504-gather-decide-commit-abi-and-outbox-rls.md) — Ratified Rust and PG 19 ABIs for pure `Decide`, `ledger_seq` optimistic concurrency, `ON CONFLICT DO SELECT` idempotency, `pgaaf_outbox_worker` `FORCE RLS`, and `is_trusted_pooled_session()` (`S-1000`).
3. [Runtime Contract Metadata, Surface Discovery, and Pruned Error Catalog DDL](0507-contract-metadata-discover-surface-and-error-catalog.md) — Normative PG 19 DDL for `runtime.contract_metadata`, `runtime.v_contract_realization`, `runtime.discover_surface()`, `runtime.principal_bindings`, and pruned v3 `runtime.error_catalog` (`S-1001`).
4. [Forma Input IR, Native PG 19 DDL Target, and NOT NULL Sidecar Migrations](0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md) — Normative `Forma` TOML IR, content-addressed `FormaPackage`, dual PG 19 and Rust codegen, static SQL 3VL linter, and four-phase `NOT NULL` sidecar migrations (`S-1004`).
5. [Wave 1 Surface Contracts: CLI, HTTP/OpenAPI, and Core MCP 2026-07-28](0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md) — Normative Wave 1 OAuth 2.1 Bearer auth, HTTP/OpenAPI 3.1, CLI `clap` dispatch, Core MCP `2026-07-28` (`stdio` + Streamable HTTP, `<= 4,000` tokens), and the `LedgerDesk` reference domain (`S-1005`).
6. [Wave 2 Server-Driven Hypermedia Web UI and Ratatui TUI](0513-wave2-hypermedia-web-ui-and-ratatui-tui.md) — Ratified Wave 2 `axum` + `maud` Variant A hypermedia contract (`<= 2 KB` inline SSE swapper, zero JS bundler) and responsive wrapped `ratatui` TUI (`S-1006`).
7. [Two-Tier Live PG 19 Test Harness and Axiom Falsification CI](0514-two-tier-pg19-harness-and-axiom-falsification-ci.md) — Ratified 19-crate Cargo workspace (18 headless `default-members` including `decisions/atelier` and `decisions/b3zl`, plus `surfaces/desktop-slint`), two-node PostgreSQL 19.0 primary and streaming standby Docker Compose harness, and executable `A1`–`A8` falsification suites (`S-1003`, `0522`).
8. [PGaAF v3 Architecture, Tracker, and EGM Alignment Decisions](0515-alignment-and-reconciliation-decisions.md) — Ratified reconciliation decisions across Linear `I-2`, `docs/05-architecture/`, live M1 code, EGM contracts, local Homebrew `postgresql@19` Tier 1, dual `BIGINT` + `uuidv7()` keys, and composite `(tenant_id, app_instance_id)` multi-instance tenancy (`S-1008`).
9. [Milestone M2 Forma Implementation Seam Decisions](0516-m2-forma-implementation-decisions.md) — Ratified `S-1009` implementation seams covering UTC `bucket_day` idempotency partitions, composite dual-key PK/FKs, zero-`NULL` `contract_task_bindings`, the `forma` CLI seam, and domain `FORCE RLS` hardening (`S-1009`).
10. [Milestone M3 Wave 1 Implementation Seam Decisions](0517-m3-wave1-implementation-decisions.md) — Ratified `S-1010` implementation seams covering pure-Rust MCP `2026-07-28`, headless Ed25519 JWKS + `TokenStore`, shared `SurfaceBackend` seam, and `LedgerDesk` Wave 1 ops (`S-1010`).
11. [Milestone M4 Wave 2 Implementation Seam Decisions](0518-m4-wave2-implementation-decisions.md) — Ratified `S-1011` implementation seams covering `pgaaf_session` cookie auth, Forma `pgaaf_work_item_created` notifications, shared 50ms `CoalescedEventStream`, `build_web_router`, and `pgaaf tui --smoke` (`S-1011`).
12. [Milestone M5 Wave 3 Implementation Seam Decisions](0519-m5-wave3-implementation-decisions.md) — Ratified `S-1012` implementation seams covering schema `3.2` discovery, `build_a2ui_router`, `pgaaf rex emit-lua` + pre-runtime env scrubbing, unconditional Slint Skia renderer, and `pgaaf-desktop` (`S-1012`).
13. [PGaAF v3 Architecture Drift Reconciliation Decisions](0520-drift-reconciliation-decisions.md) — Ratified reconciliation decisions closing all 13 spec-vs-code drift clusters (`tokio-postgres-rustls` TLS/mTLS, strict `foundation`-only surface edges, Wave 1 wire fixes, `dba-ops` partition maintenance, and baseline spec back-port).
14. [Post-M5 Backlog Wave Design Decisions (S-1015 to S-1018)](0521-post-m5-backlog-wave-decisions.md) — Locked design seams for OAuth 2.1 CLI auth + OS keyring (`S-1015`), dynamic nested `clap` subcommands (`S-1016`), MCP `2026-07-28` Tasks (`S-1017`), and Forma `FOREIGN KEY ... PERIOD` codegen (`S-1018`).
15. [Wave 4 First-Party Consumer Apps Design Decisions (Atelier and B3ZL)](0522-wave4-atelier-b3zl-design-decisions.md) — Locked Wave 4 scope (`Atelier` building `B3ZL`), generic `Forma` command codegen, pluggable `DomainModule` gateway registry, schema-driven `Web`/`TUI`/`A2UI` projection, and `atelier`/`b3zl` domain slices.
16. [Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring Decisions](0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md) — Locked Wave 5 (`M7`, `S-1026`) capability-gated `TUI` and `Desktop-Slint` schema switchers, schema-scoped `Web` SSE + `Forma Preview Seam`, `dba-ops migrate apply-atelier`, and `M8`/`M8.1` charting boundaries.
17. [Archify Findings Resolution Design](0524-archify-findings-resolution-design.md) — Structural remediation and `analysis-baseline.json` acceptance policy for the blocking Archify Rust boundary gate.
18. [PostgreSQL 19 Custom Datatypes Architecture for PGaAF v3](0526-pg19-custom-datatypes-architecture-design.md) — Unified PG 19 and Rust custom-datatype design covering flat tables, Contract-Seam Composite `runtime.strict_command_receipt_v1`, `OptionalExtensionDef` vs `SidecarDef::VerticalExtension`, minimal `FormaTypeRef` (`Builtin | Domain | Enum`), two-transaction `01_types.sql`, `PgWire<T>`, and `TypeCatalog` `$defs`.
19. [Wave 6 Deep B3ZL Domain and Atelier SQL AST Projections Decisions (M8)](0527-wave6-b3zl-domain-and-atelier-ast-projections-decisions.md) — Locked Wave 6 (`M8`, `S-1027`) decisions covering normalized read-only derived `Atelier` SQL AST projections, dual-layer `B3ZL` DAG cycle detection, `b3zl.warp_link` dual `FOREIGN KEY ... PERIOD` (`NO ACTION`) constraints, Core `pg_trgm` plus Gate 5 `pgvector` search, and generic `FormaIR` compiler seams.
20. [GLOSSARY.md Domain Model and ADR Reconciliation Decisions](0528-glossary-and-adr-reconciliation-decisions.md) — Multi-context `GLOSSARY-MAP.md` topology (`GLOSSARY.md`, `forma/atelier/GLOSSARY.md`, `forma/b3zl/GLOSSARY.md`), term disambiguation, Waves 1–6 glossary parity, and active `05xx`/`03xx` drift reconciliation.
21. [Milestone M8.1 Atelier Self-Upgrade and Compatibility Reports Decisions (ADR-022, ADR-032, ADR-033)](0529-m8-1-atelier-self-upgrade-and-compatibility-reports-decisions.md) — Locked `M8.1` (`S-1037`) decisions covering diff-driven expand/contract upgrades, pure-Rust `pgaaf_forma::compat` breaking-change gates, append-only `migration_action` rollback ledger, guarded `Atelier` self-upgrades, and dry-run rollback verification reports.
22. [Architecture Semantic Index and Glossary](0598-index.md) — Alphabetical topic index and glossary for ratified architecture specifications.
