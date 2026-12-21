use crate::ir::{
    CommandDef, CommandKind, DomainDef, EntityDef, EnumDef, ExtensionMutationMode, FormaError,
    FormaTypeRef, ParamDef,
};
use crate::ir_schema::{is_bare_pg_type, validate_ascii_pattern_msg, validate_ident_msg};
use std::collections::BTreeSet;

pub(crate) fn validate_entity_columns(name: &str, entity: &EntityDef) -> Result<(), FormaError> {
    for col in &entity.columns {
        validate_ident(&col.name, "column")?;
        if col.nullable {
            return Err(FormaError::Validation(format!(
                "Axiom A3 forbids nullable column `{name}.{}`",
                col.name
            )));
        }
        let _ = col.resolved_type_ref()?;
        if let Some(pg_type) = &col.pg_type {
            validate_pg_type(pg_type, &format!("entity.{name}.{}.pg_type", col.name))?;
        }
        if let Some(domain_ref) = &col.domain {
            validate_domain_ref(domain_ref, &format!("entity.{name}.{}.domain", col.name))?;
        }
        if let Some(enum_ref) = &col.enum_ref {
            validate_domain_ref(enum_ref, &format!("entity.{name}.{}.enum", col.name))?;
        }
    }
    Ok(())
}

pub(crate) fn validate_entity_temporal_key(
    name: &str,
    entity: &EntityDef,
) -> Result<(), FormaError> {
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
        if !entity.columns.iter().any(|col| col.name == *kcol) {
            return Err(FormaError::Validation(format!(
                "entity `{name}` temporal_key key column `{kcol}` does not exist"
            )));
        }
    }
    validate_ident(&tk.range_column, "temporal_key.range_column")?;
    if !entity.columns.iter().any(|col| col.name == tk.range_column) {
        return Err(FormaError::Validation(format!(
            "entity `{name}` temporal_key range column `{}` does not exist",
            tk.range_column
        )));
    }
    Ok(())
}

pub(crate) fn validate_entity_check_constraints(
    name: &str,
    entity: &EntityDef,
) -> Result<(), FormaError> {
    let mut seen = BTreeSet::new();
    for ck in &entity.check_constraints {
        validate_ident(&ck.name, "check_constraints.name")?;
        if !seen.insert(ck.name.clone()) {
            return Err(FormaError::Validation(format!(
                "entity `{name}` declares duplicate check_constraints name `{}`",
                ck.name
            )));
        }
        if ck.expr.trim().is_empty() {
            return Err(FormaError::Validation(format!(
                "entity `{name}` check constraint `{}` requires a non-empty expr",
                ck.name
            )));
        }
        let ctx = format!("entity.{name}.check.{}", ck.name);
        let violations = crate::linter::lint_check_expr(&ctx, &ck.expr);
        if let Some(first) = violations.first() {
            return Err(FormaError::Validation(format!(
                "entity `{name}` check constraint `{}` failed 3VL lint: {}",
                ck.name, first.detail
            )));
        }
    }
    Ok(())
}

pub(crate) fn validate_domain_def(name: &str, domain: &DomainDef) -> Result<(), FormaError> {
    if !domain.is_structured() {
        return Err(FormaError::Validation(format!(
            "domain `{name}` must declare at least one structured constraint"
        )));
    }
    validate_structured_domain_def(name, domain)
}

