#![forbid(unsafe_code)]

pub mod ast_projection;
pub mod codegen_rust;
pub mod codegen_sql;
pub mod compat;
pub mod ir;
mod ir_schema;
mod ir_validate;
pub mod linter;
pub mod package;
pub mod scaffold;
pub mod upgrade;
mod upgrade_rollback;

pub use ast_projection::{
    AstColumnRow, AstEntityRow, AstOperationRow, AstProjectionBundle, AstTypeRow,
    extract_ast_projection,
};
pub use compat::{
    COMPAT_REPORT_SCHEMA_VERSION, ChangeCategory, ChangeSeverity, CompatibilityChange,
    CompatibilityReport, CompatibilityVerdict, RollbackCompatibility, diff_ir,
};
pub use upgrade::{UpgradePlan, UpgradeSqlUnit, plan_upgrade};
pub use ir::{
    COMPILER_VERSION, CommandKind, DagGuardDef, EnumDef, ExtensionMutationDef, FORMA_IR_VERSION,
    ExtensionMutationMode, ForeignKeyDef, FormaError, FormaIR, FormaTypeRef, IndexDef,
    OptionalExtensionDef, ProjectionColumnDef, ProjectionTargetDef, ProjectionWriterDef,
    TemporalForeignKeyDef, TemporalKeyDef, UniqueConstraintDef, ViewDef, forma_ir_json_schema,
};
pub use linter::{
    LintViolation, LintViolationKind, lint_check_expr, lint_single_statement_with_extensions,
    lint_sql,
};
pub use package::{FormaManifest, FormaPackage, sha256_hex};
pub use scaffold::{
    ScaffoldOptions, ScaffoldResult, ScaffoldTemplate, ScaffoldedFile, render_scaffold,
    scaffold_app,
};

use pgaaf_core_axioms::TenantId;

/// Legacy minimal contract descriptor kept for backward compatibility with M1 smoke assertions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaArtifact {
    pub schema_name: String,
    pub target_pg_major: u16,
    pub tenant_scoped: bool,
    pub sample_tenant: Option<TenantId>,
}

