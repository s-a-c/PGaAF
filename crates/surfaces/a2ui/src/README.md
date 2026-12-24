# pgaaf-surface-a2ui (`src`)

## Overview
Implements the Google A2UI v1.0 surface adapter (`pgaaf-surface-a2ui`) for PGaAF. It projects `pgaaf_foundation::DiscoveryEnvelope` catalogs and query results into deterministic, schema-valid A2UI v1.0 `agent_to_renderer` frames (`createSurface`, `updateComponents`, `updateDataModel`, `deleteSurface`, `callRendererFunction`), validates incoming `renderer_to_agent` actions (`userAction`, `callAgentFunction`), enforces A2UI's null-free optional encoding and RE2-safe client regex rules, and exposes an Axum HTTP/SSE router mounted at `/v3/a2ui/stream` and `/v3/a2ui/action`.

## Interface
- Surface identity (`lib.rs`):
  - `surface_id() -> &'static str` (returns `"a2ui"`)
  - `accepts_envelope(env: &SurfaceEnvelope) -> bool`
- Wire codec and projections (`codec.rs`, re-exported at crate root):
  - Constants: `A2UI_VERSION` (`"1.0"`), `LEDGERDESK_SURFACE_ID` (`"ledgerdesk-work-item"`), `LEDGERDESK_CATALOG_ID` (`"https://a2ui.org/schemas/v1_0/catalog.json"`)
  - Agent-to-renderer types: `AgentToRendererEnvelope`, `AgentToRendererMessage`, `CreateSurfacePayload`, `UpdateComponentsPayload`, `UpdateDataModelPayload`, `DataModelOp` (`Set`, `DeleteKey`), `DeleteSurfacePayload`, `CallRendererFunctionPayload`, `ComponentNode`, `ComponentType`, `PathBinding`, `StringOrPath`, `CallBinding`, `WorkItemDataModel`
  - Renderer-to-agent types: `RendererToAgentEnvelope`, `RendererToAgentMessage`, `UserActionPayload`, `CallAgentFunctionPayload`, `ValidatedAction`
  - Validation & canonicalization: `parse_uuid_v7_idempotency_key`, `decode_and_validate_action`, `to_canonical_json`, `sha256_hex`, `canonical_json_and_sha256`
  - Projections: `project_create_surface`, `project_components`, `project_work_items_data_model`, `project_delete_surface`, `surface_id_for_schema`, `project_create_surface_for_schema`, `project_components_for_schema`, `project_records_data_model`, `project_delete_surface_for_schema`
- Optional encoding (`optional.rs`, re-exported at crate root):
  - `A2uiOptional<T>` (serializes `Some(v)` as `{"is_some":true,"value":v}` and `None` as `{"is_some":false}`)
  - `assert_no_raw_null(value: &Value) -> Result<(), String>`
- Client regex validation (`regex.rs`, re-exported at crate root):
  - `PORTABLE_CLIENT_REGEX_MAX_CODE_POINTS` (`256`), `PortableClientRegex`, `RegexValidationError`, `validate_portable_client_regex`
- Axum router (`router.rs`, re-exported at crate root):
  - `A2uiSurfaceState { backend: Arc<dyn SurfaceBackend>, verifier: Arc<dyn BearerTokenVerifier> }` `[router.rs:A2uiSurfaceState]`
  - `build_a2ui_router(state: A2uiSurfaceState) -> Router` mounting `GET /v3/a2ui/stream` (`?schema=`, `X-Pg-After-Token`, `Last-Event-ID`) and `POST /v3/a2ui/action` `[router.rs:build_a2ui_router]`

