# kernel

## Overview

Ordered PostgreSQL 19.0 DDL scripts defining the PGaAF Core database kernel and its three `Forma`-generated consumer application schemas:
1. `01_roles_and_extensions.sql` — Five Core `contrib` extensions plus third-party `plpgsql_check` and least-privilege database roles.
2. `02_runtime_schema.sql` — `runtime` schema providing dual-path session trust, composite `(tenant_id, app_instance_id)` FORCE RLS, subscription quotas, typed contract metadata & surface discovery (`schema_version = '3.3'`), 7-day range-partitioned command idempotency, strict-FIFO transactional outbox, append-only ledger guards, and schema migrations tracking.
3. `03_ledgerdesk_reference.sql` — `Forma`-generated `desk` and `migration_staging` LedgerDesk reference domain (`work_item`, `work_item_assignment`, `work_item__priority`, `resource_reservation`, `work_item_fact`).
4. `04_atelier_app.sql` — `Forma`-generated `atelier` modeling studio domain (`model_project`, `model_project_latest_revision`, `model_project_fact`, `model_revision`, `release_window`, read-only AST projection tables and `security_invoker` views).
5. `05_b3zl_app.sql` — `Forma`-generated `b3zl` bead/lattice/warp graph domain (`bead`, `bead_ownership`, `bead_fact`, `lattice_link` with cycle detection, `warp_window` and `warp_link` with PG 19 `PERIOD` foreign keys, and `pg_trgm` fuzzy search).

## Interface

