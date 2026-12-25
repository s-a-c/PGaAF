---
type: architecture
title: Milestone M9.1 Automated PITR Drills, REPACK Runbooks, Quotas, and Tenant Offboarding Decisions
description: Locked Milestone M9.1 decisions (ADR-064 to ADR-067) for automated PG 19 PITR verification drills, least-privilege REPACK (CONCURRENTLY) runbooks, multi-tenant quota enforcement, and A3-preserving crypto-shredding.
tags: [architecture, m9-1, pitr, repack, quotas, offboarding, crypto-shredding, dba-ops, pg19]
timestamp: 2026-12-22
provenance: mixed
status: ratified
related: [docs/0331, docs/0501, docs/0502, docs/0507, docs/0514, docs/0528, docs/0549, docs/0598]
---

# Milestone M9.1 Automated PITR Drills, REPACK Runbooks, Quotas, and Tenant Offboarding Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. PITR Backup and WAL Archiving Harness Topology (q1, ADR-064)](#41-pitr-backup-and-wal-archiving-harness-topology-q1-adr-064)
  - [4.2. PITR Drill CLI Surface, RPO/RTO Assertions, Integrity Proof, and CI Lane Placement (q5, ADR-064)](#42-pitr-drill-cli-surface-rporto-assertions-integrity-proof-and-ci-lane-placement-q5-adr-064)
  - [4.3. Least-Privilege Role Boundary for Native PG 19 REPACK (CONCURRENTLY) (q2, ADR-065)](#43-least-privilege-role-boundary-for-native-pg-19-repack-concurrently-q2-adr-065)
  - [4.4. dba-ops repack CLI Workflow, Bloat Threshold Integration, and Partitioned Tables (q6, ADR-065)](#44-dba-ops-repack-cli-workflow-bloat-threshold-integration-and-partitioned-tables-q6-adr-065)
  - [4.5. Multi-Tenant Quota Enforcement Layer and Dimensions (q3, ADR-066)](#45-multi-tenant-quota-enforcement-layer-and-dimensions-q3-adr-066)
  - [4.6. Quota Accounting Table, ErrorCatalog SQLSTATE Mapping, and TelemetrySink Counters (q7, ADR-066)](#46-quota-accounting-table-errorcatalog-sqlstate-mapping-and-telemetrysink-counters-q7-adr-066)
  - [4.7. Tenant Offboarding and Crypto-Shredding Architecture under Axiom A3 (q4, ADR-067)](#47-tenant-offboarding-and-crypto-shredding-architecture-under-axiom-a3-q4-adr-067)
  - [4.8. Post-Shred Read/Tombstone Behavior, Mutable Head Scrubbing, and Key Destruction Proof (q8, ADR-067)](#48-post-shred-readtombstone-behavior-mutable-head-scrubbing-and-key-destruction-proof-q8-adr-067)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Detailed Implementation Plan](#10-detailed-implementation-plan)
  - [10.1. Workspace Wiring and Module Seams](#101-workspace-wiring-and-module-seams)
  - [10.2. SQL, Crypto, Quota, and Telemetry Contracts](#102-sql-crypto-quota-and-telemetry-contracts)
  - [10.3. Operator CLI Help Strings, JSON Schemas, and Error Messages (Strict STE100)](#103-operator-cli-help-strings-json-schemas-and-error-messages-strict-ste100)
    - [10.3.1. Help Strings](#1031-help-strings)
    - [10.3.2. JSON Output Fields and Exit Codes](#1032-json-output-fields-and-exit-codes)
    - [10.3.3. Error Messages](#1033-error-messages)
  - [10.4. Operator Runbook Procedures (Strict STE100)](#104-operator-runbook-procedures-strict-ste100)
    - [10.4.1. Automated PITR Drill and Point-in-Time Restore](#1041-automated-pitr-drill-and-point-in-time-restore)
    - [10.4.2. Online Table Compaction with REPACK (CONCURRENTLY)](#1042-online-table-compaction-with-repack-concurrently)
    - [10.4.3. Multi-Tenant Quota Triage](#1043-multi-tenant-quota-triage)
    - [10.4.4. Tenant Offboarding and Crypto-Shredding](#1044-tenant-offboarding-and-crypto-shredding)
  - [10.5. Harness Topology and Verification Commands](#105-harness-topology-and-verification-commands)
- [11. Navigation](#11-navigation)

</details>

---

## 1. Summary

This specification locks all nine architecture decisions (`q1` through `q9`, `ADR-064` through `ADR-067`) for Milestone `M9.1` under Project `P-S-15`. An interactive visual architecture companion accompanies this document at [0553-m9-1-pitr-repack-and-tenant-offboarding-decisions-visual.html](0553-m9-1-pitr-repack-and-tenant-offboarding-decisions-visual.html).

Milestone `M9.1` adds four operational capabilities inside the `A1` through `A8` boundary:

1. **Automated PITR Verification Drills (`ADR-064`):** A dedicated `docker-compose.pitr.yml` overlay enables `archive_mode = on` over a shared WAL archive volume. `dba-ops pitr <backup|verify|drill>` executes native `pg_basebackup`, `pg_verifybackup`, restore-point recovery, RPO=0 and bounded RTO assertions, and `amcheck` index checks inside `--lane chaos` (with standalone `--lane pitr`).
2. **Hardened PG 19 `REPACK (CONCURRENTLY)` (`ADR-065`):** Table-level `GRANT MAINTAIN` lets `pgaaf_direct_operator` run `dba-ops repack <plan|run|status>` over verified mTLS with mandatory timeouts, bloat-threshold integration from `inspect bloat`, automatic index lookup, and `pg_stat_progress_repack` reporting.
3. **Multi-Tenant Quota Enforcement (`ADR-066`):** PostgreSQL 19 enforces durable entity-count and storage-byte caps transactionally via `runtime.tenant_quota_usage`. `Gateway` enforces per-tenant write-rate token buckets. All quota rejections map to `P0013` (`429`) and bounded-cardinality `pgaaf_quota_rejections_total{dimension,layer}`.
4. **Tenant Offboarding and Crypto-Shredding under Axiom `A3` (`ADR-067`):** `Strata` wraps PII payloads in pure-Rust AEAD per-tenant DEK/KEK envelopes while keeping `A3` Fact Ledgers immutable. `dba-ops tenant offboard` revokes principals, destroys wrapped DEKs, scrubs mutable heads with `[SHREDDED]`, records `P0016` (`410 Gone`), and emits a verifiable `OffboardingCertificate`.

```mermaid
---
title: Milestone M9.1 Architecture — PITR Drills, REPACK, Quotas, and A3 Crypto-Shredding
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
    GW["Gateway + Rate Bucket + KEK (Zeroizing)"]
    STR["Strata AEAD Envelope + TelemetrySink"]
    PG["PG 19 Primary + FORCE RLS + A3 Fact Ledgers"]
    QUO["runtime.tenant_quota_usage + P0013"]
    KEYS["runtime.tenant_keys + P0016 + Offboarding Receipt"]
    DBA_OP["dba-ops (pgaaf_direct_operator over mTLS)"]
    PITR["docker-compose.pitr.yml: WAL Archive + Ephemeral Restore + amcheck"]

    GW --> STR
    STR --> PG
    PG --> QUO
    PG --> KEYS
    DBA_OP -- "repack (GRANT MAINTAIN)" --> PG
    DBA_OP -- "pitr backup/verify/drill" --> PITR
    DBA_OP -- "tenant offboard (DEK shred)" --> KEYS
```

Diagram summary: `Gateway` enforces write-rate buckets and holds the `Zeroizing` KEK while `Strata` applies pure-Rust AEAD envelopes and records bounded quota counters. PostgreSQL 19 enforces durable entity and storage quotas via `runtime.tenant_quota_usage` and keeps `A3` Fact Ledgers immutable. `dba-ops` drives PITR drills over `docker-compose.pitr.yml`, executes `REPACK (CONCURRENTLY)` under table-level `MAINTAIN`, and performs tenant offboarding and DEK shredding.

## 2. Terms

Full platform vocabulary lives in [GLOSSARY.md](../../GLOSSARY.md). Terms locked in `M9.1`:

- **Crypto-Shredding Envelope:** Per-tenant pure-Rust AEAD DEK/KEK wrapping of PII payloads. Destroying the tenant DEK renders historical `A3` Fact Ledger PII unrecoverable without mutating immutable ledger rows. Avoid: `DELETE from fact ledger`, `in-DB plaintext key`.
- **OffboardingCertificate:** Machine-readable JSON proof emitted by `dba-ops tenant offboard` and recorded in `runtime.tenant_offboarding_receipt` capturing `shred_proof_sha256`, `fact_rows_retained`, `key_digest_before`, and `operator_principal`. Avoid: `manual offboard log`.
- **PITR Verification Drill:** Automated `pg_basebackup`, WAL archive, `pg_verifybackup`, restore-point recovery, and `amcheck` proof verifying RPO=0 and bounded RTO on live PostgreSQL 19. Avoid: `untested backup dump`, `logical pg_dump backup`.
- **REPACK (CONCURRENTLY):** Native PostgreSQL 19 online table compaction replacing `pg_repack`, monitored through `pg_stat_progress_repack`. Avoid: `pg_repack`, `VACUUM FULL`.
- **Tenant Quota Gate:** Combined PostgreSQL 19 transactional row/storage enforcement and gateway write-rate limiting mapped to canonical `ErrorCatalog` codes and bounded `TelemetrySink` counters. Avoid: `soft client cap`, `per-tenant Prometheus label`.

## 3. Why

Milestone `M9` (`0549`) shipped multi-standby failover chaos tests, `BoundedManager`, `TelemetrySink`, `dba-ops inspect`, and Core partition rollover. Four operational gaps remained for production readiness in `P-S-15`:

1. Backup and point-in-time recovery (`PITR`) had no WAL archiving harness, integrity proof, or automated RPO/RTO drill.
2. `dba-ops repack` ran raw SQL with no mTLS check, no least-privilege role boundary, no timeouts, and no `inspect bloat` integration.
3. `runtime.tenant_entitlements` stored `max_entities_per_instance` without enforcing it, and lacked storage-byte and write-rate quotas.
4. Tenant offboarding had no mechanism to make historical tenant PII unrecoverable while preserving `A3` append-only Fact Ledgers.

This specification locks all four pillars before Session 2 implementation begins.

## 4. Locked Decisions

### 4.1. PITR Backup and WAL Archiving Harness Topology (q1, ADR-064)

**Decision:** **Option A — Add a dedicated Compose overlay (`infra/pg19-harness/docker-compose.pitr.yml`) with `archive_mode = on` writing to a shared WAL archive volume. Use native `pg_basebackup --manifest-checksums=SHA256`, `pg_verifybackup`, and an ephemeral recovery container restoring to a named `pg_create_restore_point()` target (`recovery_target_action = 'promote'`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dedicated `docker-compose.pitr.yml` overlay + native PG 19 PITR tools** | good | good | good | mixed |
| B: Enable `archive_mode = on` on base `docker-compose.yml` inside `--lane pg19` | good | mixed | poor | mixed |
| C: Install third-party `pgBackRest` or `WAL-G` into `Dockerfile.pg19` | good | poor | poor | poor |

- **Why A won (and weakest axis):** Option A mirrors the M9 `docker-compose.chaos.yml` isolation pattern and uses 100% native PG 19 tools inside `A8` with zero third-party binaries. It also keeps the shared two-node `pg19` lane untouched. Its weakest axis is cost because CI boots an ephemeral recovery container and archives WAL segments during each drill.
- **Why B lost:** Mutating the shared base primary for WAL archiving risks polluting Tier 1 and Tier 2 conformance runs.
- **Why C lost:** Adding external backup daemons into `Dockerfile.pg19` violates Axiom `A8` and Rejection Gate 3.

### 4.2. PITR Drill CLI Surface, RPO/RTO Assertions, Integrity Proof, and CI Lane Placement (q5, ADR-064)

**Decision:** **Option A — Add `dba-ops pitr <backup|verify|drill>` with JSON-by-default output, RPO=0 committed-row plus post-target exclusion proof, `--max-rto-secs`, and mandatory `pg_verifybackup` plus `amcheck` `bt_index_check`. Wire the automated PITR drill suite into `--lane chaos` alongside a standalone `--lane pitr` alias.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `dba-ops pitr <backup\|verify\|drill>` inside `--lane chaos` + `--lane pitr` alias** | good | good | good | mixed |
| B: Separate 7th CI lane (`--lane pitr`) decoupled from `--lane chaos` | mixed | good | good | mixed |
| C: Manual operator CLI only without CI gating | good | poor | poor | good |

- **Why A won (and weakest axis):** Every `--lane chaos` run proves live backup integrity, RPO=0, bounded RTO, and `amcheck` cleanliness across `desk`, `atelier`, and `b3zl`. The standalone `--lane pitr` alias also enables fast targeted local runs. Its weakest axis is cost because the PITR container drill adds 30 to 60 seconds to `--lane chaos`.
- **Why B lost:** Decoupling PITR from `--lane chaos` allows standard four-lane verification runs to skip backup drills.
- **Why C lost:** Untested backup scripts drift across PostgreSQL point releases.

### 4.3. Least-Privilege Role Boundary for Native PG 19 REPACK (CONCURRENTLY) (q2, ADR-065)

**Decision:** **Option A — Grant explicit table-level `MAINTAIN` on governed tables (`desk`, `atelier`, `b3zl`, `runtime`) to `pgaaf_direct_operator` (never cluster-wide `pg_maintain`, never table ownership). Run `dba-ops repack` as `pgaaf_direct_operator` over verified mTLS (`current_user = session_user = 'pgaaf_direct_operator'`) with mandatory `lock_timeout` and `statement_timeout`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Explicit table-level `GRANT MAINTAIN` to `pgaaf_direct_operator` over mTLS** | good | good | mixed | good |
| B: Run `dba-ops repack` under `pgaaf_migration_owner` (`SET ROLE`) | mixed | good | good | good |
| C: Grant cluster-wide `pg_maintain` role to `pgaaf_direct_operator` | good | mixed | poor | good |

- **Why A won (and weakest axis):** Option A keeps bloat triage (`dba-ops inspect bloat`) and compaction (`dba-ops repack`) under one least-privilege `pgaaf_direct_operator` credential without granting DDL ownership. Its weakest axis is risk. Kernel SQL and `Forma` DDL codegen must emit `GRANT MAINTAIN` on every governed table, and live PG 19 tests must verify `REPACK (CONCURRENTLY)` succeeds under table-level `MAINTAIN`.
- **Why B lost:** Requiring `$MIGRATION_DSN` for routine table compaction mixes maintenance with schema-ownership credentials.
- **Why C lost:** Cluster-wide `pg_maintain` violates least-privilege scoping across non-governed system or staging relations.

### 4.4. dba-ops repack CLI Workflow, Bloat Threshold Integration, and Partitioned Tables (q6, ADR-065)

**Decision:** **Option A — Evolve `dba-ops repack` into `dba-ops repack <plan|run|status>` with mTLS and `pgaaf_direct_operator` pre-flight, `--lock-timeout` (5000ms), and `--statement-timeout` (300000ms). Add `--from-bloat --min-dead-pct` reusing `OperatorIntrospector::inspect_bloat`, automatic PK or replica-identity index lookup, `--dry-run`, and partitioned leaf walks (skipping `A3` Fact Ledger leaves unless `--include-ledgers`). Output JSON by default, report `pg_stat_progress_repack`, and keep Strict STE100 runbook parity.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `dba-ops repack <plan\|run\|status>` with bloat integration, timeouts, and progress** | good | good | good | good |
| B: Keep bare `dba-ops repack --table --index` with timeouts and JSON only | mixed | good | mixed | good |
| C: Autonomous background repack worker inside `gateway` | good | poor | poor | mixed |

- **Why A won:** Option A scores `good` on every axis. It connects `dba-ops inspect bloat` directly to safe, bounded `REPACK (CONCURRENTLY)` execution with live `pg_stat_progress_repack` observability and zero `A2` or `A7` violations.
- **Why B lost:** Requiring manual index selection and single-table invocations makes multi-table bloat remediation error-prone.
- **Why C lost:** Running `REPACK` from `gateway` violates `A2` role separation and `0331 q7`.

### 4.5. Multi-Tenant Quota Enforcement Layer and Dimensions (q3, ADR-066)

**Decision:** **Option A — Use a hybrid split. Enforce durable quotas (`max_entities_per_instance` and `max_storage_bytes`) transactionally inside PG 19 `SECURITY DEFINER` commit routines to preserve `A1` against direct `psql` bypasses. Enforce transient write-rate quotas (`max_writes_per_minute`) via a per-tenant token bucket in `crates/strata` and `gateway` returning HTTP `429` with `Retry-After`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: PG 19 transactional durable quotas + Rust gateway write-rate token bucket** | good | good | mixed | good |
| B: Enforce entities, storage bytes, and write rate strictly inside PG 19 | mixed | good | mixed | poor |
| C: Enforce all three quota dimensions in `gateway` middleware only | good | poor | poor | good |

- **Why A won (and weakest axis):** Option A enforces durable state caps inside PostgreSQL 19 so direct SQL writes cannot bypass them (`A1`). It keeps high-frequency write-rate throttling in memory in Rust so abusive floods never exhaust database connections or WAL. Its weakest axis is risk because transactional counters must lock per `(tenant_id, app_instance_id)` to prevent contention on `tenant_entitlements`, and gateway rate buckets are per-pod unless budgeted per replica.
- **Why B lost:** Recording every write-rate tick in PostgreSQL adds WAL amplification under burst traffic.
- **Why C lost:** Enforcing durable row and storage caps only in `gateway` violates Axiom `A1`.

### 4.6. Quota Accounting Table, ErrorCatalog SQLSTATE Mapping, and TelemetrySink Counters (q7, ADR-066)

**Decision:** **Option A — Add `runtime.tenant_quota_usage` (`FORCE RLS`, keyed by `(tenant_id, app_instance_id)`, updated atomically on commit with entity-count and `pg_column_size` byte deltas). Add `NOT NULL` default `max_storage_bytes` and `max_writes_per_minute` columns to `runtime.tenant_entitlements`. Reuse canonical `P0013` (`RATE_OR_BUDGET_EXCEEDED`, HTTP `429`, CLI `75`) with structured `RFC 9457` `quota_dimension`, `limit`, and `current` fields, and add bounded-cardinality `pgaaf_quota_rejections_total{dimension,layer}` to `TelemetrySink`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `runtime.tenant_quota_usage` + canonical `P0013` + bounded `pgaaf_quota_rejections_total`** | good | good | good | good |
| B: Same accounting and metric, plus new `P0015` (`403`) for hard caps | mixed | good | mixed | good |
| C: Live `COUNT(*)` and `pg_table_size()` scan on every commit | good | mixed | poor | poor |

- **Why A won:** Option A scores `good` on every axis. `runtime.tenant_quota_usage` avoids `O(N)` table scans and isolates row locks per `(tenant_id, app_instance_id)`. Reusing `P0013` keeps the pruned `ErrorCatalog` (`0507`) minimal and consistent with `provision_app_instance`, while omitting `tenant_id` from Prometheus labels preserves `0549` bounded cardinality.
- **Why B lost:** Splitting `P0013` and `P0015` widens client retry handling across all eight surfaces without added safety.
- **Why C lost:** Scanning full tables on every write creates severe write amplification.

### 4.7. Tenant Offboarding and Crypto-Shredding Architecture under Axiom A3 (q4, ADR-067)

**Decision:** **Option A — Implement pure-Rust per-tenant DEK/KEK AEAD envelope encryption (`aes-gcm` or `chacha20poly1305` plus `hkdf`, MIT/Apache-2.0, `#![forbid(unsafe_code)]`) in `crates/strata`. Wrap PII inside `fact.payload` as a typed `{"_enc":"v1","kid":...,"nonce":...,"ct":...}` JSON envelope satisfying `no_null_jsonb_object`, and store wrapped DEKs in mutable `runtime.tenant_keys` (`FORCE RLS`, KEK held outside PostgreSQL in `Zeroizing<[u8; 32]>`). Destroying the tenant DEK makes all historical `A3` Fact Ledger PII unrecoverable with zero ledger mutations.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pure-Rust DEK/KEK AEAD envelope in `Strata` + `runtime.tenant_keys`** | mixed | good | good | good |
| B: Server-side PG 19 encryption via `pgcrypto` | good | mixed | poor | good |
| C: Partition-per-tenant drop (`DETACH` + `DROP`) | poor | poor | poor | poor |

- **Why A won (and weakest axis):** Option A keeps `A3` Fact Ledgers 100% immutable (`P0007` triggers untouched) and keeps `pgcrypto` out of Core (`0331 q6`). It obeys `deny.toml` pure-Rust rules and keeps plaintext keys out of PostgreSQL memory and WAL. Its weakest axis is UX because encrypted PII inside `fact.payload` cannot use SQL `pg_trgm` or `LIKE`, and operators must provision the external KEK.
- **Why B lost:** `pgcrypto` is an Optional Seam (`0331 q6`), and server-side encryption exposes plaintext keys in PostgreSQL memory and WAL.
- **Why C lost:** Partition-per-tenant drops conflict with shared time-partitioned Fact Ledgers and violate `A3` immutability.

### 4.8. Post-Shred Read/Tombstone Behavior, Mutable Head Scrubbing, and Key Destruction Proof (q8, ADR-067)

**Decision:** **Option A — Execute an atomic four-step `dba-ops tenant offboard --tenant-id UUID --confirm-shred` flow. Step 1 revokes tenant `principal_bindings` (bumping `principal_policy_epoch` for immediate SSE/WS eviction) and sets `lifecycle_state` and `app_instances.status` to `offboarded` (rejecting writes with `P0016`, HTTP `410 Gone`, CLI `77`). Step 2 zeroes wrapped DEK bytes in `runtime.tenant_keys` (`key_state = 'shredded'`, `wrapped_dek = ''::bytea`). Step 3 scrubs mutable PII head columns in place with `[SHREDDED]` sentinels while leaving `A3` Fact Ledgers untouched. Step 4 appends an immutable `runtime.tenant_offboarding_receipt` row, emits JSON `OffboardingCertificate`, and decodes post-shred audit reads as `RedactedPii` tombstones.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Revoke + DEK shred + `[SHREDDED]` head scrub + `P0016` (`410`) + `OffboardingCertificate`** | good | good | good | good |
| B: Encrypt mutable heads with the tenant DEK instead of scrubbing | poor | mixed | mixed | good |
| C: Hard-delete mutable head rows in reverse FK order and return `404` | mixed | mixed | poor | good |

- **Why A won:** Option A scores `good` on every axis. Keeping active mutable head columns plaintext preserves `pg_trgm` search and domain `CHECK` rules. Scrubbing them with `[SHREDDED]` on offboarding preserves `NOT NULL` and `ON DELETE RESTRICT` referential integrity. Destroying the DEK shreds every immutable `A3` Fact Ledger row without mutating it, while `P0016` (`410 Gone`), `OffboardingCertificate`, and `RedactedPii` tombstones give deterministic post-shred behavior across `desk`, `atelier`, and `b3zl`.
- **Why B lost:** Encrypting mutable head columns breaks SQL `pg_trgm` search and domain length/format `CHECK` constraints for active tenants.
- **Why C lost:** Hard-deleting mutable heads fights `ON DELETE RESTRICT` FKs and turns explicit offboarding tombstones into ambiguous `404` responses.

## 5. Routine Choices

- **ADR numbering, visual parity, and Linear ticket granularity (`q9` -> Option A):** Record `ADR-064` through `ADR-067` inside `docs/05-architecture/0531-m9-1-pitr-repack-and-tenant-offboarding-decisions.md` paired with its Catppuccin Mocha `-visual.html` companion. Create 1 Wayfinder Map (`wayfinder:map`), 1 Ratified Spec (`ready-for-agent`), and 5 ordered `ready-for-agent` implementation child tickets under Project `P-S-15` Milestone `M9.1` (`910a31df-1bcb-412e-b9d3-a2f72b566169`).

## 6. Verified Facts

- `sql/kernel/01_roles_and_extensions.sql` grants `pg_read_all_stats`, `pg_stat_scan_tables`, `pg_stat_statements` `SELECT`, and `amcheck` `EXECUTE` solely to `pgaaf_direct_operator`, while `pgaaf_migration_owner` owns all schemas and tables.
- `infra/pg19-harness/init-primary.sh` sets `wal_level = replica`, `hot_standby = on`, `synchronous_commit = on`, and `track_commit_timestamp = on`, and creates `replicator` with `REPLICATION LOGIN`, but sets no `archive_mode` or `archive_command`.
- `crates/bin/dba-ops/src/inspect.rs` already enforces mTLS pre-connect, `current_user = session_user = 'pgaaf_direct_operator'`, `pg_stat_ssl.ssl = true`, and `SessionTimeouts`, and `inspect bloat` already computes `repack_candidate: bool`.
- `crates/bin/dba-ops/src/lib.rs` (`cmd_repack`) currently executes bare `REPACK (CONCURRENTLY)` with zero mTLS, role, timeout, or bloat checks.
- `sql/kernel/02_runtime_schema.sql` defines `runtime.tenant_entitlements` (`max_app_instances`, `max_entities_per_instance`), enforces only `max_app_instances` via `P0013` in `provision_app_instance`, and blocks `P0008`/`P0014` in `runtime.error_catalog`.
- `sql/kernel/03_ledgerdesk_reference.sql`, `04_atelier_app.sql`, and `05_b3zl_app.sql` enforce `REVOKE UPDATE, DELETE, TRUNCATE` plus `ENABLE ALWAYS` `P0007` triggers on `desk.work_item_fact`, `atelier.model_project_fact`, and `b3zl.bead_fact`.
- `deny.toml` bans `openssl-sys` and `libpq-sys` and allows only permissive licenses (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Unicode-3.0`, `Zlib`) in headless `A8` CI.

## 7. Risks

- **PG 19 `MAINTAIN` privilege behavior with `REPACK (CONCURRENTLY)`:** Verify on live PG 19 in Tier 2 that table-level `GRANT MAINTAIN` permits `REPACK (CONCURRENTLY)` without table ownership. If PG 19 requires an extra index or schema grant, scope it tightly in `sql/kernel/01_roles_and_extensions.sql` and `Forma` DDL codegen.
- **Hot-row lock contention on quota updates:** Scope `runtime.tenant_quota_usage` rows by `(tenant_id, app_instance_id)` so concurrent writes across separate app instances do not serialize on `runtime.tenant_entitlements`.
- **KEK rotation and availability:** Store the active KEK in `Zeroizing<[u8; 32]>` loaded from `PGAAF_TENANT_KEK_HEX` (or KMS adapter) and key `runtime.tenant_keys` with `kek_version` so future KEK re-wrapping needs no ledger re-encryption.
- **WAL archive disk growth in CI:** Bound `docker-compose.pitr.yml` volumes to ephemeral runs and tear them down with `docker compose down -v` in `scripts/local-ci.sh`.

## 8. Deferred

- **External cloud KMS (AWS KMS, GCP KMS, HashiCorp Vault) adapters:** Out of scope for `M9.1`. They plug behind the `Zeroizing` KEK provider trait in `crates/strata`.
- **Cross-pod distributed write-rate coordination:** Per-pod token buckets in `Gateway` cover single-cluster deployments. Global distributed rate state stays outside Core under `A8`.
- **Automated online KEK re-wrapping CLI:** `runtime.tenant_keys` reserves `kek_version` for `M10`.

## 9. Open Threads

None. All nine grill decisions (`q1` through `q9`) resolved cleanly with Option `A`.

## 10. Detailed Implementation Plan

### 10.1. Workspace Wiring and Module Seams

| Action | File Target | Responsibility |
| --- | --- | --- |
| `Modify` | `sql/kernel/01_roles_and_extensions.sql` and `crates/forma/src/` | Emit explicit `GRANT MAINTAIN ON TABLE ... TO pgaaf_direct_operator` on governed domain and runtime tables (`ADR-065`) |
| `Modify` | `sql/kernel/02_runtime_schema.sql` | Add `max_storage_bytes`, `max_writes_per_minute`, and `lifecycle_state` to `runtime.tenant_entitlements`. Add `offboarded` to `runtime.instance_status`, `P0016` (`410`, `77`) to `runtime.error_catalog`, and `FORCE RLS` tables `tenant_quota_usage`, `tenant_keys`, and `tenant_offboarding_receipt` |
| `Create` | `crates/strata/src/crypto.rs` and `crates/strata/src/quota.rs` | Pure-Rust AEAD (`aes-gcm` + `hkdf` + `zeroize`) DEK/KEK envelope, `RedactedPii` tombstone decoding, and per-tenant write-rate token bucket (`ADR-066`, `ADR-067`) |
| `Modify` | `crates/strata/src/telemetry.rs` and `crates/strata/Cargo.toml` | Add `pgaaf_quota_rejections_total{dimension,layer}` atomic counter and pure-Rust AEAD dependencies passing `cargo deny` |
| `Modify` | `crates/bin/gateway/src/backend.rs` and `crates/bin/gateway/src/registry*.rs` | Enforce per-tenant write-rate bucket (`429` + `Retry-After`), block `offboarded` tenants (`P0016` / `410`), and wrap/unwrap PII envelopes in `fact.payload` |
| `Create` | `crates/bin/dba-ops/src/pitr.rs`, `repack.rs`, `offboard.rs` | Implement `dba-ops pitr <backup\|verify\|drill>`, `dba-ops repack <plan\|run\|status>`, and `dba-ops tenant offboard` with mTLS, role checks, timeouts, and JSON output |
| `Create` | `infra/pg19-harness/docker-compose.pitr.yml` and `init-primary-pitr.sh` | Dedicated PITR Compose overlay (`archive_mode = on`, shared WAL archive volume, ephemeral recovery service) |
| `Create` | `crates/conformance/tests/m9_1_pitr_repack_quota_offboard.rs` | End-to-end live PG 19 conformance suite covering PITR RPO=0/RTO/`amcheck`, `REPACK` under `MAINTAIN`, quota `P0013` + `/metrics`, and `A3`-preserving crypto-shredding across `desk`, `atelier`, and `b3zl` |
| `Modify` | `scripts/local-ci.sh` and `.github/workflows/ci.yml` | Wire `m9_1_pitr_repack_quota_offboard` into `--lane chaos` plus standalone `--lane pitr` alias |

### 10.2. SQL, Crypto, Quota, and Telemetry Contracts

1. **Tenant Entitlements and Quota Accounting (`ADR-066`):**
   - `runtime.tenant_entitlements` adds `max_storage_bytes bigint NOT NULL DEFAULT 1073741824 CHECK (max_storage_bytes >= 1024)`, `max_writes_per_minute integer NOT NULL DEFAULT 600 CHECK (max_writes_per_minute >= 1)`, and `lifecycle_state text NOT NULL DEFAULT 'active' CHECK (lifecycle_state IN ('active', 'offboarded'))`.
   - `runtime.tenant_quota_usage` (`PRIMARY KEY (tenant_id, app_instance_id)`, `FORCE RLS`) stores `entity_count bigint NOT NULL DEFAULT 0`, `storage_bytes bigint NOT NULL DEFAULT 0`, and `updated_at timestamptz NOT NULL`.
   - Commit routines call `runtime.enforce_tenant_quota(p_entity_delta bigint, p_bytes_delta bigint)` (`SECURITY DEFINER`, `SET search_path = pg_catalog, pg_temp`), raising `P0013` when `entity_count + p_entity_delta > max_entities_per_instance` or `storage_bytes + p_bytes_delta > max_storage_bytes`.
   - `TelemetrySink` adds `pgaaf_quota_rejections_total` (Counter) with closed labels `dimension` (`instances`, `entities`, `storage_bytes`, `write_rate`) and `layer` (`pg19`, `gateway`).
2. **Envelope Encryption and Offboarding (`ADR-067`):**
   - `runtime.tenant_keys` (`PRIMARY KEY (tenant_id, kid)`, `FORCE RLS`) stores `kek_version smallint NOT NULL`, `wrapped_dek bytea NOT NULL`, `key_digest_sha256 text NOT NULL`, `key_state text NOT NULL CHECK (key_state IN ('active', 'rotating', 'shredded'))`, and `updated_at timestamptz NOT NULL`.
   - Encrypted PII fields inside `fact.payload` use `{"_enc":"v1","kid":"<uuid>","nonce":"<b64url>","ct":"<b64url>"}` with AES-256-GCM AAD bound to `(tenant_id, app_instance_id, fact_table, kid)`.
   - `runtime.error_catalog` adds `('P0016', 'TENANT_OFFBOARDED', 410, 77, true, false, 'urn:pgaaf:error:tenant-offboarded', 'Tenant Offboarded', 'Tenant is offboarded and its encryption keys are destroyed.', 'kernel')`.
   - `runtime.tenant_offboarding_receipt` is an append-only `A3` table guarded by `ENABLE ALWAYS` `P0007` triggers recording `(receipt_id, tenant_id, shredded_kid, key_digest_before, fact_rows_retained, shred_proof_sha256, operator_principal, shredded_at)`.

### 10.3. Operator CLI Help Strings, JSON Schemas, and Error Messages (Strict STE100)

#### 10.3.1. Help Strings

- `dba-ops pitr backup --dsn DSN --out DIR` — Create a SHA-256 checksummed base backup with `pg_basebackup`.
- `dba-ops pitr verify --backup-dir DIR` — Validate backup manifest checksums with `pg_verifybackup`.
- `dba-ops pitr drill --dsn DSN --backup-dir DIR --archive-dir DIR --restore-point NAME [--max-rto-secs N] [--format json|table]` — Run a full PITR restore drill, verify RPO=0 and RTO, and run `amcheck`.
- `dba-ops repack plan --dsn DSN [--schema NAME] [--min-dead-pct N] [--format json|table]` — List bloated tables that pass the repack threshold and resolve their target indexes.
- `dba-ops repack run --dsn DSN [--table SCHEMA.TABLE [--index IDX] | --from-bloat --min-dead-pct N] [--lock-timeout MS] [--statement-timeout MS] [--include-ledgers] [--dry-run] [--format json|table]` — Compact target tables with native PG 19 `REPACK (CONCURRENTLY)` as `pgaaf_direct_operator`.
- `dba-ops repack status --dsn DSN [--format json|table]` — Read active compaction progress from `pg_stat_progress_repack`.
- `dba-ops tenant offboard --dsn DSN --tenant-id UUID --confirm-shred [--format json|table]` — Revoke tenant principals, destroy wrapped DEKs, scrub mutable heads, and emit an `OffboardingCertificate`.

#### 10.3.2. JSON Output Fields and Exit Codes

- Every command emits `{"command": "...", "ok": true, ...}` by default (`exit 0` ok, `exit 1` operational or pre-flight error, `exit 2` integrity or RPO/RTO assertion failure).
- `pitr drill` returns `backup_verified`, `rpo_zero_verified`, `post_target_excluded`, `amcheck_clean`, `rto_secs`, and `max_rto_secs`.
- `tenant offboard` returns `OffboardingCertificate` containing `tenant_id`, `shredded_kid`, `key_digest_before`, `fact_rows_retained`, `heads_scrubbed`, `shred_proof_sha256`, and `shredded_at`.

#### 10.3.3. Error Messages

- `ERR_PITR_VERIFY_FAILED`: `Backup verification failed for '<dir>'. Inspect the manifest output and take a new base backup.`
- `ERR_PITR_RTO_EXCEEDED`: `Recovery took '<actual>s' and exceeded the '<max>s' RTO limit.`
- `ERR_REPACK_MAINTAIN_REQUIRED`: `Role 'pgaaf_direct_operator' lacks MAINTAIN privilege on '<table>'. Grant MAINTAIN and retry.`
- `ERR_REPACK_INDEX_MISSING`: `Table '<table>' has no primary key or replica identity index for REPACK (CONCURRENTLY).`
- `ERR_TENANT_OFFBOARD_CONFIRM_REQUIRED`: `Tenant offboarding destroys encryption keys permanently. Pass --confirm-shred to proceed.`
- `ERR_TENANT_ALREADY_OFFBOARDED`: `Tenant '<tenant_id>' is already offboarded. Inspect runtime.tenant_offboarding_receipt for proof.`

### 10.4. Operator Runbook Procedures (Strict STE100)

#### 10.4.1. Automated PITR Drill and Point-in-Time Restore

1. Run `dba-ops pitr backup --dsn "$OPERATOR_DSN" --out "$BACKUP_DIR"` to capture a checksummed base backup.
2. Run `dba-ops pitr verify --backup-dir "$BACKUP_DIR"` to verify every file against `backup_manifest`.
3. Run `dba-ops pitr drill --dsn "$OPERATOR_DSN" --backup-dir "$BACKUP_DIR" --archive-dir "$WAL_DIR" --restore-point "$POINT" --max-rto-secs 60`.
4. Confirm that `rpo_zero_verified`, `post_target_excluded`, and `amcheck_clean` are all `true`.

#### 10.4.2. Online Table Compaction with REPACK (CONCURRENTLY)

1. Run `dba-ops repack plan --dsn "$OPERATOR_DSN" --min-dead-pct 20` to list repack candidates and resolved indexes.
2. Run `dba-ops repack run --dsn "$OPERATOR_DSN" --from-bloat --min-dead-pct 20 --dry-run` to inspect the command plan.
3. Run `dba-ops repack run --dsn "$OPERATOR_DSN" --from-bloat --min-dead-pct 20 --lock-timeout 5000 --statement-timeout 300000`.
4. Run `dba-ops repack status --dsn "$OPERATOR_DSN"` in a second terminal to track `pg_stat_progress_repack`.

#### 10.4.3. Multi-Tenant Quota Triage

1. Open the admin `/metrics` endpoint and inspect `pgaaf_quota_rejections_total` by `dimension` and `layer`.
2. Query `runtime.tenant_entitlements` and `runtime.tenant_quota_usage` for the affected `(tenant_id, app_instance_id)`.
3. Update `max_entities_per_instance`, `max_storage_bytes`, or `max_writes_per_minute` only after operator approval.

#### 10.4.4. Tenant Offboarding and Crypto-Shredding

1. Confirm written offboarding authorization for the target `tenant_id`.
2. Run `dba-ops tenant offboard --dsn "$MIGRATION_DSN" --tenant-id "$TENANT_ID" --confirm-shred` over verified mTLS.
3. Archive the returned `OffboardingCertificate` JSON and confirm `fact_rows_retained` matches the pre-shred ledger count.
4. Confirm that tenant API calls return HTTP `410` (`P0016`) and operator audit reads return `RedactedPii` tombstones.

### 10.5. Harness Topology and Verification Commands

- **PITR Overlay (`infra/pg19-harness/docker-compose.pitr.yml`):** Boots `pg19-pitr-primary` (`archive_mode = on`, writing WAL to shared volume `pg19_pitr_wal_archive`) and ephemeral `pg19-pitr-restore` mounting the base backup and WAL archive for restore-point promotion.
- **Verification Commands:**

```bash
cargo deny --exclude pgaaf-surface-desktop-slint check
cargo clippy --all-targets -- -D warnings
cargo test --package pgaaf-conformance --test static_dag_and_purity
./scripts/local-ci.sh --lane static --lane archify --lane pg19 --lane chaos
./scripts/local-ci.sh --lane pitr
```

## 11. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Wave 7 Production Ops, Failover, and Telemetry Hardening Decisions (M9)](0549-wave7-production-ops-failover-and-telemetry-decisions.md)
- Next: [Milestone M10 Wave 8 Conflict Resolution UX, SSE Reconnect Backfill, Rex Live Panes, and Online KEK Rotation Decisions](0532-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
