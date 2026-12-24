# migrations

## Overview

Standalone, idempotent PostgreSQL 19.0 SQL migrations that upgrade pre-existing Core kernel databases to M8.1, M9.1, and M10 schemas.

## Interface

- `[20261221_m8_1_schema_migrations_action.sql:runtime.migration_action]` Creates enum `runtime.migration_action` with values `'apply'`, `'upgrade'`, and `'rollback'`.
- `[20261221_m8_1_schema_migrations_action.sql:runtime.schema_migrations]` Drops single-column `UNIQUE(package_sha256)` constraints and adds column `action runtime.migration_action NOT NULL DEFAULT 'apply'`.
- `[20261221_m8_1_schema_migrations_action.sql:idx_schema_migrations_schema_seq]` Creates index `idx_schema_migrations_schema_seq` on `runtime.schema_migrations (schema_name, migration_seq DESC)`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.instance_status]` Adds enum value `'offboarded'` to `runtime.instance_status` before the main transaction block.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.tenant_entitlements]` Adds columns `max_storage_bytes`, `max_writes_per_minute`, and `lifecycle_state`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.tenant_quota_usage]` Creates table `runtime.tenant_quota_usage` with composite `(tenant_id, app_instance_id)` `FORCE RLS`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.tenant_keys]` Creates table `runtime.tenant_keys` with tenant-scoped `FORCE RLS` policy `tenant_keys_isolation` and owner policy `tenant_keys_migration_owner`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.tenant_offboarding_receipt]` Creates append-only table `runtime.tenant_offboarding_receipt` with `FOR SELECT` `FORCE RLS`, owner write policy, revoked `INSERT`/`UPDATE`/`DELETE`/`TRUNCATE` for runtime roles, and `ENABLE ALWAYS` immutability triggers.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.error_catalog]` Inserts `P0016` (`TENANT_OFFBOARDED`, HTTP `410`, CLI exit `77`) with `ON CONFLICT (sqlstate) DO NOTHING`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.enforce_tenant_quota]` Installs `SECURITY DEFINER` routine `runtime.enforce_tenant_quota(bigint, bigint)` owned by `pgaaf_kernel_exec`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.trg_enforce_temporal_insert_quota]` Installs trigger function `runtime.trg_enforce_temporal_insert_quota()` and attaches `BEFORE INSERT` quota triggers on existing app temporal tables.
- `[20261223_m9_1_quotas_keys_offboarding.sql:runtime.ensure_tenant_key]` Installs `SECURITY DEFINER` routine `runtime.ensure_tenant_key(uuid, smallint, bytea, text)` owned by `pgaaf_kernel_exec` and granted to `pgaaf_gateway_role`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:runtime.outbox]` Adds columns `commit_tli`, `commit_lsn`, `contract_id`, and `channel`, plus constraint `outbox_commit_tli_check (commit_tli >= 1)`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:runtime.trg_outbox_commit_order]` Installs trigger function and `BEFORE INSERT` trigger `trg_outbox_commit_order` on `runtime.outbox`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:tenant_keys_isolation]` Replaces policy `tenant_keys_isolation` on `runtime.tenant_keys` so `current_user = 'pgaaf_kernel_exec'` passes RLS.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:runtime.read_sse_backfill]` Installs `SECURITY DEFINER` routine `runtime.read_sse_backfill(bigint, integer, text[], integer)` granted to `pgaaf_gateway_role`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:runtime.list_tenant_keys_for_rotation]` Installs `SECURITY DEFINER` routine `runtime.list_tenant_keys_for_rotation(...)` granted to `pgaaf_direct_operator`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:runtime.rotate_tenant_key]` Installs `SECURITY DEFINER` routine `runtime.rotate_tenant_key(...)` granted to `pgaaf_direct_operator`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:CONCURRENT_INDEXES]` Validates `outbox_commit_tli_check` and creates indexes `idx_outbox_sse_backfill` and `idx_outbox_delivered_prune` concurrently.

## Invariants

- `[20261221_m8_1_schema_migrations_action.sql:IF NOT EXISTS]` Migration checks existing enum, constraint, and column catalogs before altering `runtime.schema_migrations`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:ALTER TYPE]` Enum addition runs outside `BEGIN ... COMMIT` to prevent PostgreSQL `55P04` errors inside the transaction.
- `[20261223_m9_1_quotas_keys_offboarding.sql:tenant_offboarding_receipt]` Triggers `trg_tenant_offboarding_receipt_immutable` and `trg_tenant_offboarding_receipt_immutable_trunc` run `ENABLE ALWAYS` and call `runtime.forbid_ledger_mutation()`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:enforce_tenant_quota]` Routine acquires a shared `pgaaf:tenant_lifecycle:` advisory lock, rejects untrusted sessions (`42501`), offboarded tenants (`P0016`), and quota breaches (`P0013`).
- `[20261223_m9_1_quotas_keys_offboarding.sql:ensure_tenant_key]` Routine requires a trusted pooled session (`42501`), checks `offboarded` and `shredded` state (`P0016`), and serializes creation per tenant.
- `[20261223_m9_1_quotas_keys_offboarding.sql:trg_enforce_temporal_insert_quota]` Trigger bypasses quota enforcement only when session context is `NULL` for a superuser or `pgaaf_migration_owner`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:lock_timeout]` Transaction sets `SET LOCAL lock_timeout = '5s'` before altering `runtime.outbox` or RLS policies.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:trg_outbox_commit_order]` Trigger acquires an exclusive transaction advisory lock per `(tenant_id, app_instance_id)` before assigning `outbox_seq`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:read_sse_backfill]` Routine requires a trusted pooled session (`42501`), caps rows at `256`, and flags `tli_mismatch`, `retention_gap`, or `cap_exceeded`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:list_tenant_keys_for_rotation]` Routine rejects any caller where `session_user <> 'pgaaf_direct_operator'` (`42501`) and caps batch size at `1000`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:rotate_tenant_key]` Routine rejects non-operator callers (`42501`), acquires tenant lifecycle and key locks, and returns `rotated`, `already_current`, `skipped_shredded`, or `conflict`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:tenant_keys_isolation]` Apply M10 after M9.1 so `pgaaf_kernel_exec` can execute key rotation routines under `FORCE RLS`.
- `[20261221_m8_1_schema_migrations_action.sql / 20261223_m9_1_quotas_keys_offboarding.sql / 20261223_m10_sse_backfill_and_kek_rotation.sql:search_path]` Every installed PL/pgSQL routine pins `SET search_path = pg_catalog, pg_temp`.

## Side Effects

- `[20261221_m8_1_schema_migrations_action.sql:ALTER TABLE]` Alters `runtime.schema_migrations` as `pgaaf_migration_owner` and creates index `idx_schema_migrations_schema_seq`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:GRANT]` Grants `MAINTAIN` to `pgaaf_direct_operator` on seven runtime tables and `EXECUTE` on `pg_catalog.pg_control_checkpoint()`.
- `[20261223_m9_1_quotas_keys_offboarding.sql:GRANT CREATE]` Temporarily grants and then revokes `CREATE ON SCHEMA runtime` for `pgaaf_kernel_exec` to install routines.
- `[20261223_m9_1_quotas_keys_offboarding.sql:CREATE TRIGGER]` Replaces `BEFORE INSERT` quota triggers on `desk.resource_reservation`, `atelier.release_window`, `b3zl.warp_link`, and `b3zl.warp_window` when present.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:GRANT]` Grants `EXECUTE` on `pg_control_checkpoint()` and `pg_current_wal_lsn()` plus `USAGE` on `runtime.outbox_outbox_seq_seq` to `pgaaf_kernel_exec`.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:GRANT CREATE]` Temporarily grants and then revokes `CREATE ON SCHEMA runtime` for `pgaaf_kernel_exec` to install M10 routines.
- `[20261223_m10_sse_backfill_and_kek_rotation.sql:CREATE INDEX CONCURRENTLY]` Validates `outbox_commit_tli_check` and builds `idx_outbox_sse_backfill` and `idx_outbox_delivered_prune` outside the transaction block.

## Verification

- Run: `./scripts/local-ci.sh --lane pg19`
- Run: `./scripts/local-ci.sh --lane pitr`
