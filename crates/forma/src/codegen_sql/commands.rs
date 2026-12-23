use super::helpers::{
    escape_sql_literal, format_command_params_sig, format_domain_event_notify,
    format_ledger_payload_jsonb, format_param_as_text, format_pg_text_array,
    format_request_hash_expr,
};
use crate::ir::{CommandDef, DagGuardDef, EntityDef, ExtensionMutationMode, FormaIR};
use std::fmt::Write;

fn format_dag_guard_block(schema: &str, entity_name: &str, dg: Option<&DagGuardDef>) -> String {
    let Some(dg) = dg else {
        return String::new();
    };
    let src = &dg.source_column;
    let dst = &dg.target_column;
    let mut block = String::new();
    writeln!(
        block,
        "\n    IF p_{src} = p_{dst} THEN\n        RAISE EXCEPTION 'Self-referential edge forbidden on {schema}.{entity_name}'\n            USING ERRCODE = 'P0001';\n    END IF;"
    )
    .unwrap();
    if let Some(rel_col) = &dg.relation_column {
        let rel_arr = format_pg_text_array(&dg.acyclic_relations);
        writeln!(
            block,
            "\n    IF p_{rel_col}::text = ANY({rel_arr}) THEN\n        IF pg_catalog.current_setting('transaction_isolation') = 'repeatable read' THEN\n            RAISE EXCEPTION 'DAG cycle guard on {schema}.{entity_name} requires READ COMMITTED or SERIALIZABLE isolation (REPEATABLE READ snapshots can miss concurrent edges)'\n                USING ERRCODE = '0A000';\n        END IF;\n        PERFORM pg_catalog.pg_advisory_xact_lock(\n            pg_catalog.hashtextextended('{schema}.{entity_name}:' || v_tenant_id::text || ':' || v_app_instance_id::text, 0)\n        );\n        IF EXISTS (\n            WITH RECURSIVE walk(node_id) AS (\n                SELECT p_{dst}\n                UNION\n                SELECT e.{dst}\n                FROM {schema}.{entity_name} e\n                JOIN walk w ON e.{src} = w.node_id\n                WHERE e.tenant_id = v_tenant_id\n                  AND e.app_instance_id = v_app_instance_id\n                  AND e.{rel_col}::text = ANY({rel_arr})\n            )\n            SELECT 1 FROM walk WHERE node_id = p_{src}\n        ) THEN\n            RAISE EXCEPTION 'Directed cycle detected on {schema}.{entity_name}'\n                USING ERRCODE = 'P0001';\n        END IF;\n    END IF;"
        )
        .unwrap();
    } else {
        writeln!(
            block,
            "\n    IF pg_catalog.current_setting('transaction_isolation') = 'repeatable read' THEN\n        RAISE EXCEPTION 'DAG cycle guard on {schema}.{entity_name} requires READ COMMITTED or SERIALIZABLE isolation (REPEATABLE READ snapshots can miss concurrent edges)'\n            USING ERRCODE = '0A000';\n    END IF;\n    PERFORM pg_catalog.pg_advisory_xact_lock(\n        pg_catalog.hashtextextended('{schema}.{entity_name}:' || v_tenant_id::text || ':' || v_app_instance_id::text, 0)\n    );\n    IF EXISTS (\n        WITH RECURSIVE walk(node_id) AS (\n            SELECT p_{dst}\n            UNION\n            SELECT e.{dst}\n            FROM {schema}.{entity_name} e\n            JOIN walk w ON e.{src} = w.node_id\n            WHERE e.tenant_id = v_tenant_id\n              AND e.app_instance_id = v_app_instance_id\n        )\n        SELECT 1 FROM walk WHERE node_id = p_{src}\n    ) THEN\n        RAISE EXCEPTION 'Directed cycle detected on {schema}.{entity_name}'\n            USING ERRCODE = 'P0001';\n    END IF;"
        )
        .unwrap();
    }
    block
}

fn extension_upsert_param(cmd: &CommandDef) -> Option<&str> {
    match &cmd.extension_mutation {
        Some(em) => match &em.mode {
            ExtensionMutationMode::Upsert { param } => Some(param.as_str()),
            ExtensionMutationMode::Clear => None,
        },
        None => None,
    }
}

