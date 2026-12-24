# DBA Operations Binary (`pgaaf-bin-dba-ops/src`)

## Overview
Implements the PostgreSQL 19 DBA operations library and CLI across `lib.rs`, `main.rs`, `inspect.rs`, `offboard.rs`, `partition.rs`, `pitr.rs`, `repack.rs`, `rotate_kek.rs`, and `upgrade.rs`.
It executes migrations, Atelier deployments, expand-contract upgrades, Direct Operator Introspection, partition rollover, PITR Verification Drills, `REPACK (CONCURRENTLY)`, tenant offboarding, and KekRing rotation.

## Interface
- `bin`: [./bin/README.md](./bin/README.md) - Default executable entrypoint `dba-ops` delegating to `pgaaf_bin_dba_ops::run_cli`.
- Binary dispatch [`lib.rs:run_cli`, `main.rs:main`]: accepts `inspect`, `partition`, `pitr`, `repack`, `tenant`, `migrate`, `epoch-sync`, `backfill`, `outbox`, `idempotency`, or zero args.
- Migration commands [`lib.rs:dispatch_migrate`]: `migrate apply`, `migrate apply-atelier`, `migrate upgrade`, `migrate rollback`, and `migrate verify-upgrade`.
- Ops commands [`lib.rs:dispatch_ops`, `lib.rs:dispatch_outbox`, `lib.rs:dispatch_idempotency`]: `epoch-sync`, `backfill`, `outbox replay|skip`, and `idempotency ensure-partitions`.
- Migration public API [`lib.rs`, `upgrade.rs`]: `RevisionSelector`, `ApplyAtelierArgs`, `ROLLBACK_REPORT_SCHEMA_VERSION`, `EntityRowParity`, `PhaseProof`, `RollbackVerificationReport`, `UpgradeOutcome`, `RollbackOutcome`, `verify_live_gates`, `execute_upgrade`, `execute_rollback`, `execute_verify_upgrade`.
- Introspection module [`inspect.rs`]: `inspect statements|bloat|integrity`, `OperatorIntrospector`, `OperatorError`, `SessionTimeouts`, `OutputFormat`, `validate_operator_dsn_mtls`, `verify_post_connect_mtls`, `verify_direct_operator_preflight`, `apply_operator_session_timeouts`, `format_json_envelope`, `render_ascii_table`.
- Partition module [`partition.rs`]: `partition rollover|detach|status`, `PartitionRollover`, `UtcDate`, `PartitionInterval`, `ParsedPartitionBound`, `PlannedLedgerPartition`, `RolloverRow`, `DetachRow`, `PartitionStatusRow`, `PartmanMaintenanceMode`.
- PITR module [`pitr.rs`]: `pitr backup|verify|drill`, `PitrBackupOptions`, `PitrVerifyOptions`, `PitrDrillOptions`, `PitrBackupReport`, `PitrVerifyReport`, `PitrDrillReport`, `run_pitr_command`.
- Repack module [`repack.rs`]: `repack plan|run|status`, `RepackTarget`, `RepackPlanRow`, `RepackRunRow`, `RepackStatusRow`, `run_repack_command`.
- Tenant offboarding module [`offboard.rs`]: `tenant offboard|rotate-kek`, `TenantOffboardOptions`, `OffboardingCertificate`, `compute_shred_proof_sha256`, `run_tenant_command`.
- KEK rotation module [`rotate_kek.rs`]: `TenantRotateKekOptions`, `RotateKekReport`, `parse_rotate_kek_args`, `run_rotate_kek`, `run_rotate_kek_with_telemetry`.

