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
- Extensions: `btree_gist`, `plpgsql_check`, `pg_stat_statements`, `pg_trgm` (with `public.similarity_op(text, text)` marked `LEAKPROOF`), `pgstattuple`, `amcheck`.
- Roles: `pgaaf_migration_owner` (`NOLOGIN`), `pgaaf_kernel_exec` (`NOLOGIN`, owns 0 tables), `pgaaf_gateway_role` (`LOGIN`), `pgaaf_outbox_worker` (`LOGIN`), `pgaaf_direct_operator` (`LOGIN`) — all `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`, configured via session settings `pgaaf.gateway_password`, `pgaaf.worker_password`, and `pgaaf.operator_password`.
- Introspection grants: `pg_control_checkpoint()` granted to `pgaaf_gateway_role`, `pgaaf_migration_owner`, `pgaaf_direct_operator`, and `pgaaf_kernel_exec`.
- Introspection grants: `pg_current_wal_lsn()` granted to `pgaaf_gateway_role`, `pgaaf_migration_owner`, and `pgaaf_kernel_exec`, and `pg_last_wal_replay_lsn()` granted to `pgaaf_gateway_role` and `pgaaf_migration_owner`.
- Operator grants: `pg_read_all_stats` and `pg_stat_scan_tables` granted `WITH INHERIT TRUE` to `pgaaf_direct_operator`. `pg_stat_statements` and `amcheck` objects revoked from `PUBLIC` and granted to `pgaaf_direct_operator`.

