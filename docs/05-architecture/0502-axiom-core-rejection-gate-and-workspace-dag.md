---
type: spec
title: Ratified Axiom Core (A1-A8), Rejection Gate, and Cargo Workspace DAG
description: Normative PGaAF v3 ratification of the eight-axiom core, mechanical falsification tiers, five-gate Rejection Gate, and single Cargo workspace crate DAG.
tags: [architecture, axioms, rejection-gate, rust, postgresql, pg19, spec]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0302, docs/0307, docs/0308, docs/0311, docs/0314, docs/0316, docs/0317, docs/0501, docs/0598]
---

# Ratified Axiom Core (A1-A8), Rejection Gate, and Cargo Workspace DAG

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. A3 Trigger Boundary and attnotnull Sidecar Scope (q1)](#41-a3-trigger-boundary-and-attnotnull-sidecar-scope-q1)
  - [4.2. A7 Cargo Workspace Crate DAG and Gateway-Only Surfaces (q2)](#42-a7-cargo-workspace-crate-dag-and-gateway-only-surfaces-q2)
  - [4.3. Falsifiable Minimality Rule for Rejection Gate 3 (q3)](#43-falsifiable-minimality-rule-for-rejection-gate-3-q3)
  - [4.4. A8 Headless CI Partitioning and cargo-deny Governance (q4)](#44-a8-headless-ci-partitioning-and-cargo-deny-governance-q4)
  - [4.5. Complete Eight-Axiom Table and Verification Tiers (q5)](#45-complete-eight-axiom-table-and-verification-tiers-q5)
- [5. Routine Choices](#5-routine-choices)
- [6. Normative Ratification Reference](#6-normative-ratification-reference)
  - [6.1. Normative Eight-Axiom Core (A1-A8)](#61-normative-eight-axiom-core-a1-a8)
  - [6.2. Five-Gate Mechanical Rejection Gate](#62-five-gate-mechanical-rejection-gate)
  - [6.3. Single Cargo Workspace Crate DAG and CI Partition](#63-single-cargo-workspace-crate-dag-and-ci-partition)
- [7. Verified Facts](#7-verified-facts)
- [8. Risks](#8-risks)
- [9. Deferred and Downstream Blocker Handoff](#9-deferred-and-downstream-blocker-handoff)
- [10. Open Threads](#10-open-threads)

</details>

---

## 1. Summary

This specification ratifies the normative wording, mechanical falsification tests, five-gate **Rejection Gate**, and single Cargo workspace crate DAG for PGaAF (PostgreSQL-as-Application-Framework) v3 (`S-999`). All six interactive interview decisions selected Option A (`q1`–`q5` locked in §4, `q6` recorded in §5) over server-only PostgreSQL 19.0 and Rust. This ratification resolves Stage 2b EGM Goldfish blockers `B1`, `B4` (staging scope), and `B5` ([0316-stage2-egm-goldfish-synthesis.md](../03-research/0316-stage2-egm-goldfish-synthesis.md)). It unblocks downstream tickets `S-1000` through `S-1004` ([0317-stage3-linear-initiative-and-wayfinder-map.md](../03-research/0317-stage3-linear-initiative-and-wayfinder-map.md)) and incorporates all findings from the post-grill `/egm-review` audit.

## 2. Terms

Canonical domain definitions reside in [GLOSSARY.md](../../GLOSSARY.md):

- **Axiom Core:** The minimal set of eight falsifiable PostgreSQL 19 and Rust invariants (`A1`–`A8`) governing every kernel and workspace crate. Avoid: `CORE profile`, `v2 baseline`.
- **Composition Binary:** A runnable binary crate under `crates/bin/*` that connects library crates and surface adapters for deployment or operator tasks. Avoid: `monolith`, `surface driver`.
- **Headless Workspace Partition:** The Cargo root `default-members` set covering all non-GUI crates so `A8` CI runs without desktop GUI libraries. Avoid: `multi-repo workspace`, `split lockfile`.
- **Leaf Surface Crate:** A library crate under `crates/surfaces/*` that depends only on `crates/foundation` and carries zero PostgreSQL driver dependencies. Avoid: `adapter host`, `fat client`.
- **Null-Impossible Domain:** A domain attribute that forbids `NULL` at both type and column level so absence projects through Rust `Option<T>` and `Result<T, E>`. Avoid: `nullable core column`.
- **Rejection Gate:** The five-step mechanical gate that blocks any proposed capability outside the **Axiom Core** unless derivation, impossibility, minimality, falsifiability, and containment pass. Avoid: `soft guideline`, `optional rule`.
- **Sidecar Migration Table:** A 1:1 primary-keyed `NOT NULL` table in the `migration_staging` schema used to backfill new attributes without nullable domain columns. Avoid: `nullable staging column`.

Key runtime symbols referenced below: `discover_surface()` is the `SECURITY INVOKER` SQL contract-discovery routine joining `pg_catalog` with `runtime.contract_metadata`. `runtime.outbox` holds post-commit transactional outbox rows. `P0007` is the custom PGaAF SQLSTATE for forbidden fact-ledger mutation. `principal_policy_epoch` is the monotonic policy revision counter incremented on role revocation (contract owned by `S-1001` and `S-1002`). Surface rollout waves sequence Wave 1 (`cli`, `http`, `mcp`), Wave 2 (`tui`, `web`), and Wave 3 (`a2ui`, `rex`, `desktop-slint`).

## 3. Why

Earlier v3 drafts left conflicting crate graphs between [0308-rust-only-all-surfaces-contradiction-analysis.md](../03-research/0308-rust-only-all-surfaces-contradiction-analysis.md) and [0314-stage2-architecture-grill-decisions.md](../03-research/0314-stage2-architecture-grill-decisions.md). They also left an invalid superuser trigger claim in `A3`, subjective Gate 3 overlap wording, and an unpartitioned `A8` CI boundary. Ratifying these decisions in `S-999` locks one single baseline before `S-1000` through `S-1004` specify Wave 1 ABIs, catalog DDL, causal routing, CI harnesses, and `Forma` migrations.

## 4. Locked Decisions

### 4.1. A3 Trigger Boundary and attnotnull Sidecar Scope (q1)

**Decision:** **Option A — Require `BEFORE UPDATE OR DELETE FOR EACH ROW` plus `BEFORE TRUNCATE FOR EACH STATEMENT` with `ENABLE ALWAYS TRIGGER` on every leaf partition as accidental-DML protection (updated per live PG 19.0 finding in `0514` §5 and `0538` §4.2), plus enforced `NOT NULL` across 100% of domain and `migration_staging` 1:1 PK sidecar tables with zero CI allowlists.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Accidental-DML trigger + 100% NOT NULL sidecars (zero allowlists)** | mixed | good | good | good |
| B: Accidental-DML trigger + nullable `migration_staging` CI allowlist | good | mixed | mixed | good |
| C: Adversarial superuser wall via external WORM WAL archival + sidecars | poor | mixed | mixed | poor |

- **Why A won (and weakest axis):** Option A removes the false superuser immutability claim ([0316](../03-research/0316-stage2-egm-goldfish-synthesis.md) §3 #1). It keeps enforced `NOT NULL` unconditional across every domain and `migration_staging` table without CI carve-outs. Its weakest axis is UX. Expand migrations without static defaults must create a 1:1 primary-key **Sidecar Migration Table** in `migration_staging` instead of adding one nullable column. Post-backfill convergence uses either a permanent 1:1 vertical extension table or a `Forma`-managed dual-write plus atomic shadow-table swap (`S-1004`), and forbids `LEFT JOIN` reads of unbackfilled rows.
- **Why B lost:** An allowlist for nullable staging columns weakens the `A3` catalog falsifier and lets temporary nulls leak into production queries.
- **Why C lost:** External WORM WAL archival adds infrastructure cost and complexity outside the minimal PostgreSQL 19 and Rust core.

### 4.2. A7 Cargo Workspace Crate DAG and Gateway-Only Surfaces (q2)

**Decision:** **Option A — Sibling library DAG (`forma`, `strata`, `decisions/*`, and `foundation` depend only on `core-axioms`, while `crates/surfaces/*` depend only on `foundation` with zero PG drivers) composed solely in `crates/bin/*` (`gateway`, `cli`, `dba-ops`). Route CLI and TUI through the Rust HTTP gateway (OAuth 2.1 Bearer) and isolate direct PG 19 operator tasks to `crates/bin/dba-ops` (`sslmode=verify-full`, mTLS `cert` auth, and `SYSTEM_USER`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Sibling library DAG + gateway-only surfaces + `crates/bin/dba-ops`** | mixed | good | good | good |
| B: Layered library DAG (`surfaces -> foundation -> strata -> core-axioms`) | good | mixed | poor | good |
| C: Sibling library DAG without `crates/bin/dba-ops` (external `psql` only) | mixed | good | mixed | good |

- **Why A won (and weakest axis):** A sibling library DAG lets `cargo metadata` check with zero exceptions that no crate in `crates/surfaces/*` or `crates/foundation` transitively links any PostgreSQL driver. It resolves the [0308](../03-research/0308-rust-only-all-surfaces-contradiction-analysis.md) §5 versus [0314](../03-research/0314-stage2-architecture-grill-decisions.md) §1 DAG conflict and avoids the `tokio-postgres` `OAUTHBEARER` gap without C `libpq`. Its weakest axis is UX: local CLI and TUI runs require a reachable HTTP gateway instead of direct database sockets.
- **Why B lost:** Linking `foundation` to `strata` pulls PostgreSQL driver crates into the transitive dependency tree of every surface and weakens `A7` to a convention lint.
- **Why C lost:** Dropping `crates/bin/dba-ops` pushes repeatable operator bootstrap and mTLS maintenance tasks outside the typed Rust workspace.

### 4.3. Falsifiable Minimality Rule for Rejection Gate 3 (q3)

**Decision:** **Option A — Two-part binary rule. First, every public crate, SQL object, or protocol message added by the proposal must be required to turn Gate 2's test green (minimal-ablation irreducibility). Second, zero non-Rust runtime languages, second databases, or external non-Rust daemons enter the core workspace or `A8` CI image.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Binary minimal-ablation proof + zero-new-runtime rule** | good | good | good | good |
| B: Numeric complexity cap (`<= 1` crate, `<= 500` LOC) + zero-new-runtime | mixed | poor | mixed | good |
| C: Zero-new-runtime only (merge overlap into Gate 1, four gates total) | good | mixed | mixed | good |

- **Why A won:** Best on every axis. It replaces the subjective "80% overlap" wording ([0316](../03-research/0316-stage2-egm-goldfish-synthesis.md) §3 #6) with two decidable binary tests. It prevents bundled scope creep, keeps all five gates distinct, and blocks polyglot runtime creep.
- **Why B lost:** Arbitrary crate and line-count caps reject valid narrow extensions while admitting noisy workarounds split across files.
- **Why C lost:** Collapsing Gate 3 into Gate 1 blurs derivation (can `A1`–`A8` express it?) with minimality (is every added component irreducible and runtime-clean?).

### 4.4. A8 Headless CI Partitioning and cargo-deny Governance (q4)

**Decision:** **Option A — Place all headless crates (`core-axioms`, `forma`, `strata`, `decisions/*`, `foundation`, `conformance`, all headless surfaces across Waves 1–3, and `crates/bin/*`) in root `Cargo.toml` `default-members`. `A8` CI runs `cargo test` (default members), the `cargo metadata` DAG falsifier, and `cargo deny check` inside a minimal Rust and PG 19 container. `crates/surfaces/desktop-slint` remains in `members` under a separate GUI CI job with explicit `cargo-deny` license approval in root `deny.toml` (covering Slint GPLv3/commercial licensing).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `default-members` headless partition + separate GUI CI lane** | good | good | mixed | good |
| B: Full `cargo test --workspace` with GUI dev libraries in `A8` container | good | mixed | mixed | mixed |
| C: Split `desktop-slint` into a second Cargo workspace and `Cargo.lock` | poor | poor | poor | mixed |

- **Why A won (and weakest axis):** Partitioning through `default-members` keeps one Cargo workspace and one `Cargo.lock`. It keeps the `A8` Rust and PostgreSQL 19 container free of `wayland`, `x11`, and `fontconfig` packages. Its weakest axis is risk: running bare `cargo test` skips compiling `desktop-slint` until the GUI CI job or `cargo test --workspace` executes.
- **Why B lost:** Installing desktop GUI libraries into the `A8` container violates the minimal Rust and PG 19 toolchain boundary.
- **Why C lost:** Splitting `Cargo.lock` recreates the v2 multi-lockfile drift removed by `ADR-054` excision ([0308](../03-research/0308-rust-only-all-surfaces-contradiction-analysis.md) §5).

### 4.5. Complete Eight-Axiom Table and Verification Tiers (q5)

**Decision:** **Option A — Ratify the complete eight-axiom normative table (`A1`–`A8`) now in `S-999` with explicit Tier 1 versus Tier 2 falsification mapping. Tier 1 runs local PG 19 `TEMPLATE` + `SAVEPOINT` and `cargo` checks, while Tier 2 runs ephemeral databases on two-node PG 19 primary + standby. Include all [0316](../03-research/0316-stage2-egm-goldfish-synthesis.md) corrections for `A2`, `A5`, and `A6`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Ratify all eight axioms (`A1`–`A8`) + Tier 1/Tier 2 mapping now** | good | good | good | good |
| B: Ratify only `A3`, `A7`, `A8`, and Gate 3 now and defer `A2`/`A5`/`A6` | mixed | mixed | poor | good |

- **Why A won:** Best on every axis. It locks one consistent baseline before `S-1000` through `S-1004` start.
- **Why B lost:** Leaving `A2`, `A5`, and `A6` in stale draft wording risks conflicting contracts across `S-1000` through `S-1004`.

## 5. Routine Choices

- **Normative artifact placement and root glossary (`q6` -> Option A):** Publish this ratified specification at `docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md` with navigation files ([0501-contents.md](0501-contents.md), [0598-index.md](0598-index.md)). Update root [01-contents.md](../01-contents.md) and [98-index.md](../98-index.md), add a ratified-by link in [0311-irreducible-axiom-core-and-concepts-brief.md](../03-research/0311-irreducible-axiom-core-and-concepts-brief.md), and initialize root [GLOSSARY.md](../../GLOSSARY.md).

## 6. Normative Ratification Reference

### 6.1. Normative Eight-Axiom Core (A1-A8)

Every PGaAF v3 crate, schema, migration, and runtime surface MUST satisfy all eight axioms below. **Tier 1** tests run fast local PG 19 `TEMPLATE` + `SAVEPOINT` rollbacks and `cargo` checks. **Tier 2** tests run ephemeral databases on a two-node PG 19 primary + streaming standby stack because `SAVEPOINT` cannot test `LISTEN/NOTIFY`, `WAIT FOR LSN`, or `REPACK (CONCURRENTLY)`.

| ID | Axiom | Normative Invariant | Mechanical Falsification Test | Tier |
| --- | --- | --- | --- | --- |
| **A1** | **PG 19 Relational Authority** | PostgreSQL 19 MUST own all writes and enforce every `CHECK`, `FOREIGN KEY`, `UNIQUE`, `EXCLUDE`, and `WITHOUT OVERLAPS` rule inside ACID transactions. | Direct `psql` writes bypassing Rust MUST fail with `SQLSTATE 23xxx` on 100% of constraint-violating inputs and `22xxx` on invalid type or range inputs. | Tier 1 |
| **A2** | **Non-Superuser Fail-Closed RLS** | Every runtime role, `pgaaf_kernel_exec`, and `pgaaf_outbox_worker` MUST use `NOSUPERUSER NOBYPASSRLS NOINHERIT`. `pgaaf_kernel_exec` and `pgaaf_outbox_worker` MUST own zero tables (`pg_class.relowner`). Every domain table, `migration_staging.*`, `runtime.outbox`, and `runtime.contract_metadata` MUST enforce `ENABLE` and `FORCE ROW LEVEL SECURITY`. Every `SECURITY DEFINER` routine MUST pin `SET search_path = pg_catalog, pg_temp`. Pooled gateways MUST use `RecyclingMethod::Clean`, `set_config(..., true)`, and `session_user` checks in `is_trusted_pooled_session()`. `crates/bin/dba-ops` MUST enforce `sslmode=verify-full` and separate `pgaaf_migration_owner` from routine `SYSTEM_USER` tasks. | `pg_roles` returns zero `rolsuper` or `rolbypassrls` runtime or worker roles. `pg_class` checks `relrowsecurity AND relforcerowsecurity` on all governed tables and zero tables owned by worker roles. Non-system, non-extension `pg_proc` (`pg_depend`) returns zero `SECURITY DEFINER` routines lacking pinned `proconfig` `search_path`. Direct `set_config('app.*', ...)` under non-pooled or direct mTLS roles fails to elevate visibility. `pgaaf_outbox_worker` reads zero non-outbox user tables (excluding `pg_catalog` and `information_schema`). | Tier 1 |
| **A3** | **Append-Only Fact Ledger and Null-Impossible Domain** | Accepted writes MUST append immutable facts and update `NOT NULL` domain columns. Fact ledgers MUST enforce `REVOKE UPDATE, DELETE, TRUNCATE` plus per-leaf `BEFORE UPDATE OR DELETE FOR EACH ROW` and `BEFORE TRUNCATE FOR EACH STATEMENT` triggers with `ENABLE ALWAYS TRIGGER` as accidental-DML protection (not an adversarial superuser boundary; see `0514` §5 and `0538` §4.2). Expand backfills without static defaults MUST use 1:1 PK **Sidecar Migration Tables** in `migration_staging`. Convergence MUST use permanent vertical extension or `Forma` dual-write plus shadow-table swap with zero `LEFT JOIN` reads of unbackfilled rows. Absence MUST project through Rust `Option<T>` and `Result<T, E>`. | Runtime roles attempting `UPDATE`, `DELETE`, or `TRUNCATE` fail with `SQLSTATE 42501`. `pgaaf_migration_owner` and superuser (including under `SET session_replication_role = replica`) fail with `SQLSTATE P0007`. Across domain schemas and `migration_staging`, 100% of columns (`relkind IN ('r', 'p')`, `attnum > 0`, `NOT attisdropped`) satisfy `attnotnull = true` and `pg_constraint` (`contype = 'n' AND convalidated = true`) with zero allowlists. Operational `runtime.*` tables follow `S-1000`/`S-1001` DDL rules. | Tier 1 |
| **A4** | **Pure Decision, Atomic Commit, Outbox Effect** | Mutations MUST split into pure deterministic Rust `Decide` crates (`crates/decisions/*`), single-transaction PG 19 `Commit` with optimistic precondition checks, and post-commit `FOR UPDATE SKIP LOCKED` delivery via `pgaaf_outbox_worker`. | `cargo metadata` checks that `crates/decisions/*` carry zero async runtime or I/O crate dependencies (`tokio`, `async-std`, `smol`, `reqwest`, DB drivers). `#![no_std]` (`extern crate alloc`) or `cargo clippy -- -D clippy::disallowed-types -D clippy::disallowed-methods` (`clippy.toml`) forbids `std::net`, `std::fs`, `std::env`, `std::process`, and `std::time::SystemTime`. Aborted commits leave zero `runtime.outbox` rows. | Tier 1 + Tier 2 |
| **A5** | **Single Live Meta-Circular Catalog** | Every operation, type, policy, and error MUST map from `pg_catalog` joined with `runtime.contract_metadata` under `FORCE RLS`. `BEGIN ATOMIC` (`LANGUAGE SQL`) MUST bind at parse time via `pg_depend`, while `plpgsql_check v2.11+` MUST check `LANGUAGE plpgsql` routines. Surfaces MUST NOT execute raw SQL strings. | Emitted surface manifest matches `discover_surface()` with zero diff. `to_regtype()` and `plpgsql_check` pass with zero errors. Pooled `discover_surface()` hides unauthorized operations via `FORCE RLS`. | Tier 1 |
| **A6** | **Commit-Monotonic Causal Observation** | Reads MUST observe committed transactions only and advance monotonically by `(timeline_id, lsn)` (`TLI`, `LSN`). Gateways MUST capture `timeline_id` from `pg_control_checkpoint().timeline_id` (`GRANT EXECUTE`) and `lsn` from `pg_current_wal_lsn()` under `synchronous_commit = on`. Gateways MUST parse LSNs via typed `PgLsn` (`^[0-9A-Fa-f]{1,8}/[0-9A-Fa-f]{1,8}$`) before formatting `WAIT FOR LSN`. Because PG 19 rejects bind parameters in `WAIT FOR LSN`, gateways MUST run `WITH (TIMEOUT '<bounded>', NO_THROW)` over `Client::simple_query()` and handle `'not in recovery'` on primaries (`0543` §4.4). Gateways MUST fail closed on `client_tli != server_tli` by routing to primary or forcing resync. Gateways MUST cap standby wait slots with circuit-broken primary fallback (`503`) and resync on LSN gaps or `principal_policy_epoch` increments. | Tier 2 concurrency suite injects SQL-injection LSN headers, uncommitted writes, standby lag, failover timeline promotion (`T -> T+1`), and role revocations. Zero SQL injection, pool exhaustion, stale reads, or policy leaks may occur. | Tier 2 |
| **A7** | **One-Way State Ownership** | Authority MUST flow one way: `Domain State` (PG 19 tables) -> `Application State` (`strata`/`gateway`) -> `Presentation Model` (`foundation`) -> `Renderer State` (`surfaces/*`). Library crates MUST form a sibling DAG under `crates/core-axioms`. **Leaf Surface Crates** (`crates/surfaces/*`) MUST depend directly only on `crates/foundation` (`foundation` re-exports wire types), carry zero PG drivers, and route CLI and TUI through `crates/bin/gateway`. Direct PG 19 operator tasks MUST stay isolated in `crates/bin/dba-ops`. | `cargo metadata` checks (`crates/conformance/tests/static_dag_and_purity.rs`) enforce exact allowed workspace edges on `crates/surfaces/*` and `crates/foundation` and ban `tokio-postgres`, `deadpool-postgres`, `postgres`, `postgres-types`, `sqlx`, `diesel`, `libpq-sys`, and `pq-sys` outside `crates/strata` and `crates/conformance`. `deny.toml` additionally bans `libpq-sys`, `pq-sys`, `libdbus-sys`, `openssl-sys`, and `postgres-types` (wrapped only by `pgaaf-strata`, `pgaaf-conformance`, `tokio-postgres`). | Tier 1 |
| **A8** | **Single-Toolchain Rust and PG 19 Boundary** | All PGaAF-owned headless crates MUST live in root `Cargo.toml` `default-members` and build and pass conformance inside a container holding only Rust, `cargo-deny`, and PG 19.0 (Core `contrib` extensions `btree_gist`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck` plus third-party `postgresql-19-plpgsql-check`, per `0547`). Desktop GUI crates (`crates/surfaces/desktop-slint`) MUST stay in workspace `members` under a separate GUI CI job. | Headless container runs `cargo test`, `cargo clippy`, `cargo metadata` DAG check, `cargo deny check`, Tier 1 single-node checks, and Tier 2 two-node primary/standby conformance with exit 0. | Tier 1 + Tier 2 |

```mermaid
---
title: Ratified Eight-Axiom Dependency and Verification Tier Map (A1-A8)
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
    subgraph T1["Tier 1: TEMPLATE + SAVEPOINT, Clippy, and Cargo Metadata"]
        A1["A1: PG 19 Relational Authority"]
        A2["A2: Non-Superuser ENABLE+FORCE RLS"]
        A3["A3: Accidental-DML Trigger + Validated NOT NULL Sidecars"]
        A5["A5: Meta-Circular Catalog + BEGIN ATOMIC / plpgsql_check"]
        A7["A7: Sibling Library DAG + Zero-Driver Surfaces"]
    end
    subgraph T12["Tier 1 Static Purity + Tier 2 Outbox Delivery"]
        A4["A4: Pure crates/decisions/* + Atomic Commit + Outbox"]
    end
    subgraph T2["Tier 2: Two-Node PG 19 Primary + Standby"]
        A6["A6: (TLI, LSN) Causal Observation + Bounded WAIT FOR LSN"]
    end
    A8["A8: Headless default-members Rust + PG 19 Container"]
    A1 --> A2
    A1 --> A3
    A1 --> A5
    A2 --> A4
    A3 --> A4
    A4 --> A6
    A5 --> A7
    A6 --> A7
    A8 -. "Enforces Tier 1 + Tier 2" .-> A1
    A8 -. "Enforces DAG + cargo-deny" .-> A7
```

Diagram summary: Tier 1 suites test `A1`, `A2`, `A3`, `A5`, and `A7`. `A4` spans Tier 1 static purity and Tier 2 outbox delivery. Tier 2 suites test `A6`. `A8` governs both tiers.

### 6.2. Five-Gate Mechanical Rejection Gate

Any proposed feature, crate, native C SQL extension, daemon, or protocol primitive outside **A1–A8** fails closed. A tracked Linear `rejection-gate` issue MUST prove all five ordered gates:

1. **Gate 1 (Derivation Test):** Reject the proposal from core if a domain model, SQL view, RLS policy, or replaceable **Leaf Surface Crate** expresses it using `A1`–`A8`.
2. **Gate 2 (Falsifiable Necessity Proof):** Provide a minimal failing test proving the requirement is impossible against an unmodified `A1`–`A8` baseline. Ergonomics or convenience alone fails Gate 2.
3. **Gate 3 (Binary Minimality Test):** Pass both binary checks:
   - **Minimal-ablation irreducibility:** Every added public crate, SQL object, or protocol message MUST be required to turn Gate 2's test green. Removing any single component MUST re-fail Gate 2.
   - **Zero-new-runtime rule:** Zero non-Rust runtime languages, second databases, or external non-Rust daemons enter the core workspace or `A8` CI container. Third-party C PostgreSQL extensions beyond Core `contrib` (`btree_gist`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`, per `0547`) and `plpgsql_check` require Gates 1–5 approval and pinning in the `A8` container manifest.
4. **Gate 4 (Executable Falsifier):** Provide a live PG 19 SQL test or `cargo test` invariant that fails when the extension violates its contract.
5. **Gate 5 (Containment Test):** Isolate the extension behind an explicit adapter seam (`A7`). Removing it MUST leave the full Tier 1 and Tier 2 `A1`–`A8` conformance suite green with zero blast radius on `A1`–`A6`.

```mermaid
---
title: Ratified Five-Gate Mechanical Rejection Pipeline (Binary Gate 3)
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
    PROP["Proposed Extension"] --> G1{"Gate 1: Expressible via A1-A8?"}
    G1 -- "Yes" --> REJ["REJECT: Build in User or Adapter Space"]
    G1 -- "No" --> G2{"Gate 2: Minimal Failing Proof?"}
    G2 -- "No" --> REJ
    G2 -- "Yes" --> G3{"Gate 3: Irreducible AND Zero New Runtime?"}
    G3 -- "No" --> REJ
    G3 -- "Yes" --> G4{"Gate 4: Executable Falsifier?"}
    G4 -- "No" --> REJ
    G4 -- "Yes" --> G5{"Gate 5: Zero Blast Radius on A1-A6?"}
    G5 -- "No" --> REJ
    G5 -- "Yes" --> ADM["ADMIT Behind A7 Capability Seam"]
```

Diagram summary: Every extension outside `A1`–`A8` fails closed unless it clears all five ordered gates, including binary Gate 3 minimal-ablation irreducibility and zero-new-runtime checks.

### 6.3. Single Cargo Workspace Crate DAG and CI Partition

One root `Cargo.toml`, one `Cargo.lock`, and one workspace-wide `deny.toml` govern the repository. `cargo metadata` DAG assertions match workspace-relative manifest paths below. Library crates stay siblings under `crates/core-axioms`, and only **Composition Binaries** under `crates/bin/*` connect `strata` to `foundation` and surface adapters:

| Workspace Manifest Path | Role | Allowed Internal Dependencies | `default-members` (`A8` Headless CI) | PG Driver Allowed |
| --- | --- | --- | --- | --- |
| `crates/core-axioms` | Shared types, codecs, `(TLI, LSN)` tokens (`SQLSTATE` resolution lives in `crates/foundation`) | None | Yes | No |
| `crates/decisions/*` | Pure deterministic `Decide` logic (`#![no_std]` or `clippy` disallowed I/O) | `core-axioms` | Yes | No |
| `crates/forma` | Model validator and native PG 19 DDL compiler | `core-axioms` | Yes | No |
| `crates/strata` | PG 19 runtime, pooler, RLS, outbox, LSN router | `core-axioms` | Yes | Yes (`tokio-postgres`, `deadpool-postgres`) |
| `crates/foundation` | `discover_surface()` wire contracts, presentation model, wire re-exports | `core-axioms` | Yes | No |
| `crates/surfaces/*` (headless) | Wave 1 (`cli`, `http`, `mcp`), Wave 2 (`tui`, `web`), Wave 3 (`a2ui`, `rex`) | `foundation` | Yes | No |
| `crates/surfaces/desktop-slint` | Wave 3 Slint desktop GUI adapter + isolated `pgaaf-desktop` binary (`0519` §4.5) | `foundation` | No (`members` only, GUI CI lane) | No |
| `crates/bin/gateway` | HTTP/SSE/MCP server binary connecting `strata` + `decisions/*` + `forma` (in-memory IR compile/lint per `0522` §4.4) + `foundation` + server surfaces | `strata`, `decisions/*`, `forma`, `foundation`, server surfaces | Yes | Transitive via `strata` |
| `crates/bin/cli` | CLI, TUI, and Rex client binary calling gateway via OAuth 2.1 Bearer plus driver-free `pgaaf init` scaffolding (`0561` `ADR-081`) | `foundation`, `forma`, `surfaces/cli`, `surfaces/tui`, `surfaces/rex` | Yes | No |
| `crates/bin/dba-ops` | Direct PG 19 operator bootstrap and maintenance (`sslmode=verify-full`, mTLS `cert` + `SYSTEM_USER`) | `strata`, `forma`, `core-axioms` | Yes | Transitive via `strata` |
| `crates/conformance` | Tier 1 and Tier 2 live PG 19 and `cargo metadata` falsification suite | All headless library crates | Yes | Yes (test bypass checks only) |

```mermaid
---
title: Ratified Single Cargo Workspace Crate DAG and A8 CI Partition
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
    subgraph HEADLESS["default-members (A8 Headless Rust + PG 19 CI)"]
        AX["crates/core-axioms"]
        DEC["crates/decisions/* (Pure Decide)"]
        FM["crates/forma"]
        ST["crates/strata (Only Runtime PG Driver Owner)"]
        FN["crates/foundation (Zero PG Drivers)"]
        SF["crates/surfaces/* Headless (foundation Only)"]
        BGW["crates/bin/gateway"]
        BCLI["crates/bin/cli (HTTP + OAuth 2.1 Bearer)"]
        BDBA["crates/bin/dba-ops (verify-full mTLS)"]
        CF["crates/conformance (Test Bypass Only)"]
    end
    subgraph GUI["members Only (Separate GUI CI Lane)"]
        SLINT["crates/surfaces/desktop-slint (foundation Only)"]
    end
    DEC --> AX
    FM --> AX
    ST --> AX
    FN --> AX
    SF --> FN
    SLINT --> FN
    BGW --> ST
    BGW --> DEC
    BGW --> FM
    BGW --> FN
    BGW --> SF
    BCLI --> FN
    BCLI --> SF
    BDBA --> ST
    BDBA --> FM
    BDBA --> AX
    CF --> AX
    CF --> DEC
    CF --> FM
    CF --> ST
    CF --> FN
    CF --> SF
```

Diagram summary: Library crates stay siblings under `crates/core-axioms`, `crates/surfaces/*` depend directly only on `crates/foundation`, `crates/bin/*` connects binaries, and `desktop-slint` stays outside `default-members`.

## 7. Verified Facts

- Stage 1 adversarial audit ([0302-v2-archive-adversarial-audit.md](../03-research/0302-v2-archive-adversarial-audit.md)) verified `PGaAF-v2-archive` contained zero Rust PostgreSQL drivers across 40 `Cargo.toml` files and 12 `Cargo.lock` files.
- Stage 1 PG 19 audit ([0307-pg19-server-only-relational-invariants.md](../03-research/0307-pg19-server-only-relational-invariants.md)) verified `plpgsql_check v2.11.1`, `btree_gist 1.9`, `WITHOUT OVERLAPS`, `WAIT FOR LSN`, `ON CONFLICT DO SELECT`, and `base64url` on `postgres:19.0`, and excluded reverted Beta 4 features.
- Stage 2b Goldfish synthesis ([0316-stage2-egm-goldfish-synthesis.md](../03-research/0316-stage2-egm-goldfish-synthesis.md)) verified `tokio-postgres` lacks RFC 7628 `OAUTHBEARER` SASL support. It also verified `pg_current_wal_lsn()` must replace `pg_current_wal_insert_lsn()` under `synchronous_commit = on`, and `SAVEPOINT` rollbacks cannot test `LISTEN/NOTIFY` or `WAIT FOR LSN`.

## 8. Risks

- **Expand-migration ergonomics (`q1`):** Authoring 1:1 primary-key **Sidecar Migration Tables** in `migration_staging` adds boilerplate compared to nullable columns. Mitigation: `S-1004` generates sidecar DDL and convergence templates automatically in `crates/forma`.
- **Gateway availability for local CLI/TUI (`q2`):** Routing CLI and TUI exclusively through `crates/bin/gateway` requires a running gateway process during local work. Mitigation: `crates/bin/dba-ops` handles direct mTLS database bootstrap, and `S-1002` keeps local gateway startup as a single binary with zero external sidecars.
- **Uncompiled GUI crate during bare `cargo test` (`q4`):** Because `desktop-slint` lives outside `default-members`, local `cargo test` skips GUI compilation. Mitigation: enforce a dedicated GUI CI job on pull requests touching `crates/core-axioms/**`, `crates/foundation/**`, `crates/surfaces/desktop-slint/**`, `Cargo.toml`, `Cargo.lock`, or `deny.toml`.

## 9. Deferred and Downstream Blocker Handoff

- **Plane 2 Read-Shape Sync (client read cache):** Reopen only if a pure-Rust engine or external adapter passes Gates 1–5 of the **Rejection Gate**. Gate 3 and `A8` bar `ElectricSQL` (Elixir) from core.
- **Untrusted runtime-uploaded `Model B WASM` plugins:** Reopen only if multi-tenant imperative plugins pass Gates 1–5 of the **Rejection Gate**.

Remaining Stage 2b ([0316](../03-research/0316-stage2-egm-goldfish-synthesis.md)) runtime blockers map directly to downstream Wave 1 tickets ([0317](../03-research/0317-stage3-linear-initiative-and-wayfinder-map.md)):

| Stage 2b Blocker | Scope Owned Downstream | Target Ticket |
| --- | --- | --- |
| `B2` Pool scaling & sharded `LISTEN` | Global gateway connection semaphore (`min_idle = 0`), idle eviction, sharded Listener Coordinator | `S-1002` |
| `B3` Causal LSN budgets | Concrete `TIMEOUT` values, standby wait-slot semaphore cap, circuit-breaker thresholds, `principal_policy_epoch` wire header | `S-1002` |
| `B4` Wave 1 runtime ABIs | `DecisionSlice` ABI, `pgaaf_outbox_worker` lease/DLQ DDL, `runtime.contract_metadata`, `discover_surface()`, pruned `runtime.error_catalog` | `S-1000`, `S-1001` |
| `B4` Sidecar migration codegen | `Forma` native PG 19 DDL and `migration_staging` sidecar convergence templates | `S-1004` |
| Tier 1 + Tier 2 CI harness | Automated `A1`–`A8` falsification CI container (`cargo`, `cargo-deny`, PG 19 + `plpgsql_check` + `btree_gist`) | `S-1003` |

## 10. Open Threads

None. The `/egm-review` consolidated audit (8 Goldfish lenses for `S-999`) completed. This specification resolves all 5 Blocker clusters, 6 Major clusters, and 5 Nits.