fn format_extension_mutation_block(
    ir: &FormaIR,
    schema: &str,
    cmd: &CommandDef,
) -> (bool, bool, bool, String) {
    let Some(em) = &cmd.extension_mutation else {
        return (false, false, false, String::new());
    };
    let parent_entity_name = em.parent_entity.as_deref().unwrap_or(&cmd.entity);
    let cross_entity = parent_entity_name != cmd.entity;
    let parent_entity = ir
        .entities
        .get(parent_entity_name)
        .expect("validated extension_mutation parent_entity");
    let ext = parent_entity
        .extensions
        .iter()
        .find(|e| e.table_name == em.extension)
        .expect("validated extension_mutation extension");

    let mut block = String::new();
    let target_id_var = if cross_entity {
        let pid_param = em
            .parent_id_param
            .as_deref()
            .expect("validated parent_id_param");
        writeln!(
            block,
            "\n    SELECT p.id\n      INTO v_ext_parent_id\n      FROM {schema}.{parent_entity_name} p\n     WHERE p.tenant_id = v_tenant_id\n       AND p.app_instance_id = v_app_instance_id\n       AND p.public_id = p_{pid_param};\n    IF NOT FOUND THEN\n        RAISE EXCEPTION '{parent_entity_name} % not found', p_{pid_param}\n            USING ERRCODE = 'P0002';\n    END IF;"
        )
        .unwrap();
        "v_ext_parent_id"
    } else {
        "v_internal_id"
    };

    let writes_row = match &em.mode {
        ExtensionMutationMode::Upsert { param } => {
            writeln!(
                block,
                "\n    INSERT INTO {schema}.{} (\n        tenant_id, app_instance_id, id, {}\n    ) VALUES (\n        v_tenant_id, v_app_instance_id, {target_id_var}, p_{param}\n    )\n    ON CONFLICT (tenant_id, app_instance_id, id)\n    DO UPDATE SET {} = EXCLUDED.{}\n    RETURNING pg_catalog.pg_column_size({})::bigint INTO v_extra_bytes;\n    v_row_bytes := v_row_bytes + COALESCE(v_extra_bytes, 0::bigint);\n",
                ext.table_name,
                ext.column_name,
                ext.column_name,
                ext.column_name,
                ext.table_name
            )
            .unwrap();
            true
        }
        ExtensionMutationMode::Clear => {
            writeln!(
                block,
                "\n    DELETE FROM {schema}.{}\n     WHERE tenant_id = v_tenant_id\n       AND app_instance_id = v_app_instance_id\n       AND id = {target_id_var};\n",
                ext.table_name
            )
            .unwrap();
            false
        }
    };

    (cross_entity, !cross_entity, writes_row, block)
}

