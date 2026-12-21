# pgaaf-desktop Binary (`crates/surfaces/desktop-slint/src/bin`)

## Overview
Desktop binary entrypoint (`pgaaf-desktop`) for the Slint desktop surface. It bootstraps a multi-threaded Tokio runtime, connects to the PGaAF HTTP/SSE gateway via `DesktopClient`, instantiates `LedgerDeskWindow`, wires all UI callbacks to asynchronous gateway operations, and runs the Slint event loop.

## Interface
- `pgaaf-desktop` binary (`pgaaf-desktop.rs::main() -> Result<(), Box<dyn std::error::Error>>`):
  - Reads `PGAAF_GATEWAY_URL` (defaults to `http://127.0.0.1:8080`) and optional `PGAAF_OAUTH_BEARER` (ignored if blank).
  - Wires `LedgerDeskWindow` callbacks: `on_refresh_requested`, `on_select_schema`, `on_toggle_command_bar`, `on_run_generic_command`, and `on_create_item`.
  - Subscribes to `DEFAULT_SSE_CONTRACT_ID` (`all`) for live `SseMessage` updates.

## Invariants
- Enforces `#![forbid(unsafe_code)]`.
- Stale schema refresh results are discarded when `active_schema` changed while an in-flight fetch was running, except HTTP `401`/`403` and stale `policy_epoch` errors which always apply immediately to revoke/surface auth state.
- `on_run_generic_command` defaults empty payload input to `{}` and rejects invalid JSON locally without issuing a network request; on success, it clears `command_payload_json` only if the user has not edited `selected_command` or `command_payload_json` while the command was in flight.
- `on_create_item` trims the title and ignores empty submissions; on success, it clears `draft_title` and refreshes the active schema with the returned `commit_token` for read-your-writes consistency.
- SSE `Delta` events trigger an active-schema refresh only when `DesktopState::sse_matches_active_schema` returns `true`; SSE `Revoked` terminates the event-stream loop.
- UI updates from background Tokio tasks are marshaled onto the Slint event loop via `slint::Weak::upgrade_in_event_loop`.

## Side Effects
- Reads environment variables `PGAAF_GATEWAY_URL` and `PGAAF_OAUTH_BEARER`.
- Spawns a multi-threaded Tokio runtime and asynchronous tasks performing HTTP/SSE requests (`discover`, `execute_query_raw`, `execute_command_raw`, `create_work_item`, `subscribe_events`).
- Opens and runs a native GUI window (`LedgerDeskWindow::run`).

## Verification
- Run: `cargo test -p pgaaf-surface-desktop-slint`
