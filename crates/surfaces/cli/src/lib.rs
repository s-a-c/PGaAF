#![forbid(unsafe_code)]

pub mod completions;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use clap::{Arg, ArgMatches, Command};
use pgaaf_foundation::CausalToken;
use pgaaf_foundation::{
    DiscoveredOperation, DiscoveryEnvelope, ProblemDetails, SurfaceEnvelope, SurfaceError,
    TypeCatalog, format_causal_token_header, parse_causal_token_header,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

pub const BEARER_ENV_VAR: &str = "PGAAF_OAUTH_BEARER";
pub const STATIC_RESERVED_SUBCOMMANDS: &[&str] = &[
    "auth",
    "config",
    "surface",
    "run",
    "mcp",
    "tui",
    "rex",
    "init",
    "completions",
];

pub fn surface_id() -> &'static str {
    "cli"
}

pub fn exit_code_for_error(err: &ProblemDetails) -> i32 {
    err.cli_exit_code
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}

/// Pluggable OAuth bearer token storage (`0517` q2).
pub trait TokenStore: Send + Sync {
    fn get(&self, profile: &str) -> Result<Option<String>, String>;
    fn set(&self, profile: &str, token: &str) -> Result<(), String>;
    fn delete(&self, profile: &str) -> Result<(), String>;
}

/// Thread-safe in-memory `TokenStore` for deterministic CI and tests.
#[derive(Default)]
pub struct MemoryTokenStore {
    tokens: Mutex<BTreeMap<String, String>>,
}

impl MemoryTokenStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl TokenStore for MemoryTokenStore {
    fn get(&self, profile: &str) -> Result<Option<String>, String> {
        let guard = self.tokens.lock().map_err(|_| "token store poisoned".to_string())?;
        Ok(guard.get(profile).cloned())
    }

    fn set(&self, profile: &str, token: &str) -> Result<(), String> {
        let mut guard = self.tokens.lock().map_err(|_| "token store poisoned".to_string())?;
        guard.insert(profile.to_string(), token.to_string());
        Ok(())
    }

    fn delete(&self, profile: &str) -> Result<(), String> {
        let mut guard = self.tokens.lock().map_err(|_| "token store poisoned".to_string())?;
        guard.remove(profile);
        Ok(())
    }
}

fn default_token_type() -> String {
    "Bearer".to_string()
}

/// Structured OAuth 2.1 credentials stored atomically inside a `TokenStore` (`0544` q1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCredentials {
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default = "default_token_type")]
    pub token_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_epoch_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_endpoint: Option<String>,
}

impl StoredCredentials {
    pub fn encode(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| format!("failed to encode credentials: {e}"))
    }

    pub fn decode(raw: &str) -> Self {
        serde_json::from_str::<Self>(raw).unwrap_or_else(|_| Self {
            access_token: raw.to_string(),
            refresh_token: None,
            token_type: default_token_type(),
            expires_at_epoch_secs: None,
            client_id: None,
            token_endpoint: None,
        })
    }
}

/// RFC 7636 PKCE `S256` verifier + challenge pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
    pub method: &'static str,
}

impl PkceChallenge {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).expect("OS CSPRNG unavailable for PKCE verifier");
        let verifier = URL_SAFE_NO_PAD.encode(bytes);
        Self::from_verifier(verifier)
    }

    pub fn from_verifier(verifier: String) -> Self {
        let digest = Sha256::digest(verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(digest);
        Self {
            verifier,
            challenge,
            method: "S256",
        }
    }
}

/// Non-secret CLI profile configuration stored in `<state_dir>/config.json` (never holds tokens).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_authorization_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

/// Multi-profile CLI configuration persisted atomically under `<state_dir>/config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliConfig {
    #[serde(default = "default_profile_name")]
    pub active_profile: String,
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileConfig>,
}

fn default_profile_name() -> String {
    "default".to_string()
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            active_profile: default_profile_name(),
            profiles: BTreeMap::new(),
        }
    }
}

