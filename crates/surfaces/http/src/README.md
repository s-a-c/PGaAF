# pgaaf-surface-http (`src`)

## Overview
Implements the HTTP/REST and SSE surface adapter (`pgaaf-surface-http`) for PGaAF. It exposes an Axum router serving OAuth 2.0 Protected Resource Metadata (RFC 9728), live OpenAPI 3.1.0 projection from `DiscoveryEnvelope`, ETag-cached surface discovery, idempotent command execution, causal-token-aware queries and resource lookups, and coalesced tenant-isolated SSE event streams with RFC 9457 `application/problem+json` error handling.

## Interface
- Surface identity (`lib.rs`):
  - `surface_id() -> &'static str` (returns `"http"`)
  - `http_status_for_error(err: &ProblemDetails) -> u16`
  - `accepts_envelope(env: &SurfaceEnvelope) -> bool`
- OpenAPI 3.1.0 projection (`pub mod openapi`, `openapi.rs`, items re-exported at crate root):
  - `op_args_to_json_schema(op: &DiscoveredOperation, catalog: &TypeCatalog, exclude_idempotency_key: bool) -> Value`
  - `project_openapi_3_1(envelope: &DiscoveryEnvelope, server_url: &str) -> Value`
- Axum router & auth (`pub mod router`, `router.rs`, items re-exported at crate root):
  - `RequestAuthenticator` async trait (`authenticate(&self, headers: &HeaderMap) -> Result<AuthContext, SurfaceError>`)
  - `HttpSurfaceState { backend: Arc<dyn SurfaceBackend>, authenticator: Arc<dyn RequestAuthenticator>, public_base_url: String }`
  - `problem_response(problem: &ProblemDetails, public_base_url: &str) -> Response`
  - `build_http_router(state: HttpSurfaceState) -> Router` mounting:
    - `GET /.well-known/oauth-protected-resource` (unauthenticated)
    - `GET /openapi.json`
    - `GET /v3/surface`
    - `POST /v3/commands/{contract_id}`
    - `GET /v3/queries/{contract_id}`
    - `GET /v3/resources/{contract_id}/{key}`
    - `GET /v3/events/{contract_id}`

## Invariants
- `#![forbid(unsafe_code)]` is enforced at crate root `[lib.rs]`.
- Every route except `GET /.well-known/oauth-protected-resource` authenticates via `RequestAuthenticator::authenticate` before calling `SurfaceBackend` `[router.rs:build_http_router]`.
- `problem_response` emits `application/problem+json`, adds `WWW-Authenticate` for `401`, and adds `Retry-After` from `ProblemDetails::effective_retry_after_secs` `[router.rs:problem_response]`.
- `POST /v3/commands/{contract_id}` requires non-empty `Idempotency-Key` and valid JSON (`400` otherwise) `[router.rs:handle_command]`.
- `POST /v3/commands/{contract_id}` returns `200` on replay, `202` when `is_task == true`, or `201` otherwise, with `X-Pg-Commit-Token` and `X-Pg-Policy-Epoch` `[router.rs:handle_command]`.
- `GET /v3/surface` reads `?surface=` (default `"http"`) and `?tier=` (default `"all"`), returns `ETag`, handles `If-None-Match` (`304`), and emits `X-Pg-Policy-Epoch` `[router.rs:handle_discover_surface]`.
- `GET /v3/queries/{contract_id}` and `GET /v3/resources/{contract_id}/{key}` validate `X-Pg-After-Token` (`400` if invalid) and set `X-Pg-Read-Route`, `X-Pg-Policy-Epoch`, and `X-Pg-Observed-Token` `[router.rs:execute_query_inner]`.
- `GET /v3/events/{contract_id}` parses `Last-Event-ID` via `SseBackfillCursor::parse` (`400` if invalid) and subscribes to policy evictions and events before backfill `[router.rs:handle_events]`.
- Without `Last-Event-ID`, `GET /v3/events/{contract_id}` calls `verify_policy_epoch` `[router.rs:handle_events]`.
- With `Last-Event-ID`, `GET /v3/events/{contract_id}` calls `read_sse_backfill` (max `256` events), deduplicates live deltas by `outbox_seq`, and emits `<tli>:<lsn>:<seq>` SSE `id` frames `[router.rs:MAX_SSE_BACKFILL_EVENTS]`, `[router.rs:handle_events]`, `[router.rs:batch_max_event_id]`.
- `GET /v3/events/{contract_id}` coalesces notifications over 50 ms, filters by `(tenant_id, app_instance_id)` and `contract_id`/`channel`/`"all"`, emits `delta`/`resync`/`revoked`, and keeps alive every 15 s `[router.rs:handle_events]`.
- Wildcard (`nil` UUID) and `TryRecvError::Lagged` policy evictions trigger immediate `event: revoked` termination `[router.rs:poll_http_eviction]`.
- `op_args_to_json_schema` sets `"additionalProperties": false`, emits `#/components/schemas/` `$ref`s (including `T[]` items), and omits `idempotency_key` when `exclude_idempotency_key` is `true` `[openapi.rs:op_args_to_json_schema]`.

## Side Effects
- Calls `RequestAuthenticator::authenticate` on all protected endpoints `[router.rs]`.
- Calls `SurfaceBackend::protected_resource_metadata`, `discover`, `execute_command`, `execute_query`, `subscribe_events`, `subscribe_policy_evictions`, `read_sse_backfill`, and `verify_policy_epoch` `[router.rs]`.
- Spawns long-lived SSE streams with 50 ms event coalescing and 15 s keep-alive timers on `GET /v3/events/{contract_id}` `[router.rs:handle_events]`.

## Verification
- Run: `cargo test -p pgaaf-surface-http`
