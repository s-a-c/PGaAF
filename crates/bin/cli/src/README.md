# Zero-Driver Surface CLI (`pgaaf-bin-cli/src`)

## Overview
Binary entrypoint and supporting modules for the `pgaaf` v3 zero-driver CLI (`main.rs`, `contract.rs`, `oauth.rs`). It authenticates via OAuth 2.1, caches surface discovery and causal tokens per profile, dynamically augments Clap subcommands from `surface.json`, invokes `/v3/commands`, `/v3/queries`, and `/v3/resources` endpoints, proxies MCP 2026-07-28 JSON-RPC over stdio to `/v3/mcp`, launches the Ratatui TUI (or `--smoke`), and emits Rex `init.lua` and OSC 7501 status frames.

## Interface
- Binary entrypoint (`main.rs`): `pgaaf` CLI with global flags (`--gateway` / `PGAAF_GATEWAY_URL`, `--profile`, `--state-dir` / `PGAAF_STATE_DIR`, `--no-keyring`, `--causal-token` / `--after-token`, `--no-causal`, `--output` / `--format` [`json | table`], `--rex-osc`).
- Static subcommands (`main.rs`):
  - `auth login [--flow pkce|device|client-credentials] [--client-id ...] [--client-secret ... / PGAAF_OAUTH_CLIENT_SECRET] [--issuer ...] [--auth-url ...] [--token-url ...] [--device-auth-url ...] [--scope ...]` / `auth logout` / `auth status`
  - `config set <key> <value>` / `config get <key>` / `config list` / `config use <profile>`
  - `surface inspect [--tier]` / `surface refresh [--tier]`
  - `run <contract_id> [--arg k=v] [--json ...] [--idempotency-key ...] [--resource-key ...]`
  - `mcp serve [--stdio]`
  - `tui [--smoke] [--title ...] [--schema ...]`
  - `rex emit-lua [--surface-json <path>]`
- Dynamic subcommands (`main.rs`): Nested `<schema> <operation>` subcommands loaded from `<state_dir>/surface.json` via `pgaaf_surface_cli::augment_with_dynamic_subcommands`.
- `oauth.rs` public API: `KeyringTokenStore` (`impl TokenStore`), `OAuthEndpoints`, `discover_oauth_endpoints`, `run_pkce_login`, `run_device_login`, `run_client_credentials_login`, `run_refresh_token_grant`.
- `contract.rs` crate-internal helpers: `refresh_surface_cache`, `run_contract`, `handle_json_response`, `handle_problem_response`.

## Invariants
- `#![forbid(unsafe_code)]` is enforced in `main.rs` and `oauth.rs`.
- Secret hygiene: `RexSecretHygiene::capture_and_scrub()` runs single-threaded in `main()` before building the multi-threaded Tokio runtime.
- `KeyringTokenStore` stores credentials in the OS keychain under service `"pgaaf"` with zero plaintext token files on disk; `--no-keyring` switches to `MemoryTokenStore`.
- Dynamic dispatch retries once after refreshing `surface.json` on 404 (`HTTP_404` / `not_found`) or stale policy epoch (`P0004` / `policy`).
- Command invocations always send `Idempotency-Key` (caller-supplied or generated UUIDv7); query/resource invocations propagate `X-Pg-After-Token` unless `--no-causal` is set, and update the local `causal.json` cache from `X-Pg-Commit-Token` / `X-Pg-Observed-Token`.
- `mcp serve` dispatches each stdin JSON-RPC line concurrently via a `JoinSet` so `tasks/cancel` is never blocked behind long-running `tasks/result` calls, while preserving `Mcp-Session-Id`.
- Automatic token refresh triggers when stored credentials expire within 30 seconds and a `refresh_token` is present.

## Side Effects
- HTTP(S) network requests to the gateway (`/v3/surface`, `/v3/commands/*`, `/v3/queries/*`, `/v3/resources/*`, `/v3/mcp`, `/.well-known/oauth-protected-resource`) and OAuth 2.1 IdP discovery/token/device endpoints.
- Local loopback TCP listener (`127.0.0.1:0`, 300s timeout) during `auth login --flow pkce`.
- Reads/writes `<state_dir>/config.json`, `<state_dir>/surface.json`, and `<state_dir>/causal.json`, plus optional `--input` file or stdin/stdout/stderr (including OSC 7501 escape sequences when `--rex-osc` or `REX_TERM` is set).
- Reads/writes/deletes OS keychain entries via `keyring` unless `--no-keyring` is passed.

## Verification
- Run: `cargo test -p pgaaf-bin-cli`
