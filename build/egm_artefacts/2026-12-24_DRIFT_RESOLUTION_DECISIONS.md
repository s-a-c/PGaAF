# PGaAF v3 EGM Drift and Domain-Model Reconciliation Decisions

## Summary

This document records the decisions from the 2026-12-24 `grill-with-ui` session reconciling the code, SQL migration, and `GLOSSARY.md` conflicts surfaced by `egm-bootstrap` and `build/egm_artefacts/2026-12-24_DRIFT_REPORT.md` on `PGaAF/main`. Five questions settled every open divergence: tightening `runtime.tenant_offboarding_receipt` RLS and grants in the M9.1 migration, encrypting `atelier.register_revision` payloads in the gateway, updating `Direct Operator Introspection` in `GLOSSARY.md` and enforcing non-loopback mTLS preflight on `migrate apply` commands, reconciling minor version constants and `desktop-slint/ui/README.md`, and batching stale comments and code asymmetries into one cleanup ticket.

## Terms

- **Direct Operator Introspection**: Least-privilege PostgreSQL 19 telemetry and integrity inspection executed solely by `pgaaf_direct_operator` through `dba-ops` over mTLS on non-loopback DSNs. _Avoid_: gateway telemetry query, superuser diagnostic.
- **Crypto-Shredding Envelope**: Per-tenant pure-Rust AEAD DEK/KEK wrapping of PII payloads so destroying the tenant DEK makes historical Fact Ledger PII unrecoverable without mutating ledger rows. _Avoid_: DELETE from fact ledger, in-DB plaintext key.

## Why

The 2026-12-24 `egm-bootstrap` pass across 57 pruned directories and the subsequent drift report surfaced real discrepancies between the baseline kernel DDL, standalone migrations, gateway write paths, `dba-ops` verification logic, and `GLOSSARY.md`. This session locks one unambiguous target state for each divergence before filing or implementing follow-up fixes.

## Locked decisions

### Q1 — Align `runtime.tenant_offboarding_receipt` RLS and grants between baseline and M9.1

**Decision:** **A — Tighten the M9.1 migration (`sql/kernel/migrations/20261223_m9_1_quotas_keys_offboarding.sql`) to match `sql/kernel/02_runtime_schema.sql` (`FOR SELECT` only, revoke `INSERT` from `pgaaf_kernel_exec`).**

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A. Tighten M9.1 migration to match baseline (`FOR SELECT` only, revoke `INSERT` from `pgaaf_kernel_exec`)** | — | good | good | good |
| B. Keep `FOR ALL` plus `INSERT` for `pgaaf_kernel_exec` in both baseline and migration | — | mixed | poor | good |
| C. Replace `FOR ALL` with explicit `FOR SELECT` and `FOR INSERT` (owner/operator only) in both | — | good | mixed | good |

Rationale: Tightening the M9.1 migration eliminates the extra write path for `pgaaf_kernel_exec` on the immutable offboarding receipt table. `dba-ops` writes receipts directly as `pgaaf_migration_owner` or `pgaaf_direct_operator`, so `pgaaf_kernel_exec` needs no `INSERT` privilege. It is best or tied on every applicable axis.

Why the other options lost:
- **B** widens `pgaaf_kernel_exec` write privilege across fresh clusters with no compensating benefit and carries poor risk.
- **C** introduces a new dual-policy pattern across both baseline and migration when the baseline already matches the least-privilege intent.

### Q2 — Wrap `atelier.register_revision` payloads in Crypto-Shredding Envelopes

- **Decision note (implementation verified)**: `atelier.register_revision` writes only to `atelier.model_revision` (scrubbed by `dba-ops tenant offboard`) and `atelier.model_project_latest_revision`, never `atelier.model_project_fact` (see Verified facts). Do not inject `app.fact_payload_override` in `backend.rs` unless `atelier.register_revision` also reads and clears it.

| Option | User experience | Technical correctness | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A. Wrap `manifest_toml` and `models_toml` for `atelier.register_revision`** | good | good | good | mixed |
| B. Remove `manifest_toml` and `models_toml` from `offboard.rs` plaintext checks | good | poor | poor | good |

Rationale: Wrapping `manifest_toml` and `models_toml` aligns gateway writes with the fail-closed check in `crates/bin/dba-ops/src/offboard.rs:260`. Tenants that register Atelier revisions can then complete offboarding and cryptographic shredding without false-positive failures or plaintext residue. Its weakest axis is cost: AEAD encryption runs on TOML payload strings during revision registration, adding minor CPU and ciphertext size overhead.

