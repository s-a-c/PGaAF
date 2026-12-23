use super::routines::emit_query_function;
use crate::ir::{EntityDef, FormaIR, SidecarConvergence, SidecarDef};
use std::fmt::Write;

/// Generates the four-phase NOT NULL sidecar migration protocol (`0508` §6.4).
pub(crate) fn emit_sidecar_phases(
    ir: &FormaIR,
    entity_name: &str,
    entity: &EntityDef,
    sc: &SidecarDef,
    short_sha: &str,
) -> Vec<(&'static str, String)> {
    let schema = &ir.package.schema;
    let attr = &sc.attribute;
    let sidecar_tbl = format!("migration_staging.{entity_name}__{attr}");
    let check_clause = sc
        .check
        .as_ref()
        .map(|c| format!(" CHECK ({c})"))
        .unwrap_or_default();

    // Phase 1: Expand
    let phase1 = format!(
        r#"-- Phase 1 (Expand): 1:1 PK NOT NULL sidecar in migration_staging + FORCE RLS (0508 §6.4)
SET LOCAL ROLE pgaaf_migration_owner;

CREATE TABLE IF NOT EXISTS {sidecar_tbl} (
    tenant_id uuid NOT NULL,
    app_instance_id uuid NOT NULL,
    id bigint NOT NULL,
    {attr} {pg_type} NOT NULL DEFAULT {def}{check_clause},
    PRIMARY KEY (tenant_id, app_instance_id, id),
    FOREIGN KEY (tenant_id, app_instance_id, id)
        REFERENCES {schema}.{entity_name} (tenant_id, app_instance_id, id)
        ON DELETE RESTRICT
);

SELECT runtime.ensure_tenant_instance_rls('{sidecar_tbl}'::regclass, '{entity_name}_{attr}_tenant_instance_isolation');

GRANT SELECT ON TABLE {sidecar_tbl} TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE {sidecar_tbl} TO pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE {sidecar_tbl} TO pgaaf_kernel_exec;

RESET ROLE;
"#,
        pg_type = sc.pg_type,
        def = sc.default
    );

    // Phase 2: Backfill (idempotent keyset chunk, zero LEFT JOINs)
    let phase2 = format!(
        r#"-- Phase 2 (Dual-Write + Chunked Backfill): 0 LEFT JOINs, idempotent ON CONFLICT DO NOTHING (0508 §6.4)
INSERT INTO {sidecar_tbl} (tenant_id, app_instance_id, id, {attr})
SELECT b.tenant_id, b.app_instance_id, b.id, {def}
FROM {schema}.{entity_name} b
WHERE NOT EXISTS (
    SELECT 1
    FROM {sidecar_tbl} s
    WHERE s.tenant_id = b.tenant_id
      AND s.app_instance_id = b.app_instance_id
      AND s.id = b.id
)
ON CONFLICT (tenant_id, app_instance_id, id) DO NOTHING;
"#,
        def = sc.default
    );

    // Phase 3: Converge (shadow_swap default OR vertical_extension opt-in)
    let phase3 = match sc.convergence {
        SidecarConvergence::ShadowSwap => {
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
            for c in &entity.columns {
                let ty = c.resolved_pg_type().expect("validated column type");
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
            col_defs.push(format!(
                "    {attr} {} NOT NULL DEFAULT {}{check_clause}",
                sc.pg_type, sc.default
            ));

            let insert_cols = format!("{}, {attr}", base_cols.join(", "));
            let select_cols = base_cols
                .iter()
                .map(|c| format!("b.{c}"))
                .collect::<Vec<_>>()
                .join(", ");
            let next_tbl = format!("{entity_name}__next_{short_sha}");
            let prev_tbl = format!("{entity_name}__prev_{short_sha}");

            let mut rebind_sql = String::new();
            for other_sc in entity
                .sidecars
                .iter()
                .filter(|s| s.live_in_base && s.attribute != sc.attribute)
            {
                let other_tbl = format!("migration_staging.{entity_name}__{}", other_sc.attribute);
                let fk_name = format!("{entity_name}__{}_tenant_id_app_instance_id_id_fkey", other_sc.attribute);
                writeln!(
                    rebind_sql,
                    "ALTER TABLE {other_tbl} DROP CONSTRAINT IF EXISTS {fk_name};\n\
                     ALTER TABLE {other_tbl} ADD CONSTRAINT {fk_name}\n    \
                     FOREIGN KEY (tenant_id, app_instance_id, id)\n    \
                     REFERENCES {schema}.{entity_name} (tenant_id, app_instance_id, id)\n    \
                     ON DELETE RESTRICT;\n"
                )
                .unwrap();
            }
            for ext in &entity.extensions {
                let ext_tbl = format!("{schema}.{}", ext.table_name);
                let fk_name = format!("{}_tenant_id_app_instance_id_id_fkey", ext.table_name);
                writeln!(
                    rebind_sql,
                    "ALTER TABLE {ext_tbl} DROP CONSTRAINT IF EXISTS {fk_name};\n\
                     ALTER TABLE {ext_tbl} ADD CONSTRAINT {fk_name}\n    \
                     FOREIGN KEY (tenant_id, app_instance_id, id)\n    \
                     REFERENCES {schema}.{entity_name} (tenant_id, app_instance_id, id)\n    \
                     ON DELETE RESTRICT;\n"
                )
                .unwrap();
            }
            for (q_name, q) in &ir.queries {
                emit_query_function(&mut rebind_sql, schema, q_name, q);
            }

            format!(
                r#"-- Phase 3 (Converge — Atomic Shadow Swap): parity check + INNER JOIN + lock_timeout = '2s' + rebind (0508 §6.4)
DO $$
DECLARE
    v_base_count bigint;
    v_sidecar_count bigint;
BEGIN
    SELECT count(*) INTO v_base_count FROM {schema}.{entity_name};
    SELECT count(*) INTO v_sidecar_count FROM {sidecar_tbl};
    IF v_base_count <> v_sidecar_count THEN
        RAISE EXCEPTION 'Sidecar parity mismatch before converge: base=%, sidecar=%', v_base_count, v_sidecar_count;
    END IF;
END;
$$;

SET LOCAL ROLE pgaaf_migration_owner;

CREATE TABLE {schema}.{next_tbl} (
{col_defs},
    PRIMARY KEY (tenant_id, app_instance_id, id),
    UNIQUE (tenant_id, app_instance_id, public_id)
);

INSERT INTO {schema}.{next_tbl} ({insert_cols})
OVERRIDING SYSTEM VALUE
SELECT {select_cols}, s.{attr}
FROM {schema}.{entity_name} b
INNER JOIN {sidecar_tbl} s
    ON s.tenant_id = b.tenant_id
   AND s.app_instance_id = b.app_instance_id
   AND s.id = b.id;

SELECT runtime.ensure_tenant_instance_rls('{schema}.{next_tbl}'::regclass, '{entity_name}_tenant_instance_isolation');

GRANT SELECT ON TABLE {schema}.{next_tbl} TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE {schema}.{next_tbl} TO pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE {schema}.{next_tbl} TO pgaaf_kernel_exec;

SET LOCAL lock_timeout = '2s';
ALTER TABLE {schema}.{entity_name} RENAME TO {prev_tbl};
ALTER TABLE {schema}.{next_tbl} RENAME TO {entity_name};

DO $$
DECLARE
    v_max_id bigint;
BEGIN
    SELECT pg_catalog.max(id) INTO v_max_id FROM {schema}.{entity_name};
    PERFORM pg_catalog.setval(
        pg_catalog.pg_get_serial_sequence('{schema}.{entity_name}', 'id'),
        COALESCE(v_max_id, 1),
        v_max_id IS NOT NULL
    );
END;
$$;

{rebind_sql}
RESET ROLE;
"#,
                col_defs = col_defs.join(",\n")
            )
        }
        SidecarConvergence::VerticalExtension => {
            format!(
                r#"-- Phase 3 (Converge — Opt-In Permanent 1:1 Vertical Extension View) (0508 §6.4)
SET LOCAL ROLE pgaaf_migration_owner;

CREATE OR REPLACE VIEW {schema}.v_{entity_name}_{attr}
WITH (security_invoker = true) AS
SELECT b.*, s.{attr}
FROM {schema}.{entity_name} b
INNER JOIN {sidecar_tbl} s
    ON s.tenant_id = b.tenant_id
   AND s.app_instance_id = b.app_instance_id
   AND s.id = b.id;

GRANT SELECT ON TABLE {schema}.v_{entity_name}_{attr} TO pgaaf_gateway_role, pgaaf_direct_operator;

RESET ROLE;
"#
            )
        }
    };

    // Phase 4: Contract
    let phase4 = match sc.convergence {
        SidecarConvergence::ShadowSwap => format!(
            r#"-- Phase 4 (Contract): drop staging sidecar and previous shadow table after rollback window (0508 §6.4)
SET LOCAL ROLE pgaaf_migration_owner;

DROP TABLE IF EXISTS {sidecar_tbl};
DROP TABLE IF EXISTS {schema}.{entity_name}__prev_{short_sha};

RESET ROLE;
"#
        ),
        SidecarConvergence::VerticalExtension => format!(
            "-- Phase 4 (Contract): vertical_extension retains {sidecar_tbl} permanently; no drop required.\nSELECT 1;\n"
        ),
    };

    vec![
        ("01_expand", phase1),
        ("02_backfill", phase2),
        ("03_converge", phase3),
        ("04_contract", phase4),
    ]
}

