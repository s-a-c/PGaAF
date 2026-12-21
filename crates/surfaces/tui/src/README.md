# TUI Surface Core (`crates/surfaces/tui/src`)

## Overview
Core library for `pgaaf-surface-tui`, implementing the Ratatui + Crossterm terminal UI surface for PGaAF. Provides an async HTTP/SSE gateway client (`TuiClient`), a headless `--smoke` harness (`run_smoke`), an interactive alternate-screen event loop (`run_interactive`), pure backend-independent state and rendering for both the `desk` work-item view (`render`) and generic discovered schemas (`render_generic_app`), and a capability-gated command prompt (`CommandPromptState`).

## Interface
- `surface_id() -> &'static str` (returns `"tui"`), `accepts_envelope(env: &SurfaceEnvelope) -> bool`.
- `client` module (re-exported at crate root):
  - `TuiConfig` (`gateway_url`, `bearer_token`, `initial_causal_token`, `smoke_title`, `sse_contract_id`, `schema`).
  - `TuiClient` (aliased as `GatewayClient`): `new`, `discover`, `list_work_items`, `execute_query_raw`, `execute_command_raw`, `create_work_item`, `assign_work_item`, `subscribe_events`.
  - `SseRefreshDecision` (`Refresh`, `Skip`), `sse_refresh_decision(payload: &Value, active_schema: &str) -> SseRefreshDecision`.
  - `next_schema(schemas: &[String], active: &str, reverse: bool) -> Option<String>`.
  - `WorkItemListResult`, `SmokeReport`.
  - `run_smoke(config: TuiConfig) -> Result<SmokeReport, String>`.
  - `run_interactive(config: TuiConfig) -> Result<(), String>`.
  - Re-exports from `pgaaf_foundation`: `CommandCallResult`, `DEFAULT_SSE_CONTRACT_ID`, `RawQueryResult`, `SseMessage` (re-exported at crate root), and `SseLineParser` (in `client` module only).
- `ui` module (re-exported at crate root):
  - `SseStatus` (`Connected`, `Reconnecting`, `Revoked`).
  - `WorkItemRow`, `GenericAppView` (`from_json_array`, `apply_envelope`, `select_next`, `select_prev`, `clamp_selection`).
  - `PromptAction` (`Continue`, `Cancel`, `Submit { contract_id, payload }`), `CommandPromptState` (`SelectCommand`, `InputArgs`; `set_error`, `handle_key`).
  - `TuiState` (`new`, `authorized_commands`, `open_command_prompt`, `select_next`, `select_prev`, `clamp_selection`, `selected_item`, `apply_revocation`).
  - `render(frame: &mut Frame, state: &mut TuiState)`, `render_generic_app(frame: &mut Frame, state: &TuiState, view: &mut GenericAppView)`, `render_command_prompt(frame: &mut Frame, prompt: &CommandPromptState, area: Rect)`.

## Invariants
- Enforces `#![forbid(unsafe_code)]`.
- Zero direct PostgreSQL drivers; all gateway I/O uses `pgaaf_foundation::GatewayHttpClient` over HTTP/SSE with OAuth 2.1 Bearer auth.
- `render` and `render_generic_app` dynamically compute wrapped header, revocation banner, and footer row heights from `frame.area().width` so narrow terminals (e.g., 60x20) never clip status tokens or key hints.
- Command prompt (`[c]`) is capability-gated: `TuiState::open_command_prompt` is a no-op when the active schema has no authorized commands, omits `idempotency_key` from argument prompts, coerces non-empty inputs via `TypeCatalog::coerce_arg`, and captures all keys (including `q`/`r`) while open so global shortcuts do not fire.
- SSE `Delta` frames skip active-schema refreshes while `command_prompt` is open or when `sse_refresh_decision` returns `Skip`; policy-epoch staleness (`HTTP 409`) or SSE `Revoked` transitions `sse_status` to `SseStatus::Revoked` and displays the revocation banner.
- `run_interactive` uses an RAII `TerminalGuard` (`Drop`) to restore terminal raw mode and leave the alternate screen on any exit path.

## Side Effects
- `TuiClient` performs async HTTP requests (`GET /v3/surface?surface=tui&tier=all`, `GET /v3/queries/{contract_id}`, `POST /v3/commands/{contract_id}`) and opens SSE streams (`GET /v3/events/{contract_id}`), spawning a Tokio task per subscription.
- `run_smoke` prints a pretty-formatted JSON `SmokeReport` (with `marker: "PGAAF_TUI_SMOKE_OK"`) to stdout and (when `active_schema == "desk"`) creates a work item via `desk.create_work_item`.
- `run_interactive` enables terminal raw mode, enters the alternate screen, draws to stdout via `CrosstermBackend`, and spawns blocking tasks to poll terminal input events.

## Verification
- Run: `cargo test -p pgaaf-surface-tui`
