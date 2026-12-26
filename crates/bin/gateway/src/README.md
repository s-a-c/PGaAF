# Gateway Server & Outbox Worker (`pgaaf-bin-gateway/src`)

## Overview
Implements the `pgaaf-bin-gateway` library and binary across `lib.rs`, `main.rs`, `auth.rs`, `backend.rs`, `backend_sse.rs`, and `registry.rs`.
It serves HTTP/OpenAPI, MCP 2026-07-28 (`/v3/mcp`), Web, A2UI, and SSE surfaces over PostgreSQL 19, and runs the `OutboxFifoWorker` loop.

## Interface
- `registry`: [./registry/README.md](./registry/README.md) - `AtelierDomainModule` and `B3zlDomainModule` adapters re-exported alongside `LedgerDeskDomainModule`, `DomainModule`, and `DomainRegistry` [`registry.rs`].
- Server library [`lib.rs`]: `GatewayConfig`, `GatewayHandle` (`sample_outbox_lag_now`, `shutdown`), `GatewayServer` (`start`, `start_with_required_schemas`, `start_with_required_schemas_and_kek`, `start_with_required_schemas_and_kek_ring`).
- Health endpoints [`lib.rs`]: `DEFAULT_READINESS_CACHE_TTL`, `ReadinessProbe`, `build_health_router` serving unauthenticated `GET /healthz` (liveness) and cached `GET /readyz` (readiness).
- Metrics listener [`lib.rs`]: `DEFAULT_METRICS_BIND_ADDR`, `parse_metrics_bind`, `build_metrics_router`, `MetricsListenerHandle`, `start_metrics_listener`.
- Authentication [`auth.rs`]: `Ed25519JwksAuthenticator` implementing `BearerTokenVerifier` and `RequestAuthenticator`.
- Backend [`backend.rs`, `backend_sse.rs`]: `PgGatewayBackend` (`new`, `new_with_registry`, `new_with_telemetry`, `new_with_telemetry_and_catalog`, `with_kek_ring`, `with_master_kek`, `load_error_catalog`, `decode_fact_payload_for_tenant`) implementing `SurfaceBackend`.
- Registry API [`registry.rs`]: `DomainModule`, `DomainRegistry` (`default_registry`, `find_by_schema`, `find_command`, `find_query`, `find_event`, `all_scopes`), `LedgerDeskDomainModule`, `roles_allow`.
- Binary modes [`main.rs:main`]: `serve`, `worker [--once]`, and default schema handshake (`--verify-schema` or `PGAAF_VERIFY_SCHEMA_DSN`).

## Invariants
- Enforces `#![forbid(unsafe_code)]` crate-wide [`lib.rs`, `main.rs`].
- `GatewayServer::start_with_required_schemas_and_kek_ring` selects a writable primary (2-second timeout per candidate), checks `runtime.schema_migrations` hashes, and runs `verify_runtime_m9_1_compat` and `verify_runtime_m10_compat` [`lib.rs`].
- `Ed25519JwksAuthenticator` requires `alg == "EdDSA"` and caches JWKS keys (`JWKS_TTL = 300s`, `JWKS_REFRESH_COOLDOWN = 5s`) [`auth.rs`].
- `Ed25519JwksAuthenticator` verifies Ed25519 signatures, `exp`, `iss`, `aud`, UUID claims, and Principal Policy Epoch (`P0004`) [`auth.rs:verify_token`].
- `Ed25519JwksAuthenticator` does not validate `nbf` or `iat` JWT claims [`auth.rs:verify_token`].
- `PgGatewayBackend` validates JSONB payloads, enforces `TenantWriteRateLimiter` Tenant Quota Gate, sets pooled transaction GUCs via `set_config(..., true)`, checks offboarded status (`P0016`), and verifies dynamic RBAC under FORCE RLS [`backend.rs`].
- `maybe_set_encrypted_fact_payload` wraps PII fields in Crypto-Shredding Envelopes when `kek_ring` is configured for `desk.create_work_item`, `desk.assign_work_item`, `atelier.create_project`, `b3zl.create_bead`, and `b3zl.transition_bead` [`backend.rs:maybe_set_encrypted_fact_payload`].
- `PgGatewayBackend::execute_command` attaches `ConflictContext` (with up to 8192-byte authorized `server_head`) on `P0009` errors [`backend.rs:execute_command`].
- `backend_sse.rs` scopes live event receivers and `runtime.read_sse_backfill` by `(tenant_id, app_instance_id)` and authorized event contracts, and closes streams on Principal Policy Epoch eviction [`backend_sse.rs`].
- `GatewayServer` wires `PolicyEpochCoordinator` evictions directly into `McpServer::evict_principal_below_epoch` and closes MCP GET SSE streams on revocation [`lib.rs`].
- `run_verify_schema` checks `FORMA_SCHEMA_NAME` (`desk`) and every other registered schema present in `runtime.schema_migrations` [`main.rs:run_verify_schema`, `main.rs:verify_startup_schema`].

## Side Effects
- Opens primary and standby connection pools (`CausalReadRouter`), runs `PolicyEpochCoordinator` `LISTEN`, and executes SQL queries and commands [`lib.rs`, `backend.rs`, `backend_sse.rs`].
- Fetches JWKS documents over HTTP with a 5-second timeout and caches Ed25519 keys in memory [`auth.rs:refresh_jwks`].
- Binds TCP listeners for Axum HTTP/health (`/healthz`, `/readyz`)/MCP/Web/A2UI/SSE routes and optional Prometheus `/metrics` endpoints [`lib.rs:GatewayServer::start_with_required_schemas_and_kek_ring`, `lib.rs:build_health_router`, `lib.rs:start_metrics_listener`].
- Spawns background Tokio tasks for event fan-out, rate-limit cache clearing, MCP eviction, 10-second outbox lag sampling, and `spawn_blocking` Forma Preview Seam calls [`lib.rs`, `backend.rs`, `backend_sse.rs`].
- Exports OTLP spans via `OtlpTracer` and polls `OutboxFifoWorker::run_once` in `worker` mode [`main.rs:run_worker`, `lib.rs`].

## Verification
- Run: `cargo test -p pgaaf-bin-gateway`
- Run live PG 19 conformance: `./scripts/local-ci.sh --lane pg19`
