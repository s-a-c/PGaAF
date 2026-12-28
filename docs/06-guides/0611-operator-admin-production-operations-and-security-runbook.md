---
type: playbook
title: Operator and Admin Production Operations and Security Runbook
description: Production runbook for PostgreSQL 19 roles, Dual-Path Session Trust, dba-ops telemetry, partition rollover, PITR drills, REPACK, KEK rotation, tenant offboarding, and optional seams.
tags: [guides, operations, security, dba-ops, pg19, pitr, repack, rls, admin]
timestamp: 2026-12-28
provenance: agent
status: stable
related: [docs/0502, docs/0531, docs/0532, docs/0537, docs/0549, docs/0559, docs/0562, docs/0601, docs/0607, docs/0698]
---

# Operator and Admin Production Operations and Security Runbook

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Overview](#1-overview)
- [2. Five-Role Trust Model and Connection Topology](#2-five-role-trust-model-and-connection-topology)
- [3. Direct Operator Telemetry and Integrity Checks](#3-direct-operator-telemetry-and-integrity-checks)
- [4. Partition Rollover, Idempotency Maintenance, and Online REPACK](#4-partition-rollover-idempotency-maintenance-and-online-repack)
- [5. Automated PITR Drills and Failover Checks](#5-automated-pitr-drills-and-failover-checks)
- [6. Online KEK Rotation, Policy Revocation, and Tenant Offboarding](#6-online-kek-rotation-policy-revocation-and-tenant-offboarding)
- [7. Optional Gate 5 Adapter Seams](#7-optional-gate-5-adapter-seams)
- [8. Production Error Triage Reference](#8-production-error-triage-reference)
- [9. Navigation](#9-navigation)

</details>

---

## 1. Overview

This runbook gives PostgreSQL 19 operators and administrators concrete steps for production operations and security. Every command uses the least-privilege `dba-ops` binary over mTLS and keeps `A1` through `A8` invariants intact.

```mermaid
---
title: PGaAF v3 Operator Control Plane and Trust Boundaries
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
    OP["Operator (mTLS verify-full)"]
    DBA["dba-ops CLI"]
    ROLE["pgaaf_direct_operator"]
    PG["PostgreSQL 19 Primary + Standby"]
    GW["pgaaf-gateway (pgaaf_gateway_role)"]
    WRK["pgaaf-outbox-worker (pgaaf_outbox_worker)"]
    MIG["Migration Owner (pgaaf_migration_owner)"]
    MET["/metrics + OTLP Collector"]

    OP --> DBA --> ROLE --> PG
    GW --> PG
    WRK --> PG
    MIG --> PG
    GW --> MET
    WRK --> MET
```

Diagram summary: Operators run `dba-ops` through `pgaaf_direct_operator` over mTLS `verify-full` connections. The gateway, outbox worker, and migration owner each connect to PostgreSQL 19 with separate least-privilege roles. The gateway and worker export `/metrics` and OTLP telemetry.

## 2. Five-Role Trust Model and Connection Topology

PostgreSQL 19 isolates every runtime component behind Dual-Path Session Trust and `FORCE RLS`. No runtime role receives `SUPERUSER` or `BYPASSRLS`.

| Role | Used By | Scope |
| --- | --- | --- |
| `pgaaf_gateway_role` | `pgaaf-gateway` | Connects via `BoundedManager` pooled sessions and sets scoped transaction settings. |
| `pgaaf_kernel_exec` | Kernel routines | Runs `SECURITY DEFINER` kernel routines with locked `search_path`. |
| `pgaaf_outbox_worker` | `pgaaf-outbox-worker` | Reads and delivers `runtime.outbox` entries with `FOR UPDATE SKIP LOCKED`. |
| `pgaaf_migration_owner` | `dba-ops migrate` | Owns schema DDL, type epochs, and `runtime.schema_migrations`. |
| `pgaaf_direct_operator` | `dba-ops` | Runs direct introspection, partition rollover, PITR checks, and tenant offboarding. |

Require `sslmode=verify-full` and client certificates on every non-loopback DSN. Keep `BoundedManager` pool limits below PostgreSQL `max_connections`. Reserve separate capacity for `pgaaf_direct_operator` and `pgaaf_outbox_worker`.

## 3. Direct Operator Telemetry and Integrity Checks

Use `dba-ops inspect` with `PGAAF_OPERATOR_DSN` to inspect database health without superuser access. The gateway and worker roles have zero introspection access.

```sh
dba-ops inspect statements --dsn "$PGAAF_OPERATOR_DSN"
dba-ops inspect bloat --dsn "$PGAAF_OPERATOR_DSN"
dba-ops inspect integrity --dsn "$PGAAF_OPERATOR_DSN"
```

1. Run `inspect statements` to list slow queries from `pg_stat_statements`.
2. Run `inspect bloat` to measure table and index bloat from `pgstattuple`.
3. Run `inspect integrity` to check B-tree and heap integrity through `amcheck`.

Enable live service telemetry with two environment variables on `pgaaf-gateway` and `pgaaf-outbox-worker`:

- Set `PGAAF_METRICS_BIND=0.0.0.0:9090` to expose Prometheus metrics at `/metrics`.
- Set `OTEL_EXPORTER_OTLP_ENDPOINT` to send OTLP/HTTP JSON traces and metrics.

## 4. Partition Rollover, Idempotency Maintenance, and Online REPACK

Run scheduled maintenance through `dba-ops` so `A3` fact ledgers and idempotency windows keep valid partitions.

```sh
dba-ops partition status --dsn "$PGAAF_OPERATOR_DSN"
dba-ops partition rollover --dsn "$PGAAF_MIGRATION_DSN"
dba-ops partition detach --dsn "$PGAAF_MIGRATION_DSN"

dba-ops idempotency ensure-partitions --dsn "$PGAAF_MIGRATION_DSN" --days-ahead 7
```

1. Run `partition status` before maintenance to list active and upcoming partitions.
2. Run `partition rollover` to create future range partitions before traffic arrives.
3. Run `partition detach` only after retention policy permits archive export.
4. Run `idempotency ensure-partitions --days-ahead 7` daily to cover the 7-day UTC receipt window.

Reclaim table bloat online with native PostgreSQL 19 `REPACK (CONCURRENTLY)`.

```sh
dba-ops repack plan --dsn "$PGAAF_OPERATOR_DSN"
dba-ops repack run --dsn "$PGAAF_OPERATOR_DSN"
dba-ops repack status --dsn "$PGAAF_OPERATOR_DSN"
```

Always run `repack plan` first. Stop if free disk space is below the reported estimate.

## 5. Automated PITR Drills and Failover Checks

Test backups and streaming failover regularly with `dba-ops pitr` and the Docker Compose harness.

```sh
dba-ops pitr backup
dba-ops pitr verify
dba-ops pitr drill
```

1. Run `pitr backup` to create a base backup with WAL archiving enabled.
2. Run `pitr verify` to check backup manifest checksums.
3. Run `pitr drill` to restore to an isolated instance and check target recovery state.

Streaming standbys serve causal reads using `WAIT FOR LSN ... NO_THROW` against each client `(timeline_id, lsn)` token. Run the local chaos and PITR lanes before major upgrades.

```sh
./scripts/local-ci.sh --lane chaos --lane pitr
```

## 6. Online KEK Rotation, Policy Revocation, and Tenant Offboarding

Manage tenant keys, revoked principals, and outbox dead-letter items through explicit `dba-ops` commands.

### 6.1. Rotate master keys online

Use `KekRing` so the gateway unwraps old and new key versions during rotation.

```sh
dba-ops tenant rotate-kek --dsn "$PGAAF_OPERATOR_DSN"
```

Online rotation re-wraps tenant DEK envelopes without rewriting immutable `A3` fact ledger rows.

### 6.2. Sync policy epochs and handle outbox entries

Run `epoch-sync` after bulk role revocations so stream coordinators evict stale sessions.

```sh
dba-ops epoch-sync --dsn "$PGAAF_OPERATOR_DSN"
dba-ops outbox replay --dsn "$PGAAF_OPERATOR_DSN" --seq 42
dba-ops outbox skip --dsn "$PGAAF_OPERATOR_DSN" --seq 43
```

Use `outbox replay` only for idempotent downstream handlers. Record an incident ticket before you run `outbox skip`.

### 6.3. Offboard a tenant with crypto-shredding

Offboarding destroys the tenant DEK and records an `OffboardingCertificate` in `runtime.tenant_offboarding_receipt`. Historical `A3` ledger rows stay intact and unrecoverable.

```sh
dba-ops tenant offboard --dsn "$PGAAF_OPERATOR_DSN"
```

After offboarding completes, requests for that tenant fail closed with SQLSTATE `P0016` (HTTP `410`).

## 7. Optional Gate 5 Adapter Seams

Core PostgreSQL 19 requires six extensions: `btree_gist`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`, and `plpgsql_check`. Optional extensions stay isolated outside the core workspace.

| Seam Group | Extensions | Harness Compose File |
| --- | --- | --- |
| Permissive `sql/seams/` | `pgcrypto`, `ltree`, `pgaudit`, `pgvector`, `pg_partman` | `infra/pg19-harness/docker-compose.seams.yml` |
| Isolated `GPL-2.0+` | `PostGIS` | `infra/pg19-harness/docker-compose.postgis.yml` |

Run `./scripts/local-ci.sh --lane seams` to test permissive seams. Run `./scripts/local-ci.sh --lane postgis` to test isolated `PostGIS` containers. Never install `GPL-2.0+` `PostGIS` into the core headless runtime image.

## 8. Production Error Triage Reference

Use this table to map kernel SQLSTATE codes to operator actions.

| SQLSTATE | Code | HTTP | CLI Exit | Operator Action |
| --- | --- | --- | --- | --- |
| `P0004` | `POLICY_EPOCH_STALE` | `409` | `75` | Check `pgaaf_policy_epoch` notifications reach the gateway. Ask clients to refresh discovery. |
| `P0006` | `FORBIDDEN_OPERATION` | `403` | `77` | Check `runtime.principal_bindings` roles and `FORCE RLS` policies. |
| `P0007` | `IMMUTABLE_FACT_LEDGER` | `403` | `77` | Reject direct updates or deletes on `A3` ledger tables. Append a compensating fact instead. |
| `P0009` | `PRECONDITION_CONFLICT` | `409` | `75` | Expected during concurrent edits. Clients reload `ConflictContext` and retry with the new `ledger_seq`. |
| `P0011` | `CAUSAL_WAIT_TIMEOUT` | `503` | `75` | Check standby replication lag and `pg_stat_replication` health. |
| `P0013` | `RATE_OR_BUDGET_EXCEEDED` | `429` | `75` | Inspect tenant quotas and MCP token budget usage. |
| `P0016` | `TENANT_OFFBOARDED` | `410` | `77` | Expected after crypto-shredding. Check the receipt in `runtime.tenant_offboarding_receipt`. |

## 9. Navigation

- Up: [Guides Documentation Contents](0601-contents.md)
- Previous: [Multi-App MCP Budgets, Task Streaming, and Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md)
- Next: [Developer Guide to Domain Modules, Forma Types, and Local CI](0613-developer-domain-modules-forma-types-and-local-ci.md)
- Related: [Signed Releases, OCI Images, and SBOM Verification](0607-signed-releases-oci-and-sbom-verification.md)
- Index: [Guides Semantic Index and Glossary](0698-index.md)
