use crate::codegen_sql::helpers::{bounded_pg_ident, escape_sql_literal, format_arg_types, temporal_fk_constraint_name};
use crate::codegen_sql::routines::{
    emit_command_function, emit_projection_writer_function, emit_query_function,
};
use crate::ir::{EntityDef, FormaIR, IndexDef, QueryDef, SidecarConvergence, SidecarDef, ViewDef};
use crate::upgrade::{
    collect_entity_base_columns, emit_drop_incoming_fks, emit_prune_removed_contracts,
    emit_rebind_incoming_fks, emit_rebind_vertical_extension_view_sql,
    emit_upsert_contract_metadata_and_facets, fk_constraint_name, group_shadow_swap_sidecars,
    sql_references_ident, uq_constraint_name,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub(crate) fn emit_reconcile_removed_inline_checks_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    from_e: &EntityDef,
    to_e: &EntityDef,
    old_cols: &BTreeMap<&str, &crate::ir::ColumnDef>,
) {
    let has_removed_inline_check = to_e.columns.iter().any(|col| {
        old_cols
            .get(col.name.as_str())
            .is_some_and(|old_col| old_col.check.is_some() && col.check.is_none())
    });
    if !has_removed_inline_check {
        return;
    }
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
    writeln!(
        sql,
        "DO $$\nDECLARE\n    v_con text;\nBEGIN\n    FOR v_con IN\n        SELECT c.conname\n        FROM pg_catalog.pg_constraint c\n        WHERE c.conrelid = '{schema}.{entity_name}'::regclass\n          AND c.contype = 'c'{retained_ck_filter}\n    LOOP\n        EXECUTE pg_catalog.format('ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT %I', v_con);\n    END LOOP;\nEND;\n$$;\n"
    )
    .unwrap();
    let from_shadow_attrs: BTreeSet<&str> = from_e
        .sidecars
        .iter()
        .filter(|s| s.convergence == SidecarConvergence::ShadowSwap)
        .map(|s| s.attribute.as_str())
        .collect();
    let from_sidecars: BTreeSet<&str> = from_e
        .sidecars
        .iter()
        .map(|s| s.attribute.as_str())
        .collect();
    for col in &to_e.columns {
        let Some(chk) = &col.check else {
            continue;
        };
        let retained_existing = old_cols.contains_key(col.name.as_str());
        let contracted_without_add = from_shadow_attrs.contains(col.name.as_str())
            && col.default.is_none()
            && col.generated_virtual.is_none();
        if retained_existing || contracted_without_add {
            writeln!(sql, "ALTER TABLE {schema}.{entity_name} ADD CHECK ({chk});\n").unwrap();
        }
    }
    for sc in &to_e.sidecars {
        let Some(chk) = &sc.check else {
            continue;
        };
        let on_base = sc.live_in_base || sc.convergence == SidecarConvergence::ShadowSwap;
        if on_base && from_sidecars.contains(sc.attribute.as_str()) {
            writeln!(sql, "ALTER TABLE {schema}.{entity_name} ADD CHECK ({chk});\n").unwrap();
        }
    }
}

pub(crate) fn entity_added_base_column(from_e: &EntityDef, to_e: &EntityDef) -> bool {
    let from_cols: BTreeSet<&str> = from_e.columns.iter().map(|c| c.name.as_str()).collect();
    to_e.columns
        .iter()
        .any(|c| !from_cols.contains(c.name.as_str()))
}

pub(crate) fn topo_sort_queries<'a>(
    queries: &'a BTreeMap<String, QueryDef>,
) -> Vec<(&'a str, &'a QueryDef)> {
    let mut remaining: BTreeMap<&'a str, &'a QueryDef> =
        queries.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut ordered = Vec::with_capacity(remaining.len());
    while !remaining.is_empty() {
        let ready: Vec<&'a str> = remaining
            .iter()
            .filter(|(name, query)| {
                !remaining
                    .keys()
                    .any(|other| other != *name && sql_references_ident(&query.sql_body, other))
            })
            .map(|(n, _)| *n)
            .collect();
        if ready.is_empty() {
            ordered.extend(remaining);
            break;
        }
        for name in ready {
            if let Some(query) = remaining.remove(name) {
                ordered.push((name, query));
            }
        }
    }
    ordered
}

