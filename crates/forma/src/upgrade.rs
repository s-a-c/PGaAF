use crate::codegen_sql::helpers::{
    bounded_pg_ident, escape_sql_literal, format_arg_types, format_pg_surface_kind_array,
    format_pg_text_array, temporal_fk_constraint_name,
};
use crate::codegen_sql::routines::{
    emit_command_function, emit_contract_type_facets_sql, emit_projection_writer_function,
    emit_query_function,
};
use crate::codegen_sql::tables::{
    emit_entity_table, emit_ledger_table, emit_live_sidecar_table, emit_optional_extension_table,
};
use crate::compat::{CompatibilityReport, diff_ir};
use crate::ir::{
    COMPILER_VERSION, EntityDef, ForeignKeyDef, FormaError, FormaIR, SidecarConvergence,
    SidecarDef,
};
use crate::package::lint_ir_sql;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeSqlUnit {
    pub order: usize,
    pub name: String,
    pub sql: String,
}

/// Deterministic expand/contract upgrade and paired rollback plan between two validated `FormaIR` snapshots (`ADR-022`, `ADR-033`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradePlan {
    pub schema: String,
    pub from_sha256: String,
    pub to_sha256: String,
    pub forma_ir_version: String,
    pub compatibility: CompatibilityReport,
    pub tx1_enum_sql: Option<String>,
    pub tx1_enum_additions: Vec<String>,
    pub tx2_forward_units: Vec<UpgradeSqlUnit>,
    pub tx2_contract_sql: Option<String>,
    pub tx2_rollback_units: Vec<UpgradeSqlUnit>,
    pub shadow_swapped_entities: Vec<String>,
}

/// Builds a deterministic expand/contract upgrade plan and paired rollback SQL from `from_ir` to `to_ir`.
pub fn plan_upgrade(from_ir: &FormaIR, to_ir: &FormaIR) -> Result<UpgradePlan, FormaError> {
    from_ir.validate()?;
    to_ir.validate()?;
    lint_ir_sql(from_ir)?;
    lint_ir_sql(to_ir)?;

    let compatibility = diff_ir(from_ir, to_ir)?;
    let from_sha256 = from_ir.ir_sha256(COMPILER_VERSION)?;
    let to_sha256 = to_ir.ir_sha256(COMPILER_VERSION)?;
    let short_sha = &to_sha256[..8];
    let schema = &to_ir.package.schema;

    let (tx1_enum_sql, tx1_enum_additions) = emit_tx1_enum_upgrade_sql(from_ir, to_ir);

    // Collect new sidecars per existing entity
    let mut new_sidecars: Vec<(&str, &EntityDef, &SidecarDef)> = Vec::new();
    let mut shadow_swapped_entities: Vec<String> = Vec::new();
    for (entity_name, to_e) in &to_ir.entities {
        if let Some(from_e) = from_ir.entities.get(entity_name) {
            let old_attrs: BTreeSet<&str> = from_e
                .sidecars
                .iter()
                .map(|s| s.attribute.as_str())
                .collect();
            for sc in &to_e.sidecars {
                if !old_attrs.contains(sc.attribute.as_str()) {
                    new_sidecars.push((entity_name.as_str(), to_e, sc));
                    if sc.convergence == SidecarConvergence::ShadowSwap
                        && !shadow_swapped_entities.iter().any(|e| e == entity_name)
                    {
                        shadow_swapped_entities.push(entity_name.clone());
                    }
                }
            }
        }
    }

    let unit1_expand = emit_expand_types_tables_sql(from_ir, to_ir, &new_sidecars, &to_sha256);
    let unit2_backfill = emit_backfill_sidecars_sql(schema, &new_sidecars);
    let unit3_cutover = emit_converge_cutover_sql(to_ir, &new_sidecars, short_sha);
    let unit4_routines = emit_upgrade_routines_views_metadata_sql(from_ir, to_ir, &to_sha256);

    let tx2_forward_units = vec![
        UpgradeSqlUnit {
            order: 1,
            name: "01_expand_types_tables.sql".to_string(),
            sql: unit1_expand,
        },
        UpgradeSqlUnit {
            order: 2,
            name: "02_backfill_sidecars.sql".to_string(),
            sql: unit2_backfill,
        },
        UpgradeSqlUnit {
            order: 3,
            name: "03_converge_cutover.sql".to_string(),
            sql: unit3_cutover,
        },
        UpgradeSqlUnit {
            order: 4,
            name: "04_routines_views_metadata.sql".to_string(),
            sql: unit4_routines,
        },
    ];

    let tx2_contract_sql = emit_contract_sql(schema, &new_sidecars, short_sha);

    let rb1_routines = emit_rollback_v2_routines_views_sql(from_ir, to_ir);
    let rb2_tables = emit_rollback_cutover_and_tables_sql(from_ir, to_ir, &new_sidecars, short_sha);
    let rb3_restore =
        emit_rollback_restore_from_contracts_sql(from_ir, to_ir, &shadow_swapped_entities, &from_sha256, short_sha);

    let tx2_rollback_units = vec![
        UpgradeSqlUnit {
            order: 1,
            name: "01_rollback_routines_views.sql".to_string(),
            sql: rb1_routines,
        },
        UpgradeSqlUnit {
            order: 2,
            name: "02_rollback_cutover_tables.sql".to_string(),
            sql: rb2_tables,
        },
        UpgradeSqlUnit {
            order: 3,
            name: "03_rollback_restore_from_contracts.sql".to_string(),
            sql: rb3_restore,
        },
    ];

    Ok(UpgradePlan {
        schema: schema.clone(),
        from_sha256,
        to_sha256,
        forma_ir_version: to_ir.package.forma_ir_version.clone(),
        compatibility,
        tx1_enum_sql,
        tx1_enum_additions,
        tx2_forward_units,
        tx2_contract_sql,
        tx2_rollback_units,
        shadow_swapped_entities,
    })
}

fn fk_constraint_name(entity_name: &str, fk: &ForeignKeyDef, idx: usize) -> String {
    let raw_name = if idx == 0 {
        format!("{entity_name}__{}_fk", fk.references_entity)
    } else {
        format!("{entity_name}__{}_fk_{idx}", fk.references_entity)
    };
    bounded_pg_ident(&raw_name, "fk")
}

fn uq_constraint_name(entity_name: &str, uq: &crate::ir::UniqueConstraintDef) -> String {
    let raw = uq
        .name
        .clone()
        .unwrap_or_else(|| format!("{entity_name}__{}_uq", uq.columns.join("_")));
    bounded_pg_ident(&raw, "uq")
}

