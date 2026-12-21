use crate::codegen_sql::helpers::{bounded_pg_ident, escape_sql_literal, format_arg_types, temporal_fk_constraint_name};
use crate::codegen_sql::routines::{
    emit_command_function, emit_projection_writer_function, emit_query_function,
};
use crate::ir::{EntityDef, FormaIR, IndexDef, SidecarConvergence, SidecarDef};
use crate::upgrade::{
    collect_entity_base_columns, emit_drop_incoming_fks, emit_prune_removed_contracts,
    emit_rebind_incoming_fks, emit_upsert_contract_metadata_and_facets, fk_constraint_name,
    group_shadow_swap_sidecars, uq_constraint_name,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub(crate) fn emit_rollback_v2_routines_views_sql(from_ir: &FormaIR, to_ir: &FormaIR) -> String {
    let schema = &from_ir.package.schema;
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Rollback Unit 01: Prune v2-only Contracts, Routines, Views, and Dependent Modified Queries/Views\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();

    // Remove contracts added in `to_ir` that do not exist in `from_ir`, plus old overloads
    emit_prune_removed_contracts(&mut sql, to_ir, from_ir);

    // Drop modified queries and views before Unit 02 drops v2 columns/extensions/domains (avoids 2BP01)
    for (q_name, to_q) in &to_ir.queries {
        if let Some(from_q) = from_ir.queries.get(q_name)
            && from_q != to_q
        {
            let to_arg_types = format_arg_types(&to_q.params);
            writeln!(
                sql,
                "DROP FUNCTION IF EXISTS {schema}.{q_name}({to_arg_types});"
            )
            .unwrap();
        }
    }
    for (view_name, to_v) in &to_ir.views {
        if from_ir.views.get(view_name) != Some(to_v) {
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
    shadow_scs: &[&SidecarDef],
    short_sha: &str,
) {
    let prev_tbl = bounded_pg_ident(&format!("{entity_name}__prev_{short_sha}"), "prv");
    let rb_tbl = bounded_pg_ident(&format!("{entity_name}__rb_{short_sha}"), "rbk");
    writeln!(
        sql,
        "SET LOCAL lock_timeout = '2s';\nLOCK TABLE {schema}.{entity_name} IN ACCESS EXCLUSIVE MODE;"
    )
    .unwrap();

    // Reconcile any post-upgrade writes from live v2 table into __prev before swapping back
    if let Some(from_e) = from_ir.entities.get(entity_name) {
        let from_cols = collect_entity_base_columns(from_e, &BTreeSet::new()).join(", ");
        writeln!(
            sql,
            "TRUNCATE TABLE {schema}.{prev_tbl};\nINSERT INTO {schema}.{prev_tbl} ({from_cols})\nOVERRIDING SYSTEM VALUE\nSELECT {from_cols}\nFROM {schema}.{entity_name};\nDO $$\nDECLARE\n    v_max_id bigint;\nBEGIN\n    SELECT pg_catalog.max(id) INTO v_max_id FROM {schema}.{prev_tbl};\n    PERFORM pg_catalog.setval(\n        pg_catalog.pg_get_serial_sequence('{schema}.{prev_tbl}', 'id'),\n        COALESCE(v_max_id, 1),\n        v_max_id IS NOT NULL\n    );\nEND;\n$$;\n"
        )
        .unwrap();
    }

    emit_drop_incoming_fks(sql, to_ir, schema, entity_name);

    if let Some(to_e) = to_ir.entities.get(entity_name) {
        for idx in &to_e.indexes {
            let idx_name = bounded_pg_ident(&idx.name, "idx");
            let rb_idx = bounded_pg_ident(&format!("{idx_name}__rb_{short_sha}"), "ri");
            writeln!(
                sql,
                "ALTER INDEX IF EXISTS {schema}.{idx_name} RENAME TO {rb_idx};"
            )
            .unwrap();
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
    for sc in shadow_scs {
        let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
        writeln!(sql, "DROP TABLE IF EXISTS {sidecar_tbl};").unwrap();
    }
    writeln!(sql).unwrap();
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

fn emit_rollback_existing_entity_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    from_e: &EntityDef,
    to_e: &EntityDef,
    swapped: bool,
) {
    if !swapped {
        let old_cols: BTreeMap<&str, &crate::ir::ColumnDef> = from_e
            .columns
            .iter()
            .map(|c| (c.name.as_str(), c))
            .collect();
        for col in &to_e.columns {
            let Some(from_col) = old_cols.get(col.name.as_str()) else {
                writeln!(
                    sql,
                    "ALTER TABLE {schema}.{entity_name} DROP COLUMN IF EXISTS {};",
                    col.name
                )
                .unwrap();
                continue;
            };
            if from_col.check.is_some() && col.check.is_none() {
                let chk = from_col.check.as_deref().unwrap();
                writeln!(sql, "ALTER TABLE {schema}.{entity_name} ADD CHECK ({chk});").unwrap();
            }
            if from_col.default != col.default {
                match &from_col.default {
                    Some(old_def) => writeln!(
                        sql,
                        "ALTER TABLE {schema}.{entity_name} ALTER COLUMN {} SET DEFAULT {old_def};",
                        col.name
                    )
                    .unwrap(),
                    None => writeln!(
                        sql,
                        "ALTER TABLE {schema}.{entity_name} ALTER COLUMN {} DROP DEFAULT;",
                        col.name
                    )
                    .unwrap(),
                }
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
    if from_e.ledger.is_none()
        && let Some(new_l) = &to_e.ledger
    {
        writeln!(sql, "DROP TABLE IF EXISTS {schema}.{};", new_l.table_name).unwrap();
    }
    if !swapped {
        let old_idxs: BTreeMap<&str, &IndexDef> =
            from_e.indexes.iter().map(|i| (i.name.as_str(), i)).collect();
        for idx in &to_e.indexes {
            let idx_name = bounded_pg_ident(&idx.name, "idx");
            match old_idxs.get(idx.name.as_str()) {
                None => {
                    writeln!(sql, "DROP INDEX IF EXISTS {schema}.{idx_name};").unwrap();
                }
                Some(old_i) if *old_i != idx => {
                    let old_method = old_i.method.trim().to_ascii_lowercase();
                    let old_exprs = old_i.expressions.join(", ");
                    writeln!(
                        sql,
                        "DROP INDEX IF EXISTS {schema}.{idx_name};\nCREATE INDEX {idx_name} ON {schema}.{entity_name} USING {old_method} ({old_exprs});"
                    )
                    .unwrap();
                }
                _ => {}
            }
        }
    }
}

pub(crate) fn emit_rollback_cutover_and_tables_sql(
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
        if sc.convergence == SidecarConvergence::VerticalExtension {
            let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
            writeln!(
                sql,
                "DROP VIEW IF EXISTS {schema}.v_{entity_name}_{};\nDROP TABLE IF EXISTS {sidecar_tbl};\n",
                sc.attribute
            )
            .unwrap();
        }
    }
    for (entity_name, (_, shadow_scs)) in group_shadow_swap_sidecars(new_sidecars) {
        emit_rollback_shadow_swap_sql(
            &mut sql,
            from_ir,
            to_ir,
            schema,
            entity_name,
            &shadow_scs,
            short_sha,
        );
    }

    for (entity_name, to_e) in &to_ir.entities {
        let Some(from_e) = from_ir.entities.get(entity_name) else {
            continue;
        };
        let swapped = new_sidecars.iter().any(|(e, _, s)| {
            *e == entity_name.as_str() && s.convergence == SidecarConvergence::ShadowSwap
        });
        emit_rollback_existing_entity_sql(&mut sql, schema, entity_name, from_e, to_e, swapped);
    }

    emit_rollback_added_entities_and_domains_sql(&mut sql, from_ir, to_ir, schema);

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

pub(crate) fn emit_rollback_restore_from_contracts_sql(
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

    for dom_name in to_ir
        .domains
        .keys()
        .filter(|n| !from_ir.domains.contains_key(*n))
    {
        writeln!(
            sql,
            "DELETE FROM runtime.contract_type_facets WHERE type_schema = '{schema}' AND type_name = '{dom_name}';"
        )
        .unwrap();
    }
    for enum_name in to_ir
        .enums
        .keys()
        .filter(|n| !from_ir.enums.contains_key(*n))
    {
        writeln!(
            sql,
            "DELETE FROM runtime.contract_type_facets WHERE type_schema = '{schema}' AND type_name = '{enum_name}';"
        )
        .unwrap();
    }

    // Now that all views and BEGIN ATOMIC queries point back to restored v1 tables, drop __rb tables cleanly
    for entity_name in shadow_swapped_entities {
        let rb_tbl = bounded_pg_ident(&format!("{entity_name}__rb_{short_sha}"), "rbk");
        writeln!(sql, "DROP TABLE IF EXISTS {schema}.{rb_tbl};").unwrap();
    }

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}
