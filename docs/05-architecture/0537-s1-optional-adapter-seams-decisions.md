---
type: decision
title: Milestone S1 Optional Adapter Seams Decisions (ADR-072 to ADR-075)
description: Locked S1 decisions for pgvector RLS scans, pg_partman A3 triggers, pgaudit, contrib seams, and Gate 4/5 falsifiers (S-1029, P-S-16).
tags: [architecture, s1, optional-seams, pgvector, pg_partman, pgaudit, auto_explain, pgcrypto, ltree, rejection-gate]
timestamp: 2026-12-25
provenance: mixed
status: stable
related: [docs/0323, docs/0331, docs/0501, docs/0502, docs/0547, docs/0549, docs/0598]
---

# Milestone S1 Optional Adapter Seams Decisions (ADR-072 to ADR-075)

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked decisions](#4-locked-decisions)
  - [4.1. pgvector SECURITY INVOKER iterative scan wrappers under FORCE RLS (q1, ADR-072)](#41-pgvector-security-invoker-iterative-scan-wrappers-under-force-rls-q1-adr-072)
  - [4.2. pg_partman template table, zero DEFAULT partition, and A3 trigger repair (q2, ADR-073)](#42-pg_partman-template-table-zero-default-partition-and-a3-trigger-repair-q2-adr-073)
  - [4.3. pg_partman_bgw removal and dba-ops atomic maintenance (q4, ADR-073)](#43-pg_partman_bgw-removal-and-dba-ops-atomic-maintenance-q4-adr-073)
  - [4.4. pgaudit compliance profile and contrib opt-in bundle (q3, ADR-074)](#44-pgaudit-compliance-profile-and-contrib-opt-in-bundle-q3-adr-074)
  - [4.5. Gate 4/5 executable falsifiers, Core zero-impact guard, and S1 vs S2 boundary (q5, ADR-075)](#45-gate-45-executable-falsifiers-core-zero-impact-guard-and-s1-vs-s2-boundary-q5-adr-075)
- [5. Routine choices](#5-routine-choices)
- [6. Verified facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open threads](#9-open-threads)
- [10. Navigation](#10-navigation)

</details>

---

## 1. Summary

This specification locks all five decisions (`q1` through `q5`, `ADR-072` through `ADR-075`) for Milestone `S1` (Linear Wayfinder Map `S-1029`, Project `P-S-16`). The grill session produced no visual diagram. `S1` hardens four permissive optional adapter seams isolated inside `infra/pg19-harness/Dockerfile.pg19-seams` and `sql/seams/`. These cover `pgvector` HNSW `SECURITY INVOKER` iterative scan wrappers under `FORCE RLS`, plus `pg_partman` template-table `A3` `ENABLE ALWAYS` leaf triggers without `DEFAULT` partitions or `pg_partman_bgw`. They also cover `pgaudit` `SESSION` plus `OBJECT` auditing paired with the in-tree `contrib` opt-in bundle (`auto_explain`, `pgcrypto`, `ltree`), and Gate 4/5 falsifiers proving zero impact on Core `infra/pg19-harness/Dockerfile.pg19` and `sql/kernel/`. `PostGIS`, `hypopg`, and `pg_ivm` remain scoped to `S2`, so `S-1029` stays open until `S2` completes.

```mermaid
---
title: Milestone S1 Optional Adapter Seams Architecture (Gate 5 Isolation)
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
    CORE["Core A8 Image (Dockerfile.pg19 + sql/kernel/)"]
    SEAMS["Layered Seams Image (Dockerfile.pg19-seams)"]
    VEC["seam_vector (pgvector HNSW, ADR-072)"]
    PM["seam_partman + partman (template + A3 triggers, ADR-073)"]
    AUD["seam_audit (pgaudit + auto_explain, ADR-074)"]
    CON["seam_contrib (pgcrypto + ltree GiST, ADR-074)"]
    DBA["dba-ops partition --partman-adapter (ADR-062)"]
    CI["optional-seams-lane + csvlog falsifiers (ADR-075)"]

    CORE --> SEAMS
    SEAMS --> VEC
    SEAMS --> PM
    SEAMS --> AUD
    SEAMS --> CON
    DBA --> PM
    CI --> VEC
    CI --> PM
    CI --> AUD
    CI --> CON
```

Diagram summary: The Core `A8` image and `sql/kernel/` remain strictly unmodified while `Dockerfile.pg19-seams` layers four isolated optional seam schemas (`seam_vector`, `seam_partman`, `seam_audit`, `seam_contrib`) verified by `dba-ops` and `optional-seams-lane`.

## 2. Terms

Full platform vocabulary lives in [GLOSSARY.md](../../GLOSSARY.md).

- **Optional Adapter Seam:** An opt-in extension layer isolated in `seam_*` or `partman` schemas and `Dockerfile.pg19-seams` so Gate 5 removal leaves Core `A1` through `A8` green. Avoid: `core extension`, `default plugin`.
- **RLS Overfiltering Starvation:** HNSW or IVFFlat approximate search returning fewer than `k` rows when closer rows belong to other tenants and get filtered by `FORCE RLS`. Avoid: `index miss`, `empty vector query`.
- **Leaf Immutability Guard:** Independent `tgparentid = 0` `ENABLE ALWAYS` (`tgenabled = 'A'`) triggers for `BEFORE UPDATE OR DELETE FOR EACH ROW` and `BEFORE TRUNCATE FOR EACH STATEMENT` raising `P0007`. Avoid: `soft delete trigger`, `parent-only trigger`.

## 3. Why

Milestone `S1` (Wayfinder Map `S-1029`, Project `P-S-16`) productionizes the Wave 1 permissive optional adapter seams chosen in [0331-pg19-extensions-grill-decisions.md](../03-research/0331-pg19-extensions-grill-decisions.md) (`q6`). It aligns with the Core partition rollover boundary locked in [0549-wave7-production-ops-failover-and-telemetry-decisions.md](0549-wave7-production-ops-failover-and-telemetry-decisions.md) (`ADR-062`). Inspection of `sql/seams/`, `infra/pg19-harness/init-primary-seams.sh`, and `crates/conformance/tests/optional_seams.rs` showed five gaps. First, `pgvector` wrappers lack ownership and an RLS overfiltering proof. Second, `seam_partman` keeps a `DEFAULT` partition and a drift-blind trigger helper. Third, `pg_partman_bgw` creates an unprotected leaf window. Fourth, `pgaudit` `OBJECT` auditing and `contrib` fixtures (`auto_explain`, `pgcrypto`, `ltree`) are missing. Fifth, live `csvlog`, `dba-ops`, and Core zero-impact CI guards are missing.

## 4. Locked decisions

### 4.1. pgvector SECURITY INVOKER iterative scan wrappers under FORCE RLS (q1, ADR-072)

**Decision:** **Option A: Harden existing HNSW `SECURITY INVOKER` wrappers (`OWNER TO pgaaf_migration_owner`, pinned `search_path`, validated `p_scan_mode`, `hnsw.max_scan_tuples = 20000`, `p_limit` clamped `1..100`). Prove RLS overfiltering recovery against `>= 200` nearer decoy rows from another tenant.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Harden HNSW wrappers + 200+ decoy falsifier** | good | good | good | good |
| B: Add parallel IVFFlat table and wrapper | mixed | good | mixed | mixed |
| C: Global `strict_order` + dynamic SQL helper | mixed | mixed | poor | poor |

- **Why A won:** Option A is best on every axis and costs nothing extra. It keeps the HNSW wrapper surface small while proving real RLS overfiltering recovery and capping scan tuples with `hnsw.max_scan_tuples = 20000`.
- **Why B lost:** Option B adds an IVFFlat table without a consumer workload requiring it.
- **Why C lost:** Option C introduces dynamic SQL that weakens `A2` safety and pays `strict_order` latency on every query.

### 4.2. pg_partman template table, zero DEFAULT partition, and A3 trigger repair (q2, ADR-073)

**Decision:** **Option A: Set `p_default_table := false`, pass explicit `p_template_table := 'seam_partman.audit_fact_template'` (`pgaaf_migration_owner`, `inherit_privileges = true`), and grant `partman` sequence usage. Harden `enforce_leaf_immutability_triggers()` to iterate every `partman.part_config` parent in `seam_partman`, repair missing or downgraded (`tgenabled <> 'A'`) triggers, and enforce `FORCE RLS`, revokes, and ownership.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Explicit template, `p_default_table := false`, full trigger repair** | good | good | mixed | good |
| B: Keep `p_default_table := true` with triggers on `audit_fact_default` | poor | mixed | poor | good |
| C: Global `EVENT TRIGGER` on `ddl_command_end` | good | mixed | poor | mixed |

- **Why A won (and weakest axis):** Option A aligns `seam_partman` with `ADR-062` concurrent detach and repairs drifted triggers on every parent in `seam_partman`. Its weakest axis is risk because a leaf created outside `dba-ops` lacks `A3` triggers until `enforce_leaf_immutability_triggers()` runs. Decision `q4` removes `pg_partman_bgw` to close that window.
- **Why B lost:** Option B leaves `audit_fact_default` attached, which blocks `dba-ops partition detach` from running `DETACH PARTITION CONCURRENTLY`.
- **Why C lost:** Option C requires superuser ownership and hooks globally into Core DDL outside `seam_partman`.

### 4.3. pg_partman_bgw removal and dba-ops atomic maintenance (q4, ADR-073)

**Decision:** **Option A: Remove `pg_partman_bgw` from `shared_preload_libraries` in `init-primary-seams.sh` and drive `pg_partman` maintenance exclusively through `dba-ops partition rollover --partman-adapter` (atomic `run_maintenance()` + `enforce_leaf_immutability_triggers()`, zero unprotected leaf window).**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Remove `pg_partman_bgw`, drive via `dba-ops` atomically** | good | good | good | good |
| B: Keep `pg_partman_bgw` preloaded (`interval = 3600`) | good | mixed | mixed | good |

- **Why A won:** Option A is best on every axis and costs nothing extra. It eliminates the window where a background-created leaf lacks `A3` `ENABLE ALWAYS` triggers and avoids an extra PostgreSQL background worker, matching [0323](../03-research/0323-pg19-top-20-extensions-evaluation.md) §5.5 and `ADR-062`.
- **Why B lost:** Option B leaves unprotected leaf partitions whenever `pg_partman_bgw` creates a leaf between `dba-ops` runs.

### 4.4. pgaudit compliance profile and contrib opt-in bundle (q3, ADR-074)

**Decision:** **Option A: Configure `pgaudit` with `log = 'ddl,role'`, `log_catalog = off`, `log_parameter = off`, `log_statement_once = on`, and `NOLOGIN` role `pgaaf_pgaudit_auditor`. Add a `seam_audit` status view scoped to `pgaaf_direct_operator`. Add `seam_contrib` fixtures for `pgcrypto` and `ltree` (GiST `FORCE RLS`). Preload `auto_explain` in seams with `log_min_duration = '500ms'` and `log_parameter_max_length = 0`.**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `pgaudit` DDL/role + `OBJECT` auditor, `seam_contrib`, safe `auto_explain`** | good | good | good | mixed |
| B: `pgaudit.log = 'all'` and `auto_explain.log_analyze = on` | mixed | mixed | poor | poor |
| C: Bare `CREATE EXTENSION` scripts with no fixtures or log tests | poor | mixed | mixed | good |

- **Why A won (and weakest axis):** Option A covers regulated `SESSION` DDL/role logs and targeted `OBJECT` auditing without leaking bound-parameter PII, and adds falsifiable `pgcrypto`, `ltree`, and `auto_explain` fixtures. Its weakest axis is cost because preloading `auto_explain` in the optional seams image adds small hook overhead on slow queries while leaving Core `Dockerfile.pg19` untouched.
- **Why B lost:** Option B floods server logs and adds execution-timing latency on every query.
- **Why C lost:** Option C leaves compliance, PII redaction, and `ltree` RLS claims unverified.

### 4.5. Gate 4/5 executable falsifiers, Core zero-impact guard, and S1 vs S2 boundary (q5, ADR-075)

**Decision:** **Option A: Enable `logging_collector = on` and `csvlog` in `init-primary-seams.sh` so `optional_seams.rs` asserts live `pgaudit` and `auto_explain` logs with zero leaked parameters. Build `pgaaf-bin-dba-ops` in `--lane seams` and `optional-seams-lane` to run live `dba-ops partition rollover --partman-adapter`, `status`, and `detach`. Add a static zero-impact test in `static_dag_and_purity.rs` guarding `Dockerfile.pg19` and `sql/kernel/`. Keep `PostGIS`, `hypopg`, and `pg_ivm` in `S2` (`S-1029` stays open with S1 child tasks closed).**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `csvlog` SQL assertions, live `dba-ops`, static Core guard, `S1`/`S2` split** | good | good | good | good |
| B: Read only `SHOW pgaudit.*` and `pg_extension` presence | mixed | poor | poor | good |
| C: Pull `PostGIS` into `S1` and close `S-1029` + `P-S-16` together | mixed | mixed | poor | poor |

- **Why A won:** Option A is best on every axis and avoids Docker-socket coupling inside Rust tests. Reading `csvlog` over SQL falsifies both `pgaudit` and `auto_explain` PII redaction directly in CI, running `dba-ops` tests `ADR-062` against live `seam_partman`, and leaving `S-1029` open keeps a clean `S1`/`S2` boundary.
- **Why B lost:** Option B leaves actual audit and explain log output unverified.
- **Why C lost:** Option C pulls `GPL-2.0+` `PostGIS` native dependencies into `S1` before `S1` permissive seams close.

## 5. Routine choices

None. All five grill questions (`q1` through `q5`) are durable architecture decisions recorded in Section 4.

## 6. Verified facts

- `infra/pg19-harness/Dockerfile.pg19` installs only `postgres:19` plus pinned `plpgsql_check` v2.11.1.
- `infra/pg19-harness/Dockerfile.pg19-seams` layers pinned `pgaudit` `19.0`, `pgvector` `1.0.0`, and `pg_partman` `5.5.1` with SHA-256 digests onto the Core image.
- `sql/seams/03_pgvector_rls_seam.sql` and `05_b3zl_vector_seam.sql` already implement `SECURITY INVOKER` HNSW wrappers, but lack explicit `OWNER TO pgaaf_migration_owner`, `p_scan_mode`, `hnsw.max_scan_tuples`, and a multi-tenant decoy starvation test.
- `sql/seams/04_pg_partman_a3_seam.sql` did not pass `p_default_table := false` or `p_template_table` and skipped existing triggers whose `tgenabled` drifted away from `'A'`.
- `crates/bin/dba-ops/src/partition_exec.rs` already implements `dba-ops partition rollover --partman-adapter` (`ADR-062`), invoking `partman.run_maintenance()` and `seam_partman.enforce_leaf_immutability_triggers()` atomically when `run_maintenance` is a function or sequentially when it is a procedure.
- `FORCE RLS` hides tenant rows from `pgaaf_migration_owner` during `partman.run_maintenance()`. Set `infinite_time_partitions = true` in `partman.part_config` for `A2`-safe rollover from `CURRENT_TIMESTAMP`.

## 7. Risks

- **Trigger drift on out-of-band DDL:** Running `ALTER TABLE <leaf> ENABLE TRIGGER` manually downgrades `tgenabled` to `'O'`. Mitigation: `dba-ops partition status --schema seam_partman` reports `a3_triggers_always: false`, and `seam_partman.enforce_leaf_immutability_triggers()` repairs drifted triggers back to `'A'`.
- **Non-superuser `pg_partman` ownership:** `partman.run_maintenance()` runs as `pgaaf_migration_owner`. Mitigation: grant sequence usage in `partman`, own `audit_fact_template` and all leaves as `pgaaf_migration_owner`, and skip redundant `ALTER TABLE ... OWNER` calls inside `enforce_leaf_immutability_triggers()` when already owned.
- **CSV log flush lag in CI:** `pg_read_file(pg_current_logfile('csvlog'))` can race backend log writes. Mitigation: retry briefly (`100ms` bounded loop) or flush with `pg_rotate_logfile()` only if needed.
- **Overload ambiguity on `seam_vector.search_similar*`:** Changing from 2 arguments to 3 arguments with a default parameter can create ambiguous overloads during in-place upgrades. Mitigation: drop the legacy 2-argument signature before `CREATE OR REPLACE FUNCTION`.
- **`auto_explain` custom-plan constant folding:** Setting `auto_explain.log_parameter_max_length = 0` suppresses `Query Parameters:` output, while PostgreSQL custom plans still fold bound literals into `Filter:` nodes. Restrict `auto_explain` to staging diagnostics unless queries run under `force_generic_plan`.

## 8. Deferred

- **`PostGIS`, `hypopg`, and `pg_ivm` optional seams:** Owned by Milestone `S2` under `S-1029` / `P-S-16`.
- **IVFFlat vector wrapper:** Deferred until a consumer workload proves Gate 2 necessity alongside HNSW.
- **Closing `S-1029` and `P-S-16`:** Deferred until `S2` completes.

## 9. Open threads

None. The operator accepted all five decisions (`q1` through `q5`) as Option A with zero unresolved threads.

## 10. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Graphify Modularity and Bridge Audit Redesign Decisions](0534-graphify-modularity-redesign-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