fn validate_structured_domain_def(name: &str, domain: &DomainDef) -> Result<(), FormaError> {
    let base = domain.base.as_deref().unwrap_or("text").trim();
    match base {
        "text" => {
            if domain.int_range.is_some() {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` with base `text` cannot declare `int_range`"
                )));
            }
            if !domain.trim
                && domain.min_len.is_none()
                && domain.max_len.is_none()
                && domain.ascii_pattern.is_none()
            {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` with base `text` requires at least one of trim, min_len, max_len, or ascii_pattern"
                )));
            }
            if let (Some(min), Some(max)) = (domain.min_len, domain.max_len)
                && min > max
            {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` min_len ({min}) exceeds max_len ({max})"
                )));
            }
            if let Some(pat) = &domain.ascii_pattern {
                validate_ascii_pattern(pat, &format!("domain.{name}.ascii_pattern"))?;
            }
            Ok(())
        }
        "smallint" | "integer" | "bigint" => {
            if domain.trim
                || domain.min_len.is_some()
                || domain.max_len.is_some()
                || domain.ascii_pattern.is_some()
            {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` with integer base `{base}` cannot declare string constraints"
                )));
            }
            let Some([min, max]) = domain.int_range else {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` with integer base `{base}` requires `int_range = [min, max]`"
                )));
            };
            if min > max {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` int_range min ({min}) exceeds max ({max})"
                )));
            }
            let (type_min, type_max) = match base {
                "smallint" => (i64::from(i16::MIN), i64::from(i16::MAX)),
                "integer" => (i64::from(i32::MIN), i64::from(i32::MAX)),
                _ => (i64::MIN, i64::MAX),
            };
            if min < type_min || max > type_max {
                return Err(FormaError::Validation(format!(
                    "domain `{name}` int_range [{min}, {max}] exceeds `{base}` bounds [{type_min}, {type_max}]"
                )));
            }
            Ok(())
        }
        other => Err(FormaError::Validation(format!(
            "domain `{name}` has unsupported structured base `{other}`; expected text|smallint|integer|bigint"
        ))),
    }
}

pub(crate) fn validate_enum_def(name: &str, enum_def: &EnumDef) -> Result<(), FormaError> {
    if enum_def.labels.is_empty() {
        return Err(FormaError::Validation(format!(
            "enum `{name}` must declare at least one label"
        )));
    }
    let mut seen = BTreeSet::new();
    for label in &enum_def.labels {
        validate_ident(label, &format!("enum.{name}.labels"))?;
        if !seen.insert(label.as_str()) {
            return Err(FormaError::Validation(format!(
                "enum `{name}` contains duplicate label `{label}`"
            )));
        }
    }
    Ok(())
}

pub(crate) fn validate_entity_extensions(name: &str, entity: &EntityDef) -> Result<(), FormaError> {
    let mut seen_tables = BTreeSet::new();
    let mut seen_cols = BTreeSet::new();
    for ext in &entity.extensions {
        validate_ident(&ext.table_name, &format!("entity.{name}.extensions.table_name"))?;
        validate_ident(&ext.column_name, &format!("entity.{name}.extensions.column_name"))?;
        if !seen_tables.insert(ext.table_name.as_str()) {
            return Err(FormaError::Validation(format!(
                "entity `{name}` declares duplicate extension table `{}`",
                ext.table_name
            )));
        }
        if !seen_cols.insert(ext.column_name.as_str())
            || entity.columns.iter().any(|c| c.name == ext.column_name)
        {
            return Err(FormaError::Validation(format!(
                "entity `{name}` extension column `{}` collides with an existing column",
                ext.column_name
            )));
        }
        validate_type_ref(
            &ext.type_ref,
            &format!("entity.{name}.extensions.{}.type_ref", ext.table_name),
        )?;
    }
    Ok(())
}

fn validate_type_ref(tr: &FormaTypeRef, field: &str) -> Result<(), FormaError> {
    match tr {
        FormaTypeRef::Builtin(t) => validate_pg_type(t, field),
        FormaTypeRef::Domain(d) | FormaTypeRef::Enum(d) => validate_domain_ref(d, field),
    }
}

pub(crate) fn validate_param_type(p: &ParamDef, field: &str) -> Result<(), FormaError> {
    let tr = p.resolved_type_ref()?;
    validate_type_ref(&tr, &format!("{field}.pg_type"))
}

/// Hand-written portable ASCII regex validator (`0526 §7.4`, zero `regex` dependency in `pgaaf-forma`).
pub fn validate_ascii_pattern(pat: &str, field: &str) -> Result<(), FormaError> {
    validate_ascii_pattern_msg(pat, field).map_err(FormaError::Validation)
}

pub(crate) fn validate_entity_sidecars(name: &str, entity: &EntityDef) -> Result<(), FormaError> {
    for sc in &entity.sidecars {
        validate_ident(&sc.attribute, "sidecar.attribute")?;
        validate_pg_type(
            &sc.pg_type,
            &format!("sidecar.{name}__{}.pg_type", sc.attribute),
        )?;
    }
    Ok(())
}

