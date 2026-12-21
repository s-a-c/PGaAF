# PGaAF Blueprint

## System Overview

PGaAF v3 is an axiomatically strict application platform built exclusively on server-only PostgreSQL 19 and a single Rust Cargo workspace (edition 2024, 19 crates: 18 headless `default-members` plus `pgaaf-surface-desktop-slint`). It unites pure `Gather-Decide-Commit` decision logic (`desk`, `atelier`, `b3zl`), least-privilege `FORCE RLS` PostgreSQL 19 kernel DDL and isolated Gate 5 optional seams, `Forma` declarative TOML-to-SQL/Rust codegen with 3VL AST linting, causal `(timeline_id, lsn)` standby read-routing, `discover_surface()` `3.3` + `TypeCatalog` discovery across eight driver-free surfaces, and a local two-node PostgreSQL 19 replication and seams Docker harness.

## Subdirectories & System Boundaries

- **crates**: [./crates/README.md](./crates/README.md) - 19-crate Rust workspace spanning core axioms (`pgaaf-core-axioms`), the `Forma` compiler (`pgaaf-forma`), shared surface wire contracts (`pgaaf-foundation`), PostgreSQL 19 `Strata` driver/pool/routing layer (`pgaaf-strata`), three pure domain decision crates (`atelier`, `b3zl`, `ledgerdesk`), eight driver-free Leaf Surface Crates (`a2ui`, `cli`, `desktop-slint`, `http`, `mcp`, `rex`, `tui`, `web`), three composition binaries (`pgaaf-bin-cli`, `pgaaf-bin-dba-ops`, `pgaaf-bin-gateway`), and the conformance harness (`pgaaf-conformance`).
- **forma**: Declarative TOML model manifests and domain sources (`forma/ledgerdesk/`, `forma/atelier/`, `forma/b3zl/`; generated `forma/dist/` bundles excluded via `.egmignore`).
- **infra**: [./infra/README.md](./infra/README.md) - Local PostgreSQL 19 primary/standby streaming-replication Docker Compose harness (`postgres:19` + `plpgsql_check` v2.11.1) and layered single-node Gate 5 optional seams image (`pgaudit` 19.0, `pgvector` 1.0.0, `pg_partman` 5.5.1).
- **scripts**: [./scripts/README.md](./scripts/README.md) - Local CI orchestrator (`scripts/local-ci.sh`) mirroring `.github/workflows/ci.yml` across sequential `static`, `archify`, `gui-slint`, `pg19`, and opt-in `seams` lanes.
- **sql**: [./sql/README.md](./sql/README.md) - Ordered PostgreSQL 19.0 Core kernel and `Forma`-generated app DDL (`kernel`: `01`–`05` covering roles/extensions, `runtime`, `desk`, `atelier`, `b3zl`) plus isolated Gate 5 optional adapter seams (`seams`: `seam_vector`, `partman`, `seam_partman`).

## Global Invariants