pub(crate) fn emit_refresh_vertical_extension_views_sql(
    sql: &mut String,
    from_ir: &FormaIR,
    to_ir: &FormaIR,
    schema: &str,
    grouped_shadow: &BTreeMap<&str, (&EntityDef, Vec<&SidecarDef>)>,
    emitted_ve: &BTreeSet<(&str, &str)>,
) {
    let mut rebind_views: Vec<(&str, &SidecarDef, String)> = Vec::new();
    for (entity_name, to_e) in &to_ir.entities {
        let needs_refresh = grouped_shadow.contains_key(entity_name.as_str())
            || from_ir
                .entities
                .get(entity_name)
                .is_some_and(|from_e| entity_added_base_column(from_e, to_e));
        if !needs_refresh {
            continue;
        }
        for sc in &to_e.sidecars {
            if sc.convergence == SidecarConvergence::VerticalExtension
                && !emitted_ve.contains(&(entity_name.as_str(), sc.attribute.as_str()))
            {
                rebind_views.push((entity_name.as_str(), sc, format!("v_{entity_name}_{}", sc.attribute)));
            }
        }
    }
    if rebind_views.is_empty() {
        return;
    }
    let rebind_names: Vec<&str> = rebind_views.iter().map(|(_, _, vn)| vn.as_str()).collect();
    let drop_views = close_dependent_views(&from_ir.views, &rebind_names, BTreeSet::new());
    let drop_queries = close_dependent_queries(&from_ir.queries, &rebind_names, &drop_views, BTreeSet::new());
    emit_drop_queries_reverse_topo(sql, schema, &from_ir.queries, &drop_queries);
    if !drop_views.is_empty() {
        let view_list = drop_views
            .iter()
            .map(|v| format!("{schema}.{v}"))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(sql, "DROP VIEW IF EXISTS {view_list};").unwrap();
    }
    for (entity_name, sc, _) in rebind_views {
        emit_rebind_vertical_extension_view_sql(sql, schema, entity_name, sc);
    }
}

