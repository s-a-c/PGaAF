# Gateway Server & Outbox Worker (`pgaaf-bin-gateway/src`)

## Overview
Library and binary source for `pgaaf-bin-gateway`, hosting the combined HTTP/OpenAPI, MCP 2026-07-28 (`/v3/mcp` POST/GET SSE/DELETE), Web, and A2UI surfaces over PostgreSQL 19 via `pgaaf-strata`, plus the `worker` subcommand for `OutboxFifoWorker` dispatch and startup schema-hash verification.

## Interface
- `registry`: [./registry/README.md](./registry/README.md) — Submodule containing `B3zlDomainModule` (`registry/b3zl.rs`), re-exported alongside `DomainModule`, `DomainRegistry`, `LedgerDeskDomainModule`, `AtelierDomainModule`, `VerifiedFormaRevision`, and `verify_atelier_revision_forma` from `registry.rs`.
- `lib.rs` public API: `GatewayConfig`, `GatewayHandle` (`shutdown`), `GatewayServer` (`start`, `start_with_required_schemas`), re-exports `pub mod auth`, `pub mod backend`, `pub mod registry`, `DomainModule`, `DomainRegistry`.
- `auth.rs` public API: `Ed25519JwksAuthenticator` implementing `pgaaf_foundation::BearerTokenVerifier` and `pgaaf_surface_http::RequestAuthenticator`.
- `backend.rs` public API: `PgGatewayBackend` (`new`, `new_with_registry`) implementing `pgaaf_foundation::SurfaceBackend` (`discover`, `execute_command`, `execute_query`, `subscribe_events`, `subscribe_policy_evictions`, `protected_resource_metadata`, `preview_forma_revision`).
- `main.rs` binary modes:
  - `serve` — Starts `GatewayServer::start` using `PGAAF_BIND_ADDR`, `PGAAF_PRIMARY_DSN`, `PGAAF_STANDBY_DSN`, `PGAAF_JWKS_URL`, `PGAAF_OAUTH_ISSUER`, `PGAAF_OAUTH_AUDIENCE`.
  - `worker [--once]` — Runs `OutboxFifoWorker::run_once(&client, 32, 30_000)` in a loop (or once) against `PGAAF_WORKER_DSN` / `PGAAF_PRIMARY_DSN`.
  - `(default / --verify-schema <DSN>)` — Optional startup schema-hash handshake (`--verify-schema` or `PGAAF_VERIFY_SCHEMA_DSN`) and surface readiness check.

## Invariants
- `#![forbid(unsafe_code)]` is enforced in `lib.rs` and `main.rs`.
- Fail-closed startup schema verification: `GatewayServer::start_with_required_schemas` verifies every schema in `required_schemas` (default `["desk"]`) is registered in `DomainRegistry` and matches `runtime.schema_migrations` against its compiled `FORMA_IR_SHA256`; any other registered schema present in `runtime.schema_migrations` is also verified fail-closed.
- `Ed25519JwksAuthenticator` requires `alg == "EdDSA"`, verifies Ed25519 signatures against cached JWKS (`JWKS_TTL = 300s`, `JWKS_REFRESH_COOLDOWN = 5s`), checks `exp`, `iss`, `aud`, UUID claims, and fails closed with `P0004` (409 Conflict) if `PolicyEpochCoordinator` observed a newer `policy_epoch` for the principal.
- `PgGatewayBackend` validates command JSONB payloads via `validate_jsonb_payload` (mapping errors to `P0013`), sets pooled transaction GUCs (`app.tenant_id`, `app.instance_id`, `app.principal_id`, `app.roles`, `application_name`) via `set_config(..., true)`, verifies dynamic RBAC against `runtime.contract_metadata` under FORCE RLS, and wraps calls in `execute_with_type_cache_retry` / `execute_with_type_cache_retry_on`.
- `atelier.register_revision` runs in-memory Forma IR validation, 3VL lint, and SHA-256 verification (`verify_atelier_revision_forma`) before pure `RegisterRevision::decide` and PostgreSQL commit, and materializes SQL AST projections (`atelier.project_revision_ast`) atomically in the same transaction when not replayed.
- Scoped event streams and MCP SSE streams filter by `(tenant_id, app_instance_id)` and authorized `contract_id`, and terminate immediately when `PolicyEpochCoordinator` broadcasts an epoch eviction for the principal.

## Side Effects
- Opens PostgreSQL primary and optional standby connection pools (`CausalReadRouter`), runs a `LISTEN` coordinator (`PolicyEpochCoordinator`), and executes transactional SQL queries/commands.
- Fetches JWKS documents over HTTP (`reqwest::Client`, 5s timeout) and caches verifying keys in memory.
- Binds a TCP listener (`cfg.bind_addr`) serving Axum HTTP, MCP, Web, A2UI, and SSE routes, and spawns background Tokio tasks for domain event fan-out, policy eviction propagation, and `spawn_blocking` Forma preview compilation.
- In `worker` mode, polls and dispatches PostgreSQL outbox intents via `OutboxFifoWorker`.

## Verification
- Run: `cargo test -p pgaaf-bin-gateway`
