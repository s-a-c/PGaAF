# pgaaf-foundation (`crates/foundation/src`)

## Overview
Shared surface-layer contract crate (`pgaaf-foundation`) bridging the gateway and all PGaAF surfaces (`http`, `mcp`, `cli`, `web`, `tui`, `desktop-slint`, `a2ui`, `rex`) without pulling PostgreSQL drivers or HTTP server frameworks into leaf surfaces. Defines wire header constants, RFC 9457 `ProblemDetails` and SQLSTATE catalog resolution, `DiscoveryEnvelope` and `TypeCatalog` JSON Schema/argument coercion, the async `SurfaceBackend` and `BearerTokenVerifier` traits, the coalesced SSE/revocation stream (`coalesce_event_stream`), and the optional `http-client` feature (`GatewayHttpClient` + `SseLineParser`).

## Interface
- `lib.rs`:
  - Re-exports from `pgaaf_core_axioms`: `AppInstanceId`, `CausalToken`, `IdempotencyKey`, `LsnError`, `PgLsn`, `PgTstzRange`, `PrincipalId`, `ReadRoute`, `Sha256Digest`, `TenantId`, `Uuid`.
  - Re-exports from `sse`: `BROADCAST_LAG_SENTINEL`, `EventNotification`, `SseBackfillCursor`, `SseBackfillResult`, `CoalescedEvent`, `coalesce_event_stream`.
  - Wire header constants: `COMMIT_TOKEN_HEADER`, `AFTER_TOKEN_HEADER`, `OBSERVED_TOKEN_HEADER`, `IDEMPOTENCY_KEY_HEADER`, `MCP_SESSION_ID_HEADER`, `POLICY_EPOCH_HEADER`, `LAST_EVENT_ID_HEADER`, `READ_ROUTE_HEADER`.
  - Envelopes & errors: `ConflictContext`, `SurfaceEnvelope`, `ProblemDetails` (`effective_retry_after_secs`), `ErrorCatalogEntry`, `SurfaceError` (`from_problem`, `unauthorized`, `policy_epoch_stale`, `forbidden`, `bad_request`, `not_found`, `service_unavailable`), `fallback_redacted_error`, `resolve_sqlstate`.
  - Discovery & type catalog: `OperationArgSpec`, `TypeCatalogEntry`, `TypeCatalog` (`new`, `is_empty`, `contains`, `get`, `insert`, `enum_labels`, `to_json_schema`, `defs_for_operations`, `coerce_arg`), `DiscoveredOperation`, `DiscoveryEnvelope` (`default_list_query`, `discovered_schemas`).
  - Surface helpers: `sse_payload_matches_schema`, `json_to_generic_table`, `advance_causal_token`, `parse_causal_token_header`, `format_causal_token_header`, `estimate_mcp_tokens`.
  - Backend & auth DTOs/traits: `AuthContext` (with optional `traceparent`), `CommandRequest`, `CommandResponse`, `QueryRequest`, `QueryResponse`, `FormaPreviewRequest`, `FormaPreviewResult`, `SurfaceBackend` (`discover`, `execute_command`, `execute_query`, `subscribe_events`, `subscribe_policy_evictions`, `read_sse_backfill`, `verify_policy_epoch`, `protected_resource_metadata`, `preview_forma_revision`), `BearerTokenVerifier`.
- `sse.rs`:
  - `BROADCAST_LAG_SENTINEL`, `EventNotification` (`lag_sentinel`, `is_lag_sentinel`, `sse_event_id`, optional `outbox_seq`).
  - `SseBackfillCursor` (`parse`, `Display`, `FromStr`), `SseBackfillResult`.
  - `CoalescedEvent` (`Delta`, `Resync`, `Revoked`), `coalesce_event_stream(principal_id, initial_policy_epoch, events, evictions, window)`.
- `gateway_client.rs`:
  - `DEFAULT_SSE_CONTRACT_ID` (`"all"`), `sse_reconnect_backoff(attempt, jitter_seed)`, `RawQueryResult`, `CommandCallResult`, `HttpError` (`is_policy_epoch_stale`, `is_precondition_conflict`, `is_service_unavailable`, `format_status_prefixed`, optional `retry_after_secs` and `conflict`), `SseMessage` (`Delta` with `event_id`, `Resync`, `Revoked`, `Disconnected`), `SseLineParser` (`with_default_event_type`, `push_chunk`, `finish`).
  - Feature-gated (`#[cfg(feature = "http-client")]`): `GatewayHttpClient` (`new`, `base_url`, `discover`, `execute_query_raw`, `execute_command_raw`, `execute_command_raw_with_idempotency_key`, `subscribe_events`, `subscribe_events_with_cursor`).

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]`, `[sse.rs:#![forbid(unsafe_code)]]`: Forbids `unsafe` Rust crate-wide.
- `[Cargo.toml:dependencies]`: Contains zero PostgreSQL driver or web-server dependencies. `reqwest` and `uuid/v7` load only behind `feature = "http-client"`.
- `[lib.rs:resolve_sqlstate]`: Fails closed to `fallback_redacted_error` (HTTP 500, CLI exit 70, `urn:pgaaf:error:internal`) when a SQLSTATE is absent.
- `[lib.rs:ProblemDetails::effective_retry_after_secs]`: Clamps explicit `retry_after_secs` to at least 1 and defaults HTTP 429 and 503 responses to 1 second.
- `[lib.rs:advance_causal_token]`: Merges `CausalToken` values monotonically so weaker tokens never downgrade a stronger read barrier.
- `[lib.rs:parse_causal_token_header]`: Requires `<timeline_id>:<HEX>/<HEX>` with `timeline_id >= 1` and a valid `PgLsn`.
- `[lib.rs:TypeCatalog::coerce_arg]`: Fails closed with `SurfaceError::bad_request` on invalid enum labels, digests, ranges, JSONB payloads, or primitive parses.
- `[sse.rs:SseBackfillCursor::parse]`: Requires `<tli>:<lsn>:<seq>` with `timeline_id >= 1`, valid `PgLsn`, and `outbox_seq >= 0`.
- `[sse.rs:coalesce_event_stream]`: Prioritizes evictions via `tokio::select! { biased; ... }` for matching `principal_id` (or nil wildcard) with increasing epoch, emits `CoalescedEvent::Resync` on lag, and stops after `Revoked`.
- `[gateway_client.rs:HttpError::is_policy_epoch_stale]`, `[gateway_client.rs:HttpError::is_precondition_conflict]`: Matches HTTP 409 strictly by RFC 9457 `problem_type` URI (`urn:pgaaf:error:policy-epoch-stale` or `urn:pgaaf:error:precondition-conflict`).
- `[gateway_client.rs:GatewayHttpClient::subscribe_events_with_cursor]`: Awaits HTTP response headers before returning, emits `SseMessage::Revoked` on `is_policy_epoch_stale()`, and stops on `Revoked`.

## Side Effects
- `[sse.rs:coalesce_event_stream]`: Uses Tokio broadcast channels and timers in memory. All other default-feature functions are pure in-memory operations.
- `[gateway_client.rs:GatewayHttpClient]`: Under `feature = "http-client"`, sends HTTP/HTTPS requests (`GET /v3/surface`, `GET /v3/queries/{id}`, `POST /v3/commands/{id}`, `GET /v3/events/{id}` with optional `Last-Event-ID`) and spawns a background Tokio SSE reader task.

## Verification
- Run: `cargo test -p pgaaf-foundation`
