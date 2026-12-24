# PGaAF Blueprint

## System Overview

PGaAF v3 runs on server-only PostgreSQL 19 and one Rust Cargo workspace (edition 2024, 19 crates: 18 headless `default-members` plus `pgaaf-surface-desktop-slint`). It combines pure `Gather-Decide-Commit` decision crates (`desk`, `atelier`, `b3zl`), least-privilege `FORCE RLS` kernel DDL, and isolated Gate 5 optional seams. It adds `Forma` TOML-to-SQL/Rust codegen with 3VL AST linting, causal `(timeline_id, lsn)` read routing, and `discover_surface()` `3.3` across eight driver-free surfaces. It also includes local Docker Compose harnesses for replication, optional seams, three-node failover chaos, and PITR drills.

## Subdirectories & System Boundaries

- **crates**: [./crates/README.md](./crates/README.md) - 19-crate Rust workspace spanning `pgaaf-core-axioms`, `pgaaf-forma`, `pgaaf-foundation`, `pgaaf-strata`, three pure domain decision crates (`atelier`, `b3zl`, `ledgerdesk`), eight Leaf Surface Crates (`a2ui`, `cli`, `desktop-slint`, `http`, `mcp`, `rex`, `tui`, `web`), three composition binaries (`pgaaf-bin-cli`, `pgaaf-bin-dba-ops`, `pgaaf-bin-gateway`), and `pgaaf-conformance`.
- **forma**: Declarative TOML model manifests and domain sources (`forma/ledgerdesk/`, `forma/atelier/`, `forma/b3zl/`). `.egmignore` excludes generated `forma/dist/` bundles.
- **infra**: [./infra/README.md](./infra/README.md) - Local PostgreSQL 19 Docker Compose harnesses for replication (`55432`–`55433`), Gate 5 optional seams (`55434`), three-node failover chaos (`55442`–`55444`), and PITR backup/restore drills (`55452`–`55453`).
- **scripts**: [./scripts/README.md](./scripts/README.md) - Local CI orchestrator (`scripts/local-ci.sh`) across seven sequential lanes (`static`, `archify`, `gui-slint`, `pg19`, `seams`, `chaos`, `pitr`) and `scripts/ci-job-log.sh` for GitHub Actions logs.
- **sql**: [./sql/README.md](./sql/README.md) - Ordered PostgreSQL 19.0 Core kernel and `Forma`-generated DDL (`kernel`: `01`–`05`), idempotent kernel upgrade scripts ([./sql/kernel/migrations/README.md](./sql/kernel/migrations/README.md)), and isolated Gate 5 optional adapter seams (`seams`: `seam_vector`, `partman`, `seam_partman`).

## Global Invariants

