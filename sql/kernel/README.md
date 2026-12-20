# kernel (`sql/kernel`)

## Overview

Ordered PostgreSQL 19.0 DDL scripts defining the PGaAF database kernel: least-privilege roles and extensions (`01_roles_and_extensions.sql`), the `runtime` multi-tenant/multi-instance session, quota, contract, idempotency, outbox, and ledger substrate (`02_runtime_schema.sql`), and the `Forma`-generated `desk` / `migration_staging` LedgerDesk reference domain (`03_ledgerdesk_reference.sql`).

## Interface

### Roles & Extensions (`01_roles_and_extensions.sql`)
- Extensions: `btree_gist`, `plpgsql_check`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck` (Core `contrib` tier per `0324`).
- Roles: `pgaaf_migration_owner` (`NOLOGIN`), `pgaaf_kernel_exec` (`NOLOGIN`, owns 0 tables), `pgaaf_gateway_role`, `pgaaf_outbox_worker`, `pgaaf_direct_operator` — all `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`.

### Runtime Schema (`02_runtime_schema.sql`)
- Dual-path session context: `runtime.is_trusted_pooled_session()`, `runtime.current_tenant_id()`, `runtime.current_app_instance_id()`, `runtime.current_principal_id()`, `runtime.caller_roles()`, `runtime.principal_bindings` (`FORCE RLS`, `SYSTEM_USER` fallback, `trg_principal_bindings_policy_epoch` firing `pg_notify('pgaaf_policy_epoch', ...)`).
- Composite RLS helper: `runtime.ensure_tenant_instance_rls(p_table, p_policy_name)` enforcing `(tenant_id, app_instance_id)` with zero `pgaaf_kernel_exec` bypass.
- Subscription quotas: `runtime.tenant_entitlements`, `runtime.app_instances`, `runtime.provision_app_instance(p_app_slug, p_instance_name)` (`FOR UPDATE`, raises `P0013` on quota breach).
- Catalog & discovery: `runtime.contract_metadata` (typed 4-primitive columns, zero `schema_json`), `runtime.contract_task_bindings` (100% `NOT NULL` 1:1 Task derivation), `runtime.contract_type_facets`, `runtime.schema_type_epoch`, `runtime.v_contract_realization` (`security_invoker = true`), `runtime.discover_surface(p_surface, p_client_major, p_mcp_tier)` (`schema_version = '3.3'`, raises `P0012` on unsupported major), `runtime.error_catalog` (20 rows, blocks `P0008`/`P0014`).
- Command idempotency: `runtime.command_idempotency` (`PARTITION BY RANGE (bucket_day)`, PK `(tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)`) + `runtime.ensure_idempotency_partition(p_day)`.
- Transactional outbox: `runtime.outbox` (`outbox_seq` identity PK, `strict_fifo`/`relaxed` ordering, `FORCE RLS`, `EXECUTE`-only `outbox_claim`/`outbox_ack`/`outbox_nack` for `pgaaf_outbox_worker`, plus `outbox_operator_replay`/`outbox_operator_skip` for `pgaaf_migration_owner`).
- Ledger & migrations: `runtime.forbid_ledger_mutation()` (`P0007`), `runtime.ensure_ledger_partition(...)`, `runtime.schema_migrations` (`package_sha256 char(64) UNIQUE`).

### LedgerDesk Reference Schema (`03_ledgerdesk_reference.sql`)
- Generated from `forma/ledgerdesk/forma.toml` + `forma/ledgerdesk/models/work_item.toml` via `forma build`.
- Dual-key entities (`id BIGINT GENERATED ALWAYS AS IDENTITY` + `public_id UUID DEFAULT pg_catalog.uuidv7()`): `desk.work_item`, `migration_staging.work_item__priority` (`ON DELETE RESTRICT`), `desk.resource_reservation` (`WITHOUT OVERLAPS`), `desk.work_item_fact` (partitioned append-only ledger with per-leaf `ENABLE ALWAYS` triggers).
- Routines: `desk.list_work_items()` and `desk.get_work_item(uuid)` (`BEGIN ATOMIC`, `is_resource = true`), `desk.create_work_item(...)` (7-day probe + `ON CONFLICT DO SELECT FOR UPDATE` + `P0010`), `desk.assign_work_item(...)` (`FOR UPDATE` `ledger_seq` check + `P0009` + `pg_notify('pgaaf_work_item_assigned', ...)`), `desk.reserve_slot(...)` (`extended` tier, `WITHOUT OVERLAPS` `23P01`), and event markers registered in `runtime.contract_metadata` + `runtime.contract_task_bindings` with `desk_viewer`/`desk_operator` roles.

## Verification
- Run: `cargo test --package pgaaf-conformance --test tier1_axioms -- --nocapture`
- Run: `cargo test --package pgaaf-conformance --test tier2_distributed -- --test-threads=1 --nocapture`
- Run: `cargo test --package pgaaf-conformance --test wave1_surfaces -- --test-threads=1 --nocapture`
