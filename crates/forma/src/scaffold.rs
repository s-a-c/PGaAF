#![forbid(unsafe_code)]

use crate::ir::{FORMA_IR_VERSION, FormaError, FormaIR};
use crate::package::FormaPackage;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const RESERVED_SCHEMAS: &[&str] = &[
    "runtime",
    "desk",
    "atelier",
    "public",
    "migration_staging",
    "information_schema",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaffoldTemplate {
    Minimal,
    Temporal,
}

impl ScaffoldTemplate {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Temporal => "temporal",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, FormaError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "minimal" => Ok(Self::Minimal),
            "temporal" => Ok(Self::Temporal),
            other => Err(FormaError::Validation(format!(
                "unknown scaffold template `{other}` (expected `minimal` or `temporal`)"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaffoldOptions {
    pub app_name: String,
    pub schema: String,
    pub entity: String,
    pub template: ScaffoldTemplate,
    pub rust_crate: Option<String>,
    pub force: bool,
    pub dry_run: bool,
}

impl ScaffoldOptions {
    pub fn new(app_name: impl Into<String>, template: ScaffoldTemplate) -> Self {
        let app_name = app_name.into();
        let schema = app_name.clone();
        Self {
            app_name,
            schema,
            entity: "item".to_string(),
            template,
            rust_crate: None,
            force: false,
            dry_run: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaffoldedFile {
    pub relative_path: PathBuf,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaffoldResult {
    pub app_name: String,
    pub schema: String,
    pub entity: String,
    pub template: ScaffoldTemplate,
    pub app_dir: PathBuf,
    pub files: Vec<ScaffoldedFile>,
    pub package_sha256: String,
    pub dry_run: bool,
}

fn validate_ident(label: &str, value: &str) -> Result<(), FormaError> {
    if value.is_empty() || value.len() > 48 {
        return Err(FormaError::Validation(format!(
            "{label} `{value}` must be 1..=48 characters"
        )));
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_lowercase() {
        return Err(FormaError::Validation(format!(
            "{label} `{value}` must start with a lowercase ASCII letter"
        )));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
    {
        return Err(FormaError::Validation(format!(
            "{label} `{value}` must use lowercase ASCII snake_case"
        )));
    }
    Ok(())
}

fn validate_options(opts: &ScaffoldOptions) -> Result<(), FormaError> {
    validate_ident("app name", &opts.app_name)?;
    validate_ident("schema", &opts.schema)?;
    validate_ident("entity", &opts.entity)?;

    if RESERVED_SCHEMAS.contains(&opts.schema.as_str()) || opts.schema.starts_with("pg_") {
        return Err(FormaError::Validation(format!(
            "reserved target schema `{}` cannot be scaffolded",
            opts.schema
        )));
    }
    Ok(())
}

fn title_case(snake: &str) -> String {
    snake
        .split('_')
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn render_manifest_toml(opts: &ScaffoldOptions) -> String {
    let rust_crate = opts
        .rust_crate
        .clone()
        .unwrap_or_else(|| format!("crates/decisions/{}", opts.app_name));
    let rust_crate_toml = toml::Value::String(rust_crate).to_string();
    format!(
        r#"[package]
name = "{app}"
schema = "{schema}"
forma_ir_version = "{ir_ver}"
rust_crate = {rust_crate_toml}

[domains.{entity}_title]
base = "text"
trim = true
min_len = 1
max_len = 200

[enums.{entity}_status]
labels = ["open", "active", "done"]
"#,
        app = opts.app_name,
        schema = opts.schema,
        ir_ver = FORMA_IR_VERSION,
        entity = opts.entity,
    )
}

fn render_models_toml(opts: &ScaffoldOptions) -> String {
    let schema = &opts.schema;
    let entity = &opts.entity;
    let mut out = format!(
        r#"[entities.{entity}]
aggregate_head = true
columns = [
  {{ name = "title", domain = "{schema}.{entity}_title" }},
  {{ name = "status", enum = "{schema}.{entity}_status", default = "'open'" }},
]

[entities.{entity}.ledger]
table_name = "{entity}_fact"
partition_interval = "yearly"
partitions = [
  {{ suffix = "2026", from = "2026-01-01 00:00:00+00", to = "2027-01-01 00:00:00+00" }},
  {{ suffix = "2027", from = "2027-01-01 00:00:00+00", to = "2028-01-01 00:00:00+00" }},
]
"#
    );

    if opts.template == ScaffoldTemplate::Temporal {
        out.push_str(&format!(
            r#"
[entities.{entity}_window]
aggregate_head = false
columns = [
  {{ name = "{entity}_id", type = "uuid" }},
  {{ name = "scheduled_during", domain = "runtime.bounded_tstzrange" }},
  {{ name = "slot_label", domain = "{schema}.{entity}_title" }},
]
foreign_keys = [
  {{ columns = ["{entity}_id"], references_entity = "{entity}", references_columns = ["public_id"], on_delete = "RESTRICT" }},
]

[entities.{entity}_window.temporal_key]
key_columns = ["{entity}_id"]
range_column = "scheduled_during"
"#
        ));
    }

    out.push_str(&format!(
        r#"
[queries.list_{entity}s]
summary = "List {entity} records in the active tenant and app instance."
required_roles = ["{schema}_viewer", "{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "core"
resource_key_columns = []
params = []
returns = [
  {{ name = "{entity}_id", pg_type = "uuid" }},
  {{ name = "title", domain = "{schema}.{entity}_title" }},
  {{ name = "status", enum = "{schema}.{entity}_status" }},
  {{ name = "ledger_seq", pg_type = "bigint" }},
]
sql_body = """
SELECT
    e.public_id,
    e.title,
    e.status,
    e.ledger_seq
FROM {schema}.{entity} e
ORDER BY e.created_at DESC
"""

[queries.get_{entity}]
summary = "Fetch a single {entity} record by public UUID."
required_roles = ["{schema}_viewer", "{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "core"
resource_key_columns = ["{entity}_id"]
params = [
  {{ name = "{entity}_id", pg_type = "uuid" }},
]
returns = [
  {{ name = "{entity}_id", pg_type = "uuid" }},
  {{ name = "title", domain = "{schema}.{entity}_title" }},
  {{ name = "status", enum = "{schema}.{entity}_status" }},
  {{ name = "ledger_seq", pg_type = "bigint" }},
]
sql_body = """
SELECT
    e.public_id,
    e.title,
    e.status,
    e.ledger_seq
FROM {schema}.{entity} e
WHERE e.public_id = p_{entity}_id
"""
"#
    ));

    if opts.template == ScaffoldTemplate::Temporal {
        out.push_str(&format!(
            r#"
[queries.list_{entity}_windows]
summary = "List non-overlapping scheduled windows for {entity} records."
required_roles = ["{schema}_viewer", "{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "extended"
resource_key_columns = []
params = []
returns = [
  {{ name = "window_id", pg_type = "uuid" }},
  {{ name = "{entity}_id", pg_type = "uuid" }},
  {{ name = "scheduled_during", domain = "runtime.bounded_tstzrange" }},
  {{ name = "slot_label", domain = "{schema}.{entity}_title" }},
]
sql_body = """
SELECT
    w.public_id,
    w.{entity}_id,
    w.scheduled_during,
    w.slot_label
FROM {schema}.{entity}_window w
ORDER BY w.id DESC
"""
"#
        ));
    }

    out.push_str(&format!(
        r#"
[events.{entity}_created]
summary = "Emitted when a {entity} record is created."
entity = "{entity}"
required_roles = ["{schema}_viewer", "{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "extended"

[events.{entity}_updated]
summary = "Emitted when a {entity} status changes."
entity = "{entity}"
required_roles = ["{schema}_viewer", "{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "extended"

[commands.create_{entity}]
summary = "Create a dual-key {entity} with strict NOT NULL invariants."
required_roles = ["{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "core"
idempotent = true
task_event = "{entity}_created"
entity = "{entity}"
kind = "create_entity"
outbox_intent_type = "{schema}.{entity}.created"
outbox_ordering = "strict_fifo"
params = [
  {{ name = "idempotency_key", pg_type = "text" }},
  {{ name = "title", domain = "{schema}.{entity}_title" }},
]

[commands.update_{entity}_status]
summary = "Update a {entity} status under ledger_seq optimistic concurrency."
required_roles = ["{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "core"
idempotent = true
task_event = "{entity}_updated"
entity = "{entity}"
kind = "update_entity"
precondition = {{ entity = "{entity}", lock = "for_update" }}
outbox_intent_type = "{schema}.{entity}.updated"
outbox_ordering = "strict_fifo"
params = [
  {{ name = "idempotency_key", pg_type = "text" }},
  {{ name = "{entity}_id", pg_type = "uuid" }},
  {{ name = "expected_ledger_seq", pg_type = "bigint" }},
  {{ name = "status", enum = "{schema}.{entity}_status" }},
]
"#
    ));

    if opts.template == ScaffoldTemplate::Temporal {
        out.push_str(&format!(
            r#"
[events.{entity}_window_scheduled]
summary = "Emitted when a {entity} temporal window is scheduled."
entity = "{entity}_window"
required_roles = ["{schema}_viewer", "{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "extended"

[commands.schedule_{entity}_window]
summary = "Schedule a non-overlapping temporal window for a {entity}."
required_roles = ["{schema}_operator"]
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint", "a2ui", "rex"]
mcp_tier = "extended"
idempotent = true
task_event = "{entity}_window_scheduled"
entity = "{entity}_window"
kind = "insert_temporal"
outbox_intent_type = "{schema}.{entity}_window.scheduled"
outbox_ordering = "strict_fifo"
params = [
  {{ name = "idempotency_key", pg_type = "text" }},
  {{ name = "{entity}_id", pg_type = "uuid" }},
  {{ name = "scheduled_during", domain = "runtime.bounded_tstzrange" }},
  {{ name = "slot_label", domain = "{schema}.{entity}_title" }},
]
"#
        ));
    }

    out
}

fn render_glossary_md(opts: &ScaffoldOptions) -> String {
    let app_title = title_case(&opts.app_name);
    let entity_title = title_case(&opts.entity);
    let mut out = format!(
        r#"# {app_title}

{app_title} is a PGaAF v3 consumer application targeting the `{schema}` PostgreSQL 19 schema with strict `A1` through `A8` invariants.

## Language

**{entity_title}**:
The primary aggregate head stored in `{schema}.{entity}` with dual `BIGINT` and `uuidv7()` keys, `FORCE RLS`, and an append-only `{schema}.{entity}_fact` ledger.
_Avoid_: raw row, untyped record

**{entity_title} Status**:
The finite-state lifecycle enum (`open`, `active`, `done`) stored in `{schema}.{entity}_status`.
_Avoid_: free-text state
"#,
        schema = opts.schema,
        entity = opts.entity,
    );
    if opts.template == ScaffoldTemplate::Temporal {
        out.push_str(&format!(
            r#"
**{entity_title} Window**:
A non-overlapping `WITHOUT OVERLAPS` schedule interval referencing `{schema}.{entity}` via a bounded `tstzrange` domain.
_Avoid_: overlapping booking, nullable time slot
"#,
            schema = opts.schema,
            entity = opts.entity,
        ));
    }
    out
}

/// Renders and self-verifies a starter consumer-app scaffold in memory without touching disk.
pub fn render_scaffold(opts: &ScaffoldOptions, out_root: &Path) -> Result<ScaffoldResult, FormaError> {
    validate_options(opts)?;

    let manifest_toml = render_manifest_toml(opts);
    let models_file = format!("models/{}.toml", opts.app_name);
    let models_toml = render_models_toml(opts);
    let glossary_md = render_glossary_md(opts);

    // Self-verify generated TOML parses, validates, 3VL-lints, and compiles cleanly in memory.
    let model_name = format!("{}.toml", opts.app_name);
    let ir = FormaIR::load_from_toml_strings(&manifest_toml, &[(model_name.as_str(), &models_toml)])?;
    let pkg = FormaPackage::compile_ir(&ir)?;

    let app_dir = out_root.join(&opts.app_name);
    let files = vec![
        ScaffoldedFile {
            relative_path: PathBuf::from("forma.toml"),
            content: manifest_toml,
        },
        ScaffoldedFile {
            relative_path: PathBuf::from(models_file),
            content: models_toml,
        },
        ScaffoldedFile {
            relative_path: PathBuf::from("GLOSSARY.md"),
            content: glossary_md,
        },
    ];

    Ok(ScaffoldResult {
        app_name: opts.app_name.clone(),
        schema: opts.schema.clone(),
        entity: opts.entity.clone(),
        template: opts.template,
        app_dir,
        files,
        package_sha256: pkg.manifest.package_sha256,
        dry_run: opts.dry_run,
    })
}

/// Scaffolds a new consumer app under `<out_root>/<app_name>/`, refusing overwrite without `force`.
pub fn scaffold_app(opts: &ScaffoldOptions, out_root: &Path) -> Result<ScaffoldResult, FormaError> {
    let result = render_scaffold(opts, out_root)?;
    if opts.dry_run {
        return Ok(result);
    }

    if !opts.force {
        for file in &result.files {
            let dest = result.app_dir.join(&file.relative_path);
            if dest.exists() {
                return Err(FormaError::Io(format!(
                    "refusing to overwrite existing file {} (pass --force to overwrite)",
                    dest.display()
                )));
            }
        }
    }

    for file in &result.files {
        let dest = result.app_dir.join(&file.relative_path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
            })?;
        }
        fs::write(&dest, &file.content)
            .map_err(|e| FormaError::Io(format!("write {}: {e}", dest.display())))?;
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("pgaaf-forma-scaffold-{label}-{nanos}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn minimal_and_temporal_scaffolds_compile_and_pass_drift() {
        for tpl in [ScaffoldTemplate::Minimal, ScaffoldTemplate::Temporal] {
            let tmp = unique_temp_dir(tpl.as_str());
            let out_root = tmp.join("apps");
            let opts = ScaffoldOptions::new("inventory", tpl);
            let res = scaffold_app(&opts, &out_root).expect("scaffold ok");
            assert_eq!(res.files.len(), 3);
            assert_eq!(res.package_sha256.len(), 64);

            let manifest = res.app_dir.join("forma.toml");
            let pkg = FormaPackage::compile_from_manifest(&manifest).expect("compile scaffold");
            assert_eq!(pkg.manifest.package_sha256, res.package_sha256);

            let dist = tmp.join("dist");
            let rust_out = tmp.join("generated/mod.rs");
            let sql_out = tmp.join("bundle.sql");
            pkg.write_outputs(&dist, &rust_out, Some(&sql_out))
                .expect("write outputs");
            pkg.check_drift(&dist, &rust_out, Some(&sql_out))
                .expect("zero drift");

            let sql = fs::read_to_string(&sql_out).expect("read bundle sql");
            assert!(sql.contains("runtime.ensure_tenant_instance_rls("));
            assert!(sql.contains("NOT NULL"));
            assert!(sql.contains("uuidv7()"));
            if tpl == ScaffoldTemplate::Temporal {
                assert!(sql.contains("WITHOUT OVERLAPS"));
            }

            let _ = fs::remove_dir_all(&tmp);
        }
    }

    #[test]
    fn scaffold_rejects_reserved_schemas_invalid_idents_and_existing_files() {
        let tmp = unique_temp_dir("neg");
        for bad_schema in ["runtime", "desk", "atelier", "public", "pg_catalog", "BadCase"] {
            let mut opts = ScaffoldOptions::new("sample_app", ScaffoldTemplate::Minimal);
            opts.schema = bad_schema.to_string();
            assert!(
                render_scaffold(&opts, &tmp).is_err(),
                "expected reserved/invalid schema `{bad_schema}` to fail"
            );
        }

        let mut dry = ScaffoldOptions::new("catalog", ScaffoldTemplate::Minimal);
        dry.dry_run = true;
        let dry_res = scaffold_app(&dry, &tmp).expect("dry-run ok");
        assert!(!dry_res.app_dir.exists(), "dry-run must not create files");

        let real = ScaffoldOptions::new("catalog", ScaffoldTemplate::Minimal);
        scaffold_app(&real, &tmp).expect("first scaffold ok");
        assert!(
            scaffold_app(&real, &tmp).is_err(),
            "second scaffold without --force must fail closed"
        );
        let mut forced = real.clone();
        forced.force = true;
        scaffold_app(&forced, &tmp).expect("forced overwrite ok");

        let mut escaped = ScaffoldOptions::new("quoted_paths", ScaffoldTemplate::Minimal);
        escaped.rust_crate = Some(r#"crates\decisions\my "app""#.to_string());
        let escaped_res = render_scaffold(&escaped, &tmp).expect("escaped rust_crate ok");
        let parsed: FormaIR = FormaIR::load_from_toml_strings(
            &escaped_res.files[0].content,
            &[(
                "quoted_paths.toml",
                &escaped_res.files[1].content,
            )],
        )
        .expect("parse escaped manifest");
        assert_eq!(parsed.package.rust_crate, r#"crates\decisions\my "app""#);

        let _ = fs::remove_dir_all(&tmp);
    }
}