## Invariants
- `#![forbid(unsafe_code)]` is enforced at crate root `[lib.rs]`.
- `DataModelOp::Set` forbids raw `null` via `assert_no_raw_null` and returns HTTP `400` `[codec.rs:AgentToRendererEnvelope::update_data_model]`.
- `DataModelOp::DeleteKey` is the only path that emits `"value": null` for key eviction `[codec.rs:DataModelOp]`.
- Optional fields use `A2uiOptional<T>`. `project_records_data_model` converts raw `null` values into `{"is_some": false}` `[optional.rs:A2uiOptional]`, `[codec.rs:sanitize_no_raw_null]`.
- `PortableClientRegex` accepts non-empty patterns up to `256` code points with no NUL bytes, balanced delimiters, and no non-RE2 constructs `[regex.rs:validate_portable_client_regex]`.
- `decode_and_validate_action` requires `version == "1.0"`, non-empty `surfaceId`, cataloged `contract_id` (`404` otherwise), UUIDv7 `Idempotency-Key` (`400` otherwise), optional `CausalToken`, and object `args` `[codec.rs:decode_and_validate_action]`.
- `to_canonical_json` sorts object keys lexicographically for deterministic JSON output and SHA-256 digests `[codec.rs:to_canonical_json]`.
- `project_components` keeps only `schema == "desk" && primitive == "command"` sorted by `contract_id` `[codec.rs:project_components]`.
- `surface_id_for_schema` maps `"desk"` to `"ledgerdesk-work-item"` and other schemas to `"pgaaf-app-{schema}"` `[codec.rs:surface_id_for_schema]`.
- Both `/v3/a2ui/stream` and `/v3/a2ui/action` require a valid Bearer token and emit `application/problem+json` errors with `Retry-After` when set `[router.rs:authenticate_bearer]`, `[router.rs:problem_response]`.
- `/v3/a2ui/stream` validates `?schema=` (default `"desk"`, `404` if undiscovered), `X-Pg-After-Token` (`400` if invalid), and `Last-Event-ID` (`400` if invalid) `[router.rs:parse_a2ui_stream_inputs]`, `[router.rs:handle_a2ui_stream]`.
- `/v3/a2ui/stream` subscribes to policy evictions and events before backfill, discovery, or initial queries `[router.rs:handle_a2ui_stream]`.
- Without `Last-Event-ID`, `/v3/a2ui/stream` calls `verify_policy_epoch` and emits `createSurface`, `updateComponents`, and `updateDataModel` frames `[router.rs:handle_a2ui_stream]`, `[router.rs:prepare_a2ui_bootstrap_frames]`.
- With `Last-Event-ID`, `/v3/a2ui/stream` calls `read_sse_backfill` (max `256` events), deduplicates live deltas by `outbox_seq`, and emits `<tli>:<lsn>:<seq>` SSE `id` frames `[router.rs:MAX_SSE_BACKFILL_EVENTS]`, `[router.rs:prepare_a2ui_backfill_frame]`, `[router.rs:batch_max_event_id]`.
- On `resync_required` or `CoalescedEvent::Resync`, `/v3/a2ui/stream` emits `event: resync` `[router.rs:prepare_a2ui_bootstrap_frames]`, `[router.rs:next_a2ui_stream_event]`.
- On matching, wildcard (`nil` UUID), or lagged policy eviction, `/v3/a2ui/stream` emits `deleteSurface`, emits `event: revoked`, and closes `[router.rs:poll_a2ui_eviction]`, `[router.rs:build_a2ui_revocation_events]`.

## Side Effects
- Calls `BearerTokenVerifier::verify_bearer_token` on every request to `/v3/a2ui/stream` and `/v3/a2ui/action` `[router.rs:authenticate_bearer]`.
- `/v3/a2ui/stream` calls `subscribe_policy_evictions`, `subscribe_events`, `read_sse_backfill` or `verify_policy_epoch`, `discover`, and `execute_query` (again per matched 50 ms coalesced delta batch) `[router.rs:handle_a2ui_stream]`, `[router.rs:render_a2ui_delta_event]`.
- `POST /v3/a2ui/action` calls `discover`, `execute_command`, and (when a list query exists) `execute_query`, returning `updateDataModel` with `X-Pg-Commit-Token` and `X-Pg-Policy-Epoch` `[router.rs:handle_a2ui_action]`.

## Verification
- Run: `cargo test -p pgaaf-surface-a2ui`
