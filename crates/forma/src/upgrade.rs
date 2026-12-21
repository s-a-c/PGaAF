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
use crate::upgrade_rollback::{
    emit_rollback_cutover_and_tables_sql, emit_rollback_restore_from_contracts_sql,
    emit_rollback_v2_routines_views_sql, topo_sort_views,
};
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
    let unit3_cutover = emit_converge_cutover_sql(from_ir, to_ir, &new_sidecars, short_sha);
    let unit4_routines = emit_upgrade_routines_views_metadata_sql(from_ir, to_ir, &to_sha256);

    let tx2_forward_units = vec![
        UpgradeSqlUnit { order: 1, name: "01_expand_types_tables.sql".to_string(), sql: unit1_expand },
        UpgradeSqlUnit { order: 2, name: "02_backfill_sidecars.sql".to_string(), sql: unit2_backfill },
        UpgradeSqlUnit { order: 3, name: "03_converge_cutover.sql".to_string(), sql: unit3_cutover },
        UpgradeSqlUnit { order: 4, name: "04_routines_views_metadata.sql".to_string(), sql: unit4_routines },
    ];

    let tx2_contract_sql = emit_contract_sql(schema, &new_sidecars, short_sha);

    let rb1_routines = emit_rollback_v2_routines_views_sql(from_ir, to_ir);
    let rb2_tables = emit_rollback_cutover_and_tables_sql(from_ir, to_ir, &new_sidecars, short_sha);
    let rb3_restore =
        emit_rollback_restore_from_contracts_sql(from_ir, to_ir, &shadow_swapped_entities, &from_sha256, short_sha);

    let tx2_rollback_units = vec![
        UpgradeSqlUnit { order: 1, name: "01_rollback_routines_views.sql".to_string(), sql: rb1_routines },
        UpgradeSqlUnit { order: 2, name: "02_rollback_cutover_tables.sql".to_string(), sql: rb2_tables },
        UpgradeSqlUnit { order: 3, name: "03_rollback_restore_from_contracts.sql".to_string(), sql: rb3_restore },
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

pub(crate) fn fk_constraint_name(entity_name: &str, fk: &ForeignKeyDef, idx: usize) -> String {
    let raw_name = if idx == 0 {
        format!("{entity_name}__{}_fk", fk.references_entity)
    } else {
        format!("{entity_name}__{}_fk_{idx}", fk.references_entity)
    };
    bounded_pg_ident(&raw_name, "fk")
}

pub(crate) fn uq_constraint_name(entity_name: &str, uq: &crate::ir::UniqueConstraintDef) -> String {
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

fn emit_drop_fk_by_catalog_def(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    ref_entity: &str,
    cols: &[&str],
    ref_cols: &[&str],
    allow_shadow_aliases: bool,
) {
    let mut all_cols = vec!["'tenant_id'", "'app_instance_id'"];
    let col_lits: Vec<String> = cols.iter().map(|c| format!("'{c}'")).collect();
    all_cols.extend(col_lits.iter().map(String::as_str));

    let mut all_ref_cols = vec!["'tenant_id'", "'app_instance_id'"];
    let ref_lits: Vec<String> = ref_cols.iter().map(|c| format!("'{c}'")).collect();
    all_ref_cols.extend(ref_lits.iter().map(String::as_str));

    let target_join = if allow_shadow_aliases {
        format!(
            "JOIN pg_catalog.pg_class cr ON cr.oid = c.confrelid\n        JOIN pg_catalog.pg_namespace crn ON crn.oid = cr.relnamespace\n        WHERE c.conrelid = '{schema}.{entity_name}'::regclass\n          AND c.contype = 'f'\n          AND crn.nspname = '{schema}'\n          AND (cr.relname = '{ref_entity}' OR cr.relname LIKE '{ref_entity}__prev_%' OR cr.relname LIKE '{ref_entity}__rb_%')"
        )
    } else {
        format!(
            "WHERE c.conrelid = '{schema}.{entity_name}'::regclass\n          AND c.contype = 'f'\n          AND c.confrelid = '{schema}.{ref_entity}'::regclass"
        )
    };

    writeln!(
        sql,
        "DO $$\nDECLARE\n    v_con text;\nBEGIN\n    FOR v_con IN\n        SELECT c.conname\n        FROM pg_catalog.pg_constraint c\n        {target_join}\n          AND (\n              SELECT pg_catalog.array_agg(a.attname::text ORDER BY u.ord)\n              FROM pg_catalog.unnest(c.conkey) WITH ORDINALITY AS u(attnum, ord)\n              JOIN pg_catalog.pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = u.attnum\n          ) = ARRAY[{}]::text[]\n          AND (\n              SELECT pg_catalog.array_agg(a.attname::text ORDER BY u.ord)\n              FROM pg_catalog.unnest(c.confkey) WITH ORDINALITY AS u(attnum, ord)\n              JOIN pg_catalog.pg_attribute a ON a.attrelid = c.confrelid AND a.attnum = u.attnum\n          ) = ARRAY[{}]::text[]\n    LOOP\n        EXECUTE pg_catalog.format('ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT %I', v_con);\n    END LOOP;\nEND;\n$$;\n",
        all_cols.join(", "),
        all_ref_cols.join(", ")
    )
    .unwrap();
}

fn emit_drop_removed_entity_constraints_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    from_e: &EntityDef,
    to_e: &EntityDef,
) {
    for ck in &from_e.check_constraints {
        if !to_e.check_constraints.contains(ck) {
            let cname = bounded_pg_ident(&format!("{entity_name}_{}", ck.name), "ck");
            writeln!(sql, "ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT IF EXISTS {cname};\n").unwrap();
        }
    }
    for uq in &from_e.unique_constraints {
        if !to_e.unique_constraints.contains(uq) {
            let uq_name = uq_constraint_name(entity_name, uq);
            writeln!(sql, "ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT IF EXISTS {uq_name};\n").unwrap();
        }
    }
    for fk in &from_e.foreign_keys {
        if !to_e.foreign_keys.contains(fk) {
            let cols: Vec<&str> = fk.columns.iter().map(String::as_str).collect();
            let ref_cols: Vec<&str> = fk.references_columns.iter().map(String::as_str).collect();
            emit_drop_fk_by_catalog_def(sql, schema, entity_name, &fk.references_entity, &cols, &ref_cols, false);
        }
    }
    for fk in &from_e.temporal_foreign_keys {
        if !to_e.temporal_foreign_keys.contains(fk) {
            let mut cols: Vec<&str> = fk.columns.iter().map(String::as_str).collect();
            cols.push(fk.range_column.as_str());
            let mut ref_cols: Vec<&str> = fk.references_columns.iter().map(String::as_str).collect();
            ref_cols.push(fk.references_range_column.as_str());
            emit_drop_fk_by_catalog_def(sql, schema, entity_name, &fk.references_entity, &cols, &ref_cols, false);
        }
    }
    let new_idx_names: BTreeSet<&str> = to_e.indexes.iter().map(|i| i.name.as_str()).collect();
    for idx in &from_e.indexes {
        if !new_idx_names.contains(idx.name.as_str()) {
            let idx_name = bounded_pg_ident(&idx.name, "idx");
            writeln!(sql, "DROP INDEX IF EXISTS {schema}.{idx_name};\n").unwrap();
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
    is_shadow_swapped: bool,
) {
    let old_cols: BTreeMap<&str, &crate::ir::ColumnDef> = from_e
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let retained_ck_filter = if to_e.check_constraints.is_empty() {
        String::new()
    } else {
        let names = to_e
            .check_constraints
            .iter()
            .map(|ck| format!("'{}'", bounded_pg_ident(&format!("{entity_name}_{}", ck.name), "ck")))
            .collect::<Vec<_>>()
            .join(", ");
        format!("\n          AND c.conname NOT IN ({names})")
    };
    let mut deferred_checks: Vec<&str> = Vec::new();
    for col in &to_e.columns {
        if let Some(old_col) = old_cols.get(col.name.as_str()) {
            if !is_shadow_swapped {
                if old_col.check.is_some() && col.check.is_none() {
                    writeln!(
                        sql,
                        "DO $$\nDECLARE\n    v_con text;\nBEGIN\n    FOR v_con IN\n        SELECT c.conname\n        FROM pg_catalog.pg_constraint c\n        JOIN pg_catalog.pg_attribute a\n          ON a.attrelid = c.conrelid\n         AND a.attname = '{}'\n         AND NOT a.attisdropped\n        WHERE c.conrelid = '{schema}.{entity_name}'::regclass\n          AND c.contype = 'c'\n          AND c.conkey = ARRAY[a.attnum]{retained_ck_filter}\n    LOOP\n        EXECUTE pg_catalog.format('ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT %I', v_con);\n    END LOOP;\nEND;\n$$;\n",
                        col.name
                    )
                    .unwrap();
                }
                if old_col.default != col.default {
                    match &col.default {
                        Some(def) => writeln!(
                            sql,
                            "ALTER TABLE {schema}.{entity_name} ALTER COLUMN {} SET DEFAULT {def};\n",
                            col.name
                        )
                        .unwrap(),
                        None => writeln!(
                            sql,
                            "ALTER TABLE {schema}.{entity_name} ALTER COLUMN {} DROP DEFAULT;\n",
                            col.name
                        )
                        .unwrap(),
                    }
                }
            }
            continue;
        }
        if new_sc_attrs.contains(col.name.as_str()) {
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
            if let Some(chk) = &col.check {
                deferred_checks.push(chk.as_str());
            }
        } else if let Some(def) = &col.default {
            // Note: unbacked NOT NULL columns without default, generated_virtual, or a
            // migration_staging sidecar are rejected as Breaking (`column_added_without_default_or_sidecar`,
            // Axiom A3) by `diff_entity_columns` before execution.
            writeln!(
                sql,
                "ALTER TABLE {schema}.{entity_name} ADD COLUMN IF NOT EXISTS {} {ty} NOT NULL DEFAULT {def};\n",
                col.name
            )
            .unwrap();
            if let Some(chk) = &col.check {
                deferred_checks.push(chk.as_str());
            }
        }
    }
    for chk in deferred_checks {
        writeln!(sql, "ALTER TABLE {schema}.{entity_name} ADD CHECK ({chk});\n").unwrap();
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

    emit_expand_existing_entity_ledger_and_indexes_sql(
        sql,
        schema,
        entity_name,
        from_e,
        to_e,
        is_shadow_swapped,
    );
}

fn emit_expand_existing_entity_ledger_and_indexes_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    from_e: &EntityDef,
    to_e: &EntityDef,
    is_shadow_swapped: bool,
) {
    match (&from_e.ledger, &to_e.ledger) {
        (None, Some(new_l)) => {
            emit_ledger_table(sql, schema, entity_name, new_l);
        }
        (Some(old_l), Some(new_l)) => {
            let old_parts: BTreeSet<&str> = old_l
                .partitions
                .iter()
                .map(|p| p.suffix.as_str())
                .collect();
            for p in &new_l.partitions {
                if !old_parts.contains(p.suffix.as_str()) {
                    let part_name = format!("{}_{}", new_l.table_name, p.suffix);
                    writeln!(
                        sql,
                        "DO $$\nDECLARE\n    v_parent regclass;\n    v_bound text;\n    v_expected text;\nBEGIN\n    IF pg_catalog.to_regclass('{schema}.{part_name}') IS NOT NULL THEN\n        SELECT i.inhparent::regclass, pg_catalog.pg_get_expr(c.relpartbound, c.oid)\n          INTO v_parent, v_bound\n        FROM pg_catalog.pg_class c\n        LEFT JOIN pg_catalog.pg_inherits i ON i.inhrelid = c.oid\n        WHERE c.oid = '{schema}.{part_name}'::regclass;\n        v_expected := pg_catalog.format('FOR VALUES FROM (%L) TO (%L)', '{}'::timestamptz, '{}'::timestamptz);\n        IF v_parent IS DISTINCT FROM '{schema}.{}'::regclass OR v_bound IS DISTINCT FROM v_expected THEN\n            RAISE EXCEPTION 'Conflicting retained ledger partition {schema}.{part_name}: parent=%, bound=%, expected=%', v_parent, v_bound, v_expected;\n        END IF;\n    END IF;\nEND;\n$$;\n\nSELECT runtime.ensure_ledger_partition(\n    '{schema}.{}'::regclass,\n    '{schema}',\n    '{part_name}',\n    '{}'::timestamptz,\n    '{}'::timestamptz\n);\n",
                        p.from, p.to, new_l.table_name, new_l.table_name, p.from, p.to
                    )
                    .unwrap();
                }
            }
        }
        _ => {}
    }

    if !is_shadow_swapped {
        emit_drop_removed_entity_constraints_sql(sql, schema, entity_name, from_e, to_e);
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
            for sc in &to_e.sidecars {
                match sc.convergence {
                    SidecarConvergence::ShadowSwap
                        if to_e.columns.iter().all(|c| c.name != sc.attribute) =>
                    {
                        let chk = sc
                            .check
                            .as_ref()
                            .map(|c| format!(" CHECK ({c})"))
                            .unwrap_or_default();
                        writeln!(
                            sql,
                            "ALTER TABLE {schema}.{entity_name} ADD COLUMN IF NOT EXISTS {} {} NOT NULL DEFAULT {}{chk};\n",
                            sc.attribute, sc.pg_type, sc.default
                        )
                        .unwrap();
                    }
                    SidecarConvergence::VerticalExtension => {
                        if !sc.live_in_base {
                            emit_live_sidecar_table(&mut sql, schema, entity_name, sc);
                        }
                        emit_vertical_extension_view_sql(&mut sql, schema, entity_name, sc);
                    }
                    _ => {}
                }
            }
            if let Some(ledger) = &to_e.ledger {
                emit_ledger_table(&mut sql, schema, entity_name, ledger);
            }
        }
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
        let is_shadow_swapped = new_sidecars
            .iter()
            .any(|(e, _, sc)| *e == entity_name.as_str() && sc.convergence == SidecarConvergence::ShadowSwap);
        emit_expand_existing_entity_sql(
            &mut sql,
            schema,
            entity_name,
            from_e,
            to_e,
            &new_sc_attrs,
            is_shadow_swapped,
        );
    }

    for (entity_name, to_e) in &new_entities {
        emit_entity_fks_and_indexes(&mut sql, schema, entity_name, to_e);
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

pub(crate) fn group_shadow_swap_sidecars<'a>(
    new_sidecars: &[(&'a str, &'a EntityDef, &'a SidecarDef)],
) -> BTreeMap<&'a str, (&'a EntityDef, Vec<&'a SidecarDef>)> {
    let mut grouped: BTreeMap<&'a str, (&'a EntityDef, Vec<&'a SidecarDef>)> = BTreeMap::new();
    for &(entity_name, entity, sc) in new_sidecars {
        if sc.convergence == SidecarConvergence::ShadowSwap {
            grouped
                .entry(entity_name)
                .or_insert_with(|| (entity, Vec::new()))
                .1
                .push(sc);
        }
    }
    grouped
}

pub(crate) fn collect_entity_base_columns(
    entity: &EntityDef,
    skip_attrs: &BTreeSet<&str>,
) -> Vec<String> {
    let mut cols = vec![
        "id".to_string(),
        "tenant_id".to_string(),
        "app_instance_id".to_string(),
        "public_id".to_string(),
    ];
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for c in &entity.columns {
        if !skip_attrs.contains(c.name.as_str()) && c.generated_virtual.is_none() {
            cols.push(c.name.clone());
            seen.insert(c.name.as_str());
        }
    }
    if entity.aggregate_head {
        cols.push("ledger_seq".to_string());
        cols.push("created_by".to_string());
        cols.push("created_at".to_string());
    }
    for sc in &entity.sidecars {
        if sc.convergence == SidecarConvergence::ShadowSwap
            && !skip_attrs.contains(sc.attribute.as_str())
            && !seen.contains(sc.attribute.as_str())
        {
            cols.push(sc.attribute.clone());
            seen.insert(sc.attribute.as_str());
        }
    }
    cols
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
    let shadow_entities: BTreeSet<&str> = new_sidecars
        .iter()
        .filter(|(_, _, sc)| sc.convergence == SidecarConvergence::ShadowSwap)
        .map(|(e, _, _)| *e)
        .collect();
    if !shadow_entities.is_empty() {
        writeln!(sql, "SET LOCAL lock_timeout = '2s';").unwrap();
        for entity_name in &shadow_entities {
            writeln!(
                sql,
                "LOCK TABLE {schema}.{entity_name} IN SHARE ROW EXCLUSIVE MODE;"
            )
            .unwrap();
        }
        writeln!(sql).unwrap();
    }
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

fn emit_shadow_swap_entity_sql(
    sql: &mut String,
    to_ir: &FormaIR,
    schema: &str,
    entity_name: &str,
    entity: &EntityDef,
    shadow_scs: &[&SidecarDef],
    short_sha: &str,
) {
    let next_tbl = bounded_pg_ident(&format!("{entity_name}__next_{short_sha}"), "nxt");
    let prev_tbl = bounded_pg_ident(&format!("{entity_name}__prev_{short_sha}"), "prv");
    let sc_attr_set: BTreeSet<&str> = shadow_scs.iter().map(|s| s.attribute.as_str()).collect();
    let base_cols = collect_entity_base_columns(entity, &sc_attr_set);

    let mut col_defs = vec![
        "    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL".to_string(),
        "    tenant_id uuid NOT NULL".to_string(),
        "    app_instance_id uuid NOT NULL".to_string(),
        "    public_id uuid NOT NULL DEFAULT pg_catalog.uuidv7()".to_string(),
    ];
    for c in &entity.columns {
        if sc_attr_set.contains(c.name.as_str()) {
            continue;
        }
        let ty = c.resolved_pg_type().expect("validated column type");
        if let Some(expr) = &c.generated_virtual {
            let chk = c
                .check
                .as_ref()
                .map(|k| format!(" CHECK ({k})"))
                .unwrap_or_default();
            col_defs.push(format!(
                "    {} {ty} GENERATED ALWAYS AS ({expr}) VIRTUAL NOT NULL{chk}",
                c.name
            ));
        } else {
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
    if entity.aggregate_head {
        col_defs.push("    ledger_seq bigint NOT NULL DEFAULT 0".to_string());
        col_defs.push("    created_by uuid NOT NULL".to_string());
        col_defs.push(
            "    created_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp()".to_string(),
        );
    }
    let col_names: BTreeSet<&str> = entity.columns.iter().map(|c| c.name.as_str()).collect();
    for sc in &entity.sidecars {
        if sc.convergence == SidecarConvergence::ShadowSwap
            && !sc_attr_set.contains(sc.attribute.as_str())
            && !col_names.contains(sc.attribute.as_str())
        {
            let check_clause = sc
                .check
                .as_ref()
                .map(|c| format!(" CHECK ({c})"))
                .unwrap_or_default();
            col_defs.push(format!(
                "    {} {} NOT NULL DEFAULT {}{check_clause}",
                sc.attribute, sc.pg_type, sc.default
            ));
        }
    }
    for sc in shadow_scs {
        let check_clause = sc
            .check
            .as_ref()
            .map(|c| format!(" CHECK ({c})"))
            .unwrap_or_default();
        col_defs.push(format!(
            "    {} {} NOT NULL DEFAULT {}{check_clause}",
            sc.attribute, sc.pg_type, sc.default
        ));
    }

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

    let mut insert_col_list = base_cols.clone();
    let mut select_col_list: Vec<String> = base_cols.iter().map(|c| format!("b.{c}")).collect();
    let mut join_clauses = String::new();
    for (i, sc) in shadow_scs.iter().enumerate() {
        let alias = format!("s{i}");
        let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
        insert_col_list.push(sc.attribute.clone());
        select_col_list.push(format!("{alias}.{}", sc.attribute));
        writeln!(
            join_clauses,
            "INNER JOIN {sidecar_tbl} {alias}\n    ON {alias}.tenant_id = b.tenant_id\n   AND {alias}.app_instance_id = b.app_instance_id\n   AND {alias}.id = b.id"
        )
        .unwrap();
    }

    writeln!(
        sql,
        "CREATE TABLE {schema}.{next_tbl} (\n{}\n);\n",
        col_defs.join(",\n")
    )
    .unwrap();

    writeln!(
        sql,
        "SET LOCAL lock_timeout = '2s';\nLOCK TABLE {schema}.{entity_name} IN SHARE ROW EXCLUSIVE MODE;\n\nINSERT INTO {schema}.{next_tbl} ({})\nOVERRIDING SYSTEM VALUE\nSELECT {}\nFROM {schema}.{entity_name} b\n{};\n",
        insert_col_list.join(", "),
        select_col_list.join(", "),
        join_clauses.trim_end()
    )
    .unwrap();

    writeln!(
        sql,
        "SELECT runtime.ensure_tenant_instance_rls('{schema}.{next_tbl}'::regclass, '{entity_name}_tenant_instance_isolation');\n"
    )
    .unwrap();
    emit_entity_table_grants(sql, schema, &next_tbl, entity);

    for idx in &entity.indexes {
        let idx_name = bounded_pg_ident(&idx.name, "idx");
        let prev_idx = bounded_pg_ident(&format!("{idx_name}__prev_{short_sha}"), "pi");
        writeln!(sql, "ALTER INDEX IF EXISTS {schema}.{idx_name} RENAME TO {prev_idx};").unwrap();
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

    emit_shadow_swap_post_rename_sql(sql, to_ir, schema, entity_name, entity);
}

fn emit_shadow_swap_post_rename_sql(
    sql: &mut String,
    to_ir: &FormaIR,
    schema: &str,
    entity_name: &str,
    entity: &EntityDef,
) {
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

    writeln!(
        sql,
        "\nDO $$\nDECLARE\n    v_max_id bigint;\nBEGIN\n    SELECT pg_catalog.max(id) INTO v_max_id FROM {schema}.{entity_name};\n    PERFORM pg_catalog.setval(\n        pg_catalog.pg_get_serial_sequence('{schema}.{entity_name}', 'id'),\n        COALESCE(v_max_id, 1),\n        v_max_id IS NOT NULL\n    );\nEND;\n$$;\n"
    )
    .unwrap();

    for (idx, fk) in entity.foreign_keys.iter().enumerate() {
        let constraint = fk_constraint_name(entity_name, fk, idx);
        let cols = fk.columns.join(", ");
        let ref_cols = fk.references_columns.join(", ");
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
    for (idx, fk) in entity.temporal_foreign_keys.iter().enumerate() {
        let constraint = temporal_fk_constraint_name(entity_name, &fk.references_entity, idx);
        let cols = fk.columns.join(", ");
        let ref_cols = fk.references_columns.join(", ");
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

    emit_rebind_incoming_fks(sql, to_ir, schema, entity_name);
}

pub(crate) fn emit_vertical_extension_view_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    sc: &SidecarDef,
) {
    let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
    writeln!(
        sql,
        "CREATE OR REPLACE VIEW {schema}.v_{entity_name}_{attr}\nWITH (security_invoker = true) AS\nSELECT b.*, COALESCE(s.{attr}, {def}) AS {attr}\nFROM {schema}.{entity_name} b\nLEFT JOIN {sidecar_tbl} s\n    ON s.tenant_id = b.tenant_id\n   AND s.app_instance_id = b.app_instance_id\n   AND s.id = b.id;\n\nGRANT SELECT ON TABLE {schema}.v_{entity_name}_{attr} TO pgaaf_gateway_role, pgaaf_direct_operator;\n",
        attr = sc.attribute,
        def = sc.default
    )
    .unwrap();
}

pub(crate) fn emit_rebind_vertical_extension_view_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    sc: &SidecarDef,
) {
    let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
    let def_escaped = escape_sql_literal(&sc.default);
    writeln!(
        sql,
        "DO $$\nBEGIN\n    IF pg_catalog.to_regclass('{sidecar_tbl}') IS NOT NULL THEN\n        DROP VIEW IF EXISTS {schema}.v_{entity_name}_{attr};\n        EXECUTE 'CREATE VIEW {schema}.v_{entity_name}_{attr} WITH (security_invoker = true) AS SELECT b.*, COALESCE(s.{attr}, {def_escaped}) AS {attr} FROM {schema}.{entity_name} b LEFT JOIN {sidecar_tbl} s ON s.tenant_id = b.tenant_id AND s.app_instance_id = b.app_instance_id AND s.id = b.id';\n        GRANT SELECT ON TABLE {schema}.v_{entity_name}_{attr} TO pgaaf_gateway_role, pgaaf_direct_operator;\n    END IF;\nEND;\n$$;\n",
        attr = sc.attribute
    )
    .unwrap();
}

pub(crate) fn sql_references_ident(sql: &str, ident: &str) -> bool {
    if ident.is_empty() {
        return false;
    }
    let bytes = sql.as_bytes();
    let is_ident_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0;
    while let Some(rel) = sql[start..].find(ident) {
        let pos = start + rel;
        let end = pos + ident.len();
        let before_ok = pos == 0 || !is_ident_byte(bytes[pos - 1]);
        let after_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

fn emit_converge_cutover_sql(
    from_ir: &FormaIR,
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

    // 1. Run ShadowSwap cutovers first so canonical table OIDs are final before creating/rebinding views
    let grouped_shadow = group_shadow_swap_sidecars(new_sidecars);
    for (entity_name, (entity, shadow_scs)) in &grouped_shadow {
        emit_shadow_swap_entity_sql(
            &mut sql,
            to_ir,
            schema,
            entity_name,
            entity,
            shadow_scs,
            short_sha,
        );
    }

    // 2. Create newly added VerticalExtension views against final canonical tables
    let mut emitted_ve: BTreeSet<(&str, &str)> = BTreeSet::new();
    for (entity_name, _, sc) in new_sidecars {
        if sc.convergence == SidecarConvergence::VerticalExtension {
            emit_vertical_extension_view_sql(&mut sql, schema, entity_name, sc);
            emitted_ve.insert((*entity_name, sc.attribute.as_str()));
        }
    }

    // 3. Rebind any pre-existing VerticalExtension views on shadow-swapped entities.
    // Drop dependent from_ir queries/views first so DROP VIEW never hits 2BP01; Unit 04 recreates all views/queries.
    let mut rebind_views: Vec<(&str, &SidecarDef, String)> = Vec::new();
    for entity_name in grouped_shadow.keys() {
        let Some(entity) = to_ir.entities.get(*entity_name) else {
            continue;
        };
        for sc in &entity.sidecars {
            if sc.convergence == SidecarConvergence::VerticalExtension
                && !emitted_ve.contains(&(*entity_name, sc.attribute.as_str()))
            {
                rebind_views.push((*entity_name, sc, format!("v_{entity_name}_{}", sc.attribute)));
            }
        }
    }
    if !rebind_views.is_empty() {
        let mut drop_views: BTreeSet<&str> = from_ir
            .views
            .iter()
            .filter(|(_, v)| rebind_views.iter().any(|(_, _, vn)| sql_references_ident(&v.sql_body, vn)))
            .map(|(n, _)| n.as_str())
            .collect();
        loop {
            let mut added = false;
            for (v_name, v) in &from_ir.views {
                if !drop_views.contains(v_name.as_str())
                    && drop_views.iter().any(|dv| sql_references_ident(&v.sql_body, dv))
                {
                    drop_views.insert(v_name.as_str());
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
        for (q_name, q) in &from_ir.queries {
            let refs_rebind = rebind_views.iter().any(|(_, _, vn)| sql_references_ident(&q.sql_body, vn));
            let refs_drop = drop_views.iter().any(|dv| sql_references_ident(&q.sql_body, dv));
            if refs_rebind || refs_drop {
                let arg_types = format_arg_types(&q.params);
                writeln!(sql, "DROP FUNCTION IF EXISTS {schema}.{q_name}({arg_types});").unwrap();
            }
        }
        if !drop_views.is_empty() {
            let view_list = drop_views
                .iter()
                .map(|v| format!("{schema}.{v}"))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(sql, "DROP VIEW IF EXISTS {view_list};").unwrap();
        }
        for (entity_name, sc, _) in rebind_views {
            emit_rebind_vertical_extension_view_sql(&mut sql, schema, entity_name, sc);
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

fn emit_drop_table_fks_by_catalog(sql: &mut String, fq_table: &str) {
    writeln!(
        sql,
        "DO $$\nDECLARE\n    v_con text;\nBEGIN\n    IF pg_catalog.to_regclass('{fq_table}') IS NOT NULL THEN\n        FOR v_con IN\n            SELECT conname FROM pg_catalog.pg_constraint\n            WHERE conrelid = '{fq_table}'::regclass AND contype = 'f'\n        LOOP\n            EXECUTE pg_catalog.format('ALTER TABLE {fq_table} DROP CONSTRAINT %I', v_con);\n        END LOOP;\n    END IF;\nEND;\n$$;\n"
    )
    .unwrap();
}

pub(crate) fn emit_rebind_incoming_fks(sql: &mut String, ir: &FormaIR, schema: &str, target_entity: &str) {
    if let Some(entity) = ir.entities.get(target_entity) {
        // 1. Optional extensions of target_entity (resolve existing FK via pg_constraint so >63-byte PG names are always dropped)
        for ext in &entity.extensions {
            let ext_tbl = format!("{schema}.{}", ext.table_name);
            let fk_name = bounded_pg_ident(
                &format!("{}_tenant_id_app_instance_id_id_fkey", ext.table_name),
                "fk",
            );
            emit_drop_table_fks_by_catalog(sql, &ext_tbl);
            writeln!(
                sql,
                "ALTER TABLE {ext_tbl} ADD CONSTRAINT {fk_name}\n    FOREIGN KEY (tenant_id, app_instance_id, id)\n    REFERENCES {schema}.{target_entity} (tenant_id, app_instance_id, id)\n    ON DELETE RESTRICT;\n"
            )
            .unwrap();
        }
        // 2. Sidecars of target_entity (in migration_staging)
        for sc in &entity.sidecars {
            let sc_tbl = format!("migration_staging.{target_entity}__{}", sc.attribute);
            let fk_name = bounded_pg_ident(
                &format!("{target_entity}__{}_tenant_id_app_instance_id_id_fkey", sc.attribute),
                "fk",
            );
            emit_drop_table_fks_by_catalog(sql, &sc_tbl);
            writeln!(
                sql,
                "DO $$\nBEGIN\n    IF pg_catalog.to_regclass('{sc_tbl}') IS NOT NULL THEN\n        ALTER TABLE {sc_tbl} ADD CONSTRAINT {fk_name}\n            FOREIGN KEY (tenant_id, app_instance_id, id)\n            REFERENCES {schema}.{target_entity} (tenant_id, app_instance_id, id)\n            ON DELETE RESTRICT;\n    END IF;\nEND;\n$$;\n"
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
                let col_refs: Vec<&str> = fk.columns.iter().map(String::as_str).collect();
                let ref_col_refs: Vec<&str> = fk.references_columns.iter().map(String::as_str).collect();
                emit_drop_fk_by_catalog_def(sql, schema, other_name, target_entity, &col_refs, &ref_col_refs, true);
                let cols = fk.columns.join(", ");
                let ref_cols = fk.references_columns.join(", ");
                let on_delete = fk
                    .on_delete
                    .as_deref()
                    .map(|a| a.trim().to_ascii_uppercase())
                    .unwrap_or_else(|| "RESTRICT".to_string());
                write!(
                    sql,
                    "ALTER TABLE {schema}.{other_name} ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols})\n    REFERENCES {schema}.{target_entity} (tenant_id, app_instance_id, {ref_cols})\n    ON DELETE {on_delete}"
                )
                .unwrap();
                if let Some(on_update) = &fk.on_update {
                    write!(sql, "\n    ON UPDATE {}", on_update.trim().to_ascii_uppercase()).unwrap();
                }
                writeln!(sql, ";\n").unwrap();
            }
        }
        for (idx, fk) in other_e.temporal_foreign_keys.iter().enumerate() {
            if fk.references_entity == target_entity {
                let constraint =
                    temporal_fk_constraint_name(other_name, &fk.references_entity, idx);
                let mut col_refs: Vec<&str> = fk.columns.iter().map(String::as_str).collect();
                col_refs.push(fk.range_column.as_str());
                let mut ref_col_refs: Vec<&str> = fk.references_columns.iter().map(String::as_str).collect();
                ref_col_refs.push(fk.references_range_column.as_str());
                emit_drop_fk_by_catalog_def(sql, schema, other_name, target_entity, &col_refs, &ref_col_refs, true);
                let cols = fk.columns.join(", ");
                let ref_cols = fk.references_columns.join(", ");
                write!(
                    sql,
                    "ALTER TABLE {schema}.{other_name} ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols}, PERIOD {})\n    REFERENCES {schema}.{target_entity} (tenant_id, app_instance_id, {ref_cols}, PERIOD {})",
                    fk.range_column, fk.references_range_column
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
        }
    }
}

pub(crate) fn emit_drop_incoming_fks(sql: &mut String, ir: &FormaIR, schema: &str, target_entity: &str) {
    if let Some(entity) = ir.entities.get(target_entity) {
        for ext in &entity.extensions {
            let ext_tbl = format!("{schema}.{}", ext.table_name);
            emit_drop_table_fks_by_catalog(sql, &ext_tbl);
        }
        for sc in &entity.sidecars {
            let sc_tbl = format!("migration_staging.{target_entity}__{}", sc.attribute);
            emit_drop_table_fks_by_catalog(sql, &sc_tbl);
        }
    }
    for (other_name, other_e) in &ir.entities {
        if other_name == target_entity {
            continue;
        }
        for fk in &other_e.foreign_keys {
            if fk.references_entity == target_entity {
                let col_refs: Vec<&str> = fk.columns.iter().map(String::as_str).collect();
                let ref_col_refs: Vec<&str> = fk.references_columns.iter().map(String::as_str).collect();
                emit_drop_fk_by_catalog_def(sql, schema, other_name, target_entity, &col_refs, &ref_col_refs, true);
            }
        }
        for fk in &other_e.temporal_foreign_keys {
            if fk.references_entity == target_entity {
                let mut col_refs: Vec<&str> = fk.columns.iter().map(String::as_str).collect();
                col_refs.push(fk.range_column.as_str());
                let mut ref_col_refs: Vec<&str> = fk.references_columns.iter().map(String::as_str).collect();
                ref_col_refs.push(fk.references_range_column.as_str());
                emit_drop_fk_by_catalog_def(sql, schema, other_name, target_entity, &col_refs, &ref_col_refs, true);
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

    // 1. Re-emit views in topological dependency order (rebinds OIDs after any ShadowSwap)
    for (view_name, view) in topo_sort_views(&to_ir.views) {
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

pub(crate) fn emit_upsert_contract_metadata_and_facets(sql: &mut String, ir: &FormaIR) {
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
            "DELETE FROM runtime.contract_task_bindings\nWHERE command_proc_oid = (SELECT proc_oid FROM runtime.contract_metadata WHERE contract_id = '{schema}.{cmd_name}')\n  AND command_proc_oid <> '{schema}.{cmd_name}({arg_types})'::regprocedure;\n\nINSERT INTO runtime.contract_metadata (\n    contract_id, proc_oid, primitive_kind, summary, required_roles,\n    surface_visibility, mcp_tier, idempotent, read_only, resource_key_columns, min_schema_minor\n) VALUES (\n    '{schema}.{cmd_name}', '{schema}.{cmd_name}({arg_types})'::regprocedure, 'command', '{summary}', {roles_arr},\n    {surf_arr}, '{}'::runtime.mcp_tier, {}, false, '{{}}'::text[], 0\n) ON CONFLICT (contract_id) DO UPDATE SET\n    proc_oid = EXCLUDED.proc_oid,\n    primitive_kind = EXCLUDED.primitive_kind,\n    summary = EXCLUDED.summary,\n    required_roles = EXCLUDED.required_roles,\n    surface_visibility = EXCLUDED.surface_visibility,\n    mcp_tier = EXCLUDED.mcp_tier,\n    idempotent = EXCLUDED.idempotent,\n    read_only = EXCLUDED.read_only,\n    resource_key_columns = EXCLUDED.resource_key_columns,\n    min_schema_minor = EXCLUDED.min_schema_minor;\n",
            cmd.mcp_tier, cmd.idempotent
        )
        .unwrap();
        if let Some(ev_name) = &cmd.task_event {
            writeln!(
                sql,
                "INSERT INTO runtime.contract_task_bindings (command_proc_oid, event_proc_oid)\nVALUES ('{schema}.{cmd_name}({arg_types})'::regprocedure, '{schema}.event_{ev_name}()'::regprocedure)\nON CONFLICT (command_proc_oid) DO UPDATE SET event_proc_oid = EXCLUDED.event_proc_oid;\n"
            )
            .unwrap();
        } else {
            writeln!(
                sql,
                "DELETE FROM runtime.contract_task_bindings WHERE command_proc_oid = '{schema}.{cmd_name}({arg_types})'::regprocedure;\n"
            )
            .unwrap();
        }
    }

    emit_contract_type_facets_sql(sql, ir);
}

pub(crate) fn emit_prune_removed_contracts(sql: &mut String, old_ir: &FormaIR, new_ir: &FormaIR) {
    let schema = &new_ir.package.schema;
    for (cmd_name, cmd) in &old_ir.commands {
        let old_arg_types = format_arg_types(&cmd.params);
        match new_ir.commands.get(cmd_name) {
            None => {
                writeln!(
                    sql,
                    "DELETE FROM runtime.contract_task_bindings WHERE command_proc_oid = (SELECT proc_oid FROM runtime.contract_metadata WHERE contract_id = '{schema}.{cmd_name}');\nDELETE FROM runtime.contract_metadata WHERE contract_id = '{schema}.{cmd_name}';\nDROP FUNCTION IF EXISTS {schema}.{cmd_name}({old_arg_types});\n"
                )
                .unwrap();
            }
            Some(new_cmd) if format_arg_types(&new_cmd.params) != old_arg_types => {
                writeln!(
                    sql,
                    "DELETE FROM runtime.contract_task_bindings WHERE command_proc_oid = pg_catalog.to_regprocedure('{schema}.{cmd_name}({old_arg_types})');\nDROP FUNCTION IF EXISTS {schema}.{cmd_name}({old_arg_types});\n"
                )
                .unwrap();
            }
            _ => {}
        }
    }
    for (q_name, q) in &old_ir.queries {
        let old_arg_types = format_arg_types(&q.params);
        match new_ir.queries.get(q_name) {
            None => {
                writeln!(
                    sql,
                    "DELETE FROM runtime.contract_metadata WHERE contract_id = '{schema}.{q_name}';\nDROP FUNCTION IF EXISTS {schema}.{q_name}({old_arg_types});\n"
                )
                .unwrap();
            }
            Some(new_q) if format_arg_types(&new_q.params) != old_arg_types => {
                writeln!(
                    sql,
                    "DROP FUNCTION IF EXISTS {schema}.{q_name}({old_arg_types});\n"
                )
                .unwrap();
            }
            _ => {}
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
    for dom_name in old_ir.domains.keys().filter(|n| !new_ir.domains.contains_key(*n)) {
        writeln!(sql, "DELETE FROM runtime.contract_type_facets WHERE type_schema = '{schema}' AND type_name = '{dom_name}';\n").unwrap();
    }
    for enum_name in old_ir.enums.keys().filter(|n| !new_ir.enums.contains_key(*n)) {
        writeln!(sql, "DELETE FROM runtime.contract_type_facets WHERE type_schema = '{schema}' AND type_name = '{enum_name}';\n").unwrap();
    }
}

fn emit_contract_sql(
    schema: &str,
    new_sidecars: &[(&str, &EntityDef, &SidecarDef)],
    short_sha: &str,
) -> Option<String> {
    let grouped = group_shadow_swap_sidecars(new_sidecars);
    if grouped.is_empty() {
        return None;
    }
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Contract Unit: Drop staging sidecars and __prev_{short_sha} shadow tables after rollback window\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();
    for (entity_name, (_, shadow_scs)) in grouped {
        for sc in shadow_scs {
            let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
            writeln!(sql, "DROP TABLE IF EXISTS {sidecar_tbl};").unwrap();
        }
        let prev_tbl = bounded_pg_ident(&format!("{entity_name}__prev_{short_sha}"), "prv");
        writeln!(sql, "DROP TABLE IF EXISTS {schema}.{prev_tbl};\n").unwrap();
    }
    writeln!(sql, "RESET ROLE;").unwrap();
    Some(sql)
}

