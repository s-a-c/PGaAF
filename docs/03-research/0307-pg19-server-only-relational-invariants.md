---
type: research
title: PostgreSQL 19 Server-Only Relational Invariants and PGlite Excision
description: Technical audit of PGlite compromises deleted on server-only PostgreSQL 19, verified PG 19 capabilities, relational invariant mechanisms, and remaining hazards.
tags: [research, postgresql, pg19, security, invariants]
timestamp: 2026-12-13
provenance: agent
status: draft
related: [docs/0301, docs/0302, docs/0304, docs/0308, docs/0311]
---

# PostgreSQL 19 Server-Only Relational Invariants and PGlite Excision

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Ten PGlite Compromises Eliminated on Server-Only PG 19](#1-ten-pglite-compromises-eliminated-on-server-only-pg-19)
- [2. Verified PG 19.0 Capabilities vs Reverted Beta 4 Features](#2-verified-pg-190-capabilities-vs-reverted-beta-4-features)
  - [2.1. Verified PG 19.0 Capabilities](#21-verified-pg-190-capabilities)
  - [2.2. Reverted Beta 4 Features and Unverified Extensions](#22-reverted-beta-4-features-and-unverified-extensions)
- [3. Database-Enforced Relational Invariant Architecture](#3-database-enforced-relational-invariant-architecture)
- [4. Operational and Security Hazards Remaining on Server-Only PG 19](#4-operational-and-security-hazards-remaining-on-server-only-pg-19)

</details>

---

## 1. Ten PGlite Compromises Eliminated on Server-Only PG 19

Deleting `PGlite` (`@electric-sql/pglite`) and the `LOCAL` profile ends ten structural compromises documented across `ADR-016` to `ADR-018`, `ADR-057`, `ADR-058`, `0316`, `0317`, and `0319`:

1. **`LOCAL`/`SERVER`/`CORE` profile split:** Deletes dual-engine capability negotiation and `CROSS-0001..0010` differential harnesses (`ADR-016` to `ADR-018`).
2. **`pg18_wasm_compatible` AST gate (`FORMA-PG18-001` / `P0014`):** Deletes the compiler wall blocking PG 19 SQL in compiled packages (`ADR-057` §4, `0317` §6.2).
3. **Custom `runtime.encode_base64url()` SQL shim:** Deletes the manual wrapper needed because PGlite `18.6`/`18.7` rejected `base64url` (`0317` §2.5).
4. **Two-stage validation split:** PGlite failed `CREATE EXTENSION plpgsql_check` with `0A000`. Server-only PG 19 runs `plpgsql_check` on every validation pass (`0316` §3.3).
5. **Superuser `postgres` RLS-bypass carve-out:** PGlite booted as `postgres` (`rolsuper=true`), forcing an unsafe carve-out inside `is_trusted_pooled_session()` (`0316` §5.1, `goldfish_review_report.md` EGM-02).
6. **PGlite version drift and `25P02` quirks:** Deletes `0.5.9` vs `0.5.17` vs `REL_18_3` drift and divergent transaction rollback behavior (`0316` §5.2, `0319` §2.2).
7. **Manual JS `btree_gist` wiring:** PG 19 ships `btree_gist 1.9` in standard contrib (`0316` §4).
8. **WASM/JS host shims and extension bans:** Deletes `@effect/sql-pglite`, `jco`, and the Emscripten `SIDE_MODULE` ban on native extensions (`031504` §2.3, `0318` §3).
9. **Browser VFS, mutex deadlocks, and dataset pruning:** Deletes `_runExclusiveTransaction` deadlocks, `OpfsAhpFS` Web Locks, and 25 MB slice caps (`0319` §4, `ADR-058` §3).
10. **Hybrid local schema co-location and `WAIT FOR LSN` no-ops:** Every environment runs real PG 19 `WAIT FOR LSN` and real database isolation (`ADR-058` §1, §3).

```mermaid
---
title: Security and Dialect Simplification After PGlite Excision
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
    subgraph OLD["v2 Dual-Engine Path"]
        F1["Forma AST"] --> GATE["pg18_wasm_compatible Gate"]
        GATE --> PGL["PGlite 18.7 (postgres superuser)"]
        GATE --> PG19A["PG 19 Server"]
        PGL --> CARVE["Unsafe session_user=postgres Carve-Out"]
    end
    subgraph NEW["v3 Server-Only PG 19 Path"]
        F2["Forma Native PG 19 Compiler"] --> CHECK["plpgsql_check v2.11+ + BEGIN ATOMIC"]
        CHECK --> PG19B["PG 19.0 Server (NOSUPERUSER NOBYPASSRLS)"]
        PG19B --> FULL["WAIT FOR LSN + ON CONFLICT DO SELECT + base64url"]
    end
    OLD -. "Excise PGlite" .-> NEW
```

Diagram summary: Deleting PGlite ends the `pg18_wasm_compatible` compiler wall and the unsafe `postgres` superuser RLS carve-out, routing Forma directly to PG 19.0 with unconditional `plpgsql_check`.

## 2. Verified PG 19.0 Capabilities Vs Reverted Beta 4 Features

Archive evidence in `research-pg19-extensions-nobypassrls/repos/pgaaf-pgaak/docs/03-research/0316-pg19-extensions-and-nobypassrls-parity.md` and `0317-runtime-contract-metadata-and-discover-surface-abi.md` separates live-verified PG 19.0 (`server_version_num = 190000`) features from Beta 4 features that PostgreSQL reverted.

### 2.1. Verified PG 19.0 Capabilities

- **Causal reads (`WAIT FOR LSN`):** PG 19.0 supports `WAIT FOR LSN '<lsn>' WITH (MODE 'standby_replay', TIMEOUT '...', NO_THROW)` as a top-level statement (`ADR-058` §3).
- **Zero-bloat idempotent reads (`INSERT ... ON CONFLICT ... DO SELECT RETURNING`):** Returns the existing row on conflict with zero dead tuples or WAL writes (`0317` §6.2).
- **Online compaction (`REPACK (CONCURRENTLY)`):** Compacts bloat with progress reporting via `pg_stat_progress_repack`, requiring a primary key or replica identity index (`0317` §6.2).
- **Scalable `NOTIFY` and dynamic logical replication:** `NOTIFY` wakes only subscribed backends, and `wal_level = replica` elevates dynamically when the first logical slot opens (`ADR-058` §3).
- **Auth and TLS hardening:** `pg_hosts.conf` SNI, native `oauth` with `oauth_validator_libraries` (`SYSTEM_USER`), `standard_conforming_strings` forced on, and CR/LF banned in identifiers (`0321` §1–2).
- **Built-ins and temporal constraints:** `error_on_null()`, RFC 4648 §5 `base64url` `encode`/`decode`, `pg_plan_advice`, `WITHOUT OVERLAPS`, and `FOREIGN KEY ... PERIOD` (`0316` §4, `0317` §6.2).
- **Verified extensions:** `plpgsql_check` `v2.11.1` (PGDG package `postgresql-19-plpgsql-check`) and `btree_gist 1.9` are live-verified on `postgres:19.0` (`0316` §3–4).

### 2.2. Reverted Beta 4 Features and Unverified Extensions

Never design against these five reverted PG 19 Beta 4 features (`0316` §1, `ADR-057` §4):

1. `SQL/PGQ` (`CREATE PROPERTY GRAPH`, `GRAPH_TABLE`).
2. `FOR PORTION OF`.
3. `ALTER TABLE ... MERGE/SPLIT PARTITIONS`.
4. `pg_get_*_ddl()` functions.
5. Online checksum toggling.

Treat `pg_cron`, `plrust`, `plv8`, `pgvector`, `pg_search`, and `pg_duckdb` as unverified on PG 19.0 (`0319` §4). `pgroll` is an external migration tool pattern, not a PostgreSQL extension.

## 3. Database-Enforced Relational Invariant Architecture

Every domain invariant must fail closed inside PostgreSQL 19 even when a caller bypasses the Rust gateway (`0307`, `0316`, `0317`):

| Invariant Layer | PG 19 Mechanism | Mechanical Catalog Verification |
| --- | --- | --- |
| **Null-Impossible Domains** | Dual `CREATE DOMAIN ... NOT NULL CHECK (...)` plus explicit column `NOT NULL`. | `pg_attribute.attnotnull = true` and `pg_constraint.contype = 'n'` with `convalidated`. |
| **No-Null Arrays and JSONB** | Domain `CHECK` banning `NULL` array elements and nested JSON `null` via `jsonb_path_exists`. | `plpgsql_check` plus static SQL ban on `NOT IN`, unguarded outer joins, and `CASE` without `ELSE`. |
| **Temporal and Exclusion Rules** | `PRIMARY KEY (..., valid_during WITHOUT OVERLAPS)` and `EXCLUDE USING gist` via `btree_gist`. | Direct `psql` overlap insert fails with `SQLSTATE 23P01` or `23503`. |
| **Role Separation and `FORCE RLS`** | `pgaaf_migration_owner` owns tables. `pgaaf_kernel_exec` owns `SECURITY DEFINER` routines and owns zero tables. | Zero `SECURITY DEFINER` routines owned by `rolsuper` or `rolbypassrls`. Every domain table sets `relforcerowsecurity = true`. |
| **Parse-Time SQL Binding** | `BEGIN ATOMIC` (`sql_atomic`) with pinned `SET search_path = pg_catalog, pg_temp`. | `pg_depend` blocks destructive column drops and `plpgsql_check v2.11+` verifies qualified types. |
| **Immutable Fact Ledgers** | `REVOKE UPDATE, DELETE, TRUNCATE` plus statement trigger `runtime.forbid_ledger_mutation()` (`P0007`). | `UPDATE` and `DELETE` fail for both runtime roles and superusers. |
| **Meta-Circular Catalog** | `runtime.v_contract_realization` joins `runtime.contract_metadata` to `pg_catalog`. | `discover_surface()` runs `SECURITY INVOKER` (`BEGIN ATOMIC`) and exposes only verified objects. |
| **Canonical Error Table** | 26-row `runtime.error_catalog` (`P0001`–`P0428`) with `chk_mrtr_result_type`. | Every adapter maps `SQLSTATE` deterministically without parsing prose. |

```mermaid
---
title: PostgreSQL 19 Role Isolation and FORCE RLS Boundary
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
erDiagram
    MIGRATION_OWNER ||--o{ DOMAIN_TABLE : owns
    MIGRATION_OWNER ||--o{ CONTRACT_METADATA : owns
    KERNEL_EXEC ||--o{ COMMIT_ROUTINE : owns_secdef
    GATEWAY_ROLE }o--o{ COMMIT_ROUTINE : executes
    DIRECT_OPERATOR }o--o{ COMMIT_ROUTINE : executes_via_oauth
    COMMIT_ROUTINE }o--|| DOMAIN_TABLE : "writes under FORCE RLS"
    CONTRACT_METADATA ||--|| PG_CATALOG_VIEW : verifies_realization
```

Diagram summary: `pgaaf_migration_owner` owns all tables while `pgaaf_kernel_exec` owns `SECURITY DEFINER` routines without table ownership, forcing `FORCE ROW LEVEL SECURITY` on every write.

## 4. Operational and Security Hazards Remaining on Server-Only PG 19

Excising PGlite does not make PG 19 safe by default. Eight verified server-side hazards require explicit Rust and SQL mitigations (`0307`, `0311`, `0316`, `0317`, `0321`, `ADR-058`):

1. **`WAIT FOR LSN` execution constraints:** PG 19 rejects `WAIT FOR LSN` inside functions, `DO` blocks, active snapshots, or bind parameters (`$1`). Omitting `TIMEOUT` waits forever. Validate the LSN with `^[0-9A-Fa-f]{1,8}/[0-9A-Fa-f]{1,8}$`, run top-level before snapshots, and always pass `TIMEOUT` plus `NO_THROW`.
2. **`synchronous_commit = off` LSN capture and page-boundary edge case:** Capture LSN in a separate post-`COMMIT` statement. Default to `synchronous_commit = on` for strict causal guarantees until PostgreSQL patches the PG 19.0 `pg_current_wal_insert_lsn()` page-boundary bug.
3. **Transaction pooling vs `LISTEN` and GUC leakage:** Pooled connections break `LISTEN` and leak session GUCs if `set_config(..., false)` runs. Run pooled writes inside `BEGIN; set_config(..., true); ...; COMMIT;` and keep `LISTEN` on a dedicated session-mode Rust dispatcher.
4. **Direct-connection `app.*` GUC spoofing:** Any direct SQL client can call `set_config('app.tenant_id', ...)`. Validate `session_user` (never `current_user`) in `is_trusted_pooled_session()`, delete the `postgres` carve-out, bind direct OAuth sessions strictly from `SYSTEM_USER`, and reject `sslmode=disable`.
5. **8 KB `NOTIFY` payload cap and queue exhaustion:** Payloads at or above 8,000 bytes fail. Filling the 8 GB shared queue breaks future `COMMIT` statements calling `NOTIFY`. Emit compact wakeup hints only and monitor `pg_notification_queue_usage()`.
6. **`plpgsql_check` blind spots:** `plpgsql_check` inspects PL/pgSQL only and skips unannotated dynamic `EXECUTE`. Ban dynamic `EXECUTE` in generated domain routines and validate generated DDL with `to_regtype()`.
7. **Logical replication RLS bypass:** Logical replication bypasses PostgreSQL RLS. If Plane 2 replication ever passes the Rejection Gate, increment `principal_policy_epoch` (`P0015`) on role downgrade and cap WAL with `max_slot_wal_keep_size` (`P0008`).
8. **DDL lock and 3VL traps:** `REPACK (CONCURRENTLY)` takes a brief `ACCESS EXCLUSIVE` lock at catch-up. `pg_hosts.conf` routes TLS certificates only, not `dbname`. Scrub `PGPASSWORD`, `PGAAF_OAUTH_BEARER`, and `OSC7577_TOKEN` from child processes.

```mermaid
---
title: Safe Post-Commit Causal Read Sequence on PostgreSQL 19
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
sequenceDiagram
    participant C as Rust Client
    participant GW as Rust Edge Gateway
    participant P as PG 19 Primary
    participant R as PG 19 Standby
    C->>GW: Command (OAuth 2.1 Bearer)
    GW->>P: BEGIN + set_config(..., true) + Commit Routine + COMMIT
    P-->>GW: Committed
    GW->>P: Separate statement: SELECT pg_current_wal_insert_lsn()
    P-->>GW: LSN (validated regex)
    GW-->>C: Receipt + X-Pg-Commit-Lsn
    C->>GW: Query (X-Pg-After-Lsn)
    GW->>R: Top-level WAIT FOR LSN WITH (TIMEOUT, NO_THROW)
    R-->>GW: Replayed or Timeout
    GW->>R: Read Query (or Primary fallback on timeout)
    R-->>GW: Snapshot Rows
    GW-->>C: Typed Response
```

Diagram summary: The Rust gateway captures the commit LSN in a separate post-commit statement and executes `WAIT FOR LSN` as a top-level pre-snapshot statement with `TIMEOUT`, `NO_THROW`, and primary fallback.
