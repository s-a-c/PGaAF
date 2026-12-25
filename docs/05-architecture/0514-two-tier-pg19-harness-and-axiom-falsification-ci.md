---
type: architecture
title: Two-Tier Live PG 19 Test Harness and Axiom Falsification CI
description: Ratified specification and live verification record for the 19-crate Cargo workspace (18 headless default-members), two-node PostgreSQL 19.0 primary and streaming standby harness, and executable A1-A8 falsification suites.
tags: [architecture, postgres19, ci, testing, axioms, ledgerdesk]
timestamp: 2026-12-14
provenance: agent
status: ratified
related: [docs/0501, docs/0502, docs/0504, docs/0507, docs/0508, docs/0511, docs/0513, docs/0538, docs/0598]
---

# Two-Tier Live PG 19 Test Harness and Axiom Falsification CI

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Scope and Status](#1-scope-and-status)
- [2. Harness Topology](#2-harness-topology)
  - [2.1. Tier 1 Isolation](#21-tier-1-isolation)
  - [2.2. Tier 2 Isolation](#22-tier-2-isolation)
- [3. Workspace and Governance Layout](#3-workspace-and-governance-layout)
- [4. Live Axiom Falsification Matrix (A1-A8)](#4-live-axiom-falsification-matrix-a1-a8)
- [5. PostgreSQL 19.0 Live Findings](#5-postgresql-190-live-findings)
- [6. Local Execution and CI Lanes](#6-local-execution-and-ci-lanes)
- [7. Navigation](#7-navigation)

</details>

---

## 1. Scope and Status

This specification records the ratified two-tier PostgreSQL 19.0 test harness and CI pipeline for Linear issue `S-1003` (Milestone `M1`).

Every invariant in `A1` through `A8` runs as an executable Rust test against a live two-node PostgreSQL 19.0 cluster.
No mock database or synthetic SQL parser substitutes for PostgreSQL 19.0 execution.

## 2. Harness Topology

The local and CI harness runs two PostgreSQL 19.0 containers built from `infra/pg19-harness/Dockerfile.pg19` with `plpgsql_check` 2.11.1 and Core `contrib` extensions `btree_gist`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, and `amcheck` (`0547`).

```mermaid
---
title: Two-Tier Live PG 19 Test Harness
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#89b4fa"
    primaryTextColor: "#1e1e2e"
    primaryBorderColor: "#74c7ec"
    lineColor: "#74c7ec"
    secondaryColor: "#cba6f7"
    secondaryTextColor: "#1e1e2e"
    secondaryBorderColor: "#b4befe"
    tertiaryColor: "#94e2d5"
    tertiaryTextColor: "#1e1e2e"
    tertiaryBorderColor: "#89dceb"
    mainBkg: "#89b4fa"
    secondBkg: "#cba6f7"
    tertiaryBkg: "#94e2d5"
    textColor: "#cdd6f4"
    nodeBorder: "#74c7ec"
    clusterBkg: "#313244"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart LR
    subgraph CI["A8 Headless CI / Local Cargo"]
        G1["Static DAG & Purity<br/>static_dag_and_purity.rs"]
        G2["Tier 1 Axioms A1-A5<br/>tier1_axioms.rs"]
        G3["Tier 2 Distributed A4/A6/REPACK<br/>tier2_distributed.rs"]
    end

    subgraph PG19["Two-Node PG 19.0 Harness (Docker Compose)"]
        P["pg19-primary :55432<br/>Template DB + Advisory Lock<br/>Ephemeral Tier 2 DBs"]
        S["pg19-standby :55433<br/>Streaming WAL Standby<br/>WAIT FOR LSN"]
        P -->|"pg_basebackup -R -X stream<br/>synchronous_commit=on"| S
    end

    G1 -.->|"cargo metadata + clippy"| CI
    G2 -->|"SAVEPOINT + RESET ALL"| P
    G3 -->|"SKIP LOCKED + NOTIFY + REPACK"| P
    G3 -->|"WAIT FOR LSN + Read-Your-Writes"| S
```

### 2.1. Tier 1 Isolation

Tier 1 (`crates/conformance/tests/tier1_axioms.rs`) builds one pre-migrated template database (`pgaaf_tier1_template`) under `pg_advisory_lock(19001003)`.
A SHA-256 digest of `sql/kernel/*.sql` is stored in `runtime.schema_migrations` so template changes trigger an automatic rebuild.
Each Tier 1 test runs inside a `SAVEPOINT` on `pgaaf_tier1_work` and finishes with `ROLLBACK` and `RESET ALL`.

### 2.2. Tier 2 Isolation

Tier 2 (`crates/conformance/tests/tier2_distributed.rs`) creates an ephemeral database per test on `pg19-primary`, runs distributed tests with `--test-threads=1`, and drops the database on exit.
This isolates `LISTEN/NOTIFY`, `FOR UPDATE SKIP LOCKED`, `WAIT FOR LSN`, and `REPACK (CONCURRENTLY)` across real committed transactions.

## 3. Workspace and Governance Layout

The root manifest (`Cargo.toml`) defines 19 workspace members (18 headless `default-members` plus `surfaces/desktop-slint`) matching `0502` §6.3 and `0522`:

| Layer | Crates | PG Driver Allowed | In `default-members` |
| --- | --- | --- | --- |
| Core & Domain | `core-axioms`, `decisions/{ledgerdesk,atelier,b3zl}`, `forma`, `foundation` | No | Yes |
| Database Runtime | `strata` | Yes (`tokio-postgres`, `deadpool-postgres`) | Yes |
| Headless Surfaces | `surfaces/{cli,http,mcp,tui,web,a2ui,rex}` | No | Yes |
| GUI Surface | `surfaces/desktop-slint` | No | No (`A8` partition) |
| Composition Binaries | `bin/gateway`, `bin/dba-ops` | Via `strata` | Yes |
| CLI Binary | `bin/cli` | No | Yes |
| Falsification Suite | `conformance` | Dev-only | Yes |

Governance files enforce static rules alongside Cargo tests:

- `deny.toml` enforces permissive license rules, scopes Slint exceptions, and bans `libpq-sys`, `pq-sys`, `libdbus-sys`, `openssl-sys`, and `postgres-types` (outside `strata`/`conformance`).
- `crates/decisions/{ledgerdesk,atelier,b3zl}/clippy.toml` forbid `std::fs`, `std::net`, `std::process`, `std::time::SystemTime`, and `std::env::var`.

## 4. Live Axiom Falsification Matrix (A1-A8)

| Axiom | Test Target | Live Proof and Negative Control |
| --- | --- | --- |
| `A1` | `tier1_axioms::a1_temporal_without_overlaps_rejects_overlap_with_23p01` + `a1_no_stored_composite_table_columns_across_all_schemas` | Inserts overlapping `tstzrange` into `desk.resource_reservation` (`WITHOUT OVERLAPS`, SQLSTATE `23P01`) and verifies zero stored composite columns across all schemas (`0526`). |
| `A2` | `tier1_axioms::a2_rls_force_multi_instance_system_user_parity_and_quotas` | Verifies `FORCE RLS`, 0 worker-owned tables, pinned `search_path = pg_catalog, pg_temp`, multi-instance tenant isolation, subscription quotas, and blocked `set_config` spoof by `pgaaf_direct_operator` (`42501`). |
| `A3` | `tier1_axioms::a3_ledger_immutability_dual_keys_not_null_and_4phase_sidecar_migration` | Verifies 0 nullable columns, proves a nullable negative-control table triggers detection, verifies per-leaf `ENABLE ALWAYS` triggers, dual keys, 4-phase sidecar migration, and `P0007` under `session_replication_role = replica`. |
| `A4` | `static_dag_and_purity` + `tier1_axioms::a4_*` + `tier2_distributed::a4_*` | Verifies pure deterministic `Decide`, `ON CONFLICT DO SELECT FOR UPDATE` replay, `P0010` payload conflict, `EXECUTE`-only outbox worker, concurrent `SKIP LOCKED` leases, `ack`, and 3-attempt `dlq`. |
| `A5` | `tier1_axioms::a5_pg_depend_plpgsql_check_discover_surface_error_catalog_and_gateway_handshake` | Verifies `pg_depend` on `BEGIN ATOMIC`, 0 `plpgsql_check` errors, `discover_surface('mcp', 3, 'core') <= 4,000` tokens, gateway handshake, and `23514` rejection of pruned `P0008` and `P0014`. |
| `A6` | `tier2_distributed::a6_*` | Verifies `LISTEN/NOTIFY` on `pgaaf_policy_epoch`, `WAIT FOR LSN` returning `'success'` on standby and `'not in recovery'` on primary, `PgLsn` SQLi rejection, and failover `timeline_id` fencing. |
| `A7` | `static_dag_and_purity::a7_*` + `negative_controls_*` | Verifies zero PG drivers in surfaces and `bin/cli` via `cargo metadata`, plus a mutated-graph negative control. |
| `A8` | `static_dag_and_purity::a8_*` + `tier1_axioms::a8_core_contrib_extensions_and_operator_only_introspection` + `.github/workflows/ci.yml` | Verifies `pgaaf-surface-desktop-slint` exclusion from `default-members`, Core `contrib` extensions + operator-only introspection (`0547`), mutated-partition negative control, and isolated `gui-slint-lane`. |
| PG 19 Ops | `tier2_distributed::pg19_online_repack_concurrently` | Executes native `REPACK (CONCURRENTLY) desk.work_item USING INDEX work_item_pkey` and verifies row preservation. |

## 5. PostgreSQL 19.0 Live Findings

Running the harness against live PostgreSQL 19.0 surfaced three real runtime behaviors that static review would miss:

1. **Parent-targeted DML on partitioned ledgers requires `FOR EACH ROW` leaf triggers.** Statement-level `BEFORE DELETE` triggers on leaf partitions do not fire when a query targets the parent partitioned table. `runtime.ensure_ledger_partition()` attaches `BEFORE UPDATE OR DELETE FOR EACH ROW` plus `BEFORE TRUNCATE FOR EACH STATEMENT` with `ENABLE ALWAYS` on every leaf.
2. **`FORCE ROW LEVEL SECURITY` applies to `pgaaf_migration_owner` during seeding.** `runtime.contract_metadata` requires an explicit `FOR ALL TO pgaaf_migration_owner` policy so migration scripts can register operations under `FORCE RLS`.
3. **`plpgsql_check_function(oid)` returns `SETOF text`.** Conformance queries join `LATERAL plpgsql_check_function(p.oid) AS msg` directly rather than selecting a composite field.

## 6. Local Execution and CI Lanes

Run the full harness locally from the `main` worktree:

```bash
docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait
cargo clippy --all-targets -- -D warnings
cargo test --package pgaaf-conformance --test static_dag_and_purity
cargo test --package pgaaf-conformance --test tier1_axioms -- --nocapture
cargo test --package pgaaf-conformance --test tier2_distributed -- --test-threads=1 --nocapture
docker compose -f infra/pg19-harness/docker-compose.yml down -v
```

Local CI runs through `./scripts/local-ci.sh` (`--lane static`, `--lane archify`, `--lane pg19`, `--lane seams`, `--lane gui`).

GitHub Actions (`.github/workflows/ci.yml`) runs four jobs:

- `a8-headless-ci`: runs clippy, per-surface crate tests (`pgaaf-forma`, `web`, `tui`, `a2ui`, `rex`), `forma check --drift` for `ledgerdesk`, `atelier`, and `b3zl`, `static_dag_and_purity`, headless `cargo-deny`, two-node PG 19 Compose boot, Tier 1, Tier 2, Waves 1–6 (`wave1_surfaces`, `wave2_surfaces`, `wave3_surfaces`, `wave4_consumer_apps`, `wave5_interactive_atelier`, `wave6_b3zl_and_atelier_ast`), and `m8_1_self_upgrade_compat`.
- `gui-slint-lane`: runs `cargo clippy -p pgaaf-surface-desktop-slint --all-targets -- -D warnings`, `cargo test --package pgaaf-surface-desktop-slint`, and workspace `cargo-deny` in isolation.
- `optional-seams-lane`: builds `Dockerfile.pg19-seams`, boots `docker-compose.seams.yml`, and runs `optional_seams` Gate 4 and Gate 5 falsifiers.
- `archify-structural-gate`: runs Archify Rust structural analysis (`--config archify.config.json --baseline analysis-baseline.json --fail-on warning`, per `0546`).

## 7. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Wave 2 Server-Driven Hypermedia Web UI and Ratatui TUI](0513-wave2-hypermedia-web-ui-and-ratatui-tui.md)
- Next: [PGaAF v3 Architecture, Tracker, and EGM Alignment Decisions](0538-alignment-and-reconciliation-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