- **Memory safety (`forbid(unsafe_code)`)**: 17 of 19 workspace crates enforce `#![forbid(unsafe_code)]` at crate roots. `crates/surfaces/rex` and `crates/surfaces/desktop-slint` use `#![deny(unsafe_code)]` with `#[allow(unsafe_code)]` isolated to `hygiene::scrub_process_env` and generated Slint FFI bindings (`desktop-slint`'s `client` module and `pgaaf-desktop` binary enforce `#![forbid(unsafe_code)]`).
- **Decision purity (Axiom A4)**: Pure decision crates (`crates/decisions/{atelier,b3zl,ledgerdesk}`) statically forbid filesystem, network, process, environment, and wall-clock APIs via `clippy.toml` (`disallowed-types`, `disallowed-methods`) and run deterministic `PureDecide::decide` before any SQL commit.
- **Zero-NULL relational integrity & custom datatypes (Axiom A1, A3)**: All kernel and domain tables enforce 100% `NOT NULL` columns, `runtime.no_null_jsonb_object`, `runtime.bounded_tstzrange`, `WITHOUT OVERLAPS` temporal keys, `FOREIGN KEY ... PERIOD` (`NO ACTION`) temporal links (`b3zl.warp_link`), `Forma` 3VL SQL AST linting, and `Contract-Seam Composites` (`runtime.strict_command_receipt_v1`) banned from physical table storage.
- **Least-privilege multi-instance RLS & immutable ledgers (Axiom A2, A3)**: All five PostgreSQL kernel roles are `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`. All functions pin `SET search_path = pg_catalog, pg_temp`. All tenant/instance-scoped tables enforce composite `(tenant_id, app_instance_id)` `FORCE ROW LEVEL SECURITY` via `runtime.ensure_tenant_instance_rls`. `pgaaf_kernel_exec` and `pgaaf_outbox_worker` own 0 tables. All partitioned fact ledgers revoke `UPDATE`/`DELETE`/`TRUNCATE` with `ENABLE ALWAYS` leaf triggers raising `P0007`.
- **Two-transaction type upgrades, causal routing & epoch invalidation (Axiom A5, A6)**: `pgaaf-bin-dba-ops` splits enum-only `01_types.sql` (`pre_commit_tx = true`) from Tx 2 DDL/facets and bumps `runtime.schema_type_epoch`. `pgaaf-strata` enforces `RecyclingMethod::Clean`, `sslmode=verify-full` on non-loopback DSNs, validated `PgLsn` `WAIT FOR LSN ... NO_THROW`, timeline-fenced `CausalReadRouter`, and immediate `LISTEN pgaaf_policy_epoch` eviction across SSE and MCP sessions.
- **Fail-closed driver-free surfaces (Axiom A7, A8)**: All eight Leaf Surface Crates depend solely on `pgaaf-foundation` (zero PG drivers), project from `runtime.discover_surface()` (`schema_version = "3.3"`, `TypeCatalog` `$defs`), enforce the 4,000-token Core MCP budget (`MCP_CORE_TOKEN_CAP`), and redact unmapped SQLSTATEs to `fallback_redacted_error` (`status=500`, `cli_exit_code=70`, `mcp_is_error=true`).
- **Domain isolation & Gate 5 containment**: `Forma` keeps `forma/dist/` drift-free across all three apps (`ledgerdesk`, `atelier`, `b3zl`), `wave4_b3zl_vocabulary_isolation_from_core` blocks `B3ZL` vocabulary leakage into core crates and root `GLOSSARY.md`, and `sql/seams` isolates optional extensions so `DROP ... CASCADE` leaves Core `A1`–`A6` intact.

## Global Side Effects

- **PostgreSQL 19 DDL, transactions, and notifications**: `sql/kernel` installs five Core `contrib` extensions (`btree_gist`, `pg_stat_statements`, `pg_trgm`, `pgstattuple`, `amcheck`) plus `plpgsql_check`, provisions roles, schemas, partitions, and triggers, seeds `runtime.error_catalog` (21 rows including `P0016`), `runtime.contract_metadata`, `runtime.contract_task_bindings`, and `runtime.contract_type_facets`, mutates `desk`/`atelier`/`b3zl`/`runtime.outbox` state, and emits `pg_notify` wakeups (`pgaaf_policy_epoch`, `pgaaf_outbox_ready`, and domain events). `sql/seams` optionally installs `pgcrypto`, `ltree`, `pgaudit`, `vector`, and `pg_partman` in isolated schemas.
- **Network, HTTP/SSE/MCP, telemetry, and OS keychain I/O**: `pgaaf-bin-gateway` opens primary and standby PG pools, fetches OAuth 2.1 JWKS over HTTPS, serves Axum HTTP/OpenAPI/MCP/Web/A2UI/SSE routes plus optional Prometheus `/metrics`, exports OTLP spans, and dispatches outbox intents. `pgaaf-bin-cli` runs OAuth 2.1 login and refresh flows, accesses OS keyrings, persists `config.json`, `surface.json`, `causal.json`, and Rex cursors, streams `RexLivePane` OSC 7501/7577 frames, and proxies stdio MCP. `pgaaf-bin-dba-ops` executes advisory-locked migrations, `REPACK (CONCURRENTLY)`, partition rollover/detach, PITR drills, tenant offboarding, `KekRing` rotation, and `pg_notify('pgaaf_schema_type_epoch', ...)`.
- **Container and CI harness orchestration**: `scripts/local-ci.sh` and `infra/pg19-harness` build PostgreSQL 19 images, manage Docker Compose stacks on ports `55432`–`55453`, and write Archify outputs under `target/local-ci/`.

## System Verification

- Run (fast static + Archify gates): `./scripts/local-ci.sh --fast`
- Run (18 headless `default-members`, Axiom A8): `cargo test`
- Run (GUI surface lane): `./scripts/local-ci.sh --lane gui-slint`
- Run (two-node live PG 19 conformance suites): `./scripts/local-ci.sh --lane pg19`
- Run (Gate 5 optional adapter seams): `./scripts/local-ci.sh --lane seams`
- Run (three-node failover chaos lane): `./scripts/local-ci.sh --lane chaos`
- Run (PITR backup and restore drill lane): `./scripts/local-ci.sh --lane pitr`