fn close_dependent_views<'a>(
    views: &'a BTreeMap<String, ViewDef>,
    seed_idents: &[&str],
    mut drop_views: BTreeSet<&'a str>,
) -> BTreeSet<&'a str> {
    for (v_name, v) in views {
        if seed_idents.iter().any(|id| sql_references_ident(&v.sql_body, id)) {
            drop_views.insert(v_name.as_str());
        }
    }
    loop {
        let mut added = false;
        for (v_name, v) in views {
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
    drop_views
}

fn close_dependent_queries<'a>(
    queries: &'a BTreeMap<String, QueryDef>,
    seed_idents: &[&str],
    drop_views: &BTreeSet<&str>,
    mut drop_queries: BTreeSet<&'a str>,
) -> BTreeSet<&'a str> {
    for (q_name, q) in queries {
        let refs_seed = seed_idents.iter().any(|id| sql_references_ident(&q.sql_body, id));
        let refs_view = drop_views.iter().any(|dv| sql_references_ident(&q.sql_body, dv));
        if refs_seed || refs_view {
            drop_queries.insert(q_name.as_str());
        }
    }
    loop {
        let mut added = false;
        for (q_name, q) in queries {
            if !drop_queries.contains(q_name.as_str())
                && drop_queries.iter().any(|dq| sql_references_ident(&q.sql_body, dq))
            {
                drop_queries.insert(q_name.as_str());
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    drop_queries
}

fn emit_drop_queries_reverse_topo(
    sql: &mut String,
    schema: &str,
    queries: &BTreeMap<String, QueryDef>,
    drop_queries: &BTreeSet<&str>,
) {
    if drop_queries.is_empty() {
        return;
    }
    let ordered = topo_sort_queries(queries);
    for (q_name, q) in ordered.into_iter().rev() {
        if drop_queries.contains(q_name) {
            let arg_types = format_arg_types(&q.params);
            writeln!(sql, "DROP FUNCTION IF EXISTS {schema}.{q_name}({arg_types});").unwrap();
        }
    }
}

pub(crate) fn topo_sort_views<'a>(views: &'a BTreeMap<String, ViewDef>) -> Vec<(&'a str, &'a ViewDef)> {
    let mut remaining: BTreeMap<&'a str, &'a ViewDef> =
        views.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut ordered = Vec::with_capacity(remaining.len());
    while !remaining.is_empty() {
        let ready: Vec<&'a str> = remaining
            .iter()
            .filter(|(name, view)| {
                !remaining
                    .keys()
                    .any(|other| other != *name && sql_references_ident(&view.sql_body, other))
            })
            .map(|(n, _)| *n)
            .collect();
        if ready.is_empty() {
            ordered.extend(remaining);
            break;
        }
        for name in ready {
            if let Some(view) = remaining.remove(name) {
                ordered.push((name, view));
            }
        }
    }
    ordered
}

pub(crate) fn emit_rollback_v2_routines_views_sql(from_ir: &FormaIR, to_ir: &FormaIR) -> String {
    let schema = &from_ir.package.schema;
    let mut sql = String::new();
    writeln!(
        sql,
        "-- Rollback Unit 01: Prune v2-only Contracts, Routines, Views, and Dependent Modified Queries/Views\nSET LOCAL ROLE pgaaf_migration_owner;\n"
    )
    .unwrap();

    let expanded_entities: BTreeSet<&str> = to_ir
        .entities
        .iter()
        .filter(|(entity_name, to_e)| {
            from_ir
                .entities
                .get(*entity_name)
                .is_some_and(|from_e| entity_added_base_column(from_e, to_e))
        })
        .map(|(n, _)| n.as_str())
        .collect();

    // Collect pre-existing VerticalExtension view names on shadow-swapped or column-expanded entities
    // (Unit 01 drops them before Unit 02 drops v2 columns; Unit 03 rebinds them back to v1 tables).
    let mut rebound_ve_views: Vec<String> = Vec::new();
    for (entity_name, to_e) in &to_ir.entities {
        let Some(from_e) = from_ir.entities.get(entity_name) else {
            continue;
        };
        let old_sc: BTreeSet<&str> = from_e.sidecars.iter().map(|s| s.attribute.as_str()).collect();
        let swapped = to_e.sidecars.iter().any(|s| {
            s.convergence == SidecarConvergence::ShadowSwap && !old_sc.contains(s.attribute.as_str())
        });
        if swapped || expanded_entities.contains(entity_name.as_str()) {
            for sc in &from_e.sidecars {
                if sc.convergence == SidecarConvergence::VerticalExtension {
                    rebound_ve_views.push(format!("v_{entity_name}_{}", sc.attribute));
                }
            }
        }
    }

    // Collect views whose SQL body changed, that were added in `to_ir`, that use `*` over an expanded entity,
    // or that reference a rebound VE view, then close transitively over `to_ir.views`.
    let seed_views: BTreeSet<&str> = to_ir
        .views
        .iter()
        .filter(|(view_name, to_v)| {
            let body_changed_or_new = from_ir
                .views
                .get(*view_name)
                .map(|fv| fv.sql_body.trim() != to_v.sql_body.trim())
                .unwrap_or(true);
            let wildcard_expanded = to_v.sql_body.contains('*')
                && expanded_entities
                    .iter()
                    .any(|en| sql_references_ident(&to_v.sql_body, en));
            body_changed_or_new || wildcard_expanded
        })
        .map(|(n, _)| n.as_str())
        .collect();
    let ve_refs: Vec<&str> = rebound_ve_views.iter().map(String::as_str).collect();
    let drop_set = close_dependent_views(&to_ir.views, &ve_refs, seed_views);

    // Seed queries that must be dropped (v2-only, signature/return/default changes, or view dependents),
    // close transitively over query-to-query calls, and drop callers before callees BEFORE pruning contracts.
    let seed_queries: BTreeSet<&str> = to_ir
        .queries
        .iter()
        .filter(|(q_name, to_q)| {
            from_ir
                .queries
                .get(*q_name)
                .map(|fq| fq.params != to_q.params || fq.returns != to_q.returns)
                .unwrap_or(true)
        })
        .map(|(n, _)| n.as_str())
        .collect();
    let drop_queries = close_dependent_queries(&to_ir.queries, &ve_refs, &drop_set, seed_queries);
    emit_drop_queries_reverse_topo(&mut sql, schema, &to_ir.queries, &drop_queries);

    // Remove contracts added in `to_ir` that do not exist in `from_ir`, plus old overloads
    emit_prune_removed_contracts(&mut sql, to_ir, from_ir);

    // Drop commands whose parameter defaults changed (PG CREATE OR REPLACE rejects removing defaults)
    for (cmd_name, to_cmd) in &to_ir.commands {
        if let Some(from_cmd) = from_ir.commands.get(cmd_name)
            && from_cmd.params != to_cmd.params
        {
            let to_arg_types = format_arg_types(&to_cmd.params);
            writeln!(
                sql,
                "DELETE FROM runtime.contract_task_bindings WHERE command_proc_oid = pg_catalog.to_regprocedure('{schema}.{cmd_name}({to_arg_types})');\nDROP FUNCTION IF EXISTS {schema}.{cmd_name}({to_arg_types});"
            )
            .unwrap();
        }
    }
    if !drop_set.is_empty() {
        let view_list = drop_set
            .iter()
            .map(|v| format!("{schema}.{v}"))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(sql, "DROP VIEW IF EXISTS {view_list};").unwrap();
    }
    for vn in &rebound_ve_views {
        writeln!(sql, "DROP VIEW IF EXISTS {schema}.{vn};").unwrap();
    }

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}

fn emit_drop_prev_outgoing_fks_sql(sql: &mut String, schema: &str, prev_tbl: &str) {
    writeln!(
        sql,
        "DO $$\nDECLARE\n    v_con text;\nBEGIN\n    FOR v_con IN\n        SELECT conname FROM pg_catalog.pg_constraint\n        WHERE conrelid = '{schema}.{prev_tbl}'::regclass AND contype = 'f'\n    LOOP\n        EXECUTE pg_catalog.format('ALTER TABLE {schema}.{prev_tbl} DROP CONSTRAINT %I', v_con);\n    END LOOP;\nEND;\n$$;\n"
    )
    .unwrap();
}

fn emit_readd_entity_outgoing_fks_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    entity: &EntityDef,
) {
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
            "ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT IF EXISTS {constraint};\nALTER TABLE {schema}.{entity_name}\n    ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols})\n    REFERENCES {schema}.{} (tenant_id, app_instance_id, {ref_cols})\n    ON DELETE {on_delete}",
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
            "ALTER TABLE {schema}.{entity_name} DROP CONSTRAINT IF EXISTS {constraint};\nALTER TABLE {schema}.{entity_name}\n    ADD CONSTRAINT {constraint}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols}, PERIOD {})\n    REFERENCES {schema}.{} (tenant_id, app_instance_id, {ref_cols}, PERIOD {})",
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
}

