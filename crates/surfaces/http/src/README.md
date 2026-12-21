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
- `#![forbid(unsafe_code)]` is enforced at crate root.
- Every route except `GET /.well-known/oauth-protected-resource` authenticates via `RequestAuthenticator::authenticate` before invoking `SurfaceBackend`.
- `problem_response` always emits `application/problem+json` and, for `401 Unauthorized`, attaches `WWW-Authenticate: Bearer resource_metadata="{public_base_url}/.well-known/oauth-protected-resource"`.
- `POST /v3/commands/{contract_id}` requires a non-empty `Idempotency-Key` header and valid JSON body (otherwise `400`); returns `200 OK` on replay, `202 Accepted` when the discovered operation has `is_task == true`, or `201 Created` otherwise, always setting `X-Pg-Commit-Token` and `X-Pg-Policy-Epoch`.
- `GET /v3/surface` accepts optional `?surface=` (default `"http"`) and `?tier=` (default `"all"`) query parameters, computes an `ETag` (`"v{schema_version}-e{policy_epoch}-{surface}-{tier}"`), returns `304 Not Modified` when `If-None-Match` matches, and emits `X-Pg-Policy-Epoch` on both `200` and `304` responses.
- `GET /v3/queries/{contract_id}` and `GET /v3/resources/{contract_id}/{key}` strictly parse optional `X-Pg-After-Token` (rejecting malformed values with `400`) and emit `X-Pg-Read-Route`, `X-Pg-Policy-Epoch`, and (when present) `X-Pg-Observed-Token`.
- `GET /v3/events/{contract_id}` coalesces notifications over a 50ms window, filters events strictly by `(tenant_id, app_instance_id)` and `contract_id` (or `"all"` / `channel`), emits `event: delta` or `event: revoked`, and sends SSE keep-alives every 15 seconds.
- `op_args_to_json_schema` sets `"additionalProperties": false`, emits `$ref` pointers into `#/components/schemas/` for cataloged types (and element types of `T[]`), and omits `idempotency_key` from HTTP command request bodies when `exclude_idempotency_key` is `true`.

## Side Effects
- Calls `RequestAuthenticator::authenticate` on all protected endpoints.
- Calls `SurfaceBackend::protected_resource_metadata`, `discover`, `execute_command`, `execute_query`, `subscribe_events`, and `subscribe_policy_evictions`.
- Spawns long-lived SSE streams with 50ms event coalescing and 15s keep-alive timers on `GET /v3/events/{contract_id}`.

## Verification
- Run: `cargo test -p pgaaf-surface-http`
