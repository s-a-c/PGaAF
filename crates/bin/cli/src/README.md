# Zero-Driver Surface CLI (`pgaaf-bin-cli/src`)

## Overview
Implements the `pgaaf` v3 zero-driver CLI across `main.rs`, `contract.rs`, `oauth.rs`, and `rex_live.rs`.
It authenticates with OAuth 2.1, caches discovery and Causal Tokens, proxies MCP 2026-07-28 stdio, runs the TUI, and streams RexLivePane status frames.

## Interface
- Global CLI flags [`main.rs:Cli`]: `--gateway` (`PGAAF_GATEWAY_URL`), `--profile`, `--state-dir` (`PGAAF_STATE_DIR`), `--no-keyring`, `--causal-token` (`--after-token`), `--no-causal`, `--output` (`--format` `json|table`), `--rex-osc`.
- `auth` subcommands [`main.rs:AuthAction`]: `login` (`--flow pkce|device|client-credentials`, `--client-id`, `--client-secret` or `PGAAF_OAUTH_CLIENT_SECRET`, `--issuer`, `--auth-url`, `--token-url`, `--device-auth-url`, `--scope`), `logout`, `status`.
- `config` subcommands [`main.rs:ConfigAction`]: `set <key> <value>`, `get <key>`, `list`, `use <profile>`.
- `surface` subcommands [`main.rs:SurfaceAction`]: `inspect [--tier]`, `refresh [--tier]`.
- `run` command [`main.rs:Commands::Run`]: invokes `<contract_id>` with `--arg k=v`, `--json`, `--idempotency-key`, and `--resource-key`.
- `mcp serve [--stdio]` [`main.rs:McpAction`]: proxies JSON-RPC 2.0 lines over stdio to `/v3/mcp`.
- `tui [--smoke] [--title ...] [--schema ...]` [`main.rs:Commands::Tui`]: starts the Ratatui TUI or runs headless smoke verification.
- `rex` subcommands [`main.rs:RexAction`]: `emit-lua [--surface-json <path>]`, `watch [--schema] [--contract] [--last-event-id] [--smoke]`, `status [--schema]`.
- Dynamic subcommands [`main.rs:parse_cli_with_surface`]: loads `<schema> <operation>` commands from `<state_dir>/surface.json` via `augment_with_dynamic_subcommands`.
- OAuth API [`oauth.rs`]: `KeyringTokenStore`, `OAuthEndpoints`, `discover_oauth_endpoints`, `run_pkce_login`, `run_device_login`, `run_client_credentials_login`, `run_refresh_token_grant`.
- Contract helpers [`contract.rs`]: `refresh_surface_cache`, `run_contract`, `handle_json_response`, `handle_problem_response`.
- Rex live helpers [`rex_live.rs`]: `rex_cursor_path`, `read_rex_cursor`, `write_rex_cursor_atomic`, `delta_matches_schema`, `handle_rex_status`, `handle_rex_watch`.

## Invariants
- `main.rs`, `oauth.rs`, and `rex_live.rs` enforce `#![forbid(unsafe_code)]`, while `contract.rs` omits that crate-level attribute [`contract.rs`].
- `RexSecretHygiene::capture_and_scrub` scrubs secret env vars single-threaded before Tokio runtime construction [`main.rs:main`].
- `KeyringTokenStore` stores credentials under OS keychain service `"pgaaf"`, and `--no-keyring` selects `MemoryTokenStore` [`oauth.rs:KEYRING_SERVICE`, `main.rs:async_main`].
- Automatic token refresh runs when stored credentials expire within 30 seconds and include a `refresh_token` [`main.rs:maybe_refresh_stored_credentials`].
- Dynamic dispatch retries once after refreshing `surface.json` on `HTTP_404`, `not_found`, `not-found`, `policy`, or `P0004` errors [`main.rs:is_stale_surface_error`].
- `run_contract` fetches `/v3/surface?surface=cli&tier=all` live on each invocation before executing commands or queries [`contract.rs:discover_cli_envelope`].
- Commands always send `Idempotency-Key` as the caller value or a generated UUIDv7 [`contract.rs:execute_command_contract`].
- Queries send `X-Pg-After-Token` unless `--no-causal` is set, and save `X-Pg-Commit-Token` or `X-Pg-Observed-Token` to `causal.json` [`contract.rs:execute_query_contract`, `contract.rs:handle_json_response_with_code`].
- `mcp serve` executes each stdin JSON-RPC line concurrently in a `JoinSet` while preserving `Mcp-Session-Id` [`main.rs:handle_mcp_serve`].
- `effective_rex_profile` selects `"default"` when `PGAAF_OAUTH_BEARER` is set and `--profile` is omitted [`rex_live.rs:effective_rex_profile`].
- `read_rex_cursor` and `handle_rex_watch` validate `SseBackfillCursor` syntax and exit with code 65 on invalid input [`rex_live.rs:read_rex_cursor`, `rex_live.rs:handle_rex_watch`].
- `rex watch --smoke` enforces a 5-second deadline, verifies `SCRUBBED_ENV_VARS` are unset, and prints `PGAAF_REX_SMOKE_OK` [`rex_live.rs:finalize_rex_watch_smoke`].
- `rex watch` exits 77 on stale Principal Policy Epoch outside smoke mode, and 70 in smoke mode [`rex_live.rs:handle_rex_watch_message`].

## Side Effects
- Sends HTTP(S) requests to gateway endpoints (`/v3/surface`, `/v3/commands/*`, `/v3/queries/*`, `/v3/resources/*`, `/v3/mcp`, `/v3/events/*`) and OAuth endpoints [`contract.rs`, `oauth.rs`, `rex_live.rs`].
- Binds a loopback TCP listener on `127.0.0.1:0` with a 300-second timeout during PKCE login [`oauth.rs:run_pkce_login`].
- Reads and writes `<state_dir>/config.json`, `surface.json`, `causal.json`, and atomically replaced `rex_cursor_<profile>_<schema>.json` [`main.rs:async_main`, `rex_live.rs:write_rex_cursor_atomic`].
- Writes JSON or table output to stdout, errors to stderr, and OSC 7501 or MAC-signed OSC 7577 frames to stderr [`main.rs:emit_rex_osc`, `rex_live.rs:emit_osc_stderr`].
- Reads, writes, and deletes OS keychain entries via `keyring` unless `--no-keyring` is set [`oauth.rs:KeyringTokenStore`].

## Verification
- Run: `cargo test -p pgaaf-bin-cli`
- Run workspace fast checks: `./scripts/local-ci.sh --fast`