## Invariants
- Enforces `#![forbid(unsafe_code)]` crate-wide [`lib.rs`, `main.rs`, `inspect.rs`, `offboard.rs`, `partition.rs`, `pitr.rs`, `repack.rs`, `rotate_kek.rs`].
- Two-Transaction Type Upgrade commits `pre_commit_tx` units in Tx 1, then applies remaining units atomically in Tx 2 [`lib.rs:apply_compiled_sql_units`, `upgrade.rs:execute_upgrade_locked`].
- Migration gates enforce zero orphans in `runtime.v_contract_realization` and zero errors from `plpgsql_check_function` excluding trigger functions [`lib.rs:apply_compiled_sql_units`, `upgrade.rs:verify_live_gates`].
- Migration locking acquires a session advisory lock on `pgaaf:migrate:<schema>` with `lock_timeout = '30s'` and releases it on exit [`lib.rs:acquire_schema_migration_lock`, `lib.rs:release_schema_migration_lock`].
- `migrate apply-atelier` enforces role separation on `--atelier-dsn` and `--dsn`, blocks reserved schemas unless `--allow-self-upgrade` allows `atelier`, and requires `--allow-upgrade` on hash mismatch [`lib.rs:cmd_migrate_apply_atelier`, `lib.rs:check_target_schema_allowed`, `lib.rs:occupancy_outcome_with_upgrade`].
- `execute_verify_upgrade` rejects `--dry-run` on Tx 1 enum additions unless `--allow-tx1-dry-run` is set [`upgrade.rs:execute_verify_upgrade`].
- Non-loopback operator DSNs require `sslmode=verify-full`, client certificates, and active `pg_stat_ssl` peer certificates, while loopback DSNs skip TLS checks [`inspect.rs:validate_operator_dsn_mtls`, `inspect.rs:verify_post_connect_mtls`].
- `verify_direct_operator_preflight` requires both `current_user` and `session_user` to equal `pgaaf_direct_operator` [`inspect.rs:verify_direct_operator_preflight`].
- `inspect integrity` exits 2 on corruption SQLSTATEs (`XX002`, `XX001`, `XX000`), and `DEFAULT_APP_SCHEMAS` defaults to `desk`, `atelier`, and `b3zl` [`inspect.rs:EXIT_CORRUPTION_DETECTED`, `inspect.rs:is_corruption_sqlstate`, `inspect.rs:DEFAULT_APP_SCHEMAS`].
- `partition detach` requires no DEFAULT partition, independent A3 `ENABLE ALWAYS` leaf triggers (`tgparentid = 0`, `tgenabled = 'A'`), and expired upper bounds unless `--finalize` is passed [`partition.rs:PartitionRollover::detach_inner`].
- `partition rollover` fails closed when `--partman-adapter` is set without `seam_partman` [`partition.rs:PartitionRollover::rollover_inner`].
- `repack` checks `MAINTAIN` privilege, skips A3 Fact Ledgers unless `--include-ledgers` is set, validates SQL identifiers, and resolves PK or replica identity B-tree indexes [`repack.rs:execute_run`].
- `tenant offboard` requires `--confirm-shred`, takes an exclusive `pgaaf:tenant_lifecycle:<tenant_id>` lock, rejects offboarded tenants, and rejects plaintext PII in Fact Ledgers [`offboard.rs:execute_offboard`].
- `tenant rotate-kek` runs as `pgaaf_direct_operator`, requires distinct versions >= 1 present in `KekRing`, verifies unwrapped DEK digests, and skips shredded keys [`rotate_kek.rs:resolve_kek_ring`, `rotate_kek.rs:process_rotation_row`].
- `pitr drill` runs `pg_verifybackup` before booting a temporary Docker container and verifies RPO=0, post-target exclusion, RTO limit, and `bt_index_check` [`pitr.rs:execute_drill`].

## Side Effects
- Connects to PostgreSQL 19 via `pgaaf_strata::connect_checked` and executes DDL, DML, role switches, advisory locks, `REPACK (CONCURRENTLY)`, `DETACH PARTITION CONCURRENTLY`, and `pg_notify` [`lib.rs`, `partition.rs`, `repack.rs`, `offboard.rs`, `rotate_kek.rs`, `upgrade.rs`].
- Reads package manifests, SQL units, and backfill scripts, and writes JSON reports when `--report-out` is set [`lib.rs`].
- Spawns `pg_basebackup`, `pg_verifybackup`, or `docker` subprocesses, creates backup directories, and removes temporary PITR containers on drop [`pitr.rs:run_pg_basebackup`, `pitr.rs:run_pg_verifybackup`, `pitr.rs:EphemeralContainerGuard`].
- Writes JSON or ASCII table output to stdout and error codes to stderr [`lib.rs:emit_operator_output`].

## Verification
- Run: `cargo test -p pgaaf-bin-dba-ops`
- Run live PG 19 conformance: `./scripts/local-ci.sh --lane pg19`
