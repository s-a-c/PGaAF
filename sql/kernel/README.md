# kernel

## Overview

Ordered PostgreSQL 19 DDL scripts defining the PGaAF database kernel: least-privilege roles and extensions (`01_roles_and_extensions.sql`), the `runtime` multi-tenant session/contract/idempotency/outbox/ledger substrate (`02_runtime_schema.sql`), and the `desk` / `migration_staging` LedgerDesk reference domain (`03_ledgerdesk_reference.sql`).

## Interface

### Roles & Extensions (`01_roles_and_extensions.sql`)
- `[01_roles_and_extensions.sql:btree_gist]` Extension `btree_gist` (`CREATE EXTENSION IF NOT EXISTS`).
- `[01_roles_and_extensions.sql:plpgsql_check]` Extension `plpgsql_check` (`CREATE EXTENSION IF NOT EXISTS`).
- `[01_roles_and_extensions.sql:pgaaf_migration_owner]` Role `pgaaf_migration_owner` (`NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`).
- `[01_roles_and_extensions.sql:pgaaf_kernel_exec]` Role `pgaaf_kernel_exec` (`NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`).
- `[01_roles_and_extensions.sql:pgaaf_gateway_role]` Role `pgaaf_gateway_role` (`LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`).
- `[01_roles_and_extensions.sql:pgaaf_outbox_worker]` Role `pgaaf_outbox_worker` (`LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`).
- `[01_roles_and_extensions.sql:pgaaf_direct_operator]` Role `pgaaf_direct_operator` (`LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`).

