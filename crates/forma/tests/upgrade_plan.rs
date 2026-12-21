use pgaaf_forma::compat::{CompatibilityVerdict, RollbackCompatibility};
use pgaaf_forma::ir::{
    CheckConstraintDef, ColumnDef, EntityDef, ForeignKeyDef, FormaIR, IndexDef, LedgerDef,
    ParamDef, PartitionWindowDef, SidecarConvergence, SidecarDef, UniqueConstraintDef,
};
use pgaaf_forma::upgrade::plan_upgrade;
use std::path::Path;

fn load_atelier_ir() -> FormaIR {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../forma/atelier/forma.toml");
    FormaIR::load_from_manifest(&manifest).expect("load atelier IR")
}

#[test]
fn plan_upgrade_emits_tx1_enum_shadowswap_rebind_and_paired_rollback() {
    let from = load_atelier_ir();
    let mut to = from.clone();
    to.enums
        .get_mut("release_channel")
        .unwrap()
        .labels
        .push("nightly".to_string());
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: Some("pg_catalog.char_length(owner_team) > 0".to_string()),
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });

    let plan = plan_upgrade(&from, &to).expect("plan upgrade");
    assert_eq!(
        plan.compatibility.verdict,
        CompatibilityVerdict::ExpandContractRequired
    );
    assert_eq!(
        plan.compatibility.rollback_compatibility,
        RollbackCompatibility::FacetHiddenEnumLabels
    );
    assert_eq!(
        plan.tx1_enum_additions,
        vec!["atelier.release_channel:nightly".to_string()]
    );
    let tx1 = plan.tx1_enum_sql.as_deref().expect("tx1 sql");
    assert!(tx1.contains("ALTER TYPE atelier.release_channel ADD VALUE IF NOT EXISTS 'nightly';"));
    assert_eq!(plan.shadow_swapped_entities, vec!["model_project".to_string()]);
    assert_eq!(plan.tx2_forward_units.len(), 4);
    assert_eq!(plan.tx2_rollback_units.len(), 3);
    assert!(plan.tx2_contract_sql.is_some());

    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(cutover.contains("SET LOCAL lock_timeout = '2s';"));
    assert!(cutover.contains("model_project_latest_revision_tenant_id_app_instance_id_id_fkey"));

    let routines = &plan.tx2_forward_units[3].sql;
    assert!(routines.contains("CREATE OR REPLACE VIEW atelier.v_project_ast_entities"));
    assert!(routines.contains("ON CONFLICT (contract_id) DO UPDATE SET"));

    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert!(rb_tables.contains("RENAME TO model_project__rb_"));
    assert!(rb_tables.contains("RENAME TO model_project;"));
    let rb_restore = &plan.tx2_rollback_units[2].sql;
    assert!(rb_restore.contains("DROP TABLE IF EXISTS atelier.model_project__rb_"));
    assert!(rb_restore.contains("ARRAY['canary', 'beta', 'stable']::text[]"));
}

#[test]
fn non_enum_upgrade_emits_no_tx1_sql() {
    let from = load_atelier_ir();
    let mut to = from.clone();
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "cost_center".to_string(),
            pg_type: "text".to_string(),
            default: "'core'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    let plan = plan_upgrade(&from, &to).expect("plan non-enum upgrade");
    assert!(plan.tx1_enum_sql.is_none());
    assert!(plan.tx1_enum_additions.is_empty());
    assert_eq!(
        plan.compatibility.rollback_compatibility,
        RollbackCompatibility::Safe
    );
}

#[test]
fn multiple_shadow_swap_sidecars_group_into_single_cutover_with_lock_and_reconcile() {
    let from = load_atelier_ir();
    let mut to = from.clone();
    let entity = to.entities.get_mut("model_project").unwrap();
    entity.sidecars.push(SidecarDef {
        attribute: "owner_team".to_string(),
        pg_type: "text".to_string(),
        default: "'platform'".to_string(),
        check: None,
        convergence: SidecarConvergence::ShadowSwap,
        live_in_base: false,
    });
    entity.sidecars.push(SidecarDef {
        attribute: "cost_center".to_string(),
        pg_type: "text".to_string(),
        default: "'core'".to_string(),
        check: None,
        convergence: SidecarConvergence::ShadowSwap,
        live_in_base: false,
    });

    let plan = plan_upgrade(&from, &to).expect("plan multi shadowswap");
    assert_eq!(plan.shadow_swapped_entities, vec!["model_project".to_string()]);

    let backfill = &plan.tx2_forward_units[1].sql;
    assert!(backfill.contains("LOCK TABLE atelier.model_project IN SHARE ROW EXCLUSIVE MODE;"));

    let cutover = &plan.tx2_forward_units[2].sql;
    assert_eq!(cutover.matches("RENAME TO model_project__prev_").count(), 1);
    assert!(cutover.contains("LOCK TABLE atelier.model_project IN SHARE ROW EXCLUSIVE MODE;"));
    assert!(cutover.contains("migration_staging.model_project__owner_team s0"));
    assert!(cutover.contains("migration_staging.model_project__cost_center s1"));

    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert_eq!(rb_tables.matches("RENAME TO model_project__rb_").count(), 1);
    assert!(rb_tables.contains("LOCK TABLE atelier.model_project IN ACCESS EXCLUSIVE MODE;"));
    assert!(rb_tables.contains("TRUNCATE TABLE atelier.model_project__prev_"));
    assert!(rb_tables.contains("OVERRIDING SYSTEM VALUE"));
    assert!(rb_tables.contains("DROP TABLE IF EXISTS migration_staging.model_project__owner_team;"));
    assert!(rb_tables.contains("DROP TABLE IF EXISTS migration_staging.model_project__cost_center;"));
}

#[test]
fn upgrade_handles_defaulted_query_overload_column_check_removal_task_binding_and_rollback_deps() {
    let mut from = load_atelier_ir();
    from.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .iter_mut()
        .find(|c| c.name == "title")
        .unwrap()
        .check = Some("pg_catalog.char_length(title) <= 200".to_string());

    let mut to = from.clone();
    to.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .iter_mut()
        .find(|c| c.name == "title")
        .unwrap()
        .check = None;
    to.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "display_order".to_string(),
            pg_type: Some("integer".to_string()),
            domain: None,
            enum_ref: None,
            nullable: false,
            default: Some("0".to_string()),
            check: None,
            generated_virtual: None,
        });
    let q = to.queries.get_mut("list_projects").unwrap();
    q.params.push(ParamDef {
        name: "max_rows".to_string(),
        pg_type: "integer".to_string(),
        domain: None,
        enum_ref: None,
        default: Some("100".to_string()),
        nullable: false,
    });
    q.sql_body = format!("{} -- reads display_order", q.sql_body);
    to.commands.get_mut("create_project").unwrap().task_event = None;

    let plan = plan_upgrade(&from, &to).expect("plan non-breaking evolutions");
    let expand = &plan.tx2_forward_units[0].sql;
    assert!(expand.contains("DROP CONSTRAINT %I"));
    assert!(expand.contains("c.conrelid = 'atelier.model_project'::regclass"));
    assert!(!expand.contains("ADD CHECK (pg_catalog.char_length(title) <= 200);"));

    let routines = &plan.tx2_forward_units[3].sql;
    assert!(routines.contains("DROP FUNCTION IF EXISTS atelier.list_projects();"));
    assert!(routines.contains("DELETE FROM runtime.contract_task_bindings WHERE command_proc_oid = 'atelier.create_project("));

    let rb_routines = &plan.tx2_rollback_units[0].sql;
    assert!(rb_routines.contains("DROP FUNCTION IF EXISTS atelier.list_projects(integer);"));

    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert!(rb_tables.contains("ALTER TABLE atelier.model_project DROP COLUMN IF EXISTS display_order;"));
    assert!(rb_tables.contains("ALTER TABLE atelier.model_project ADD CHECK (pg_catalog.char_length(title) <= 200);"));
}

