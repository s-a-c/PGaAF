pub use crate::ir_schema::forma_ir_json_schema;
pub use crate::ir_validate::validate_ascii_pattern;
use crate::ir_validate::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub const COMPILER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const FORMA_IR_VERSION: &str = "3.0";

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

fn is_false(b: &bool) -> bool {
    !*b
}

fn default_index_method() -> String {
    "btree".to_string()
}

fn is_btree(s: &str) -> bool {
    s.eq_ignore_ascii_case("btree")
}

/// Canonical resolved FormaIR type reference (`0526 §7.4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum FormaTypeRef {
    Builtin(String),
    Domain(String),
    Enum(String),
}

impl FormaTypeRef {
    pub fn as_pg_sql(&self) -> &str {
        match self {
            Self::Builtin(s) | Self::Domain(s) | Self::Enum(s) => s.as_str(),
        }
    }
}

/// Declarative PostgreSQL finite-state enum definition (`[enums.<name>]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumDef {
    pub labels: Vec<String>,
}

/// Declarative PostgreSQL domain definition using the 4-constraint structured algebra (`0526 §7.4`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DomainDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub trim: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_len: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_len: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ascii_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub int_range: Option<[i64; 2]>,
}

impl DomainDef {
    pub fn is_structured(&self) -> bool {
        self.base.is_some()
            || self.trim
            || self.min_len.is_some()
            || self.max_len.is_some()
            || self.ascii_pattern.is_some()
            || self.int_range.is_some()
    }

    pub fn resolved_base_type(&self) -> &str {
        self.base.as_deref().unwrap_or("text")
    }

    pub fn synthesized_check_sql(&self) -> String {
        let mut clauses = Vec::new();
        if self.trim {
            clauses.push("VALUE = pg_catalog.btrim(VALUE, E' \\t\\n\\r')".to_string());
        }
        match (self.min_len, self.max_len) {
            (Some(min), Some(max)) => {
                clauses.push(format!("pg_catalog.char_length(VALUE) BETWEEN {min} AND {max}"));
            }
            (Some(min), None) => {
                clauses.push(format!("pg_catalog.char_length(VALUE) >= {min}"));
            }
            (None, Some(max)) => {
                clauses.push(format!("pg_catalog.char_length(VALUE) <= {max}"));
            }
            (None, None) => {}
        }
        if let Some(pat) = &self.ascii_pattern {
            let escaped = pat.replace('\'', "''");
            clauses.push(format!("VALUE ~ '{escaped}'"));
        }
        if let Some([min, max]) = self.int_range {
            clauses.push(format!("VALUE BETWEEN {min} AND {max}"));
        }
        clauses.join(" AND ")
    }