fn emit_rollback_shadow_swap_reconcile_and_rename_sql(
    sql: &mut String,
    from_ir: &FormaIR,
    to_ir: &FormaIR,
    schema: &str,
    entity_name: &str,
    short_sha: &str,
) {
    let prev_tbl = bounded_pg_ident(&format!("{entity_name}__prev_{short_sha}"), "prv");
    let rb_tbl = bounded_pg_ident(&format!("{entity_name}__rb_{short_sha}"), "rbk");

    // Reconcile any post-upgrade writes from live v2 table into __prev before swapping back
    if let Some(from_e) = from_ir.entities.get(entity_name) {
        let from_cols = collect_entity_base_columns(from_e, &BTreeSet::new()).join(", ");
        writeln!(
            sql,
            "TRUNCATE TABLE {schema}.{prev_tbl};\nINSERT INTO {schema}.{prev_tbl} ({from_cols})\nOVERRIDING SYSTEM VALUE\nSELECT {from_cols}\nFROM {schema}.{entity_name};\nDO $$\nDECLARE\n    v_max_id bigint;\nBEGIN\n    SELECT pg_catalog.max(id) INTO v_max_id FROM {schema}.{prev_tbl};\n    PERFORM pg_catalog.setval(\n        pg_catalog.pg_get_serial_sequence('{schema}.{prev_tbl}', 'id'),\n        COALESCE(v_max_id, 1),\n        v_max_id IS NOT NULL\n    );\nEND;\n$$;\n"
        )
        .unwrap();
    }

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
            for sc in &e.sidecars {
                if sc.convergence == SidecarConvergence::VerticalExtension {
                    writeln!(
                        sql,
                        "DROP VIEW IF EXISTS {schema}.v_{entity_name}_{};\nDROP TABLE IF EXISTS migration_staging.{entity_name}__{};",
                        sc.attribute, sc.attribute
                    )
                    .unwrap();
                } else if sc.live_in_base {
                    writeln!(
                        sql,
                        "DROP TABLE IF EXISTS migration_staging.{entity_name}__{};",
                        sc.attribute
                    )
                    .unwrap();
                }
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
}

fn emit_restore_removed_entity_constraints_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    from_e: &EntityDef,
    to_e: &EntityDef,
    swapped_entities: &BTreeSet<&str>,
) {
    for ck in &from_e.check_constraints {
        if !to_e.check_constraints.contains(ck) {
            let cname = bounded_pg_ident(&format!("{entity_name}_{}", ck.name), "ck");
            writeln!(
                sql,
                "ALTER TABLE {schema}.{entity_name} ADD CONSTRAINT {cname} CHECK ({});",
                ck.expr
            )
            .unwrap();
        }
    }
    for uq in &from_e.unique_constraints {
        if !to_e.unique_constraints.contains(uq) {
            let uq_name = uq_constraint_name(entity_name, uq);
            let cols = uq.columns.join(", ");
            writeln!(
                sql,
                "ALTER TABLE {schema}.{entity_name} ADD CONSTRAINT {uq_name} UNIQUE (tenant_id, app_instance_id, {cols});"
            )
            .unwrap();
        }
    }
    for (idx, fk) in from_e.foreign_keys.iter().enumerate() {
        if to_e.foreign_keys.contains(fk)
            || swapped_entities.contains(fk.references_entity.as_str())
        {
            continue;
        }
        let fk_name = fk_constraint_name(entity_name, fk, idx);
        let cols = fk.columns.join(", ");
        let ref_cols = fk.references_columns.join(", ");
        let on_delete = fk
            .on_delete
            .as_deref()
            .map(|a| a.trim().to_ascii_uppercase())
            .unwrap_or_else(|| "RESTRICT".to_string());
        write!(
            sql,
            "ALTER TABLE {schema}.{entity_name}\n    ADD CONSTRAINT {fk_name}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols})\n    REFERENCES {schema}.{} (tenant_id, app_instance_id, {ref_cols})\n    ON DELETE {on_delete}",
            fk.references_entity
        )
        .unwrap();
        if let Some(on_update) = &fk.on_update {
            write!(sql, "\n    ON UPDATE {}", on_update.trim().to_ascii_uppercase()).unwrap();
        }
        writeln!(sql, ";").unwrap();
    }
    for (idx, fk) in from_e.temporal_foreign_keys.iter().enumerate() {
        if to_e.temporal_foreign_keys.contains(fk)
            || swapped_entities.contains(fk.references_entity.as_str())
        {
            continue;
        }
        let tfk_name = temporal_fk_constraint_name(entity_name, &fk.references_entity, idx);
        let cols = fk.columns.join(", ");
        let ref_cols = fk.references_columns.join(", ");
        write!(
            sql,
            "ALTER TABLE {schema}.{entity_name}\n    ADD CONSTRAINT {tfk_name}\n    FOREIGN KEY (tenant_id, app_instance_id, {cols}, PERIOD {})\n    REFERENCES {schema}.{} (tenant_id, app_instance_id, {ref_cols}, PERIOD {})",
            fk.range_column, fk.references_entity, fk.references_range_column
        )
        .unwrap();
        if let Some(on_delete) = &fk.on_delete {
            write!(sql, "\n    ON DELETE {}", on_delete.trim().to_ascii_uppercase()).unwrap();
        }
        if let Some(on_update) = &fk.on_update {
            write!(sql, "\n    ON UPDATE {}", on_update.trim().to_ascii_uppercase()).unwrap();
        }
        writeln!(sql, ";").unwrap();
    }
    let new_idx_names: BTreeSet<&str> = to_e.indexes.iter().map(|i| i.name.as_str()).collect();
    for idx in &from_e.indexes {
        if !new_idx_names.contains(idx.name.as_str()) {
            let idx_name = bounded_pg_ident(&idx.name, "idx");
            let method = idx.method.trim().to_ascii_lowercase();
            let exprs = idx.expressions.join(", ");
            writeln!(
                sql,
                "CREATE INDEX IF NOT EXISTS {idx_name} ON {schema}.{entity_name} USING {method} ({exprs});"
            )
            .unwrap();
        }
    }
}

