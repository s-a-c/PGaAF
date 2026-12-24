# pgaaf-desktop Binary (`crates/surfaces/desktop-slint/src/bin`)

## Overview
Desktop binary entrypoint (`pgaaf-desktop`) for the Slint desktop surface. It bootstraps a multi-threaded Tokio runtime, connects to the PGaAF HTTP/SSE gateway via `DesktopClient`, instantiates `LedgerDeskWindow`, wires all UI callbacks to asynchronous gateway operations, and runs the Slint event loop.

## Interface
- `pgaaf-desktop` binary (`pgaaf-desktop.rs::main() -> Result<(), Box<dyn std::error::Error>>`):
  - Reads `PGAAF_GATEWAY_URL` (default `http://127.0.0.1:8080`) and optional `PGAAF_OAUTH_BEARER` (ignored if blank) `[pgaaf-desktop.rs:main]`.
  - Wires `LedgerDeskWindow` callbacks: `on_refresh_requested`, `on_select_schema`, `on_toggle_command_bar`, `on_run_generic_command`, `on_create_item`, `on_reload_after_conflict`, `on_reapply_conflict`, `on_dismiss_conflict` `[pgaaf-desktop.rs:main]`.
  - Subscribes to `DEFAULT_SSE_CONTRACT_ID` (`"all"`) via `subscribe_events_with_cursor` using `DesktopState::last_event_id` `[pgaaf-desktop.rs:run_sse_loop]`.

## Invariants
- Enforces `#![forbid(unsafe_code)]` `[pgaaf-desktop.rs]`.
- Discards stale schema refresh results if `active_schema` changed mid-flight `[pgaaf-desktop.rs:refresh_active_schema]`.
- Always applies HTTP `401`, `403`, and `policy-epoch-stale` errors immediately `[pgaaf-desktop.rs:refresh_active_schema]`.
- `on_run_generic_command` defaults empty payload input to `{}` and rejects invalid JSON locally `[pgaaf-desktop.rs:main]`.
- `on_run_generic_command` clears `command_payload_json` only when `selected_command` and draft text match submission `[pgaaf-desktop.rs:main]`.
- `on_create_item` trims `title`, ignores empty input, clears `draft_title` on success, and refreshes with `commit_token` `[pgaaf-desktop.rs:main]`.
- `on_reapply_conflict` rebuilds the payload via `PendingConflict::build_reapply_request` and sends a fresh UUIDv7 key via `execute_command_raw_with_idempotency_key` `[pgaaf-desktop.rs:main]`.
- `on_run_generic_command`, `on_create_item`, and `on_reapply_conflict` route failures through `DesktopState::apply_http_error` with command context `[pgaaf-desktop.rs:main]`.
- `handle_desktop_sse_message` refreshes on matching `Delta` or `Resync`, commits cursors only after refresh succeeds, stops on `Revoked`, and reconnects on `Disconnected` or cursor-bearing `Resync` `[pgaaf-desktop.rs:handle_desktop_sse_message]`.
- `run_sse_loop` waits `sse_reconnect_backoff` between reconnects and refreshes cursorless reconnects before continuing `[pgaaf-desktop.rs:run_sse_loop]`, `[pgaaf-desktop.rs:next_desktop_backoff]`.
- Background Tokio tasks marshal UI updates onto the Slint event loop via `slint::Weak::upgrade_in_event_loop` `[pgaaf-desktop.rs:sync_state_async]`.

## Side Effects
- Reads environment variables `PGAAF_GATEWAY_URL` and `PGAAF_OAUTH_BEARER` `[pgaaf-desktop.rs:main]`.
- Spawns a multi-threaded Tokio runtime performing HTTP/SSE calls (`discover`, `execute_query_raw`, `execute_command_raw`, `execute_command_raw_with_idempotency_key`, `subscribe_events_with_cursor`) `[pgaaf-desktop.rs:main]`, `[pgaaf-desktop.rs:run_sse_loop]`.
- Opens and runs a native GUI window via `LedgerDeskWindow::run` `[pgaaf-desktop.rs:main]`.

## Verification
- Run: `cargo test -p pgaaf-surface-desktop-slint`
- GUI lane: `./scripts/local-ci.sh --lane gui-slint`
