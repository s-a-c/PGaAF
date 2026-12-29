# How PGaAF v3 Structures Its PostgreSQL 19 Schemas and Entity Model {#pgaaf-db-schemas}

PGaAF v3 organizes **37 physical tables** and **285 non-null columns** across **7 PostgreSQL 19 schemas**, isolating tenants with composite `FORCE ROW LEVEL SECURITY` and least-privilege roles.

- `runtime` owns 14 substrate tables for session trust, hybrid quotas, AEAD tenant keys, append-only offboarding proofs, type epochs, contract discovery (`3.3`), 21 error mappings, idempotency, outbox/SSE backfill, and migrations.[](source:runtime-tables)
- Three Forma-generated app schemas (`desk` + `migration_staging`, `atelier`, `b3zl`) repeat one zero-NULL blueprint: dual-key projections, 1:1 optional satellites, partitioned fact ledgers, and `WITHOUT OVERLAPS` temporal keys.[](source:desk-ddl)
- `atelier` adds 4 SQL AST projection tables and `security_invoker` views, while `b3zl` adds cycle-checked DAG links, `pg_trgm` search, and PG 19 `PERIOD` foreign keys.[](source:atelier-ddl)
- Two opt-in seam schemas (`seam_vector`, `seam_partman`) plug in HNSW vector search and `pg_partman` monthly ledgers under the same `FORCE RLS` helper.[](source:seam-b3zl-vector)

@answer scope="PGaAF v3 · 7 PG 19 schemas · 37 tables · 285 columns · HEAD b5a5464"
@meta locale=en style=editorial
@source roles-ext title="Roles and core extensions" path=sql/kernel/01_roles_and_extensions.sql lines=4:61
@source rls-helper title="Composite FORCE RLS helper" path=sql/kernel/02_runtime_schema.sql lines=236:256
@source runtime-tables title="Tenant entitlements, quotas, and keys" path=sql/kernel/02_runtime_schema.sql lines=266:321
@source offboard-receipt title="Append-only tenant offboarding receipt" path=sql/kernel/02_runtime_schema.sql lines=347:356
@source type-epoch title="Schema type epoch and contract type facets" path=sql/kernel/02_runtime_schema.sql lines=411:442
@source error-catalog title="Pruned v3 SQLSTATE error catalog (21 rows)" path=sql/kernel/02_runtime_schema.sql lines=676:715
@source ledger-guard title="Append-only ledger mutation guard" path=sql/kernel/02_runtime_schema.sql lines=1068:1082
@source outbox-table title="Outbox table with SSE backfill columns" path=sql/kernel/02_runtime_schema.sql lines=971:990
@source outbox-claim title="Strict-FIFO outbox claim procedure" path=sql/kernel/02_runtime_schema.sql lines=1652:1716
@source sse-backfill title="SECURITY DEFINER SSE backfill reader" path=sql/kernel/02_runtime_schema.sql lines=1776:1830
@source desk-ddl title="LedgerDesk reference tables" path=sql/kernel/03_ledgerdesk_reference.sql lines=54:143
@source atelier-ddl title="Atelier app and AST projection tables" path=sql/kernel/04_atelier_app.sql lines=110:225
@source b3zl-ddl title="B3zl bead, lattice, and warp tables" path=sql/kernel/05_b3zl_app.sql lines=87:223
@source seam-vector title="pgvector FORCE RLS seam" path=sql/seams/03_pgvector_rls_seam.sql lines=11:55
@source seam-b3zl-vector title="B3zl pgvector semantic search seam" path=sql/seams/05_b3zl_vector_seam.sql lines=4:35
@source seam-partman title="pg_partman A3 ledger seam" path=sql/seams/04_pg_partman_a3_seam.sql lines=16:53

## How do the core runtime and Forma entities relate? {#erd-core-model}

Every tenant table carries `(tenant_id, app_instance_id)` in its primary key and RLS predicate, moving optional fields into 1:1 satellite tables so every column stays `NOT NULL`. The diagram pairs the `runtime` identity, quota, key, and execution tables with `desk`. See the companion 37-table standalone ERD for all 285 physical columns.

@diagram erd id=pgaaf-core-erd source=pgaaf-core.erd.json title="Core runtime and Forma domain entity pattern"