fn emit_tx1_enum_upgrade_sql(from_ir: &FormaIR, to_ir: &FormaIR) -> (Option<String>, Vec<String>) {
    let schema = &to_ir.package.schema;
    let mut body = String::new();
    let mut additions = Vec::new();

    for (name, to_e) in &to_ir.enums {
        match from_ir.enums.get(name) {
            None => {
                let labels_sql = to_e
                    .labels
                    .iter()
                    .map(|l| format!("'{}'", escape_sql_literal(l)))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(
                    body,
                    "DO $$\nBEGIN\n    IF NOT EXISTS (\n        SELECT 1\n        FROM pg_catalog.pg_type t\n        JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace\n        WHERE n.nspname = '{schema}' AND t.typname = '{name}'\n    ) THEN\n        CREATE TYPE {schema}.{name} AS ENUM ({labels_sql});\n    END IF;\nEND;\n$$;\n"
                )
                .unwrap();
                for label in &to_e.labels {
                    additions.push(format!("{schema}.{name}:{label}"));
                }
            }
            Some(from_e) => {
                let old_set: BTreeSet<&str> = from_e.labels.iter().map(String::as_str).collect();
                for label in &to_e.labels {
                    if !old_set.contains(label.as_str()) {
                        let escaped = escape_sql_literal(label);
                        writeln!(
                            body,
                            "ALTER TYPE {schema}.{name} ADD VALUE IF NOT EXISTS '{escaped}';"
                        )
                        .unwrap();
                        additions.push(format!("{schema}.{name}:{label}"));
                    }
                }
            }
        }
    }

    if body.is_empty() {
        return (None, additions);
    }

    let mut sql = String::new();
    writeln!(
        sql,
        "-- @generated by crates/forma upgrade planner (Tx 1 enum-only 55P04 unit)\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();
    sql.push_str(&body);
    writeln!(sql, "\nRESET ROLE;").unwrap();
    (Some(sql), additions)
}

fn emit_expand_domains_sql(sql: &mut String, from_ir: &FormaIR, to_ir: &FormaIR, schema: &str) {
    for (name, to_d) in &to_ir.domains {
        match from_ir.domains.get(name) {
            None => {
                let base = to_d.resolved_base_type();
                let check = to_d.synthesized_check_sql();
                writeln!(
                    sql,
                    "DO $$\nBEGIN\n    IF NOT EXISTS (\n        SELECT 1 FROM pg_catalog.pg_type t\n        JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace\n        WHERE n.nspname = '{schema}' AND t.typname = '{name}'\n    ) THEN\n        CREATE DOMAIN {schema}.{name} AS {base} NOT NULL CHECK ({check});\n    END IF;\nEND;\n$$;\n"
                )
                .unwrap();
            }
            Some(from_d) if from_d != to_d => {
                let check = escape_sql_literal(&to_d.synthesized_check_sql());
                writeln!(
                    sql,
                    "DO $$\nDECLARE\n    v_con text;\nBEGIN\n    FOR v_con IN\n        SELECT c.conname FROM pg_catalog.pg_constraint c\n        JOIN pg_catalog.pg_type t ON t.oid = c.contypid\n        JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace\n        WHERE n.nspname = '{schema}' AND t.typname = '{name}' AND c.contype = 'c'\n    LOOP\n        EXECUTE pg_catalog.format('ALTER DOMAIN {schema}.{name} DROP CONSTRAINT %I', v_con);\n    END LOOP;\n    EXECUTE 'ALTER DOMAIN {schema}.{name} ADD CHECK ({check})';\nEND;\n$$;\n"
                )
                .unwrap();
            }
            _ => {}
        }
    }
}

fn emit_expand_existing_entity_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    from_e: &EntityDef,
    to_e: &EntityDef,
    new_sc_attrs: &BTreeSet<&str>,
) {
    let old_cols: BTreeSet<&str> = from_e.columns.iter().map(|c| c.name.as_str()).collect();
    for col in &to_e.columns {
        if old_cols.contains(col.name.as_str()) || new_sc_attrs.contains(col.name.as_str()) {
            continue;
        }
        let ty = col.resolved_pg_type().expect("validated column type");
        if let Some(expr) = &col.generated_virtual {
            writeln!(
                sql,
                "ALTER TABLE {schema}.{entity_name} ADD COLUMN IF NOT EXISTS {} {ty} GENERATED ALWAYS AS ({expr}) VIRTUAL NOT NULL;\n",
                col.name
            )
            .unwrap();
        } else if let Some(def) = &col.default {
            let chk = col
                .check
                .as_ref()
                .map(|c| format!(" CHECK ({c})"))
                .unwrap_or_default();
            writeln!(
                sql,
                "ALTER TABLE {schema}.{entity_name} ADD COLUMN IF NOT EXISTS {} {ty} NOT NULL DEFAULT {def}{chk};\n",
                col.name
            )
            .unwrap();
        }
    }

    let old_exts: BTreeSet<&str> = from_e
        .extensions
        .iter()
        .map(|e| e.table_name.as_str())
        .collect();
    for ext in &to_e.extensions {
        if !old_exts.contains(ext.table_name.as_str()) {
            emit_optional_extension_table(sql, schema, entity_name, ext);
        }
    }

    if let (Some(old_l), Some(new_l)) = (&from_e.ledger, &to_e.ledger) {
        let old_parts: BTreeSet<&str> = old_l
            .partitions
            .iter()
            .map(|p| p.suffix.as_str())
            .collect();
        for p in &new_l.partitions {
            if !old_parts.contains(p.suffix.as_str()) {
                writeln!(
                    sql,
                    "SELECT runtime.ensure_ledger_partition(\n    '{schema}.{}'::regclass,\n    '{schema}',\n    '{}_{}',\n    '{}'::timestamptz,\n    '{}'::timestamptz\n);\n",
                    new_l.table_name, new_l.table_name, p.suffix, p.from, p.to
                )
                .unwrap();
            }
        }
    }

    let old_idxs: BTreeMap<&str, _> = from_e
        .indexes
        .iter()
        .map(|i| (i.name.as_str(), i))
        .collect();
    for idx in &to_e.indexes {
        let idx_name = bounded_pg_ident(&idx.name, "idx");
        let method = idx.method.trim().to_ascii_lowercase();
        let exprs = idx.expressions.join(", ");
        match old_idxs.get(idx.name.as_str()) {
            None => writeln!(
                sql,
                "CREATE INDEX IF NOT EXISTS {idx_name} ON {schema}.{entity_name} USING {method} ({exprs});\n"
            )
            .unwrap(),
            Some(old_i) if *old_i != idx => writeln!(
                sql,
                "DROP INDEX IF EXISTS {schema}.{idx_name};\nCREATE INDEX {idx_name} ON {schema}.{entity_name} USING {method} ({exprs});\n"
            )
            .unwrap(),
            _ => {}
        }
    }
}