### Runtime Schema (`02_runtime_schema.sql`)
- Custom types & domains: `runtime.contract_type_kind`, `runtime.surface_kind`, `runtime.subscription_tier`, `runtime.instance_status`, `runtime.surface_tier`, `runtime.primitive_kind`, `runtime.mcp_tier`, `runtime.outbox_status`, `runtime.outbox_ordering`, `runtime.migration_action`, `runtime.command_receipt_v1`, `runtime.strict_command_receipt_v1`, `runtime.sha256_bytes`, `runtime.bounded_tstzrange`, `runtime.no_null_jsonb_object`, `runtime.no_null_ident_array`, `runtime.surface_visibility_list`.
- Dual-path session context: `runtime.is_trusted_pooled_session()`, `runtime.current_tenant_id()`, `runtime.current_app_instance_id()`, `runtime.current_principal_id()`, `runtime.caller_roles()`, `runtime.principal_bindings` (`FORCE RLS`, `SYSTEM_USER` fallback, `trg_principal_bindings_policy_epoch` -> `runtime.notify_policy_epoch()`).
- Composite RLS helper: `runtime.ensure_tenant_instance_rls(p_table, p_policy_name)`.
- Subscription quotas, keys, and offboarding: `runtime.tenant_entitlements` (includes `max_storage_bytes`, `max_writes_per_minute`, `lifecycle_state`), `runtime.tenant_quota_usage`, `runtime.tenant_keys`, `runtime.tenant_offboarding_receipt` (append-only `ENABLE ALWAYS` triggers), and `runtime.app_instances`.
- Quota and key routines (`SECURITY DEFINER`, `pgaaf_kernel_exec`): `runtime.provision_app_instance(p_app_slug, p_instance_name)`, `runtime.enforce_tenant_quota(p_entity_delta, p_bytes_delta)`, `runtime.ensure_tenant_key(p_kid, p_kek_version, p_wrapped_dek, p_key_digest_sha256)`, `runtime.list_tenant_keys_for_rotation(...)`, and `runtime.rotate_tenant_key(...)`.
- Temporal quota trigger: `runtime.trg_enforce_temporal_insert_quota()` (owned by `pgaaf_kernel_exec`) invoked by `BEFORE INSERT` triggers on app temporal tables.
- Catalog & discovery: `runtime.schema_type_epoch`, `runtime.contract_type_facets`, `runtime.contract_metadata`, `runtime.contract_task_bindings` (validated by `trg_validate_contract_task_binding` -> `runtime.validate_contract_task_binding()`, raising `23514`), `runtime.v_contract_realization` (`security_invoker = true`), `runtime.error_catalog` (21 rows including `P0016`, blocking `P0008`/`P0014`), and `runtime.discover_surface(p_surface, p_client_major, p_mcp_tier)` (`schema_version = '3.3'`, raises `P0012` on unsupported major).
- Command idempotency: `runtime.command_idempotency` (`PARTITION BY RANGE (bucket_day)`, PK `(tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)`) and `runtime.ensure_idempotency_partition(p_day)`.
- Transactional outbox & SSE backfill: `runtime.outbox` (includes `commit_tli`, `commit_lsn`, `contract_id`, `channel`, indexes `idx_outbox_sse_backfill` and `idx_outbox_delivered_prune`, trigger `trg_outbox_commit_order` -> `runtime.trg_outbox_commit_order()`).
- Outbox routines: `runtime.outbox_claim`, `runtime.outbox_ack`, `runtime.outbox_nack` (`pgaaf_outbox_worker`), `runtime.read_sse_backfill` (`pgaaf_gateway_role`), `runtime.outbox_lag_snapshot`, `runtime.outbox_claimed_ages`, `runtime.outbox_operator_replay`, and `runtime.outbox_operator_skip`.
- Ledger & migrations: `runtime.forbid_ledger_mutation()` (`P0007`), `runtime.ensure_ledger_partition(...)`, and `runtime.schema_migrations` (non-unique `package_sha256`, `action runtime.migration_action`, index `idx_schema_migrations_schema_seq`).
- Subdirectory: [./migrations/README.md](./migrations/README.md) — standalone idempotent SQL upgrades for pre-M8.1, pre-M9.1, and pre-M10 databases.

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
- Tables: `b3zl.bead` (with `gist` index `bead_label_trgm_idx` using `public.gist_trgm_ops`), `b3zl.bead_ownership`, `b3zl.bead_fact` (partitioned append-only ledger, 2025–2027 leaves), `b3zl.lattice_link`, `b3zl.warp_window` (`WITHOUT OVERLAPS`), `b3zl.warp_link` (`WITHOUT OVERLAPS` + PG 19 `PERIOD` foreign keys referencing `b3zl.warp_window`).
- Queries & events (`BEGIN ATOMIC`, `SECURITY INVOKER`): `b3zl.get_bead(uuid)`, `b3zl.list_beads()`, `b3zl.list_links()`, `b3zl.list_reachable_beads(uuid)` (recursive DAG walk), `b3zl.list_warp_links()`, `b3zl.search_beads(b3zl.search_query, real)` (`VOLATILE`, `pg_trgm`), `b3zl.event_bead_created()`, `b3zl.event_bead_transitioned()`, `b3zl.event_beads_linked()`.
- Commands (`SECURITY DEFINER`, `pgaaf_kernel_exec`, `GRANT EXECUTE` to `pgaaf_gateway_role`): `b3zl.create_bead(...)`, `b3zl.transition_bead(...)`, `b3zl.clear_bead_owner(...)`, `b3zl.link_beads(...)` (self-edge & directed cycle detection under `pg_advisory_xact_lock`), `b3zl.schedule_warp(...)`, `b3zl.schedule_warp_link(...)`.

## Invariants

