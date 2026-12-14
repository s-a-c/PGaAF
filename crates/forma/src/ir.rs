use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub const COMPILER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormaError {
    Io(String),
    ParseToml { path: PathBuf, message: String },
    Validation(String),
    SqlLint(Vec<crate::linter::LintViolation>),
    Drift(String),
}

impl fmt::Display for FormaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
            Self::ParseToml { path, message } => {
                write!(f, "TOML parse error in {}: {message}", path.display())
            }
            Self::Validation(msg) => write!(f, "FormaIR validation error: {msg}"),
            Self::SqlLint(vs) => {
                write!(f, "SQL lint failed with {} violation(s):", vs.len())?;
                for v in vs {
                    write!(f, "\n  - {v}")?;
                }
                Ok(())
            }
            Self::Drift(msg) => write!(f, "Forma drift detected: {msg}"),
        }
    }
}

impl std::error::Error for FormaError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageMeta {
    pub name: String,
    pub schema: String,
    pub forma_ir_version: String,
    pub rust_crate: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainDef {
    pub pg_type: String,
    pub check: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnDef {
    pub name: String,
    #[serde(rename = "type", default)]
    pub pg_type: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub check: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_virtual: Option<String>,
    #[serde(default)]
    pub nullable: bool,
}

impl ColumnDef {
    pub fn resolved_pg_type(&self) -> Result<&str, FormaError> {
        match (&self.domain, &self.pg_type) {
            (Some(d), None) => Ok(d.as_str()),
            (None, Some(t)) => Ok(t.as_str()),
            _ => Err(FormaError::Validation(format!(
                "column `{}` must specify exactly one of `type` or `domain`",
                self.name
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalKeyDef {
    pub key_columns: Vec<String>,
    pub range_column: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartitionWindowDef {
    pub suffix: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerDef {
    pub table_name: String,
    pub partition_interval: String,
    pub partitions: Vec<PartitionWindowDef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SidecarConvergence {
    #[default]
    ShadowSwap,
    VerticalExtension,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarDef {
    pub attribute: String,
    pub pg_type: String,
    pub default: String,
    #[serde(default)]
    pub check: Option<String>,
    #[serde(default)]
    pub convergence: SidecarConvergence,
    #[serde(default)]
    pub live_in_base: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityDef {
    #[serde(default)]
    pub aggregate_head: bool,
    #[serde(default)]
    pub temporal_key: Option<TemporalKeyDef>,
    #[serde(default)]
    pub ledger: Option<LedgerDef>,
    #[serde(default)]
    pub columns: Vec<ColumnDef>,
    #[serde(default)]
    pub sidecars: Vec<SidecarDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParamDef {
    pub name: String,
    pub pg_type: String,
    #[serde(default)]
    pub default: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryDef {
    pub summary: String,
    #[serde(default)]
    pub required_roles: Vec<String>,
    #[serde(default = "default_surfaces")]
    pub surface_visibility: Vec<String>,
    #[serde(default = "default_mcp_tier")]
    pub mcp_tier: String,
    #[serde(default)]
    pub resource_key_columns: Vec<String>,
    #[serde(default)]
    pub params: Vec<ParamDef>,
    pub returns: Vec<ParamDef>,
    pub sql_body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreconditionDef {
    pub entity: String,
    pub lock: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandKind {
    CreateWorkItem,
    AssignWorkItem,
    ReserveSlot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandDef {
    pub summary: String,
    #[serde(default)]
    pub required_roles: Vec<String>,
    #[serde(default = "default_surfaces")]
    pub surface_visibility: Vec<String>,
    #[serde(default = "default_mcp_tier")]
    pub mcp_tier: String,
    #[serde(default)]
    pub idempotent: bool,
    #[serde(default)]
    pub precondition: Option<PreconditionDef>,
    #[serde(default)]
    pub task_event: Option<String>,
    pub entity: String,
    pub kind: CommandKind,
    pub params: Vec<ParamDef>,
    pub outbox_intent_type: String,
    #[serde(default = "default_ordering")]
    pub outbox_ordering: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventDef {
    pub summary: String,
    pub entity: String,
    #[serde(default)]
    pub required_roles: Vec<String>,
    #[serde(default = "default_surfaces")]
    pub surface_visibility: Vec<String>,
    #[serde(default = "default_mcp_tier")]
    pub mcp_tier: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyDef {
    pub summary: String,
    #[serde(default)]
    pub required_roles: Vec<String>,
    #[serde(default = "default_surfaces")]
    pub surface_visibility: Vec<String>,
    #[serde(default = "default_mcp_tier")]
    pub mcp_tier: String,
}

fn default_surfaces() -> Vec<String> {
    vec!["cli".to_string(), "http".to_string(), "mcp".to_string()]
}

fn default_mcp_tier() -> String {
    "extended".to_string()
}

fn default_ordering() -> String {
    "strict_fifo".to_string()
}

/// Raw TOML file structure (both root `forma.toml` and `models/*.toml` fragments).
#[derive(Debug, Clone, Default, Deserialize)]
struct ModelFragment {
    package: Option<PackageMeta>,
    #[serde(default)]
    domains: BTreeMap<String, DomainDef>,
    #[serde(default)]
    entities: BTreeMap<String, EntityDef>,
    #[serde(default)]
    queries: BTreeMap<String, QueryDef>,
    #[serde(default)]
    commands: BTreeMap<String, CommandDef>,
    #[serde(default)]
    events: BTreeMap<String, EventDef>,
    #[serde(default)]
    policies: BTreeMap<String, PolicyDef>,
}

/// Canonical typed intermediate representation (`0508` §6.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormaIR {
    pub package: PackageMeta,
    pub domains: BTreeMap<String, DomainDef>,
    pub entities: BTreeMap<String, EntityDef>,
    pub queries: BTreeMap<String, QueryDef>,
    pub commands: BTreeMap<String, CommandDef>,
    pub events: BTreeMap<String, EventDef>,
    pub policies: BTreeMap<String, PolicyDef>,
}

impl FormaIR {
    /// Loads `forma.toml` plus sorted `models/*.toml` siblings into one validated canonical `FormaIR`.
    pub fn load_from_manifest(manifest_path: &Path) -> Result<Self, FormaError> {
        let root_src = fs::read_to_string(manifest_path).map_err(|e| {
            FormaError::Io(format!("read {}: {e}", manifest_path.display()))
        })?;
        let root: ModelFragment = toml::from_str(&root_src).map_err(|e| FormaError::ParseToml {
            path: manifest_path.to_path_buf(),
            message: e.to_string(),
        })?;

        let package = root.package.ok_or_else(|| {
            FormaError::Validation(format!(
                "manifest {} is missing `[package]` section",
                manifest_path.display()
            ))
        })?;

        let mut ir = Self {
            package,
            domains: root.domains,
            entities: root.entities,
            queries: root.queries,
            commands: root.commands,
            events: root.events,
            policies: root.policies,
        };

        if let Some(parent) = manifest_path.parent() {
            let models_dir = parent.join("models");
            if models_dir.is_dir() {
                let mut entries: Vec<PathBuf> = fs::read_dir(&models_dir)
                    .map_err(|e| FormaError::Io(format!("read_dir {}: {e}", models_dir.display())))?
                    .filter_map(|e| e.ok().map(|de| de.path()))
                    .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("toml"))
                    .collect();
                entries.sort();

                for path in entries {
                    let src = fs::read_to_string(&path)
                        .map_err(|e| FormaError::Io(format!("read {}: {e}", path.display())))?;
                    let frag: ModelFragment =
                        toml::from_str(&src).map_err(|e| FormaError::ParseToml {
                            path: path.clone(),
                            message: e.to_string(),
                        })?;
                    if frag.package.is_some() {
                        return Err(FormaError::Validation(format!(
                            "model fragment {} must not redefine `[package]`",
                            path.display()
                        )));
                    }
                    merge_unique(&mut ir.domains, frag.domains, "domain")?;
                    merge_unique(&mut ir.entities, frag.entities, "entity")?;
                    merge_unique(&mut ir.queries, frag.queries, "query")?;
                    merge_unique(&mut ir.commands, frag.commands, "command")?;
                    merge_unique(&mut ir.events, frag.events, "event")?;
                    merge_unique(&mut ir.policies, frag.policies, "policy")?;
                }
            }
        }

        ir.validate()?;
        Ok(ir)
    }

    pub fn validate(&self) -> Result<(), FormaError> {
        validate_ident(&self.package.name, "package.name")?;
        validate_ident(&self.package.schema, "package.schema")?;
        if self.package.forma_ir_version.trim().is_empty() {
            return Err(FormaError::Validation(
                "package.forma_ir_version must be non-empty".into(),
            ));
        }

        for (name, domain) in &self.domains {
            validate_ident(name, "domain")?;
            if domain.pg_type.trim().is_empty() || domain.check.trim().is_empty() {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` requires non-empty pg_type and check"
                )));
            }
        }

        for (name, entity) in &self.entities {
            validate_ident(name, "entity")?;
            for col in &entity.columns {
                validate_ident(&col.name, "column")?;
                if col.nullable {
                    return Err(FormaError::Validation(format!(
                        "Axiom A3 forbids nullable column `{name}.{}`",
                        col.name
                    )));
                }
                let _ = col.resolved_pg_type()?;
            }
            for sc in &entity.sidecars {
                validate_ident(&sc.attribute, "sidecar.attribute")?;
            }
            if let Some(ledger) = &entity.ledger {
                validate_ident(&ledger.table_name, "ledger.table_name")?;
                if ledger.partitions.is_empty() {
                    return Err(FormaError::Validation(format!(
                        "ledger `{}` must declare at least one initial partition",
                        ledger.table_name
                    )));
                }
            }
        }

        for (name, q) in &self.queries {
            validate_ident(name, "query")?;
            validate_mcp_tier(&q.mcp_tier, name)?;
            if q.summary.trim().is_empty() {
                return Err(FormaError::Validation(format!(
                    "query `{name}` requires non-empty summary"
                )));
            }
        }

        for (name, c) in &self.commands {
            validate_ident(name, "command")?;
            validate_mcp_tier(&c.mcp_tier, name)?;
            if !self.entities.contains_key(&c.entity) {
                return Err(FormaError::Validation(format!(
                    "command `{name}` references unknown entity `{}`",
                    c.entity
                )));
            }
            if let Some(ev) = &c.task_event
                && !self.events.contains_key(ev)
            {
                return Err(FormaError::Validation(format!(
                    "command `{name}` task_event `{ev}` references unknown event"
                )));
            }
            if c.outbox_ordering != "strict_fifo" && c.outbox_ordering != "relaxed" {
                return Err(FormaError::Validation(format!(
                    "command `{name}` outbox_ordering must be `strict_fifo` or `relaxed`"
                )));
            }
        }

        for (name, ev) in &self.events {
            validate_ident(name, "event")?;
            validate_mcp_tier(&ev.mcp_tier, name)?;
            if !self.entities.contains_key(&ev.entity) {
                return Err(FormaError::Validation(format!(
                    "event `{name}` references unknown entity `{}`",
                    ev.entity
                )));
            }
        }

        for (name, p) in &self.policies {
            validate_ident(name, "policy")?;
            validate_mcp_tier(&p.mcp_tier, name)?;
        }

        Ok(())
    }

    /// Returns deterministic canonical JSON bytes for content addressing (`BTreeMap` ordered).
    pub fn canonical_json(&self) -> Result<String, FormaError> {
        serde_json::to_string(self)
            .map_err(|e| FormaError::Validation(format!("serialize canonical IR: {e}")))
    }

    /// Computes deterministic `package_sha256` over canonical IR bytes + compiler version (`0508` §6.1).
    pub fn ir_sha256(&self, compiler_version: &str) -> Result<String, FormaError> {
        let canonical = self.canonical_json()?;
        let mut hasher = Sha256::new();
        hasher.update(compiler_version.as_bytes());
        hasher.update(b"\n");
        hasher.update(canonical.as_bytes());
        Ok(format!("{:x}", hasher.finalize()))
    }
}

fn merge_unique<V>(
    target: &mut BTreeMap<String, V>,
    incoming: BTreeMap<String, V>,
    kind: &str,
) -> Result<(), FormaError> {
    for (k, v) in incoming {
        if target.insert(k.clone(), v).is_some() {
            return Err(FormaError::Validation(format!(
                "duplicate {kind} definition `{k}` across model files"
            )));
        }
    }
    Ok(())
}

fn validate_ident(ident: &str, field: &str) -> Result<(), FormaError> {
    let valid = !ident.is_empty()
        && ident
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && ident
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !valid {
        return Err(FormaError::Validation(format!(
            "invalid SQL identifier `{ident}` for {field}; use lowercase ASCII snake_case"
        )));
    }
    Ok(())
}

fn validate_mcp_tier(tier: &str, name: &str) -> Result<(), FormaError> {
    if matches!(tier, "core" | "extended" | "hidden") {
        Ok(())
    } else {
        Err(FormaError::Validation(format!(
            "invalid mcp_tier `{tier}` on `{name}`; expected core|extended|hidden"
        )))
    }
}

/// Exports Draft 2020-12 JSON Schema for `forma.toml` and `models/*.toml` editor completions (`0508` §4.1).
pub fn forma_ir_json_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://pgaaf.local/schemas/forma-ir-3.0.schema.json",
        "title": "PGaAF FormaIR TOML Schema (v3.0)",
        "type": "object",
        "properties": {
            "package": {
                "type": "object",
                "required": ["name", "schema", "forma_ir_version", "rust_crate"],
                "properties": {
                    "name": { "type": "string", "pattern": "^[a-z_][a-z0-9_]*$" },
                    "schema": { "type": "string", "pattern": "^[a-z_][a-z0-9_]*$" },
                    "forma_ir_version": { "type": "string" },
                    "rust_crate": { "type": "string" }
                }
            },
            "domains": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "required": ["pg_type", "check"],
                    "properties": {
                        "pg_type": { "type": "string" },
                        "check": { "type": "string" }
                    }
                }
            },
            "entities": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "properties": {
                        "aggregate_head": { "type": "boolean" },
                        "columns": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["name"],
                                "properties": {
                                    "name": { "type": "string" },
                                    "type": { "type": "string" },
                                    "domain": { "type": "string" },
                                    "default": { "type": "string" },
                                    "check": { "type": "string" },
                                    "nullable": { "type": "boolean", "const": false }
                                }
                            }
                        },
                        "sidecars": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["attribute", "pg_type", "default"],
                                "properties": {
                                    "attribute": { "type": "string" },
                                    "pg_type": { "type": "string" },
                                    "default": { "type": "string" },
                                    "check": { "type": "string" },
                                    "convergence": { "enum": ["shadow_swap", "vertical_extension"] },
                                    "live_in_base": { "type": "boolean" }
                                }
                            }
                        }
                    }
                }
            },
            "queries": { "type": "object" },
            "commands": { "type": "object" },
            "events": { "type": "object" },
            "policies": { "type": "object" }
        }
    })
}
