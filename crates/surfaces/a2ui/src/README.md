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
  - `A2uiSurfaceState { backend: Arc<dyn SurfaceBackend>, verifier: Arc<dyn BearerTokenVerifier> }`
  - `build_a2ui_router(state: A2uiSurfaceState) -> Router` mounting `GET /v3/a2ui/stream[?schema=<name>]` and `POST /v3/a2ui/action`

## Invariants
- `#![forbid(unsafe_code)]` is enforced at crate root.
- Raw `null` is forbidden in `DataModelOp::Set` payloads (`assert_no_raw_null` rejects it with HTTP `400`); `DataModelOp::DeleteKey` is the sole path that emits `"value": null` for explicit key eviction. Optional fields must use `A2uiOptional<T>`, and `project_records_data_model` recursively converts raw `null` values into `{"is_some": false}`.
- `PortableClientRegex` enforces non-empty patterns of at most `256` Unicode code points with no NUL bytes, balanced delimiters, and no non-RE2 constructs (backreferences, lookarounds, atomic groups, possessive quantifiers, conditionals/recursion).
- `decode_and_validate_action` requires `version == "1.0"`, a non-empty `surfaceId`, a `contract_id` present in `DiscoveryEnvelope::operations` (otherwise `404`), a UUIDv7 `Idempotency-Key` (header takes precedence over envelope field; otherwise `400`), an optional strictly parsed `(TLI, LSN)` `CausalToken`, and a JSON object `args` payload.
- `to_canonical_json` recursively sorts all JSON object keys lexicographically so serialized frames and SHA-256 digests are deterministic regardless of `serde_json` feature unification.
- `project_components` filters operations to `schema == "desk" && primitive == "command"` sorted by `contract_id`; `surface_id_for_schema` maps `"desk"` to `"ledgerdesk-work-item"` and any other schema to `"pgaaf-app-{schema}"`.
- Both `/v3/a2ui/stream` and `/v3/a2ui/action` require a valid `Authorization: Bearer <token>` verified via `BearerTokenVerifier`; error responses use `application/problem+json`.
- `/v3/a2ui/stream` accepts optional `?schema=<name>` (default `"desk"`, returning HTTP `404` when a non-`"desk"` schema has no discovered operations) and optional `X-Pg-After-Token` (`400` if malformed), emits 3 initial `event: a2ui` frames (`createSurface`, `updateComponents`, `updateDataModel`), filters coalesced delta notifications strictly to `(auth.tenant_id, auth.app_instance_id)`, and on `CoalescedEvent::Revoked` emits a `deleteSurface` `a2ui` event followed by a `revoked` SSE event and terminates the stream.

## Side Effects
- Calls `BearerTokenVerifier::verify_bearer_token` on every request to `/v3/a2ui/stream` and `/v3/a2ui/action`.
- Calls `SurfaceBackend::discover`, `SurfaceBackend::execute_query`, `SurfaceBackend::subscribe_events`, and `SurfaceBackend::subscribe_policy_evictions` on `/v3/a2ui/stream` (including re-querying on each matched coalesced delta batch after a 50ms window).
- Calls `SurfaceBackend::discover`, `SurfaceBackend::execute_command`, and (when a default list query exists) `SurfaceBackend::execute_query` on `POST /v3/a2ui/action` (accepting optional `X-Pg-After-Token`, which takes precedence over envelope `causalToken`), returning HTTP `200 OK` with a refreshed `updateDataModel` JSON frame plus `X-Pg-Commit-Token` and `X-Pg-Policy-Epoch` headers.

## Verification
- Run: `cargo test -p pgaaf-surface-a2ui`