impl SchemaArtifact {
    pub fn pg19_tenant_schema(name: impl Into<String>) -> Self {
        Self {
            schema_name: name.into(),
            target_pg_major: 19,
            tenant_scoped: true,
            sample_tenant: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{
        ColumnDef, CommandDef, CommandKind, DomainDef, EntityDef, EventDef, LedgerDef, PackageMeta,
        ParamDef, PartitionWindowDef, QueryDef, SidecarConvergence, SidecarDef,
    };
    use std::collections::BTreeMap;

    fn sample_ir() -> FormaIR {
        let mut domains = BTreeMap::new();
        domains.insert(
            "work_title".to_string(),
            DomainDef {
                base: Some("text".to_string()),
                trim: true,
                min_len: Some(1),
                max_len: Some(200),
                ..Default::default()
            },
        );

        let mut entities = BTreeMap::new();
        entities.insert(
            "work_item".to_string(),
            EntityDef {
                aggregate_head: true,
                read_only_projection: false,
                temporal_key: None,
                temporal_foreign_keys: vec![],
                foreign_keys: vec![],
                unique_constraints: vec![],
                check_constraints: vec![],
                indexes: vec![],
                ledger: Some(LedgerDef {
                    table_name: "work_item_fact".to_string(),
                    partition_interval: "yearly".to_string(),
                    partitions: vec![PartitionWindowDef {
                        suffix: "2026".to_string(),
                        from: "2026-01-01 00:00:00+00".to_string(),
                        to: "2027-01-01 00:00:00+00".to_string(),
                    }],
                }),
                columns: vec![
                    ColumnDef {
                        name: "title".to_string(),
                        pg_type: None,
                        domain: Some("desk.work_title".to_string()),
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
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "title_upper".to_string(),
                        pg_type: Some("text".to_string()),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        check: None,
                        generated_virtual: Some("pg_catalog.upper(title::text)".to_string()),
                        nullable: false,
                    },
                ],
                sidecars: vec![
                    SidecarDef {
                        attribute: "priority".to_string(),
                        pg_type: "smallint".to_string(),
                        default: "2".to_string(),
                        check: Some("priority BETWEEN 0 AND 4".to_string()),
                        convergence: SidecarConvergence::ShadowSwap,
                        live_in_base: true,
                    },
                    SidecarDef {
                        attribute: "notes_ext".to_string(),
                        pg_type: "text".to_string(),
                        default: "''".to_string(),
                        check: None,
                        convergence: SidecarConvergence::VerticalExtension,
                        live_in_base: false,
                    },
                ],
                extensions: vec![],
            },
        );

        let mut queries = BTreeMap::new();
        queries.insert(
            "list_work_items".to_string(),
            QueryDef {
                summary: "List work items in the active tenant and app instance.".to_string(),
                required_roles: vec![],
                surface_visibility: vec![
                    "cli".into(),
                    "http".into(),
                    "mcp".into(),
                    "web".into(),
                    "tui".into(),
                    "desktop-slint".into(),
                    "a2ui".into(),
                    "rex".into(),
                ],
                mcp_tier: "core".to_string(),
                resource_key_columns: vec!["public_id".to_string()],
                params: vec![],
                returns: vec![ParamDef {
                    name: "work_item_id".to_string(),
                    pg_type: "uuid".to_string(),
                    domain: None,
                    enum_ref: None,
                    default: None,
                    nullable: false,
                }],
                sql_body: "SELECT wi.public_id FROM desk.work_item wi INNER JOIN migration_staging.work_item__priority wp ON wp.tenant_id = wi.tenant_id AND wp.app_instance_id = wi.app_instance_id AND wp.id = wi.id".to_string(),
                trgm_threshold_param: None,
            },
        );

        let mut events = BTreeMap::new();
        events.insert(
            "work_item_created".to_string(),
            EventDef {
                summary: "Work item created event.".to_string(),
                entity: "work_item".to_string(),
                required_roles: vec![],
                surface_visibility: vec![
                    "cli".into(),
                    "http".into(),
                    "mcp".into(),
                    "web".into(),
                    "tui".into(),
                    "desktop-slint".into(),
                    "a2ui".into(),
                    "rex".into(),
                ],
                mcp_tier: "extended".to_string(),
            },
        );

        let mut commands = BTreeMap::new();
        commands.insert(
            "create_work_item".to_string(),
            CommandDef {
                summary: "Create a work item.".to_string(),
                required_roles: vec![],
                surface_visibility: vec![
                    "cli".into(),
                    "http".into(),
                    "mcp".into(),
                    "web".into(),
                    "tui".into(),
                    "desktop-slint".into(),
                    "a2ui".into(),
                    "rex".into(),
                ],
                mcp_tier: "core".to_string(),
                idempotent: true,
                precondition: None,
                task_event: Some("work_item_created".to_string()),
                entity: "work_item".to_string(),
                kind: CommandKind::CreateWorkItem,
                params: vec![
                    ParamDef {
                        name: "idempotency_key".into(),
                        pg_type: "text".into(),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        nullable: false,
                    },
                    ParamDef {
                        name: "title".into(),
                        pg_type: "text".into(),
                        domain: None,
                        enum_ref: None,
                        default: None,
                        nullable: false,
                    },
                    ParamDef {
                        name: "priority".into(),
                        pg_type: "smallint".into(),
                        domain: None,
                        enum_ref: None,
                        default: Some("2".into()),
                        nullable: false,
                    },
                ],
                outbox_intent_type: "ledgerdesk.work_item.created".to_string(),
                outbox_ordering: "strict_fifo".to_string(),
                set_columns: BTreeMap::new(),
                extension_mutation: None,
                dag_guard: None,
            },
        );

        FormaIR {
            package: PackageMeta {
                name: "ledgerdesk".to_string(),
                schema: "desk".to_string(),
                forma_ir_version: "3.0".to_string(),
                rust_crate: "crates/decisions/ledgerdesk".to_string(),
            },
            domains,
            enums: BTreeMap::new(),
            entities,
            queries,
            commands,
            events,
            policies: BTreeMap::new(),
            views: BTreeMap::new(),
            projection_writers: BTreeMap::new(),
        }
    }

    #[test]
    fn compile_is_byte_deterministic_and_emits_dual_targets() {
        let ir = sample_ir();
        let p1 = FormaPackage::compile_ir(&ir).expect("compile 1");
        let p2 = FormaPackage::compile_ir(&ir).expect("compile 2");
        assert_eq!(p1, p2);
        assert_eq!(p1.manifest.package_sha256.len(), 64);
        assert!(p1.rust_module.contains(&p1.manifest.package_sha256));
        assert!(p1.rust_module.contains("pub struct WorkItemSlice"));
        assert!(p1.rust_module.contains("pub internal_id: i64"));
        assert!(p1.rust_module.contains("pub public_id: Uuid"));
        assert!(p1.core_sql_bundle.contains("GENERATED ALWAYS AS IDENTITY"));
        assert!(
            p1.core_sql_bundle
                .contains("GENERATED ALWAYS AS (pg_catalog.upper(title::text)) VIRTUAL NOT NULL")
        );
        assert!(p1.core_sql_bundle.contains("pg_catalog.uuidv7()"));
        assert!(p1.core_sql_bundle.contains("ensure_tenant_instance_rls"));
        assert!(p1.core_sql_bundle.contains("ON CONFLICT (tenant_id, app_instance_id"));
        assert!(p1.core_sql_bundle.contains("DO SELECT FOR UPDATE"));
        // 3 core units + 4 phases * 2 sidecars = 11 SQL units
        assert_eq!(p1.sql_units.len(), 11);
        assert!(
            p1.sql_units
                .iter()
                .any(|u| u.path.ends_with("priority_03_converge.sql")
                    && u.content.contains("lock_timeout = '2s'"))
        );
        assert!(
            p1.sql_units
                .iter()
                .any(|u| u.path.ends_with("notes_ext_03_converge.sql")
                    && u.content.contains("CREATE OR REPLACE VIEW desk.v_work_item_notes_ext"))
        );
    }

    #[test]
    fn sql_linter_rejects_3vl_dynamic_execute_and_reverted_beta4_constructs() {
        let cases = [
            (
                "SELECT id FROM desk.work_item WHERE status NOT IN ('closed')",
                LintViolationKind::NotInForbidden,
            ),
            (
                "SELECT id FROM desk.work_item WHERE id NOT IN (SELECT id FROM desk.other)",
                LintViolationKind::NotInForbidden,
            ),
            (
                "SELECT a.id FROM desk.work_item a LEFT JOIN desk.other b ON b.id = a.id",
                LintViolationKind::OuterJoinForbidden,
            ),
            (
                "SELECT a.id FROM desk.work_item a FULL OUTER JOIN desk.other b ON b.id = a.id",
                LintViolationKind::OuterJoinForbidden,
            ),
            (
                "SELECT CASE WHEN status = 'open' THEN 1 END FROM desk.work_item",
                LintViolationKind::CaseWithoutElse,
            ),
            (
                "EXECUTE 'DROP TABLE desk.work_item'",
                LintViolationKind::DynamicExecuteForbidden,
            ),
            (
                "SELECT * FROM GRAPH_TABLE (my_graph MATCH (a) COLUMNS (a.id))",
                LintViolationKind::RevertedBeta4Construct,
            ),
            (
                "UPDATE desk.work_item FOR PORTION OF valid_during FROM '2026-01-01' TO '2026-02-01' SET status = 'x'",
                LintViolationKind::RevertedBeta4Construct,
            ),
            (
                "ALTER TABLE desk.work_item_fact MERGE PARTITIONS (p1, p2) INTO p12",
                LintViolationKind::RevertedBeta4Construct,
            ),
            (
                "SELECT pg_get_table_ddl('desk.work_item')",
                LintViolationKind::RevertedBeta4Construct,
            ),
            (
                "SELECT pg_enable_data_checksums()",
                LintViolationKind::RevertedBeta4Construct,
            ),
        ];

        for (sql, expected_kind) in cases {
            let vs = lint_sql("fixture", sql);
            assert!(
                vs.iter().any(|v| v.kind == expected_kind),
                "expected {:?} for `{sql}`, got {vs:?}",
                expected_kind
            );
        }

        // Positive control: clean INNER JOIN + CASE WITH ELSE + NOT EXISTS passes
        let clean = lint_sql(
            "clean",
            "SELECT wi.id, CASE WHEN wi.status = 'open' THEN 1 ELSE 0 END \
             FROM desk.work_item wi \
             INNER JOIN migration_staging.work_item__priority wp ON wp.id = wi.id \
             WHERE NOT EXISTS (SELECT 1 FROM desk.other o WHERE o.id = wi.id)",
        );
        assert!(clean.is_empty(), "expected clean SQL, got {clean:?}");
    }

    #[test]
    fn json_schema_export_contains_core_sections() {
        let schema = forma_ir_json_schema();
        assert_eq!(
            schema["$schema"],
            "https://json-schema.org/draft/2020-12/schema"
        );
        assert!(schema["properties"]["package"].is_object());
        assert!(schema["properties"]["entities"].is_object());
        assert!(
            schema["properties"]["entities"]["additionalProperties"]["properties"]
                ["temporal_foreign_keys"]
                .is_object()
        );
    }

    #[test]
    fn temporal_foreign_key_validation_and_sql_codegen_work() {
        let mut ir = sample_ir();
        ir.entities.insert(
            "resource_window".to_string(),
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
        // Child name sorts before parent (`allocation` < `resource_window`) to verify order independence.
        ir.entities.insert(
            "allocation".to_string(),
            EntityDef {
                aggregate_head: false,
                read_only_projection: false,
                temporal_key: Some(TemporalKeyDef {
                    key_columns: vec!["resource_id".to_string()],
                    range_column: "valid_during".to_string(),
                }),
                temporal_foreign_keys: vec![TemporalForeignKeyDef {
                    columns: vec!["resource_id".to_string()],
                    range_column: "valid_during".to_string(),
                    references_entity: "resource_window".to_string(),
                    references_columns: vec!["resource_id".to_string()],
                    references_range_column: "valid_during".to_string(),
                    on_delete: Some("NO ACTION".to_string()),
                    on_update: Some("NO ACTION".to_string()),
                }],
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

        ir.validate().expect("valid temporal FK IR");
        let sha = ir.ir_sha256(COMPILER_VERSION).expect("sha256");
        let units = crate::codegen_sql::generate_sql_units(&ir, &sha);
        let tables_sql = &units[1].content;
        assert!(
            tables_sql.contains(
                "FOREIGN KEY (tenant_id, app_instance_id, resource_id, PERIOD valid_during)"
            ),
            "expected FOREIGN KEY ... PERIOD in generated SQL:\n{tables_sql}"
        );
        assert!(
            tables_sql.contains(
                "REFERENCES desk.resource_window (tenant_id, app_instance_id, resource_id, PERIOD valid_during)"
            ),
            "expected REFERENCES ... PERIOD in generated SQL:\n{tables_sql}"
        );
        assert!(tables_sql.contains("ON DELETE NO ACTION"));
        assert!(tables_sql.contains("ON UPDATE NO ACTION"));

        // Negative control: unsupported PG 19 PERIOD ON DELETE action must fail validation.
        let mut bad_action = ir.clone();
        bad_action
            .entities
            .get_mut("allocation")
            .unwrap()
            .temporal_foreign_keys[0]
            .on_delete = Some("RESTRICT".to_string());
        assert!(
            matches!(bad_action.validate(), Err(FormaError::Validation(msg)) if msg.contains("NO ACTION")),
            "expected validation error for unsupported PG 19 PERIOD ON DELETE RESTRICT"
        );

        // Negative control: temporal_key referencing nonexistent key_column must fail validation.
        let mut bad_tk = ir.clone();
        bad_tk
            .entities
            .get_mut("resource_window")
            .unwrap()
            .temporal_key
            .as_mut()
            .unwrap()
            .key_columns = vec!["no_such_col".to_string()];
        assert!(
            matches!(bad_tk.validate(), Err(FormaError::Validation(msg)) if msg.contains("no_such_col")),
            "expected validation error for nonexistent temporal_key column"
        );

        // Projection writer preserves declared builtin types (numeric, timestamptz, jsonb).
        let mut pw_ir = ir.clone();
        pw_ir.entities.get_mut("allocation").unwrap().read_only_projection = true;
        pw_ir.projection_writers.insert(
            "project_typed".to_string(),
            ProjectionWriterDef {
                parent_entity: "resource_window".to_string(),
                parent_id_param: "parent_id".to_string(),
                targets: vec![ProjectionTargetDef {
                    entity: "allocation".to_string(),
                    param_name: "rows".to_string(),
                    unique_columns: vec!["parent_id".to_string(), "resource_id".to_string()],
                    columns: vec![
                        ProjectionColumnDef {
                            name: "amount".to_string(),
                            pg_type: "numeric".to_string(),
                        },
                        ProjectionColumnDef {
                            name: "seen_at".to_string(),
                            pg_type: "timestamptz".to_string(),
                        },
                        ProjectionColumnDef {
                            name: "meta".to_string(),
                            pg_type: "jsonb".to_string(),
                        },
                    ],
                }],
            },
        );
        let pw_units = crate::codegen_sql::generate_sql_units(&pw_ir, &sha);
        let pw_sql = &pw_units[2].content;
        assert!(
            pw_sql.contains("AS r(amount numeric, seen_at timestamptz, meta jsonb)"),
            "expected preserved builtin types in jsonb_to_recordset:\n{pw_sql}"
        );

        // Negative control: targeting an entity without a temporal_key must fail validation.
        let mut bad = ir.clone();
        bad.entities
            .get_mut("allocation")
            .unwrap()
            .temporal_foreign_keys[0]
            .references_entity = "work_item".to_string();
        assert!(
            matches!(bad.validate(), Err(FormaError::Validation(msg)) if msg.contains("temporal_key")),
            "expected validation error when target lacks temporal_key"
        );

        // Long table names sharing a 63-byte prefix must produce distinct <=63-byte constraint names
        let n1 = crate::codegen_sql::temporal_fk_constraint_name(
            "very_long_organization_resource_allocation_schedule_entry_alpha",
            "very_long_organization_resource_availability_window_parent",
            0,
        );
        let n2 = crate::codegen_sql::temporal_fk_constraint_name(
            "very_long_organization_resource_allocation_schedule_entry_beta",
            "very_long_organization_resource_availability_window_parent",
            0,
        );
        assert!(n1.len() <= 63 && n2.len() <= 63);
        assert_ne!(n1, n2);
    }

    #[test]
    fn ledgerdesk_forma_ir_sha256_is_unchanged() {
        let manifest_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../forma/ledgerdesk/forma.toml");
        let pkg = FormaPackage::compile_from_manifest(&manifest_path)
            .expect("compile LedgerDesk manifest");
        assert_eq!(
            pkg.manifest.package_sha256,
            "ba71a46918b6d5fb72bf94ef34fd189e65d5655642f3961ab619a0f0a6ebb250"
        );

        // Verify load_from_toml_strings + compile_ir produces the exact same package.
        let manifest_toml = std::fs::read_to_string(&manifest_path).expect("read forma.toml");
        let work_item_toml = std::fs::read_to_string(
            manifest_path
                .parent()
                .unwrap()
                .join("models/work_item.toml"),
        )
        .expect("read models/work_item.toml");
        let ir = FormaIR::load_from_toml_strings(
            &manifest_toml,
            &[("work_item.toml", &work_item_toml)],
        )
        .expect("load_from_toml_strings");
        let pkg_mem = FormaPackage::compile_ir(&ir).expect("compile_ir");
        assert_eq!(pkg, pkg_mem);
    }

    #[test]
    fn generic_commands_load_validate_and_emit_pg19_sql() {
        let manifest_toml = r#"
[package]
name = "catalog"
schema = "catalog"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/catalog"

[domains.item_name]
base = "text"
trim = true
min_len = 1
max_len = 120
"#;

        let model_toml = r#"
[entities.item]
aggregate_head = true

[entities.item.ledger]
table_name = "item_fact"
partition_interval = "yearly"
partitions = [
  { suffix = "2026", from = "2026-01-01 00:00:00+00", to = "2027-01-01 00:00:00+00" }
]

[[entities.item.columns]]
name = "name"
domain = "catalog.item_name"

[[entities.item.columns]]
name = "status"
type = "text"
default = "'draft'"

[entities.item_window]
aggregate_head = false

[entities.item_window.temporal_key]
key_columns = ["item_id"]
range_column = "valid_during"

[[entities.item_window.columns]]
name = "item_id"
type = "uuid"

[[entities.item_window.columns]]
name = "valid_during"
type = "tstzrange"

[[entities.item_window.columns]]
name = "label"
type = "text"

[events.item_created]
summary = "Item created."
entity = "item"
mcp_tier = "extended"

[events.item_published]
summary = "Item published."
entity = "item"
mcp_tier = "extended"

[events.window_reserved]
summary = "Window reserved."
entity = "item_window"
mcp_tier = "extended"

[commands.create_item]
summary = "Create an item."
idempotent = true
task_event = "item_created"
entity = "item"
kind = "create_entity"
outbox_intent_type = "catalog.item.created"
params = [
  { name = "idempotency_key", pg_type = "text" },
  { name = "name", pg_type = "text" }
]

[commands.publish_item]
summary = "Publish an item."
idempotent = true
task_event = "item_published"
entity = "item"
kind = "update_entity"
outbox_intent_type = "catalog.item.published"
params = [
  { name = "idempotency_key", pg_type = "text" },
  { name = "item_id", pg_type = "uuid" },
  { name = "name", pg_type = "text" },
  { name = "expected_ledger_seq", pg_type = "bigint" }
]
[commands.publish_item.set_columns]
status = "'published'"

[commands.reserve_window]
summary = "Reserve a non-overlapping item window."
idempotent = true
task_event = "window_reserved"
entity = "item_window"
kind = "insert_temporal"
outbox_intent_type = "catalog.item_window.reserved"
params = [
  { name = "idempotency_key", pg_type = "text" },
  { name = "item_id", pg_type = "uuid" },
  { name = "valid_during", pg_type = "tstzrange" },
  { name = "label", pg_type = "text" }
]
"#;

        let ir = FormaIR::load_from_toml_strings(manifest_toml, &[("catalog.toml", model_toml)])
            .expect("valid generic command IR");
        let pkg = FormaPackage::compile_ir(&ir).expect("compile generic commands");
        let routines_sql = &pkg.sql_units[2].content;

        // CreateEntity assertions
        assert!(routines_sql.contains("CREATE OR REPLACE FUNCTION catalog.create_item("));
        assert!(routines_sql.contains("INSERT INTO catalog.item ("));
        assert!(routines_sql.contains("INSERT INTO catalog.item_fact ("));
        assert!(routines_sql.contains("'item_id', v_public_id"));
        assert!(routines_sql.contains("'contract_id', 'catalog.event_item_created'"));

        // UpdateEntity assertions
        assert!(routines_sql.contains("CREATE OR REPLACE FUNCTION catalog.publish_item("));
        assert!(routines_sql.contains("AND t.public_id = p_item_id\n     FOR UPDATE;"));
        assert!(routines_sql.contains("USING ERRCODE = 'P0002'"));
        assert!(routines_sql.contains("USING ERRCODE = 'P0009'"));
        assert!(routines_sql.contains("status = 'published'"));
        assert!(routines_sql.contains("ledger_seq = v_next_seq"));
        assert!(routines_sql.contains("'contract_id', 'catalog.event_item_published'"));

        // InsertTemporal assertions
        assert!(routines_sql.contains("CREATE OR REPLACE FUNCTION catalog.reserve_window("));
        assert!(routines_sql.contains("INSERT INTO catalog.item_window ("));
        assert!(routines_sql.contains("'item_window_id', v_public_id"));
        assert!(routines_sql.contains("'contract_id', 'catalog.event_window_reserved'"));

        // Common security, idempotency, outbox, and notify assertions
        assert!(routines_sql.contains("IF NOT runtime.is_trusted_pooled_session() THEN"));
        assert!(routines_sql.contains("USING ERRCODE = '42501'"));
        assert!(routines_sql.contains("AND ci.bucket_day >= v_today - 7"));
        assert!(routines_sql.contains(
            "ON CONFLICT (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)\n    DO SELECT FOR UPDATE"
        ));
        assert!(routines_sql.contains("USING ERRCODE = 'P0010'"));
        assert!(routines_sql.contains("PERFORM pg_catalog.pg_notify('pgaaf_outbox_ready', v_tenant_id::text);"));
        assert!(routines_sql.contains("PERFORM pg_catalog.pg_notify(\n        'pgaaf_domain_event',"));
        assert!(routines_sql.contains("REVOKE ALL ON FUNCTION catalog.create_item(text, text) FROM PUBLIC;"));
        assert!(routines_sql.contains("GRANT EXECUTE ON FUNCTION catalog.create_item(text, text) TO pgaaf_gateway_role;"));

        // Negative validation controls
        // 1. Unknown param on CreateEntity
        let mut bad_param = ir.clone();
        bad_param
            .commands
            .get_mut("create_item")
            .unwrap()
            .params
            .push(ParamDef {
                name: "nonexistent".into(),
                pg_type: "text".into(),
                domain: None,
                enum_ref: None,
                default: None,
                nullable: false,
            });
        assert!(matches!(
            bad_param.validate(),
            Err(FormaError::Validation(msg)) if msg.contains("nonexistent")
        ));

        // 2. UpdateEntity targeting non-aggregate_head entity
        let mut bad_update_target = ir.clone();
        bad_update_target
            .entities
            .get_mut("item")
            .unwrap()
            .aggregate_head = false;
        assert!(matches!(
            bad_update_target.validate(),
            Err(FormaError::Validation(msg)) if msg.contains("aggregate_head")
        ));

        // 3. UpdateEntity missing expected_ledger_seq
        let mut bad_update_seq = ir.clone();
        bad_update_seq
            .commands
            .get_mut("publish_item")
            .unwrap()
            .params
            .retain(|p| p.name != "expected_ledger_seq");
        assert!(matches!(
            bad_update_seq.validate(),
            Err(FormaError::Validation(msg)) if msg.contains("expected_ledger_seq")
        ));

        // 4. UpdateEntity target id param not uuid
        let mut bad_update_id = ir.clone();
        bad_update_id
            .commands
            .get_mut("publish_item")
            .unwrap()
            .params
            .iter_mut()
            .find(|p| p.name == "item_id")
            .unwrap()
            .pg_type = "text".into();
        assert!(matches!(
            bad_update_id.validate(),
            Err(FormaError::Validation(msg)) if msg.contains("item_id")
        ));

        // 5. InsertTemporal targeting entity without temporal_key
        let mut bad_temporal = ir.clone();
        bad_temporal
            .entities
            .get_mut("item_window")
            .unwrap()
            .temporal_key = None;
        assert!(matches!(
            bad_temporal.validate(),
            Err(FormaError::Validation(msg)) if msg.contains("temporal_key")
        ));

        // 6. Model fragment redefining [package] fails load_from_toml_strings
        let err = FormaIR::load_from_toml_strings(manifest_toml, &[("dup.toml", manifest_toml)])
            .expect_err("redefining [package] must fail");
        assert!(matches!(err, FormaError::Validation(msg) if msg.contains("[package]")));
    }

    #[test]
    fn structured_domains_enums_optional_extensions_and_01_types_compile() {
        let manifest_toml = r#"
[package]
name = "tracker"
schema = "tracker"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/tracker"

[domains.item_title]
base = "text"
trim = true
min_len = 1
max_len = 120

[domains.item_slug]
base = "text"
ascii_pattern = "^[a-z][a-z0-9_-]{1,31}$"

[domains.item_priority]
base = "smallint"
int_range = [0, 4]

[enums.item_status]
labels = ["open", "assigned", "done"]
"#;

        let model_toml = r#"
[entities.item]
aggregate_head = true

[[entities.item.columns]]
name = "title"
domain = "tracker.item_title"

[[entities.item.columns]]
name = "slug"
domain = "tracker.item_slug"

[[entities.item.columns]]
name = "priority"
domain = "tracker.item_priority"

[[entities.item.columns]]
name = "status"
enum = "tracker.item_status"
default = "'open'"

[[entities.item.extensions]]
table_name = "item_assignment"
column_name = "assignee"
type_ref = { kind = "domain", name = "tracker.item_title" }

[queries.list_items]
summary = "List items with optional assignee."
params = []
returns = [
  { name = "item_id", pg_type = "uuid" },
  { name = "assignee", domain = "tracker.item_title", nullable = true }
]
sql_body = """
SELECT i.public_id, a.assignee
FROM tracker.item i
LEFT JOIN tracker.item_assignment a
  ON a.tenant_id = i.tenant_id
 AND a.app_instance_id = i.app_instance_id
 AND a.id = i.id
"""

[events.item_assigned]
summary = "Item assigned."
entity = "item"

[commands.assign_item]
summary = "Assign item."
idempotent = true
task_event = "item_assigned"
entity = "item"
kind = "update_entity"
outbox_intent_type = "tracker.item.assigned"
params = [
  { name = "idempotency_key", pg_type = "text" },
  { name = "item_id", pg_type = "uuid" },
  { name = "assignee", domain = "tracker.item_title" },
  { name = "expected_ledger_seq", pg_type = "bigint" }
]
[commands.assign_item.set_columns]
status = "'assigned'"
[commands.assign_item.extension_mutation]
extension = "item_assignment"
op = "upsert"
param = "assignee"

[commands.unassign_item]
summary = "Clear item assignment."
idempotent = true
task_event = "item_assigned"
entity = "item"
kind = "update_entity"
outbox_intent_type = "tracker.item.unassigned"
params = [
  { name = "idempotency_key", pg_type = "text" },
  { name = "item_id", pg_type = "uuid" },
  { name = "expected_ledger_seq", pg_type = "bigint" }
]
[commands.unassign_item.set_columns]
status = "'open'"
[commands.unassign_item.extension_mutation]
extension = "item_assignment"
op = "clear"
"#;

        let ir = FormaIR::load_from_toml_strings(manifest_toml, &[("tracker.toml", model_toml)])
            .expect("structured IR loads and validates");
        let pkg = FormaPackage::compile_ir(&ir).expect("structured IR compiles");

        // Unit 1 is enum-only 01_types.sql with pre_commit_tx = true
        assert_eq!(pkg.sql_units[0].path, "01_types.sql");
        assert!(pkg.sql_units[0].pre_commit_tx);
        assert!(pkg.sql_units[0].content.contains("CREATE TYPE tracker.item_status AS ENUM"));
        assert!(pkg.sql_units[0].content.contains("ADD VALUE IF NOT EXISTS 'assigned'"));
        assert!(!pkg.sql_units[0].content.contains("CREATE DOMAIN"));

        // Unit 2 holds CREATE DOMAIN + OptionalExtensionDef table + ensure_tenant_instance_rls + DELETE grant
        assert_eq!(pkg.sql_units[1].path, "02_tables_rls.sql");
        assert!(!pkg.sql_units[1].pre_commit_tx);
        assert!(pkg.sql_units[1].content.contains("CREATE DOMAIN tracker.item_title AS text"));
        assert!(pkg.sql_units[1].content.contains("btrim(VALUE, E' \\t\\n\\r')"));
        assert!(pkg.sql_units[1].content.contains("CREATE TABLE tracker.item_assignment"));
        assert!(pkg.sql_units[1].content.contains("runtime.ensure_tenant_instance_rls('tracker.item_assignment'::regclass"));
        assert!(pkg.sql_units[1].content.contains("GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE tracker.item_assignment TO pgaaf_kernel_exec;"));

        // Unit 3 holds Upsert/Clear extension SQL + contract_type_facets upserts
        assert!(pkg.sql_units[2].content.contains("INSERT INTO tracker.item_assignment"));
        assert!(pkg.sql_units[2].content.contains("DELETE FROM tracker.item_assignment"));
        assert!(pkg.sql_units[2].content.contains("INSERT INTO runtime.contract_type_facets"));
        assert!(pkg.sql_units[2].content.contains("\"minLength\":1"));
        assert!(pkg.sql_units[2].content.contains("\"maximum\":4"));

        // Rust codegen emits PgEnumLabel, PgDomainValue, conditional OnceLock<Regex>, Option<ItemTitle>
        assert!(pkg.rust_module.contains("pub enum ItemStatus"));
        assert!(pkg.rust_module.contains("impl PgEnumLabel for ItemStatus"));
        assert!(pkg.rust_module.contains("pub struct ItemTitle(String);"));
        assert!(pkg.rust_module.contains("impl PgDomainValue for ItemTitle"));
        assert!(pkg.rust_module.contains("pub struct ItemPriority(i16);"));
        assert!(pkg.rust_module.contains("use regex::Regex;"));
        assert!(pkg.rust_module.contains("pub assignee: Option<ItemTitle>,"));
    }
}
