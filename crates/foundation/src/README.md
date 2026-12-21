# pgaaf-foundation (`crates/foundation/src`)

## Overview
Shared surface-layer contract crate (`pgaaf-foundation`) bridging the gateway and all PGaAF surfaces (`http`, `mcp`, `cli`, `web`, `tui`, `desktop-slint`, `a2ui`, `rex`) without pulling PostgreSQL drivers or HTTP server frameworks into leaf surfaces. Defines wire header constants, RFC 9457 `ProblemDetails` and SQLSTATE catalog resolution, `DiscoveryEnvelope` and `TypeCatalog` JSON Schema/argument coercion, the async `SurfaceBackend` and `BearerTokenVerifier` traits, the coalesced SSE/revocation stream (`coalesce_event_stream`), and the optional `http-client` feature (`GatewayHttpClient` + `SseLineParser`).

## Interface
- `lib.rs`:
  - Re-exports from `pgaaf_core_axioms`: `AppInstanceId`, `CausalToken`, `IdempotencyKey`, `LsnError`, `PgLsn`, `PgTstzRange`, `PrincipalId`, `ReadRoute`, `Sha256Digest`, `TenantId`, `Uuid`.
  - Wire header constants: `COMMIT_TOKEN_HEADER`, `AFTER_TOKEN_HEADER`, `OBSERVED_TOKEN_HEADER`, `IDEMPOTENCY_KEY_HEADER`, `MCP_SESSION_ID_HEADER`, `POLICY_EPOCH_HEADER`, `READ_ROUTE_HEADER`.
  - Envelopes & errors: `SurfaceEnvelope`, `ProblemDetails`, `ErrorCatalogEntry`, `SurfaceError` (`from_problem`, `unauthorized`, `policy_epoch_stale`, `forbidden`, `bad_request`, `not_found`), `fallback_redacted_error`, `resolve_sqlstate`.
  - Discovery & type catalog: `OperationArgSpec`, `TypeCatalogEntry`, `TypeCatalog` (`new`, `is_empty`, `contains`, `get`, `insert`, `enum_labels`, `to_json_schema`, `defs_for_operations`, `coerce_arg`), `DiscoveredOperation`, `DiscoveryEnvelope` (`default_list_query`, `discovered_schemas`).
  - Surface helpers: `sse_payload_matches_schema`, `json_to_generic_table`, `parse_causal_token_header`, `format_causal_token_header`, `estimate_mcp_tokens`.
  - Backend & auth DTOs/traits: `AuthContext`, `CommandRequest`, `CommandResponse`, `QueryRequest`, `QueryResponse`, `EventNotification`, `FormaPreviewRequest`, `FormaPreviewResult`, `SurfaceBackend` (`discover`, `execute_command`, `execute_query`, `subscribe_events`, `subscribe_policy_evictions`, `protected_resource_metadata`, `preview_forma_revision`), `BearerTokenVerifier`.
  - Coalesced SSE stream: `CoalescedEvent` (`Delta`, `Revoked`), `coalesce_event_stream(principal_id, initial_policy_epoch, events, evictions, window)`.
- `gateway_client.rs`:
  - `DEFAULT_SSE_CONTRACT_ID` (`"all"`), `RawQueryResult`, `CommandCallResult`, `HttpError` (`is_policy_epoch_stale`, `format_status_prefixed`), `SseMessage` (`Delta`, `Revoked`, `Disconnected`), `SseLineParser` (`with_default_event_type`, `push_chunk`, `finish`).
  - Feature-gated (`#[cfg(feature = "http-client")]`): `GatewayHttpClient` (`new`, `base_url`, `discover`, `execute_query_raw`, `execute_command_raw`, `subscribe_events`).

## Invariants
- `#![forbid(unsafe_code)]` forbids `unsafe` Rust crate-wide.
- Zero PostgreSQL driver dependencies and zero web-server framework dependencies; `reqwest` and `uuid/v7` are strictly optional behind `feature = "http-client"`.
- `resolve_sqlstate` fails closed to `fallback_redacted_error` (HTTP 500, CLI exit 70, `urn:pgaaf:error:internal`) whenever a SQLSTATE is absent from `runtime.error_catalog`.
- `parse_causal_token_header` requires `<timeline_id>:<HEX>/<HEX>` with `timeline_id >= 1` and a valid `PgLsn`.
- `TypeCatalog::coerce_arg` fails closed with `SurfaceError::bad_request` on invalid enum labels, digests, ranges, JSONB payloads, or primitive parses.
- `coalesce_event_stream` uses `tokio::select! { biased; ... }` so any eviction for `principal_id` with `new_epoch > initial_policy_epoch` immediately short-circuits pending coalescing timers, drops buffered deltas, yields `CoalescedEvent::Revoked`, and terminates the stream.
- `GatewayHttpClient::subscribe_events` awaits HTTP response headers before returning, emits `SseMessage::Revoked` on HTTP 409, and stops streaming immediately upon receiving a `Revoked` frame.

## Side Effects
- Pure in-memory operations by default, except `coalesce_event_stream` which uses Tokio broadcast channels and timers.
- Under `feature = "http-client"`, `GatewayHttpClient` performs outbound HTTP/HTTPS requests (`GET /v3/surface`, `GET /v3/queries/{id}`, `POST /v3/commands/{id}` with generated UUIDv7 `Idempotency-Key`, `GET /v3/events/{id}`) and spawns a background Tokio task to stream SSE frames.

## Verification
- Run: `cargo test -p pgaaf-foundation`
