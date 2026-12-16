# PGaAF Blueprint

## 1. System Overview

PGaAF is a Rust (edition 2024, 19-crate Cargo workspace) and PostgreSQL 19 application framework organized around pure decision logic, least-privilege RLS-enforced database kernel DDL, causal LSN read-routing, fail-closed cross-surface envelopes/errors, and a local primary/standby PostgreSQL 19 replication harness.

## 2. Subdirectories & System Boundaries

- **crates**: [./crates/README.md](./crates/README.md) - Rust workspace crates covering core axioms (`pgaaf-core-axioms`), schema descriptors (`pgaaf-forma`), surface envelopes and error redaction (`pgaaf-foundation`), PostgreSQL pool/LSN helpers (`pgaaf-strata`), three pure domain decision crates (`pgaaf-decision-ledgerdesk`, `pgaaf-decision-atelier`, `pgaaf-decision-b3zl`), eight surface adapters (`a2ui`, `cli`, `desktop-slint`, `http`, `mcp`, `rex`, `tui`, `web`), three executable binaries (`pgaaf-bin-cli`, `pgaaf-bin-dba-ops`, `pgaaf-bin-gateway`), and the conformance harness (`pgaaf-conformance`).
- **infra**: [./infra/README.md](./infra/README.md) - Local PostgreSQL 19 primary/standby streaming-replication Docker Compose harness and `postgres:19` + `plpgsql_check` v2.11.1 image build (`pg19-harness`).
- **sql**: [./sql/README.md](./sql/README.md) - Ordered PostgreSQL 19 kernel DDL modules defining least-privilege roles, extensions (`btree_gist`, `plpgsql_check`), the RLS-enforced `runtime` substrate, and the `desk`/`migration_staging` LedgerDesk reference domain (`kernel`).

## 3. Global Invariants

