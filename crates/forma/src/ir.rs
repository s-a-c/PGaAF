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
            if domain.pg_type.trim().is_empty() || domain.check.trim().is_empty() {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` requires non-empty pg_type and check"
                )));
            }
            validate_pg_type(&domain.pg_type, &format!("domain.{name}.pg_type"))?;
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
                validate_pg_type(&p.pg_type, &format!("query.{name}.params.{}.pg_type", p.name))?;
            }
            for r in &q.returns {
                validate_ident(&r.name, "query.return")?;
                validate_pg_type(
                    &r.pg_type,
                    &format!("query.{name}.returns.{}.pg_type", r.name),
                )?;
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
                validate_pg_type(
                    &p.pg_type,
                    &format!("command.{name}.params.{}.pg_type", p.name),
                )?;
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
        let _ = col.resolved_pg_type()?;
        if let Some(pg_type) = &col.pg_type {
            validate_pg_type(pg_type, &format!("entity.{name}.{}.pg_type", col.name))?;
        }
        if let Some(domain_ref) = &col.domain {
            validate_domain_ref(domain_ref, &format!("entity.{name}.{}.domain", col.name))?;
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

fn is_bare_pg_type(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }
    if !trimmed.bytes().all(|b| {
        b.is_ascii_lowercase()
            || b.is_ascii_digit()
            || matches!(b, b'_' | b' ' | b',' | b'(' | b')' | b'[' | b']')
    }) {
        return false;
    }
    let Ok(sqlparser::ast::Statement::Query(q)) =
        crate::linter::parse_single_statement(&format!("SELECT CAST(NULL AS {trimmed})"))
    else {
        return false;
    };
    if q.with.is_some()
        || q.limit.is_some()
        || q.offset.is_some()
        || q.fetch.is_some()
        || q.order_by.is_some()
        || !q.locks.is_empty()
    {
        return false;
    }
    let sqlparser::ast::SetExpr::Select(sel) = q.body.as_ref() else {
        return false;
    };
    if sel.into.is_some()
        || !sel.from.is_empty()
        || sel.selection.is_some()
        || sel.having.is_some()
        || sel.distinct.is_some()
        || !sel.named_window.is_empty()
        || sel.projection.len() != 1
    {
        return false;
    }
    matches!(
        &sel.projection[0],
        sqlparser::ast::SelectItem::UnnamedExpr(sqlparser::ast::Expr::Cast { expr, .. })
            if matches!(expr.as_ref(), sqlparser::ast::Expr::Value(sqlparser::ast::Value::Null))
    )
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

fn validate_generic_command(
    name: &str,
    cmd: &CommandDef,
    entity: &EntityDef,
) -> Result<(), FormaError> {
    match cmd.kind {
        CommandKind::CreateWorkItem | CommandKind::AssignWorkItem | CommandKind::ReserveSlot => {
            Ok(())
        }
        CommandKind::CreateEntity => {
            ensure_idempotency_key_param(name, cmd)?;
            for p in &cmd.params {
                validate_ident(&p.name, "command.param")?;
                if p.name == "idempotency_key" {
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
                p.name == target_id_param && p.pg_type.trim().eq_ignore_ascii_case("uuid")
            });
            if !has_target_id {
                return Err(FormaError::Validation(format!(
                    "command `{name}` (update_entity) requires a `uuid` target id param named `{target_id_param}`"
                )));
            }
            let has_expected_seq = cmd.params.iter().any(|p| {
                p.name == "expected_ledger_seq"
                    && matches!(
                        p.pg_type.trim().to_ascii_lowercase().as_str(),
                        "bigint" | "int8"
                    )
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
                if p.name == "idempotency_key" {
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
                        "temporal_key": {
                            "type": "object",
                            "required": ["key_columns", "range_column"],
                            "properties": {
                                "key_columns": { "type": "array", "items": { "type": "string" } },
                                "range_column": { "type": "string" }
                            }
                        },
                        "temporal_foreign_keys": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": [
                                    "columns",
                                    "range_column",
                                    "references_entity",
                                    "references_columns",
                                    "references_range_column"
                                ],
                                "properties": {
                                    "columns": { "type": "array", "items": { "type": "string" } },
                                    "range_column": { "type": "string" },
                                    "references_entity": { "type": "string" },
                                    "references_columns": { "type": "array", "items": { "type": "string" } },
                                    "references_range_column": { "type": "string" },
                                    "on_delete": { "type": "string" },
                                    "on_update": { "type": "string" }
                                }
                            }
                        },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_bare_pg_type_accepts_bare_types_only() {
        let valid = [
            "text",
            "uuid",
            "smallint",
            "numeric(12,2)",
            "character varying (160)",
            "timestamp with time zone",
            "text[]",
            "tstzrange",
        ];
        for ty in valid {
            assert!(is_bare_pg_type(ty), "expected valid bare pg_type: `{ty}`");
        }

        let invalid = [
            "text default now",
            "text unique",
            "text generated always as identity",
            "tstzrange null",
            "text[] default 'x'",
            "\"text\"",
            "pg_catalog.text",
            "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --",
        ];
        for ty in invalid {
            assert!(!is_bare_pg_type(ty), "expected invalid pg_type: `{ty}`");
        }
    }
}
