# Desktop Slint Core (`crates/surfaces/desktop-slint/src`)

## Overview
Core library for `pgaaf-surface-desktop-slint`, providing the async HTTP/SSE gateway client (`DesktopClient`), pure application state (`DesktopState`), work-item payload parsing, and projection of state into the generated Slint `LedgerDeskWindow` bindings.

## Interface
- `surface_id() -> &'static str` (returns `"desktop-slint"`), `accepts_envelope(env: &SurfaceEnvelope) -> bool`.
- `RefreshOutcome` (`enum`: `WorkItems(WorkItemListResult)`, `Rows(RawQueryResult)`, `NoList`).
- `DesktopState` (`struct` with `Default`):
  - `apply_discovery(&mut self, env: &DiscoveryEnvelope)`
  - `select_schema(&mut self, schema: &str)`
  - `toggle_command_bar(&mut self)`
  - `apply_work_items(&mut self, res: &WorkItemListResult)`
  - `apply_generic_query(&mut self, res: &RawQueryResult)`
  - `apply_refresh(&mut self, outcome: RefreshOutcome)`
  - `sse_matches_active_schema(&self, payload: &Value) -> bool`
  - `apply_command_result(&mut self, res: &CommandCallResult)`
  - `apply_sse_message(&mut self, msg: &SseMessage)`
  - `sync_to_window(&self, window: &LedgerDeskWindow)`
- `client` module (re-exported at crate root):
  - `DesktopClient`: `new`, `base_url`, `discover`, `list_work_items`, `create_work_item`, `execute_query_raw`, `execute_command_raw`, `subscribe_events`.
  - `DesktopWorkItem`, `WorkItemListResult`, `parse_work_item_rows(body: &Value) -> Result<Vec<DesktopWorkItem>, String>`.
  - Re-exports from `pgaaf_foundation`: `CommandCallResult`, `DEFAULT_SSE_CONTRACT_ID`, `HttpError`, `RawQueryResult`, `SseLineParser`, `SseMessage`.
- Slint generated re-exports: `GenericRowView`, `LedgerDeskWindow`, `WorkItemView`.
- Subdirectories:
  - [bin](./bin/README.md) — `pgaaf-desktop` binary entrypoint and Tokio/Slint callback wiring.

## Invariants
- Hand-written code enforces `#![deny(unsafe_code)]` at crate root and `#[forbid(unsafe_code)]` on `client`; `#[allow(unsafe_code)]` is isolated exclusively to the private `slint_generated` module wrapping `slint::include_modules!()`.
- Zero direct PostgreSQL drivers (`A7`); all backend communication flows through `pgaaf_foundation::GatewayHttpClient` using HTTP/SSE and OAuth 2.1 Bearer tokens.
- `DesktopState::recompute_commands` sorts and deduplicates command contract IDs for `active_schema`, automatically hides `show_command_bar` when no commands exist, and `toggle_command_bar` is a no-op when `discovered_commands` is empty.
- `sync_to_window` skips overwriting `discovered_commands` and `selected_command` while `show_command_bar` is open so in-progress user selections and payload drafts are preserved across background refreshes.
- `parse_work_item_rows` accepts arrays, objects containing `items`/`work_items`/`rows`, or `null` (returning empty), and defaults missing fields (`title` -> `"(untitled)"`, `status` -> `"open"`, `priority` -> `2`, `ledger_seq` -> `0`).

## Side Effects
- `DesktopClient` performs asynchronous HTTP requests (`GET /v3/surface?surface=desktop-slint&tier=all`, `GET /v3/queries/{contract_id}`, `POST /v3/commands/{contract_id}`) and opens SSE streams (`GET /v3/events/{contract_id}`), spawning a Tokio background task per subscription.
- `DesktopState::sync_to_window` mutates Slint `LedgerDeskWindow` properties and replaces `VecModel` instances on the UI thread.

## Verification
- Run: `cargo test -p pgaaf-surface-desktop-slint`