### Runtime Schema (`02_runtime_schema.sql`)
- `[02_runtime_schema.sql:runtime]` Schema `runtime` (`AUTHORIZATION pgaaf_migration_owner`; `USAGE` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_outbox_worker`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.is_trusted_pooled_session]` Function `runtime.is_trusted_pooled_session() RETURNS boolean` (`SQL`, `STABLE`, `BEGIN ATOMIC`; `EXECUTE` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_outbox_worker`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.current_tenant_id]` Function `runtime.current_tenant_id() RETURNS uuid` (`SQL`, `STABLE`, `BEGIN ATOMIC`; `EXECUTE` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_outbox_worker`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.ensure_tenant_rls]` Function `runtime.ensure_tenant_rls(p_table regclass, p_policy_name text) RETURNS void` (`plpgsql`, `SET search_path = pg_catalog, pg_temp`) enabling `ENABLE` + `FORCE ROW LEVEL SECURITY` and standard tenant-isolation policies.
- `[02_runtime_schema.sql:runtime.principal_bindings]` Table `runtime.principal_bindings` (`PK (tenant_id, principal_id, role_name)`; `SELECT` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.notify_policy_epoch_change]` Trigger function `runtime.notify_policy_epoch_change() RETURNS trigger` (`plpgsql`).
- `[02_runtime_schema.sql:trg_principal_bindings_policy_epoch]` Trigger `trg_principal_bindings_policy_epoch` (`AFTER INSERT OR UPDATE OR DELETE ON runtime.principal_bindings FOR EACH STATEMENT`).
- `[02_runtime_schema.sql:runtime.caller_roles]` Function `runtime.caller_roles() RETURNS TABLE (role_name text)` (`SQL`, `STABLE`, `BEGIN ATOMIC`; `EXECUTE` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.contract_metadata]` Table `runtime.contract_metadata` (`PK (contract_id)`; `SELECT` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.v_contract_realization]` View `runtime.v_contract_realization` (`WITH (security_invoker = true)` joining `runtime.contract_metadata` to `pg_catalog.pg_proc` and `pg_catalog.pg_namespace`; `SELECT` granted to `pgaaf_gateway_role`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.discover_surface]` Function `runtime.discover_surface(p_surface text, p_client_major integer, p_mcp_tier text DEFAULT 'core') RETURNS jsonb` (`SQL`, `STABLE`, `BEGIN ATOMIC`; `EXECUTE` granted to `pgaaf_gateway_role`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.error_catalog]` Table `runtime.error_catalog` (`PK (sqlstate)`; `SELECT` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_direct_operator`).
- `[02_runtime_schema.sql:runtime.command_idempotency]` Partitioned table `runtime.command_idempotency` (`PK (tenant_id, idempotency_key)`, `PARTITION BY HASH (tenant_id)` with partitions `command_idempotency_p0`..`p3`; `SELECT, INSERT, UPDATE` granted to `pgaaf_kernel_exec`).
- `[02_runtime_schema.sql:runtime.outbox]` Table `runtime.outbox` (`PK (outbox_id)` with partial index `idx_outbox_pending`; `SELECT, INSERT, UPDATE` granted to `pgaaf_kernel_exec` only).
- `[02_runtime_schema.sql:runtime.forbid_ledger_mutation]` Trigger function `runtime.forbid_ledger_mutation() RETURNS trigger` (`plpgsql`).
- `[02_runtime_schema.sql:runtime.ensure_ledger_partition]` Function `runtime.ensure_ledger_partition(p_parent regclass, p_leaf_schema text, p_leaf_table text, p_from timestamptz, p_to timestamptz) RETURNS void` (`plpgsql`).
- `[02_runtime_schema.sql:runtime.schema_migrations]` Table `runtime.schema_migrations` (`PK (version)`).
- `[02_runtime_schema.sql:runtime.outbox_claim]` Function `runtime.outbox_claim(p_worker_id text, p_limit integer DEFAULT 10, p_lease_seconds integer DEFAULT 30) RETURNS TABLE (...)` (`SECURITY DEFINER`, owned by `pgaaf_kernel_exec`; `EXECUTE` granted to `pgaaf_outbox_worker`).
- `[02_runtime_schema.sql:runtime.outbox_ack]` Function `runtime.outbox_ack(p_outbox_id uuid, p_worker_id text) RETURNS boolean` (`SECURITY DEFINER`, owned by `pgaaf_kernel_exec`; `EXECUTE` granted to `pgaaf_outbox_worker`).
- `[02_runtime_schema.sql:runtime.outbox_nack]` Function `runtime.outbox_nack(p_outbox_id uuid, p_worker_id text, p_error text) RETURNS text` (`SECURITY DEFINER`, owned by `pgaaf_kernel_exec`; `EXECUTE` granted to `pgaaf_outbox_worker`).

### LedgerDesk Reference Schema (`03_ledgerdesk_reference.sql`)
- `[03_ledgerdesk_reference.sql:desk]` Schema `desk` (`AUTHORIZATION pgaaf_migration_owner`; `USAGE` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_direct_operator`).
- `[03_ledgerdesk_reference.sql:migration_staging]` Schema `migration_staging` (`AUTHORIZATION pgaaf_migration_owner`; `USAGE` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_direct_operator`).
- `[03_ledgerdesk_reference.sql:desk.work_title]` Domain `desk.work_title AS text NOT NULL CHECK (char_length(btrim(VALUE)) BETWEEN 1 AND 200)`.
- `[03_ledgerdesk_reference.sql:desk.work_item]` Table `desk.work_item` (`PK (tenant_id, work_item_id)`; `SELECT` granted to `pgaaf_gateway_role`, `pgaaf_direct_operator`; `SELECT, INSERT, UPDATE` granted to `pgaaf_kernel_exec`).
- `[03_ledgerdesk_reference.sql:migration_staging.work_item__priority]` Table `migration_staging.work_item__priority` (`PK (tenant_id, work_item_id)`, FK to `desk.work_item ON DELETE CASCADE`; `SELECT` granted to `pgaaf_gateway_role`, `pgaaf_direct_operator`; `SELECT, INSERT, UPDATE` granted to `pgaaf_kernel_exec`).
- `[03_ledgerdesk_reference.sql:desk.resource_reservation]` Table `desk.resource_reservation` (`PK (tenant_id, resource_id, valid_during WITHOUT OVERLAPS)`; `SELECT, INSERT` granted to `pgaaf_gateway_role`, `pgaaf_kernel_exec`, `pgaaf_direct_operator`).
- `[03_ledgerdesk_reference.sql:desk.work_item_fact]` Partitioned table `desk.work_item_fact` (`PK (tenant_id, fact_id, occurred_at)`, `PARTITION BY RANGE (occurred_at)` with leaf partitions `desk.work_item_fact_2025`, `desk.work_item_fact_2026`, `desk.work_item_fact_2027`; `SELECT` granted to `pgaaf_gateway_role`, `pgaaf_direct_operator`; `SELECT, INSERT` granted to `pgaaf_kernel_exec`).
- `[03_ledgerdesk_reference.sql:desk.list_work_items]` Function `desk.list_work_items() RETURNS TABLE (work_item_id uuid, title text, status text, version bigint, priority smallint)` (`SQL`, `STABLE`, `BEGIN ATOMIC`; `EXECUTE` granted to `pgaaf_gateway_role`, `pgaaf_direct_operator`).
- `[03_ledgerdesk_reference.sql:desk.create_work_item]` Function `desk.create_work_item(p_idempotency_key text, p_title text, p_priority smallint DEFAULT 2) RETURNS jsonb` (`plpgsql`, `SECURITY DEFINER`, owned by `pgaaf_kernel_exec`; `EXECUTE` granted to `pgaaf_gateway_role`).

## Invariants

- `[01_roles_and_extensions.sql:CREATE ROLE]` All five roles are created with `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`; `pgaaf_migration_owner` and `pgaaf_kernel_exec` are `NOLOGIN`.
- `[02_runtime_schema.sql:runtime.is_trusted_pooled_session]` A session is trusted only when `session_user = 'pgaaf_gateway_role'` and both `app.tenant_id` and `app.principal_id` settings are non-empty; otherwise `runtime.current_tenant_id()` returns `NULL`.
- `[02_runtime_schema.sql:SET search_path]` Every function in `runtime` and `desk` pins `SET search_path = pg_catalog, pg_temp`.
- `[02_runtime_schema.sql:runtime.principal_bindings]` Enforces `ENABLE` + `FORCE ROW LEVEL SECURITY` (`principal_bindings_tenant_isolation`: `current_user = 'pgaaf_kernel_exec' OR tenant_id = runtime.current_tenant_id()`), `PK (tenant_id, principal_id, role_name)`, and `NOT NULL` on all columns.
- `[02_runtime_schema.sql:runtime.contract_metadata]` Enforces `ENABLE` + `FORCE ROW LEVEL SECURITY` (`contract_metadata_read` for `pgaaf_kernel_exec`, global zero-UUID, or caller tenant rows; `contract_metadata_migration_owner` for `pgaaf_migration_owner`), `PK (contract_id)`, and `NOT NULL` on all columns.
- `[02_runtime_schema.sql:runtime.v_contract_realization]` Uses `security_invoker = true` and inner-joins `pg_catalog.pg_proc`/`pg_namespace` so only realized database procedures appear in surface discovery.
- `[02_runtime_schema.sql:runtime.error_catalog]` Structurally blocks SQLSTATEs `P0008` and `P0014` via `CHECK (sqlstate NOT IN ('P0008', 'P0014'))`.
- `[02_runtime_schema.sql:runtime.command_idempotency]` Enforces `ENABLE` + `FORCE ROW LEVEL SECURITY` (`command_idempotency_tenant_isolation`) and `PK (tenant_id, idempotency_key)` partitioned by `HASH (tenant_id)`.
- `[02_runtime_schema.sql:runtime.outbox]` Enforces `CHECK (status IN ('pending', 'leased', 'acked', 'dlq'))`, `ENABLE` + `FORCE ROW LEVEL SECURITY` (`outbox_kernel_and_tenant`), and revokes direct table privileges from `PUBLIC`, `pgaaf_outbox_worker`, `pgaaf_gateway_role`, and `pgaaf_direct_operator`.
- `[02_runtime_schema.sql:runtime.forbid_ledger_mutation]` Raises `ERRCODE = 'P0007'` on any trigger invocation to enforce append-only ledger immutability.
- `[02_runtime_schema.sql:runtime.ensure_ledger_partition]` Revokes `UPDATE, DELETE, TRUNCATE` from `PUBLIC`, `pgaaf_gateway_role`, and `pgaaf_direct_operator`, and installs `ENABLE ALWAYS` `BEFORE UPDATE OR DELETE` (row-level) and `BEFORE TRUNCATE` (statement-level) triggers calling `runtime.forbid_ledger_mutation()` on every leaf partition.
- `[02_runtime_schema.sql:runtime.outbox_claim/outbox_ack/outbox_nack]` All three `SECURITY DEFINER` worker functions are owned by `pgaaf_kernel_exec` (which owns zero tables), revoke `EXECUTE` from `PUBLIC`, and grant `EXECUTE` only to `pgaaf_outbox_worker`; `outbox_claim` uses `FOR UPDATE SKIP LOCKED`; `outbox_ack`/`outbox_nack` require `status = 'leased' AND lease_owner = p_worker_id`; `outbox_nack` transitions to `'dlq'` when `attempts >= max_attempts`, else `'pending'`.
- `[03_ledgerdesk_reference.sql:desk.work_title]` Domain enforces `NOT NULL` and `char_length(btrim(VALUE)) BETWEEN 1 AND 200`.
- `[03_ledgerdesk_reference.sql:desk.work_item]` Enforces `ENABLE` + `FORCE ROW LEVEL SECURITY` (`work_item_tenant_isolation`), `PK (tenant_id, work_item_id)`, and `NOT NULL` on all columns.
- `[03_ledgerdesk_reference.sql:migration_staging.work_item__priority]` Enforces `CHECK (priority BETWEEN 0 AND 4)`, 1:1 `PK`/`FK` to `desk.work_item(tenant_id, work_item_id) ON DELETE CASCADE`, and `ENABLE` + `FORCE ROW LEVEL SECURITY` (`work_item_priority_tenant_isolation`).
- `[03_ledgerdesk_reference.sql:desk.resource_reservation]` Enforces temporal `PRIMARY KEY (tenant_id, resource_id, valid_during WITHOUT OVERLAPS)` and `ENABLE` + `FORCE ROW LEVEL SECURITY` (`resource_reservation_tenant_isolation`).
- `[03_ledgerdesk_reference.sql:desk.work_item_fact]` Enforces `ENABLE` + `FORCE ROW LEVEL SECURITY` (`work_item_fact_tenant_isolation`), revokes `UPDATE, DELETE, TRUNCATE` from `PUBLIC`, `pgaaf_gateway_role`, and `pgaaf_direct_operator`, and protects leaf partitions (`work_item_fact_2025`, `2026`, `2027`) with `ENABLE ALWAYS` immutability triggers.
- `[03_ledgerdesk_reference.sql:desk.create_work_item]` `SECURITY DEFINER` owned by `pgaaf_kernel_exec`; `EXECUTE` revoked from `PUBLIC` and granted only to `pgaaf_gateway_role`; trims `p_title` via `pg_catalog.btrim(p_title)`; rejects untrusted sessions with `ERRCODE = '42501'`; enforces idempotency via `ON CONFLICT (tenant_id, idempotency_key) DO SELECT FOR UPDATE`, raising `ERRCODE = 'P0010'` on `payload_hash` mismatch and replaying existing responses with `replayed=true` without duplicate writes.

## Side Effects

- `[01_roles_and_extensions.sql:CREATE EXTENSION]` Installs `btree_gist` and `plpgsql_check` extensions if absent.
- `[01_roles_and_extensions.sql:CREATE ROLE]` Creates the five PGaAF roles if absent, reading `LOGIN` role passwords from session settings (`pgaaf.gateway_password`, `pgaaf.worker_password`, `pgaaf.operator_password`) and raising an exception if missing on initial creation.
- `[01_roles_and_extensions.sql:GRANT EXECUTE]` Grants `EXECUTE` on `pg_catalog.pg_control_checkpoint()`, `pg_catalog.pg_current_wal_lsn()`, and `pg_catalog.pg_last_wal_replay_lsn()` to `pgaaf_gateway_role`.
- `[02_runtime_schema.sql:DDL]` Creates schema `runtime`, tables, hash partitions (`command_idempotency_p0`..`p3`), index `idx_outbox_pending`, view `v_contract_realization`, functions, triggers, RLS policies, and grants/revokes (temporarily granting and revoking `CREATE ON SCHEMA runtime` for `pgaaf_kernel_exec`).
- `[02_runtime_schema.sql:INSERT INTO runtime.error_catalog]` Seeds 6 error catalog rows (`23P01`, `23502`, `23505`, `42501`, `P0007`, `P0010`).
- `[02_runtime_schema.sql:runtime.notify_policy_epoch_change]` Emits `pg_catalog.pg_notify('pgaaf_policy_epoch', clock_timestamp()::text)` on `INSERT`, `UPDATE`, or `DELETE` against `runtime.principal_bindings`.
- `[02_runtime_schema.sql:runtime.ensure_ledger_partition]` Executes dynamic DDL to create a `RANGE` partition, revoke mutating privileges, recreate immutability triggers, and enable them `ALWAYS`.
- `[02_runtime_schema.sql:runtime.outbox_claim]` Mutates `runtime.outbox` rows to `status='leased'`, increments `attempts`, and sets `lease_owner` and `leased_until`.
- `[02_runtime_schema.sql:runtime.outbox_ack]` Mutates the leased `runtime.outbox` row to `status='acked'` and resets `leased_until='-infinity'`.
- `[02_runtime_schema.sql:runtime.outbox_nack]` Mutates the leased `runtime.outbox` row to `status='dlq'` or `'pending'`, clears `lease_owner`, resets `leased_until='-infinity'`, and records `last_error`.
- `[03_ledgerdesk_reference.sql:DDL]` Creates schemas `desk` and `migration_staging`, domain `desk.work_title`, tables, 3 yearly `work_item_fact` partitions (via `runtime.ensure_ledger_partition`), functions, RLS policies, and grants/revokes (temporarily granting and revoking `CREATE ON SCHEMA desk` for `pgaaf_kernel_exec`).
- `[03_ledgerdesk_reference.sql:INSERT INTO runtime.contract_metadata]` Seeds 4 contract metadata rows (`desk.list_work_items.v3.mcp`, `desk.create_work_item.v3.mcp`, `desk.create_work_item.v3.http`, `desk.create_work_item.v3.cli`).
- `[03_ledgerdesk_reference.sql:desk.create_work_item]` On non-replay execution, inserts into `runtime.command_idempotency`, `desk.work_item`, `migration_staging.work_item__priority`, `desk.work_item_fact`, and `runtime.outbox`, and emits `pg_catalog.pg_notify('pgaaf_outbox_ready', v_tenant_id::text)`.

## Verification

- Run: `cargo test -p pgaaf-conformance`