pub(crate) fn emit_create_entity_function(
    sql: &mut String,
    ir: &FormaIR,
    schema: &str,
    name: &str,
    cmd: &CommandDef,
    entity: &EntityDef,
    arg_types: &str,
) {
    let entity_name = &cmd.entity;
    let params_sig = format_command_params_sig(&cmd.params);
    let non_idem: Vec<&crate::ir::ParamDef> = cmd
        .params
        .iter()
        .filter(|p| p.name != "idempotency_key")
        .collect();
    let hash_expr = format_request_hash_expr(schema, name, &non_idem);
    let ext_param = extension_upsert_param(cmd);
    let (needs_ext_parent_id, ext_needs_internal_id, ext_writes_row, ext_block) =
        format_extension_mutation_block(ir, schema, cmd);
    let needs_principal = entity.aggregate_head || entity.ledger.is_some();
    let needs_internal_id = entity.ledger.is_some() || ext_needs_internal_id;

    let mut declare_lines = vec![
        "    v_tenant_id uuid;".to_string(),
        "    v_app_instance_id uuid;".to_string(),
    ];
    if needs_principal {
        declare_lines.push("    v_principal_id uuid;".to_string());
    }
    declare_lines.extend([
        "    v_aggregate_key text;".to_string(),
        "    v_today date;".to_string(),
        "    v_request_sha256 bytea;".to_string(),
        "    v_receipt_digest text;".to_string(),
        "    v_attempt_id uuid;".to_string(),
        "    v_existing_hash bytea;".to_string(),
        "    v_existing_attempt_id uuid;".to_string(),
        "    v_existing_public_id uuid;".to_string(),
        "    v_existing_ledger_seq bigint;".to_string(),
        "    v_existing_detail jsonb;".to_string(),
    ]);
    if needs_internal_id {
        declare_lines.push("    v_internal_id bigint;".to_string());
    }
    if needs_ext_parent_id {
        declare_lines.push("    v_ext_parent_id bigint;".to_string());
    }
    declare_lines.extend([
        "    v_public_id uuid;".to_string(),
        "    v_detail jsonb;".to_string(),
        "    v_row_bytes bigint;".to_string(),
    ]);
    if ext_writes_row || entity.ledger.is_some() {
        declare_lines.push("    v_extra_bytes bigint;".to_string());
    }
    if entity.ledger.is_some() {
        declare_lines.push("    v_fact_payload jsonb;".to_string());
    }
    declare_lines.push("    v_commit_tli integer;".to_string());
    declare_lines.push("    v_commit_lsn pg_lsn;".to_string());
    if cmd.task_event.is_some() {
        declare_lines.push("    v_outbox_seq bigint;".to_string());
    }

    let principal_assign = if needs_principal {
        "\n    v_principal_id := pg_catalog.error_on_null(runtime.current_principal_id());"
    } else {
        ""
    };

    let init_ledger_seq: i64 = if entity.aggregate_head { 1 } else { 0 };

    let mut insert_cols = vec![
        "tenant_id".to_string(),
        "app_instance_id".to_string(),
        "public_id".to_string(),
    ];
    let mut insert_vals = vec![
        "v_tenant_id".to_string(),
        "v_app_instance_id".to_string(),
        "v_public_id".to_string(),
    ];
    for p in &non_idem {
        if !needs_ext_parent_id && ext_param == Some(p.name.as_str()) {
            continue;
        }
        insert_cols.push(p.name.clone());
        insert_vals.push(format!("p_{}", p.name));
    }
    for (col, expr) in &cmd.set_columns {
        if !insert_cols.iter().any(|c| c == col) {
            insert_cols.push(col.clone());
            insert_vals.push(expr.clone());
        }
    }
    if entity.aggregate_head {
        insert_cols.push("ledger_seq".to_string());
        insert_vals.push("1".to_string());
        insert_cols.push("created_by".to_string());
        insert_vals.push("v_principal_id".to_string());
    }

    let returning_clause = if needs_internal_id {
        format!(
            "\n    RETURNING id, pg_catalog.pg_column_size({entity_name})::bigint INTO v_internal_id, v_row_bytes;"
        )
    } else {
        format!(
            "\n    RETURNING pg_catalog.pg_column_size({entity_name})::bigint INTO v_row_bytes;"
        )
    };

    let ledger_block = if let Some(ledger) = &entity.ledger {
        let payload_expr = format_ledger_payload_jsonb(&non_idem);
        format!(
            "\n    v_fact_payload := COALESCE(\n        NULLIF(pg_catalog.current_setting('app.fact_payload_override', true), '')::jsonb,\n        {payload_expr}\n    );\n    PERFORM pg_catalog.set_config('app.fact_payload_override', '', true);\n    INSERT INTO {schema}.{} (\n        tenant_id, app_instance_id, {entity_name}_id, {entity_name}_public_id,\n        ledger_seq, event_type, payload\n    ) VALUES (\n        v_tenant_id, v_app_instance_id, v_internal_id, v_public_id,\n        1, '{entity_name}.{name}',\n        v_fact_payload::runtime.no_null_jsonb_object\n    )\n    RETURNING pg_catalog.pg_column_size({})::bigint INTO v_extra_bytes;\n    v_row_bytes := v_row_bytes + COALESCE(v_extra_bytes, 0::bigint);\n",
            ledger.table_name, ledger.table_name
        )
    } else {
        String::new()
    };

    let outbox_payload = if entity.aggregate_head {
        format!(
            "pg_catalog.jsonb_build_object('{entity_name}_id', v_public_id, 'public_id', v_public_id, 'ledger_seq', 1)"
        )
    } else {
        format!(
            "pg_catalog.jsonb_build_object('{entity_name}_id', v_public_id, 'public_id', v_public_id)"
        )
    };

    let domain_notify = format_domain_event_notify(schema, cmd.task_event.as_deref(), "v_public_id");
    let (outbox_contract_id, outbox_channel, outbox_returning) = match cmd.task_event.as_deref() {
        Some(ev) => (
            format!("{schema}.event_{ev}"),
            "pgaaf_domain_event",
            "\n    RETURNING outbox_seq INTO v_outbox_seq;",
        ),
        None => (String::new(), "", ";"),
    };
    let dag_guard_block = format_dag_guard_block(schema, entity_name, cmd.dag_guard.as_ref());
    let intent_type = escape_sql_literal(&cmd.outbox_intent_type);

    writeln!(
        sql,
        r#"CREATE OR REPLACE FUNCTION {schema}.{name}(
{params_sig}
)
RETURNS runtime.strict_command_receipt_v1
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
{declare_block}
BEGIN
    IF NOT runtime.is_trusted_pooled_session() THEN
        RAISE EXCEPTION 'Untrusted session cannot invoke {schema}.{name}'
            USING ERRCODE = '42501';
    END IF;

    v_tenant_id := pg_catalog.error_on_null(runtime.current_tenant_id());
    v_app_instance_id := pg_catalog.error_on_null(runtime.current_app_instance_id());{principal_assign}
    v_aggregate_key := '{schema}.{entity_name}:{name}';
    v_today := (pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date;
    v_request_sha256 := pg_catalog.sha256(
        pg_catalog.convert_to({hash_expr}, 'UTF8')
    );
    v_receipt_digest := pg_catalog.encode(v_request_sha256, 'base64url');

    -- 7-day rolling partition window probe (0508 §6.5, 0516 q1, 0526 §7.2)
    SELECT ci.request_sha256, ci.public_id, ci.ledger_seq, ci.detail::jsonb
      INTO v_existing_hash, v_existing_public_id, v_existing_ledger_seq, v_existing_detail
      FROM runtime.command_idempotency ci
     WHERE ci.tenant_id = v_tenant_id
       AND ci.app_instance_id = v_app_instance_id
       AND ci.aggregate_key = v_aggregate_key
       AND ci.idempotency_key = p_idempotency_key
       AND ci.bucket_day >= v_today - 7
     ORDER BY ci.bucket_day DESC
     LIMIT 1;

    IF FOUND THEN
        IF v_existing_hash <> v_request_sha256 THEN
            RAISE EXCEPTION 'Idempotency key reused with conflicting payload'
                USING ERRCODE = 'P0010';
        END IF;
        RETURN ROW(
            v_existing_public_id,
            v_existing_ledger_seq,
            true,
            v_existing_detail::runtime.no_null_jsonb_object
        )::runtime.command_receipt_v1;
    END IF;

    v_attempt_id := pg_catalog.uuidv7();
    v_public_id := pg_catalog.uuidv7();
    v_detail := pg_catalog.jsonb_build_object(
        'receipt_digest', v_receipt_digest,
        'entity', '{entity_name}'
    );

    INSERT INTO runtime.command_idempotency (
        tenant_id, app_instance_id, aggregate_key, idempotency_key,
        bucket_day, request_sha256, attempt_id, public_id, ledger_seq, detail
    ) VALUES (
        v_tenant_id, v_app_instance_id, v_aggregate_key, p_idempotency_key,
        v_today, v_request_sha256, v_attempt_id, v_public_id, {init_ledger_seq}, v_detail
    )
    ON CONFLICT (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)
    DO SELECT FOR UPDATE
    RETURNING request_sha256, attempt_id, public_id, ledger_seq, detail::jsonb
    INTO v_existing_hash, v_existing_attempt_id, v_existing_public_id, v_existing_ledger_seq, v_existing_detail;

    IF v_existing_hash <> v_request_sha256 THEN
        RAISE EXCEPTION 'Idempotency key reused with conflicting payload'
            USING ERRCODE = 'P0010';
    END IF;

    IF v_existing_attempt_id <> v_attempt_id THEN
        RETURN ROW(
            v_existing_public_id,
            v_existing_ledger_seq,
            true,
            v_existing_detail::runtime.no_null_jsonb_object
        )::runtime.command_receipt_v1;
    END IF;{dag_guard_block}

    INSERT INTO {schema}.{entity_name} (
        {insert_cols}
    ) VALUES (
        {insert_vals}
    ){returning_clause}
{ext_block}{ledger_block}
    PERFORM runtime.enforce_tenant_quota(1::bigint, v_row_bytes);

    SELECT c.timeline_id INTO v_commit_tli FROM pg_catalog.pg_control_checkpoint() c;
    v_commit_lsn := pg_catalog.pg_current_wal_lsn();

    INSERT INTO runtime.outbox (
        tenant_id, app_instance_id, aggregate_key, intent_type, ordering, payload_json,
        commit_tli, commit_lsn, contract_id, channel
    ) VALUES (
        v_tenant_id, v_app_instance_id, '{schema}.{entity_name}:' || v_public_id::text,
        '{intent_type}', '{}'::runtime.outbox_ordering,
        {outbox_payload},
        v_commit_tli, v_commit_lsn, '{outbox_contract_id}', '{outbox_channel}'
    ){outbox_returning}

    PERFORM pg_catalog.pg_notify('pgaaf_outbox_ready', v_tenant_id::text);{domain_notify}
    RETURN ROW(
        v_public_id,
        {init_ledger_seq}::bigint,
        false,
        v_detail::runtime.no_null_jsonb_object
    )::runtime.command_receipt_v1;
END;
$$;

REVOKE ALL ON FUNCTION {schema}.{name}({arg_types}) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION {schema}.{name}({arg_types}) TO pgaaf_gateway_role;
"#,
        cmd.outbox_ordering,
        declare_block = declare_lines.join("\n"),
        insert_cols = insert_cols.join(", "),
        insert_vals = insert_vals.join(", "),
    )
    .unwrap();
}