fn emit_rollback_existing_entity_sql(
    sql: &mut String,
    schema: &str,
    entity_name: &str,
    from_e: &EntityDef,
    to_e: &EntityDef,
    swapped_entities: &BTreeSet<&str>,
) {
    let swapped = swapped_entities.contains(entity_name);
    let old_cols: BTreeMap<&str, &crate::ir::ColumnDef> = from_e
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let from_shadow_attrs: BTreeSet<&str> = from_e
        .sidecars
        .iter()
        .filter(|s| s.convergence == SidecarConvergence::ShadowSwap)
        .map(|s| s.attribute.as_str())
        .collect();
    let mut drop_generated: Vec<&str> = Vec::new();
    let mut drop_ordinary: Vec<&str> = Vec::new();
    for col in &to_e.columns {
        let Some(from_col) = old_cols.get(col.name.as_str()) else {
            // Preserve previously converged ShadowSwap sidecar columns contracted into `to_e.columns`.
            if from_shadow_attrs.contains(col.name.as_str()) {
                continue;
            }
            // Drop v2-only columns on both non-swapped and restored shadow-swapped tables
            // (Unit 01 adds ordinary defaulted and generated columns before __prev rename).
            if col.generated_virtual.is_some() {
                drop_generated.push(col.name.as_str());
            } else {
                drop_ordinary.push(col.name.as_str());
            }
            continue;
        };
        if !swapped {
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
    for col_name in drop_generated.into_iter().chain(drop_ordinary) {
        writeln!(
            sql,
            "ALTER TABLE {schema}.{entity_name} DROP COLUMN IF EXISTS {col_name};"
        )
        .unwrap();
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
        emit_restore_removed_entity_constraints_sql(
            sql,
            schema,
            entity_name,
            from_e,
            to_e,
            swapped_entities,
        );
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
    let swapped_map = group_shadow_swap_sidecars(new_sidecars);
    if !swapped_map.is_empty() {
        writeln!(sql, "SET LOCAL lock_timeout = '2s';").unwrap();
        // Phase A: lock all shadow-swapped tables, drop incoming FKs on canonical tables,
        // and drop outgoing FKs on retained __prev tables so multi-entity TRUNCATE cannot block on FKs.
        for entity_name in swapped_map.keys() {
            let prev_tbl = bounded_pg_ident(&format!("{entity_name}__prev_{short_sha}"), "prv");
            writeln!(sql, "LOCK TABLE {schema}.{entity_name} IN ACCESS EXCLUSIVE MODE;").unwrap();
            emit_drop_incoming_fks(&mut sql, to_ir, schema, entity_name);
            emit_drop_prev_outgoing_fks_sql(&mut sql, schema, &prev_tbl);
        }
        // Phase B: reconcile live post-upgrade rows into __prev and atomically swap back.
        for entity_name in swapped_map.keys() {
            emit_rollback_shadow_swap_reconcile_and_rename_sql(
                &mut sql,
                from_ir,
                to_ir,
                schema,
                entity_name,
                short_sha,
            );
        }
        // Phase C: restore outgoing FKs, rebind incoming FKs, and drop staging sidecars.
        for (entity_name, (_, shadow_scs)) in &swapped_map {
            if let Some(from_e) = from_ir.entities.get(*entity_name) {
                emit_readd_entity_outgoing_fks_sql(&mut sql, schema, entity_name, from_e);
            }
            emit_rebind_incoming_fks(&mut sql, from_ir, schema, entity_name);
            for sc in shadow_scs {
                let sidecar_tbl = format!("migration_staging.{entity_name}__{}", sc.attribute);
                writeln!(sql, "DROP TABLE IF EXISTS {sidecar_tbl};").unwrap();
            }
            writeln!(sql).unwrap();
        }
    }

    let swapped_entities: BTreeSet<&str> = swapped_map.keys().copied().collect();
    for (entity_name, to_e) in &to_ir.entities {
        let Some(from_e) = from_ir.entities.get(entity_name) else {
            continue;
        };
        emit_rollback_existing_entity_sql(
            &mut sql,
            schema,
            entity_name,
            from_e,
            to_e,
            &swapped_entities,
        );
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

    // Rebind any pre-existing VerticalExtension views on shadow-swapped or column-expanded entities
    // back to restored v1 canonical tables before recreating from_ir views/queries and before dropping __rb tables.
    let mut ve_rebind_entities: BTreeSet<&str> = shadow_swapped_entities
        .iter()
        .map(String::as_str)
        .collect();
    for (entity_name, from_e) in &from_ir.entities {
        if to_ir
            .entities
            .get(entity_name)
            .is_some_and(|to_e| entity_added_base_column(from_e, to_e))
        {
            ve_rebind_entities.insert(entity_name.as_str());
        }
    }
    for entity_name in ve_rebind_entities {
        let Some(from_e) = from_ir.entities.get(entity_name) else {
            continue;
        };
        for sc in &from_e.sidecars {
            if sc.convergence == SidecarConvergence::VerticalExtension {
                emit_rebind_vertical_extension_view_sql(&mut sql, schema, entity_name, sc);
            }
        }
    }

    for (view_name, view) in topo_sort_views(&from_ir.views) {
        let body = view.sql_body.trim().trim_end_matches(';');
        writeln!(
            sql,
            "CREATE OR REPLACE VIEW {schema}.{view_name}\nWITH (security_invoker = true) AS\n{body};\nGRANT SELECT ON TABLE {schema}.{view_name} TO pgaaf_gateway_role, pgaaf_direct_operator;\n"
        )
        .unwrap();
    }
    for (q_name, q) in topo_sort_queries(&from_ir.queries) {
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

    // Drop v2-only domains AFTER __rb tables and v2 routines/views are removed (avoids 2BP01)
    for name in to_ir.domains.keys() {
        if !from_ir.domains.contains_key(name) {
            writeln!(sql, "DROP DOMAIN IF EXISTS {schema}.{name};").unwrap();
        }
    }

    writeln!(sql, "RESET ROLE;").unwrap();
    sql
}