#[test]
fn sequential_shadow_swap_preserves_prior_converged_sidecar_columns_forward_and_rollback() {
    let v1 = load_atelier_ir();
    let mut v2 = v1.clone();
    v2.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: Some("pg_catalog.char_length(owner_team) > 0".to_string()),
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });

    let mut v3 = v2.clone();
    v3.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "cost_center".to_string(),
            pg_type: "text".to_string(),
            default: "'core'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });

    let plan = plan_upgrade(&v2, &v3).expect("plan v2->v3 shadowswap");
    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(
        cutover.contains("owner_team text NOT NULL DEFAULT 'platform' CHECK (pg_catalog.char_length(owner_team) > 0)"),
        "__next must retain prior ShadowSwap column definition:\n{cutover}"
    );
    assert!(
        cutover.contains("b.owner_team"),
        "INSERT INTO __next must copy stored prior ShadowSwap values from live base table:\n{cutover}"
    );
    assert!(
        cutover.contains("s0.cost_center"),
        "INSERT INTO __next must join new ShadowSwap sidecar:\n{cutover}"
    );

    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert!(
        rb_tables.contains("owner_team") && rb_tables.contains("OVERRIDING SYSTEM VALUE"),
        "rollback reconciliation must preserve prior ShadowSwap column:\n{rb_tables}"
    );
}

#[test]
fn vertical_extension_view_uses_left_join_coalesce_and_existing_entity_evolutions_roundtrip() {
    let from = load_atelier_ir();
    let mut to = from.clone();

    // 1. VerticalExtension sidecar (Linear #5)
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "billing_tag".to_string(),
            pg_type: "text".to_string(),
            default: "'std'".to_string(),
            check: None,
            convergence: SidecarConvergence::VerticalExtension,
            live_in_base: false,
        });

    // 2. Column DEFAULT change (Linear #6)
    to.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .iter_mut()
        .find(|c| c.name == "status")
        .unwrap()
        .default = Some("'verified'::atelier.project_status".to_string());

    // 3. Add ledger to existing entity without one (Linear #7)
    to.entities
        .get_mut("model_revision")
        .unwrap()
        .ledger = Some(LedgerDef {
        table_name: "model_revision_fact".to_string(),
        partition_interval: "yearly".to_string(),
        partitions: vec![PartitionWindowDef {
            suffix: "2026".to_string(),
            from: "2026-01-01 00:00:00+00".to_string(),
            to: "2027-01-01 00:00:00+00".to_string(),
        }],
    });

    // 4. Add a defaulted column to existing entity AND a new entity with FK referencing it (Graphify ...V2)
    to.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "external_code".to_string(),
            pg_type: Some("text".to_string()),
            domain: None,
            enum_ref: None,
            default: Some("'default-code'".to_string()),
            check: None,
            generated_virtual: None,
            nullable: false,
        });
    to.entities.insert(
        "project_tag".to_string(),
        EntityDef {
            aggregate_head: false,
            read_only_projection: false,
            temporal_key: None,
            temporal_foreign_keys: vec![],
            foreign_keys: vec![ForeignKeyDef {
                columns: vec!["project_external_code".to_string()],
                references_entity: "model_project".to_string(),
                references_columns: vec!["external_code".to_string()],
                on_delete: Some("RESTRICT".to_string()),
                on_update: None,
            }],
            unique_constraints: vec![],
            check_constraints: vec![],
            indexes: vec![],
            ledger: None,
            columns: vec![ColumnDef {
                name: "project_external_code".to_string(),
                pg_type: Some("text".to_string()),
                domain: None,
                enum_ref: None,
                default: None,
                check: None,
                generated_virtual: None,
                nullable: false,
            }],
            sidecars: vec![],
            extensions: vec![],
        },
    );

    // 5. Modify an existing index definition keeping the same name (Graphify ...Vm)
    let mut from_with_idx = from.clone();
    from_with_idx
        .entities
        .get_mut("model_project")
        .unwrap()
        .indexes
        .push(IndexDef {
            name: "idx_model_project_lookup".to_string(),
            method: "btree".to_string(),
            expressions: vec!["slug".to_string()],
        });
    to.entities
        .get_mut("model_project")
        .unwrap()
        .indexes
        .push(IndexDef {
            name: "idx_model_project_lookup".to_string(),
            method: "btree".to_string(),
            expressions: vec!["slug".to_string(), "status".to_string()],
        });

    let plan = plan_upgrade(&from_with_idx, &to).expect("plan combined evolutions");

    // Verify VerticalExtension view uses LEFT JOIN + COALESCE
    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(cutover.contains("LEFT JOIN migration_staging.model_project__billing_tag s"));
    assert!(cutover.contains("COALESCE(s.billing_tag, 'std') AS billing_tag"));

    // Verify Unit 01: column DEFAULT change, ledger creation, and existing-entity ADD COLUMN before new-entity FK
    let expand = &plan.tx2_forward_units[0].sql;
    assert!(expand.contains("ALTER TABLE atelier.model_project ALTER COLUMN status SET DEFAULT 'verified'::atelier.project_status;"));
    assert!(expand.contains("CREATE TABLE atelier.model_revision_fact"));
    let add_col_pos = expand
        .find("ALTER TABLE atelier.model_project ADD COLUMN IF NOT EXISTS external_code")
        .expect("ADD COLUMN external_code");
    let fk_pos = expand
        .find("REFERENCES atelier.model_project (tenant_id, app_instance_id, external_code)")
        .expect("new entity FK referencing external_code");
    assert!(
        add_col_pos < fk_pos,
        "existing-entity ADD COLUMN must run before new-entity FK creation"
    );

    // Verify Rollback Unit 02: default restored, added ledger dropped, modified same-name index restored
    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert!(rb_tables.contains("ALTER TABLE atelier.model_project ALTER COLUMN status SET DEFAULT"));
    assert!(rb_tables.contains("DROP TABLE IF EXISTS atelier.model_revision_fact;"));
    assert!(rb_tables.contains("DROP INDEX IF EXISTS atelier.idx_model_project_lookup;"));
    assert!(rb_tables.contains("CREATE INDEX idx_model_project_lookup ON atelier.model_project USING btree (slug);"));
}