    /// Returns camelCase JSON Schema facets for `runtime.contract_type_facets.facets_json`.
    /// `trim` stays server/Rust-enforced and is intentionally omitted from JSON Schema (`0526 §7.4`).
    pub fn facets_json(&self) -> Value {
        let mut map = serde_json::Map::new();
        if let Some(min) = self.min_len {
            map.insert("minLength".to_string(), json!(min));
        }
        if let Some(max) = self.max_len {
            map.insert("maxLength".to_string(), json!(max));
        }
        if let Some(pat) = &self.ascii_pattern {
            map.insert("pattern".to_string(), json!(pat));
        }
        if let Some([min, max]) = self.int_range {
            map.insert("minimum".to_string(), json!(min));
            map.insert("maximum".to_string(), json!(max));
        }
        Value::Object(map)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnDef {
    pub name: String,
    #[serde(rename = "type", default)]
    pub pg_type: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
    pub enum_ref: Option<String>,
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
    pub fn resolved_type_ref(&self) -> Result<FormaTypeRef, FormaError> {
        match (&self.pg_type, &self.domain, &self.enum_ref) {
            (Some(t), None, None) => Ok(FormaTypeRef::Builtin(t.clone())),
            (None, Some(d), None) => Ok(FormaTypeRef::Domain(d.clone())),
            (None, None, Some(e)) => Ok(FormaTypeRef::Enum(e.clone())),
            _ => Err(FormaError::Validation(format!(
                "column `{}` must specify exactly one of `type`, `domain`, or `enum`",
                self.name
            ))),
        }
    }

    pub fn resolved_pg_type(&self) -> Result<&str, FormaError> {
        match (&self.pg_type, &self.domain, &self.enum_ref) {
            (Some(t), None, None) => Ok(t.as_str()),
            (None, Some(d), None) => Ok(d.as_str()),
            (None, None, Some(e)) => Ok(e.as_str()),
            _ => Err(FormaError::Validation(format!(
                "column `{}` must specify exactly one of `type`, `domain`, or `enum`",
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
pub struct TemporalForeignKeyDef {
    pub columns: Vec<String>,
    pub range_column: String,
    pub references_entity: String,
    pub references_columns: Vec<String>,
    pub references_range_column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_delete: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_update: Option<String>,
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

/// Permanent 1:1 optional extension table in the owning domain schema (`0526 §7.3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionalExtensionDef {
    pub table_name: String,
    pub column_name: String,
    pub type_ref: FormaTypeRef,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ExtensionMutationMode {
    Upsert { param: String },
    Clear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionMutationDef {
    pub extension: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_entity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id_param: Option<String>,
    #[serde(flatten)]
    pub mode: ExtensionMutationMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignKeyDef {
    pub columns: Vec<String>,
    pub references_entity: String,
    pub references_columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_delete: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_update: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniqueConstraintDef {
    pub columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexDef {
    pub name: String,
    #[serde(default = "default_index_method", skip_serializing_if = "is_btree")]
    pub method: String,
    pub expressions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DagGuardDef {
    pub source_column: String,
    pub target_column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation_column: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acyclic_relations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDef {
    pub summary: String,
    pub sql_body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectionColumnDef {
    pub name: String,
    pub pg_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectionTargetDef {
    pub entity: String,
    pub param_name: String,
    pub unique_columns: Vec<String>,
    pub columns: Vec<ProjectionColumnDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectionWriterDef {
    pub parent_entity: String,
    pub parent_id_param: String,
    pub targets: Vec<ProjectionTargetDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckConstraintDef {
    pub name: String,
    pub expr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityDef {
    #[serde(default)]
    pub aggregate_head: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub read_only_projection: bool,
    #[serde(default)]
    pub temporal_key: Option<TemporalKeyDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub temporal_foreign_keys: Vec<TemporalForeignKeyDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub foreign_keys: Vec<ForeignKeyDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unique_constraints: Vec<UniqueConstraintDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_constraints: Vec<CheckConstraintDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub indexes: Vec<IndexDef>,
    #[serde(default)]
    pub ledger: Option<LedgerDef>,
    #[serde(default)]
    pub columns: Vec<ColumnDef>,
    #[serde(default)]
    pub sidecars: Vec<SidecarDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<OptionalExtensionDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParamDef {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pg_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
    pub enum_ref: Option<String>,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub nullable: bool,
}

impl ParamDef {
    pub fn resolved_type_ref(&self) -> Result<FormaTypeRef, FormaError> {
        let builtin = if self.pg_type.trim().is_empty() {
            None
        } else {
            Some(self.pg_type.as_str())
        };
        match (builtin, &self.domain, &self.enum_ref) {
            (Some(t), None, None) => Ok(FormaTypeRef::Builtin(t.to_string())),
            (None, Some(d), None) => Ok(FormaTypeRef::Domain(d.clone())),
            (None, None, Some(e)) => Ok(FormaTypeRef::Enum(e.clone())),
            _ => Err(FormaError::Validation(format!(
                "param `{}` must specify exactly one of `pg_type`, `domain`, or `enum`",
                self.name
            ))),
        }
    }

    pub fn resolved_pg_type(&self) -> Result<&str, FormaError> {
        let builtin = if self.pg_type.trim().is_empty() {
            None
        } else {
            Some(self.pg_type.as_str())
        };
        match (builtin, &self.domain, &self.enum_ref) {
            (Some(t), None, None) => Ok(t),
            (None, Some(d), None) => Ok(d.as_str()),
            (None, None, Some(e)) => Ok(e.as_str()),
            _ => Err(FormaError::Validation(format!(
                "param `{}` must specify exactly one of `pg_type`, `domain`, or `enum`",
                self.name
            ))),
        }
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trgm_threshold_param: Option<String>,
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
    CreateEntity,
    UpdateEntity,
    InsertTemporal,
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub set_columns: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension_mutation: Option<ExtensionMutationDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dag_guard: Option<DagGuardDef>,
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
    enums: BTreeMap<String, EnumDef>,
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
    #[serde(default)]
    views: BTreeMap<String, ViewDef>,
    #[serde(default)]
    projection_writers: BTreeMap<String, ProjectionWriterDef>,
}

/// Canonical typed intermediate representation (`0508` §6.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormaIR {
    pub package: PackageMeta,
    pub domains: BTreeMap<String, DomainDef>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub enums: BTreeMap<String, EnumDef>,
    pub entities: BTreeMap<String, EntityDef>,
    pub queries: BTreeMap<String, QueryDef>,
    pub commands: BTreeMap<String, CommandDef>,
    pub events: BTreeMap<String, EventDef>,
    pub policies: BTreeMap<String, PolicyDef>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub views: BTreeMap<String, ViewDef>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub projection_writers: BTreeMap<String, ProjectionWriterDef>,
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
            enums: root.enums,
            entities: root.entities,
            queries: root.queries,
            commands: root.commands,
            events: root.events,
            policies: root.policies,
            views: root.views,
            projection_writers: root.projection_writers,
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
                    merge_unique(&mut ir.enums, frag.enums, "enum")?;
                    merge_unique(&mut ir.entities, frag.entities, "entity")?;
                    merge_unique(&mut ir.queries, frag.queries, "query")?;
                    merge_unique(&mut ir.commands, frag.commands, "command")?;
                    merge_unique(&mut ir.events, frag.events, "event")?;
                    merge_unique(&mut ir.policies, frag.policies, "policy")?;
                    merge_unique(&mut ir.views, frag.views, "view")?;
                    merge_unique(
                        &mut ir.projection_writers,
                        frag.projection_writers,
                        "projection_writer",
                    )?;
                }
            }
        }

        ir.validate()?;
        Ok(ir)
    }

    /// Parses `forma.toml` and `(filename, toml_src)` model fragments in memory (zero filesystem I/O)
    /// into one validated canonical `FormaIR`.
    pub fn load_from_toml_strings(
        manifest_toml: &str,
        model_tomls: &[(&str, &str)],
    ) -> Result<Self, FormaError> {
        let root: ModelFragment =
            toml::from_str(manifest_toml).map_err(|e| FormaError::ParseToml {
                path: PathBuf::from("forma.toml"),
                message: e.to_string(),
            })?;

        let package = root.package.ok_or_else(|| {
            FormaError::Validation("manifest forma.toml is missing `[package]` section".into())
        })?;

        let mut ir = Self {
            package,
            domains: root.domains,
            enums: root.enums,
            entities: root.entities,
            queries: root.queries,
            commands: root.commands,
            events: root.events,
            policies: root.policies,
            views: root.views,
            projection_writers: root.projection_writers,
        };

        let mut sorted: Vec<(&str, &str)> = model_tomls.to_vec();
        sorted.sort_by_key(|(name, _)| *name);

        for (name, src) in sorted {
            let frag: ModelFragment = toml::from_str(src).map_err(|e| FormaError::ParseToml {
                path: PathBuf::from(name),
                message: e.to_string(),
            })?;
            if frag.package.is_some() {
                return Err(FormaError::Validation(format!(
                    "model fragment {name} must not redefine `[package]`"
                )));
            }
            merge_unique(&mut ir.domains, frag.domains, "domain")?;
            merge_unique(&mut ir.enums, frag.enums, "enum")?;
            merge_unique(&mut ir.entities, frag.entities, "entity")?;
            merge_unique(&mut ir.queries, frag.queries, "query")?;
            merge_unique(&mut ir.commands, frag.commands, "command")?;
            merge_unique(&mut ir.events, frag.events, "event")?;
            merge_unique(&mut ir.policies, frag.policies, "policy")?;
            merge_unique(&mut ir.views, frag.views, "view")?;
            merge_unique(
                &mut ir.projection_writers,
                frag.projection_writers,
                "projection_writer",
            )?;
        }

        ir.validate()?;
        Ok(ir)
    }

    pub fn validate(&self) -> Result<(), FormaError> {
        self.validate_package_and_domains()?;
        self.validate_entities()?;
        self.validate_views()?;
        self.validate_projection_writers()?;
        self.validate_queries()?;
        self.validate_commands()?;
        self.validate_events_and_policies()?;
        Ok(())
    }

    fn validate_package_and_domains(&self) -> Result<(), FormaError> {
        validate_ident(&self.package.name, "package.name")?;
        validate_ident(&self.package.schema, "package.schema")?;
        if self.package.forma_ir_version.trim().is_empty() {
            return Err(FormaError::Validation(
                "package.forma_ir_version must be non-empty".into(),
            ));
        }
        for (name, domain) in &self.domains {
            validate_ident(name, "domain")?;
            validate_domain_def(name, domain)?;
        }
        for (name, enum_def) in &self.enums {
            validate_ident(name, "enum")?;
            validate_enum_def(name, enum_def)?;
        }
        Ok(())
    }

    fn validate_entities(&self) -> Result<(), FormaError> {
        for (name, entity) in &self.entities {
            validate_ident(name, "entity")?;
            validate_entity_columns(name, entity)?;
            validate_entity_temporal_key(name, entity)?;
            self.validate_entity_temporal_fks(name, entity)?;
            self.validate_entity_foreign_keys(name, entity)?;
            validate_entity_unique_constraints(name, entity)?;
            validate_entity_check_constraints(name, entity)?;
            validate_entity_indexes(name, entity)?;
            validate_entity_sidecars(name, entity)?;
            validate_entity_extensions(name, entity)?;
            validate_entity_ledger(entity)?;
        }
        Ok(())
    }

    fn validate_entity_temporal_fks(
        &self,
        name: &str,
        entity: &EntityDef,
    ) -> Result<(), FormaError> {
        for fk in &entity.temporal_foreign_keys {
            if fk.columns.is_empty() || fk.columns.len() != fk.references_columns.len() {
                return Err(FormaError::Validation(format!(
                    "entity `{name}` temporal_foreign_keys must have non-empty matching columns and references_columns"
                )));
            }
            for c in &fk.columns {
                validate_ident(c, "temporal_foreign_keys.columns")?;
                if !entity.columns.iter().any(|ec| ec.name == *c) {
                    return Err(FormaError::Validation(format!(
                        "entity `{name}` temporal foreign key column `{c}` not found on entity"
                    )));
                }
            }
            validate_ident(&fk.range_column, "temporal_foreign_keys.range_column")?;
            if !entity.columns.iter().any(|ec| ec.name == fk.range_column) {
                return Err(FormaError::Validation(format!(
                    "entity `{name}` temporal foreign key range column `{}` not found on entity",
                    fk.range_column
                )));
            }
            validate_ident(
                &fk.references_entity,
                "temporal_foreign_keys.references_entity",
            )?;
            let target = self.entities.get(&fk.references_entity).ok_or_else(|| {
                FormaError::Validation(format!(
                    "entity `{name}` temporal foreign key references unknown entity `{}`",
                    fk.references_entity
                ))
            })?;
            let target_tk = target.temporal_key.as_ref().ok_or_else(|| {
                FormaError::Validation(format!(
                    "entity `{name}` temporal foreign key target `{}` must declare a `temporal_key` (WITHOUT OVERLAPS)",
                    fk.references_entity
                ))
            })?;
            if target_tk.key_columns != fk.references_columns
                || target_tk.range_column != fk.references_range_column
            {
                return Err(FormaError::Validation(format!(
                    "entity `{name}` temporal foreign key target columns ({:?}, PERIOD {}) must match `{}` temporal_key ({:?}, PERIOD {})",
                    fk.references_columns,
                    fk.references_range_column,
                    fk.references_entity,
                    target_tk.key_columns,
                    target_tk.range_column
                )));
            }
            if let Some(action) = &fk.on_delete {
                validate_fk_action(action, "on_delete", name)?;
            }
            if let Some(action) = &fk.on_update {
                validate_fk_action(action, "on_update", name)?;
            }
        }
        Ok(())
    }

    fn validate_entity_foreign_keys(
        &self,
        name: &str,
        entity: &EntityDef,
    ) -> Result<(), FormaError> {
        for fk in &entity.foreign_keys {
            if fk.columns.is_empty() || fk.columns.len() != fk.references_columns.len() {
                return Err(FormaError::Validation(format!(
                    "entity `{name}` foreign_keys must have non-empty matching columns and references_columns"
                )));
            }
            for c in &fk.columns {
                validate_ident(c, "foreign_keys.columns")?;
                if !entity.columns.iter().any(|ec| ec.name == *c) {
                    return Err(FormaError::Validation(format!(
                        "entity `{name}` foreign key column `{c}` not found on entity"
                    )));
                }
            }
            validate_ident(&fk.references_entity, "foreign_keys.references_entity")?;
            let target = self.entities.get(&fk.references_entity).ok_or_else(|| {
                FormaError::Validation(format!(
                    "entity `{name}` foreign key references unknown entity `{}`",
                    fk.references_entity
                ))
            })?;
            for rc in &fk.references_columns {
                validate_ident(rc, "foreign_keys.references_columns")?;
                if rc != "public_id" && rc != "id" && !target.columns.iter().any(|ec| ec.name == *rc)
                {
                    return Err(FormaError::Validation(format!(
                        "entity `{name}` foreign key references unknown column `{}.{rc}`",
                        fk.references_entity
                    )));
                }
            }
            if let Some(action) = &fk.on_delete {
                validate_standard_fk_action(action, "on_delete", name)?;
            }
            if let Some(action) = &fk.on_update {
                validate_standard_fk_action(action, "on_update", name)?;
            }
        }
        Ok(())
    }

    fn validate_views(&self) -> Result<(), FormaError> {
        for (name, view) in &self.views {
            validate_ident(name, "view")?;
            if view.summary.trim().is_empty() {
                return Err(FormaError::Validation(format!(
                    "view `{name}` requires non-empty summary"
                )));
            }
            if view.sql_body.trim().is_empty() {
                return Err(FormaError::Validation(format!(
                    "view `{name}` requires non-empty sql_body"
                )));
            }
        }
        Ok(())
    }

    fn validate_projection_writers(&self) -> Result<(), FormaError> {
        for (name, writer) in &self.projection_writers {
            validate_ident(name, "projection_writer")?;
            validate_ident(&writer.parent_entity, "projection_writer.parent_entity")?;
            validate_ident(&writer.parent_id_param, "projection_writer.parent_id_param")?;
            if !self.entities.contains_key(&writer.parent_entity) {
                return Err(FormaError::Validation(format!(
                    "projection_writer `{name}` references unknown parent_entity `{}`",
                    writer.parent_entity
                )));
            }
            if writer.targets.is_empty() {
                return Err(FormaError::Validation(format!(
                    "projection_writer `{name}` requires at least one target"
                )));
            }
            let mut seen_params = BTreeSet::new();
            for t in &writer.targets {
                validate_ident(&t.entity, "projection_writer.target.entity")?;
                validate_ident(&t.param_name, "projection_writer.target.param_name")?;
                if !seen_params.insert(t.param_name.as_str()) {
                    return Err(FormaError::Validation(format!(
                        "projection_writer `{name}` has duplicate param_name `{}`",
                        t.param_name
                    )));
                }
                let target_ent = self.entities.get(&t.entity).ok_or_else(|| {
                    FormaError::Validation(format!(
                        "projection_writer `{name}` references unknown target entity `{}`",
                        t.entity
                    ))
                })?;
                if !target_ent.read_only_projection {
                    return Err(FormaError::Validation(format!(
                        "projection_writer `{name}` target entity `{}` must declare `read_only_projection = true`",
                        t.entity
                    )));
                }
                if t.unique_columns.is_empty() || t.columns.is_empty() {
                    return Err(FormaError::Validation(format!(
                        "projection_writer `{name}` target `{}` requires non-empty unique_columns and columns",
                        t.entity
                    )));
                }
                for uc in &t.unique_columns {
                    validate_ident(uc, "projection_writer.target.unique_columns")?;
                    if !target_ent.columns.iter().any(|c| c.name == *uc) {
                        return Err(FormaError::Validation(format!(
                            "projection_writer `{name}` target `{}` unique column `{uc}` not found",
                            t.entity
                        )));
                    }
                }
                for col in &t.columns {
                    validate_ident(&col.name, "projection_writer.target.columns.name")?;
                    if !target_ent.columns.iter().any(|c| c.name == col.name) {
                        return Err(FormaError::Validation(format!(
                            "projection_writer `{name}` target `{}` column `{}` not found",
                            t.entity, col.name
                        )));
                    }
                    if validate_pg_type(&col.pg_type, "projection_writer.target.columns.pg_type")
                        .is_err()
                    {
                        validate_domain_ref(
                            &col.pg_type,
                            "projection_writer.target.columns.pg_type",
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_queries(&self) -> Result<(), FormaError> {
        for (name, q) in &self.queries {
            validate_ident(name, "query")?;
            validate_mcp_tier(&q.mcp_tier, name)?;
            if q.summary.trim().is_empty() {
                return Err(FormaError::Validation(format!(
                    "query `{name}` requires non-empty summary"
                )));
            }
            for p in &q.params {
                validate_ident(&p.name, "query.param")?;
                validate_param_type(p, &format!("query.{name}.params.{}", p.name))?;
            }
            for r in &q.returns {
                validate_ident(&r.name, "query.return")?;
                validate_param_type(r, &format!("query.{name}.returns.{}", r.name))?;
            }
            if let Some(tp) = &q.trgm_threshold_param {
                validate_ident(tp, "query.trgm_threshold_param")?;
                let matched = q.params.iter().find(|p| p.name == *tp).ok_or_else(|| {
                    FormaError::Validation(format!(
                        "query `{name}` trgm_threshold_param `{tp}` does not match any query param"
                    ))
                })?;
                let pg_ty = matched.resolved_pg_type()?.trim().to_ascii_lowercase();
                if !matches!(
                    pg_ty.as_str(),
                    "real" | "float4" | "double precision" | "float8" | "numeric"
                ) {
                    return Err(FormaError::Validation(format!(
                        "query `{name}` trgm_threshold_param `{tp}` must have a numeric/float pg_type, got `{pg_ty}`"
                    )));
                }
            }
        }
        Ok(())
    }

    fn validate_commands(&self) -> Result<(), FormaError> {
        for (name, c) in &self.commands {
            validate_ident(name, "command")?;
            validate_mcp_tier(&c.mcp_tier, name)?;
            validate_outbox_intent_type(&c.outbox_intent_type)?;
            for p in &c.params {
                validate_ident(&p.name, "command.param")?;
                validate_param_type(p, &format!("command.{name}.params.{}", p.name))?;
            }
            let entity = self.entities.get(&c.entity).ok_or_else(|| {
                FormaError::Validation(format!(
                    "command `{name}` references unknown entity `{}`",
                    c.entity
                ))
            })?;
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
            validate_command_set_columns(name, c, entity)?;
            self.validate_command_extension_mutation(name, c)?;
            validate_command_dag_guard(name, c, entity)?;
            validate_generic_command(name, c, entity)?;
        }
        Ok(())
    }

    fn validate_events_and_policies(&self) -> Result<(), FormaError> {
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

    fn validate_command_extension_mutation(
        &self,
        cmd_name: &str,
        cmd: &CommandDef,
    ) -> Result<(), FormaError> {
        let Some(ext_mut) = &cmd.extension_mutation else {
            return Ok(());
        };
        validate_ident(&ext_mut.extension, "command.extension_mutation.extension")?;
        let target_entity_name = ext_mut.parent_entity.as_deref().unwrap_or(&cmd.entity);
        validate_ident(target_entity_name, "command.extension_mutation.parent_entity")?;
        let target_entity = self.entities.get(target_entity_name).ok_or_else(|| {
            FormaError::Validation(format!(
                "command `{cmd_name}` extension_mutation references unknown entity `{target_entity_name}`"
            ))
        })?;
        if !target_entity
            .extensions
            .iter()
            .any(|e| e.table_name == ext_mut.extension)
        {
            return Err(FormaError::Validation(format!(
                "command `{cmd_name}` extension_mutation references unknown extension `{}` on entity `{target_entity_name}`",
                ext_mut.extension
            )));
        }
        if target_entity_name != cmd.entity {
            let pid_param = ext_mut.parent_id_param.as_deref().ok_or_else(|| {
                FormaError::Validation(format!(
                    "command `{cmd_name}` cross-entity extension_mutation requires `parent_id_param`"
                ))
            })?;
            validate_ident(pid_param, "command.extension_mutation.parent_id_param")?;
            let valid_pid = cmd.params.iter().any(|p| {
                p.name == pid_param
                    && p.resolved_pg_type()
                        .is_ok_and(|t| t.trim().eq_ignore_ascii_case("uuid"))
            });
            if !valid_pid {
                return Err(FormaError::Validation(format!(
                    "command `{cmd_name}` extension_mutation parent_id_param `{pid_param}` must be a `uuid` parameter"
                )));
            }
        }
        if let ExtensionMutationMode::Upsert { param } = &ext_mut.mode {
            validate_ident(param, "command.extension_mutation.param")?;
            if !cmd.params.iter().any(|p| p.name == *param) {
                return Err(FormaError::Validation(format!(
                    "command `{cmd_name}` extension_mutation param `{param}` not found in command params"
                )));
            }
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

#[cfg(test)]
mod fragment_enum_tests {
    use super::FormaIR;

    #[test]
    fn load_from_toml_strings_merges_fragment_enums_and_rejects_duplicates() {
        let manifest = r#"
[package]
name = "sample"
schema = "sample"
forma_ir_version = "3.0"
rust_crate = "pgaaf-decision-sample"
"#;
        let model = r#"
[enums.item_state]
labels = ["open", "closed"]
"#;
        let ir = FormaIR::load_from_toml_strings(manifest, &[("models/item.toml", model)])
            .expect("fragment enum must merge in load_from_toml_strings");
        assert!(ir.enums.contains_key("item_state"));

        let dup_err = FormaIR::load_from_toml_strings(
            manifest,
            &[("models/a.toml", model), ("models/b.toml", model)],
        )
        .expect_err("duplicate enum across fragments must fail");
        assert!(dup_err.to_string().contains("item_state"));
    }

    #[test]
    fn load_from_manifest_and_toml_strings_produce_identical_ir() {
        let root = std::env::temp_dir().join(format!(
            "pgaaf_forma_ir_parity_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock")
                .as_nanos()
        ));
        let models_dir = root.join("models");
        std::fs::create_dir_all(&models_dir).expect("create temp models dir");

        let manifest = r#"
[package]
name = "parity_sample"
schema = "parity_sample"
forma_ir_version = "3.0"
rust_crate = "pgaaf-decision-parity-sample"
"#;
        let model = r#"
[domains.short_code]
base = "text"
min_len = 2
max_len = 16
ascii_pattern = "^[A-Z0-9_-]+$"

[enums.item_state]
labels = ["draft", "active", "archived"]
"#;
        let manifest_path = root.join("forma.toml");
        std::fs::write(&manifest_path, manifest).expect("write manifest");
        std::fs::write(models_dir.join("item.toml"), model).expect("write model");

        let from_disk = FormaIR::load_from_manifest(&manifest_path).expect("load_from_manifest");
        let from_mem =
            FormaIR::load_from_toml_strings(manifest, &[("models/item.toml", model)])
                .expect("load_from_toml_strings");
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(
            serde_json::to_value(&from_disk).expect("serialize disk IR"),
            serde_json::to_value(&from_mem).expect("serialize mem IR"),
            "load_from_manifest and load_from_toml_strings must produce identical FormaIR"
        );
    }

    #[test]
    fn extract_ast_projection_and_bounded_ident_work() {
        let manifest = r#"
[package]
name = "sample_graph"
schema = "sample_graph"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/sample_graph"

[domains.node_title]
base = "text"
trim = true
min_len = 1
max_len = 80

[enums.edge_kind]
labels = ["depends_on", "relates_to"]
"#;
        let model = r#"
[entities.node]
aggregate_head = true
columns = [
  { name = "title", domain = "sample_graph.node_title" },
]
indexes = [
  { name = "node_title_trgm_idx", method = "gin", expressions = ["title public.gin_trgm_ops"] },
]

[entities.edge]
aggregate_head = false
columns = [
  { name = "source_id", type = "uuid" },
  { name = "target_id", type = "uuid" },
  { name = "kind", enum = "sample_graph.edge_kind" },
]
foreign_keys = [
  { columns = ["source_id"], references_entity = "node", references_columns = ["public_id"], on_delete = "RESTRICT" },
  { columns = ["target_id"], references_entity = "node", references_columns = ["public_id"], on_delete = "RESTRICT" },
]
unique_constraints = [
  { columns = ["source_id", "target_id", "kind"] },
]

[views.v_nodes]
summary = "Read-only node view."
sql_body = "SELECT n.public_id, n.title FROM sample_graph.node n"

[commands.link_nodes]
summary = "Link two nodes."
required_roles = ["sample_op"]
idempotent = true
entity = "edge"
kind = "create_entity"
outbox_intent_type = "sample_graph.edge.created"
params = [
  { name = "idempotency_key", pg_type = "text" },
  { name = "source_id", pg_type = "uuid" },
  { name = "target_id", pg_type = "uuid" },
  { name = "kind", enum = "sample_graph.edge_kind" },
]

[commands.link_nodes.dag_guard]
source_column = "source_id"
target_column = "target_id"
relation_column = "kind"
acyclic_relations = ["depends_on"]
"#;
        let ir = FormaIR::load_from_toml_strings(manifest, &[("models/graph.toml", model)])
            .expect("valid graph IR");
        let pkg = crate::FormaPackage::compile_ir(&ir).expect("compile graph IR");
        assert!(pkg.core_sql_bundle.contains("USING gin (title public.gin_trgm_ops)"));
        assert!(pkg.core_sql_bundle.contains("CREATE OR REPLACE VIEW sample_graph.v_nodes"));
        assert!(pkg.core_sql_bundle.contains("WITH RECURSIVE walk(node_id)"));
        assert!(pkg.core_sql_bundle.contains("WITH RECURSIVE walk(node_id) AS"));
        assert!(!pkg.core_sql_bundle.contains("UNION ALL"));
        assert!(
            pkg.core_sql_bundle
                .contains("current_setting('transaction_isolation') = 'repeatable read'")
        );
        assert!(pkg.core_sql_bundle.contains("ERRCODE = '0A000'"));

        let overlong_entity = "e".repeat(64);
        let overlong_model = format!(
            "[entities.{overlong_entity}]\naggregate_head = true\ncolumns = [{{ name = \"title\", type = \"text\" }}]\n"
        );
        assert!(
            FormaIR::load_from_toml_strings(manifest, &[("models/overlong.toml", &overlong_model)])
                .is_err(),
            "64-byte entity name must fail Forma validation to match atelier.schema_ident"
        );

        let ast = crate::extract_ast_projection(&ir);
        assert_eq!(ast.entities.len(), 2);
        assert_eq!(ast.columns.len(), 4);
        assert_eq!(ast.types.len(), 2);
        assert_eq!(ast.operations.len(), 1);

        let long_name = "a".repeat(80);
        let bounded = crate::codegen_sql::bounded_pg_ident(&long_name, "fk");
        assert!(bounded.len() <= 63);
        assert!(bounded.ends_with("_fk"));
    }
}