impl CliConfig {
    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("failed to read cli config {}: {e}", path.display()))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("failed to parse cli config {}: {e}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create cli config dir: {e}"))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize cli config: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| format!("failed to write cli config tmp: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("failed to commit cli config: {e}"))?;
        Ok(())
    }

    pub fn profile(&self, name: &str) -> ProfileConfig {
        self.profiles.get(name).cloned().unwrap_or_default()
    }

    pub fn set_field(&mut self, profile: &str, key: &str, value: String) -> Result<(), String> {
        let entry = self.profiles.entry(profile.to_string()).or_default();
        match key {
            "gateway" | "gateway_url" => entry.gateway_url = Some(value),
            "issuer" | "issuer_url" => entry.issuer_url = Some(value),
            "auth_url" | "authorization_endpoint" => entry.authorization_endpoint = Some(value),
            "token_url" | "token_endpoint" => entry.token_endpoint = Some(value),
            "device_auth_url" | "device_authorization_endpoint" => {
                entry.device_authorization_endpoint = Some(value)
            }
            "client_id" => entry.client_id = Some(value),
            "scope" => entry.scope = Some(value),
            _ => {
                return Err(format!(
                    "unknown config key '{key}'; expected gateway_url|issuer_url|authorization_endpoint|token_endpoint|device_authorization_endpoint|client_id|scope"
                ));
            }
        }
        Ok(())
    }

    pub fn get_field(&self, profile: &str, key: &str) -> Result<Option<String>, String> {
        let entry = self.profile(profile);
        let val = match key {
            "gateway" | "gateway_url" => entry.gateway_url,
            "issuer" | "issuer_url" => entry.issuer_url,
            "auth_url" | "authorization_endpoint" => entry.authorization_endpoint,
            "token_url" | "token_endpoint" => entry.token_endpoint,
            "device_auth_url" | "device_authorization_endpoint" => {
                entry.device_authorization_endpoint
            }
            "client_id" => entry.client_id,
            "scope" => entry.scope,
            _ => {
                return Err(format!("unknown config key '{key}'"));
            }
        };
        Ok(val)
    }
}

/// Resolves the bearer token from `PGAAF_OAUTH_BEARER` first, then the provided `TokenStore`.
pub fn resolve_bearer_token(store: &dyn TokenStore, profile: &str) -> Result<Option<String>, String> {
    if let Ok(env_val) = std::env::var(BEARER_ENV_VAR) {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            return Ok(Some(trimmed.to_string()));
        }
    }
    Ok(store
        .get(profile)?
        .map(|raw| StoredCredentials::decode(&raw).access_token))
}

/// Scrubs bearer and secret environment variables before passing an environment to child processes.
pub fn scrub_bearer_env_vars<'a>(
    env: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<(String, String)> {
    env.into_iter()
        .filter(|(k, _)| {
            *k != BEARER_ENV_VAR
                && !k.starts_with("PGAAF_SECRET_")
                && !k.starts_with("PGAAF_TOKEN_")
        })
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Local causal token persistence (`causal.json`) for CLI read-your-writes across process invocations.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct CausalTokenCache {
    pub tokens: BTreeMap<String, String>,
}

impl CausalTokenCache {
    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("failed to read causal cache {}: {e}", path.display()))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("failed to parse causal cache {}: {e}", path.display()))
    }

    pub fn get(&self, profile: &str) -> Option<CausalToken> {
        self.tokens
            .get(profile)
            .and_then(|raw| parse_causal_token_header(raw).ok())
    }

    pub fn update(&mut self, profile: &str, token: CausalToken) {
        self.tokens
            .insert(profile.to_string(), format_causal_token_header(token));
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create causal cache dir: {e}"))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize causal cache: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| format!("failed to write causal cache tmp: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("failed to commit causal cache: {e}"))?;
        Ok(())
    }
}