- **Memory safety (`forbid(unsafe_code)`)**: 17 of 19 workspace crates enforce `#![forbid(unsafe_code)]` at crate roots; `crates/surfaces/rex` and `crates/surfaces/desktop-slint` use `#![deny(unsafe_code)]` with `#[allow(unsafe_code)]` isolated strictly to `hygiene::scrub_process_env` and generated Slint FFI bindings (`desktop-slint`'s `client` module and `pgaaf-desktop` binary enforce `#![forbid(unsafe_code)]`).
- **Decision purity (Axiom A4)**: Pure decision crates (`crates/decisions/{atelier,b3zl,ledgerdesk}`) statically forbid filesystem, network, process, environment, and wall-clock APIs via `clippy.toml` (`disallowed-types`, `disallowed-methods`) and run deterministic `PureDecide::decide` before any SQL commit.
- **Zero-NULL relational integrity & custom datatypes (Axiom A1, A3)**: All kernel and domain tables enforce 100% `NOT NULL` columns, `runtime.no_null_jsonb_object`, `runtime.bounded_tstzrange`, `WITHOUT OVERLAPS` temporal keys, `FOREIGN KEY ... PERIOD` (`NO ACTION`) temporal links (`b3zl.warp_link`), `Forma` 3VL SQL AST linting, and `Contract-Seam Composites` (`runtime.strict_command_receipt_v1`) banned from physical table storage.
- **Least-privilege multi-instance RLS & immutable ledgers (Axiom A2, A3)**: All five PostgreSQL kernel roles are `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`; all functions pin `SET search_path = pg_catalog, pg_temp`; all tenant/instance-scoped tables enforce composite `(tenant_id, app_instance_id)` `FORCE ROW LEVEL SECURITY` via `runtime.ensure_tenant_instance_rls`; `pgaaf_kernel_exec` and `pgaaf_outbox_worker` own 0 tables; and all partitioned fact ledgers revoke `UPDATE`/`DELETE`/`TRUNCATE` with `ENABLE ALWAYS` leaf triggers raising `P0007`.
- **Two-transaction type upgrades, causal routing & epoch invalidation (Axiom A5, A6)**: `pgaaf-bin-dba-ops` splits enum-only `01_types.sql` (`pre_commit_tx = true`) from Tx 2 DDL/facets and bumps `runtime.schema_type_epoch`; `pgaaf-strata` enforces `RecyclingMethod::Clean`, `sslmode=verify-full` on non-loopback DSNs, validated `PgLsn` `WAIT FOR LSN ... NO_THROW`, timeline-fenced `CausalReadRouter`, and immediate `LISTEN pgaaf_policy_epoch` eviction across SSE and MCP sessions.
- **Fail-closed driver-free surfaces (Axiom A7, A8)**: All eight Leaf Surface Crates depend solely on `pgaaf-foundation` (zero PG drivers), project from `runtime.discover_surface()` (`schema_version = "3.3"`, `TypeCatalog` `$defs`), enforce the 4,000-token Core MCP budget (`MCP_CORE_TOKEN_CAP`), and redact unmapped SQLSTATEs to `fallback_redacted_error` (`status=500`, `cli_exit_code=70`, `mcp_is_error=true`).
- **Domain isolation & Gate 5 containment**: `Forma` keeps `forma/dist/` drift-free across all three apps (`ledgerdesk`, `atelier`, `b3zl`), `wave4_b3zl_vocabulary_isolation_from_core` blocks `B3ZL` vocabulary leakage into core crates and root `GLOSSARY.md`, and `sql/seams` isolates optional extensions so `DROP ... CASCADE` leaves Core `A1`–`A6` intact.

## Global Side Effects

- **PostgreSQL 19 DDL, transactions & notifications**: `sql/kernel` installs five Core `contrib` extensions (`btree_gist`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`) plus third-party `plpgsql_check`, provisions roles/schemas/partitions/triggers, seeds `runtime.error_catalog` (20 rows), `runtime.contract_metadata`, `runtime.contract_task_bindings`, and `runtime.contract_type_facets`, mutates `desk`/`atelier`/`b3zl`/`runtime.outbox` state, and emits `pg_notify` wakeups (`pgaaf_policy_epoch`, `pgaaf_outbox_ready`, and domain events). `sql/seams` optionally installs `pgcrypto`, `ltree`, `pgaudit`, `vector`, and `pg_partman` in isolated schemas.
- **Network, HTTP/SSE/MCP & OS keychain I/O**: `pgaaf-bin-gateway` opens primary/standby PG pools, fetches OAuth 2.1 JWKS over HTTPS, serves Axum HTTP/OpenAPI/MCP/Web/A2UI/SSE routes, and dispatches outbox intents; `pgaaf-bin-cli` performs OAuth 2.1 login/refresh, OS keyring access, local state-dir file persistence (`config.json`, `surface.json`, `causal.json`), and stdio MCP proxying; `pgaaf-bin-dba-ops` executes advisory-locked PG 19 migrations, `REPACK (CONCURRENTLY)`, and emits `pg_notify('pgaaf_schema_type_epoch', ...)`.
- **Container & CI harness orchestration**: `scripts/local-ci.sh` and `infra/pg19-harness` build PostgreSQL 19 container images, manage Docker Compose networks/volumes on ports `55432`–`55434`, and write Archify outputs under `target/local-ci/`.

## System Verification

- Run (fast static + Archify gates): `./scripts/local-ci.sh --fast`
- Run (18 headless `default-members`, Axiom A8): `cargo test`
- Run (GUI surface lane): `./scripts/local-ci.sh --lane gui-slint`
- Run (two-node live PG 19 conformance suites): `./scripts/local-ci.sh --lane pg19`
- Run (Gate 5 optional adapter seams): `./scripts/local-ci.sh --lane seams`