pub(crate) fn emit_update_entity_function(
    sql: &mut String,
    ir: &FormaIR,
    schema: &str,
    name: &str,
    cmd: &CommandDef,
    entity: &EntityDef,
    arg_types: &str,
) {
    let entity_name = &cmd.entity;
    let target_id_param = format!("{entity_name}_id");
    let params_sig = format_command_params_sig(&cmd.params);
    let non_idem: Vec<&crate::ir::ParamDef> = cmd
        .params
        .iter()
        .filter(|p| p.name != "idempotency_key")
        .collect();
    let ext_param = extension_upsert_param(cmd);
    let (needs_ext_parent_id, _ext_needs_internal_id, ext_writes_row, ext_block) =
        format_extension_mutation_block(ir, schema, cmd);
    let update_params: Vec<&crate::ir::ParamDef> = cmd
        .params
        .iter()
        .filter(|p| {
            p.name != "idempotency_key"
                && p.name != target_id_param
                && p.name != "expected_ledger_seq"
        })
        .collect();
    let hash_expr = format_request_hash_expr(schema, name, &non_idem);
    let has_ledger = entity.ledger.is_some();

    let mut declare_lines = vec![
        "    v_tenant_id uuid;".to_string(),
        "    v_app_instance_id uuid;".to_string(),
    ];
    if has_ledger {
        declare_lines.push("    v_principal_id uuid;".to_string());
    }
    declare_lines.extend([
        "    v_aggregate_key text;".to_string(),
        "    v_today date;".to_string(),
        "    v_request_sha256 bytea;".to_string(),
        "    v_receipt_digest text;".to_string(),
        "    v_attempt_id uuid;".to_string(),
        "    v_existing_hash bytea;".to_string(),
        "    v_existing_attempt_id uuid;".to_string(),
        "    v_existing_public_id uuid;".to_string(),
        "    v_existing_ledger_seq bigint;".to_string(),
        "    v_existing_detail jsonb;".to_string(),
        "    v_internal_id bigint;".to_string(),
        "    v_current_seq bigint;".to_string(),
        "    v_next_seq bigint;".to_string(),
        "    v_detail jsonb;".to_string(),
    ]);
    if needs_ext_parent_id {
        declare_lines.push("    v_ext_parent_id bigint;".to_string());
    }
    if ext_writes_row || has_ledger {
        declare_lines.push("    v_row_bytes bigint := 0;".to_string());
        declare_lines.push("    v_extra_bytes bigint := 0;".to_string());
    }
    if has_ledger {
        declare_lines.push("    v_fact_payload jsonb;".to_string());
    }
    declare_lines.push("    v_commit_tli integer;".to_string());
    declare_lines.push("    v_commit_lsn pg_lsn;".to_string());
    if cmd.task_event.is_some() {
        declare_lines.push("    v_outbox_seq bigint;".to_string());
    }

    let principal_assign = if has_ledger {
        "\n    v_principal_id := pg_catalog.error_on_null(runtime.current_principal_id());"
    } else {
        ""
    };

    let mut set_assignments = Vec::new();
    for p in &update_params {
        if !needs_ext_parent_id && ext_param == Some(p.name.as_str()) {
            continue;
        }
        set_assignments.push(format!("{} = p_{}", p.name, p.name));
    }
    for (col, expr) in &cmd.set_columns {
        if !update_params.iter().any(|p| p.name == *col) {
            set_assignments.push(format!("{col} = {expr}"));
        }
    }
    set_assignments.push("ledger_seq = v_next_seq".to_string());

    let ledger_block = if let Some(ledger) = &entity.ledger {
        let payload_expr = format_ledger_payload_jsonb(&update_params);
        format!(
            "\n    v_fact_payload := COALESCE(\n        NULLIF(pg_catalog.current_setting('app.fact_payload_override', true), '')::jsonb,\n        {payload_expr}\n    );\n    PERFORM pg_catalog.set_config('app.fact_payload_override', '', true);\n    INSERT INTO {schema}.{} (\n        tenant_id, app_instance_id, {entity_name}_id, {entity_name}_public_id,\n        ledger_seq, event_type, payload\n    ) VALUES (\n        v_tenant_id, v_app_instance_id, v_internal_id, p_{target_id_param},\n        v_next_seq, '{entity_name}.{name}',\n        v_fact_payload::runtime.no_null_jsonb_object\n    )\n    RETURNING pg_catalog.pg_column_size({})::bigint INTO v_extra_bytes;\n    v_row_bytes := v_row_bytes + COALESCE(v_extra_bytes, 0::bigint);\n    PERFORM runtime.enforce_tenant_quota(0::bigint, v_row_bytes);\n",
            ledger.table_name, ledger.table_name
        )
    } else if ext_writes_row {
        "\n    PERFORM runtime.enforce_tenant_quota(0::bigint, v_row_bytes);\n".to_string()
    } else {
        "\n    PERFORM runtime.enforce_tenant_quota(0::bigint, pg_catalog.pg_column_size(v_detail)::bigint);\n".to_string()
    };

    let domain_notify = format_domain_event_notify(
        schema,
        cmd.task_event.as_deref(),
        &format!("p_{target_id_param}"),
    );
    let (outbox_contract_id, outbox_channel, outbox_returning) = match cmd.task_event.as_deref() {
        Some(ev) => (
            format!("{schema}.event_{ev}"),
            "pgaaf_domain_event",
            "\n    RETURNING outbox_seq INTO v_outbox_seq;",
        ),
        None => (String::new(), "", ";"),
    };
    let intent_type = escape_sql_literal(&cmd.outbox_intent_type);

    writeln!(
        sql,
        r#"CREATE OR REPLACE FUNCTION {schema}.{name}(
{params_sig}
)
RETURNS runtime.strict_command_receipt_v1
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
{declare_block}
BEGIN
    IF NOT runtime.is_trusted_pooled_session() THEN
        RAISE EXCEPTION 'Untrusted session cannot invoke {schema}.{name}'
            USING ERRCODE = '42501';
    END IF;

    v_tenant_id := pg_catalog.error_on_null(runtime.current_tenant_id());
    v_app_instance_id := pg_catalog.error_on_null(runtime.current_app_instance_id());{principal_assign}
    v_aggregate_key := '{schema}.{entity_name}:' || p_{target_id_param}::text;
    v_today := (pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date;
    v_request_sha256 := pg_catalog.sha256(
        pg_catalog.convert_to({hash_expr}, 'UTF8')
    );
    v_receipt_digest := pg_catalog.encode(v_request_sha256, 'base64url');

    -- Step 1a: 7-day rolling partition window probe (0508 §6.5, 0516 q1, 0526 §7.2)
    SELECT ci.request_sha256, ci.public_id, ci.ledger_seq, ci.detail::jsonb
      INTO v_existing_hash, v_existing_public_id, v_existing_ledger_seq, v_existing_detail
      FROM runtime.command_idempotency ci
     WHERE ci.tenant_id = v_tenant_id
       AND ci.app_instance_id = v_app_instance_id
       AND ci.aggregate_key = v_aggregate_key
       AND ci.idempotency_key = p_idempotency_key
       AND ci.bucket_day >= v_today - 7
     ORDER BY ci.bucket_day DESC
     LIMIT 1;

    IF FOUND THEN
        IF v_existing_hash <> v_request_sha256 THEN
            RAISE EXCEPTION 'Idempotency key reused with conflicting payload'
                USING ERRCODE = 'P0010';
        END IF;
        RETURN ROW(
            v_existing_public_id,
            v_existing_ledger_seq,
            true,
            v_existing_detail::runtime.no_null_jsonb_object
        )::runtime.command_receipt_v1;
    END IF;

    -- Step 1b: Atomic same-day ON CONFLICT DO SELECT FOR UPDATE gate BEFORE precondition lock (0504 §6.2, 0526 §7.2)
    v_attempt_id := pg_catalog.uuidv7();
    v_next_seq := p_expected_ledger_seq + 1;
    v_detail := pg_catalog.jsonb_build_object(
        'receipt_digest', v_receipt_digest,
        'entity', '{entity_name}'
    );

    INSERT INTO runtime.command_idempotency (
        tenant_id, app_instance_id, aggregate_key, idempotency_key,
        bucket_day, request_sha256, attempt_id, public_id, ledger_seq, detail
    ) VALUES (
        v_tenant_id, v_app_instance_id, v_aggregate_key, p_idempotency_key,
        v_today, v_request_sha256, v_attempt_id, p_{target_id_param}, v_next_seq, v_detail
    )
    ON CONFLICT (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)
    DO SELECT FOR UPDATE
    RETURNING request_sha256, attempt_id, public_id, ledger_seq, detail::jsonb
    INTO v_existing_hash, v_existing_attempt_id, v_existing_public_id, v_existing_ledger_seq, v_existing_detail;

    IF v_existing_hash <> v_request_sha256 THEN
        RAISE EXCEPTION 'Idempotency key reused with conflicting payload'
            USING ERRCODE = 'P0010';
    END IF;

    IF v_existing_attempt_id <> v_attempt_id THEN
        RETURN ROW(
            v_existing_public_id,
            v_existing_ledger_seq,
            true,
            v_existing_detail::runtime.no_null_jsonb_object
        )::runtime.command_receipt_v1;
    END IF;

    -- Step 2: Canonical FOR UPDATE precondition lock (0504 §6.2)
    SELECT t.id, t.ledger_seq
      INTO v_internal_id, v_current_seq
      FROM {schema}.{entity_name} t
     WHERE t.tenant_id = v_tenant_id
       AND t.app_instance_id = v_app_instance_id
       AND t.public_id = p_{target_id_param}
     FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION '{entity_name} % not found', p_{target_id_param}
            USING ERRCODE = 'P0002';
    END IF;

    IF v_current_seq <> p_expected_ledger_seq THEN
        RAISE EXCEPTION 'Precondition conflict: expected ledger_seq %, found %', p_expected_ledger_seq, v_current_seq
            USING ERRCODE = 'P0009',
                  DETAIL = pg_catalog.jsonb_build_object(
                      'entity_key', v_aggregate_key,
                      'expected_ledger_seq', p_expected_ledger_seq,
                      'actual_ledger_seq', v_current_seq
                  )::text;
    END IF;

    -- Step 3: Mutate projection, apply extension mutation, append immutable fact
    UPDATE {schema}.{entity_name}
       SET {set_clause}
     WHERE tenant_id = v_tenant_id
       AND app_instance_id = v_app_instance_id
       AND id = v_internal_id;
{ext_block}{ledger_block}
    -- Step 4: Atomic outbox enqueue
    SELECT c.timeline_id INTO v_commit_tli FROM pg_catalog.pg_control_checkpoint() c;
    v_commit_lsn := pg_catalog.pg_current_wal_lsn();

    INSERT INTO runtime.outbox (
        tenant_id, app_instance_id, aggregate_key, intent_type, ordering, payload_json,
        commit_tli, commit_lsn, contract_id, channel
    ) VALUES (
        v_tenant_id, v_app_instance_id, v_aggregate_key,
        '{intent_type}', '{}'::runtime.outbox_ordering,
        pg_catalog.jsonb_build_object('{entity_name}_id', p_{target_id_param}, 'public_id', p_{target_id_param}, 'ledger_seq', v_next_seq),
        v_commit_tli, v_commit_lsn, '{outbox_contract_id}', '{outbox_channel}'
    ){outbox_returning}

    PERFORM pg_catalog.pg_notify('pgaaf_outbox_ready', v_tenant_id::text);{domain_notify}
    RETURN ROW(
        p_{target_id_param},
        v_next_seq,
        false,
        v_detail::runtime.no_null_jsonb_object
    )::runtime.command_receipt_v1;
END;
$$;

REVOKE ALL ON FUNCTION {schema}.{name}({arg_types}) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION {schema}.{name}({arg_types}) TO pgaaf_gateway_role;
"#,
        cmd.outbox_ordering,
        declare_block = declare_lines.join("\n"),
        set_clause = set_assignments.join(",\n           "),
    )
    .unwrap();
}