#[test]
fn doc_0508_forma_toml_example_parses_and_validates() {
    let doc_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md");
    let doc = std::fs::read_to_string(&doc_path).expect("read 0508 doc");
    let start = doc
        .find("```toml\n# forma.toml")
        .expect("find §6.1 forma.toml fence")
        + "```toml\n".len();
    let end = doc[start..].find("```").expect("find closing fence") + start;
    let snippet = &doc[start..end];

    let tmp = std::env::temp_dir().join(format!("pgaaf-doc-0508-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    let manifest_path = tmp.join("forma.toml");
    std::fs::write(&manifest_path, snippet).expect("write temp forma.toml");
    let ir = FormaIR::load_from_manifest(&manifest_path)
        .expect("parse and validate 0508 §6.1 TOML example via FormaIR::load_from_manifest");
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(ir.enums.contains_key("work_item_status"));
    assert!(ir.entities.contains_key("work_item"));
}

#[test]
fn removed_entity_constraints_and_inline_check_isolation_roundtrip() {
    let mut from = load_atelier_ir();
    let proj = from.entities.get_mut("model_project").unwrap();
    proj.columns
        .iter_mut()
        .find(|c| c.name == "title")
        .unwrap()
        .check = Some("pg_catalog.char_length(title) <= 200".to_string());
    proj.check_constraints.push(CheckConstraintDef {
        name: "title_non_empty".to_string(),
        expr: "pg_catalog.char_length(pg_catalog.btrim(title)) > 0".to_string(),
    });
    proj.check_constraints.push(CheckConstraintDef {
        name: "legacy_title_guard".to_string(),
        expr: "title <> 'forbidden'".to_string(),
    });
    proj.unique_constraints.push(UniqueConstraintDef {
        name: Some("uq_model_project_title".to_string()),
        columns: vec!["title".to_string()],
    });
    proj.indexes.push(IndexDef {
        name: "idx_model_project_legacy".to_string(),
        method: "btree".to_string(),
        expressions: vec!["title".to_string()],
    });

    let mut to = from.clone();
    let to_proj = to.entities.get_mut("model_project").unwrap();
    // Remove inline column check while retaining entity-level `title_non_empty` check
    to_proj
        .columns
        .iter_mut()
        .find(|c| c.name == "title")
        .unwrap()
        .check = None;
    // Remove entity-level check, unique constraint, and index
    to_proj
        .check_constraints
        .retain(|c| c.name != "legacy_title_guard");
    to_proj
        .unique_constraints
        .retain(|u| u.name.as_deref() != Some("uq_model_project_title"));
    to_proj
        .indexes
        .retain(|i| i.name != "idx_model_project_legacy");

    let plan = plan_upgrade(&from, &to).expect("plan constraint removals");
    let expand = &plan.tx2_forward_units[0].sql;
    assert!(
        expand.contains("AND c.conname NOT IN ('model_project_title_non_empty')"),
        "inline check drop must preserve retained entity-level check:\n{expand}"
    );
    assert!(expand.contains("ALTER TABLE atelier.model_project DROP CONSTRAINT IF EXISTS model_project_legacy_title_guard;"));
    assert!(expand.contains("ALTER TABLE atelier.model_project DROP CONSTRAINT IF EXISTS uq_model_project_title;"));
    assert!(expand.contains("DROP INDEX IF EXISTS atelier.idx_model_project_legacy;"));

    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert!(rb_tables.contains("ALTER TABLE atelier.model_project ADD CONSTRAINT model_project_legacy_title_guard CHECK (title <> 'forbidden');"));
    assert!(rb_tables.contains("ALTER TABLE atelier.model_project ADD CONSTRAINT uq_model_project_title UNIQUE (tenant_id, app_instance_id, title);"));
    assert!(rb_tables.contains("CREATE INDEX IF NOT EXISTS idx_model_project_legacy ON atelier.model_project USING btree (title);"));
}

#[test]
fn multi_entity_shadow_swap_rollback_and_deferred_sidecar_index_and_live_sidecar_drop() {
    let from = load_atelier_ir();
    let mut to = from.clone();

    // ShadowSwap BOTH model_project (parent) and model_revision (child)
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    to.entities
        .get_mut("model_project")
        .unwrap()
        .indexes
        .push(IndexDef {
            name: "idx_model_project_owner_team".to_string(),
            method: "btree".to_string(),
            expressions: vec!["owner_team".to_string()],
        });
    to.entities
        .get_mut("model_revision")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "build_host".to_string(),
            pg_type: "text".to_string(),
            default: "'ci'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });

    // Add a new entity with a live_in_base = true sidecar
    to.entities.insert(
        "release_note".to_string(),
        EntityDef {
            aggregate_head: false,
            read_only_projection: false,
            temporal_key: None,
            temporal_foreign_keys: vec![],
            foreign_keys: vec![],
            unique_constraints: vec![],
            check_constraints: vec![],
            indexes: vec![],
            ledger: None,
            columns: vec![ColumnDef {
                name: "summary".to_string(),
                pg_type: Some("text".to_string()),
                domain: None,
                enum_ref: None,
                default: Some("''".to_string()),
                check: None,
                generated_virtual: None,
                nullable: false,
            }],
            sidecars: vec![SidecarDef {
                attribute: "author_tag".to_string(),
                pg_type: "text".to_string(),
                default: "'bot'".to_string(),
                check: None,
                convergence: SidecarConvergence::VerticalExtension,
                live_in_base: true,
            }],
            extensions: vec![],
        },
    );

    let plan = plan_upgrade(&from, &to).expect("plan multi-entity shadowswap");

    // P2 #6: Index on new ShadowSwap sidecar attribute must NOT appear in Unit 01, only in Unit 03
    let expand = &plan.tx2_forward_units[0].sql;
    assert!(
        !expand.contains("idx_model_project_owner_team"),
        "Unit 01 must defer indexes on shadow-swapped entities:\n{expand}"
    );
    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(
        cutover.contains("CREATE INDEX idx_model_project_owner_team ON atelier.model_project USING btree (owner_team);"),
        "Unit 03 post-rename must create index on new sidecar column:\n{cutover}"
    );

    // P2 #3: Multi-entity rollback must drop outgoing FKs on both __prev tables BEFORE either TRUNCATE,
    // and re-add outgoing FKs AFTER both renames complete.
    let rb_tables = &plan.tx2_rollback_units[1].sql;
    let drop_rev_prev_fk = rb_tables
        .find("WHERE conrelid = 'atelier.model_revision__prev_")
        .expect("drop outgoing FKs on model_revision__prev");
    let first_truncate = rb_tables
        .find("TRUNCATE TABLE atelier.")
        .expect("first TRUNCATE");
    assert!(
        drop_rev_prev_fk < first_truncate,
        "outgoing FKs on __prev tables must be dropped before any TRUNCATE"
    );
    let last_rename = rb_tables
        .rfind("RENAME TO model_revision;")
        .expect("rename model_revision__prev back");
    let readd_rev_fk = rb_tables
        .rfind("REFERENCES atelier.model_project")
        .expect("re-add FK referencing restored model_project");
    assert!(
        last_rename < readd_rev_fk,
        "FK re-creation must happen after all shadow-swapped entities are restored"
    );

    // P2 #4: Added entity's live_in_base sidecar must be dropped before its base table
    let drop_live_sc = rb_tables
        .find("DROP TABLE IF EXISTS migration_staging.release_note__author_tag;")
        .expect("drop live sidecar of added entity");
    let drop_added_entity = rb_tables
        .find("DROP TABLE IF EXISTS atelier.release_note;")
        .expect("drop added entity");
    assert!(
        drop_live_sc < drop_added_entity,
        "live sidecar staging table must be dropped before added entity base table"
    );
}

#[test]
fn rollback_handles_view_summary_only_edit_command_default_removal_expanded_shadow_col_and_fk_on_update() {
    let mut from = load_atelier_ir();
    // Give model_revision -> model_project FK an explicit ON UPDATE CASCADE
    from.entities
        .get_mut("model_revision")
        .unwrap()
        .foreign_keys
        .push(ForeignKeyDef {
            columns: vec!["project_id".to_string()],
            references_entity: "model_project".to_string(),
            references_columns: vec!["id".to_string()],
            on_delete: Some("RESTRICT".to_string()),
            on_update: Some("RESTRICT".to_string()),
        });

    let mut to = from.clone();
    // 1. Summary-only change on view must NOT emit DROP VIEW (preserves dependent queries)
    to.views
        .get_mut("v_project_ast_entities")
        .unwrap()
        .summary = "Updated summary only".to_string();

    // 2. Add BOTH a ShadowSwap sidecar AND an ordinary defaulted column on model_project
    let proj = to.entities.get_mut("model_project").unwrap();
    proj.sidecars.push(SidecarDef {
        attribute: "owner_team".to_string(),
        pg_type: "text".to_string(),
        default: "'platform'".to_string(),
        check: None,
        convergence: SidecarConvergence::ShadowSwap,
        live_in_base: false,
    });
    proj.columns.push(ColumnDef {
        name: "display_rank".to_string(),
        pg_type: Some("integer".to_string()),
        domain: None,
        enum_ref: None,
        default: Some("0".to_string()),
        check: None,
        generated_virtual: None,
        nullable: false,
    });

    // 3. Add a default to an existing command parameter (same arg types; rollback must DROP+recreate)
    let cmd_name = to
        .commands
        .iter()
        .find(|(_, c)| !c.params.is_empty())
        .map(|(k, _)| k.clone())
        .expect("atelier command with params");
    to.commands.get_mut(&cmd_name).unwrap().params[0].default = Some("'default'".to_string());

    let plan = plan_upgrade(&from, &to).expect("plan combined edge cases");

    // ON UPDATE RESTRICT preserved on incoming FK rebind after ShadowSwap
    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(
        cutover.contains("ON UPDATE RESTRICT"),
        "ShadowSwap FK rebind must preserve ON UPDATE action:\n{cutover}"
    );

    // Summary-only view change does NOT drop view; command default removal DOES drop command in Unit 01
    let rb_routines = &plan.tx2_rollback_units[0].sql;
    assert!(
        !rb_routines.contains("DROP VIEW IF EXISTS atelier.v_project_ast_entities;"),
        "summary-only view edit must not drop view:\n{rb_routines}"
    );
    assert!(
        rb_routines.contains(&format!("DROP FUNCTION IF EXISTS atelier.{cmd_name}(")),
        "rollback must drop command whose parameter default was added:\n{rb_routines}"
    );

    // Expanded v2-only column dropped even on ShadowSwapped entity during rollback
    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert!(
        rb_tables.contains("ALTER TABLE atelier.model_project DROP COLUMN IF EXISTS display_rank;"),
        "rollback must drop expanded v2 column from restored __prev shadow table:\n{rb_tables}"
    );
}

#[test]
fn vertical_extension_rebinds_after_shadow_swap_and_contraction_added_sidecars_and_virtual_checks_hold() {
    // 1. Pre-existing + new VerticalExtension views must bind AFTER ShadowSwap cutover in forward Unit 03
    //    and rebind BEFORE dropping __rb in Rollback Unit 03.
    let mut from = load_atelier_ir();
    from.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "legacy_tag".to_string(),
            pg_type: "text".to_string(),
            default: "'v1'".to_string(),
            check: None,
            convergence: SidecarConvergence::VerticalExtension,
            live_in_base: false,
        });
    from.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "title_len".to_string(),
            pg_type: Some("integer".to_string()),
            domain: None,
            enum_ref: None,
            default: None,
            check: Some("title_len <= 200".to_string()),
            generated_virtual: Some("pg_catalog.char_length(title)".to_string()),
            nullable: false,
        });

    let mut to = from.clone();
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "billing_tag".to_string(),
            pg_type: "text".to_string(),
            default: "'std'".to_string(),
            check: None,
            convergence: SidecarConvergence::VerticalExtension,
            live_in_base: false,
        });
    to.entities
        .get_mut("model_revision")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "sha_len".to_string(),
            pg_type: Some("integer".to_string()),
            domain: None,
            enum_ref: None,
            default: None,
            check: Some("sha_len > 0".to_string()),
            generated_virtual: Some("pg_catalog.octet_length(ir_sha256)".to_string()),
            nullable: false,
        });
    to.entities.insert(
        "release_audit".to_string(),
        EntityDef {
            aggregate_head: false,
            read_only_projection: false,
            temporal_key: None,
            temporal_foreign_keys: vec![],
            foreign_keys: vec![],
            unique_constraints: vec![],
            check_constraints: vec![],
            indexes: vec![],
            ledger: None,
            columns: vec![ColumnDef {
                name: "note".to_string(),
                pg_type: Some("text".to_string()),
                domain: None,
                enum_ref: None,
                default: Some("''".to_string()),
                check: None,
                generated_virtual: None,
                nullable: false,
            }],
            sidecars: vec![
                SidecarDef {
                    attribute: "actor_team".to_string(),
                    pg_type: "text".to_string(),
                    default: "'ops'".to_string(),
                    check: None,
                    convergence: SidecarConvergence::ShadowSwap,
                    live_in_base: false,
                },
                SidecarDef {
                    attribute: "severity_tag".to_string(),
                    pg_type: "text".to_string(),
                    default: "'info'".to_string(),
                    check: None,
                    convergence: SidecarConvergence::VerticalExtension,
                    live_in_base: false,
                },
            ],
            extensions: vec![],
        },
    );

    let plan = plan_upgrade(&from, &to).expect("plan combined P1/P2 fixes");

    // Unit 01: virtual generated column CHECK deferred after column add + added entity sidecars materialized
    let expand = &plan.tx2_forward_units[0].sql;
    assert!(expand.contains("GENERATED ALWAYS AS (pg_catalog.octet_length(ir_sha256)) VIRTUAL NOT NULL;"));
    assert!(expand.contains("ALTER TABLE atelier.model_revision ADD CHECK (sha_len > 0);"));
    assert!(expand.contains("ALTER TABLE atelier.release_audit ADD COLUMN IF NOT EXISTS actor_team text NOT NULL DEFAULT 'ops';"));
    assert!(expand.contains("CREATE TABLE migration_staging.release_audit__severity_tag"));
    assert!(expand.contains("CREATE OR REPLACE VIEW atelier.v_release_audit_severity_tag"));

    // Unit 03: ShadowSwap preserves virtual generated CHECK, and VerticalExtension views run AFTER rename
    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(cutover.contains("GENERATED ALWAYS AS (pg_catalog.char_length(title)) VIRTUAL NOT NULL CHECK (title_len <= 200)"));
    let rename_pos = cutover
        .find("RENAME TO model_project;")
        .expect("shadow swap rename");
    let new_ve_pos = cutover
        .find("CREATE OR REPLACE VIEW atelier.v_model_project_billing_tag")
        .expect("new vertical extension view");
    let rebind_ve_pos = cutover
        .find("DROP VIEW IF EXISTS atelier.v_model_project_legacy_tag;")
        .expect("rebind pre-existing vertical extension view");
    assert!(rename_pos < new_ve_pos && rename_pos < rebind_ve_pos);

    // Rollback Unit 02: added entity's VerticalExtension view + staging table dropped before entity
    let rb_tables = &plan.tx2_rollback_units[1].sql;
    let drop_ve_view = rb_tables
        .find("DROP VIEW IF EXISTS atelier.v_release_audit_severity_tag;")
        .expect("drop added entity VE view");
    let drop_added = rb_tables
        .find("DROP TABLE IF EXISTS atelier.release_audit;")
        .expect("drop added entity");
    assert!(drop_ve_view < drop_added);

    // Rollback Unit 03: pre-existing VerticalExtension view rebound BEFORE dropping __rb table
    let rb_restore = &plan.tx2_rollback_units[2].sql;
    let rb_rebind = rb_restore
        .find("DROP VIEW IF EXISTS atelier.v_model_project_legacy_tag;")
        .expect("rollback rebind pre-existing VE view");
    let rb_drop_tbl = rb_restore
        .find("DROP TABLE IF EXISTS atelier.model_project__rb_")
        .expect("drop __rb table");
    assert!(rb_rebind < rb_drop_tbl);

    // Task binding OID transition: old binding must be deleted BEFORE updating contract_metadata.proc_oid
    let routines = &plan.tx2_forward_units[3].sql;
    let del_pos = routines
        .find("DELETE FROM runtime.contract_task_bindings\nWHERE command_proc_oid = (SELECT proc_oid FROM runtime.contract_metadata WHERE contract_id = 'atelier.create_project')\n  AND command_proc_oid <> 'atelier.create_project(")
        .expect("stale task binding DELETE for create_project");
    let ins_pos = routines
        .find(") VALUES (\n    'atelier.create_project', 'atelier.create_project(")
        .expect("contract_metadata upsert for create_project");
    assert!(
        del_pos < ins_pos,
        "stale task binding DELETE must precede contract_metadata proc_oid upsert"
    );

    // 2. Contraction rollback must NOT drop a previously converged ShadowSwap sidecar column
    let mut from_c = load_atelier_ir();
    from_c
        .entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    let mut to_c = load_atelier_ir();
    to_c.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "owner_team".to_string(),
            pg_type: Some("text".to_string()),
            domain: None,
            enum_ref: None,
            default: Some("'platform'".to_string()),
            check: None,
            generated_virtual: None,
            nullable: false,
        });
    let plan_c = plan_upgrade(&from_c, &to_c).expect("plan sidecar contraction");
    let rb_c = &plan_c.tx2_rollback_units[1].sql;
    assert!(
        !rb_c.contains("DROP COLUMN IF EXISTS owner_team;"),
        "contraction rollback must preserve pre-existing converged sidecar column:\n{rb_c}"
    );
}

