---
type: playbook
title: Developer Guide to Domain Modules, Forma Types, and Local CI
description: Developer playbook for building Rust DomainModules, Gather-Decide-Commit pure functions, null-impossible Forma types, expand-contract upgrades, and local CI lanes.
tags: [guides, developer, forma, rust, strata, domain-module, migrations, ci]
timestamp: 2026-12-28
provenance: agent
status: stable
related: [docs/0502, docs/0504, docs/0508, docs/0514, docs/0522, docs/0526, docs/0529, docs/0561, docs/0601, docs/0602, docs/0604, docs/0698]
---

# Developer Guide to Domain Modules, Forma Types, and Local CI

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Overview and Cargo Workspace DAG](#1-overview-and-cargo-workspace-dag)
- [2. Null-Impossible Types and FormaIR Authoring](#2-null-impossible-types-and-formair-authoring)
- [3. Gather-Decide-Commit and DomainModule Implementation](#3-gather-decide-commit-and-domainmodule-implementation)
- [4. Two-Transaction Upgrades and Sidecar Migrations](#4-two-transaction-upgrades-and-sidecar-migrations)
- [5. Local CI Lanes and Structural Guardrails](#5-local-ci-lanes-and-structural-guardrails)
- [6. Navigation](#6-navigation)

</details>

---

## 1. Overview and Cargo Workspace DAG

This guide helps Rust and SQL developers build safe consumer applications inside the 19-crate PGaAF v3 workspace. Eighteen headless crates form `default-members`. The GUI crate `crates/surfaces/desktop-slint` stays separate under Axiom `A8`.

```mermaid
---
title: PGaAF v3 Developer Compiler to CI Pipeline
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
    TOML["Forma TOML Models"]
    IR["FormaIR + 3VL Linter"]
    PKG["FormaPackage (SQL + Rust ADTs)"]
    DM["DomainModule (Gather-Decide-Commit)"]
    UPG["Two-Tx Upgrade + Sidecar"]
    CI["scripts/local-ci.sh"]

    TOML --> IR --> PKG --> DM --> UPG --> CI
```

Diagram summary: Declarative TOML models compile into `FormaIR` and pass the static 3VL linter. `FormaPackage` emits PostgreSQL 19 SQL and Rust types for each `DomainModule`. Changes pass two-transaction upgrades and `scripts/local-ci.sh` before merge.

The workspace dependency graph flows strictly in one direction:

1. `crates/core-axioms` defines Axiom Core `A1` through `A8` types and digests.
2. `crates/decisions/*` holds pure `ledgerdesk`, `atelier`, and `b3zl` decision crates.
3. `crates/forma` compiles TOML models into `FormaPackage` SQL and Rust code.
4. `crates/strata` owns the sole PostgreSQL 19 driver layer and `BoundedManager`.
5. `crates/foundation` holds shared HTTP, SSE, and surface contract types.
6. `crates/surfaces/*` implements eight leaf surfaces (`cli`, `http`, `mcp`, `tui`, `web`, `a2ui`, `rex`, `desktop-slint`).
7. `crates/bin/*` composes `gateway`, `cli`, and `dba-ops` binaries.

Run every new dependency or capability through the five-step Rejection Gate: derivation, falsifiable necessity, binary minimality, executable falsifier, and containment.

## 2. Null-Impossible Types and FormaIR Authoring

PGaAF v3 removes nullable columns from entity tables to stop three-valued logic (`3VL`) bugs.

- Use `FormaTypeRef` variants (`Builtin`, `Domain`, `Enum`) for every typed field.
- Model optional attributes with `OptionalExtensionDef` 1:1 extension tables instead of SQL `NULL` columns.
- Use `runtime.strict_command_receipt_v1` only as a contract-seam composite at routine boundaries. Never store a composite type in a table column.

Compile models and check for zero byte drift after every TOML edit:

```sh
forma build \
  --manifest forma/b3zl/forma.toml \
  --out forma/dist/b3zl \
  --rust-out crates/decisions/b3zl/src/generated.rs \
  --sql-bundle-out sql/kernel/05_b3zl_app.sql

forma check --drift \
  --manifest forma/b3zl/forma.toml \
  --out forma/dist/b3zl \
  --rust-out crates/decisions/b3zl/src/generated.rs \
  --sql-bundle-out sql/kernel/05_b3zl_app.sql
```

Run `forma lint-sql <path.sql>` on standalone query files to catch unsafe 3VL predicates before commit.

## 3. Gather-Decide-Commit and DomainModule Implementation

Every command follows Gather-Decide-Commit inside a `DomainModule` registered in `pgaaf-bin-gateway`.

1. **Gather:** Read a minimal typed `DecisionSlice` through `Strata`.
2. **Decide:** Run a pure Rust function with zero I/O. Return facts, an `OutboxIntent` list, or a typed domain error (`P0001`).
3. **Commit:** Call the PostgreSQL 19 commit routine inside one transaction with `set_config` session trust.

Enforce three commit invariants in every `DomainModule`:

- Pass `PreconditionProof` with the expected `ledger_seq`. On mismatch, return `P0009` with typed `ConflictContext`.
- Hash every command payload into `request_sha256` inside `runtime.command_idempotency`. Reusing a key with different bytes returns `P0010`.
- Keep all post-commit side effects inside `OutboxIntent` rows. Never call external HTTP endpoints inside the transaction.

## 4. Two-Transaction Upgrades and Sidecar Migrations

Schema evolution runs in two separate PostgreSQL 19 transactions so new enum values commit before DDL uses them.

1. **Transaction 1:** Apply enum-only changes from `01_types.sql`.
2. **Transaction 2:** Apply table DDL, facets, and bump `schema_type_epoch`.

For non-null column migrations, use the four-phase `migration_staging` sidecar flow: Expand, Backfill, Cutover, and Contract.

Compare manifests before you deploy any revision:

```sh
forma compat \
  --from old/forma.toml \
  --to new/forma.toml \
  --json \
  --fail-on-breaking
```

Apply and test upgrades with `dba-ops migrate`:

```sh
dba-ops migrate verify-upgrade \
  --dsn "$PGAAF_MIGRATION_DSN" \
  --from-manifest old/forma.toml \
  --to-manifest new/forma.toml \
  --dry-run

dba-ops migrate upgrade \
  --dsn "$PGAAF_MIGRATION_DSN" \
  --from-manifest old/forma.toml \
  --to-manifest new/forma.toml
```

Whenever you edit `sql/kernel/02_runtime_schema.sql`, add a matching idempotent upgrade script in `sql/kernel/migrations/`.

## 5. Local CI Lanes and Structural Guardrails

Run local CI checks before you push any branch. Enable the repository hook once per clone:

```sh
git config core.hooksPath .githooks
./scripts/local-ci.sh --fast
```

| Lane | Purpose |
| --- | --- |
| `static` | Checks workspace builds, clippy, license rules (`deny.toml`), `< 1,500` line file cap, and function complexity `<= 25`. |
| `archify` | Enforces crate layer boundaries against `analysis-baseline.json`. |
| `gui-slint` | Compiles `crates/surfaces/desktop-slint` separately from headless default members. |
| `pg19` | Runs Tier 2 live PostgreSQL 19 harness tests with `plpgsql_check`. |
| `seams` | Tests permissive optional seams (`pgcrypto`, `ltree`, `pgaudit`, `pgvector`, `pg_partman`). |
| `postgis` | Tests isolated `GPL-2.0+` `PostGIS` integration. |
| `chaos` | Runs 3-node failover tests. |
| `pitr` | Runs automated PITR backup and restore drills. |
| `release` | Runs `scripts/release-package.sh --dry-run` with SBOM and OCI checks. |

Keep every source file below `1,500` lines and every function at cyclomatic complexity `25` or lower. Split large files into private cohesion-split modules instead of adding new crates.

## 6. Navigation

- Up: [Guides Documentation Contents](0601-contents.md)
- Previous: [Operator and Admin Production Operations and Security Runbook](0611-operator-admin-production-operations-and-security-runbook.md)
- Next: [End User Guide to Surfaces, Authentication, and Daily Workflows](0614-end-user-surfaces-authentication-and-workflows-guide.md)
- Related: [Build Your First Consumer App in Atelier](0602-build-your-first-consumer-app-in-atelier.md), [Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md)
- Index: [Guides Semantic Index and Glossary](0698-index.md)