### Roles & Extensions (`01_roles_and_extensions.sql`)
- Extensions: `btree_gist`, `plpgsql_check`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`.
- Roles: `pgaaf_migration_owner` (`NOLOGIN`), `pgaaf_kernel_exec` (`NOLOGIN`, owns 0 tables), `pgaaf_gateway_role` (`LOGIN`), `pgaaf_outbox_worker` (`LOGIN`), `pgaaf_direct_operator` (`LOGIN`) — all `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`, configured via session settings `pgaaf.gateway_password`, `pgaaf.worker_password`, and `pgaaf.operator_password`.
- Introspection grants: `pg_control_checkpoint()`, `pg_current_wal_lsn()`, `pg_last_wal_replay_lsn()` granted to `pgaaf_gateway_role` and `pgaaf_migration_owner`; predefined roles `pg_read_all_stats` and `pg_stat_scan_tables` granted `WITH INHERIT TRUE` to `pgaaf_direct_operator`; `pg_stat_statements`, `pg_stat_statements_info`, their functions, and all `amcheck` functions revoked from `PUBLIC` and granted exclusively to `pgaaf_direct_operator`.

### Runtime Schema (`02_runtime_schema.sql`)
- Custom types & domains: `runtime.contract_type_kind`, `runtime.surface_kind`, `runtime.subscription_tier`, `runtime.instance_status`, `runtime.surface_tier`, `runtime.primitive_kind`, `runtime.mcp_tier`, `runtime.outbox_status`, `runtime.outbox_ordering`, `runtime.migration_action`, `runtime.command_receipt_v1`, `runtime.strict_command_receipt_v1`, `runtime.sha256_bytes`, `runtime.bounded_tstzrange`, `runtime.no_null_jsonb_object`, `runtime.no_null_ident_array`, `runtime.surface_visibility_list`.
- Dual-path session context: `runtime.is_trusted_pooled_session()`, `runtime.current_tenant_id()`, `runtime.current_app_instance_id()`, `runtime.current_principal_id()`, `runtime.caller_roles()`, `runtime.principal_bindings` (`FORCE RLS`, `SYSTEM_USER` fallback, `trg_principal_bindings_policy_epoch` -> `runtime.notify_policy_epoch()`).
- Composite RLS helper: `runtime.ensure_tenant_instance_rls(p_table, p_policy_name)`.
- Subscription quotas: `runtime.tenant_entitlements`, `runtime.app_instances`, `runtime.provision_app_instance(p_app_slug, p_instance_name)` (`SECURITY DEFINER`, `FOR UPDATE`, raises `42501` if tenant context is `NULL`, `P0006` if tenant entitlement is missing, and `P0013` on quota breach).
- Catalog & discovery: `runtime.schema_type_epoch`, `runtime.contract_type_facets`, `runtime.contract_metadata`, `runtime.contract_task_bindings` (validated by `trg_validate_contract_task_binding` -> `runtime.validate_contract_task_binding()`, raising `23514` on check violation), `runtime.v_contract_realization` (`security_invoker = true`), `runtime.error_catalog` (20 rows, structurally blocking `P0008`/`P0014`), and `runtime.discover_surface(p_surface, p_client_major, p_mcp_tier)` (`schema_version = '3.3'`, raises `P0012` on unsupported major).
- Command idempotency: `runtime.command_idempotency` (`PARTITION BY RANGE (bucket_day)`, PK `(tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)`) and `runtime.ensure_idempotency_partition(p_day)`.
- Transactional outbox: `runtime.outbox` (`outbox_seq` identity PK, `strict_fifo`/`relaxed` ordering, `FORCE RLS`), `SECURITY DEFINER` worker routines `runtime.outbox_claim(p_batch_size, p_lease_ms)`, `runtime.outbox_ack(p_outbox_seq, p_lease_token)`, `runtime.outbox_nack(p_outbox_seq, p_lease_token, p_error)` (granted to `pgaaf_outbox_worker`), plus `runtime.outbox_operator_replay(p_outbox_seq)` and `runtime.outbox_operator_skip(p_outbox_seq)` (owned by `pgaaf_migration_owner`).
- Ledger & migrations: `runtime.forbid_ledger_mutation()` (`P0007`), `runtime.ensure_ledger_partition(p_parent, p_leaf_schema, p_leaf_table, p_from, p_to)`, and `runtime.schema_migrations` (non-unique `package_sha256 runtime.sha256_bytes`, `action runtime.migration_action NOT NULL DEFAULT 'apply'`, index `idx_schema_migrations_schema_seq` on `(schema_name, migration_seq DESC)`, with an idempotent upgrade block migrating legacy `char(64)` and dropping pre-M8.1 `UNIQUE(package_sha256)` constraints).

### LedgerDesk Reference Schema (`03_ledgerdesk_reference.sql`)
- Generated by `crates/forma` (`desk` and `migration_staging` schemas).
- Types & domains: `desk.work_item_status`, `desk.assignee_name`, `desk.work_priority`, `desk.work_title`.
- Tables: `desk.work_item`, `desk.work_item_assignment` (`ON DELETE RESTRICT`), `migration_staging.work_item__priority` (`ON DELETE RESTRICT`), `desk.resource_reservation` (`WITHOUT OVERLAPS` temporal PK), `desk.work_item_fact` (partitioned append-only ledger, 2025–2027 leaves).
- Queries & events (`BEGIN ATOMIC`, `SECURITY INVOKER`): `desk.get_work_item(uuid)`, `desk.list_work_items()`, `desk.event_work_item_assigned()`, `desk.event_work_item_created()`.
- Commands (`SECURITY DEFINER`, `pgaaf_kernel_exec`, `GRANT EXECUTE` to `pgaaf_gateway_role`): `desk.create_work_item(...)`, `desk.assign_work_item(...)`, `desk.unassign_work_item(...)`, `desk.reserve_slot(...)`.

### Atelier Modeling Studio Schema (`04_atelier_app.sql`)
- Generated by `crates/forma` (`atelier` schema).
- Types & domains: `atelier.ast_operation_kind`, `atelier.ast_type_kind`, `atelier.project_status`, `atelier.release_channel`, `atelier.project_slug`, `atelier.project_title`, `atelier.schema_ident`, `atelier.type_ref_query`, `atelier.version_label`.
- Tables & views: `atelier.model_project`, `atelier.model_project_latest_revision`, `atelier.model_project_fact` (partitioned append-only ledger, 2025–2027 leaves), `atelier.model_revision`, `atelier.release_window` (`WITHOUT OVERLAPS` temporal PK), read-only AST projection tables (`atelier.revision_column_proj`, `atelier.revision_entity_proj`, `atelier.revision_operation_proj`, `atelier.revision_type_proj`), and `security_invoker = true` views (`atelier.v_project_ast_columns`, `atelier.v_project_ast_entities`, `atelier.v_project_ast_operations`, `atelier.v_project_ast_types`).
- Queries & events (`BEGIN ATOMIC`, `SECURITY INVOKER`): `atelier.find_type_references(atelier.type_ref_query)`, `atelier.get_project(uuid)`, `atelier.list_ast_columns(uuid)`, `atelier.list_ast_entities()`, `atelier.list_ast_operations()`, `atelier.list_ast_types()`, `atelier.list_projects()`, `atelier.list_releases()`, `atelier.list_revisions(uuid)`, `atelier.event_project_created()`, `atelier.event_release_published()`, `atelier.event_revision_registered()`.
- Commands & projection writer (`SECURITY DEFINER`, `pgaaf_kernel_exec`, `GRANT EXECUTE` to `pgaaf_gateway_role`): `atelier.create_project(...)`, `atelier.update_project_status(...)`, `atelier.register_revision(...)`, `atelier.publish_release(...)`, `atelier.project_revision_ast(...)`.

### B3ZL Bead/Lattice/Warp Schema (`05_b3zl_app.sql`)
- Generated by `crates/forma` (`b3zl` schema).
- Types & domains: `b3zl.bead_state`, `b3zl.relation_kind`, `b3zl.warp_strand`, `b3zl.bead_label`, `b3zl.owner_name`, `b3zl.search_query`.
- Tables: `b3zl.bead` (with `gin_trgm_ops` index `bead_label_trgm_idx`), `b3zl.bead_ownership`, `b3zl.bead_fact` (partitioned append-only ledger, 2025–2027 leaves), `b3zl.lattice_link`, `b3zl.warp_window` (`WITHOUT OVERLAPS`), `b3zl.warp_link` (`WITHOUT OVERLAPS` + PG 19 `PERIOD` foreign keys referencing `b3zl.warp_window`).
- Queries & events (`BEGIN ATOMIC`, `SECURITY INVOKER`): `b3zl.get_bead(uuid)`, `b3zl.list_beads()`, `b3zl.list_links()`, `b3zl.list_reachable_beads(uuid)` (recursive DAG walk), `b3zl.list_warp_links()`, `b3zl.search_beads(b3zl.search_query, real)` (`pg_trgm`), `b3zl.event_bead_created()`, `b3zl.event_bead_transitioned()`, `b3zl.event_beads_linked()`.
- Commands (`SECURITY DEFINER`, `pgaaf_kernel_exec`, `GRANT EXECUTE` to `pgaaf_gateway_role`): `b3zl.create_bead(...)`, `b3zl.transition_bead(...)`, `b3zl.clear_bead_owner(...)`, `b3zl.link_beads(...)` (self-edge & directed cycle detection under `pg_advisory_xact_lock`), `b3zl.schedule_warp(...)`, `b3zl.schedule_warp_link(...)`.

## Invariants

- **Strict execution order**: Scripts must be applied in numeric order `01` -> `02` -> `03` / `04` / `05`; `03`–`05` are generated by `crates/forma` and must never be hand-edited (`forma check --drift` enforces parity).
- **Zero-NULL schema & domain discipline**: Every table column across `runtime`, `desk`, `atelier`, `b3zl`, and `migration_staging` is `NOT NULL` (`attnotnull = true`); JSONB payloads use `runtime.no_null_jsonb_object` (max 64 KiB, max depth 8, no JSON `null` values); temporal ranges use `runtime.bounded_tstzrange` (`[lower, upper)` finite and `<= 9999-12-31`).
- **Role separation & FORCE RLS**: All tables are owned by `pgaaf_migration_owner`; `pgaaf_kernel_exec` and `pgaaf_outbox_worker` own zero tables; all tenant/instance tables enforce `ENABLE` + `FORCE ROW LEVEL SECURITY` scoped to `(tenant_id, app_instance_id)` with zero `pgaaf_kernel_exec` bypass (except `runtime.outbox`, where `pgaaf_kernel_exec` is explicitly scoped for cross-tenant worker claim/ack/nack).
- **Pinned `search_path` & trusted pooled gate**: Every SQL/PLpgSQL function pins `SET search_path = pg_catalog, pg_temp`; every domain `SECURITY DEFINER` command rejects untrusted sessions (`NOT runtime.is_trusted_pooled_session()`) with `SQLSTATE 42501`.
- **Idempotency & optimistic concurrency**: Every command performs a 7-day rolling `runtime.command_idempotency` probe followed by an atomic same-day `ON CONFLICT DO SELECT FOR UPDATE` gate (`P0010` on `request_sha256` mismatch) before acquiring `FOR UPDATE` aggregate locks (`P0002` if missing, `P0009` on `ledger_seq` mismatch).
- **Append-only ledgers**: `desk.work_item_fact`, `atelier.model_project_fact`, and `b3zl.bead_fact` revoke `UPDATE`/`DELETE`/`TRUNCATE` and attach `ENABLE ALWAYS` triggers (`runtime.forbid_ledger_mutation()`, `P0007`) on every leaf partition.
- **DAG & temporal integrity**: `b3zl.link_beads` rejects self-edges and directed cycles across `depends_on`/`blocks`/`refines` (`P0001`); `desk.resource_reservation`, `atelier.release_window`, `b3zl.warp_window`, and `b3zl.warp_link` enforce `WITHOUT OVERLAPS` (`23P01`), and `b3zl.warp_link` enforces `PERIOD` containment in `b3zl.warp_window`.

## Side Effects

- Creates extensions (`btree_gist`, `plpgsql_check`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`), roles, schemas (`runtime`, `desk`, `atelier`, `b3zl`, `migration_staging`), types, domains, tables, partitions (rolling `-7..+7` UTC day `runtime.command_idempotency` partitions and 2025–2027 ledger partitions), views, functions, triggers, and grants.
- Seeds `runtime.schema_type_epoch`, `runtime.error_catalog` (20 rows), `runtime.contract_metadata`, `runtime.contract_task_bindings`, and `runtime.contract_type_facets`.
- Runtime command execution mutates domain tables, appends immutable ledger facts, inserts rows into `runtime.command_idempotency` and `runtime.outbox`, acquires advisory transaction locks (`b3zl.link_beads`), and emits `pg_notify` events (`pgaaf_policy_epoch`, `pgaaf_outbox_ready`, `pgaaf_work_item_created`, `pgaaf_work_item_assigned`, `pgaaf_domain_event`).

## Verification

- Run: `./scripts/local-ci.sh --lane pg19`