#[test]
fn catalog_fk_rebind_retained_partition_bounds_and_ident_boundary_view_matching() {
    use pgaaf_forma::ir::{FormaTypeRef, OptionalExtensionDef, ViewDef};

    let mut from = load_atelier_ir();
    // Long optional extension table name (>40 chars, would exceed PG 63-byte auto-FK limit)
    from.entities
        .get_mut("model_project")
        .unwrap()
        .extensions
        .push(OptionalExtensionDef {
            table_name: "model_project_latest_revision_history_audit".to_string(),
            column_name: "note".to_string(),
            type_ref: FormaTypeRef::Builtin("text".to_string()),
        });
    // Pre-existing VerticalExtension sidecar `x` + unrelated view referencing `v_model_project_xy`
    from.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "x".to_string(),
            pg_type: "text".to_string(),
            default: "'a'".to_string(),
            check: None,
            convergence: SidecarConvergence::VerticalExtension,
            live_in_base: false,
        });
    from.views.insert(
        "v_unrelated_xy".to_string(),
        ViewDef {
            summary: "Unrelated view referencing v_model_project_xy".to_string(),
            sql_body: "SELECT id FROM atelier.v_model_project_xy".to_string(),
        },
    );

    let mut to = from.clone();
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    to.entities
        .get_mut("model_project")
        .unwrap()
        .ledger
        .as_mut()
        .unwrap()
        .partitions
        .push(PartitionWindowDef {
            suffix: "2028".to_string(),
            from: "2028-01-01 00:00:00+00".to_string(),
            to: "2029-01-01 00:00:00+00".to_string(),
        });

    let plan = plan_upgrade(&from, &to).expect("plan catalog fk + partition + ident boundary");

    // Retained partition parent & bounds check before ensure_ledger_partition
    let expand = &plan.tx2_forward_units[0].sql;
    let check_pos = expand
        .find("Conflicting retained ledger partition atelier.model_project_fact_2028")
        .expect("retained partition bounds check");
    let ensure_pos = expand
        .find("'model_project_fact_2028'")
        .expect("ensure_ledger_partition for 2028");
    assert!(check_pos < ensure_pos);

    // Long optional extension FK dropped via pg_constraint catalog lookup (not guessed name)
    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(cutover.contains("WHERE conrelid = 'atelier.model_project_latest_revision_history_audit'::regclass AND contype = 'f'"));
    // Unrelated view referencing `v_model_project_xy` must NOT be dropped for `v_model_project_x`
    assert!(!cutover.contains("DROP VIEW IF EXISTS atelier.v_unrelated_xy;"));
    let rb_routines = &plan.tx2_rollback_units[0].sql;
    assert!(!rb_routines.contains("DROP VIEW IF EXISTS atelier.v_unrelated_xy;"));
}