- **Strict execution order**: Scripts must be applied in numeric order `01` -> `02` -> `03` / `04` / `05`. `03`–`05` are generated by `crates/forma` and must never be hand-edited (`forma check --drift` enforces parity).
- **Zero-NULL schema & domain discipline**: Every table column across `runtime`, `desk`, `atelier`, `b3zl`, and `migration_staging` is `NOT NULL` (`attnotnull = true`). JSONB payloads use `runtime.no_null_jsonb_object` (max 64 KiB, max depth 8, no JSON `null` values). Temporal ranges use `runtime.bounded_tstzrange` (`[lower, upper)` finite and `<= 9999-12-31`).
- **Role separation & FORCE RLS**: All tables are owned by `pgaaf_migration_owner`. `pgaaf_kernel_exec` and `pgaaf_outbox_worker` own zero tables. All tenant/instance tables enforce `FORCE ROW LEVEL SECURITY` with `current_user = 'pgaaf_kernel_exec'` access restricted to `runtime.outbox` and `runtime.tenant_keys`.
- **Pinned `search_path` & trusted pooled gate**: Every SQL/PLpgSQL function pins `SET search_path = pg_catalog, pg_temp`. Every domain `SECURITY DEFINER` command rejects untrusted sessions (`NOT runtime.is_trusted_pooled_session()`) with `SQLSTATE 42501`.
- **Idempotency & optimistic concurrency**: Every command probes a 7-day rolling `runtime.command_idempotency` window and runs `ON CONFLICT DO SELECT FOR UPDATE` (`P0010` on hash mismatch) before acquiring `FOR UPDATE` aggregate locks (`P0002`, `P0009`).
- **Append-only ledgers**: `desk.work_item_fact`, `atelier.model_project_fact`, and `b3zl.bead_fact` revoke `UPDATE`/`DELETE`/`TRUNCATE` and attach `ENABLE ALWAYS` triggers (`runtime.forbid_ledger_mutation()`, `P0007`) on every leaf partition.
- **Operator maintenance & key rotation**: Explicit table-level `MAINTAIN` grants allow `pgaaf_direct_operator` compaction. `list_tenant_keys_for_rotation` and `rotate_tenant_key` reject any `session_user` other than `pgaaf_direct_operator` (`42501`).
- **Offboarding & quota guards**: `enforce_tenant_quota` and `ensure_tenant_key` acquire shared `pgaaf:tenant_lifecycle:` advisory locks and reject offboarded or shredded tenants (`P0016`). `trg_enforce_temporal_insert_quota` runs on `desk.resource_reservation`, `atelier.release_window`, `b3zl.warp_link`, and `b3zl.warp_window`.
- **Outbox commit ordering**: `runtime.trg_outbox_commit_order()` acquires an exclusive transaction advisory lock per `(tenant_id, app_instance_id)` before assigning `outbox_seq`.
- **DAG & temporal integrity**: `b3zl.link_beads` rejects `repeatable read` isolation (`0A000`), self-edges, and directed cycles across `depends_on`/`blocks`/`refines` (`P0001`). Temporal tables enforce `WITHOUT OVERLAPS` (`23P01`) and `PERIOD` containment.

## Side Effects

- Creates extensions (`btree_gist`, `plpgsql_check`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`), roles, schemas (`runtime`, `desk`, `atelier`, `b3zl`, `migration_staging`), types, domains, tables, partitions (rolling `-7..+7` UTC day `runtime.command_idempotency` partitions and 2025–2027 ledger partitions), views, functions, triggers, and grants.
- Seeds `runtime.schema_type_epoch`, `runtime.error_catalog` (21 rows), `runtime.contract_metadata`, `runtime.contract_task_bindings`, and `runtime.contract_type_facets`.
- Runtime command execution mutates domain tables, updates `runtime.tenant_quota_usage`, reads and clears session GUC `app.fact_payload_override`, appends immutable ledger facts, inserts rows into `runtime.command_idempotency` and `runtime.outbox` (with `commit_tli`, `commit_lsn`, `contract_id`, `channel`), acquires advisory transaction locks, and emits `pg_notify` events (`pgaaf_policy_epoch`, `pgaaf_outbox_ready`, `pgaaf_work_item_created`, `pgaaf_work_item_assigned`, `pgaaf_domain_event`).

## Verification

- Run: `./scripts/local-ci.sh --lane pg19`