- **No unsafe Rust**: 17 of 19 workspace crates enforce `#![forbid(unsafe_code)]` at their crate roots; `crates/surfaces/rex` and `crates/surfaces/desktop-slint` use `#![deny(unsafe_code)]` around isolated `#[allow(unsafe_code)]` items (with `#[forbid(unsafe_code)]` on `desktop-slint`'s `client` module and binary).
- **Decision purity (Axiom A4)**: Pure decision crates (`crates/decisions/{ledgerdesk,atelier,b3zl}`) statically forbid filesystem, network, process, environment, and wall-clock APIs via `clippy.toml` (`disallowed-types`, `disallowed-methods`) and depend only on `pgaaf-core-axioms`, `serde`, and `serde_json`.
- **Validated LSN & causal routing**: `PgLsn::parse` validates two `/`-separated hex components (case-insensitive, up to 8 hex digits each) and formats canonical uppercase via `as_pg_literal`, `CausalToken::route_standby_or_primary` fences mismatched timelines to `ReadRoute::PrimaryFailoverFallback`, and `pgaaf-strata::format_wait_for_lsn` always emits `NO_THROW` using a validated `PgLsn`.
- **Clean session recycling & bounded telemetry**: `pgaaf-strata::clean_recycling_method` and `clean_manager_config` enforce `deadpool_postgres::RecyclingMethod::Clean` (`RESET ALL`), and `format_application_name` caps output at 61 bytes with the `pgaaf:` prefix while stripping quotes and backslashes.
- **Fail-closed surface boundaries**: Every surface crate (`cli`, `http`, `mcp`, plus Wave 2/3 stubs) depends solely on `pgaaf-foundation` (`SurfaceBackend` trait, zero PG drivers) and accepts a `SurfaceEnvelope` only when `env.surface == surface_id()`; unmapped SQLSTATEs fall back to `pgaaf-foundation::fallback_redacted_error` (`status=500`, `cli_exit_code=70`, `mcp_is_error=true`).
- **Wave 1 Gateway, HTTP/OpenAPI, Core MCP, and CLI**: `pgaaf-bin-gateway` verifies `FORMA_IR_SHA256` at startup, authenticates OAuth 2.1 Ed25519 JWTs via JWKS (`Ed25519JwksAuthenticator`), routes causal reads through `pgaaf-strata::CausalReadRouter` (`X-Pg-Commit-Token` / `X-Pg-After-Token` / `X-Pg-Observed-Token`), evicts SSE streams and `Mcp-Session-Id` sessions on `LISTEN pgaaf_policy_epoch`, serves OpenAPI 3.1.0 + `POST /v3/mcp` (`2026-07-28`, `<= 4,000` token cap), and runs the `pgaaf_outbox_worker` FIFO dispatcher (`worker` mode); `pgaaf-bin-cli` provides zero-driver dynamic CLI + `causal.json` persistence + `mcp serve --stdio` proxy.
- **Database least-privilege, RLS, and append-only ledger**: All five PostgreSQL kernel roles are `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS` with session-parameterized passwords (`pgaaf.*_password`); all `runtime` and `desk` functions pin `SET search_path = pg_catalog, pg_temp`; all tenant/instance-scoped tables enforce `ENABLE` + `FORCE ROW LEVEL SECURITY` via `runtime.ensure_tenant_instance_rls` (zero `pgaaf_kernel_exec` domain bypass, dual-path `session_user` vs `SYSTEM_USER` via `runtime.principal_bindings`); `SECURITY DEFINER` kernel functions are owned by `pgaaf_kernel_exec` (0 owned tables); `desk` entities use dual keys (`BIGINT GENERATED ALWAYS AS IDENTITY` internal PK + `pg_catalog.uuidv7()` unique external `public_id`); `desk.work_item_fact` ledger partitions block mutation via revoked privileges and `ENABLE ALWAYS` triggers raising `ERRCODE P0007`; and `sql/kernel/03_ledgerdesk_reference.sql` is generated from `forma/ledgerdesk/forma.toml` in lockstep with `crates/decisions/ledgerdesk/src/generated/mod.rs`.

## 4. Global Side Effects

- **Executable stdout readiness output**: `pgaaf-bin-cli`, `pgaaf-bin-dba-ops`, and `pgaaf-bin-gateway` write readiness lines to stdout via `println!`.
- **Process environment reads**: `pgaaf-conformance` reads `PGAAF_PRIMARY_DSN`, `PGAAF_STANDBY_DSN`, `PGAAF_GATEWAY_PASSWORD`, `PGAAF_WORKER_PASSWORD`, and `PGAAF_OPERATOR_PASSWORD` via `std::env::var`.
- **Database DDL, state mutations, and notifications**: `sql/kernel` installs `btree_gist` and `plpgsql_check`, creates roles/schemas/tables/partitions, seeds `runtime.error_catalog` (20 rows, blocking `P0008`/`P0014`) and typed `runtime.contract_metadata` + `runtime.contract_task_bindings` (7 contracts: `create_work_item`, `assign_work_item`, `reserve_slot`, `list_work_items`, `get_work_item`, and 2 events, with `desk_viewer`/`desk_operator` roles), enforces `runtime.tenant_entitlements`/`runtime.app_instances` quotas (`P0013`), mutates `runtime.outbox` (`outbox_seq` FIFO) and `desk`/`migration_staging` tables, and emits `pg_notify('pgaaf_policy_epoch', ...)`, `pg_notify('pgaaf_work_item_assigned', ...)`, and `pg_notify('pgaaf_outbox_ready', ...)`.
- **Container & replication provisioning**: `infra/pg19-harness` builds `plpgsql_check` v2.11.1 into a `postgres:19` image, configures `postgresql.conf`/`pg_hba.conf` and the `replicator` role on primary init, and streams `pg_basebackup` into `$PGDATA` for the standby container.

## 5. System Verification

- Run (18 headless `default-members`, Axiom A8): `cargo test`
- Run (GUI surface lane): `cargo test -p pgaaf-surface-desktop-slint`
