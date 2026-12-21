use crate::codegen_rust::generate_rust_module;
use crate::codegen_sql::{GeneratedSqlUnit, bundle_core_sql, generate_sql_units};
use crate::ir::{COMPILER_VERSION, FormaError, FormaIR};
use crate::linter::{
    LintViolation, LintViolationKind, lint_check_expr, lint_single_statement_with_extensions,
    parse_single_statement,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestSqlUnit {
    pub order: usize,
    pub path: String,
    pub sha256: String,
    #[serde(default)]
    pub pre_commit_tx: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestRustUnit {
    #[serde(rename = "crate")]
    pub crate_path: String,
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormaManifest {
    pub forma_ir_version: String,
    pub compiler_version: String,
    pub package_sha256: String,
    pub schema: String,
    pub sql_units: Vec<ManifestSqlUnit>,
    pub rust_units: Vec<ManifestRustUnit>,
}

/// Content-addressed deterministic bundle emitted by `crates/forma` (`0508` §6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormaPackage {
    pub manifest: FormaManifest,
    pub sql_units: Vec<GeneratedSqlUnit>,
    pub core_sql_bundle: String,
    pub rust_module: String,
}

impl FormaPackage {
    /// Parses, validates, SQL-lints, and compiles a `forma.toml` manifest (plus `models/*.toml`)
    /// into one deterministic `FormaPackage`.
    pub fn compile_from_manifest(manifest_path: &Path) -> Result<Self, FormaError> {
        let ir = FormaIR::load_from_manifest(manifest_path)?;
        Self::compile_ir(&ir)
    }

    pub fn compile_ir(ir: &FormaIR) -> Result<Self, FormaError> {
        ir.validate()?;
        lint_ir_sql(ir)?;

        let package_sha256 = ir.ir_sha256(COMPILER_VERSION)?;
        let sql_units = generate_sql_units(ir, &package_sha256);
        let core_sql_bundle = bundle_core_sql(&sql_units, &package_sha256);
        let rust_module = generate_rust_module(ir, &package_sha256);

        let manifest_sql_units = sql_units
            .iter()
            .map(|u| ManifestSqlUnit {
                order: u.order,
                path: u.path.clone(),
                sha256: sha256_hex(u.content.as_bytes()),
                pre_commit_tx: u.pre_commit_tx,
            })
            .collect();

        let manifest_rust_units = vec![ManifestRustUnit {
            crate_path: ir.package.rust_crate.clone(),
            path: "src/generated/mod.rs".to_string(),
            sha256: sha256_hex(rust_module.as_bytes()),
        }];

        let manifest = FormaManifest {
            forma_ir_version: ir.package.forma_ir_version.clone(),
            compiler_version: COMPILER_VERSION.to_string(),
            package_sha256,
            schema: ir.package.schema.clone(),
            sql_units: manifest_sql_units,
            rust_units: manifest_rust_units,
        };

        Ok(Self {
            manifest,
            sql_units,
            core_sql_bundle,
            rust_module,
        })
    }

    /// Writes `forma/dist/<package_sha256>/`, committed Rust output, and optional SQL bundle.
    pub fn write_outputs(
        &self,
        dist_root: &Path,
        rust_out: &Path,
        sql_bundle_out: Option<&Path>,
    ) -> Result<PathBuf, FormaError> {
        let pkg_dir = dist_root.join(&self.manifest.package_sha256);
        fs::create_dir_all(&pkg_dir)
            .map_err(|e| FormaError::Io(format!("create_dir_all {}: {e}", pkg_dir.display())))?;

        for unit in &self.sql_units {
            let dest = pkg_dir.join(&unit.path);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
                })?;
            }
            fs::write(&dest, &unit.content)
                .map_err(|e| FormaError::Io(format!("write {}: {e}", dest.display())))?;
        }

        let rust_dist = pkg_dir.join("rust").join("generated.rs");
        if let Some(parent) = rust_dist.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
            })?;
        }
        fs::write(&rust_dist, &self.rust_module)
            .map_err(|e| FormaError::Io(format!("write {}: {e}", rust_dist.display())))?;

        let manifest_json = serde_json::to_string_pretty(&self.manifest)
            .map_err(|e| FormaError::Validation(format!("serialize manifest: {e}")))?;
        let manifest_path = pkg_dir.join("manifest.json");
        fs::write(&manifest_path, format!("{manifest_json}\n"))
            .map_err(|e| FormaError::Io(format!("write {}: {e}", manifest_path.display())))?;

        if let Some(parent) = rust_out.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
            })?;
        }
        fs::write(rust_out, &self.rust_module)
            .map_err(|e| FormaError::Io(format!("write {}: {e}", rust_out.display())))?;

        if let Some(bundle_path) = sql_bundle_out {
            if let Some(parent) = bundle_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    FormaError::Io(format!("create_dir_all {}: {e}", parent.display()))
                })?;
            }
            fs::write(bundle_path, &self.core_sql_bundle)
                .map_err(|e| FormaError::Io(format!("write {}: {e}", bundle_path.display())))?;
        }

        Ok(pkg_dir)
    }

    /// Verifies zero byte drift between compiled outputs and on-disk package, Rust file, and optional SQL bundle (`0508` §4.2).
    pub fn check_drift(
        &self,
        dist_root: &Path,
        rust_out: &Path,
        sql_bundle_out: Option<&Path>,
    ) -> Result<(), FormaError> {
        let pkg_dir = dist_root.join(&self.manifest.package_sha256);
        let manifest_path = pkg_dir.join("manifest.json");
        let expected_manifest = format!(
            "{}\n",
            serde_json::to_string_pretty(&self.manifest)
                .map_err(|e| FormaError::Validation(format!("serialize manifest: {e}")))?
        );
        check_file_exact(&manifest_path, &expected_manifest)?;

        for unit in &self.sql_units {
            check_file_exact(&pkg_dir.join(&unit.path), &unit.content)?;
        }

        check_file_exact(&pkg_dir.join("rust").join("generated.rs"), &self.rust_module)?;
        check_file_exact(rust_out, &self.rust_module)?;

        if let Some(bundle_path) = sql_bundle_out {
            check_file_exact(bundle_path, &self.core_sql_bundle)?;
        }

        Ok(())
    }
}