pub(crate) fn validate_entity_ledger(entity: &EntityDef) -> Result<(), FormaError> {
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

pub(crate) fn validate_command_set_columns(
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

pub(crate) fn validate_ident(ident: &str, field: &str) -> Result<(), FormaError> {
    validate_ident_msg(ident, field).map_err(FormaError::Validation)
}

pub(crate) fn validate_pg_type(pg_type: &str, field: &str) -> Result<(), FormaError> {
    if !is_bare_pg_type(pg_type) {
        return Err(FormaError::Validation(format!(
            "invalid pg_type `{pg_type}` for {field}"
        )));
    }
    Ok(())
}

pub(crate) fn validate_domain_ref(domain_ref: &str, field: &str) -> Result<(), FormaError> {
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

pub(crate) fn validate_outbox_intent_type(intent: &str) -> Result<(), FormaError> {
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

pub(crate) fn validate_mcp_tier(tier: &str, name: &str) -> Result<(), FormaError> {
    if matches!(tier, "core" | "extended" | "hidden") {
        Ok(())
    } else {
        Err(FormaError::Validation(format!(
            "invalid mcp_tier `{tier}` on `{name}`; expected core|extended|hidden"
        )))
    }
}

pub(crate) fn validate_fk_action(action: &str, field: &str, entity: &str) -> Result<(), FormaError> {
    let norm = action.trim().to_ascii_uppercase();
    if norm == "NO ACTION" {
        Ok(())
    } else {
        Err(FormaError::Validation(format!(
            "entity `{entity}` temporal foreign key has unsupported PG 19 PERIOD `{field}` action `{action}`; only `NO ACTION` is supported"
        )))
    }
}

pub(crate) fn validate_standard_fk_action(
    action: &str,
    field: &str,
    entity: &str,
) -> Result<(), FormaError> {
    let norm = action.trim().to_ascii_uppercase();
    if matches!(norm.as_str(), "NO ACTION" | "RESTRICT") {
        Ok(())
    } else {
        Err(FormaError::Validation(format!(
            "entity `{entity}` foreign key has unsupported `{field}` action `{action}`; expected `NO ACTION` or `RESTRICT`"
        )))
    }
}

pub(crate) fn validate_entity_unique_constraints(
    name: &str,
    entity: &EntityDef,
) -> Result<(), FormaError> {
    for uc in &entity.unique_constraints {
        if uc.columns.is_empty() {
            return Err(FormaError::Validation(format!(
                "entity `{name}` unique_constraints requires at least one column"
            )));
        }
        if let Some(cname) = &uc.name {
            validate_ident(cname, "unique_constraints.name")?;
        }
        for col in &uc.columns {
            validate_ident(col, "unique_constraints.columns")?;
            if !entity.columns.iter().any(|c| c.name == *col) {
                return Err(FormaError::Validation(format!(
                    "entity `{name}` unique constraint column `{col}` not found on entity"
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_entity_indexes(name: &str, entity: &EntityDef) -> Result<(), FormaError> {
    let mut seen = BTreeSet::new();
    for idx in &entity.indexes {
        validate_ident(&idx.name, &format!("entity.{name}.indexes.name"))?;
        if !seen.insert(idx.name.as_str()) {
            return Err(FormaError::Validation(format!(
                "entity `{name}` declares duplicate index `{}`",
                idx.name
            )));
        }
        let method = idx.method.trim().to_ascii_lowercase();
        if !matches!(method.as_str(), "btree" | "gin" | "gist" | "hash") {
            return Err(FormaError::Validation(format!(
                "entity `{name}` index `{}` has unsupported method `{}`; expected btree|gin|gist|hash",
                idx.name, idx.method
            )));
        }
        if idx.expressions.is_empty() {
            return Err(FormaError::Validation(format!(
                "entity `{name}` index `{}` requires at least one expression",
                idx.name
            )));
        }
        for expr in &idx.expressions {
            let trimmed = expr.trim();
            if trimmed.is_empty()
                || trimmed.contains(';')
                || trimmed.contains("--")
                || trimmed.contains("/*")
                || trimmed.contains("$$")
            {
                return Err(FormaError::Validation(format!(
                    "entity `{name}` index `{}` has unsafe or empty expression `{expr}`",
                    idx.name
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_command_dag_guard(
    name: &str,
    cmd: &CommandDef,
    entity: &EntityDef,
) -> Result<(), FormaError> {
    let Some(dg) = &cmd.dag_guard else {
        return Ok(());
    };
    if !matches!(cmd.kind, CommandKind::CreateEntity | CommandKind::InsertTemporal) {
        return Err(FormaError::Validation(format!(
            "command `{name}` dag_guard is supported only on `create_entity` or `insert_temporal`"
        )));
    }
    validate_ident(&dg.source_column, "command.dag_guard.source_column")?;
    validate_ident(&dg.target_column, "command.dag_guard.target_column")?;
    if dg.source_column == dg.target_column {
        return Err(FormaError::Validation(format!(
            "command `{name}` dag_guard source_column and target_column must differ"
        )));
    }
    for col in [&dg.source_column, &dg.target_column] {
        let on_ent = entity.columns.iter().any(|c| c.name == *col);
        let on_cmd = cmd.params.iter().any(|p| {
            p.name == *col
                && p.resolved_pg_type()
                    .is_ok_and(|t| t.trim().eq_ignore_ascii_case("uuid"))
        });
        if !on_ent || !on_cmd {
            return Err(FormaError::Validation(format!(
                "command `{name}` dag_guard column `{col}` must be a `uuid` column on `{}` and param on `{name}`",
                cmd.entity
            )));
        }
    }
    if let Some(rel_col) = &dg.relation_column {
        validate_ident(rel_col, "command.dag_guard.relation_column")?;
        if !entity.columns.iter().any(|c| c.name == *rel_col)
            || !cmd.params.iter().any(|p| p.name == *rel_col)
        {
            return Err(FormaError::Validation(format!(
                "command `{name}` dag_guard relation_column `{rel_col}` must exist on entity `{}` and command `{name}`",
                cmd.entity
            )));
        }
        if dg.acyclic_relations.is_empty() {
            return Err(FormaError::Validation(format!(
                "command `{name}` dag_guard with relation_column requires non-empty acyclic_relations"
            )));
        }
        for rel in &dg.acyclic_relations {
            validate_ident(rel, "command.dag_guard.acyclic_relations")?;
        }
    }
    Ok(())
}

fn ext_mutation_param(cmd: &CommandDef) -> Option<&str> {
    match &cmd.extension_mutation {
        Some(em) => match &em.mode {
            ExtensionMutationMode::Upsert { param } => Some(param.as_str()),
            ExtensionMutationMode::Clear => None,
        },
        None => None,
    }
}

pub(crate) fn validate_generic_command(
    name: &str,
    cmd: &CommandDef,
    entity: &EntityDef,
) -> Result<(), FormaError> {
    let ext_param = ext_mutation_param(cmd);
    match cmd.kind {
        CommandKind::CreateWorkItem | CommandKind::AssignWorkItem | CommandKind::ReserveSlot => {
            Ok(())
        }
        CommandKind::CreateEntity => {
            ensure_idempotency_key_param(name, cmd)?;
            for p in &cmd.params {
                validate_ident(&p.name, "command.param")?;
                if p.name == "idempotency_key" || ext_param == Some(p.name.as_str()) {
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
                p.name == target_id_param
                    && p.resolved_pg_type()
                        .is_ok_and(|t| t.trim().eq_ignore_ascii_case("uuid"))
            });
            if !has_target_id {
                return Err(FormaError::Validation(format!(
                    "command `{name}` (update_entity) requires a `uuid` target id param named `{target_id_param}`"
                )));
            }
            let has_expected_seq = cmd.params.iter().any(|p| {
                p.name == "expected_ledger_seq"
                    && p.resolved_pg_type().is_ok_and(|t| {
                        matches!(t.trim().to_ascii_lowercase().as_str(), "bigint" | "int8")
                    })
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
                    || ext_param == Some(p.name.as_str())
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
                if p.name == "idempotency_key" || ext_param == Some(p.name.as_str()) {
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
