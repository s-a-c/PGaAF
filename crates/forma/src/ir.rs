pub use crate::ir_schema::forma_ir_json_schema;
use crate::ir_schema::{is_bare_pg_type, validate_ascii_pattern_msg, validate_ident_msg};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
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

fn is_false(b: &bool) -> bool {
    !*b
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
pub struct EntityDef {
    #[serde(default)]
    pub aggregate_head: bool,
    #[serde(default)]
    pub temporal_key: Option<TemporalKeyDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub temporal_foreign_keys: Vec<TemporalForeignKeyDef>,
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
        }

        ir.validate()?;
        Ok(ir)
    }

    pub fn validate(&self) -> Result<(), FormaError> {
        self.validate_package_and_domains()?;
        self.validate_entities()?;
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

fn validate_entity_columns(name: &str, entity: &EntityDef) -> Result<(), FormaError> {
    for col in &entity.columns {
        validate_ident(&col.name, "column")?;
        if col.nullable {
            return Err(FormaError::Validation(format!(
                "Axiom A3 forbids nullable column `{name}.{}`",
                col.name
            )));
        }
        let _ = col.resolved_type_ref()?;
        if let Some(pg_type) = &col.pg_type {
            validate_pg_type(pg_type, &format!("entity.{name}.{}.pg_type", col.name))?;
        }
        if let Some(domain_ref) = &col.domain {
            validate_domain_ref(domain_ref, &format!("entity.{name}.{}.domain", col.name))?;
        }
        if let Some(enum_ref) = &col.enum_ref {
            validate_domain_ref(enum_ref, &format!("entity.{name}.{}.enum", col.name))?;
        }
    }
    Ok(())
}

fn validate_entity_temporal_key(name: &str, entity: &EntityDef) -> Result<(), FormaError> {
    let Some(tk) = &entity.temporal_key else {
        return Ok(());
    };
    if tk.key_columns.is_empty() {
        return Err(FormaError::Validation(format!(
            "entity `{name}` temporal_key requires at least one key column"
        )));
    }
    for kcol in &tk.key_columns {
        validate_ident(kcol, "temporal_key.key_columns")?;
    }
    validate_ident(&tk.range_column, "temporal_key.range_column")
}

fn validate_domain_def(name: &str, domain: &DomainDef) -> Result<(), FormaError> {
    if !domain.is_structured() {
        return Err(FormaError::Validation(format!(
            "domain `{name}` must declare at least one structured constraint"
        )));
    }
    validate_structured_domain_def(name, domain)
}

fn validate_structured_domain_def(name: &str, domain: &DomainDef) -> Result<(), FormaError> {
    let base = domain.base.as_deref().unwrap_or("text").trim();
    match base {
        "text" => {
            if domain.int_range.is_some() {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` with base `text` cannot declare `int_range`"
                )));
            }
            if !domain.trim
                && domain.min_len.is_none()
                && domain.max_len.is_none()
                && domain.ascii_pattern.is_none()
            {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` with base `text` requires at least one of trim, min_len, max_len, or ascii_pattern"
                )));
            }
            if let (Some(min), Some(max)) = (domain.min_len, domain.max_len)
                && min > max
            {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` min_len ({min}) exceeds max_len ({max})"
                )));
            }
            if let Some(pat) = &domain.ascii_pattern {
                validate_ascii_pattern(pat, &format!("domain.{name}.ascii_pattern"))?;
            }
            Ok(())
        }
        "smallint" | "integer" | "bigint" => {
            if domain.trim
                || domain.min_len.is_some()
                || domain.max_len.is_some()
                || domain.ascii_pattern.is_some()
            {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` with integer base `{base}` cannot declare string constraints"
                )));
            }
            let Some([min, max]) = domain.int_range else {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` with integer base `{base}` requires `int_range = [min, max]`"
                )));
            };
            if min > max {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` int_range min ({min}) exceeds max ({max})"
                )));
            }
            let (type_min, type_max) = match base {
                "smallint" => (i64::from(i16::MIN), i64::from(i16::MAX)),
                "integer" => (i64::from(i32::MIN), i64::from(i32::MAX)),
                _ => (i64::MIN, i64::MAX),
            };
            if min < type_min || max > type_max {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` int_range [{min}, {max}] exceeds `{base}` bounds [{type_min}, {type_max}]"
                )));
            }
            Ok(())
        }
        other => Err(FormaError::Validation(format!(
            "domain `{name}` has unsupported structured base `{other}`; expected text|smallint|integer|bigint"
        ))),
    }
}

fn validate_enum_def(name: &str, enum_def: &EnumDef) -> Result<(), FormaError> {
    if enum_def.labels.is_empty() {
        return Err(FormaError::Validation(format!(
            "enum `{name}` must declare at least one label"
        )));
    }
    let mut seen = BTreeSet::new();
    for label in &enum_def.labels {
        validate_ident(label, &format!("enum.{name}.labels"))?;
        if !seen.insert(label.as_str()) {
            return Err(FormaError::Validation(format!(
                "enum `{name}` contains duplicate label `{label}`"
            )));
        }
    }
    Ok(())
}

fn validate_entity_extensions(name: &str, entity: &EntityDef) -> Result<(), FormaError> {
    let mut seen_tables = BTreeSet::new();
    let mut seen_cols = BTreeSet::new();
    for ext in &entity.extensions {
        validate_ident(&ext.table_name, &format!("entity.{name}.extensions.table_name"))?;
        validate_ident(&ext.column_name, &format!("entity.{name}.extensions.column_name"))?;
        if !seen_tables.insert(ext.table_name.as_str()) {
            return Err(FormaError::Validation(format!(
                "entity `{name}` declares duplicate extension table `{}`",
                ext.table_name
            )));
        }
        if !seen_cols.insert(ext.column_name.as_str())
            || entity.columns.iter().any(|c| c.name == ext.column_name)
        {
            return Err(FormaError::Validation(format!(
                "entity `{name}` extension column `{}` collides with an existing column",
                ext.column_name
            )));
        }
        validate_type_ref(
            &ext.type_ref,
            &format!("entity.{name}.extensions.{}.type_ref", ext.table_name),
        )?;
    }
    Ok(())
}

fn validate_type_ref(tr: &FormaTypeRef, field: &str) -> Result<(), FormaError> {
    match tr {
        FormaTypeRef::Builtin(t) => validate_pg_type(t, field),
        FormaTypeRef::Domain(d) | FormaTypeRef::Enum(d) => validate_domain_ref(d, field),
    }
}

fn validate_param_type(p: &ParamDef, field: &str) -> Result<(), FormaError> {
    let tr = p.resolved_type_ref()?;
    validate_type_ref(&tr, &format!("{field}.pg_type"))
}

/// Hand-written portable ASCII regex validator (`0526 §7.4`, zero `regex` dependency in `pgaaf-forma`).
pub fn validate_ascii_pattern(pat: &str, field: &str) -> Result<(), FormaError> {
    validate_ascii_pattern_msg(pat, field).map_err(FormaError::Validation)
}

fn validate_entity_sidecars(name: &str, entity: &EntityDef) -> Result<(), FormaError> {
    for sc in &entity.sidecars {
        validate_ident(&sc.attribute, "sidecar.attribute")?;
        validate_pg_type(
            &sc.pg_type,
            &format!("sidecar.{name}__{}.pg_type", sc.attribute),
        )?;
    }
    Ok(())
}

fn validate_entity_ledger(entity: &EntityDef) -> Result<(), FormaError> {
    let Some(ledger) = &entity.ledger else {
        return Ok(());
    };
    validate_ident(&ledger.table_name, "ledger.table_name")?;
    if ledger.partitions.is_empty() {
        return Err(FormaError::Validation(format!(
            "ledger `{}` must declare at least one initial partition",
            ledger.table_name
        )));
    }
    for part in &ledger.partitions {
        validate_partition_suffix(&part.suffix)?;
        validate_partition_bound(&part.from, "partition.from")?;
        validate_partition_bound(&part.to, "partition.to")?;
    }
    Ok(())
}

fn validate_command_set_columns(
    name: &str,
    c: &CommandDef,
    entity: &EntityDef,
) -> Result<(), FormaError> {
    for (col_name, expr) in &c.set_columns {
        validate_ident(col_name, "command.set_columns")?;
        if expr.trim().is_empty() {
            return Err(FormaError::Validation(format!(
                "command `{name}` set_columns `{col_name}` must have a non-empty SQL expression"
            )));
        }
        if !entity
            .columns
            .iter()
            .any(|col| col.name == *col_name && col.generated_virtual.is_none())
        {
            return Err(FormaError::Validation(format!(
                "command `{name}` set_columns `{col_name}` does not map to a writable column on entity `{}`",
                c.entity
            )));
        }
    }
    Ok(())
}

fn validate_ident(ident: &str, field: &str) -> Result<(), FormaError> {
    validate_ident_msg(ident, field).map_err(FormaError::Validation)
}

fn validate_pg_type(pg_type: &str, field: &str) -> Result<(), FormaError> {
    if !is_bare_pg_type(pg_type) {
        return Err(FormaError::Validation(format!(
            "invalid pg_type `{pg_type}` for {field}"
        )));
    }
    Ok(())
}

fn validate_domain_ref(domain_ref: &str, field: &str) -> Result<(), FormaError> {
    let parts: Vec<&str> = domain_ref.split('.').collect();
    if parts.is_empty() || parts.len() > 2 {
        return Err(FormaError::Validation(format!(
            "invalid domain reference `{domain_ref}` for {field}"
        )));
    }
    for part in parts {
        validate_ident(part, field)?;
    }
    Ok(())
}

fn validate_partition_suffix(suffix: &str) -> Result<(), FormaError> {
    let valid = !suffix.is_empty()
        && suffix
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !valid {
        return Err(FormaError::Validation(format!(
            "invalid partition.suffix `{suffix}`"
        )));
    }
    Ok(())
}

fn validate_partition_bound(bound: &str, field: &str) -> Result<(), FormaError> {
    let valid = (10..=25).contains(&bound.len())
        && bound
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b':' | b'+' | b' '));
    if !valid {
        return Err(FormaError::Validation(format!(
            "invalid {field} `{bound}`"
        )));
    }
    Ok(())
}

fn validate_outbox_intent_type(intent: &str) -> Result<(), FormaError> {
    let parts: Vec<&str> = intent.split('.').collect();
    if parts.is_empty()
        || parts
            .iter()
            .any(|p| validate_ident(p, "outbox_intent_type").is_err())
    {
        return Err(FormaError::Validation(format!(
            "invalid outbox_intent_type `{intent}`"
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

fn validate_fk_action(action: &str, field: &str, entity: &str) -> Result<(), FormaError> {
    let norm = action.trim().to_ascii_uppercase();
    if norm == "NO ACTION" {
        Ok(())
    } else {
        Err(FormaError::Validation(format!(
            "entity `{entity}` temporal foreign key has unsupported PG 19 PERIOD `{field}` action `{action}`; only `NO ACTION` is supported"
        )))
    }
}

fn ext_mutation_param(cmd: &CommandDef) -> Option<&str> {
    match &cmd.extension_mutation {
        Some(em) => match &em.mode {
            ExtensionMutationMode::Upsert { param } => Some(param.as_str()),
            ExtensionMutationMode::Clear => None,
        },
        None => None,
    }
}

fn validate_generic_command(
    name: &str,
    cmd: &CommandDef,
    entity: &EntityDef,
) -> Result<(), FormaError> {
    let ext_param = ext_mutation_param(cmd);
    match cmd.kind {
        CommandKind::CreateWorkItem | CommandKind::AssignWorkItem | CommandKind::ReserveSlot => {
            Ok(())
        }
        CommandKind::CreateEntity => {
            ensure_idempotency_key_param(name, cmd)?;
            for p in &cmd.params {
                validate_ident(&p.name, "command.param")?;
                if p.name == "idempotency_key" || ext_param == Some(p.name.as_str()) {
                    continue;
                }
                if !entity
                    .columns
                    .iter()
                    .any(|col| col.name == p.name && col.generated_virtual.is_none())
                {
                    return Err(FormaError::Validation(format!(
                        "command `{name}` (create_entity) param `{}` does not map to a writable column on entity `{}`",
                        p.name, cmd.entity
                    )));
                }
            }
            Ok(())
        }
        CommandKind::UpdateEntity => {
            if !entity.aggregate_head {
                return Err(FormaError::Validation(format!(
                    "command `{name}` (update_entity) must target an entity with `aggregate_head = true` (`{}` is not an aggregate head)",
                    cmd.entity
                )));
            }
            ensure_idempotency_key_param(name, cmd)?;
            let target_id_param = format!("{}_id", cmd.entity);
            let has_target_id = cmd.params.iter().any(|p| {
                p.name == target_id_param
                    && p.resolved_pg_type()
                        .is_ok_and(|t| t.trim().eq_ignore_ascii_case("uuid"))
            });
            if !has_target_id {
                return Err(FormaError::Validation(format!(
                    "command `{name}` (update_entity) requires a `uuid` target id param named `{target_id_param}`"
                )));
            }
            let has_expected_seq = cmd.params.iter().any(|p| {
                p.name == "expected_ledger_seq"
                    && p.resolved_pg_type().is_ok_and(|t| {
                        matches!(t.trim().to_ascii_lowercase().as_str(), "bigint" | "int8")
                    })
            });
            if !has_expected_seq {
                return Err(FormaError::Validation(format!(
                    "command `{name}` (update_entity) requires a `bigint` param named `expected_ledger_seq`"
                )));
            }
            for p in &cmd.params {
                validate_ident(&p.name, "command.param")?;
                if p.name == "idempotency_key"
                    || p.name == target_id_param
                    || p.name == "expected_ledger_seq"
                    || ext_param == Some(p.name.as_str())
                {
                    continue;
                }
                if !entity
                    .columns
                    .iter()
                    .any(|col| col.name == p.name && col.generated_virtual.is_none())
                {
                    return Err(FormaError::Validation(format!(
                        "command `{name}` (update_entity) param `{}` does not map to a writable column on entity `{}`",
                        p.name, cmd.entity
                    )));
                }
            }
            Ok(())
        }
        CommandKind::InsertTemporal => {
            if entity.temporal_key.is_none() {
                return Err(FormaError::Validation(format!(
                    "command `{name}` (insert_temporal) must target an entity with `temporal_key` (`{}` has none)",
                    cmd.entity
                )));
            }
            ensure_idempotency_key_param(name, cmd)?;
            for p in &cmd.params {
                validate_ident(&p.name, "command.param")?;
                if p.name == "idempotency_key" || ext_param == Some(p.name.as_str()) {
                    continue;
                }
                if !entity
                    .columns
                    .iter()
                    .any(|col| col.name == p.name && col.generated_virtual.is_none())
                {
                    return Err(FormaError::Validation(format!(
                        "command `{name}` (insert_temporal) param `{}` does not map to a writable column on entity `{}`",
                        p.name, cmd.entity
                    )));
                }
            }
            Ok(())
        }
    }
}

fn ensure_idempotency_key_param(name: &str, cmd: &CommandDef) -> Result<(), FormaError> {
    if !cmd.params.iter().any(|p| p.name == "idempotency_key") {
        return Err(FormaError::Validation(format!(
            "command `{name}` requires an `idempotency_key` parameter"
        )));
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
}