Why the other option lost:
- **B** leaves potential plaintext tenant content in immutable `atelier.model_project_fact` rows after key destruction, violating the Crypto-Shredding Envelope contract.

## Routine choices

- **Q3 (`Direct Operator Introspection` mTLS wording and `migrate apply` preflight)**: Option **A** accepted. Updated `GLOSSARY.md` inline to specify `over mTLS on non-loopback DSNs`. Follow-up PR adds `validate_operator_dsn_mtls` to `cmd_migrate_apply` and `cmd_migrate_apply_atelier` in `crates/bin/dba-ops/src/lib.rs`.
- **Q4 (Version defaults and `desktop-slint/ui/README.md`)**: Option **A** accepted. Follow-up PR aligns `crates/surfaces/desktop-slint/src/lib.rs` default `schema_version` to `"3.3"`, unifies `ir_schema.rs` and `harness.rs` on one `FormaIR` version constant, and updates `crates/surfaces/desktop-slint/ui/README.md` with `ConflictDialogState` and the three conflict callbacks.
- **Q5 (Cleanup ticket scope for stale comments and code asymmetries)**: Multi-select **A, B, C, D** accepted. Track all four items in one Linear cleanup ticket: (A) update `sql/` `A1–A6` references to `A1–A8` and correct `02_runtime_schema.sql:230`, (B) correct `ir_validate.rs:226` stale `zero regex dependency` doc comment, (C) expand `gateway` `run_verify_schema` to check all registered schemas instead of only `desk`, and (D) normalize `crates/decisions` error traits, `Cargo.toml` workspace inheritance, and verify `ScheduleWarpLink` duplicate/cycle intent.

## Verified facts

- `crates/bin/dba-ops/src/offboard.rs:493` inserts directly into `runtime.tenant_offboarding_receipt`. `sql/kernel/02_runtime_schema.sql:365` defines `tenant_offboarding_receipt_migration_owner` (`FOR ALL TO pgaaf_migration_owner`).
- `crates/bin/dba-ops/src/offboard.rs:260` checks `atelier.model_project_fact` for plaintext `slug`, `title`, `manifest_toml`, and `models_toml`. However, `sql/kernel/04_atelier_app.sql:1218–1269` proves `atelier.register_revision` writes only to `atelier.model_revision` (scrubbed during offboarding) and `atelier.model_project_latest_revision`, not `atelier.model_project_fact`, and does not clear `app.fact_payload_override`. Adding an override arm in `backend.rs` would leak `app.fact_payload_override`, so clarifying comments were added instead.
- `b3zl.warp_link` enforces temporal uniqueness via PostgreSQL 19 `WITHOUT OVERLAPS` and `FOREIGN KEY ... PERIOD` containment rather than a static DAG, so `ScheduleWarpLink` intentionally carries no edge list.
- `crates/bin/dba-ops/src/inspect.rs:250` (`validate_operator_dsn_mtls_with_env`) bypasses TLS/mTLS when `is_loopback_dsn(dsn)` returns `true`.
- `sql/kernel/02_runtime_schema.sql:893` returns `schema_version = '3.3'`, while `crates/surfaces/desktop-slint/src/lib.rs:151` defaults to `"3.2"`.
- `crates/forma/Cargo.toml:12` declares `regex = "1"` and `crates/forma/src/ir_schema.rs:146` calls `regex::Regex::new`, contradicting `crates/forma/src/ir_validate.rs:226`.
- Root `GLOSSARY.md` intentionally omits `b3zl` per `wave4_b3zl_vocabulary_isolation_from_core` (not a defect).
- `crates/bin/cli/src/main.rs` enforces `#![forbid(unsafe_code)]` at crate root, which covers submodule `crates/bin/cli/src/contract.rs`.

## Risks

- Confirm in live PG 19 conformance tests (`--lane pg19` and `--lane pitr`) that `dba-ops tenant offboard` still inserts into `runtime.tenant_offboarding_receipt` after revoking `INSERT` from `pgaaf_kernel_exec`.
- Confirm whether `ScheduleWarpLink` intentionally skips duplicate and cycle checks before changing its behavior in the cleanup ticket.
- Expanding `run_verify_schema` in `pgaaf-bin-gateway` changes CLI startup behavior when only `desk` is migrated, so verify against existing conformance harnesses.
- `atelier.register_revision` payloads can be large TOML strings, so confirm ciphertext sizes remain within `runtime.no_null_jsonb_object` limits (`64 KiB` / `49,152`-byte compact UTF-8 check).

## Deferred

None.

## Open threads

None.
