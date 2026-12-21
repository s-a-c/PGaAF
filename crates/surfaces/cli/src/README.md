# pgaaf-surface-cli (`src`)

## Overview
Implements the dynamic CLI surface library (`pgaaf-surface-cli`) for PGaAF. It manages OAuth 2.1 bearer token storage and PKCE `S256` generation, multi-profile non-secret CLI configuration, persistent causal-token caching for read-your-writes across process invocations, discovery-driven `clap::Command` subcommand generation (`<schema> <proc>`), typed CLI argument coercion against `pgaaf_foundation::TypeCatalog`, and JSON/ASCII-table output rendering.

## Interface
- Surface identity & constants (`lib.rs`):
  - `BEARER_ENV_VAR` (`"PGAAF_OAUTH_BEARER"`), `STATIC_RESERVED_SUBCOMMANDS` (`&["auth", "config", "surface", "run", "mcp", "tui", "rex"]`)
  - `surface_id() -> &'static str` (returns `"cli"`)
  - `exit_code_for_error(err: &ProblemDetails) -> i32`
  - `accepts_envelope(env: &SurfaceEnvelope) -> bool`
- Credential & auth helpers (`lib.rs`):
  - `TokenStore` trait (`get`, `set`, `delete`) and `MemoryTokenStore`
  - `StoredCredentials` (`encode`, `decode` with raw-token fallback)
  - `PkceChallenge` (`generate`, `from_verifier`, method `"S256"`)
  - `resolve_bearer_token(store: &dyn TokenStore, profile: &str) -> Result<Option<String>, String>`
  - `scrub_bearer_env_vars`
- Profile configuration & causal cache (`lib.rs`):
  - `ProfileConfig`, `CliConfig` (`load`, `save`, `profile`, `set_field`, `get_field`)
  - `CausalTokenCache` (`load`, `get`, `update`, `save`)
- Dynamic CLI construction & parsing (`lib.rs`):
  - `DynamicInvocation`
  - `augment_with_dynamic_subcommands(root: Command, envelope: &DiscoveryEnvelope, reserved: &[&str]) -> Command`
  - `build_dynamic_cli(envelope: &DiscoveryEnvelope) -> Command`
  - `coerce_arg_value(op: Option<&DiscoveredOperation>, catalog: &TypeCatalog, key: &str, raw: &str) -> Result<Value, SurfaceError>`
  - `extract_dynamic_invocation(matches: &ArgMatches, envelope: &DiscoveryEnvelope) -> Option<DynamicInvocation>`
- Output rendering (`lib.rs`):
  - `OutputFormat` (`Json`, `Table`)
  - `render_output(value: &Value, format: OutputFormat) -> String`

## Invariants
- `#![forbid(unsafe_code)]` is enforced at crate root.
- `resolve_bearer_token` checks `PGAAF_OAUTH_BEARER` (non-empty after trim) before falling back to `TokenStore::get(profile)` decoded via `StoredCredentials::decode`.
- `scrub_bearer_env_vars` strips `PGAAF_OAUTH_BEARER` and any variable prefixed with `PGAAF_SECRET_` or `PGAAF_TOKEN_` before passing environments to child processes.
- `CliConfig` stores only non-secret profile metadata (`gateway_url`, `issuer_url`, `authorization_endpoint`, `token_endpoint`, `device_authorization_endpoint`, `client_id`, `scope`); `set_field` and `get_field` also accept shorthand aliases (`gateway`, `issuer`, `auth_url`, `token_url`, `device_auth_url`) and reject unknown config keys.
- `augment_with_dynamic_subcommands` only registers `command` and `query` primitives and skips any schema listed in `reserved` (e.g. `STATIC_RESERVED_SUBCOMMANDS`) so static bootstrap subcommands cannot be shadowed.
- Dynamic `<proc>` subcommands expose snake_case names with kebab-case visible aliases, register `--input <PATH|->` on every generated `<proc>` (and `--resource-key` when `op.is_resource == true`), exclude `idempotency_key` from generated parameter flags (exposing `--idempotency-key` on commands instead), and fall back to parsing legacy `op.args` strings when `op.arg_specs` is empty.
- `coerce_arg_value` delegates to `TypeCatalog::coerce_arg` when a matching `arg_spec` exists (failing closed with `SurfaceError` on invalid input) and falls back to `serde_json::from_str` or `Value::String` otherwise.
- `CliConfig::save` and `CausalTokenCache::save` persist files atomically via a `.json.tmp` sibling file followed by `fs::rename`.

## Side Effects
- Reads the `PGAAF_OAUTH_BEARER` environment variable in `resolve_bearer_token`.
- Reads and atomically writes JSON files (and creates missing parent directories) in `CliConfig::load`, `CliConfig::save`, `CausalTokenCache::load`, and `CausalTokenCache::save`.
- Acquires an internal `Mutex` in `MemoryTokenStore`.
- Reads 32 OS CSPRNG bytes via `getrandom::fill` for `PkceChallenge::generate`.

## Verification
- Run: `cargo test -p pgaaf-surface-cli`