pub(crate) fn emit_insert_temporal_function(
    sql: &mut String,
    schema: &str,
    name: &str,
    cmd: &CommandDef,
    entity: &EntityDef,
    arg_types: &str,
) {
    let entity_name = &cmd.entity;
    let tk = entity
        .temporal_key
        .as_ref()
        .expect("validated temporal_key on insert_temporal entity");
    let params_sig = format_command_params_sig(&cmd.params);
    let non_idem: Vec<&crate::ir::ParamDef> = cmd
        .params
        .iter()
        .filter(|p| p.name != "idempotency_key")
        .collect();
    let hash_expr = format_request_hash_expr(schema, name, &non_idem);

    let key_param_parts: Vec<Option<String>> = tk
        .key_columns
        .iter()
        .map(|kcol| {
            non_idem
                .iter()
                .find(|p| p.name == *kcol)
                .map(|p| format_param_as_text(p))
        })
        .collect();
    let aggregate_key_expr = if key_param_parts.iter().all(Option::is_some) {
        let joined = key_param_parts
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" || ':' || ");
        format!("'{schema}.{entity_name}:' || {joined}")
    } else {
        format!("'{schema}.{entity_name}:{name}'")
    };

    let mut insert_cols = vec![
        "tenant_id".to_string(),
        "app_instance_id".to_string(),
        "public_id".to_string(),
    ];
    let mut insert_vals = vec![
        "v_tenant_id".to_string(),
        "v_app_instance_id".to_string(),
        "v_public_id".to_string(),
    ];
    for p in &non_idem {
        insert_cols.push(p.name.clone());
        insert_vals.push(format!("p_{}", p.name));
    }
    for (col, expr) in &cmd.set_columns {
        if !insert_cols.iter().any(|c| c == col) {
            insert_cols.push(col.clone());
            insert_vals.push(expr.clone());
        }
    }

    let domain_notify = format_domain_event_notify(schema, cmd.task_event.as_deref(), "v_public_id");
    let (outbox_contract_id, outbox_channel, outbox_returning, outbox_seq_decl) =
        match cmd.task_event.as_deref() {
            Some(ev) => (
                format!("{schema}.event_{ev}"),
                "pgaaf_domain_event",
                "\n    RETURNING outbox_seq INTO v_outbox_seq;",
                "\n    v_outbox_seq bigint;",
            ),
            None => (String::new(), "", ";", ""),
        };
    let dag_guard_block = format_dag_guard_block(schema, entity_name, cmd.dag_guard.as_ref());
    let intent_type = escape_sql_literal(&cmd.outbox_intent_type);

    writeln!(
        sql,
        r#"CREATE OR REPLACE FUNCTION {schema}.{name}(
{params_sig}
)
RETURNS runtime.strict_command_receipt_v1
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_tenant_id uuid;
    v_app_instance_id uuid;
    v_aggregate_key text;
    v_today date;
    v_request_sha256 bytea;
    v_receipt_digest text;
    v_attempt_id uuid;
    v_existing_hash bytea;
    v_existing_attempt_id uuid;
    v_existing_public_id uuid;
    v_existing_ledger_seq bigint;
    v_existing_detail jsonb;
    v_public_id uuid;
    v_detail jsonb;
    v_commit_tli integer;
    v_commit_lsn pg_lsn;{outbox_seq_decl}