fn check_file_exact(path: &Path, expected: &str) -> Result<(), FormaError> {
    let actual = fs::read_to_string(path).map_err(|e| {
        FormaError::Drift(format!(
            "missing or unreadable generated artifact {}: {e}",
            path.display()
        ))
    })?;
    if actual != expected {
        return Err(FormaError::Drift(format!(
            "artifact {} does not match compiled FormaIR output (expected sha256 {}, found {})",
            path.display(),
            sha256_hex(expected.as_bytes()),
            sha256_hex(actual.as_bytes()),
        )));
    }
    Ok(())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub(crate) fn lint_ir_sql(ir: &FormaIR) -> Result<(), FormaError> {
    let mut all_violations = Vec::new();
    let mut allowed_ext_tables = BTreeSet::new();
    for (domain_name, domain) in &ir.domains {
        let check_sql = domain.synthesized_check_sql();
        all_violations.extend(lint_check_expr(
            &format!("domain.{domain_name}.check"),
            &check_sql,
        ));
    }
    lint_ir_entities(ir, &mut allowed_ext_tables, &mut all_violations);
    lint_ir_views_and_queries(ir, &allowed_ext_tables, &mut all_violations);
    lint_ir_commands(ir, &mut all_violations);
    if !all_violations.is_empty() {
        return Err(FormaError::SqlLint(all_violations));
    }
    Ok(())
}

fn lint_ir_entities(
    ir: &FormaIR,
    allowed_ext_tables: &mut BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
    for (entity_name, entity) in &ir.entities {
        for ext in &entity.extensions {
            allowed_ext_tables.insert(format!("{}.{}", ir.package.schema, ext.table_name));
        }
        for col in &entity.columns {
            if let Some(def) = &col.default {
                out.extend(lint_check_expr(&format!("entity.{entity_name}.{}.default", col.name), def));
            }
            if let Some(chk) = &col.check {
                out.extend(lint_check_expr(&format!("entity.{entity_name}.{}.check", col.name), chk));
            }
            if let Some(virt) = &col.generated_virtual {
                out.extend(lint_check_expr(
                    &format!("entity.{entity_name}.{}.generated_virtual", col.name),
                    virt,
                ));
            }
        }
        for sc in &entity.sidecars {
            out.extend(lint_check_expr(
                &format!("sidecar.{entity_name}__{}.default", sc.attribute),
                &sc.default,
            ));
            if let Some(chk) = &sc.check {
                out.extend(lint_check_expr(
                    &format!("sidecar.{entity_name}__{}.check", sc.attribute),
                    chk,
                ));
            }
        }
    }
}

fn lint_single_select(
    context: &str,
    label: &str,
    sql_body: &str,
    allowed_ext_tables: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
    let mut vs = lint_single_statement_with_extensions(context, sql_body, allowed_ext_tables);
    if !vs.iter().any(|v| v.kind == LintViolationKind::ParseError)
        && let Ok(stmt) = parse_single_statement(sql_body)
        && !matches!(stmt, sqlparser::ast::Statement::Query(_))
    {
        vs.push(LintViolation {
            kind: LintViolationKind::ParseError,
            context: context.to_string(),
            detail: format!("{label} sql_body must be a single SELECT"),
        });
    }
    out.extend(vs);
}

fn lint_ir_views_and_queries(
    ir: &FormaIR,
    allowed_ext_tables: &BTreeSet<String>,
    out: &mut Vec<LintViolation>,
) {
    for (view_name, view) in &ir.views {
        lint_single_select(
            &format!("view.{view_name}.sql_body"),
            &format!("view `{view_name}`"),
            &view.sql_body,
            allowed_ext_tables,
            out,
        );
    }
    for (query_name, query) in &ir.queries {
        for p in &query.params {
            if let Some(def) = &p.default {
                out.extend(lint_check_expr(
                    &format!("query.{query_name}.params.{}.default", p.name),
                    def,
                ));
            }
        }
        lint_single_select(
            &format!("query.{query_name}.sql_body"),
            &format!("query `{query_name}`"),
            &query.sql_body,
            allowed_ext_tables,
            out,
        );
    }
}

fn lint_ir_commands(ir: &FormaIR, out: &mut Vec<LintViolation>) {
    for (cmd_name, cmd) in &ir.commands {
        for p in &cmd.params {
            if let Some(def) = &p.default {
                out.extend(lint_check_expr(
                    &format!("command.{cmd_name}.params.{}.default", p.name),
                    def,
                ));
            }
        }
        for (col_name, expr) in &cmd.set_columns {
            out.extend(lint_check_expr(
                &format!("command.{cmd_name}.set_columns.{col_name}"),
                expr,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{
        ColumnDef, CommandDef, CommandKind, DomainDef, EntityDef, EventDef, LedgerDef,
        ParamDef, PartitionWindowDef, PolicyDef, QueryDef, SidecarConvergence, SidecarDef,
        TemporalForeignKeyDef, TemporalKeyDef,
    };
    use crate::linter::LintViolationKind;
    use std::collections::BTreeMap;

    const HOSTILE_SQL_BODY: &str = "SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1";

    fn minimal_manifest_toml() -> &'static str {
        r#"
[package]
name = "inventory"
schema = "inventory"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/inventory"

[domains.item_name]
base = "text"
trim = true
min_len = 1
max_len = 120
"#
    }

    fn minimal_model_toml(query_sql_body: &str, col_extra: &str, set_col_val: &str) -> String {
        format!(
            r#"
[entities.item]
aggregate_head = true

[entities.item.ledger]
table_name = "item_fact"
partition_interval = "yearly"
partitions = [
  {{ suffix = "2026", from = "2026-01-01 00:00:00+00", to = "2027-01-01 00:00:00+00" }}
]

[[entities.item.columns]]
name = "name"
domain = "inventory.item_name"

[[entities.item.columns]]
name = "status"
type = "text"
{col_extra}

[queries.list_items]
summary = "List items."
params = []
returns = [{{ name = "val", pg_type = "integer" }}]
sql_body = """{query_sql_body}"""

[events.item_updated]
summary = "Item updated."
entity = "item"

[commands.update_item]
summary = "Update item."
idempotent = true
task_event = "item_updated"
entity = "item"
kind = "update_entity"
outbox_intent_type = "inventory.item.updated"
params = [
  {{ name = "idempotency_key", pg_type = "text" }},
  {{ name = "item_id", pg_type = "uuid" }},
  {{ name = "expected_ledger_seq", pg_type = "bigint" }}
]
[commands.update_item.set_columns]
status = "{set_col_val}"
"#
        )
    }

    #[test]
    fn compile_ir_rejects_breakout_sql_body_and_defaults() {
        // 1. Hostile SQL body with END; breakout
        let model = minimal_model_toml(HOSTILE_SQL_BODY, "default = \"'open'\"", "'ok'");
        let ir = FormaIR::load_from_toml_strings(minimal_manifest_toml(), &[("m.toml", &model)])
            .expect("ir loads");
        let err = FormaPackage::compile_ir(&ir).expect_err("hostile sql_body must fail");
        match err {
            FormaError::SqlLint(vs) => {
                assert!(
                    vs.iter().any(|v| v.kind == LintViolationKind::ParseError
                        && v.context == "query.list_items.sql_body"
                        && v.detail
                            == "must be exactly one SQL statement: trailing SQL after statement 1"),
                    "unexpected violations: {vs:?}"
                );
            }
            other => panic!("expected SqlLint, got {other:?}"),
        }

        // 2. Non-SELECT query sql_body
        let model = minimal_model_toml("INSERT INTO t VALUES (1)", "default = \"'open'\"", "'ok'");
        let ir = FormaIR::load_from_toml_strings(minimal_manifest_toml(), &[("m.toml", &model)])
            .expect("ir loads");
        let err = FormaPackage::compile_ir(&ir).expect_err("INSERT sql_body must fail");
        match err {
            FormaError::SqlLint(vs) => {
                assert!(
                    vs.iter().any(|v| v.kind == LintViolationKind::ParseError
                        && v.detail == "query `list_items` sql_body must be a single SELECT"),
                    "unexpected violations: {vs:?}"
                );
            }
            other => panic!("expected SqlLint, got {other:?}"),
        }

        // 3. Trailing semicolon in SELECT query sql_body compiles
        let model = minimal_model_toml("SELECT 1;", "default = \"'open'\"", "'ok'");
        let ir = FormaIR::load_from_toml_strings(minimal_manifest_toml(), &[("m.toml", &model)])
            .expect("ir loads");
        FormaPackage::compile_ir(&ir).expect("SELECT 1; must compile");

        // 4. Column default multi-statement breakout
        let model = minimal_model_toml("SELECT 1", "default = \"0; DROP TABLE t\"", "'ok'");
        let ir = FormaIR::load_from_toml_strings(minimal_manifest_toml(), &[("m.toml", &model)])
            .expect("ir loads");
        let err = FormaPackage::compile_ir(&ir).expect_err("bad default must fail");
        match err {
            FormaError::SqlLint(vs) => {
                assert!(
                    vs.iter().any(|v| v.kind == LintViolationKind::ParseError
                        && v.detail.contains(
                            "must be exactly one SQL statement: expected exactly one SQL statement, found 2"
                        )),
                    "unexpected violations: {vs:?}"
                );
            }
            other => panic!("expected SqlLint, got {other:?}"),
        }

        // 5. Column check dollar-quote opener
        let model = minimal_model_toml(
            "SELECT 1",
            "check = \"true $$; ALTER TABLE t DISABLE ROW LEVEL SECURITY; --\"",
            "'ok'",
        );
        let ir = FormaIR::load_from_toml_strings(minimal_manifest_toml(), &[("m.toml", &model)])
            .expect("ir loads");
        let err = FormaPackage::compile_ir(&ir).expect_err("dollar quote check must fail");
        match err {
            FormaError::SqlLint(vs) => {
                assert!(
                    vs.iter().any(|v| v.kind == LintViolationKind::ParseError
                        && v.detail.contains(
                            "must be exactly one SQL statement: dollar-quote opener is forbidden"
                        )),
                    "unexpected violations: {vs:?}"
                );
            }
            other => panic!("expected SqlLint, got {other:?}"),
        }

        // 6. Command set_columns multi-expression breakout
        let model = minimal_model_toml(
            "SELECT 1",
            "default = \"'open'\"",
            "'ok', tenant_id = '00000000-0000-0000-0000-000000000000'::uuid",
        );
        let ir = FormaIR::load_from_toml_strings(minimal_manifest_toml(), &[("m.toml", &model)])
            .expect("ir loads");
        let err = FormaPackage::compile_ir(&ir).expect_err("multi-expr set_columns must fail");
        match err {
            FormaError::SqlLint(vs) => {
                assert!(
                    vs.iter().any(|v| v.kind == LintViolationKind::ParseError
                        && v.detail == "must be a single SQL expression"),
                    "unexpected violations: {vs:?}"
                );
            }
            other => panic!("expected SqlLint, got {other:?}"),
        }

        // 7. FormaIR::validate rejects hostile pg_type
        let hostile_type_model = r#"
[entities.item]
[[entities.item.columns]]
name = "qty"
type = "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --"
"#;
        let err =
            FormaIR::load_from_toml_strings(minimal_manifest_toml(), &[("m.toml", hostile_type_model)])
                .expect_err("hostile pg_type must fail validation");
        assert!(
            matches!(err, FormaError::Validation(ref msg) if msg.contains("invalid pg_type")),
            "expected Validation containing 'invalid pg_type', got {err:?}"
        );
    }

    fn base_full_ir() -> FormaIR {
        let mut domains = BTreeMap::new();
        domains.insert(
            "item_name".to_string(),
            DomainDef {
                base: Some("text".to_string()),
                min_len: Some(1),
                ..Default::default()
            },
        );

        let mut entities = BTreeMap::new();
        entities.insert(
            "slot_parent".to_string(),
            EntityDef {
                aggregate_head: false,
                read_only_projection: false,
                temporal_key: Some(TemporalKeyDef {
                    key_columns: vec!["resource_id".to_string()],
                    range_column: "valid_during".to_string(),
                }),
                temporal_foreign_keys: vec![],
                foreign_keys: vec![],
                unique_constraints: vec![],
                check_constraints: vec![],
                indexes: vec![],
                ledger: None,
                columns: vec![
                    ColumnDef {
                        name: "resource_id".to_string(),
                        pg_type: Some("uuid".to_string()),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "valid_during".to_string(),
                        pg_type: Some("tstzrange".to_string()),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                ],
                sidecars: vec![],
                extensions: vec![],
            },
        );
        entities.insert(
            "item".to_string(),
            EntityDef {
                aggregate_head: true,
                read_only_projection: false,
                temporal_key: Some(TemporalKeyDef {
                    key_columns: vec!["resource_id".to_string()],
                    range_column: "valid_during".to_string(),
                }),
                temporal_foreign_keys: vec![TemporalForeignKeyDef {
                    columns: vec!["resource_id".to_string()],
                    range_column: "valid_during".to_string(),
                    references_entity: "slot_parent".to_string(),
                    references_columns: vec!["resource_id".to_string()],
                    references_range_column: "valid_during".to_string(),
                    on_delete: Some("NO ACTION".to_string()),
                    on_update: Some("NO ACTION".to_string()),
                }],
                foreign_keys: vec![],
                unique_constraints: vec![],
                check_constraints: vec![],
                indexes: vec![],
                ledger: Some(LedgerDef {
                    table_name: "item_fact".to_string(),
                    partition_interval: "yearly".to_string(),
                    partitions: vec![PartitionWindowDef {
                        suffix: "2026".to_string(),
                        from: "2026-01-01 00:00:00+00".to_string(),
                        to: "2027-01-01 00:00:00+00".to_string(),
                    }],
                }),
                columns: vec![
                    ColumnDef {
                        name: "resource_id".to_string(),
                        pg_type: Some("uuid".to_string()),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "valid_during".to_string(),
                        pg_type: Some("tstzrange".to_string()),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "name".to_string(),
                        pg_type: None,
                        domain: Some("inventory.item_name".to_string()),
                        enum_ref: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "status".to_string(),
                        pg_type: Some("text".to_string()),
                        domain: None,
                        enum_ref: None,
                        default: Some("'open'".to_string()),
                        check: Some("status <> ''".to_string()),
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "status_upper".to_string(),
                        pg_type: Some("text".to_string()),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        check: None,
                        generated_virtual: Some("pg_catalog.upper(status)".to_string()),
                        nullable: false,
                    },
                ],
                sidecars: vec![SidecarDef {
                    attribute: "priority".to_string(),
                    pg_type: "smallint".to_string(),
                    default: "1".to_string(),
                    check: Some("priority >= 0".to_string()),
                    convergence: SidecarConvergence::ShadowSwap,
                    live_in_base: false,
                }],
                extensions: vec![],
            },
        );

        let mut queries = BTreeMap::new();
        queries.insert(
            "list_items".to_string(),
            QueryDef {
                summary: "List items.".to_string(),
                required_roles: vec![],
                surface_visibility: vec!["cli".into()],
                mcp_tier: "core".to_string(),
                resource_key_columns: vec![],
                params: vec![ParamDef {
                    name: "lim".to_string(),
                    pg_type: "integer".to_string(),
                    domain: None,
                    enum_ref: None,
                    default: Some("10".to_string()),
                    nullable: false,
                }],
                returns: vec![ParamDef {
                    name: "val".to_string(),
                    pg_type: "integer".to_string(),
                    domain: None,
                    enum_ref: None,
                    default: None,
                    nullable: false,
                }],
                sql_body: "SELECT 1".to_string(),
                trgm_threshold_param: None,
            },
        );

        let mut events = BTreeMap::new();
        events.insert(
            "item_updated".to_string(),
            EventDef {
                summary: "Item updated.".to_string(),
                entity: "item".to_string(),
                required_roles: vec![],
                surface_visibility: vec!["cli".into()],
                mcp_tier: "extended".to_string(),
            },
        );

        let mut set_columns = BTreeMap::new();
        set_columns.insert("status".to_string(), "'ok'".to_string());

        let mut commands = BTreeMap::new();
        commands.insert(
            "update_item".to_string(),
            CommandDef {
                summary: "Update item.".to_string(),
                required_roles: vec![],
                surface_visibility: vec!["cli".into()],
                mcp_tier: "core".to_string(),
                idempotent: true,
                precondition: None,
                task_event: Some("item_updated".to_string()),
                entity: "item".to_string(),
                kind: CommandKind::UpdateEntity,
                params: vec![
                    ParamDef {
                        name: "idempotency_key".to_string(),
                        pg_type: "text".to_string(),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        nullable: false,
                    },
                    ParamDef {
                        name: "item_id".to_string(),
                        pg_type: "uuid".to_string(),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        nullable: false,
                    },
                    ParamDef {
                        name: "expected_ledger_seq".to_string(),
                        pg_type: "bigint".to_string(),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        nullable: false,
                    },
                    ParamDef {
                        name: "status".to_string(),
                        pg_type: "text".to_string(),
                        domain: None,
                        enum_ref: None,
                        default: Some("'open'".to_string()),
                        nullable: false,
                    },
                ],
                outbox_intent_type: "inventory.item.updated".to_string(),
                outbox_ordering: "strict_fifo".to_string(),
                set_columns,
                extension_mutation: None,
                dag_guard: None,
            },
        );

        let mut policies = BTreeMap::new();
        policies.insert(
            "tenant_isolation".to_string(),
            PolicyDef {
                summary: "Tenant isolation.".to_string(),
                required_roles: vec![],
                surface_visibility: vec!["cli".into()],
                mcp_tier: "hidden".to_string(),
            },
        );

        FormaIR {
            package: crate::ir::PackageMeta {
                name: "inventory".to_string(),
                schema: "inventory".to_string(),
                forma_ir_version: "3.0".to_string(),
                rust_crate: "crates/decisions/inventory".to_string(),
            },
            domains,
            enums: BTreeMap::new(),
            entities,
            queries,
            commands,
            events,
            policies,
            views: BTreeMap::new(),
            projection_writers: BTreeMap::new(),
        }
    }

    #[test]
    fn validate_rejects_breakout_payload_in_every_string_field() {
        // Sanity check: the base fixture compiles cleanly.
        let base = base_full_ir();
        FormaPackage::compile_ir(&base).expect("base fixture must compile cleanly");

        let payloads = [
            "'); ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --",
            "$$; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --",
            "0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --",
        ];

        type Mutator = (&'static str, fn(&mut FormaIR, &str));
        let fields: &[Mutator] = &[
            // Identifier class
            ("PackageMeta.name", |ir, p| ir.package.name = p.to_string()),
            ("PackageMeta.schema", |ir, p| {
                ir.package.schema = p.to_string()
            }),
            ("FormaIR.domains key", |ir, p| {
                let v = ir.domains.remove("item_name").unwrap();
                ir.domains.insert(p.to_string(), v);
            }),
            ("FormaIR.entities key", |ir, p| {
                let v = ir.entities.remove("item").unwrap();
                ir.entities.insert(p.to_string(), v);
            }),
            ("FormaIR.queries key", |ir, p| {
                let v = ir.queries.remove("list_items").unwrap();
                ir.queries.insert(p.to_string(), v);
            }),
            ("FormaIR.commands key", |ir, p| {
                let v = ir.commands.remove("update_item").unwrap();
                ir.commands.insert(p.to_string(), v);
            }),
            ("FormaIR.events key", |ir, p| {
                let v = ir.events.remove("item_updated").unwrap();
                ir.events.insert(p.to_string(), v);
            }),
            ("FormaIR.policies key", |ir, p| {
                let v = ir.policies.remove("tenant_isolation").unwrap();
                ir.policies.insert(p.to_string(), v);
            }),
            ("ColumnDef.name", |ir, p| {
                ir.entities.get_mut("item").unwrap().columns[3].name = p.to_string();
            }),
            ("LedgerDef.table_name", |ir, p| {
                ir.entities
                    .get_mut("item")
                    .unwrap()
                    .ledger
                    .as_mut()
                    .unwrap()
                    .table_name = p.to_string();
            }),
            ("SidecarDef.attribute", |ir, p| {
                ir.entities.get_mut("item").unwrap().sidecars[0].attribute = p.to_string();
            }),
            ("TemporalKeyDef.key_columns[]", |ir, p| {
                ir.entities
                    .get_mut("item")
                    .unwrap()
                    .temporal_key
                    .as_mut()
                    .unwrap()
                    .key_columns[0] = p.to_string();
            }),
            ("TemporalKeyDef.range_column", |ir, p| {
                ir.entities
                    .get_mut("item")
                    .unwrap()
                    .temporal_key
                    .as_mut()
                    .unwrap()
                    .range_column = p.to_string();
            }),
            ("TemporalForeignKeyDef.columns[]", |ir, p| {
                ir.entities.get_mut("item").unwrap().temporal_foreign_keys[0].columns[0] =
                    p.to_string();
            }),
            ("TemporalForeignKeyDef.range_column", |ir, p| {
                ir.entities.get_mut("item").unwrap().temporal_foreign_keys[0].range_column =
                    p.to_string();
            }),
            ("QueryDef.params[].name", |ir, p| {
                ir.queries.get_mut("list_items").unwrap().params[0].name = p.to_string();
            }),
            ("QueryDef.returns[].name", |ir, p| {
                ir.queries.get_mut("list_items").unwrap().returns[0].name = p.to_string();
            }),
            ("CommandDef.params[].name", |ir, p| {
                ir.commands.get_mut("update_item").unwrap().params[3].name = p.to_string();
            }),
            ("CommandDef.set_columns key", |ir, p| {
                let sc = &mut ir.commands.get_mut("update_item").unwrap().set_columns;
                let v = sc.remove("status").unwrap();
                sc.insert(p.to_string(), v);
            }),
            ("ColumnDef.domain", |ir, p| {
                ir.entities.get_mut("item").unwrap().columns[2].domain = Some(p.to_string());
            }),
            ("CommandDef.outbox_intent_type", |ir, p| {
                ir.commands
                    .get_mut("update_item")
                    .unwrap()
                    .outbox_intent_type = p.to_string();
            }),
            // Token class
            ("DomainDef.base", |ir, p| {
                ir.domains.get_mut("item_name").unwrap().base = Some(p.to_string());
            }),
            ("ColumnDef.pg_type", |ir, p| {
                ir.entities.get_mut("item").unwrap().columns[3].pg_type = Some(p.to_string());
            }),
            ("SidecarDef.pg_type", |ir, p| {
                ir.entities.get_mut("item").unwrap().sidecars[0].pg_type = p.to_string();
            }),
            ("QueryDef.params[].pg_type", |ir, p| {
                ir.queries.get_mut("list_items").unwrap().params[0].pg_type = p.to_string();
            }),
            ("QueryDef.returns[].pg_type", |ir, p| {
                ir.queries.get_mut("list_items").unwrap().returns[0].pg_type = p.to_string();
            }),
            ("CommandDef.params[].pg_type", |ir, p| {
                ir.commands.get_mut("update_item").unwrap().params[3].pg_type = p.to_string();
            }),
            ("PartitionWindowDef.suffix", |ir, p| {
                ir.entities
                    .get_mut("item")
                    .unwrap()
                    .ledger
                    .as_mut()
                    .unwrap()
                    .partitions[0]
                    .suffix = p.to_string();
            }),
            ("PartitionWindowDef.from", |ir, p| {
                ir.entities
                    .get_mut("item")
                    .unwrap()
                    .ledger
                    .as_mut()
                    .unwrap()
                    .partitions[0]
                    .from = p.to_string();
            }),
            ("PartitionWindowDef.to", |ir, p| {
                ir.entities
                    .get_mut("item")
                    .unwrap()
                    .ledger
                    .as_mut()
                    .unwrap()
                    .partitions[0]
                    .to = p.to_string();
            }),
            // Expression class
            ("DomainDef.ascii_pattern", |ir, p| {
                ir.domains.get_mut("item_name").unwrap().ascii_pattern = Some(p.to_string());
            }),
            ("ColumnDef.check", |ir, p| {
                ir.entities.get_mut("item").unwrap().columns[3].check = Some(p.to_string());
            }),
            ("SidecarDef.check", |ir, p| {
                ir.entities.get_mut("item").unwrap().sidecars[0].check = Some(p.to_string());
            }),
            ("ColumnDef.generated_virtual", |ir, p| {
                ir.entities.get_mut("item").unwrap().columns[4].generated_virtual =
                    Some(p.to_string());
            }),
            ("ColumnDef.default", |ir, p| {
                ir.entities.get_mut("item").unwrap().columns[3].default = Some(p.to_string());
            }),
            ("SidecarDef.default", |ir, p| {
                ir.entities.get_mut("item").unwrap().sidecars[0].default = p.to_string();
            }),
            ("QueryDef.params[].default", |ir, p| {
                ir.queries.get_mut("list_items").unwrap().params[0].default = Some(p.to_string());
            }),
            ("CommandDef.params[].default", |ir, p| {
                ir.commands.get_mut("update_item").unwrap().params[3].default =
                    Some(p.to_string());
            }),
            ("QueryDef.sql_body", |ir, p| {
                ir.queries.get_mut("list_items").unwrap().sql_body = p.to_string();
            }),
            ("QueryDef.trgm_threshold_param", |ir, p| {
                ir.queries
                    .get_mut("list_items")
                    .unwrap()
                    .trgm_threshold_param = Some(p.to_string());
            }),
            ("CommandDef.set_columns value", |ir, p| {
                ir.commands
                    .get_mut("update_item")
                    .unwrap()
                    .set_columns
                    .insert("status".to_string(), p.to_string());
            }),
        ];

        for (field_name, mutate) in fields {
            for payload in payloads {
                let mut ir = base.clone();
                mutate(&mut ir, payload);
                let result = ir.validate().and_then(|()| FormaPackage::compile_ir(&ir));
                assert!(
                    result.is_err(),
                    "expected Err for field `{field_name}` with payload `{payload}`, but compile succeeded"
                );
            }
        }
    }
}