fn emit_expand_types_tables_sql(
    from_ir: &FormaIR,
    to_ir: &FormaIR,
    new_sidecars: &[(&str, &EntityDef, &SidecarDef)],
    to_sha: &str,
) -> String {
    let schema = &to_ir.package.schema;
    let mut sql = String::new();
    writeln!(
        sql,
        "-- @generated by crates/forma upgrade planner (FORMA_IR_SHA256={to_sha})\n-- Upgrade Unit 01: Expand Domains, Entities, Columns, Extensions, Indexes, and Sidecars\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();

    emit_expand_domains_sql(&mut sql, from_ir, to_ir, schema);

    let mut new_entities: Vec<(&str, &EntityDef)> = Vec::new();
    for (entity_name, to_e) in &to_ir.entities {
        if !from_ir.entities.contains_key(entity_name) {
            new_entities.push((entity_name.as_str(), to_e));
            emit_entity_table(&mut sql, schema, entity_name, to_e);
            for ext in &to_e.extensions {
                emit_optional_extension_table(&mut sql, schema, entity_name, ext);
            }
            for sc in to_e.sidecars.iter().filter(|s| s.live_in_base) {
                emit_live_sidecar_table(&mut sql, schema, entity_name, sc);
            }
            if let Some(ledger) = &to_e.ledger {
                emit_ledger_table(&mut sql, schema, entity_name, ledger);
            }
        }
    }
    for (entity_name, to_e) in &new_entities {
        emit_entity_fks_and_indexes(&mut sql, schema, entity_name, to_e);
    }

    for (entity_name, to_e) in &to_ir.entities {
        let Some(from_e) = from_ir.entities.get(entity_name) else {
            continue;
        };
        let new_sc_attrs: BTreeSet<&str> = new_sidecars
            .iter()
            .filter(|(e, _, _)| *e == entity_name.as_str())
            .map(|(_, _, sc)| sc.attribute.as_str())
            .collect();
        emit_expand_existing_entity_sql(&mut sql, schema, entity_name, from_e, to_e, &new_sc_attrs);
    }

    for (entity_name, _, sc) in new_sidecars {
        let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
        let check_clause = sc
            .check
            .as_ref()
            .map(|c| format!(" CHECK ({c})"))
            .unwrap_or_default();
        writeln!(
            sql,
            "CREATE TABLE IF NOT EXISTS {sidecar_tbl} (\n    tenant_id uuid NOT NULL,\n    app_instance_id uuid NOT NULL,\n    id bigint NOT NULL,\n    {} {} NOT NULL DEFAULT {}{check_clause},\n    PRIMARY KEY (tenant_id, app_instance_id, id),\n    FOREIGN KEY (tenant_id, app_instance_id, id)\n        REFERENCES {schema}.{entity_name} (tenant_id, app_instance_id, id)\n        ON DELETE RESTRICT\n);\n\nSELECT runtime.ensure_tenant_instance_rls('{sidecar_tbl}'::regclass, '{entity_name}_{}_tenant_instance_isolation');\n\nGRANT SELECT ON TABLE {sidecar_tbl} TO pgaaf_gateway_role, pgaaf_direct_operator;\nGRANT SELECT, INSERT, UPDATE ON TABLE {sidecar_tbl} TO pgaaf_kernel_exec;\n",
            sc.attribute, sc.pg_type, sc.default, sc.attribute
        )
        .unwrap();
    }

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

fn emit_entity_fks_and_indexes(sql: &mut String, schema: &str, entity_name: &str, entity: &EntityDef) {
    for (idx, fk) in entity.temporal_foreign_keys.iter().enumerate() {
        let cols = fk.columns.join(", ");
        let ref_cols = fk.references_columns.join(", ");
        let constraint = temporal_fk_constraint_name(entity_name, &fk.references_entity, idx);
        write!(
            sql,
            "ALTER TABLE {schema}.{entity_name}\n    ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols}, PERIOD {})\n    REFERENCES {schema}.{} (tenant_id, app_instance_id, {ref_cols}, PERIOD {})",
            fk.range_column, fk.references_entity, fk.references_range_column
        )
        .unwrap();
        if let Some(on_delete) = &fk.on_delete {
            write!(sql, "\n    ON DELETE {}", on_delete.trim().to_ascii_uppercase()).unwrap();
        }
        if let Some(on_update) = &fk.on_update {
            write!(sql, "\n    ON UPDATE {}", on_update.trim().to_ascii_uppercase()).unwrap();
        }
        writeln!(sql, ";\n").unwrap();
    }
    for (idx, fk) in entity.foreign_keys.iter().enumerate() {
        let cols = fk.columns.join(", ");
        let ref_cols = fk.references_columns.join(", ");
        let constraint = fk_constraint_name(entity_name, fk, idx);
        let on_delete = fk
            .on_delete
            .as_deref()
            .map(|a| a.trim().to_ascii_uppercase())
            .unwrap_or_else(|| "RESTRICT".to_string());
        write!(
            sql,
            "ALTER TABLE {schema}.{entity_name}\n    ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols})\n    REFERENCES {schema}.{} (tenant_id, app_instance_id, {ref_cols})\n    ON DELETE {on_delete}",
            fk.references_entity
        )
        .unwrap();
        if let Some(on_update) = &fk.on_update {
            write!(sql, "\n    ON UPDATE {}", on_update.trim().to_ascii_uppercase()).unwrap();
        }
        writeln!(sql, ";\n").unwrap();
    }
    for index in &entity.indexes {
        let idx_name = bounded_pg_ident(&index.name, "idx");
        let method = index.method.trim().to_ascii_lowercase();
        let exprs = index.expressions.join(", ");
        writeln!(
            sql,
            "CREATE INDEX {idx_name}\n    ON {schema}.{entity_name}\n    USING {method} ({exprs});\n"
        )
        .unwrap();
    }
}

fn emit_backfill_sidecars_sql(
    schema: &str,
    new_sidecars: &[(&str, &EntityDef, &SidecarDef)],
) -> String {
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Upgrade Unit 02: Idempotent Sidecar Backfill + Row Parity Verification\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();
    for (entity_name, _, sc) in new_sidecars {
        let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
        writeln!(
            sql,
            "INSERT INTO {sidecar_tbl} (tenant_id, app_instance_id, id, {attr})\nSELECT b.tenant_id, b.app_instance_id, b.id, {def}\nFROM {schema}.{entity_name} b\nWHERE NOT EXISTS (\n    SELECT 1 FROM {sidecar_tbl} s\n    WHERE s.tenant_id = b.tenant_id\n      AND s.app_instance_id = b.app_instance_id\n      AND s.id = b.id\n)\nON CONFLICT (tenant_id, app_instance_id, id) DO NOTHING;\n\nDO $$\nDECLARE\n    v_base_count bigint;\n    v_sidecar_count bigint;\nBEGIN\n    SELECT pg_catalog.count(*) INTO v_base_count FROM {schema}.{entity_name};\n    SELECT pg_catalog.count(*) INTO v_sidecar_count FROM {sidecar_tbl};\n    IF v_base_count <> v_sidecar_count THEN\n        RAISE EXCEPTION 'Sidecar parity mismatch before cutover on {schema}.{entity_name}: base=%, sidecar=%', v_base_count, v_sidecar_count;\n    END IF;\nEND;\n$$;\n",
            attr = sc.attribute,
            def = sc.default
        )
        .unwrap();
    }
    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

fn emit_converge_cutover_sql(
    to_ir: &FormaIR,
    new_sidecars: &[(&str, &EntityDef, &SidecarDef)],
    short_sha: &str,
) -> String {
    let schema = &to_ir.package.schema;
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Upgrade Unit 03: Atomic ShadowSwap Cutover & Full FK/Index/Constraint Rebind (lock_timeout = '2s')\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();

    for (entity_name, entity, sc) in new_sidecars {
        let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
        match sc.convergence {
            SidecarConvergence::VerticalExtension => {
                writeln!(
                    sql,
                    "CREATE OR REPLACE VIEW {schema}.v_{entity_name}_{attr}\nWITH (security_invoker = true) AS\nSELECT b.*, s.{attr}\nFROM {schema}.{entity_name} b\nINNER JOIN {sidecar_tbl} s\n    ON s.tenant_id = b.tenant_id\n   AND s.app_instance_id = b.app_instance_id\n   AND s.id = b.id;\n\nGRANT SELECT ON TABLE {schema}.v_{entity_name}_{attr} TO pgaaf_gateway_role, pgaaf_direct_operator;\n",
                    attr = sc.attribute
                )
                .unwrap();
            }
            SidecarConvergence::ShadowSwap => {
                let next_tbl = bounded_pg_ident(&format!("{entity_name}__next_{short_sha}"), "nxt");
                let prev_tbl = bounded_pg_ident(&format!("{entity_name}__prev_{short_sha}"), "prv");
                let attr = &sc.attribute;

                let mut base_cols = vec![
                    "id".to_string(),
                    "tenant_id".to_string(),
                    "app_instance_id".to_string(),
                    "public_id".to_string(),
                ];
                let mut col_defs = vec![
                    "    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL".to_string(),
                    "    tenant_id uuid NOT NULL".to_string(),
                    "    app_instance_id uuid NOT NULL".to_string(),
                    "    public_id uuid NOT NULL DEFAULT pg_catalog.uuidv7()".to_string(),
                ];

                let mut attr_in_columns = false;
                for c in &entity.columns {
                    if c.name == *attr {
                        attr_in_columns = true;
                        continue;
                    }
                    let ty = c.resolved_pg_type().expect("validated column type");
                    if let Some(expr) = &c.generated_virtual {
                        col_defs.push(format!(
                            "    {} {ty} GENERATED ALWAYS AS ({expr}) VIRTUAL NOT NULL",
                            c.name
                        ));
                    } else {
                        base_cols.push(c.name.clone());
                        let mut line = format!("    {} {ty} NOT NULL", c.name);
                        if let Some(d) = &c.default {
                            line.push_str(&format!(" DEFAULT {d}"));
                        }
                        if let Some(k) = &c.check {
                            line.push_str(&format!(" CHECK ({k})"));
                        }
                        col_defs.push(line);
                    }
                }
                let _ = attr_in_columns;

                if entity.aggregate_head {
                    base_cols.push("ledger_seq".to_string());
                    base_cols.push("created_by".to_string());
                    base_cols.push("created_at".to_string());
                    col_defs.push("    ledger_seq bigint NOT NULL DEFAULT 0".to_string());
                    col_defs.push("    created_by uuid NOT NULL".to_string());
                    col_defs.push(
                        "    created_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp()"
                            .to_string(),
                    );
                }
                let check_clause = sc
                    .check
                    .as_ref()
                    .map(|c| format!(" CHECK ({c})"))
                    .unwrap_or_default();
                col_defs.push(format!(
                    "    {attr} {} NOT NULL DEFAULT {}{check_clause}",
                    sc.pg_type, sc.default
                ));

                // Table-level PK + UNIQUE(public_id) + check constraints
                if let Some(tk) = &entity.temporal_key {
                    let keys = tk.key_columns.join(", ");
                    col_defs.push(format!(
                        "    PRIMARY KEY (tenant_id, app_instance_id, {keys}, {} WITHOUT OVERLAPS)",
                        tk.range_column
                    ));
                    col_defs.push("    UNIQUE (tenant_id, app_instance_id, id)".to_string());
                    col_defs.push("    UNIQUE (tenant_id, app_instance_id, public_id)".to_string());
                } else {
                    col_defs.push("    PRIMARY KEY (tenant_id, app_instance_id, id)".to_string());
                    col_defs.push("    UNIQUE (tenant_id, app_instance_id, public_id)".to_string());
                }
                for ck in &entity.check_constraints {
                    let cname = bounded_pg_ident(&format!("{entity_name}_{}", ck.name), "ck");
                    col_defs.push(format!("    CONSTRAINT {cname} CHECK ({})", ck.expr));
                }

                let insert_cols = format!("{}, {attr}", base_cols.join(", "));
                let select_cols = base_cols
                    .iter()
                    .map(|c| format!("b.{c}"))
                    .collect::<Vec<_>>()
                    .join(", ");

                writeln!(
                    sql,
                    "CREATE TABLE {schema}.{next_tbl} (\n{}\n);\n",
                    col_defs.join(",\n")
                )
                .unwrap();

                writeln!(
                    sql,
                    "INSERT INTO {schema}.{next_tbl} ({insert_cols})\nOVERRIDING SYSTEM VALUE\nSELECT {select_cols}, s.{attr}\nFROM {schema}.{entity_name} b\nINNER JOIN {sidecar_tbl} s\n    ON s.tenant_id = b.tenant_id\n   AND s.app_instance_id = b.app_instance_id\n   AND s.id = b.id;\n"
                )
                .unwrap();

                writeln!(
                    sql,
                    "SELECT runtime.ensure_tenant_instance_rls('{schema}.{next_tbl}'::regclass, '{entity_name}_tenant_instance_isolation');\n"
                )
                .unwrap();
                emit_entity_table_grants(&mut sql, schema, &next_tbl, entity);

                // Rename old indexes and named unique constraints before swap so canonical names stay free
                writeln!(sql, "SET LOCAL lock_timeout = '2s';").unwrap();
                for idx in &entity.indexes {
                    let idx_name = bounded_pg_ident(&idx.name, "idx");
                    let prev_idx = bounded_pg_ident(&format!("{idx_name}__prev_{short_sha}"), "pi");
                    writeln!(
                        sql,
                        "ALTER INDEX IF EXISTS {schema}.{idx_name} RENAME TO {prev_idx};"
                    )
                    .unwrap();
                }
                for uq in &entity.unique_constraints {
                    let uq_name = uq_constraint_name(entity_name, uq);
                    let prev_uq = bounded_pg_ident(&format!("{uq_name}__prev_{short_sha}"), "pu");
                    writeln!(
                        sql,
                        "DO $$\nBEGIN\n    IF EXISTS (SELECT 1 FROM pg_catalog.pg_constraint c JOIN pg_catalog.pg_class r ON r.oid = c.conrelid JOIN pg_catalog.pg_namespace n ON n.oid = r.relnamespace WHERE n.nspname = '{schema}' AND r.relname = '{entity_name}' AND c.conname = '{uq_name}') THEN\n        ALTER TABLE {schema}.{entity_name} RENAME CONSTRAINT {uq_name} TO {prev_uq};\n    END IF;\nEND;\n$$;"
                    )
                    .unwrap();
                }

                writeln!(
                    sql,
                    "ALTER TABLE {schema}.{entity_name} RENAME TO {prev_tbl};\nALTER TABLE {schema}.{next_tbl} RENAME TO {entity_name};\n"
                )
                .unwrap();

                // Restore unique constraints and indexes on the new canonical table
                for uq in &entity.unique_constraints {
                    let uq_name = uq_constraint_name(entity_name, uq);
                    let cols = uq.columns.join(", ");
                    writeln!(
                        sql,
                        "ALTER TABLE {schema}.{entity_name} ADD CONSTRAINT {uq_name} UNIQUE (tenant_id, app_instance_id, {cols});"
                    )
                    .unwrap();
                }
                for idx in &entity.indexes {
                    let idx_name = bounded_pg_ident(&idx.name, "idx");
                    let method = idx.method.trim().to_ascii_lowercase();
                    let exprs = idx.expressions.join(", ");
                    writeln!(
                        sql,
                        "CREATE INDEX {idx_name} ON {schema}.{entity_name} USING {method} ({exprs});"
                    )
                    .unwrap();
                }

                // Sync identity sequence
                writeln!(
                    sql,
                    "\nDO $$\nDECLARE\n    v_max_id bigint;\nBEGIN\n    SELECT pg_catalog.max(id) INTO v_max_id FROM {schema}.{entity_name};\n    PERFORM pg_catalog.setval(\n        pg_catalog.pg_get_serial_sequence('{schema}.{entity_name}', 'id'),\n        COALESCE(v_max_id, 1),\n        v_max_id IS NOT NULL\n    );\nEND;\n$$;\n"
                )
                .unwrap();

                // Outgoing FKs on swapped table
                for (idx, fk) in entity.foreign_keys.iter().enumerate() {
                    let constraint = fk_constraint_name(entity_name, fk, idx);
                    let cols = fk.columns.join(", ");
                    let ref_cols = fk.references_columns.join(", ");
                    let on_delete = fk
                        .on_delete
                        .as_deref()
                        .map(|a| a.trim().to_ascii_uppercase())
                        .unwrap_or_else(|| "RESTRICT".to_string());
                    writeln!(
                        sql,
                        "ALTER TABLE {schema}.{entity_name}\n    ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols})\n    REFERENCES {schema}.{} (tenant_id, app_instance_id, {ref_cols})\n    ON DELETE {on_delete};\n",
                        fk.references_entity
                    )
                    .unwrap();
                }
                for (idx, fk) in entity.temporal_foreign_keys.iter().enumerate() {
                    let constraint =
                        temporal_fk_constraint_name(entity_name, &fk.references_entity, idx);
                    let cols = fk.columns.join(", ");
                    let ref_cols = fk.references_columns.join(", ");
                    writeln!(
                        sql,
                        "ALTER TABLE {schema}.{entity_name}\n    ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols}, PERIOD {})\n    REFERENCES {schema}.{} (tenant_id, app_instance_id, {ref_cols}, PERIOD {})\n    ON DELETE NO ACTION ON UPDATE NO ACTION;\n",
                        fk.range_column, fk.references_entity, fk.references_range_column
                    )
                    .unwrap();
                }

                // Rebind ALL incoming FKs pointing to {schema}.{entity_name}
                emit_rebind_incoming_fks(&mut sql, to_ir, schema, entity_name);
            }
        }
    }

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

fn emit_entity_table_grants(sql: &mut String, schema: &str, table: &str, entity: &EntityDef) {
    if entity.read_only_projection {
        writeln!(
            sql,
            "REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE {schema}.{table}\n    FROM PUBLIC, pgaaf_gateway_role, pgaaf_direct_operator;\nGRANT SELECT ON TABLE {schema}.{table} TO pgaaf_gateway_role, pgaaf_direct_operator;\nGRANT SELECT, INSERT ON TABLE {schema}.{table} TO pgaaf_kernel_exec;\n"
        )
        .unwrap();
    } else if entity.temporal_key.is_some() {
        writeln!(
            sql,
            "GRANT SELECT, INSERT ON TABLE {schema}.{table} TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;\n"
        )
        .unwrap();
    } else {
        writeln!(
            sql,
            "GRANT SELECT ON TABLE {schema}.{table} TO pgaaf_gateway_role, pgaaf_direct_operator;\nGRANT SELECT, INSERT, UPDATE ON TABLE {schema}.{table} TO pgaaf_kernel_exec;\n"
        )
        .unwrap();
    }
}

fn emit_rebind_incoming_fks(sql: &mut String, ir: &FormaIR, schema: &str, target_entity: &str) {
    if let Some(entity) = ir.entities.get(target_entity) {
        // 1. Optional extensions of target_entity
        for ext in &entity.extensions {
            let ext_tbl = format!("{schema}.{}", ext.table_name);
            let fk_name = format!("{}_tenant_id_app_instance_id_id_fkey", ext.table_name);
            writeln!(
                sql,
                "ALTER TABLE {ext_tbl} DROP CONSTRAINT IF EXISTS {fk_name};\nALTER TABLE {ext_tbl} ADD CONSTRAINT {fk_name}\n    FOREIGN KEY (tenant_id, app_instance_id, id)\n    REFERENCES {schema}.{target_entity} (tenant_id, app_instance_id, id)\n    ON DELETE RESTRICT;\n"
            )
            .unwrap();
        }
        // 2. Sidecars of target_entity (in migration_staging)
        for sc in &entity.sidecars {
            let sc_tbl = format!("migration_staging.{target_entity}__{}", sc.attribute);
            let fk_name = format!(
                "{target_entity}__{}_tenant_id_app_instance_id_id_fkey",
                sc.attribute
            );
            writeln!(
                sql,
                "DO $$\nBEGIN\n    IF pg_catalog.to_regclass('{sc_tbl}') IS NOT NULL THEN\n        ALTER TABLE {sc_tbl} DROP CONSTRAINT IF EXISTS {fk_name};\n        ALTER TABLE {sc_tbl} ADD CONSTRAINT {fk_name}\n            FOREIGN KEY (tenant_id, app_instance_id, id)\n            REFERENCES {schema}.{target_entity} (tenant_id, app_instance_id, id)\n            ON DELETE RESTRICT;\n    END IF;\nEND;\n$$;\n"
            )
            .unwrap();
        }
    }

    // 3. Sibling entities in `ir` referencing target_entity via foreign_keys or temporal_foreign_keys
    for (other_name, other_e) in &ir.entities {
        if other_name == target_entity {
            continue;
        }
        for (idx, fk) in other_e.foreign_keys.iter().enumerate() {
            if fk.references_entity == target_entity {
                let constraint = fk_constraint_name(other_name, fk, idx);
                let cols = fk.columns.join(", ");
                let ref_cols = fk.references_columns.join(", ");
                let on_delete = fk
                    .on_delete
                    .as_deref()
                    .map(|a| a.trim().to_ascii_uppercase())
                    .unwrap_or_else(|| "RESTRICT".to_string());
                writeln!(
                    sql,
                    "ALTER TABLE {schema}.{other_name} DROP CONSTRAINT IF EXISTS {constraint};\nALTER TABLE {schema}.{other_name} ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols})\n    REFERENCES {schema}.{target_entity} (tenant_id, app_instance_id, {ref_cols})\n    ON DELETE {on_delete};\n"
                )
                .unwrap();
            }
        }
        for (idx, fk) in other_e.temporal_foreign_keys.iter().enumerate() {
            if fk.references_entity == target_entity {
                let constraint =
                    temporal_fk_constraint_name(other_name, &fk.references_entity, idx);
                let cols = fk.columns.join(", ");
                let ref_cols = fk.references_columns.join(", ");
                writeln!(
                    sql,
                    "ALTER TABLE {schema}.{other_name} DROP CONSTRAINT IF EXISTS {constraint};\nALTER TABLE {schema}.{other_name} ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols}, PERIOD {})\n    REFERENCES {schema}.{target_entity} (tenant_id, app_instance_id, {ref_cols}, PERIOD {})\n    ON DELETE NO ACTION ON UPDATE NO ACTION;\n",
                    fk.range_column, fk.references_range_column
                )
                .unwrap();
            }
        }
    }
}

fn emit_drop_incoming_fks(sql: &mut String, ir: &FormaIR, schema: &str, target_entity: &str) {
    if let Some(entity) = ir.entities.get(target_entity) {
        for ext in &entity.extensions {
            let ext_tbl = format!("{schema}.{}", ext.table_name);
            let fk_name = format!("{}_tenant_id_app_instance_id_id_fkey", ext.table_name);
            writeln!(sql, "ALTER TABLE {ext_tbl} DROP CONSTRAINT IF EXISTS {fk_name};").unwrap();
        }
        for sc in &entity.sidecars {
            let sc_tbl = format!("migration_staging.{target_entity}__{}", sc.attribute);
            let fk_name = format!(
                "{target_entity}__{}_tenant_id_app_instance_id_id_fkey",
                sc.attribute
            );
            writeln!(
                sql,
                "DO $$\nBEGIN\n    IF pg_catalog.to_regclass('{sc_tbl}') IS NOT NULL THEN\n        ALTER TABLE {sc_tbl} DROP CONSTRAINT IF EXISTS {fk_name};\n    END IF;\nEND;\n$$;"
            )
            .unwrap();
        }
    }
    for (other_name, other_e) in &ir.entities {
        if other_name == target_entity {
            continue;
        }
        for (idx, fk) in other_e.foreign_keys.iter().enumerate() {
            if fk.references_entity == target_entity {
                let constraint = fk_constraint_name(other_name, fk, idx);
                writeln!(
                    sql,
                    "ALTER TABLE {schema}.{other_name} DROP CONSTRAINT IF EXISTS {constraint};"
                )
                .unwrap();
            }
        }
        for (idx, fk) in other_e.temporal_foreign_keys.iter().enumerate() {
            if fk.references_entity == target_entity {
                let constraint =
                    temporal_fk_constraint_name(other_name, &fk.references_entity, idx);
                writeln!(
                    sql,
                    "ALTER TABLE {schema}.{other_name} DROP CONSTRAINT IF EXISTS {constraint};"
                )
                .unwrap();
            }
        }
    }
}

fn emit_upgrade_routines_views_metadata_sql(
    from_ir: &FormaIR,
    to_ir: &FormaIR,
    to_sha: &str,
) -> String {
    let schema = &to_ir.package.schema;
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Upgrade Unit 04: Rebind Views, Routines, Upsert Contract Metadata & Type Facets (FORMA_IR_SHA256={to_sha})\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();

    // 1. Re-emit views (rebinds OIDs after any ShadowSwap)
    for (view_name, view) in &to_ir.views {
        let body = view.sql_body.trim().trim_end_matches(';');
        writeln!(
            sql,
            "CREATE OR REPLACE VIEW {schema}.{view_name}\nWITH (security_invoker = true) AS\n{body};\nGRANT SELECT ON TABLE {schema}.{view_name} TO pgaaf_gateway_role, pgaaf_direct_operator;\n"
        )
        .unwrap();
    }

    // 2. Re-emit queries & events
    for (q_name, q) in &to_ir.queries {
        emit_query_function(&mut sql, schema, q_name, q);
    }
    for (ev_name, ev) in &to_ir.events {
        writeln!(
            sql,
            "CREATE OR REPLACE FUNCTION {schema}.event_{ev_name}()\nRETURNS text\nLANGUAGE sql\nSTABLE\nSECURITY INVOKER\nSET search_path = pg_catalog, pg_temp\nBEGIN ATOMIC\n    SELECT '{schema}.{}.{ev_name}'::text;\nEND;\nGRANT EXECUTE ON FUNCTION {schema}.event_{ev_name}() TO pgaaf_gateway_role, pgaaf_direct_operator;\n",
            ev.entity
        )
        .unwrap();
    }
    writeln!(sql, "RESET ROLE;\n").unwrap();

    // 3. Re-emit SECURITY DEFINER commands & projection writers owned by pgaaf_kernel_exec
    writeln!(sql, "GRANT CREATE ON SCHEMA {schema} TO pgaaf_kernel_exec;\nSET LOCAL ROLE pgaaf_kernel_exec;\n").unwrap();
    for (cmd_name, cmd) in &to_ir.commands {
        let entity = to_ir
            .entities
            .get(&cmd.entity)
            .expect("validated command target entity");
        emit_command_function(&mut sql, to_ir, schema, cmd_name, cmd, entity);
    }
    for (writer_name, writer) in &to_ir.projection_writers {
        emit_projection_writer_function(&mut sql, schema, writer_name, writer);
    }
    writeln!(
        sql,
        "RESET ROLE;\nREVOKE CREATE ON SCHEMA {schema} FROM pgaaf_kernel_exec;\n"
    )
    .unwrap();

    // 4. Upsert contract_metadata + task bindings + facets, prune stale contracts
    writeln!(sql, "SET LOCAL ROLE pgaaf_migration_owner;\n").unwrap();
    emit_upsert_contract_metadata_and_facets(&mut sql, to_ir);

    // Prune contracts in `from_ir` that were removed in `to_ir`
    emit_prune_removed_contracts(&mut sql, from_ir, to_ir);

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

fn emit_upsert_contract_metadata_and_facets(sql: &mut String, ir: &FormaIR) {
    let schema = &ir.package.schema;
    for (q_name, q) in &ir.queries {
        let arg_types = format_arg_types(&q.params);
        let roles_arr = format_pg_text_array(&q.required_roles);
        let surf_arr = format_pg_surface_kind_array(&q.surface_visibility);
        let res_arr = format_pg_text_array(&q.resource_key_columns);
        let summary = escape_sql_literal(&q.summary);
        writeln!(
            sql,
            "INSERT INTO runtime.contract_metadata (\n    contract_id, proc_oid, primitive_kind, summary, required_roles,\n    surface_visibility, mcp_tier, idempotent, read_only, resource_key_columns, min_schema_minor\n) VALUES (\n    '{schema}.{q_name}', '{schema}.{q_name}({arg_types})'::regprocedure, 'query', '{summary}', {roles_arr},\n    {surf_arr}, '{}'::runtime.mcp_tier, true, true, {res_arr}, 0\n) ON CONFLICT (contract_id) DO UPDATE SET\n    proc_oid = EXCLUDED.proc_oid,\n    primitive_kind = EXCLUDED.primitive_kind,\n    summary = EXCLUDED.summary,\n    required_roles = EXCLUDED.required_roles,\n    surface_visibility = EXCLUDED.surface_visibility,\n    mcp_tier = EXCLUDED.mcp_tier,\n    idempotent = EXCLUDED.idempotent,\n    read_only = EXCLUDED.read_only,\n    resource_key_columns = EXCLUDED.resource_key_columns,\n    min_schema_minor = EXCLUDED.min_schema_minor;\n",
            q.mcp_tier
        )
        .unwrap();
    }
    for (ev_name, ev) in &ir.events {
        let roles_arr = format_pg_text_array(&ev.required_roles);
        let surf_arr = format_pg_surface_kind_array(&ev.surface_visibility);
        let summary = escape_sql_literal(&ev.summary);
        writeln!(
            sql,
            "INSERT INTO runtime.contract_metadata (\n    contract_id, proc_oid, primitive_kind, summary, required_roles,\n    surface_visibility, mcp_tier, idempotent, read_only, resource_key_columns, min_schema_minor\n) VALUES (\n    '{schema}.event_{ev_name}', '{schema}.event_{ev_name}()'::regprocedure, 'event', '{summary}', {roles_arr},\n    {surf_arr}, '{}'::runtime.mcp_tier, true, true, '{{}}'::text[], 0\n) ON CONFLICT (contract_id) DO UPDATE SET\n    proc_oid = EXCLUDED.proc_oid,\n    primitive_kind = EXCLUDED.primitive_kind,\n    summary = EXCLUDED.summary,\n    required_roles = EXCLUDED.required_roles,\n    surface_visibility = EXCLUDED.surface_visibility,\n    mcp_tier = EXCLUDED.mcp_tier,\n    idempotent = EXCLUDED.idempotent,\n    read_only = EXCLUDED.read_only,\n    resource_key_columns = EXCLUDED.resource_key_columns,\n    min_schema_minor = EXCLUDED.min_schema_minor;\n",
            ev.mcp_tier
        )
        .unwrap();
    }
    for (cmd_name, cmd) in &ir.commands {
        let arg_types = format_arg_types(&cmd.params);
        let roles_arr = format_pg_text_array(&cmd.required_roles);
        let surf_arr = format_pg_surface_kind_array(&cmd.surface_visibility);
        let summary = escape_sql_literal(&cmd.summary);
        writeln!(
            sql,
            "INSERT INTO runtime.contract_metadata (\n    contract_id, proc_oid, primitive_kind, summary, required_roles,\n    surface_visibility, mcp_tier, idempotent, read_only, resource_key_columns, min_schema_minor\n) VALUES (\n    '{schema}.{cmd_name}', '{schema}.{cmd_name}({arg_types})'::regprocedure, 'command', '{summary}', {roles_arr},\n    {surf_arr}, '{}'::runtime.mcp_tier, {}, false, '{{}}'::text[], 0\n) ON CONFLICT (contract_id) DO UPDATE SET\n    proc_oid = EXCLUDED.proc_oid,\n    primitive_kind = EXCLUDED.primitive_kind,\n    summary = EXCLUDED.summary,\n    required_roles = EXCLUDED.required_roles,\n    surface_visibility = EXCLUDED.surface_visibility,\n    mcp_tier = EXCLUDED.mcp_tier,\n    idempotent = EXCLUDED.idempotent,\n    read_only = EXCLUDED.read_only,\n    resource_key_columns = EXCLUDED.resource_key_columns,\n    min_schema_minor = EXCLUDED.min_schema_minor;\n",
            cmd.mcp_tier, cmd.idempotent
        )
        .unwrap();
        if let Some(ev_name) = &cmd.task_event {
            writeln!(
                sql,
                "INSERT INTO runtime.contract_task_bindings (command_proc_oid, event_proc_oid)\nVALUES ('{schema}.{cmd_name}({arg_types})'::regprocedure, '{schema}.event_{ev_name}()'::regprocedure)\nON CONFLICT (command_proc_oid) DO UPDATE SET event_proc_oid = EXCLUDED.event_proc_oid;\n"
            )
            .unwrap();
        }
    }

    emit_contract_type_facets_sql(sql, ir);
}

fn emit_prune_removed_contracts(sql: &mut String, old_ir: &FormaIR, new_ir: &FormaIR) {
    let schema = &new_ir.package.schema;
    for (cmd_name, cmd) in &old_ir.commands {
        if !new_ir.commands.contains_key(cmd_name) {
            let arg_types = format_arg_types(&cmd.params);
            writeln!(
                sql,
                "DELETE FROM runtime.contract_task_bindings WHERE command_proc_oid = (SELECT proc_oid FROM runtime.contract_metadata WHERE contract_id = '{schema}.{cmd_name}');\nDELETE FROM runtime.contract_metadata WHERE contract_id = '{schema}.{cmd_name}';\nDROP FUNCTION IF EXISTS {schema}.{cmd_name}({arg_types});\n"
            )
            .unwrap();
        }
    }
    for (q_name, q) in &old_ir.queries {
        if !new_ir.queries.contains_key(q_name) {
            let arg_types = format_arg_types(&q.params);
            writeln!(
                sql,
                "DELETE FROM runtime.contract_metadata WHERE contract_id = '{schema}.{q_name}';\nDROP FUNCTION IF EXISTS {schema}.{q_name}({arg_types});\n"
            )
            .unwrap();
        }
    }
    for ev_name in old_ir.events.keys() {
        if !new_ir.events.contains_key(ev_name) {
            writeln!(
                sql,
                "DELETE FROM runtime.contract_task_bindings WHERE event_proc_oid = (SELECT proc_oid FROM runtime.contract_metadata WHERE contract_id = '{schema}.event_{ev_name}');\nDELETE FROM runtime.contract_metadata WHERE contract_id = '{schema}.event_{ev_name}';\nDROP FUNCTION IF EXISTS {schema}.event_{ev_name}();\n"
            )
            .unwrap();
        }
    }
    for (writer_name, writer) in &old_ir.projection_writers {
        if !new_ir.projection_writers.contains_key(writer_name) {
            let mut arg_types = vec!["uuid"];
            arg_types.extend(std::iter::repeat_n("jsonb", writer.targets.len()));
            writeln!(
                sql,
                "DROP FUNCTION IF EXISTS {schema}.{writer_name}({});\n",
                arg_types.join(", ")
            )
            .unwrap();
        }
    }
    for dom_name in old_ir.domains.keys() {
        if !new_ir.domains.contains_key(dom_name) {
            writeln!(
                sql,
                "DELETE FROM runtime.contract_type_facets WHERE type_schema = '{schema}' AND type_name = '{dom_name}';\n"
            )
            .unwrap();
        }
    }
    for enum_name in old_ir.enums.keys() {
        if !new_ir.enums.contains_key(enum_name) {
            writeln!(
                sql,
                "DELETE FROM runtime.contract_type_facets WHERE type_schema = '{schema}' AND type_name = '{enum_name}';\n"
            )
            .unwrap();
        }
    }
}

fn emit_contract_sql(
    schema: &str,
    new_sidecars: &[(&str, &EntityDef, &SidecarDef)],
    short_sha: &str,
) -> Option<String> {
    let shadow: Vec<_> = new_sidecars
        .iter()
        .filter(|(_, _, sc)| sc.convergence == SidecarConvergence::ShadowSwap)
        .collect();
    if shadow.is_empty() {
        return None;
    }
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Contract Unit: Drop staging sidecars and __prev_{short_sha} shadow tables after rollback window\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();
    for (entity_name, _, sc) in shadow {
        let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
        let prev_tbl = bounded_pg_ident(&format!("{entity_name}__prev_{short_sha}"), "prv");
        writeln!(
            sql,
            "DROP TABLE IF EXISTS {sidecar_tbl};\nDROP TABLE IF EXISTS {schema}.{prev_tbl};\n"
        )
        .unwrap();
    }
    writeln!(sql, "RESET ROLE;").unwrap();
    Some(sql)
}

fn emit_rollback_v2_routines_views_sql(from_ir: &FormaIR, to_ir: &FormaIR) -> String {
    let schema = &from_ir.package.schema;
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Rollback Unit 01: Prune v2-only Contracts, Routines, and Views\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();

    // Remove contracts added in `to_ir` that do not exist in `from_ir`
    emit_prune_removed_contracts(&mut sql, to_ir, from_ir);

    for view_name in to_ir.views.keys() {
        if !from_ir.views.contains_key(view_name) {
            writeln!(sql, "DROP VIEW IF EXISTS {schema}.{view_name};").unwrap();
        }
    }

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

fn emit_rollback_shadow_swap_sql(
    sql: &mut String,
    from_ir: &FormaIR,
    to_ir: &FormaIR,
    schema: &str,
    entity_name: &str,
    sidecar_tbl: &str,
    short_sha: &str,
) {
    let prev_tbl = bounded_pg_ident(&format!("{entity_name}__prev_{short_sha}"), "prv");
    let rb_tbl = bounded_pg_ident(&format!("{entity_name}__rb_{short_sha}"), "rbk");
    writeln!(sql, "SET LOCAL lock_timeout = '2s';").unwrap();

    emit_drop_incoming_fks(sql, to_ir, schema, entity_name);

    if let Some(to_e) = to_ir.entities.get(entity_name) {
        for idx in &to_e.indexes {
            let idx_name = bounded_pg_ident(&idx.name, "idx");
            let rb_idx = bounded_pg_ident(&format!("{idx_name}__rb_{short_sha}"), "ri");
            writeln!(sql, "ALTER INDEX IF EXISTS {schema}.{idx_name} RENAME TO {rb_idx};").unwrap();
        }
        for uq in &to_e.unique_constraints {
            let uq_name = uq_constraint_name(entity_name, uq);
            let rb_uq = bounded_pg_ident(&format!("{uq_name}__rb_{short_sha}"), "ru");
            writeln!(
                sql,
                "DO $$\nBEGIN\n    IF EXISTS (SELECT 1 FROM pg_catalog.pg_constraint c JOIN pg_catalog.pg_class r ON r.oid = c.conrelid JOIN pg_catalog.pg_namespace n ON n.oid = r.relnamespace WHERE n.nspname = '{schema}' AND r.relname = '{entity_name}' AND c.conname = '{uq_name}') THEN\n        ALTER TABLE {schema}.{entity_name} RENAME CONSTRAINT {uq_name} TO {rb_uq};\n    END IF;\nEND;\n$$;"
            )
            .unwrap();
        }
    }

    writeln!(
        sql,
        "ALTER TABLE {schema}.{entity_name} RENAME TO {rb_tbl};\nALTER TABLE {schema}.{prev_tbl} RENAME TO {entity_name};\n"
    )
    .unwrap();

    if let Some(from_e) = from_ir.entities.get(entity_name) {
        for idx in &from_e.indexes {
            let idx_name = bounded_pg_ident(&idx.name, "idx");
            let prev_idx = bounded_pg_ident(&format!("{idx_name}__prev_{short_sha}"), "pi");
            writeln!(
                sql,
                "ALTER INDEX IF EXISTS {schema}.{prev_idx} RENAME TO {idx_name};"
            )
            .unwrap();
        }
        for uq in &from_e.unique_constraints {
            let uq_name = uq_constraint_name(entity_name, uq);
            let prev_uq = bounded_pg_ident(&format!("{uq_name}__prev_{short_sha}"), "pu");
            writeln!(
                sql,
                "DO $$\nBEGIN\n    IF EXISTS (SELECT 1 FROM pg_catalog.pg_constraint c JOIN pg_catalog.pg_class r ON r.oid = c.conrelid JOIN pg_catalog.pg_namespace n ON n.oid = r.relnamespace WHERE n.nspname = '{schema}' AND r.relname = '{entity_name}' AND c.conname = '{prev_uq}') THEN\n        ALTER TABLE {schema}.{entity_name} RENAME CONSTRAINT {prev_uq} TO {uq_name};\n    END IF;\nEND;\n$$;"
            )
            .unwrap();
        }
    }

    emit_rebind_incoming_fks(sql, from_ir, schema, entity_name);
    writeln!(sql, "DROP TABLE IF EXISTS {sidecar_tbl};\n").unwrap();
}

fn emit_rollback_added_entities_and_domains_sql(
    sql: &mut String,
    from_ir: &FormaIR,
    to_ir: &FormaIR,
    schema: &str,
) {
    let added_entities: Vec<&str> = to_ir
        .entities
        .keys()
        .filter(|e| !from_ir.entities.contains_key(*e))
        .map(String::as_str)
        .collect();
    for entity_name in &added_entities {
        if let Some(e) = to_ir.entities.get(*entity_name) {
            for ext in &e.extensions {
                writeln!(sql, "DROP TABLE IF EXISTS {schema}.{};", ext.table_name).unwrap();
            }
            for (idx, fk) in e.foreign_keys.iter().enumerate() {
                let c = fk_constraint_name(entity_name, fk, idx);
                writeln!(
                    sql,
                    "ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT IF EXISTS {c};"
                )
                .unwrap();
            }
            for (idx, fk) in e.temporal_foreign_keys.iter().enumerate() {
                let c = temporal_fk_constraint_name(entity_name, &fk.references_entity, idx);
                writeln!(
                    sql,
                    "ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT IF EXISTS {c};"
                )
                .unwrap();
            }
            if let Some(l) = &e.ledger {
                writeln!(sql, "DROP TABLE IF EXISTS {schema}.{};", l.table_name).unwrap();
            }
        }
    }
    for entity_name in added_entities.iter().rev() {
        writeln!(sql, "DROP TABLE IF EXISTS {schema}.{entity_name};").unwrap();
    }

    for (name, from_d) in &from_ir.domains {
        if let Some(to_d) = to_ir.domains.get(name)
            && from_d != to_d
        {
            let check = escape_sql_literal(&from_d.synthesized_check_sql());
            writeln!(
                sql,
                "DO $$\nDECLARE\n    v_con text;\nBEGIN\n    FOR v_con IN\n        SELECT c.conname FROM pg_catalog.pg_constraint c\n        JOIN pg_catalog.pg_type t ON t.oid = c.contypid\n        JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace\n        WHERE n.nspname = '{schema}' AND t.typname = '{name}' AND c.contype = 'c'\n    LOOP\n        EXECUTE pg_catalog.format('ALTER DOMAIN {schema}.{name} DROP CONSTRAINT %I', v_con);\n    END LOOP;\n    EXECUTE 'ALTER DOMAIN {schema}.{name} ADD CHECK ({check})';\nEND;\n$$;\n"
            )
            .unwrap();
        }
    }
    for name in to_ir.domains.keys() {
        if !from_ir.domains.contains_key(name) {
            writeln!(sql, "DROP DOMAIN IF EXISTS {schema}.{name};").unwrap();
        }
    }
}

fn emit_rollback_cutover_and_tables_sql(
    from_ir: &FormaIR,
    to_ir: &FormaIR,
    new_sidecars: &[(&str, &EntityDef, &SidecarDef)],
    short_sha: &str,
) -> String {
    let schema = &from_ir.package.schema;
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Rollback Unit 02: Reverse ShadowSwap Cutover, Drop v2 Columns/Extensions/Entities/Domains\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();

    for (entity_name, _, sc) in new_sidecars {
        let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
        match sc.convergence {
            SidecarConvergence::VerticalExtension => {
                writeln!(
                    sql,
                    "DROP VIEW IF EXISTS {schema}.v_{entity_name}_{};\nDROP TABLE IF EXISTS {sidecar_tbl};\n",
                    sc.attribute
                )
                .unwrap();
            }
            SidecarConvergence::ShadowSwap => {
                emit_rollback_shadow_swap_sql(
                    &mut sql,
                    from_ir,
                    to_ir,
                    schema,
                    entity_name,
                    &sidecar_tbl,
                    short_sha,
                );
            }
        }
    }

    for (entity_name, to_e) in &to_ir.entities {
        let Some(from_e) = from_ir.entities.get(entity_name) else {
            continue;
        };
        let old_cols: BTreeSet<&str> = from_e.columns.iter().map(|c| c.name.as_str()).collect();
        let swapped = new_sidecars
            .iter()
            .any(|(e, _, s)| *e == entity_name.as_str() && s.convergence == SidecarConvergence::ShadowSwap);
        if !swapped {
            for col in &to_e.columns {
                if !old_cols.contains(col.name.as_str()) {
                    writeln!(
                        sql,
                        "ALTER TABLE {schema}.{entity_name} DROP COLUMN IF EXISTS {};",
                        col.name
                    )
                    .unwrap();
                }
            }
        }
        let old_exts: BTreeSet<&str> = from_e
            .extensions
            .iter()
            .map(|e| e.table_name.as_str())
            .collect();
        for ext in &to_e.extensions {
            if !old_exts.contains(ext.table_name.as_str()) {
                writeln!(sql, "DROP TABLE IF EXISTS {schema}.{};", ext.table_name).unwrap();
            }
        }
        let old_idxs: BTreeSet<&str> = from_e.indexes.iter().map(|i| i.name.as_str()).collect();
        for idx in &to_e.indexes {
            if !old_idxs.contains(idx.name.as_str()) {
                let idx_name = bounded_pg_ident(&idx.name, "idx");
                writeln!(sql, "DROP INDEX IF EXISTS {schema}.{idx_name};").unwrap();
            }
        }
    }

    emit_rollback_added_entities_and_domains_sql(&mut sql, from_ir, to_ir, schema);

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

fn emit_rollback_restore_from_contracts_sql(
    from_ir: &FormaIR,
    to_ir: &FormaIR,
    shadow_swapped_entities: &[String],
    from_sha: &str,
    short_sha: &str,
) -> String {
    let schema = &from_ir.package.schema;
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Rollback Unit 03: Restore from_ir Views, Routines, Metadata, Facets, and Drop __rb Tables (FORMA_IR_SHA256={from_sha})\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();

    for (view_name, view) in &from_ir.views {
        let body = view.sql_body.trim().trim_end_matches(';');
        writeln!(
            sql,
            "CREATE OR REPLACE VIEW {schema}.{view_name}\nWITH (security_invoker = true) AS\n{body};\nGRANT SELECT ON TABLE {schema}.{view_name} TO pgaaf_gateway_role, pgaaf_direct_operator;\n"
        )
        .unwrap();
    }
    for (q_name, q) in &from_ir.queries {
        emit_query_function(&mut sql, schema, q_name, q);
    }
    for (ev_name, ev) in &from_ir.events {
        writeln!(
            sql,
            "CREATE OR REPLACE FUNCTION {schema}.event_{ev_name}()\nRETURNS text\nLANGUAGE sql\nSTABLE\nSECURITY INVOKER\nSET search_path = pg_catalog, pg_temp\nBEGIN ATOMIC\n    SELECT '{schema}.{}.{ev_name}'::text;\nEND;\nGRANT EXECUTE ON FUNCTION {schema}.event_{ev_name}() TO pgaaf_gateway_role, pgaaf_direct_operator;\n",
            ev.entity
        )
        .unwrap();
    }
    writeln!(sql, "RESET ROLE;\n").unwrap();

    writeln!(
        sql,
        "GRANT CREATE ON SCHEMA {schema} TO pgaaf_kernel_exec;\nSET LOCAL ROLE pgaaf_kernel_exec;\n"
    )
    .unwrap();
    for (cmd_name, cmd) in &from_ir.commands {
        let entity = from_ir
            .entities
            .get(&cmd.entity)
            .expect("validated command target entity");
        emit_command_function(&mut sql, from_ir, schema, cmd_name, cmd, entity);
    }
    for (writer_name, writer) in &from_ir.projection_writers {
        emit_projection_writer_function(&mut sql, schema, writer_name, writer);
    }
    writeln!(
        sql,
        "RESET ROLE;\nREVOKE CREATE ON SCHEMA {schema} FROM pgaaf_kernel_exec;\n"
    )
    .unwrap();

    writeln!(sql, "SET LOCAL ROLE pgaaf_migration_owner;\n").unwrap();
    emit_upsert_contract_metadata_and_facets(&mut sql, from_ir);

    // Ensure v2-only type facets are deleted
    for dom_name in to_ir.domains.keys() {
        if !from_ir.domains.contains_key(dom_name) {
            writeln!(
                sql,
                "DELETE FROM runtime.contract_type_facets WHERE type_schema = '{schema}' AND type_name = '{dom_name}';"
            )
            .unwrap();
        }
    }
    for enum_name in to_ir.enums.keys() {
        if !from_ir.enums.contains_key(enum_name) {
            writeln!(
                sql,
                "DELETE FROM runtime.contract_type_facets WHERE type_schema = '{schema}' AND type_name = '{enum_name}';"
            )
            .unwrap();
        }
    }

    // Now that all views and BEGIN ATOMIC queries point back to restored v1 tables, drop __rb tables cleanly
    for entity_name in shadow_swapped_entities {
        let rb_tbl = bounded_pg_ident(&format!("{entity_name}__rb_{short_sha}"), "rbk");
        writeln!(sql, "DROP TABLE IF EXISTS {schema}.{rb_tbl};").unwrap();
    }

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::{CompatibilityVerdict, RollbackCompatibility};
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
}