BEGIN
    IF NOT runtime.is_trusted_pooled_session() THEN
        RAISE EXCEPTION 'Untrusted session cannot invoke {schema}.{name}'
            USING ERRCODE = '42501';
    END IF;

    v_tenant_id := pg_catalog.error_on_null(runtime.current_tenant_id());
    v_app_instance_id := pg_catalog.error_on_null(runtime.current_app_instance_id());
    v_aggregate_key := {aggregate_key_expr};
    v_today := (pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date;
    v_request_sha256 := pg_catalog.sha256(
        pg_catalog.convert_to({hash_expr}, 'UTF8')
    );
    v_receipt_digest := pg_catalog.encode(v_request_sha256, 'base64url');

    -- 7-day rolling partition window probe (0508 §6.5, 0516 q1, 0526 §7.2)
    SELECT ci.request_sha256, ci.public_id, ci.ledger_seq, ci.detail::jsonb
      INTO v_existing_hash, v_existing_public_id, v_existing_ledger_seq, v_existing_detail
      FROM runtime.command_idempotency ci
     WHERE ci.tenant_id = v_tenant_id
       AND ci.app_instance_id = v_app_instance_id
       AND ci.aggregate_key = v_aggregate_key
       AND ci.idempotency_key = p_idempotency_key
       AND ci.bucket_day >= v_today - 7
     ORDER BY ci.bucket_day DESC
     LIMIT 1;

    IF FOUND THEN
        IF v_existing_hash <> v_request_sha256 THEN
            RAISE EXCEPTION 'Idempotency key reused with conflicting payload'
                USING ERRCODE = 'P0010';
        END IF;
        RETURN ROW(
            v_existing_public_id,
            v_existing_ledger_seq,
            true,
            v_existing_detail::runtime.no_null_jsonb_object
        )::runtime.command_receipt_v1;
    END IF;

    v_attempt_id := pg_catalog.uuidv7();
    v_public_id := pg_catalog.uuidv7();
    v_detail := pg_catalog.jsonb_build_object(
        'receipt_digest', v_receipt_digest,
        'entity', '{entity_name}'
    );

    INSERT INTO runtime.command_idempotency (
        tenant_id, app_instance_id, aggregate_key, idempotency_key,
        bucket_day, request_sha256, attempt_id, public_id, ledger_seq, detail
    ) VALUES (
        v_tenant_id, v_app_instance_id, v_aggregate_key, p_idempotency_key,
        v_today, v_request_sha256, v_attempt_id, v_public_id, 0, v_detail
    )
    ON CONFLICT (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)
    DO SELECT FOR UPDATE
    RETURNING request_sha256, attempt_id, public_id, ledger_seq, detail::jsonb
    INTO v_existing_hash, v_existing_attempt_id, v_existing_public_id, v_existing_ledger_seq, v_existing_detail;

    IF v_existing_hash <> v_request_sha256 THEN
        RAISE EXCEPTION 'Idempotency key reused with conflicting payload'
            USING ERRCODE = 'P0010';
    END IF;

    IF v_existing_attempt_id <> v_attempt_id THEN
        RETURN ROW(
            v_existing_public_id,
            v_existing_ledger_seq,
            true,
            v_existing_detail::runtime.no_null_jsonb_object
        )::runtime.command_receipt_v1;
    END IF;{dag_guard_block}

    INSERT INTO {schema}.{entity_name} (
        {insert_cols}
    ) VALUES (
        {insert_vals}
    );

    SELECT c.timeline_id INTO v_commit_tli FROM pg_catalog.pg_control_checkpoint() c;
    v_commit_lsn := pg_catalog.pg_current_wal_lsn();

    INSERT INTO runtime.outbox (
        tenant_id, app_instance_id, aggregate_key, intent_type, ordering, payload_json,
        commit_tli, commit_lsn, contract_id, channel
    ) VALUES (
        v_tenant_id, v_app_instance_id, v_aggregate_key,
        '{intent_type}', '{}'::runtime.outbox_ordering,
        pg_catalog.jsonb_build_object('{entity_name}_id', v_public_id, 'public_id', v_public_id),
        v_commit_tli, v_commit_lsn, '{outbox_contract_id}', '{outbox_channel}'
    ){outbox_returning}

    PERFORM pg_catalog.pg_notify('pgaaf_outbox_ready', v_tenant_id::text);{domain_notify}
    RETURN ROW(
        v_public_id,
        0::bigint,
        false,
        v_detail::runtime.no_null_jsonb_object
    )::runtime.command_receipt_v1;
END;
$$;

REVOKE ALL ON FUNCTION {schema}.{name}({arg_types}) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION {schema}.{name}({arg_types}) TO pgaaf_gateway_role;
"#,
        cmd.outbox_ordering,
        insert_cols = insert_cols.join(", "),
        insert_vals = insert_vals.join(", "),
    )
    .unwrap();
}