#[test]
fn deferred_domain_drop_transitive_views_and_catalog_fk_removal() {
    use pgaaf_forma::ir::{DomainDef, ViewDef};

    let mut from = load_atelier_ir();
    // Add an existing FK on model_revision -> model_project so we can remove it and check catalog matching
    from.entities
        .get_mut("model_revision")
        .unwrap()
        .foreign_keys
        .push(ForeignKeyDef {
            columns: vec!["project_id".to_string()],
            references_entity: "model_project".to_string(),
            references_columns: vec!["id".to_string()],
            on_delete: Some("RESTRICT".to_string()),
            on_update: None,
        });
    // Add v_inner and unchanged dependent v_outer
    from.views.insert(
        "v_inner".to_string(),
        ViewDef {
            summary: "Inner view".to_string(),
            sql_body: "SELECT id FROM atelier.model_project".to_string(),
        },
    );
    from.views.insert(
        "v_outer".to_string(),
        ViewDef {
            summary: "Outer view depending on v_inner".to_string(),
            sql_body: "SELECT id FROM atelier.v_inner".to_string(),
        },
    );

    let mut to = from.clone();
    // 1. New domain used by a ShadowSwap sidecar on model_project
    to.domains.insert(
        "team_tag".to_string(),
        DomainDef {
            base: Some("text".to_string()),
            trim: true,
            min_len: Some(1),
            max_len: Some(32),
            ascii_pattern: None,
            int_range: None,
        },
    );
    to.entities
        .get_mut("model_project")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "team_label".to_string(),
            pg_type: None,
            domain: Some("atelier.team_tag".to_string()),
            enum_ref: None,
            default: Some("'core'".to_string()),
            check: None,
            generated_virtual: None,
            nullable: false,
        });
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    // 2. Remove the FK from model_revision
    to.entities
        .get_mut("model_revision")
        .unwrap()
        .foreign_keys
        .clear();
    // 3. Modify v_inner predicate while keeping v_outer unchanged
    to.views.get_mut("v_inner").unwrap().sql_body =
        "SELECT id FROM atelier.model_project WHERE id > 0".to_string();

    let plan = plan_upgrade(&from, &to).expect("plan domain + transitive views + catalog fk");

    // Catalog-based FK drop (no ordinal-dependent constraint name guess)
    let expand = &plan.tx2_forward_units[0].sql;
    assert!(expand.contains("AND c.confrelid = 'atelier.model_project'::regclass"));
    assert!(expand.contains("ARRAY['tenant_id', 'app_instance_id', 'project_id']::text[]"));

    // Transitive dependent v_outer dropped together with v_inner in Rollback Unit 01
    let rb_routines = &plan.tx2_rollback_units[0].sql;
    assert!(
        rb_routines.contains("DROP VIEW IF EXISTS ")
            && rb_routines.contains("atelier.v_inner")
            && rb_routines.contains("atelier.v_outer"),
        "Rollback Unit 01 must drop both modified v_inner and transitive dependent v_outer:\n{rb_routines}"
    );

    // New domain drop deferred to Rollback Unit 03 AFTER __rb table drop (not in Unit 02)
    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert!(
        !rb_tables.contains("DROP DOMAIN IF EXISTS atelier.team_tag;"),
        "Unit 02 must not drop v2 domain while __rb table still exists:\n{rb_tables}"
    );
    let rb_restore = &plan.tx2_rollback_units[2].sql;
    let drop_rb_pos = rb_restore
        .find("DROP TABLE IF EXISTS atelier.model_project__rb_")
        .expect("drop __rb table in Unit 03");
    let drop_dom_pos = rb_restore
        .find("DROP DOMAIN IF EXISTS atelier.team_tag;")
        .expect("drop v2 domain in Unit 03");
    assert!(drop_rb_pos < drop_dom_pos);
}

