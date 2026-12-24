# Rex Surface Core (`crates/surfaces/rex/src`)

## Overview
Core library for `pgaaf-surface-rex`, implementing Rex terminal integration primitives: OSC 7501 program-status framing, SHA-256 MAC-authenticated OSC 7577 resume frames, deterministic `init.lua` generation from `DiscoveryEnvelope`, and startup secret environment hygiene.

## Interface
- `surface_id() -> &'static str` (returns `"rex"`), `accepts_envelope(env: &SurfaceEnvelope) -> bool`.
- `RexError` (`enum`: `InvalidInput(String)`, `MissingToken`, `InvalidMac`, `InvalidFrame(String)`).
- `osc` module (re-exported at crate root):
  - Constants: `DEFAULT_APP_NAME` (`"pgaaf"`), `OSC_7501_PREFIX`, `OSC_7577_PREFIX`, `OSC_ST` `[osc.rs]`.
  - `RexStatusState` (`Idle`, `Working`, `Blocked`, `Done`, `Error`, `Clear`), `RexStatusKind` (`Auth`, `Permission`, `Question`) `[osc.rs:RexStatusState]`, `[osc.rs:RexStatusKind]`.
  - `Osc7501Frame`: `new`, `idle`, `working`, `conflict`, `revoked`, `blocked_auth`, `done`, `error`, `clear`, `with_kind`, `with_app`, `with_msg`, `encode` `[osc.rs:Osc7501Frame]`.
  - `sanitize_osc_message(input: &str) -> String` `[osc.rs:sanitize_osc_message]`.
  - `Osc7577ResumePayload` (`cwd`, `argv`, `intent`, optional `schema`, optional `last_event_id`) `[osc.rs:Osc7577ResumePayload]`.
  - `compute_osc7577_mac`, `constant_time_eq`, `encode_osc7577_frame`, `verify_osc7577_frame`, `encode_osc7577_resume`, `verify_osc7577_resume` `[osc.rs]`.
- `lua` module (re-exported at crate root):
  - `escape_lua_string(raw: &str) -> String` `[lua.rs:escape_lua_string]`.
  - `emit_lua(envelope: &DiscoveryEnvelope) -> Result<String, RexError>` (emits `contracts` and `live_pane` tables) `[lua.rs:emit_lua]`, `[lua.rs:write_live_pane_table]`.
  - `emit_lua_sha256(envelope: &DiscoveryEnvelope) -> Result<(String, String), RexError>` `[lua.rs:emit_lua_sha256]`.
- `hygiene` module (re-exported at crate root):
  - Constants: `OSC7577_TOKEN_ENV`, `PGAAF_OAUTH_BEARER_ENV`, `PGPASSWORD_ENV`, `SCRUBBED_ENV_VARS`.
  - `RexSecretHygiene`: `capture_and_scrub`, `from_parts`, `osc7577_token`, `oauth_bearer`, `sanitized_command`.

## Invariants
- Crate-level `#![deny(unsafe_code)]` with a single scoped `#[allow(unsafe_code)]` on `hygiene::scrub_process_env` for `std::env::remove_var`.
- `RexSecretHygiene::capture_and_scrub()` MUST be called synchronously at single-threaded process startup before spawning Tokio or any background threads. Captured secrets are stored in `zeroize::Zeroizing<String>` and redacted as `"<redacted>"` in `Debug` output.
- `Osc7501Frame::encode` validates `app` as non-empty ASCII `[A-Za-z0-9-_.]` and strips raw ESC (`\x1b`), BEL (`\x07`), and NUL (`\x00`) from `msg` before Base64-encoding.
- OSC 7577 encoding/verification rejects empty tokens with `RexError::MissingToken` and verifies the SHA-256 MAC using `constant_time_eq`.
- `emit_lua` rejects empty `schema_version`, empty `contract_id`, and duplicate `contract_id`s `[lua.rs:emit_lua]`.
- `emit_lua` sorts operations by `contract_id` via `BTreeMap` and emits `live_pane` hooks, states (`conflict`, `done`, `error`, `idle`, `revoked`, `working`), `status_argv`, and `watch_argv` `[lua.rs:emit_lua]`, `[lua.rs:write_live_pane_table]`.
- `escape_lua_string` emits double-quoted Lua literals (never `[[...]]`) with `\n`, `\r`, `\t`, and `\{:03}` escapes for ASCII control chars (`< 0x20`, `0x7F`) `[lua.rs:escape_lua_string]`.
- `Osc7577ResumePayload` omits `schema` and `last_event_id` during JSON serialization when `None` `[osc.rs:Osc7577ResumePayload]`.

## Side Effects
- `RexSecretHygiene::capture_and_scrub` reads `OSC7577_TOKEN` and `PGAAF_OAUTH_BEARER` from process environment and mutates the process environment by removing `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and `PGPASSWORD`.
- `RexSecretHygiene::sanitized_command` constructs a `std::process::Command` with `.env_remove(...)` applied to all three scrubbed variables.

## Verification
- Run: `cargo test -p pgaaf-surface-rex`
