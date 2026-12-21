# Rex Surface Core (`crates/surfaces/rex/src`)

## Overview
Core library for `pgaaf-surface-rex`, implementing Rex terminal integration primitives: OSC 7501 program-status framing, SHA-256 MAC-authenticated OSC 7577 resume frames, deterministic `init.lua` generation from `DiscoveryEnvelope`, and startup secret environment hygiene.

## Interface
- `surface_id() -> &'static str` (returns `"rex"`), `accepts_envelope(env: &SurfaceEnvelope) -> bool`.
- `RexError` (`enum`: `InvalidInput(String)`, `MissingToken`, `InvalidMac`, `InvalidFrame(String)`).
- `osc` module (re-exported at crate root):
  - Constants: `DEFAULT_APP_NAME` (`"pgaaf"`), `OSC_7501_PREFIX`, `OSC_7577_PREFIX`, `OSC_ST`.
  - `RexStatusState` (`Working`, `Blocked`, `Done`, `Error`, `Clear`), `RexStatusKind` (`Auth`, `Permission`, `Question`).
  - `Osc7501Frame`: `new`, `working`, `blocked_auth`, `done`, `error`, `clear`, `with_kind`, `with_app`, `with_msg`, `encode`.
  - `sanitize_osc_message(input: &str) -> String`.
  - `Osc7577ResumePayload` (`cwd`, `argv`, `intent`), `compute_osc7577_mac`, `constant_time_eq`, `encode_osc7577_frame`, `verify_osc7577_frame`, `encode_osc7577_resume`, `verify_osc7577_resume`.
- `lua` module (re-exported at crate root):
  - `escape_lua_string(raw: &str) -> String`.
  - `emit_lua(envelope: &DiscoveryEnvelope) -> Result<String, RexError>`.
  - `emit_lua_sha256(envelope: &DiscoveryEnvelope) -> Result<(String, String), RexError>`.
- `hygiene` module (re-exported at crate root):
  - Constants: `OSC7577_TOKEN_ENV`, `PGAAF_OAUTH_BEARER_ENV`, `PGPASSWORD_ENV`, `SCRUBBED_ENV_VARS`.
  - `RexSecretHygiene`: `capture_and_scrub`, `from_parts`, `osc7577_token`, `oauth_bearer`, `sanitized_command`.

## Invariants
- Crate-level `#![deny(unsafe_code)]` with a single scoped `#[allow(unsafe_code)]` on `hygiene::scrub_process_env` for `std::env::remove_var`.
- `RexSecretHygiene::capture_and_scrub()` MUST be called synchronously at single-threaded process startup before spawning Tokio or any background threads; captured secrets are stored in `zeroize::Zeroizing<String>` and redacted as `"<redacted>"` in `Debug` output.
- `Osc7501Frame::encode` validates `app` as non-empty ASCII `[A-Za-z0-9-_.]` and strips raw ESC (`\x1b`), BEL (`\x07`), and NUL (`\x00`) from `msg` before Base64-encoding.
- OSC 7577 encoding/verification rejects empty tokens with `RexError::MissingToken` and verifies the SHA-256 MAC using `constant_time_eq`.
- `emit_lua` rejects empty `schema_version`, empty `contract_id`, and duplicate `contract_id`s; sorts operations lexicographically by `contract_id` via `BTreeMap` for byte-identical determinism; and escapes all strings into double-quoted Lua literals (never `[[...]]`) using `\n`, `\r`, `\t` for newline/CR/tab and 3-digit decimal escapes (`\{:03}`) for all other ASCII control chars (`< 0x20`, `0x7F`).

## Side Effects
- `RexSecretHygiene::capture_and_scrub` reads `OSC7577_TOKEN` and `PGAAF_OAUTH_BEARER` from process environment and mutates the process environment by removing `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and `PGPASSWORD`.
- `RexSecretHygiene::sanitized_command` constructs a `std::process::Command` with `.env_remove(...)` applied to all three scrubbed variables.

## Verification
- Run: `cargo test -p pgaaf-surface-rex`
