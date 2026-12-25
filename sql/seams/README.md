# seams

## Overview

Opt-in PostgreSQL 19.0 optional adapter seam DDL scripts (`S-1014`, `S-1027`, `S-1029`, `ADR-072` to `ADR-080`). Wave 1 permissive scripts (`01`–`05`) install `pgcrypto`, `ltree`, `pgaudit`, `vector` (`pgvector`) in `public`, and `pg_partman` in `SCHEMA partman` inside `Dockerfile.pg19-seams`. Wave 2 isolated `GPL-2.0+` script `06_postgis_spatial_seam.sql` runs strictly inside `Dockerfile.pg19-postgis`. All seam schemas (`seam_contrib`, `seam_audit`, `seam_vector`, `seam_partman`, `seam_spatial`) stay outside Core (`sql/kernel/` and `Dockerfile.pg19`), so dropping them leaves all `A1`–`A8` Core invariants untouched (Gate 5).

## Interface

- `01_contrib_optin.sql` — Installs in-tree `pgcrypto` and `ltree` (`auto_explain` is preloaded via `init-primary-seams.sh` with `log_min_duration = '500ms'`, `log_analyze = off`, and `log_parameter_max_length = 0`). Creates `seam_contrib.taxonomy_node` (GiST `ltree` index, `FORCE RLS`) and `seam_contrib.sha256_chain_link(p_prev bytea, p_payload text)`.
- `02_pgaudit_seam.sql` — Installs `pgaudit`, creates `NOLOGIN` role `pgaaf_pgaudit_auditor` (`pgaudit.role`), creates `seam_audit.v_compliance_status` (readable solely by `pgaaf_direct_operator`), and creates `seam_audit.sensitive_registry` (`OBJECT`-audited table under `FORCE RLS`).
- `03_pgvector_rls_seam.sql` — Installs `vector` (`pgvector`), creates `seam_vector.document_embedding` (`public.vector(3)`, HNSW index, `FORCE RLS`), and defines `seam_vector.search_similar(p_query, p_limit DEFAULT 5, p_scan_mode DEFAULT 'relaxed_order')` (`SECURITY INVOKER`, owned by `pgaaf_migration_owner`, `hnsw.max_scan_tuples = 20000`, `hnsw.ef_search = 40`).
- `04_pg_partman_a3_seam.sql` — Installs `pg_partman` in `partman`, creates `seam_partman.audit_fact` (`p_default_table := false` for `ADR-062` concurrent detach) and explicit `seam_partman.audit_fact_template` (owned by `pgaaf_migration_owner`), sets `inherit_privileges = true` and `infinite_time_partitions = true` (for `A2`-safe rollover under `FORCE RLS`), grants `partman` sequence usage, and hardens `seam_partman.enforce_leaf_immutability_triggers()` to iterate all `partman.part_config` parents in `seam_partman`, enforce `FORCE RLS`, ownership, revokes, and repair missing or downgraded (`tgenabled <> 'A'`) `ENABLE ALWAYS` triggers.
- `05_b3zl_vector_seam.sql` — Extends `seam_vector` with `b3zl_bead_embedding` and `search_similar_beads(p_query, p_limit DEFAULT 5, p_scan_mode DEFAULT 'relaxed_order')` (`SECURITY INVOKER`, owned by `pgaaf_migration_owner`, pinned `search_path`, bounded `hnsw.max_scan_tuples = 20000`).
- `06_postgis_spatial_seam.sql` — Isolated `GPL-2.0+` `PostGIS 3.7.1` seam (`ADR-076`, `Dockerfile.pg19-postgis` only). Creates `seam_spatial.geo_asset` (composite `btree_gist` + GiST `(tenant_id, app_instance_id, geom)` index, `FORCE RLS`) and `SECURITY INVOKER` wrappers `find_within_degrees` and `find_in_bbox` with `22023` bounds validation.

## Invariants

- **Strict isolation from Core (Gate 5)**: `Dockerfile.pg19` and `sql/kernel/` contain zero optional seam references.
- **Composite FORCE RLS (A2)**: `seam_contrib.taxonomy_node`, `seam_audit.sensitive_registry`, `seam_vector.document_embedding`, `seam_vector.b3zl_bead_embedding`, and `seam_partman.audit_fact` enforce `(tenant_id, app_instance_id)` `FORCE RLS`.
- **No `pg_partman_bgw` window (ADR-073)**: Maintenance runs atomically via `dba-ops partition rollover --partman-adapter` so new leaves receive `A3` `ENABLE ALWAYS` triggers before accepting writes.
- **Zero PII parameter leaks (ADR-074)**: `pgaudit.log_parameter = off` and `auto_explain.log_parameter_max_length = 0` suppress `Query Parameters:` output in `csvlog` (note: custom plans still constant-fold literals into `auto_explain` `Filter:` nodes, so restrict `auto_explain` to staging unless generic plans run).
- **PostGIS `proleakproof = false` barrier (ADR-076)**: PostgreSQL 19 keeps `&&`, `st_dwithin`, and `st_intersects` non-`LEAKPROOF`. Under `FORCE RLS`, `geo_asset_tenant_geom_gist_idx` prunes `(tenant_id, app_instance_id)` in `Index Cond` and evaluates spatial predicates in `Filter` after the RLS barrier. Never mark PostGIS operators `LEAKPROOF`. Workloads needing `geom &&` in `Index Cond` require schema-per-tenant or database-per-tenant isolation.

## Verification

- Run: `./scripts/local-ci.sh --lane seams --fresh-docker`
- Run: `./scripts/local-ci.sh --lane postgis --fresh-docker`
