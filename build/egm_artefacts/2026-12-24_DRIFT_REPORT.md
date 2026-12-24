# EGM Drift Report (2026-12-24)

Scope: 44 created/modified `README.md` contracts under `PGaAF/main` checked against live source code, SQL migrations, and `GLOSSARY.md`. Only real divergences are listed below.

## sql/kernel/migrations/20261223_m9_1_quotas_keys_offboarding.sql vs sql/kernel/02_runtime_schema.sql

- `runtime.tenant_offboarding_receipt_isolation` policy drift: `20261223_m9_1_quotas_keys_offboarding.sql:100` creates the policy `FOR ALL` (`USING (true) WITH CHECK (true)`) and grants `SELECT, INSERT` to `pgaaf_kernel_exec`, while `sql/kernel/02_runtime_schema.sql:361` defines it `FOR SELECT` only with no `INSERT` grant.
- M9.1 migration ordering dependency: `20261223_m9_1_quotas_keys_offboarding.sql` creates `tenant_keys_isolation` without `current_user = 'pgaaf_kernel_exec'`. Only `20261223_m10_sse_backfill_and_kek_rotation.sql` widens it to match `02_runtime_schema.sql`.
- Comment drift in `sql/kernel/02_runtime_schema.sql:230`: comment claims zero `pgaaf_kernel_exec` bypass, while `runtime.outbox` and `runtime.tenant_keys` explicitly permit `current_user = 'pgaaf_kernel_exec'`.
- Axiom range drift: `sql/seams/README.md`, `sql/seams/*.sql` comments, and `sql/kernel/02_runtime_schema.sql` header comment still cite `A1–A6`, while `GLOSSARY.md` defines `Axiom Core` as `A1–A8`.

## crates/bin/gateway/src/backend.rs vs crates/bin/dba-ops/src/offboard.rs

- Crypto-shredding coverage mismatch: `crates/bin/dba-ops/src/offboard.rs:260` inspects `atelier.model_project_fact` for plaintext keys `["slug", "title", "manifest_toml", "models_toml"]`, while `crates/bin/gateway/src/backend.rs:468` (`maybe_set_encrypted_fact_payload`) wraps `atelier.create_project` (`slug`, `title`) and does not wrap `atelier.register_revision` (`manifest_toml`, `models_toml`).

## crates/bin/dba-ops/src/inspect.rs vs GLOSSARY.md & crates/bin/dba-ops/src/lib.rs

- Loopback mTLS wording vs code: `GLOSSARY.md` defines `Direct Operator Introspection` as executed over mTLS, while `crates/bin/dba-ops/src/inspect.rs:250` (`validate_operator_dsn_mtls_with_env`) skips TLS/mTLS requirements when `is_loopback_dsn(dsn)` is true.
- Preflight asymmetry in `crates/bin/dba-ops/src/lib.rs`: `cmd_migrate_apply` and `cmd_migrate_apply_atelier` skip `validate_operator_dsn_mtls`, while `inspect`, `partition`, `repack`, `pitr`, `tenant`, and `idempotency ensure-partitions` enforce it on non-loopback DSNs.
- Hardcoded schema list: `crates/bin/dba-ops/src/inspect.rs:15` hardcodes `DEFAULT_APP_SCHEMAS = ["desk", "atelier", "b3zl"]` and `offboard.rs` hardcodes per-app table lists instead of querying `runtime.contract_metadata`.

## crates/bin/gateway/src/main.rs vs crates/bin/gateway/src/lib.rs

- Schema handshake scope: `crates/bin/gateway/src/main.rs:265` (`run_verify_schema`) verifies only `FORMA_SCHEMA_NAME` (`"desk"`), while `GatewayServer::start_with_required_schemas` checks every registered schema in `runtime.schema_migrations`.

## crates/bin/cli/src/contract.rs vs crates/bin/cli/src/README.md

