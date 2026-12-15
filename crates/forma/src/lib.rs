#![forbid(unsafe_code)]

pub mod codegen_rust;
pub mod codegen_sql;
pub mod ir;
pub mod linter;
pub mod package;

pub use ir::{
    COMPILER_VERSION, FormaError, FormaIR, TemporalForeignKeyDef, TemporalKeyDef,
    forma_ir_json_schema,
};
pub use linter::{LintViolation, LintViolationKind, lint_check_expr, lint_sql};
pub use package::{FormaManifest, FormaPackage, sha256_hex};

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
                pg_type: "text".to_string(),
                check: "pg_catalog.char_length(pg_catalog.btrim(VALUE)) BETWEEN 1 AND 200"
                    .to_string(),
            },
        );

        let mut entities = BTreeMap::new();
        entities.insert(
            "work_item".to_string(),
            EntityDef {
                aggregate_head: true,
                temporal_key: None,
                temporal_foreign_keys: vec![],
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
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "status".to_string(),
                        pg_type: Some("text".to_string()),
                        domain: None,
                        default: Some("'open'".to_string()),
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "title_upper".to_string(),
                        pg_type: Some("text".to_string()),
                        domain: None,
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
                    default: None,
                }],
                sql_body: "SELECT wi.public_id FROM desk.work_item wi INNER JOIN migration_staging.work_item__priority wp ON wp.tenant_id = wi.tenant_id AND wp.app_instance_id = wi.app_instance_id AND wp.id = wi.id".to_string(),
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
                        default: None,
                    },
                    ParamDef {
                        name: "title".into(),
                        pg_type: "text".into(),
                        default: None,
                    },
                    ParamDef {
                        name: "priority".into(),
                        pg_type: "smallint".into(),
                        default: Some("2".into()),
                    },
                ],
                outbox_intent_type: "ledgerdesk.work_item.created".to_string(),
                outbox_ordering: "strict_fifo".to_string(),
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
            entities,
            queries,
            commands,
            events,
            policies: BTreeMap::new(),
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
                temporal_key: Some(TemporalKeyDef {
                    key_columns: vec!["resource_id".to_string()],
                    range_column: "valid_during".to_string(),
                }),
                temporal_foreign_keys: vec![],
                ledger: None,
                columns: vec![
                    ColumnDef {
                        name: "resource_id".to_string(),
                        pg_type: Some("uuid".to_string()),
                        domain: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "valid_during".to_string(),
                        pg_type: Some("tstzrange".to_string()),
                        domain: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                ],
                sidecars: vec![],
            },
        );
        // Child name sorts before parent (`allocation` < `resource_window`) to verify order independence.
        ir.entities.insert(
            "allocation".to_string(),
            EntityDef {
                aggregate_head: false,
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
                ledger: None,
                columns: vec![
                    ColumnDef {
                        name: "resource_id".to_string(),
                        pg_type: Some("uuid".to_string()),
                        domain: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                    ColumnDef {
                        name: "valid_during".to_string(),
                        pg_type: Some("tstzrange".to_string()),
                        domain: None,
                        default: None,
                        check: None,
                        generated_virtual: None,
                        nullable: false,
                    },
                ],
                sidecars: vec![],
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
}
