use sha2::{Digest, Sha256};

pub(crate) fn format_command_params_sig(params: &[crate::ir::ParamDef]) -> String {
    params
        .iter()
        .map(|p| {
            let ty = p.resolved_pg_type().expect("validated param type");
            match &p.default {
                Some(def) => format!("    p_{} {ty} DEFAULT {def}", p.name),
                None => format!("    p_{} {ty}", p.name),
            }
        })
        .collect::<Vec<_>>()
        .join(",\n")
}

pub(crate) fn format_param_as_text(p: &crate::ir::ParamDef) -> String {
    let ty = p.resolved_pg_type().expect("validated param type");
    if ty.trim().eq_ignore_ascii_case("text") {
        format!("p_{}", p.name)
    } else {
        format!("p_{}::text", p.name)
    }
}

pub(crate) fn format_request_hash_expr(schema: &str, name: &str, params: &[&crate::ir::ParamDef]) -> String {
    if params.is_empty() {
        format!("'{schema}.{name}'::text")
    } else {
        params
            .iter()
            .map(|p| format_param_as_text(p))
            .collect::<Vec<_>>()
            .join(" || ':' || ")
    }
}

pub(crate) fn format_domain_event_notify(
    schema: &str,
    task_event: Option<&str>,
    public_id_expr: &str,
) -> String {
    match task_event {
        Some(ev) => format!(
            "\n    PERFORM pg_catalog.pg_notify(\n        'pgaaf_domain_event',\n        pg_catalog.jsonb_build_object(\n            'tenant_id', v_tenant_id,\n            'app_instance_id', v_app_instance_id,\n            'contract_id', '{schema}.event_{ev}',\n            'public_id', {public_id_expr},\n            'outbox_seq', v_outbox_seq,\n            'commit_tli', v_commit_tli,\n            'commit_lsn', v_commit_lsn::text\n        )::text\n    );\n"
        ),
        None => String::new(),
    }
}

pub(crate) fn format_ledger_payload_jsonb(params: &[&crate::ir::ParamDef]) -> String {
    let mut args = vec!["'actor', v_principal_id".to_string()];
    for p in params {
        let ty = p.resolved_pg_type().expect("validated param type");
        if ty.trim().eq_ignore_ascii_case("tstzrange")
            || ty.trim().eq_ignore_ascii_case("runtime.bounded_tstzrange")
        {
            args.push(format!("'{}', p_{}::text", p.name, p.name));
        } else if ty.trim().eq_ignore_ascii_case("runtime.sha256_bytes") {
            args.push(format!(
                "'{}', pg_catalog.encode(p_{}, 'hex')",
                p.name, p.name
            ));
        } else {
            args.push(format!("'{}', p_{}", p.name, p.name));
        }
    }
    format!("pg_catalog.jsonb_build_object({})", args.join(", "))
}


pub(crate) fn format_arg_types(params: &[crate::ir::ParamDef]) -> String {
    params
        .iter()
        .map(|p| p.resolved_pg_type().expect("validated param type"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn format_pg_text_array(items: &[String]) -> String {
    if items.is_empty() {
        return "'{}'::text[]".to_string();
    }
    let inner = items
        .iter()
        .map(|s| format!("'{}'", escape_sql_literal(s)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("ARRAY[{inner}]::text[]")
}

pub(crate) fn format_pg_surface_kind_array(items: &[String]) -> String {
    if items.is_empty() {
        return "'{}'::runtime.surface_kind[]".to_string();
    }
    let inner = items
        .iter()
        .map(|s| format!("'{}'", escape_sql_literal(s)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("ARRAY[{inner}]::runtime.surface_kind[]")
}

pub(crate) fn escape_sql_literal(s: &str) -> String {
    s.replace('\'', "''")
}

pub fn bounded_pg_ident(raw: &str, tag: &str) -> String {
    if raw.len() <= 63 {
        return raw.to_string();
    }
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    let digest = format!("{:x}", hasher.finalize());
    let hash8 = &digest[..8];
    let suffix = format!("_{hash8}_{tag}");
    let max_prefix = 63 - suffix.len();
    let prefix: String = raw.chars().take(max_prefix).collect();
    format!("{prefix}{suffix}")
}

/// Builds a deterministic PG `<= 63`-byte temporal FK constraint name, appending an 8-hex-char
/// SHA-256 suffix when the natural name exceeds `NAMEDATALEN - 1` so long table names cannot collide.
pub fn temporal_fk_constraint_name(entity_name: &str, references_entity: &str, idx: usize) -> String {
    let raw = if idx == 0 {
        format!("{entity_name}__{references_entity}_period_fk")
    } else {
        format!("{entity_name}__{references_entity}_period_fk_{idx}")
    };
    if raw.len() <= 63 {
        return raw;
    }
    let mut hasher = Sha256::new();
    hasher.update(entity_name.as_bytes());
    hasher.update(b"::");
    hasher.update(references_entity.as_bytes());
    hasher.update(b"::");
    hasher.update(idx.to_string().as_bytes());
    let digest = format!("{:x}", hasher.finalize());
    let hash8 = &digest[..8];
    let suffix = format!("_{hash8}_pfk");
    let max_prefix = 63 - suffix.len();
    let prefix: String = raw.chars().take(max_prefix).collect();
    format!("{prefix}{suffix}")
}
