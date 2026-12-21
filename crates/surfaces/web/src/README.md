# Web Surface Core (`crates/surfaces/web/src`)

## Overview
Server-driven hypermedia web surface (`pgaaf-surface-web`) built with Axum and Maud (`<dialog>`, `<popover>`, `<form>`, and 50 ms coalesced SSE HTML fragment swaps). Provides zero-bundler HTML rendering for both the `desk` LedgerDesk board and generic discovered schemas (`/web/apps/{schema}`), Atelier TOML preview/3VL lint, session cookie bootstrapping with strict CSRF verification, and live policy-epoch revocation over SSE.

## Interface
- `surface_id() -> &'static str` (returns `"web"`), `accepts_envelope(env: &SurfaceEnvelope) -> bool`.
- `WebSurfaceState` (`struct` holding `backend: Arc<dyn SurfaceBackend>` and `verifier: Arc<dyn BearerTokenVerifier>`).
- `build_web_router(state: WebSurfaceState) -> Router` mounting:
  - `GET /web` and `GET /web/` — LedgerDesk Variant A page (or `401` login page when unauthenticated).
  - `GET /web/apps/{schema}` — Generic schema-driven Variant A page (plus Atelier TOML preview panel when `schema == "atelier"` and `atelier.list_projects` is discovered).
  - `POST /web/apps/atelier/preview` — Atelier TOML preview & 3VL lint (body capped at `256 KiB`; returns HTML fragment when `X-Requested-With: fetch`, else full page).
  - `POST /web/session` — Verifies Bearer JWT from JSON or form body and sets `pgaaf_session` `HttpOnly; SameSite=Lax; Path=/web` cookie (`204 No Content` for JSON, redirect to `/web` for form).
  - `POST /web/commands/{contract_id}` — Executes command via `SurfaceBackend::execute_command` with a generated UUIDv7 `IdempotencyKey`, redirects to `/web` or `/web/apps/{schema}` with `X-Pg-Commit-Token`.
  - `GET /web/events?schema=<schema>` — 50 ms coalesced SSE stream emitting `board`/`app`, `state`, and terminal `revoked` HTML fragments.
- Auth helpers re-exported at crate root: `SESSION_COOKIE_NAME` (`"pgaaf_session"`), `verify_same_origin(headers: &HeaderMap) -> Result<(), Box<SurfaceError>>`.
- View exports re-exported at crate root: `INLINE_JS`, `INLINE_SCRIPT_MAX_BYTES` (`2_048`), `WorkItemRow` (`from_json_list`).

## Invariants
- Enforces `#![forbid(unsafe_code)]`.
- Zero JS bundler and zero direct PostgreSQL drivers; inline `<script type="module">` (`INLINE_JS`) must remain within `INLINE_SCRIPT_MAX_BYTES` (2,048 bytes).
- Authentication prefers `Authorization: Bearer <token>` over the `pgaaf_session` cookie; cookie-authenticated `POST` handlers (`/web/commands/{contract_id}`, `/web/apps/atelier/preview`) fail closed with `403 Forbidden` unless `verify_same_origin` confirms `Origin` authority matches `Host` (case-insensitively, rejecting missing/malformed headers).
- `build_session_cookie_header` rejects empty tokens and tokens containing `;`, `\r`, `\n`, or whitespace before setting `HttpOnly; SameSite=Lax; Path=/web`.
- Form submissions to all commands except `desk.create_work_item` and `desk.assign_work_item` (including other `desk.*` commands such as `desk.unassign_work_item`) coerce values using `TypeCatalog::coerce_arg` from discovered `arg_specs` (defaulting unknown fields to `"text"`); `desk.create_work_item` and `desk.assign_work_item` validate required fields and integer bounds directly.
- `/web/events` filters coalesced deltas by `tenant_id`, `app_instance_id`, and `<schema>.` prefix, and races in-flight refreshes (`tokio::select! { biased; ... }`) against policy-epoch evictions so a matching eviction or `401`/`403`/`409` backend error immediately emits a terminal `event: revoked` HTML fragment and closes the stream.

## Side Effects
- Invokes `BearerTokenVerifier::verify_bearer_token` and `SurfaceBackend` (`discover`, `execute_query`, `execute_command`, `preview_forma_revision`, `subscribe_events`, `subscribe_policy_evictions`).
- Sets the `pgaaf_session` `Set-Cookie` header on `POST /web/session` and emits `X-Pg-Commit-Token` on successful `POST /web/commands/{contract_id}` redirects.
- Streams long-lived SSE connections (`KeepAlive::default()`) with 50 ms coalescing windows.

## Verification
- Run: `cargo test -p pgaaf-surface-web`
