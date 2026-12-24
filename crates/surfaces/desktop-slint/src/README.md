# Desktop Slint Core (`crates/surfaces/desktop-slint/src`)

## Overview
Core library for `pgaaf-surface-desktop-slint`, providing the async HTTP/SSE gateway client (`DesktopClient`), pure application state (`DesktopState`), work-item payload parsing, and projection of state into the generated Slint `LedgerDeskWindow` bindings.

## Interface
- `surface_id() -> &'static str` (returns `"desktop-slint"`), `accepts_envelope(env: &SurfaceEnvelope) -> bool`.
- `RefreshOutcome` (`enum`: `WorkItems(WorkItemListResult)`, `Rows(RawQueryResult)`, `NoList`).
- `PendingConflict` (`can_reapply`, `server_head_summary`, `build_reapply_request`, `to_slint_state`) `[lib.rs:PendingConflict]`.
- `DesktopState` (`struct` with `Default`, fields include `last_event_id` and `pending_conflict`):
  - `apply_discovery(&mut self, env: &DiscoveryEnvelope)`
  - `select_schema(&mut self, schema: &str)`
  - `toggle_command_bar(&mut self)`
  - `apply_work_items(&mut self, res: &WorkItemListResult)`
  - `apply_generic_query(&mut self, res: &RawQueryResult)`
  - `apply_refresh(&mut self, outcome: RefreshOutcome)`
  - `sse_matches_active_schema(&self, payload: &Value) -> bool`
  - `apply_command_result(&mut self, res: &CommandCallResult)`
  - `apply_http_error(&mut self, err: &HttpError, command_ctx: Option<(&str, &Value)>)`
  - `dismiss_conflict(&mut self)`
  - `commit_resync_cursor(&mut self, latest_cursor: Option<String>)`
  - `commit_delta_cursor(&mut self, event_id: Option<String>)`
  - `apply_sse_message(&mut self, msg: &SseMessage)`
  - `sync_to_window(&self, window: &LedgerDeskWindow)` `[lib.rs:DesktopState]`.
- `client` module (re-exported at crate root):
  - `DesktopClient`: `new`, `base_url`, `discover`, `list_work_items`, `create_work_item`, `execute_query_raw`, `execute_command_raw`, `execute_command_raw_with_idempotency_key`, `subscribe_events`, `subscribe_events_with_cursor` `[client.rs:DesktopClient]`.
  - `DesktopWorkItem`, `WorkItemListResult`, `parse_work_item_rows(body: &Value) -> Result<Vec<DesktopWorkItem>, String>` `[client.rs]`.
  - Re-exports from `pgaaf_foundation`: `CommandCallResult`, `ConflictContext`, `DEFAULT_SSE_CONTRACT_ID`, `HttpError`, `RawQueryResult`, `SseLineParser`, `SseMessage`, `sse_reconnect_backoff` `[client.rs]`.
- Slint generated re-exports: `ConflictDialogState`, `GenericRowView`, `LedgerDeskWindow`, `WorkItemView` `[lib.rs:slint_generated]`.
- Subdirectories:
  - [bin](./bin/README.md) — `pgaaf-desktop` binary entrypoint and Tokio/Slint callback wiring.

## Invariants
- Hand-written code enforces `#![deny(unsafe_code)]` at crate root and `#[forbid(unsafe_code)]` on `client` `[lib.rs]`.
- `#[allow(unsafe_code)]` is isolated to the private `slint_generated` module wrapping `slint::include_modules!()` `[lib.rs:slint_generated]`.
- Zero direct PostgreSQL drivers (`A7`). All backend calls flow through `pgaaf_foundation::GatewayHttpClient` `[client.rs:DesktopClient]`.
- `recompute_commands` sorts and deduplicates commands for `active_schema`, and hides `show_command_bar` when empty `[lib.rs:DesktopState::recompute_commands]`.
- `sync_to_window` skips updating `discovered_commands` and `selected_command` while `show_command_bar` is open `[lib.rs:DesktopState::sync_to_window]`.
- `apply_http_error` maps `policy-epoch-stale` to `revoked = true` and `precondition-conflict` to `pending_conflict` (never `revoked = true`) `[lib.rs:DesktopState::apply_http_error]`.
- `PendingConflict::can_reapply` requires `server_head` and `expected_ledger_seq`. `build_reapply_request` sets `actual_ledger_seq` and mints a UUIDv7 key `[lib.rs:PendingConflict]`.
- `apply_sse_message` advances `causal_token` on `Delta` and cursor-bearing `Resync`, and clears `pending_conflict` on `Revoked` `[lib.rs:DesktopState::apply_sse_message]`.
- `parse_work_item_rows` accepts arrays, `items`/`work_items`/`rows` objects, or `null` and supplies field defaults `[client.rs:parse_work_item_rows]`.

## Side Effects
- `DesktopClient` sends async HTTP requests and opens SSE streams via `subscribe_events_with_cursor` (`Last-Event-ID`), spawning one Tokio task per stream `[client.rs:DesktopClient]`.
- `DesktopState::sync_to_window` mutates Slint `LedgerDeskWindow` properties and replaces `VecModel` instances on the UI thread `[lib.rs:DesktopState::sync_to_window]`.

## Verification
- Run: `cargo test -p pgaaf-surface-desktop-slint`
- GUI lane: `./scripts/local-ci.sh --lane gui-slint`
