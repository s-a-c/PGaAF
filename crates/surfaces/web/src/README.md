# Web Surface Core (`crates/surfaces/web/src`)

## Overview
Server-driven hypermedia web surface (`pgaaf-surface-web`) built with Axum and Maud (`<dialog>`, `<popover>`, `<form>`, and 50 ms coalesced SSE HTML fragment swaps). Provides zero-bundler HTML rendering for both the `desk` LedgerDesk board and generic discovered schemas (`/web/apps/{schema}`), Atelier TOML preview/3VL lint, session cookie bootstrapping with strict CSRF verification, and live policy-epoch revocation over SSE.

## Interface
- `surface_id() -> &'static str` (returns `"web"`), `accepts_envelope(env: &SurfaceEnvelope) -> bool`.
- `WebSurfaceState` (`struct` holding `backend: Arc<dyn SurfaceBackend>` and `verifier: Arc<dyn BearerTokenVerifier>`).
- `build_web_router(state: WebSurfaceState) -> Router` mounting:
  - `GET /web` and `GET /web/` — LedgerDesk Variant A page (accepts `after_token` query param or `X-Pg-After-Token`, or `401` login page) `[router.rs:handle_web_index]`.
  - `GET /web/apps/{schema}` — Generic schema-driven Variant A page (plus Atelier TOML preview when `atelier.list_projects` is discovered) `[router.rs:handle_web_app]`.
  - `POST /web/apps/atelier/preview` — Atelier TOML preview & 3VL lint (`256 KiB` cap, fragment on `X-Requested-With: fetch`) `[router.rs:handle_atelier_preview]`.
  - `POST /web/session` — Verifies Bearer JWT and sets `pgaaf_session` `HttpOnly; SameSite=Lax; Path=/web` cookie `[router.rs:handle_session_bootstrap]`.
  - `POST /web/commands/{contract_id}` — Executes command (optional form `idempotency_key` or UUIDv7), renders `409` `<dialog open id="conflict-dialog">` on `precondition-conflict` for non-JSON requests, or redirects with `X-Pg-Commit-Token` `[router.rs:handle_web_command]`, `[router.rs:render_conflict_page_response]`.
  - `GET /web/events?schema=<schema>` — 50 ms coalesced SSE stream with `Last-Event-ID` backfill emitting `board`/`app`, `state`, `resync`, and terminal `revoked` fragments `[router.rs:handle_web_events]`.
- Auth helpers re-exported at crate root: `SESSION_COOKIE_NAME` (`"pgaaf_session"`), `verify_same_origin(headers: &HeaderMap) -> Result<(), Box<SurfaceError>>` `[auth.rs]`.
- View exports re-exported at crate root: `INLINE_JS`, `INLINE_SCRIPT_MAX_BYTES` (`2_048`), `WorkItemRow` (`from_json_list`) `[lib.rs]`, `[views.rs]`.
- Module-internal view helpers: `ConflictDialogProps`, `render_conflict_dialog`, `render_variant_a_page_with_conflict`, `render_generic_app_page_with_conflict` `[views.rs]`.

## Invariants
- Enforces `#![forbid(unsafe_code)]` `[lib.rs]`.
- Inline `<script type="module">` (`INLINE_JS`) must stay within `INLINE_SCRIPT_MAX_BYTES` (`2_048`) and handles `resync` via `after_token` navigation or reload `[views.rs:INLINE_JS]`, `[views.rs:INLINE_SCRIPT_MAX_BYTES]`.
- `problem_response` attaches `Retry-After` from `ProblemDetails::effective_retry_after_secs` `[router.rs:problem_response]`.
- Auth prefers `Authorization: Bearer` over `pgaaf_session`. Cookie-authenticated `POST` handlers reject missing/mismatched `Origin`/`Host` with `403` `[auth.rs:extract_token]`, `[auth.rs:verify_same_origin]`.
- `build_session_cookie_header` rejects empty tokens and tokens containing `;`, `\r`, `\n`, or whitespace `[auth.rs:build_session_cookie_header]`.
- Commands other than `desk.create_work_item` and `desk.assign_work_item` coerce form fields via `TypeCatalog::coerce_arg` (default `"text"`) `[router.rs:form_to_command_payload]`.
- `/web/events` validates `Last-Event-ID` (`400` if invalid), subscribes to evictions and events before backfill, and calls `read_sse_backfill` (max `256`) or `verify_policy_epoch` `[router.rs:handle_web_events]`.
- `/web/events` filters deltas by `(tenant_id, app_instance_id)` and `<schema>.`, deduplicates by `outbox_seq`, and emits `<tli>:<lsn>:<seq>` SSE `id` frames `[router.rs:handle_web_events]`, `[router.rs:batch_max_event_id]`.
- `/web/events` races refreshes against matching, wildcard (`nil` UUID), and lagged evictions via `tokio::select! { biased; ... }` and closes on `401`/`403`/`policy-epoch-stale` `[router.rs:poll_pending_eviction]`, `[router.rs:next_matching_eviction]`, `[router.rs:sse_terminal_error_event]`.

## Side Effects
- Calls `BearerTokenVerifier::verify_bearer_token` and `SurfaceBackend` (`discover`, `execute_query`, `execute_command`, `preview_forma_revision`, `subscribe_events`, `subscribe_policy_evictions`, `read_sse_backfill`, `verify_policy_epoch`) `[router.rs]`.
- Sets `pgaaf_session` `Set-Cookie` on `POST /web/session` and `X-Pg-Commit-Token` on successful `POST /web/commands/{contract_id}` redirects `[router.rs]`.
- Streams long-lived SSE connections (`KeepAlive::default()`) with 50 ms coalescing windows `[router.rs:handle_web_events]`.

## Verification
- Run: `cargo test -p pgaaf-surface-web`