@steps id=erd-walkthrough
| step-entitlements | runtime.tenant_entitlements | Holds instance, entity, storage-byte, and write-rate quotas plus `lifecycle_state`. | pgaaf-core-erd | tenant_entitlements |
| step-quotas | runtime.tenant_quota_usage | Tracks live entity and byte counters checked transactionally by `enforce_tenant_quota` (`P0013`). | pgaaf-core-erd | tenant_quota_usage |
| step-keys | runtime.tenant_keys | Stores KEK-versioned wrapped DEKs for AEAD envelopes, rotated online without ledger rewrites. | pgaaf-core-erd | tenant_keys |
| step-offboard | runtime.tenant_offboarding_receipt | Appends immutable `ENABLE ALWAYS` shred proofs after crypto-shredding (`P0016`). | pgaaf-core-erd | tenant_offboarding_receipt |
| step-outbox | runtime.outbox | Combines strict-FIFO delivery with `(commit_tli, commit_lsn, contract_id, channel)` SSE backfill. | pgaaf-core-erd | outbox |
| step-work-item | desk.work_item | Uses `BIGINT` internal PKs and `UUIDv7` `public_id` keys; optional `assignee` lives in a 1:1 satellite. | pgaaf-core-erd | work_item |

## What lives in each of the 7 PostgreSQL 19 schemas? {#schema-footprint}

Across `sql/kernel/` and `sql/seams/`, PGaAF defines 37 physical tables totaling 285 non-null columns (`14 + 9 + 6 + 4 + 2 + 1 + 1 = 37` tables; `110 + 80 + 45 + 30 + 11 + 5 + 4 = 285` columns). Three standalone idempotent upgrade scripts live under `sql/kernel/migrations/` for pre-M8.1, pre-M9.1, and pre-M10 databases.

```mermaid title="Physical non-null columns per PostgreSQL 19 schema (counted from sql/kernel and sql/seams at HEAD b5a5464)"
xychart-beta horizontal
  x-axis ["runtime (14)", "atelier (9)", "b3zl (6)", "desk (4)", "seam_vector (2)", "seam_partman (1)", "migration_staging (1)"]
  y-axis "Columns" 0 --> 120
  bar "Non-null columns" [110, 80, 45, 30, 11, 5, 4]
```

| Schema | Physical Tables | Key PG 19 Mechanism |
| --- | --- | --- |
| `runtime` | `tenant_entitlements`, `tenant_quota_usage`, `tenant_keys`, `tenant_offboarding_receipt`, `app_instances`, `principal_bindings`, `schema_type_epoch`, `contract_type_facets`, `contract_metadata`, `contract_task_bindings`, `error_catalog`, `command_idempotency`, `outbox`, `schema_migrations` | Dual-path `FORCE RLS`, hybrid quotas (`P0013`), AEAD key rings (`P0016`), 21-row error catalog, 7-day idempotency, strict-FIFO outbox with SSE backfill {good:Kernel} |
| `desk` | `work_item`, `work_item_assignment`, `work_item_fact`, `resource_reservation` | Forma reference app, 1:1 satellite, yearly immutable ledger, `WITHOUT OVERLAPS` PK[](source:desk-ddl) |
| `migration_staging` | `work_item__priority` | Expand/contract sidecar table with `ON DELETE RESTRICT` FK to `desk.work_item` |
| `atelier` | `model_project`, `model_project_latest_revision`, `model_project_fact`, `model_revision`, `release_window`, `revision_{entity,column,operation,type}_proj` | Forma modeling studio with 4 read-only SQL AST projection tables and 4 `security_invoker` views[](source:atelier-ddl) |
| `b3zl` | `bead`, `bead_ownership`, `bead_fact`, `lattice_link`, `warp_window`, `warp_link` | Cycle-checked DAG links (`pg_advisory_xact_lock`), `pg_trgm` fuzzy search, and `PERIOD` foreign keys[](source:b3zl-ddl) |
| `seam_vector` | `document_embedding`, `b3zl_bead_embedding` | Opt-in `pgvector` HNSW indexes with `hnsw.iterative_scan = relaxed_order` under `FORCE RLS` {caution:Opt-in} |
| `seam_partman` | `audit_fact` | Opt-in `pg_partman` monthly ledger with `ENABLE ALWAYS` `P0007` leaf triggers {caution:Opt-in} |

## How do PostgreSQL 19 roles and FORCE RLS isolate access? {#role-isolation}

Every role is `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`. Pooled gateway sessions read identity from `app.*` GUCs. Direct sessions fall back to `SYSTEM_USER` in `runtime.principal_bindings`.

@architecture id=pg-role-boundaries title="PostgreSQL 19 role and RLS boundaries"
| owner | Migration Owner | security | source:roles-ext |
| kernel_exec | Kernel Exec | backend | source:rls-helper |
| gateway_role | Gateway Role | frontend | source:roles-ext |
| worker_role | Outbox Worker | messagebus | source:outbox-claim |
| operator_role | Direct Operator | external | source:roles-ext |
| pg_tables | Kernel & App Tables | database | source:rls-helper |
| owner > pg_tables | owns DDL & partitions | security |
| gateway_role > kernel_exec | SECURITY DEFINER | emphasis |
| kernel_exec > pg_tables | FORCE RLS writes | emphasis |
| worker_role > kernel_exec | claim / ack / nack | dashed |
| operator_role > pg_tables | inspect / REPACK / keys | |

