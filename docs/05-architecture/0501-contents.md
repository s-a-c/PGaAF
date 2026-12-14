---
type: contents
title: Architecture Documentation Contents
description: Structural contents page and reading order for ratified PGaAF v3 architecture specifications.
tags: [architecture, documentation, contents]
timestamp: 2026-12-14
provenance: agent
status: ratified
related: [docs/01, docs/0502, docs/0504, docs/0507, docs/0598]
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
4. [Architecture Semantic Index and Glossary](0598-index.md) — Alphabetical topic index and glossary for ratified architecture specifications.