#[test]
fn sibling_fk_catalog_rebind_transitive_forward_ve_dependents_and_deferred_column_checks() {
    use pgaaf_forma::ir::{QueryDef, ViewDef};

    let mut from = load_atelier_ir();
    // Sibling FK on model_revision -> model_project
    from.entities
        .get_mut("model_revision")
        .unwrap()
        .foreign_keys
        .push(ForeignKeyDef {
            columns: vec!["project_id".to_string()],
            references_entity: "model_project".to_string(),
            references_columns: vec!["id".to_string()],
            on_delete: Some("RESTRICT".to_string()),
            on_update: None,
        });
    // Pre-existing VE sidecar `x` -> v_inner -> v_outer -> q_reads_outer
    from.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "x".to_string(),
            pg_type: "text".to_string(),
            default: "'a'".to_string(),
            check: None,
            convergence: SidecarConvergence::VerticalExtension,
            live_in_base: false,
        });
    from.views.insert(
        "v_inner_x".to_string(),
        ViewDef {
            summary: "Inner view over VE".to_string(),
            sql_body: "SELECT id FROM atelier.v_model_project_x".to_string(),
        },
    );
    from.views.insert(
        "v_outer_x".to_string(),
        ViewDef {
            summary: "Outer view over v_inner_x".to_string(),
            sql_body: "SELECT id FROM atelier.v_inner_x".to_string(),
        },
    );
    from.queries.insert(
        "q_reads_outer_x".to_string(),
        QueryDef {
            summary: "Query reading v_outer_x".to_string(),
            required_roles: vec!["atelier_viewer".to_string()],
            surface_visibility: vec!["mcp".to_string()],
            mcp_tier: "extended".to_string(),
            resource_key_columns: vec![],
            params: vec![],
            returns: vec![ParamDef {
                name: "id".to_string(),
                pg_type: "bigint".to_string(),
                domain: None,
                enum_ref: None,
                default: None,
                nullable: false,
            }],
            sql_body: "SELECT id FROM atelier.v_outer_x".to_string(),
            trgm_threshold_param: None,
        },
    );

    let mut to = from.clone();
    // ShadowSwap model_project (triggers sibling FK rebind + transitive VE view rebind)
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    // Add two defaulted columns where the first column's CHECK references the second column
    let rev = to.entities.get_mut("model_revision").unwrap();
    rev.columns.push(ColumnDef {
        name: "minimum".to_string(),
        pg_type: Some("bigint".to_string()),
        domain: None,
        enum_ref: None,
        default: Some("0".to_string()),
        check: Some("minimum <= maximum".to_string()),
        generated_virtual: None,
        nullable: false,
    });
    rev.columns.push(ColumnDef {
        name: "maximum".to_string(),
        pg_type: Some("bigint".to_string()),
        domain: None,
        enum_ref: None,
        default: Some("100".to_string()),
        check: None,
        generated_virtual: None,
        nullable: false,
    });

    let plan = plan_upgrade(&from, &to).expect("plan sibling FK + transitive VE + deferred checks");

    // 1. Both ADD COLUMN statements precede deferred ADD CHECK (minimum <= maximum)
    let expand = &plan.tx2_forward_units[0].sql;
    let add_min = expand
        .find("ALTER TABLE atelier.model_revision ADD COLUMN IF NOT EXISTS minimum bigint NOT NULL DEFAULT 0;")
        .expect("ADD COLUMN minimum");
    let add_max = expand
        .find("ALTER TABLE atelier.model_revision ADD COLUMN IF NOT EXISTS maximum bigint NOT NULL DEFAULT 100;")
        .expect("ADD COLUMN maximum");
    let add_chk = expand
        .find("ALTER TABLE atelier.model_revision ADD CHECK (minimum <= maximum);")
        .expect("deferred ADD CHECK");
    assert!(add_min < add_chk && add_max < add_chk);

    // 2. Sibling FK rebind uses catalog-definition lookup (allowing __prev_ / __rb_ aliases)
    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(cutover.contains("cr.relname LIKE 'model_project__prev_%'"));
    assert!(cutover.contains("ARRAY['tenant_id', 'app_instance_id', 'project_id']::text[]"));

    // 3. Forward VE rebind drops query referencing v_outer_x and drops both v_inner_x + v_outer_x before rebind
    let drop_q = cutover
        .find("DROP FUNCTION IF EXISTS atelier.q_reads_outer_x();")
        .expect("drop transitive query dependent");
    let drop_v = cutover
        .find("DROP VIEW IF EXISTS ")
        .expect("drop transitive views");
    let rebind_ve = cutover
        .find("DROP VIEW IF EXISTS atelier.v_model_project_x;")
        .expect("rebind VE view");
    assert!(drop_q < drop_v && drop_v < rebind_ve);
    assert!(cutover.contains("atelier.v_inner_x") && cutover.contains("atelier.v_outer_x"));

    // 4. Unit 04 recreates v_inner_x before v_outer_x (topological order)
    let routines = &plan.tx2_forward_units[3].sql;
    let create_inner = routines
        .find("CREATE OR REPLACE VIEW atelier.v_inner_x")
        .expect("create v_inner_x");
    let create_outer = routines
        .find("CREATE OR REPLACE VIEW atelier.v_outer_x")
        .expect("create v_outer_x");
    assert!(create_inner < create_outer);
}

