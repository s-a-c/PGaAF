#![forbid(unsafe_code)]

use clap::{Arg, Command};
use pgaaf_core_axioms::CausalToken;
use pgaaf_foundation::{
    DiscoveryEnvelope, ProblemDetails, SurfaceEnvelope, format_causal_token_header,
    parse_causal_token_header,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

pub const BEARER_ENV_VAR: &str = "PGAAF_OAUTH_BEARER";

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

/// Resolves the bearer token from `PGAAF_OAUTH_BEARER` first, then the provided `TokenStore`.
pub fn resolve_bearer_token(store: &dyn TokenStore, profile: &str) -> Result<Option<String>, String> {
    if let Ok(env_val) = std::env::var(BEARER_ENV_VAR) {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            return Ok(Some(trimmed.to_string()));
        }
    }
    store.get(profile)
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

/// Builds a dynamic `clap::Command` tree directly from `DiscoveryEnvelope`.
pub fn build_dynamic_cli(envelope: &DiscoveryEnvelope) -> Command {
    let mut root = Command::new("pgaaf")
        .version(envelope.schema_version.clone())
        .about("PGaAF v3 Dynamic Surface CLI");

    for op in &envelope.operations {
        let mut sub = Command::new(op.contract_id.clone()).about(op.summary.clone());
        if op.primitive == "command" {
            sub = sub.arg(
                Arg::new("idempotency-key")
                    .long("idempotency-key")
                    .help("Explicit Idempotency-Key header"),
            );
        }
        for raw_arg in op.args.split(',') {
            let trimmed = raw_arg.trim();
            if trimmed.is_empty() {
                continue;
            }
            let raw_name = trimmed.split_whitespace().next().unwrap_or_default();
            if raw_name.is_empty() || raw_name == "p_idempotency_key" {
                continue;
            }
            let flag = raw_name
                .strip_prefix("p_")
                .unwrap_or(raw_name)
                .replace('_', "-");
            sub = sub.arg(Arg::new(flag.clone()).long(flag));
        }
        root = root.subcommand(sub);
    }

    root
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
    use pgaaf_core_axioms::PgLsn;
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
    fn dynamic_cli_and_table_renderer_work() {
        let env = DiscoveryEnvelope {
            schema_version: "3.0".into(),
            surface: "cli".into(),
            policy_epoch: 1,
            operations: vec![DiscoveredOperation {
                contract_id: "desk.create_work_item".into(),
                schema: "desk".into(),
                proc: "create_work_item".into(),
                primitive: "command".into(),
                summary: "Create work item".into(),
                args: "p_idempotency_key text, p_title text, p_priority smallint".into(),
                returns: "jsonb".into(),
                idempotent: true,
                read_only: false,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: true,
                mcp_tier: "core".into(),
            }],
            error_catalog: vec![],
        };
        let cmd = build_dynamic_cli(&env);
        let matches = cmd
            .try_get_matches_from([
                "pgaaf",
                "desk.create_work_item",
                "--title",
                "Hello",
                "--priority",
                "2",
            ])
            .expect("dynamic clap parse");
        let (sub_name, sub_m) = matches.subcommand().unwrap();
        assert_eq!(sub_name, "desk.create_work_item");
        assert_eq!(sub_m.get_one::<String>("title").map(String::as_str), Some("Hello"));

        let table = render_output(
            &json!([{"title": "Hello", "priority": 2}]),
            OutputFormat::Table,
        );
        assert!(table.contains("priority | title"));
        assert!(table.contains("2 | Hello"));
    }
}
