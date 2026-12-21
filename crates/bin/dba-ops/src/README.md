# DBA Operations Binary (`pgaaf-bin-dba-ops/src`)

## Overview
PostgreSQL 19 migration, schema deployment, expand/contract upgrade/rollback, maintenance, and operator recovery CLI (`main.rs`, `upgrade.rs`). Executes compiled Forma packages from disk or directly from Atelier revisions, enforces contract-realization and `plpgsql_check` gates, manages `runtime.schema_type_epoch` notifications, runs transactional backfills, invokes `REPACK (CONCURRENTLY)`, replays/skips dead-letter outbox items, and provisions daily UTC idempotency partitions.

## Interface
- Binary entrypoint (`main.rs`) subcommands:
  - `(no args)` — Prints readiness banner with `pgaaf_forma::COMPILER_VERSION`.
  - `migrate apply --dsn DSN --package DIR` — Verifies unit SHA-256 checksums against `manifest.json` and applies core SQL units in two transactions.
  - `migrate apply-atelier --dsn DSN --atelier-dsn OPERATOR_DSN --project UUID (--revision UUID | --channel CHANNEL) [--allow-upgrade] [--allow-self-upgrade] [--from-manifest FILE] [--contract] [--report-out FILE]` — Reads an Atelier revision under `SYSTEM_USER` FORCE RLS, compiles and verifies `forma_ir_sha256` in memory, and deploys core SQL units or executes a diff-driven expand/contract upgrade.
  - `migrate upgrade|rollback|verify-upgrade --dsn DSN --from-manifest FILE --to-manifest FILE [--allow-self-upgrade] [--contract] [--dry-run] [--allow-tx1-dry-run] [--report-out FILE]` — Executes expand/contract upgrades, append-only rollbacks (`runtime.migration_action`), and forward/rollback verification proofs emitting `RollbackVerificationReport` JSON (`upgrade.rs`).
  - `epoch-sync --dsn DSN` — Bumps `runtime.schema_type_epoch` with current checkpoint timeline/LSN and emits `NOTIFY pgaaf_schema_type_epoch`.
  - `backfill --dsn DSN --script FILE` — Executes a SQL backfill script inside a transaction as `pgaaf_migration_owner`.
  - `repack --dsn DSN --table SCHEMA.TABLE --index IDX` — Runs `REPACK (CONCURRENTLY) <schema>.<table> USING INDEX <index>`.
  - `outbox replay|skip --dsn DSN --seq SEQ` — Invokes `runtime.outbox_operator_replay($1)` or `runtime.outbox_operator_skip($1)` as `pgaaf_migration_owner`.
  - `idempotency ensure-partitions --dsn DSN [--days-ahead N]` — Calls `runtime.ensure_idempotency_partition` for UTC day offsets `0..=N` (default `14`, bounds `0..=365`).
- Public types (`main.rs`): `RevisionSelector` (`Revision(Uuid) | Channel(String)`), `ApplyAtelierArgs`.
- Public upgrade/rollback verification API (`upgrade.rs`): `ROLLBACK_REPORT_SCHEMA_VERSION`, `EntityRowParity`, `PhaseProof` (`PhaseProof::passed`), `RollbackVerificationReport`, `UpgradeOutcome`, `RollbackOutcome`, `verify_live_gates`, `execute_upgrade`, `execute_rollback`, `execute_verify_upgrade`.

## Invariants
- `#![forbid(unsafe_code)]` is enforced crate-wide (`main.rs`).
- Two-transaction migration split (`apply_compiled_sql_units`): `pre_commit_tx` units (e.g. `01_types.sql`) commit in Tx 1 (stamping `COMMENT ON SCHEMA ... 'pgaaf:tx1_pending:<sha>'`) to avoid SQLSTATE `55P04`; Tx 2 applies remaining units atomically, enforces zero-orphan `runtime.contract_metadata` vs `runtime.v_contract_realization` and zero-error `plpgsql_check_function`, records `runtime.schema_migrations`, stamps `'pgaaf:deployed:<sha>'`, and then bumps `runtime.schema_type_epoch` post-commit.
- Migration concurrency control: acquires a session-scoped per-schema advisory lock (`pg_advisory_lock(hashtextextended('pgaaf:migrate:' || schema, 0))`) with `SET SESSION lock_timeout = '30s'`, releasing it and resetting `lock_timeout` on exit.
- `migrate apply-atelier` role separation & fail-closed checks:
  - `--atelier-dsn` must be non-superuser, non-bypassrls, not a member of `pgaaf_migration_owner` or `pgaaf_gateway_role`, and have non-null `SYSTEM_USER`; reads run in `REPEATABLE READ READ ONLY`.
  - `--dsn` must be non-superuser, non-bypassrls, `INHERIT`, hold database `CREATE`, and belong to both `pgaaf_migration_owner` and `pgaaf_kernel_exec`.
  - Rejects permanently blocked target schemas (`runtime`, `desk`, `public`, `migration_staging`, `information_schema`, `pg_*`), non-snake_case identifiers, digest mismatches, sidecar `04_migrations/*` units, ambiguous/missing channel release windows, and untracked schemas. Targeting `"atelier"` is rejected unless `--allow-self-upgrade` is passed (`check_target_schema_allowed`), and `SchemaHashError::HashMismatch` on an existing schema is rejected unless `--allow-upgrade` is passed (`occupancy_outcome_with_upgrade`).
- `repack` validates schema, table, and index names against lowercase ASCII SQL identifier rules (`is_safe_ident`) before interpolating SQL.

## Side Effects
- Connects to PostgreSQL 19 via `pgaaf_strata::connect_checked` and executes DDL, DML, role switches (`SET LOCAL ROLE pgaaf_migration_owner`), advisory locks, `REPACK (CONCURRENTLY)`, and `pg_notify('pgaaf_schema_type_epoch', ...)`.
- Reads local filesystem manifests, SQL units (`--package`), and backfill scripts (`--script`), and writes JSON compatibility/rollback/verification reports to disk when `--report-out FILE` is supplied.
- Writes status messages to stdout and error diagnostics to stderr.

## Verification
- Run: `cargo test -p pgaaf-bin-dba-ops`
