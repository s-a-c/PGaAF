# seams

## Overview

Opt-in PostgreSQL 19.0 optional adapter seam DDL scripts (S-1014 / S-1027) that install optional contrib and third-party extensions (`pgcrypto`, `ltree`, `pgaudit`, and `vector` (`pgvector`) in `public`; `pg_partman` in `SCHEMA partman`) and isolate all seam tables, indexes, and functions in `seam_vector` and `seam_partman` without modifying the Core kernel (`sql/kernel`). Dropping the seam schemas and extensions leaves all A1–A6 Core invariants untouched (Gate 5).

## Interface

- `[01_contrib_optin.sql]` Installs opt-in in-tree PostgreSQL contrib extensions `pgcrypto` and `ltree` (`auto_explain` is loaded via session `LOAD` or `shared_preload_libraries`).
- `[02_pgaudit_seam.sql]` Installs the `pgaudit` compliance logging extension (requires `pgaudit` in `shared_preload_libraries`).
- `[03_pgvector_rls_seam.sql]` Installs `vector` (`pgvector`) and creates isolated schema `seam_vector` (owned by `pgaaf_migration_owner`):
  - `seam_vector.document_embedding` (`public.vector(3)`, HNSW index `document_embedding_hnsw_idx` using `public.vector_l2_ops`, `FORCE RLS` via `runtime.ensure_tenant_instance_rls`).
  - `seam_vector.search_similar(p_query public.vector(3), p_limit integer DEFAULT 5)` — `SECURITY INVOKER` wrapper enabling `hnsw.iterative_scan = 'relaxed_order'` (transaction-local) and clamping `p_limit` to `1..100` (granted to `pgaaf_gateway_role`).
- `[04_pg_partman_a3_seam.sql]` Installs `pg_partman` in schema `partman` and creates isolated schema `seam_partman` (owned by `pgaaf_migration_owner`):
  - `seam_partman.audit_fact` (`PARTITION BY RANGE (recorded_at)`, `FORCE RLS`, monthly partitions registered via `partman.create_parent(..., p_interval := '1 month', p_premake := 2)`).
  - `seam_partman.forbid_fact_mutation()` — trigger function raising `SQLSTATE P0007` on `UPDATE`, `DELETE`, or `TRUNCATE`.
  - `seam_partman.enforce_leaf_immutability_triggers()` — attaches `ENABLE ALWAYS` triggers (`trg_audit_fact_no_update_delete`, `trg_audit_fact_no_truncate`) and revokes `UPDATE`/`DELETE`/`TRUNCATE` on every leaf partition of `seam_partman.audit_fact`.
- `[05_b3zl_vector_seam.sql]` Extends `seam_vector` with B3ZL semantic search (requires `03_pgvector_rls_seam.sql` and `b3zl.bead` from `sql/kernel/05_b3zl_app.sql`):
  - `seam_vector.b3zl_bead_embedding` (`public.vector(3)`, HNSW index `b3zl_bead_embedding_hnsw_idx`, `ON DELETE RESTRICT` FK to `b3zl.bead (tenant_id, app_instance_id, public_id)`, `FORCE RLS`).
  - `seam_vector.search_similar_beads(p_query public.vector(3), p_limit integer DEFAULT 5)` — `SECURITY INVOKER` wrapper joining `seam_vector.b3zl_bead_embedding` with `b3zl.bead` under `hnsw.iterative_scan = 'relaxed_order'` and clamping `p_limit` to `1..100` (granted to `pgaaf_gateway_role` and `pgaaf_direct_operator`).

## Invariants

- **Strict isolation from Core (Gate 5)**: All seam tables, indexes, and functions live exclusively in `seam_vector`, `partman`, and `seam_partman`; Core schemas (`runtime`, `desk`, `atelier`, `b3zl`) are never altered by seam scripts.
- **Composite FORCE RLS preservation (A2)**: `seam_vector.document_embedding`, `seam_vector.b3zl_bead_embedding`, and `seam_partman.audit_fact` all enforce `(tenant_id, app_instance_id)` `FORCE RLS` via `runtime.ensure_tenant_instance_rls(...)`.
- **RLS-safe vector recall**: Both `seam_vector.search_similar` and `seam_vector.search_similar_beads` are `SECURITY INVOKER` with pinned `SET search_path = pg_catalog, pg_temp` and enable transaction-local `hnsw.iterative_scan = 'relaxed_order'` so RLS filters never starve top-k HNSW recall.
- **Append-only ledger immutability (A3)**: `seam_partman.audit_fact` and all `pg_partman`-managed leaf partitions revoke `UPDATE`/`DELETE`/`TRUNCATE` from `PUBLIC`, `pgaaf_gateway_role`, and `pgaaf_outbox_worker`, and enforce `ENABLE ALWAYS` triggers raising `P0007`.
- **Non-superuser ownership**: `seam_vector` and `seam_partman` schemas, all seam tables, and `seam_partman.{forbid_fact_mutation,enforce_leaf_immutability_triggers}` are owned by `pgaaf_migration_owner`; schema `partman` (with table/function/procedure privileges granted to `pgaaf_migration_owner`) and `seam_vector.{search_similar,search_similar_beads}` retain executing session-role ownership.
- **Prerequisite order**: Requires the Core kernel (`sql/kernel`) and the seams PG 19 container (`infra/pg19-harness/docker-compose.seams.yml`); `05_b3zl_vector_seam.sql` requires `03_pgvector_rls_seam.sql`.

## Side Effects

- Installs extensions `pgcrypto`, `ltree`, `pgaudit`, `vector`, and `pg_partman` into the target database.
- Creates schemas `seam_vector`, `partman`, and `seam_partman`, along with tables, HNSW indexes, sequences, triggers, and `pg_partman` monthly child partitions + template table for `seam_partman.audit_fact`.
- At query time, `search_similar` and `search_similar_beads` mutate the transaction-local GUC `hnsw.iterative_scan` to `'relaxed_order'`.

## Verification

- Run: `./scripts/local-ci.sh --lane seams`