- Cache bypass in CLI execution: `crates/bin/cli/src/contract.rs:47` (`discover_cli_envelope`) fetches `/v3/surface?surface=cli&tier=all` live on every invocation rather than reading `<state_dir>/surface.json`.
- Missing submodule attribute: `crates/bin/cli/src/contract.rs` omits `#![forbid(unsafe_code)]`, though crate root `crates/bin/cli/src/main.rs` enforces it crate-wide.

## crates/surfaces/desktop-slint/src/lib.rs & crates/surfaces/desktop-slint/ui/README.md

- Version default drift: `crates/surfaces/desktop-slint/src/lib.rs:151` (`DesktopState::default`) defaults `schema_version` to `"3.2"`, while `sql/kernel/02_runtime_schema.sql:893` and `GLOSSARY.md` specify `"3.3"`.
- Untouched non-code README: `crates/surfaces/desktop-slint/ui/README.md` (outside pruned code directories) omits `ConflictDialogState`, `conflict-dialog` property, and the three conflict callbacks in `ui/app.slint`.

## crates/forma/src/ir_validate.rs & crates/forma/src/ir_schema.rs

- Stale doc comment: `crates/forma/src/ir_validate.rs:226` claims "zero `regex` dependency in `pgaaf-forma`", contradicting `crates/forma/Cargo.toml:12` (`regex = "1"`) and `crates/forma/src/ir_schema.rs:146` (`regex::Regex::new`).
- Version drift: `crates/forma/src/ir_schema.rs:216` emits JSON Schema `$id`/title referencing `FormaIR v3.0`, while `crates/conformance/src/harness.rs:218` seeds `forma_ir_ver = '3.2'`.

## crates/decisions/*

- Error trait asymmetry: `AtelierError` implements `Display` and `std::error::Error`, while `B3zlError` and `LedgerDeskError` do not.
- Generated type strictness: `ledgerdesk/src/generated/mod.rs` uses raw `priority: i16` on `WorkItemSlice` and raw `holder: String` on `ReserveSlotCommand` (compensated in `ReserveSlot::decide`).
- Validation asymmetry in `b3zl`: `ScheduleWarpLink::decide` checks only self-links (no duplicate or cycle checks unlike `LinkBeads::decide`), and `TransitionBead::decide` accepts any target `BeadState` without a transition matrix.
- Cargo metadata consistency: `atelier/Cargo.toml` and `b3zl/Cargo.toml` hardcode `version`/`edition`/`license`, while `ledgerdesk/Cargo.toml` inherits from `[workspace.package]`.
- Note on `b3zl` in root `GLOSSARY.md`: intentionally excluded by `wave4_b3zl_vocabulary_isolation_from_core` (not a defect).

## Contract README files (44 created/modified)

- `README.md`, `crates/README.md`, `crates/bin/README.md`, `crates/bin/cli/README.md`, `crates/bin/cli/src/README.md`, `crates/bin/dba-ops/README.md`, `crates/bin/dba-ops/src/README.md`, `crates/bin/dba-ops/src/bin/README.md`, `crates/bin/gateway/README.md`, `crates/bin/gateway/src/README.md`, `crates/bin/gateway/src/registry/README.md`: No drift detected relative to current source.
- `crates/conformance/README.md`, `crates/decisions/**/README.md`, `crates/forma/src/**/README.md`, `crates/foundation/**/README.md`, `crates/strata/**/README.md`: No drift detected relative to current source.
- `crates/surfaces/**/README.md`, `infra/**/README.md`, `scripts/README.md`, `sql/README.md`, `sql/kernel/README.md`, `sql/kernel/migrations/README.md`: No drift detected relative to current source.
- Relative link check across 60 `README.md` files: 0 broken links.
- `ste-lint.py --disable synonym-rotation`: 0 semicolons, 31 `long-sentence` findings (dense symbol-list bullets kept for precision), 27 `passive-voice` advisory findings.
