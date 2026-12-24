# TUI Surface Core (`crates/surfaces/tui/src`)

## Overview
Core library for `pgaaf-surface-tui`, implementing the Ratatui + Crossterm terminal UI surface for PGaAF. Provides an async HTTP/SSE gateway client (`TuiClient`), a headless `--smoke` harness (`run_smoke`), an interactive alternate-screen event loop (`run_interactive`), pure backend-independent state and rendering for both the `desk` work-item view (`render`) and generic discovered schemas (`render_generic_app`), and a capability-gated command prompt (`CommandPromptState`).

## Interface
- `surface_id() -> &'static str` (returns `"tui"`), `accepts_envelope(env: &SurfaceEnvelope) -> bool`.
- `client` module (re-exported at crate root):
  - `TuiConfig` (`gateway_url`, `bearer_token`, `initial_causal_token`, `smoke_title`, `sse_contract_id`, `schema`) `[client.rs:TuiConfig]`.
  - `TuiClient` (aliased as `GatewayClient`): `new`, `discover`, `list_work_items`, `execute_query_raw`, `execute_query_http`, `execute_command_raw`, `execute_command_raw_with_idempotency_key`, `create_work_item`, `assign_work_item`, `subscribe_events`, `subscribe_events_with_cursor` `[client.rs:TuiClient]`.
  - `SseRefreshDecision` (`Refresh`, `Skip`), `sse_refresh_decision(payload: &Value, active_schema: &str) -> SseRefreshDecision` `[client.rs:sse_refresh_decision]`.
  - `next_schema(schemas: &[String], active: &str, reverse: bool) -> Option<String>` `[client.rs:next_schema]`.
  - `apply_tui_http_error(state: &mut TuiState, err: &HttpError, command_ctx: Option<(&str, &Value)>)` `[client.rs:apply_tui_http_error]`.
  - `apply_sse_state_update(state: &mut TuiState, msg: &SseMessage) -> bool` `[client.rs:apply_sse_state_update]`.
  - `WorkItemListResult`, `SmokeReport` `[client.rs]`.
  - `run_smoke(config: TuiConfig) -> Result<SmokeReport, String>` `[client.rs:run_smoke]`.
  - `run_interactive(config: TuiConfig) -> Result<(), String>` `[client.rs:run_interactive]`.
  - Re-exports from `pgaaf_foundation`: `CommandCallResult`, `ConflictContext`, `DEFAULT_SSE_CONTRACT_ID`, `HttpError`, `RawQueryResult`, `SseMessage` (crate root), and `SseLineParser` (`client` module) `[lib.rs]`, `[client.rs]`.
- `ui` module (re-exported at crate root):
  - `SseStatus` (`Connected`, `Reconnecting`, `Revoked`) `[ui.rs:SseStatus]`.
  - `WorkItemRow`, `GenericAppView` (`from_json_array`, `apply_envelope`, `select_next`, `select_prev`, `clamp_selection`) `[ui.rs]`.
  - `ConflictAction` (`Continue`, `Reload`, `Reapply { contract_id, payload }`, `Cancel`), `ConflictModalState` (`new`, `can_reapply`, `reapply_payload`, `server_head_summary`, `handle_key`) `[ui.rs:ConflictModalState]`.
  - `PromptAction` (`Continue`, `Cancel`, `Submit { contract_id, payload }`), `CommandPromptState` (`SelectCommand`, `InputArgs`, `set_error`, `handle_key`) `[ui.rs:CommandPromptState]`.
  - `TuiState` (fields include `last_event_id` and `conflict_modal`. Methods: `new`, `open_conflict_modal`, `close_conflict_modal`, `authorized_commands`, `open_command_prompt`, `select_next`, `select_prev`, `clamp_selection`, `selected_item`, `apply_revocation`) `[ui.rs:TuiState]`.
  - `render`, `render_generic_app`, `render_command_prompt`, `render_conflict_modal` `[ui.rs]`.

## Invariants
- Enforces `#![forbid(unsafe_code)]` `[lib.rs]`.
- Uses zero direct PostgreSQL drivers. All gateway I/O uses `pgaaf_foundation::GatewayHttpClient` `[client.rs:TuiClient]`.
- `render` and `render_generic_app` compute wrapped bar heights from `frame.area().width` to avoid clipping at 60x20 `[ui.rs:render]`, `[ui.rs:render_generic_app]`.
- `TuiState::open_command_prompt` is a no-op without authorized commands, omits `idempotency_key`, coerces inputs via `TypeCatalog::coerce_arg`, and captures keys while open `[ui.rs:CommandPromptState::handle_key]`.
- `apply_tui_http_error` maps `policy-epoch-stale` to revocation and `precondition-conflict` to `conflict_modal` (never revocation) `[client.rs:apply_tui_http_error]`.
- `ConflictModalState::can_reapply` requires `server_head` and `expected_ledger_seq`. Reapply mints a fresh UUIDv7 `Idempotency-Key` via `execute_command_raw` `[ui.rs:ConflictModalState::can_reapply]`, `[client.rs:handle_conflict_key_event]`.
- `apply_revocation` sets `SseStatus::Revoked` and clears `conflict_modal` `[ui.rs:TuiState::apply_revocation]`.
- `handle_sse_message` skips `Delta` refreshes while `command_prompt` or `conflict_modal` is open, commits `last_event_id` after refresh, and reconnects with `sse_reconnect_backoff` `[client.rs:handle_sse_message]`, `[client.rs:try_reconnect_sse]`.
- `run_smoke` ignores `SseMessage::Resync` while waiting for `Delta`, and fails on `Revoked` or `Disconnected` `[client.rs:run_smoke]`.
- `run_interactive` uses RAII `TerminalGuard` (`Drop`) to disable raw mode and exit the alternate screen `[client.rs:TerminalGuard]`.

## Side Effects
- `TuiClient` sends async HTTP requests and opens SSE streams via `subscribe_events_with_cursor` (`Last-Event-ID`), spawning a Tokio task per stream `[client.rs:TuiClient]`.
- `run_smoke` prints `SmokeReport` JSON (`PGAAF_TUI_SMOKE_OK`) to stdout and creates a `desk` work item when `active_schema == "desk"` `[client.rs:run_smoke]`.
- `run_interactive` enables raw mode, enters the alternate screen, draws via `CrosstermBackend`, and spawns blocking event-poll tasks `[client.rs:run_interactive]`.

## Verification
- Run: `cargo test -p pgaaf-surface-tui`