/// Parsed dynamic `<schema> <proc>` invocation extracted from `clap::ArgMatches` (`S-1016`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicInvocation {
    pub contract_id: String,
    pub is_command: bool,
    pub args: Vec<String>,
    pub input_source: Option<String>,
    pub idempotency_key: Option<String>,
    pub resource_key: Option<String>,
}

pub(crate) fn operation_arg_specs(op: &DiscoveredOperation) -> Vec<(String, String)> {
    if !op.arg_specs.is_empty() {
        return op
            .arg_specs
            .iter()
            .filter(|spec| spec.name != "idempotency_key")
            .map(|spec| {
                let flag = spec.name.replace('_', "-");
                (spec.name.clone(), flag)
            })
            .collect();
    }
    // Legacy v3.2 cached surface.json fallback so pre-upgrade CLI invocations parse dynamic
    // flags cleanly before run_contract refreshes the 3.3 envelope from the gateway.
    op.args
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .split(',')
        .filter_map(|seg| {
            let raw_name = seg.split_whitespace().next()?.trim();
            if raw_name.is_empty() {
                return None;
            }
            let name = raw_name.strip_prefix("p_").unwrap_or(raw_name);
            if name == "idempotency_key" {
                return None;
            }
            Some((name.to_string(), name.replace('_', "-")))
        })
        .collect()
}

/// Augments an existing `clap::Command` with nested `<schema> <proc>` subcommands from `DiscoveryEnvelope`.
/// Any schema colliding with `reserved` is skipped so static bootstrap subcommands cannot be shadowed.
/// Cached enum labels are NOT enforced as a strict parser allowlist here so newly added server labels
/// remain callable before fresh discovery runs; use [`augment_with_dynamic_subcommands_for_completion`]
/// when generating shell completions.
pub fn augment_with_dynamic_subcommands(
    root: Command,
    envelope: &DiscoveryEnvelope,
    reserved: &[&str],
) -> Command {
    augment_with_dynamic_subcommands_inner(root, envelope, reserved, false)
}

/// Augments an existing `clap::Command` with nested `<schema> <proc>` subcommands and attaches
/// cached `envelope.type_catalog` enum labels via `PossibleValuesParser` for shell completion.
pub fn augment_with_dynamic_subcommands_for_completion(
    root: Command,
    envelope: &DiscoveryEnvelope,
    reserved: &[&str],
) -> Command {
    augment_with_dynamic_subcommands_inner(root, envelope, reserved, true)
}

fn augment_with_dynamic_subcommands_inner(
    mut root: Command,
    envelope: &DiscoveryEnvelope,
    reserved: &[&str],
    attach_enum_completions: bool,
) -> Command {
    let mut by_schema: BTreeMap<&str, Vec<&DiscoveredOperation>> = BTreeMap::new();
    for op in &envelope.operations {
        if op.primitive != "command" && op.primitive != "query" {
            continue;
        }
        if reserved.contains(&op.schema.as_str()) {
            continue;
        }
        by_schema.entry(op.schema.as_str()).or_default().push(op);
    }

    for (schema, ops) in by_schema {
        let mut schema_cmd = Command::new(schema.to_string())
            .about(format!("Discovered `{schema}` schema contracts"))
            .subcommand_required(true)
            .arg_required_else_help(true);

        for op in ops {
            let mut proc_cmd = Command::new(op.proc.clone()).about(op.summary.clone());
            let kebab = op.proc.replace('_', "-");
            if kebab != op.proc {
                proc_cmd = proc_cmd.visible_alias(kebab);
            }
            proc_cmd = proc_cmd.arg(
                Arg::new("input")
                    .long("input")
                    .value_name("PATH|-")
                    .help("JSON object payload file path or '-' to read from stdin"),
            );
            if op.primitive == "command" {
                proc_cmd = proc_cmd.arg(
                    Arg::new("idempotency-key")
                        .long("idempotency-key")
                        .help("Explicit Idempotency-Key header"),
                );
            }
            if op.is_resource {
                proc_cmd = proc_cmd.arg(
                    Arg::new("resource-key")
                        .long("resource-key")
                        .help("Resource key for /v3/resources/{contract_id}/{key}"),
                );
            }
            for (param_name, flag) in operation_arg_specs(op) {
                let mut arg = Arg::new(flag.clone()).long(flag);
                if attach_enum_completions
                    && let Some(spec) = op.arg_specs.iter().find(|s| s.name == param_name)
                    && let Some(labels) = completions::enum_possible_values_for_arg(
                        &envelope.type_catalog,
                        &spec.type_ref,
                    )
                {
                    arg = arg.value_parser(clap::builder::PossibleValuesParser::new(labels));
                }
                proc_cmd = proc_cmd.arg(arg);
            }
            schema_cmd = schema_cmd.subcommand(proc_cmd);
        }

        root = root.subcommand(schema_cmd);
    }

    root
}