#[test]
fn multi_column_inline_check_removal_and_generated_column_ordering() {
    let mut from = load_atelier_ir();
    let rev_from = from.entities.get_mut("model_revision").unwrap();
    rev_from.columns.push(ColumnDef {
        name: "minimum".to_string(),
        pg_type: Some("integer".to_string()),
        domain: None,
        enum_ref: None,
        default: Some("0".to_string()),
        check: Some("minimum <= maximum".to_string()),
        generated_virtual: None,
        nullable: false,
    });
    rev_from.columns.push(ColumnDef {
        name: "maximum".to_string(),
        pg_type: Some("integer".to_string()),
        domain: None,
        enum_ref: None,
        default: Some("10".to_string()),
        check: Some("maximum >= 0".to_string()),
        generated_virtual: None,
        nullable: false,
    });
    rev_from.check_constraints.push(CheckConstraintDef {
        name: "bounds_positive".to_string(),
        expr: "maximum >= 0".to_string(),
    });

    let mut to = from.clone();
    let rev_to = to.entities.get_mut("model_revision").unwrap();
    rev_to
        .columns
        .iter_mut()
        .find(|c| c.name == "minimum")
        .unwrap()
        .check = None;
    // Declare generated virtual column BEFORE its newly added source column.
    rev_to.columns.push(ColumnDef {
        name: "double_score".to_string(),
        pg_type: Some("bigint".to_string()),
        domain: None,
        enum_ref: None,
        default: None,
        check: Some("double_score >= 0".to_string()),
        generated_virtual: Some("score * 2".to_string()),
        nullable: false,
    });
    rev_to.columns.push(ColumnDef {
        name: "score".to_string(),
        pg_type: Some("bigint".to_string()),
        domain: None,
        enum_ref: None,
        default: Some("0".to_string()),
        check: Some("score >= 0".to_string()),
        generated_virtual: None,
        nullable: false,
    });

    let plan = plan_upgrade(&from, &to)
        .expect("plan multi-column inline CHECK removal and generated-before-source column");

    let expand = &plan.tx2_forward_units[0].sql;
    assert!(
        !expand.contains("c.conkey = ARRAY[a.attnum]"),
        "must not assume single-column conkey when removing inline CHECKs:\n{expand}"
    );
    assert!(
        expand.contains("AND c.conname NOT IN ('model_revision_bounds_positive')"),
        "must preserve retained named table-level CHECK constraints:\n{expand}"
    );
    assert!(
        expand.contains("ALTER TABLE atelier.model_revision ADD CHECK (maximum >= 0);"),
        "must re-add retained inline CHECK after reconciling non-table-level CHECKs:\n{expand}"
    );
    assert!(
        !expand.contains("ADD CHECK (minimum <= maximum);"),
        "must not re-add removed multi-column inline CHECK:\n{expand}"
    );

    let add_score = expand
        .find("ALTER TABLE atelier.model_revision ADD COLUMN IF NOT EXISTS score bigint NOT NULL DEFAULT 0;")
        .expect("ADD COLUMN score");
    let add_double = expand
        .find("ALTER TABLE atelier.model_revision ADD COLUMN IF NOT EXISTS double_score bigint GENERATED ALWAYS AS (score * 2) VIRTUAL NOT NULL;")
        .expect("ADD COLUMN double_score");
    let chk_score = expand
        .find("ALTER TABLE atelier.model_revision ADD CHECK (score >= 0);")
        .expect("ADD CHECK score");
    let chk_double = expand
        .find("ALTER TABLE atelier.model_revision ADD CHECK (double_score >= 0);")
        .expect("ADD CHECK double_score");
    assert!(
        add_score < add_double && add_double < chk_score && add_double < chk_double,
        "ordinary columns must precede generated virtual columns, which must precede deferred checks:\n{expand}"
    );

    let rb_tables = &plan.tx2_rollback_units[1].sql;
    assert!(
        rb_tables.contains("ALTER TABLE atelier.model_revision ADD CHECK (minimum <= maximum);"),
        "rollback must restore removed multi-column inline CHECK:\n{rb_tables}"
    );
    let drop_double = rb_tables
        .find("ALTER TABLE atelier.model_revision DROP COLUMN IF EXISTS double_score;")
        .expect("rollback DROP COLUMN double_score");
    let drop_score = rb_tables
        .find("ALTER TABLE atelier.model_revision DROP COLUMN IF EXISTS score;")
        .expect("rollback DROP COLUMN score");
    assert!(
        drop_double < drop_score,
        "rollback must drop generated virtual columns before ordinary source columns:\n{rb_tables}"
    );
}

#[test]
fn rollback_fk_dedup_pg_ident_case_and_retained_new_enum_labels() {
    use pgaaf_forma::ir::{EnumDef, ViewDef};

    let mut from = load_atelier_ir();
    from.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "x".to_string(),
            pg_type: "text".to_string(),
            default: "'a'".to_string(),
            check: None,
            convergence: SidecarConvergence::VerticalExtension,
            live_in_base: false,
        });
    from.entities
        .get_mut("model_revision")
        .unwrap()
        .foreign_keys
        .push(ForeignKeyDef {
            columns: vec!["project_id".to_string()],
            references_entity: "model_project".to_string(),
            references_columns: vec!["id".to_string()],
            on_delete: Some("RESTRICT".to_string()),
            on_update: None,
        });
    from.views.insert(
        "v_upper_ve".to_string(),
        ViewDef {
            summary: "View referencing uppercase unquoted VE view".to_string(),
            sql_body: "SELECT id FROM atelier.V_MODEL_PROJECT_X".to_string(),
        },
    );

    let mut to = from.clone();
    // 1. ShadowSwap model_project while removing model_revision's FK to model_project
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    to.entities
        .get_mut("model_revision")
        .unwrap()
        .foreign_keys
        .retain(|fk| fk.references_entity != "model_project");

    // 2. Add a brand-new enum (must reconcile all labels via ADD VALUE IF NOT EXISTS in Tx 1)
    to.enums.insert(
        "status_v2".to_string(),
        EnumDef {
            labels: vec!["draft".to_string(), "published".to_string()],
        },
    );

    // 3. Add views using uppercase unquoted PostgreSQL relation identifiers
    to.views.insert(
        "z_source".to_string(),
        ViewDef {
            summary: "Source view".to_string(),
            sql_body: "SELECT id FROM atelier.model_project".to_string(),
        },
    );
    to.views.insert(
        "a_summary".to_string(),
        ViewDef {
            summary: "Summary view referencing uppercase unquoted Z_SOURCE".to_string(),
            sql_body: "SELECT id FROM atelier.Z_SOURCE".to_string(),
        },
    );

    let plan = plan_upgrade(&from, &to)
        .expect("plan rollback FK dedup, PG ident case folding, and retained new enum labels");

    // 1. Tx 1 reconciles labels even when a new enum type was retained from a prior rollback
    let tx1 = plan.tx1_enum_sql.as_deref().expect("tx1 enum SQL");
    assert!(tx1.contains("CREATE TYPE atelier.status_v2 AS ENUM ('draft', 'published');"));
    assert!(tx1.contains("ALTER TYPE atelier.status_v2 ADD VALUE IF NOT EXISTS 'draft';"));
    assert!(tx1.contains("ALTER TYPE atelier.status_v2 ADD VALUE IF NOT EXISTS 'published';"));

    // 2. Unit 03 drops v_upper_ve before rebinding v_model_project_x
    let cutover = &plan.tx2_forward_units[2].sql;
    let drop_upper_ve = cutover
        .find("DROP VIEW IF EXISTS atelier.v_upper_ve;")
        .expect("drop uppercase-referencing dependent view");
    let rebind_ve = cutover
        .find("DROP VIEW IF EXISTS atelier.v_model_project_x;")
        .expect("rebind VE view");
    assert!(
        drop_upper_ve < rebind_ve,
        "v_upper_ve must be dropped before rebinding v_model_project_x:\n{cutover}"
    );

    // 3. Unit 04 creates z_source before a_summary despite uppercase unquoted atelier.Z_SOURCE
    let routines = &plan.tx2_forward_units[3].sql;
    let create_z = routines
        .find("CREATE OR REPLACE VIEW atelier.z_source")
        .expect("create z_source");
    let create_a = routines
        .find("CREATE OR REPLACE VIEW atelier.a_summary")
        .expect("create a_summary");
    assert!(
        create_z < create_a,
        "z_source must be created before a_summary:\n{routines}"
    );

    // 4. Rollback Unit 02 restores model_revision -> model_project FK exactly once (no duplicate)
    let rb_tables = &plan.tx2_rollback_units[1].sql;
    let fk_restore_count = rb_tables
        .matches("ALTER TABLE atelier.model_revision ADD CONSTRAINT ")
        .count();
    assert_eq!(
        fk_restore_count, 1,
        "removed incoming FK targeting shadow-swapped entity must be restored exactly once:\n{rb_tables}"
    );
}