| Role | Login & Ownership | Scoped Privilege |
| --- | --- | --- |
| `pgaaf_migration_owner` | `NOLOGIN`; owns all 37 tables | Applies Forma DDL/upgrades, `dba-ops partition rollover/detach`, and `outbox_operator_replay/skip` |
| `pgaaf_kernel_exec` | `NOLOGIN`; owns 0 tables {good:Zero tables} | Owns `SECURITY DEFINER` commit, quota, key-rotation, outbox, and `read_sse_backfill` procedures |
| `pgaaf_gateway_role` | `LOGIN`; pooled gateway | `SELECT` via `FORCE RLS`; `EXECUTE` on commands, `read_sse_backfill`, and WAL LSN functions |
| `pgaaf_outbox_worker` | `LOGIN`; worker process | Zero direct table grants; `EXECUTE` only on `outbox_claim`, `outbox_ack`, `outbox_nack` {good:Execute-only} |
| `pgaaf_direct_operator` | `LOGIN`; DBA / ops | Table-level `GRANT MAINTAIN` for `REPACK (CONCURRENTLY)`, `rotate_tenant_key`, and `dba-ops inspect` |

@code id=rls-code source=rls-helper language=sql

## How does every write command enforce idempotency, quotas, and immutability? {#write-pipeline}

Forma generates the same transactional commit sequence for `desk`, `atelier`, and `b3zl` commands. Every procedure pins `search_path = pg_catalog, pg_temp` inside `pgaaf_kernel_exec`.

@workflow id=commit-pipeline title="Transactional G-D-C database commit path"
| trust | Verify pooled session | security |
| idem | Probe 7-day idempotency | backend |
| guard | Enforce quota & ledger_seq | backend |
| mutate | Update row & append fact | database |
| enqueue | Enqueue outbox & backfill | messagebus |
| trust > idem | app.* GUCs | emphasis |
| idem > guard | P0010 on mismatch | emphasis |
| guard > mutate | P0009 / P0013 / P0016 | emphasis |
| mutate > enqueue | P0007 immutable fact | emphasis |

@callout level=note title="21-row error catalog, SSE backfill, and type-epoch sync"
| `runtime.error_catalog` maps 21 SQLSTATE codes (including `P0016` `TENANT_OFFBOARDED`, HTTP `410`) and structurally blocks pruned v2 codes `P0008` and `P0014`.[](source:error-catalog)
| `runtime.read_sse_backfill` reads `runtime.outbox` under `SECURITY DEFINER` with zero new tables, enforcing tenant isolation and returning 1 to 256 ordered events.[](source:sse-backfill)
| `runtime.schema_type_epoch` and `runtime.contract_type_facets` synchronize custom enum and domain metadata across `EpochAwareManager` pools.[](source:type-epoch)

@code id=ledger-code source=ledger-guard language=sql

## Which extensions are core vs opt-in seams? {#seams-extensions}

Core partition rollover runs through `dba-ops partition` under `pgaaf_migration_owner` with zero Core dependency on `pg_partman`. Optional seam schemas satisfy Gate 5: dropping them leaves core axioms A1 through A6 intact.[](source:seam-partman)

| Tier | Extensions & Files | Governance Rule |
| --- | --- | --- |
| Core kernel | `btree_gist`, `plpgsql_check`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck` (`01_roles_and_extensions.sql`) | Required by baseline; `pg_stat_statements` and `amcheck` revoked from `PUBLIC` {good:Baseline} |
| Opt-in contrib & audit | `pgcrypto`, `ltree` (`01_contrib_optin.sql`); `pgaudit` (`02_pgaudit_seam.sql`) | Installed only when needed; `pgaudit` requires `shared_preload_libraries` |
| Isolated schema seams | `vector` in `seam_vector` (`03_pgvector_rls_seam.sql`, `05_b3zl_vector_seam.sql`); `pg_partman` in `partman` + `seam_partman` (`04_pg_partman_a3_seam.sql`) | Enforces `runtime.ensure_tenant_instance_rls` and drops cleanly without touching core tables {caution:Gate 5} |

## How to verify the database schemas locally {#verify-db-schemas}

- [ ] Run the two-node PG 19 conformance lane (Tier 1, Tier 2, Waves 1–8, M8.1, M9.1, and M10).
- [ ] Run the opt-in Gate 5 seams lane to verify `pgvector` HNSW and `pg_partman` leaf triggers.
- [ ] Run the 3-node chaos lane and the standalone PITR drill lane.

```bash title="Verify PGaAF PostgreSQL 19 kernel, seams, chaos, and PITR lanes"
./scripts/local-ci.sh --lane pg19
./scripts/local-ci.sh --lane seams
./scripts/local-ci.sh --lane chaos
./scripts/local-ci.sh --lane pitr
```