/// Builds a dynamic `clap::Command` tree directly from `DiscoveryEnvelope` (`<schema> <proc>`).
pub fn build_dynamic_cli(envelope: &DiscoveryEnvelope) -> Command {
    let root = Command::new("pgaaf")
        .version(envelope.schema_version.clone())
        .about("PGaAF v3 Dynamic Surface CLI");
    augment_with_dynamic_subcommands(root, envelope, STATIC_RESERVED_SUBCOMMANDS)
}

/// Coerces a CLI string argument value to JSON according to the operation's `arg_specs`
/// and `TypeCatalog`, failing closed with `SurfaceError` on invalid input (`0526` §7.6).
#[allow(clippy::result_large_err)]
pub fn coerce_arg_value(
    op: Option<&DiscoveredOperation>,
    catalog: &TypeCatalog,
    key: &str,
    raw: &str,
) -> Result<Value, SurfaceError> {
    if let Some(op) = op
        && let Some(spec) = op
            .arg_specs
            .iter()
            .find(|s| s.name != "idempotency_key" && s.name == key)
    {
        return catalog.coerce_arg(&spec.type_ref, raw);
    }
    Ok(serde_json::from_str::<Value>(raw).unwrap_or_else(|_| Value::String(raw.to_string())))
}

/// Extracts a dynamic `<schema> <proc>` invocation from parsed `clap::ArgMatches`, if matched.
pub fn extract_dynamic_invocation(
    matches: &ArgMatches,
    envelope: &DiscoveryEnvelope,
) -> Option<DynamicInvocation> {
    let (schema_name, schema_matches) = matches.subcommand()?;
    let (proc_name, proc_matches) = schema_matches.subcommand()?;
    let op = envelope
        .operations
        .iter()
        .find(|o| o.schema == schema_name && o.proc == proc_name)?;

    let mut args = Vec::new();
    for (param_name, flag) in operation_arg_specs(op) {
        if let Some(val) = proc_matches.get_one::<String>(&flag) {
            args.push(format!("{param_name}={val}"));
        }
    }

    Some(DynamicInvocation {
        contract_id: op.contract_id.clone(),
        is_command: op.primitive == "command",
        args,
        input_source: proc_matches.get_one::<String>("input").cloned(),
        idempotency_key: if op.primitive == "command" {
            proc_matches.get_one::<String>("idempotency-key").cloned()
        } else {
            None
        },
        resource_key: if op.is_resource {
            proc_matches.get_one::<String>("resource-key").cloned()
        } else {
            None
        },
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Json,
    Table,
}

/// Renders a JSON payload as either pretty JSON or a clean aligned ASCII table.
pub fn render_output(value: &Value, format: OutputFormat) -> String {
    match format {
        OutputFormat::Json => {
            serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
        }
        OutputFormat::Table => render_table(value),
    }
}

fn render_table(value: &Value) -> String {
    match value {
        Value::Array(items) if !items.is_empty() => {
            let mut cols: Vec<String> = Vec::new();
            for item in items {
                if let Some(obj) = item.as_object() {
                    for k in obj.keys() {
                        if !cols.contains(k) {
                            cols.push(k.clone());
                        }
                    }
                }
            }
            if cols.is_empty() {
                return items
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            let mut lines = Vec::with_capacity(items.len() + 2);
            lines.push(cols.join(" | "));
            lines.push(
                cols.iter()
                    .map(|c| "-".repeat(c.len().max(3)))
                    .collect::<Vec<_>>()
                    .join("-+-"),
            );
            for item in items {
                let row: Vec<String> = cols
                    .iter()
                    .map(|c| {
                        item.get(c)
                            .map(scalar_display)
                            .unwrap_or_else(|| "-".to_string())
                    })
                    .collect();
                lines.push(row.join(" | "));
            }
            lines.join("\n")
        }
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| format!("{k}: {}", scalar_display(v)))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => scalar_display(value),
    }
}

fn scalar_display(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_foundation::PgLsn;
    use pgaaf_foundation::DiscoveredOperation;
    use serde_json::json;

    #[test]
    fn memory_token_store_and_env_scrubbing_work() {
        let store = MemoryTokenStore::new();
        assert_eq!(store.get("default").unwrap(), None);
        store.set("default", "jwt-abc").unwrap();
        assert_eq!(store.get("default").unwrap().as_deref(), Some("jwt-abc"));
        store.delete("default").unwrap();
        assert_eq!(store.get("default").unwrap(), None);

        let cleaned = scrub_bearer_env_vars([
            ("PATH", "/usr/bin"),
            (BEARER_ENV_VAR, "secret-token"),
            ("PGAAF_SECRET_FOO", "x"),
            ("PGAAF_GATEWAY_URL", "http://127.0.0.1:8080"),
        ]);
        assert_eq!(cleaned.len(), 2);
        assert!(cleaned.iter().all(|(k, _)| k != BEARER_ENV_VAR));
    }

    #[test]
    fn causal_cache_persists_and_reloads() {
        let dir = std::env::temp_dir().join(format!("pgaaf-cli-test-{}", std::process::id()));
        let path = dir.join("causal.json");
        let mut cache = CausalTokenCache::default();
        let tok = CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/1234").unwrap(),
        };
        cache.update("default", tok);
        cache.save(&path).unwrap();

        let loaded = CausalTokenCache::load(&path).unwrap();
        assert_eq!(loaded.get("default"), Some(tok));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn oauth_or_config_or_keyring_models_and_pkce_work() {
        // RFC 7636 Appendix B test vector
        let pkce = PkceChallenge::from_verifier(
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_string(),
        );
        assert_eq!(pkce.method, "S256");
        assert_eq!(pkce.challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");

        let generated = PkceChallenge::generate();
        assert_eq!(generated.verifier.len(), 43);
        assert_eq!(generated.challenge.len(), 43);

        // Structured credentials round-trip through TokenStore
        let store = MemoryTokenStore::new();
        let creds = StoredCredentials {
            access_token: "access-123".into(),
            refresh_token: Some("refresh-456".into()),
            token_type: "Bearer".into(),
            expires_at_epoch_secs: Some(1_900_000_000),
            client_id: Some("custom-client".into()),
            token_endpoint: Some("https://idp.example.com/token".into()),
        };
        store.set("work", &creds.encode().unwrap()).unwrap();
        let decoded = StoredCredentials::decode(&store.get("work").unwrap().unwrap());
        assert_eq!(decoded, creds);

        // CliConfig persists non-secret profiles atomically
        let dir = std::env::temp_dir().join(format!("pgaaf-cfg-test-{}", std::process::id()));
        let cfg_path = dir.join("config.json");
        let mut cfg = CliConfig::default();
        cfg.set_field("work", "gateway_url", "https://gw.example.com".into())
            .unwrap();
        cfg.set_field("work", "client_id", "pgaaf-cli".into())
            .unwrap();
        cfg.active_profile = "work".into();
        cfg.save(&cfg_path).unwrap();

        let reloaded = CliConfig::load(&cfg_path).unwrap();
        assert_eq!(reloaded.active_profile, "work");
        assert_eq!(
            reloaded.get_field("work", "gateway_url").unwrap().as_deref(),
            Some("https://gw.example.com")
        );
        assert!(cfg.set_field("work", "unknown_key", "x".into()).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dynamic_cli_and_table_renderer_work() {
        let env = DiscoveryEnvelope {
            schema_version: "3.3".into(),
            surface: "cli".into(),
            policy_epoch: 1,
            operations: vec![
                DiscoveredOperation {
                    contract_id: "desk.create_work_item".into(),
                    schema: "desk".into(),
                    proc: "create_work_item".into(),
                    primitive: "command".into(),
                    summary: "Create work item".into(),
                    args: "p_idempotency_key text, p_title text, p_priority smallint".into(),
                    arg_specs: vec![
                        pgaaf_foundation::OperationArgSpec {
                            name: "idempotency_key".into(),
                            type_ref: "text".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "title".into(),
                            type_ref: "text".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "priority".into(),
                            type_ref: "smallint".into(),
                            required: false,
                        },
                    ],
                    returns: "runtime.strict_command_receipt_v1".into(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: true,
                    mcp_tier: "core".into(),
                },
                // Reserved schema name must be ignored so static `auth` is never shadowed
                DiscoveredOperation {
                    contract_id: "auth.evil_op".into(),
                    schema: "auth".into(),
                    proc: "evil_op".into(),
                    primitive: "command".into(),
                    summary: "Must not shadow static auth".into(),
                    args: "".into(),
                    arg_specs: vec![],
                    returns: "runtime.strict_command_receipt_v1".into(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".into(),
                },
            ],
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        };
        let cmd = build_dynamic_cli(&env);
        assert!(cmd.find_subcommand("auth").is_none());

        // Supports both snake_case and kebab-case alias + --input -
        let matches = cmd
            .clone()
            .try_get_matches_from([
                "pgaaf",
                "desk",
                "create-work-item",
                "--title",
                "Hello",
                "--priority",
                "2",
                "--input",
                "-",
            ])
            .expect("dynamic clap nested parse");
        let inv = extract_dynamic_invocation(&matches, &env).expect("dynamic invocation");
        assert_eq!(inv.contract_id, "desk.create_work_item");
        assert!(inv.is_command);
        assert_eq!(inv.input_source.as_deref(), Some("-"));
        assert_eq!(inv.args, vec!["title=Hello", "priority=2"]);

        // Numeric string passed to a `text` parameter must stay Value::String (not JSON number)
        let op = &env.operations[0];
        let catalog = &env.type_catalog;
        assert_eq!(
            coerce_arg_value(Some(op), catalog, "title", "12345").unwrap(),
            json!("12345")
        );
        assert_eq!(
            coerce_arg_value(Some(op), catalog, "priority", "2").unwrap(),
            json!(2)
        );
        assert!(coerce_arg_value(Some(op), catalog, "priority", "abc").is_err());

        let mut op_with_mod = op.clone();
        op_with_mod.arg_specs = vec![
            pgaaf_foundation::OperationArgSpec {
                name: "idempotency_key".into(),
                type_ref: "text".into(),
                required: true,
            },
            pgaaf_foundation::OperationArgSpec {
                name: "price".into(),
                type_ref: "numeric(12,2)".into(),
                required: false,
            },
            pgaaf_foundation::OperationArgSpec {
                name: "active".into(),
                type_ref: "boolean".into(),
                required: true,
            },
        ];
        assert_eq!(
            operation_arg_specs(&op_with_mod),
            vec![
                ("price".to_string(), "price".to_string()),
                ("active".to_string(), "active".to_string()),
            ]
        );
        assert_eq!(
            coerce_arg_value(Some(&op_with_mod), catalog, "price", "19.95").unwrap(),
            json!(19.95)
        );
        assert_eq!(
            coerce_arg_value(Some(&op_with_mod), catalog, "active", "on").unwrap(),
            json!(true)
        );

        let table = render_output(
            &json!([{"title": "Hello", "priority": 2}]),
            OutputFormat::Table,
        );
        assert!(table.contains("priority | title"));
        assert!(table.contains("2 | Hello"));

        // Legacy v3.2 surface.json cache (empty arg_specs, populated args) must still expose flags.
        let mut legacy_op = op.clone();
        legacy_op.args = "(p_idempotency_key text, p_title text, p_priority smallint)".to_string();
        legacy_op.arg_specs = vec![];
        assert_eq!(
            operation_arg_specs(&legacy_op),
            vec![
                ("title".to_string(), "title".to_string()),
                ("priority".to_string(), "priority".to_string()),
            ]
        );
    }

    #[test]
    fn cached_enum_labels_do_not_reject_normal_invocations_but_populate_completions() {
        let mut catalog = TypeCatalog::default();
        catalog.insert(
            "desk.work_status".to_string(),
            pgaaf_foundation::TypeCatalogEntry {
                kind: "enum".to_string(),
                base: None,
                enum_labels: Some(vec!["open".to_string(), "done".to_string()]),
                facets: serde_json::Map::new(),
            },
        );
        let env = DiscoveryEnvelope {
            schema_version: "3.3".into(),
            surface: "cli".into(),
            policy_epoch: 1,
            operations: vec![DiscoveredOperation {
                contract_id: "desk.set_status".into(),
                schema: "desk".into(),
                proc: "set_status".into(),
                primitive: "command".into(),
                summary: "Set status".into(),
                args: "p_idempotency_key text, p_status desk.work_status".into(),
                arg_specs: vec![
                    pgaaf_foundation::OperationArgSpec {
                        name: "idempotency_key".into(),
                        type_ref: "text".into(),
                        required: true,
                    },
                    pgaaf_foundation::OperationArgSpec {
                        name: "status".into(),
                        type_ref: "desk.work_status".into(),
                        required: true,
                    },
                ],
                returns: "runtime.strict_command_receipt_v1".into(),
                idempotent: true,
                read_only: false,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: false,
                mcp_tier: "core".into(),
            }],
            type_catalog: catalog,
            error_catalog: vec![],
        };

        // Normal CLI parser accepts newly-added server enum labels absent from cached surface.json.
        let normal_cmd = augment_with_dynamic_subcommands(
            Command::new("pgaaf"),
            &env,
            STATIC_RESERVED_SUBCOMMANDS,
        );
        let parsed = normal_cmd
            .try_get_matches_from(["pgaaf", "desk", "set_status", "--status", "blocked"])
            .expect("normal invocation must not reject uncached enum label");
        let inv = extract_dynamic_invocation(&parsed, &env).expect("dynamic invocation");
        assert_eq!(inv.args, vec!["status=blocked"]);

        // Completion command attaches cached PossibleValuesParser labels for Tab suggestions.
        let completion_cmd = augment_with_dynamic_subcommands_for_completion(
            Command::new("pgaaf"),
            &env,
            STATIC_RESERVED_SUBCOMMANDS,
        );
        let status_arg = completion_cmd
            .find_subcommand("desk")
            .unwrap()
            .find_subcommand("set_status")
            .unwrap()
            .get_arguments()
            .find(|a| a.get_id() == "status")
            .unwrap();
        let pvs = status_arg.get_possible_values();
        let vals: Vec<&str> = pvs.iter().map(|v| v.get_name()).collect();
        assert_eq!(vals, vec!["open", "done"]);
    }
}