#[test]
fn ve_refresh_on_base_col_add_prev_fk_drop_query_deps_and_wildcard_view_rollback() {
    use pgaaf_forma::ir::{QueryDef, ViewDef};

    let mut from = load_atelier_ir();
    from.entities
        .get_mut("model_revision")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "x".to_string(),
            pg_type: "text".to_string(),
            default: "'a'".to_string(),
            check: None,
            convergence: SidecarConvergence::VerticalExtension,
            live_in_base: false,
        });
    from.views.insert(
        "v_rev_star".to_string(),
        ViewDef {
            summary: "Wildcard view over model_revision".to_string(),
            sql_body: "SELECT * FROM atelier.model_revision".to_string(),
        },
    );
    from.queries.insert(
        "a_source".to_string(),
        QueryDef {
            summary: "Source query".to_string(),
            required_roles: vec!["atelier_viewer".to_string()],
            surface_visibility: vec!["mcp".to_string()],
            mcp_tier: "extended".to_string(),
            resource_key_columns: vec![],
            params: vec![],
            returns: vec![ParamDef {
                name: "id".to_string(),
                pg_type: "bigint".to_string(),
                domain: None,
                enum_ref: None,
                default: None,
                nullable: false,
            }],
            sql_body: "SELECT id FROM atelier.model_project".to_string(),
            trgm_threshold_param: None,
        },
    );
    from.queries.insert(
        "z_consumer".to_string(),
        QueryDef {
            summary: "Consumer query calling a_source".to_string(),
            required_roles: vec!["atelier_viewer".to_string()],
            surface_visibility: vec!["mcp".to_string()],
            mcp_tier: "extended".to_string(),
            resource_key_columns: vec![],
            params: vec![],
            returns: vec![ParamDef {
                name: "id".to_string(),
                pg_type: "bigint".to_string(),
                domain: None,
                enum_ref: None,
                default: None,
                nullable: false,
            }],
            sql_body: "SELECT id FROM atelier.a_source()".to_string(),
            trgm_threshold_param: None,
        },
    );

    let mut to = from.clone();
    // 1. ShadowSwap model_project (verify __prev outgoing FKs dropped during forward cutover)
    to.entities
        .get_mut("model_project")
        .unwrap()
        .sidecars
        .push(SidecarDef {
            attribute: "owner_team".to_string(),
            pg_type: "text".to_string(),
            default: "'platform'".to_string(),
            check: None,
            convergence: SidecarConvergence::ShadowSwap,
            live_in_base: false,
        });
    // 2. Add defaulted base column to non-swapped model_revision (expands v_model_revision_x and v_rev_star)
    to.entities
        .get_mut("model_revision")
        .unwrap()
        .columns
        .push(ColumnDef {
            name: "revision_note".to_string(),
            pg_type: Some("text".to_string()),
            domain: None,
            enum_ref: None,
            default: Some("''".to_string()),
            check: None,
            generated_virtual: None,
            nullable: false,
        });
    // 3. Summary-only edit on a_source (must NOT drop a_source in Rollback Unit 01)
    to.queries.get_mut("a_source").unwrap().summary = "Updated summary".to_string();

    let plan = plan_upgrade(&from, &to)
        .expect("plan VE refresh on col add, __prev FK drop, query deps, and wildcard view rollback");

    let cutover = &plan.tx2_forward_units[2].sql;
    assert!(
        cutover.contains("WHERE conrelid = 'atelier.model_project__prev_"),
        "forward cutover must drop outgoing FKs from retained __prev table:\n{cutover}"
    );
    assert!(
        cutover.contains("DROP VIEW IF EXISTS atelier.v_model_revision_x;"),
        "forward cutover must refresh VE view on non-swapped entity when base column is added:\n{cutover}"
    );

    let rb_routines = &plan.tx2_rollback_units[0].sql;
    assert!(
        !rb_routines.contains("DROP FUNCTION IF EXISTS atelier.a_source();"),
        "rollback must preserve same-signature query with summary-only edit in place:\n{rb_routines}"
    );
    assert!(
        rb_routines.contains("atelier.v_rev_star"),
        "rollback must drop unchanged wildcard view over column-expanded table:\n{rb_routines}"
    );
    assert!(
        rb_routines.contains("DROP VIEW IF EXISTS atelier.v_model_revision_x;"),
        "rollback must drop expanded VE view before Unit 02 drops v2 column:\n{rb_routines}"
    );

    let rb_restore = &plan.tx2_rollback_units[2].sql;
    assert!(
        rb_restore.contains("CREATE VIEW atelier.v_model_revision_x"),
        "rollback Unit 03 must rebind expanded VE view back to v1 columns:\n{rb_restore}"
    );

    // 4. When a_source adds a defaulted parameter (signature change), rollback must drop caller z_consumer before callee a_source
    let mut to_sig = from.clone();
    to_sig.queries.get_mut("a_source").unwrap().params.push(ParamDef {
        name: "lim".to_string(),
        pg_type: "integer".to_string(),
        domain: None,
        enum_ref: None,
        default: Some("10".to_string()),
        nullable: false,
    });
    let plan_sig = plan_upgrade(&from, &to_sig).expect("plan query param default addition");
    let rb_sig = &plan_sig.tx2_rollback_units[0].sql;
    let drop_consumer = rb_sig
        .find("DROP FUNCTION IF EXISTS atelier.z_consumer();")
        .expect("rollback drops caller z_consumer");
    let drop_source = rb_sig
        .find("DROP FUNCTION IF EXISTS atelier.a_source(integer);")
        .expect("rollback drops callee a_source");
    assert!(
        drop_consumer < drop_source,
        "rollback must drop calling query z_consumer before called query a_source:\n{rb_sig}"
    );
}
