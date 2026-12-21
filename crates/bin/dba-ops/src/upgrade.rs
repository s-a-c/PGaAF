use crate::{
    acquire_schema_migration_lock, bump_schema_type_epoch, is_safe_ident,
    release_schema_migration_lock,
};
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_forma::{CompatibilityReport, UpgradePlan};
use pgaaf_strata::tokio_postgres;
use pgaaf_strata::{PgWire, SchemaHashError, verify_schema_hash};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const ROLLBACK_REPORT_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityRowParity {
    pub entity: String,
    pub rows_before: i64,
    pub rows_after: i64,
    pub matched: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseProof {
    pub gate1_contract_count: i64,
    pub gate1_realization_count: i64,
    pub gate1_zero_orphans: bool,
    pub gate1_constraint_hash_matches: bool,
    #[serde(default)]
    pub gate1_only_retained_enum_mismatches: bool,
    pub gate2_plpgsql_errors: Vec<String>,
    pub a3_attnotnull_violations: i64,
    pub row_parity: Vec<EntityRowParity>,
    pub discover_surface_hides_tx1_enums: bool,
}

impl PhaseProof {
    /// Returns true when all live gates pass.
    /// `gate1_only_retained_enum_mismatches` is intentionally accepted across subsequent forward upgrades
    /// once proven by `check_only_retained_enum_mismatches` (all domains match and at least one enum
    /// carries a verified facet-hidden catalog label); `require_tx1_enums_hidden` additionally asserts
    /// that newly rolled-back Tx 1 labels are absent from `active_enum_labels`.
    pub fn passed(&self, require_tx1_enums_hidden: bool) -> bool {
        let hash_ok =
            self.gate1_constraint_hash_matches || self.gate1_only_retained_enum_mismatches;
        let hidden_ok = !require_tx1_enums_hidden || self.discover_surface_hides_tx1_enums;
        self.gate1_zero_orphans
            && hash_ok
            && self.gate2_plpgsql_errors.is_empty()
            && self.a3_attnotnull_violations == 0
            && self.row_parity.iter().all(|p| p.matched)
            && hidden_ok
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackVerificationReport {
    pub schema_version: String,
    pub schema: String,
    pub from_sha256: String,
    pub to_sha256: String,
    pub mode: String,
    pub compatibility: CompatibilityReport,
    pub forward_proof: PhaseProof,
    pub rollback_proof: PhaseProof,
    pub tx1_enum_additions: Vec<String>,
    pub tx1_enum_catalog_retained: bool,
    pub schema_type_epoch_before: i64,
    pub schema_type_epoch_after_forward: i64,
    pub schema_type_epoch_after_rollback: i64,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpgradeOutcome {
    pub schema: String,
    pub from_sha256: String,
    pub to_sha256: String,
    pub contracts: i64,
    pub contracted: bool,
    pub epoch: i64,
    pub ddl_timeline_id: i32,
    pub ddl_lsn: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackOutcome {
    pub schema: String,
    pub rolled_back_from: String,
    pub restored_sha256: String,
    pub contracts: i64,
    pub epoch: i64,
    pub ddl_timeline_id: i32,
    pub ddl_lsn: String,
}

async fn read_current_epoch(client: &tokio_postgres::Client) -> Result<i64, String> {
    client
        .batch_execute("SET LOCAL ROLE pgaaf_migration_owner;")
        .await
        .ok();
    let row = client
        .query_one("SELECT epoch FROM runtime.schema_type_epoch WHERE id = 1", &[])
        .await
        .map_err(|e| format!("read runtime.schema_type_epoch failed: {e}"))?;
    let _ = client.batch_execute("RESET ROLE;").await;
    Ok(row.get(0))
}

async fn snapshot_entity_counts(
    client: &tokio_postgres::Client,
    schema: &str,
    entities: &[String],
) -> Result<BTreeMap<String, i64>, String> {
    let mut counts = BTreeMap::new();
    if entities.is_empty() {
        return Ok(counts);
    }
    client
        .batch_execute("BEGIN READ ONLY; SET LOCAL ROLE pgaaf_migration_owner;")
        .await
        .map_err(|e| format!("snapshot BEGIN/SET LOCAL ROLE failed: {e}"))?;
    for entity in entities {
        if !is_safe_ident(schema) || !is_safe_ident(entity) {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("unsafe identifier in row parity check: {schema}.{entity}"));
        }
        let sql = format!("SELECT pg_catalog.count(*) FROM {schema}.{entity}");
        let row = match client.query_one(&sql, &[]).await {
            Ok(r) => r,
            Err(e) => {
                let _ = client.batch_execute("ROLLBACK;").await;
                return Err(format!("row count on {schema}.{entity} failed: {e}"));
            }
        };
        counts.insert(entity.clone(), row.get(0));
    }
    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("snapshot COMMIT failed: {e}"))?;
    Ok(counts)
}

async fn verify_live_gates_in_tx(
    client: &tokio_postgres::Client,
    schema: &str,
    baseline_counts: &BTreeMap<String, i64>,
    expected_hidden_tx1_enums: &[String],
) -> Result<PhaseProof, String> {
    client
        .batch_execute("BEGIN READ ONLY;")
        .await
        .map_err(|e| format!("gate verification BEGIN READ ONLY failed: {e}"))?;
    let proof = match verify_live_gates(client, schema, baseline_counts, expected_hidden_tx1_enums).await {
        Ok(p) => p,
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(e);
        }
    };
    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("gate verification COMMIT failed: {e}"))?;
    Ok(proof)
}

async fn check_only_retained_enum_mismatches(
    client: &tokio_postgres::Client,
) -> Result<bool, String> {
    let sql = r#"
        SELECT (
            COALESCE(pg_catalog.bool_and(
                COALESCE((
                    SELECT pg_catalog.bool_and(
                        ctf.type_name IS NOT NULL AND (
                            (
                                t.typtype = 'd'
                                AND ctf.type_kind = 'domain'::runtime.contract_type_kind
                                AND ctf.constraint_def_sha256 = pg_catalog.sha256(
                                    pg_catalog.convert_to(
                                        COALESCE(
                                            (
                                                SELECT pg_catalog.string_agg(
                                                    pg_catalog.pg_get_constraintdef(c.oid), E'\n'
                                                    ORDER BY pg_catalog.pg_get_constraintdef(c.oid)
                                                )
                                                FROM pg_catalog.pg_constraint c
                                                WHERE c.contypid = t.oid
                                                  AND c.contype IN ('c', 'n')
                                            ),
                                            ''
                                        ),
                                        'UTF8'
                                    )
                                )
                            )
                            OR (
                                t.typtype = 'e'
                                AND ctf.type_kind = 'enum'::runtime.contract_type_kind
                                AND ctf.constraint_def_sha256 = pg_catalog.sha256(''::bytea)
                                AND pg_catalog.cardinality(ctf.active_enum_labels::text[]) > 0
                                AND ctf.active_enum_labels::text[] <@ COALESCE(
                                    (
                                        SELECT pg_catalog.array_agg(e.enumlabel::text ORDER BY e.enumsortorder)
                                        FROM pg_catalog.pg_enum e
                                        WHERE e.enumtypid = t.oid
                                    ),
                                    '{}'::text[]
                                )
                            )
                        )
                    )
                    FROM (
                        SELECT DISTINCT cand.type_oid
                        FROM (
                            SELECT CASE
                                WHEN t0.typlen = -1 AND t0.typelem <> 0 AND t0.typcategory = 'A' THEN t0.typelem
                                ELSE t0.oid
                            END AS type_oid
                            FROM pg_catalog.unnest(COALESCE(p.proallargtypes, p.proargtypes::oid[]) || ARRAY[p.prorettype]) AS raw_oid
                            JOIN pg_catalog.pg_type t0 ON t0.oid = raw_oid
                            UNION
                            SELECT t1.typbasetype AS type_oid
                            FROM pg_catalog.unnest(COALESCE(p.proallargtypes, p.proargtypes::oid[]) || ARRAY[p.prorettype]) AS raw_oid
                            JOIN pg_catalog.pg_type t0 ON t0.oid = raw_oid
                            JOIN pg_catalog.pg_type t1 ON t1.oid = CASE
                                WHEN t0.typlen = -1 AND t0.typelem <> 0 AND t0.typcategory = 'A' THEN t0.typelem
                                ELSE t0.oid
                            END
                            WHERE t1.typtype = 'd' AND t1.typbasetype <> 0
                        ) cand
                    ) u
                    JOIN pg_catalog.pg_type t ON t.oid = u.type_oid
                    JOIN pg_catalog.pg_namespace tn ON tn.oid = t.typnamespace
                    LEFT JOIN runtime.contract_type_facets ctf
                        ON ctf.type_schema = tn.nspname
                       AND ctf.type_name = t.typname
                    WHERE tn.nspname NOT IN ('pg_catalog', 'information_schema', 'runtime')
                      AND t.typtype IN ('d', 'e')
                ), true)
            ), false)
            AND EXISTS (
                SELECT 1
                FROM runtime.contract_type_facets ctf
                JOIN pg_catalog.pg_namespace tn ON tn.nspname = ctf.type_schema
                JOIN pg_catalog.pg_type t ON t.typnamespace = tn.oid AND t.typname = ctf.type_name
                WHERE ctf.type_kind = 'enum'::runtime.contract_type_kind
                  AND t.typtype = 'e'
                  AND pg_catalog.cardinality(ctf.active_enum_labels::text[]) > 0
                  AND ctf.active_enum_labels::text[] <@ COALESCE(
                      (
                          SELECT pg_catalog.array_agg(e.enumlabel::text ORDER BY e.enumsortorder)
                          FROM pg_catalog.pg_enum e
                          WHERE e.enumtypid = t.oid
                      ),
                      '{}'::text[]
                  )
                  AND pg_catalog.cardinality(COALESCE(
                      (
                          SELECT pg_catalog.array_agg(e.enumlabel::text ORDER BY e.enumsortorder)
                          FROM pg_catalog.pg_enum e
                          WHERE e.enumtypid = t.oid
                      ),
                      '{}'::text[]
                  )) > pg_catalog.cardinality(ctf.active_enum_labels::text[])
            )
        )
        FROM runtime.contract_metadata cm
        INNER JOIN pg_catalog.pg_proc p ON p.oid = cm.proc_oid
    "#;
    let ok: bool = client
        .query_one(sql, &[])
        .await
        .map_err(|e| format!("retained-enum facet verification failed: {e:?}"))?
        .get(0);
    Ok(ok)
}

async fn verify_deployed_baseline(
    client: &tokio_postgres::Client,
    schema: &str,
    expected_sha256: &str,
    op_name: &str,
) -> Result<(), String> {
    match verify_schema_hash(client, schema, expected_sha256).await {
        Ok(()) => Ok(()),
        Err(SchemaHashError::HashMismatch { actual, .. }) => Err(format!(
            "{op_name} refused: schema `{schema}` is at {actual}, expected baseline from_sha256 {expected_sha256}"
        )),
        Err(e) => Err(format!("{op_name} baseline pre-check failed: {e}")),
    }
}

/// Runs Gate 1 (`v_contract_realization`), Gate 2 (`plpgsql_check`), `A3` (`attnotnull`),
/// row parity, and Tx 1 enum facet-hiding verification inside the active transaction or session.
pub async fn verify_live_gates(
    client: &tokio_postgres::Client,
    schema: &str,
    baseline_counts: &BTreeMap<String, i64>,
    expected_hidden_tx1_enums: &[String],
) -> Result<PhaseProof, String> {
    client
        .batch_execute("SET LOCAL ROLE pgaaf_migration_owner;")
        .await
        .map_err(|e| format!("gate role switch failed: {e}"))?;

    // Gate 1: zero-orphan runtime.v_contract_realization + constraint_hash_matches
    let meta_cnt: i64 = client
        .query_one("SELECT pg_catalog.count(*) FROM runtime.contract_metadata", &[])
        .await
        .map_err(|e| format!("count runtime.contract_metadata failed: {e}"))?
        .get(0);
    let real_row = client
        .query_one(
            "SELECT pg_catalog.count(*), COALESCE(pg_catalog.bool_and(constraint_hash_matches), true) \
             FROM runtime.v_contract_realization",
            &[],
        )
        .await
        .map_err(|e| format!("query runtime.v_contract_realization failed: {e}"))?;
    let real_cnt: i64 = real_row.get(0);
    let constraint_hash_matches: bool = real_row.get(1);
    let only_retained_enum_mismatches = if constraint_hash_matches {
        false
    } else {
        check_only_retained_enum_mismatches(client).await?
    };

    // A3: 100% attnotnull across target schema and migration_staging
    let attnotnull_violations: i64 = client
        .query_one(
            "SELECT pg_catalog.count(*) \
             FROM pg_catalog.pg_attribute a \
             JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname IN ($1, 'migration_staging') \
               AND c.relkind IN ('r', 'p') \
               AND a.attnum > 0 \
               AND NOT a.attisdropped \
               AND NOT a.attnotnull",
            &[&schema],
        )
        .await
        .map_err(|e| format!("A3 attnotnull check failed: {e}"))?
        .get(0);

    // Row parity across shadow-swapped entities
    let mut row_parity = Vec::with_capacity(baseline_counts.len());
    for (entity, &before) in baseline_counts {
        let sql = format!("SELECT pg_catalog.count(*) FROM {schema}.{entity}");
        let after: i64 = client
            .query_one(&sql, &[])
            .await
            .map_err(|e| format!("post-phase row count on {schema}.{entity} failed: {e}"))?
            .get(0);
        row_parity.push(EntityRowParity {
            entity: entity.clone(),
            rows_before: before,
            rows_after: after,
            matched: before == after,
        });
    }

    // Verify expected hidden Tx 1 enum labels are absent from runtime.contract_type_facets.active_enum_labels
    let mut hides_all = true;
    for entry in expected_hidden_tx1_enums {
        if let Some((qualified_type, label)) = entry.split_once(':')
            && let Some((ty_schema, ty_name)) = qualified_type.split_once('.')
        {
            let present: bool = client
                .query_opt(
                    "SELECT $3 = ANY(active_enum_labels::text[]) \
                     FROM runtime.contract_type_facets \
                     WHERE type_schema = $1 AND type_name = $2",
                    &[&ty_schema, &ty_name, &label],
                )
                .await
                .map_err(|e| format!("check contract_type_facets hiding failed: {e}"))?
                .map(|r| r.get(0))
                .unwrap_or(false);
            if present {
                hides_all = false;
            }
        }
    }

    client
        .batch_execute("RESET ROLE;")
        .await
        .map_err(|e| format!("gate RESET ROLE failed: {e}"))?;

    // Gate 2: zero-error plpgsql_check across runtime and target schema
    let plpgsql_rows = client
        .query(
            "SELECT p.oid::regprocedure::text || ': ' || msg \
             FROM pg_catalog.pg_proc p \
             JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
             JOIN pg_catalog.pg_language l ON l.oid = p.prolang \
             CROSS JOIN LATERAL plpgsql_check_function(p.oid, fatal_errors => true) AS msg \
             WHERE n.nspname IN ('runtime', $1) \
               AND l.lanname = 'plpgsql' \
               AND p.prorettype <> 'trigger'::regtype",
            &[&schema],
        )
        .await
        .map_err(|e| format!("plpgsql_check query failed: {e}"))?;
    let gate2_plpgsql_errors: Vec<String> = plpgsql_rows.into_iter().map(|r| r.get(0)).collect();

    Ok(PhaseProof {
        gate1_contract_count: meta_cnt,
        gate1_realization_count: real_cnt,
        gate1_zero_orphans: meta_cnt == real_cnt,
        gate1_constraint_hash_matches: constraint_hash_matches,
        gate1_only_retained_enum_mismatches: only_retained_enum_mismatches,
        gate2_plpgsql_errors,
        a3_attnotnull_violations: attnotnull_violations,
        row_parity,
        discover_surface_hides_tx1_enums: hides_all,
    })
}

/// Executes a non-breaking / expand-contract `UpgradePlan` live against PostgreSQL 19 (`ADR-022`, `ADR-032`).
pub async fn execute_upgrade(
    client: &tokio_postgres::Client,
    plan: &UpgradePlan,
    contract_now: bool,
) -> Result<UpgradeOutcome, String> {
    if plan.compatibility.is_breaking() {
        return Err(format!(
            "compatibility gate rejected breaking upgrade for schema `{}` ({} breaking change(s))",
            plan.schema, plan.compatibility.breaking_count
        ));
    }

    acquire_schema_migration_lock(client, &plan.schema).await?;
    let result = execute_upgrade_locked(client, plan, contract_now).await;
    release_schema_migration_lock(client, &plan.schema).await;
    result
}

async fn execute_upgrade_locked(
    client: &tokio_postgres::Client,
    plan: &UpgradePlan,
    contract_now: bool,
) -> Result<UpgradeOutcome, String> {
    verify_deployed_baseline(client, &plan.schema, &plan.from_sha256, "upgrade").await?;
    let baseline_counts =
        snapshot_entity_counts(client, &plan.schema, &plan.shadow_swapped_entities).await?;

    // Tx 1: Enum-only DDL (`55P04` safe)
    if let Some(tx1_sql) = &plan.tx1_enum_sql {
        client
            .batch_execute("BEGIN;")
            .await
            .map_err(|e| format!("upgrade Tx 1 BEGIN failed: {e}"))?;
        if let Err(e) = client.batch_execute(tx1_sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("upgrade Tx 1 enum DDL failed: {e}"));
        }
        if is_safe_ident(&plan.schema)
            && plan.to_sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let mark_sql = format!(
                "SET LOCAL ROLE pgaaf_migration_owner; COMMENT ON SCHEMA {} IS 'pgaaf:tx1_pending:{}'; RESET ROLE;",
                plan.schema, plan.to_sha256
            );
            if let Err(e) = client.batch_execute(&mark_sql).await {
                let _ = client.batch_execute("ROLLBACK;").await;
                return Err(format!("mark upgrade Tx 1 pending comment failed: {e}"));
            }
        }
        client
            .batch_execute("COMMIT;")
            .await
            .map_err(|e| format!("upgrade Tx 1 COMMIT failed: {e}"))?;
    }

    // Tx 2: Expand -> Backfill -> Cutover -> Routines/Views/Metadata + Gates + Append-only Ledger
    client
        .batch_execute("BEGIN;")
        .await
        .map_err(|e| format!("upgrade Tx 2 BEGIN failed: {e}"))?;

    for unit in &plan.tx2_forward_units {
        if let Err(e) = client.batch_execute(&unit.sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("upgrade unit {} failed: {e}", unit.name));
        }
    }

    let proof = match verify_live_gates(client, &plan.schema, &baseline_counts, &[]).await {
        Ok(p) => p,
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(e);
        }
    };
    if !proof.passed(false) {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!(
            "upgrade gate verification failed: orphans={} constraint_hash={} plpgsql_errors={:?} attnotnull_violations={} row_parity={:?}",
            !proof.gate1_zero_orphans,
            proof.gate1_constraint_hash_matches,
            proof.gate2_plpgsql_errors,
            proof.a3_attnotnull_violations,
            proof.row_parity
        ));
    }

    let mut contracted = false;
    if contract_now && let Some(contract_sql) = &plan.tx2_contract_sql {
        if let Err(e) = client.batch_execute(contract_sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("upgrade contract unit failed: {e}"));
        }
        contracted = true;
    }

    let to_sha_wire = match Sha256Digest::from_hex(&plan.to_sha256) {
        Ok(d) => PgWire(d),
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("invalid to_sha256 `{}`: {e}", plan.to_sha256));
        }
    };
    if let Err(e) = client
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver, action) \
             VALUES ($1, $2, $3, 'upgrade'::runtime.migration_action)",
            &[&to_sha_wire, &plan.schema, &plan.forma_ir_version],
        )
        .await
    {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!("append upgrade row to runtime.schema_migrations failed: {e}"));
    }

    if is_safe_ident(&plan.schema) && plan.to_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        let deployed_sql = format!(
            "SET LOCAL ROLE pgaaf_migration_owner; COMMENT ON SCHEMA {} IS 'pgaaf:deployed:{}'; RESET ROLE;",
            plan.schema, plan.to_sha256
        );
        if let Err(e) = client.batch_execute(&deployed_sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("update deployed schema comment failed: {e}"));
        }
    }

    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("upgrade Tx 2 COMMIT failed: {e}"))?;

    let (epoch, ddl_timeline_id, ddl_lsn) = bump_schema_type_epoch(client).await?;

    Ok(UpgradeOutcome {
        schema: plan.schema.clone(),
        from_sha256: plan.from_sha256.clone(),
        to_sha256: plan.to_sha256.clone(),
        contracts: proof.gate1_contract_count,
        contracted,
        epoch,
        ddl_timeline_id,
        ddl_lsn,
    })
}

/// Rolls back an upgraded schema from `plan.to_sha256` back to `plan.from_sha256` (`ADR-033`).
pub async fn execute_rollback(
    client: &tokio_postgres::Client,
    plan: &UpgradePlan,
) -> Result<RollbackOutcome, String> {
    acquire_schema_migration_lock(client, &plan.schema).await?;
    let result = execute_rollback_locked(client, plan).await;
    release_schema_migration_lock(client, &plan.schema).await;
    result
}

async fn execute_rollback_locked(
    client: &tokio_postgres::Client,
    plan: &UpgradePlan,
) -> Result<RollbackOutcome, String> {
    match verify_schema_hash(client, &plan.schema, &plan.to_sha256).await {
        Ok(()) => {}
        Err(SchemaHashError::HashMismatch { actual, .. }) => {
            return Err(format!(
                "rollback refused: schema `{}` is at {actual}, expected to_sha256 {}",
                plan.schema, plan.to_sha256
            ));
        }
        Err(e) => return Err(format!("rollback pre-check failed: {e}")),
    }

    let baseline_counts =
        snapshot_entity_counts(client, &plan.schema, &plan.shadow_swapped_entities).await?;

    client
        .batch_execute("BEGIN;")
        .await
        .map_err(|e| format!("rollback BEGIN failed: {e}"))?;

    for unit in &plan.tx2_rollback_units {
        if let Err(e) = client.batch_execute(&unit.sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("rollback unit {} failed: {e}", unit.name));
        }
    }

    let has_tx1_enums = !plan.tx1_enum_additions.is_empty();
    let proof = match verify_live_gates(
        client,
        &plan.schema,
        &baseline_counts,
        &plan.tx1_enum_additions,
    )
    .await
    {
        Ok(p) => p,
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(e);
        }
    };
    if !proof.passed(has_tx1_enums) {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!(
            "rollback gate verification failed: orphans={} constraint_hash={} plpgsql_errors={:?} attnotnull_violations={} row_parity={:?} hides_tx1_enums={}",
            !proof.gate1_zero_orphans,
            proof.gate1_constraint_hash_matches,
            proof.gate2_plpgsql_errors,
            proof.a3_attnotnull_violations,
            proof.row_parity,
            proof.discover_surface_hides_tx1_enums
        ));
    }

    let from_sha_wire = match Sha256Digest::from_hex(&plan.from_sha256) {
        Ok(d) => PgWire(d),
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("invalid from_sha256 `{}`: {e}", plan.from_sha256));
        }
    };
    if let Err(e) = client
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver, action) \
             VALUES ($1, $2, $3, 'rollback'::runtime.migration_action)",
            &[&from_sha_wire, &plan.schema, &plan.forma_ir_version],
        )
        .await
    {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!(
            "append rollback row to runtime.schema_migrations failed: {e}"
        ));
    }

    if is_safe_ident(&plan.schema) && plan.from_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        let deployed_sql = format!(
            "SET LOCAL ROLE pgaaf_migration_owner; COMMENT ON SCHEMA {} IS 'pgaaf:deployed:{}'; RESET ROLE;",
            plan.schema, plan.from_sha256
        );
        if let Err(e) = client.batch_execute(&deployed_sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("update rollback schema comment failed: {e}"));
        }
    }

    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("rollback COMMIT failed: {e}"))?;

    let (epoch, ddl_timeline_id, ddl_lsn) = bump_schema_type_epoch(client).await?;

    Ok(RollbackOutcome {
        schema: plan.schema.clone(),
        rolled_back_from: plan.to_sha256.clone(),
        restored_sha256: plan.from_sha256.clone(),
        contracts: proof.gate1_contract_count,
        epoch,
        ddl_timeline_id,
        ddl_lsn,
    })
}

/// Runs the forward + rollback verification proof harness (`--dry-run` transactional or live round-trip) (`ADR-033`).
pub async fn execute_verify_upgrade(
    client: &tokio_postgres::Client,
    plan: &UpgradePlan,
    dry_run: bool,
    allow_tx1_dry_run: bool,
) -> Result<RollbackVerificationReport, String> {
    if plan.compatibility.is_breaking() {
        return Err(format!(
            "verify-upgrade rejected breaking plan for schema `{}` ({} breaking change(s))",
            plan.schema, plan.compatibility.breaking_count
        ));
    }
    if dry_run && plan.tx1_enum_sql.is_some() && !allow_tx1_dry_run {
        return Err(format!(
            "dry-run refused: plan adds Tx 1 enum DDL ({:?}) which PostgreSQL 19 cannot roll back; re-run against an isolated/ephemeral database with --allow-tx1-dry-run",
            plan.tx1_enum_additions
        ));
    }

    acquire_schema_migration_lock(client, &plan.schema).await?;
    let result = if dry_run {
        verify_upgrade_dry_run_locked(client, plan).await
    } else {
        verify_upgrade_live_roundtrip_locked(client, plan).await
    };
    release_schema_migration_lock(client, &plan.schema).await;
    result
}

async fn verify_upgrade_dry_run_locked(
    client: &tokio_postgres::Client,
    plan: &UpgradePlan,
) -> Result<RollbackVerificationReport, String> {
    verify_deployed_baseline(client, &plan.schema, &plan.from_sha256, "verify-upgrade").await?;
    let epoch_before = read_current_epoch(client).await?;
    let baseline_counts =
        snapshot_entity_counts(client, &plan.schema, &plan.shadow_swapped_entities).await?;

    let mut tx1_retained = false;
    if let Some(tx1_sql) = &plan.tx1_enum_sql {
        client
            .batch_execute("BEGIN;")
            .await
            .map_err(|e| format!("dry-run Tx 1 BEGIN failed: {e}"))?;
        if let Err(e) = client.batch_execute(tx1_sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("dry-run Tx 1 enum DDL failed: {e}"));
        }
        client
            .batch_execute("COMMIT;")
            .await
            .map_err(|e| format!("dry-run Tx 1 COMMIT failed: {e}"))?;
        tx1_retained = true;
    }

    client
        .batch_execute("BEGIN;")
        .await
        .map_err(|e| format!("dry-run BEGIN failed: {e}"))?;

    for unit in &plan.tx2_forward_units {
        if let Err(e) = client.batch_execute(&unit.sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("dry-run forward unit {} failed: {e}", unit.name));
        }
    }
    let forward_proof = match verify_live_gates(client, &plan.schema, &baseline_counts, &[]).await {
        Ok(p) => p,
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(e);
        }
    };

    for unit in &plan.tx2_rollback_units {
        if let Err(e) = client.batch_execute(&unit.sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("dry-run rollback unit {} failed: {e}", unit.name));
        }
    }
    let rollback_proof = match verify_live_gates(
        client,
        &plan.schema,
        &baseline_counts,
        &plan.tx1_enum_additions,
    )
    .await
    {
        Ok(p) => p,
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(e);
        }
    };

    client
        .batch_execute("ROLLBACK;")
        .await
        .map_err(|e| format!("dry-run ROLLBACK failed: {e}"))?;

    let verified = forward_proof.passed(false) && rollback_proof.passed(tx1_retained);

    Ok(RollbackVerificationReport {
        schema_version: ROLLBACK_REPORT_SCHEMA_VERSION.to_string(),
        schema: plan.schema.clone(),
        from_sha256: plan.from_sha256.clone(),
        to_sha256: plan.to_sha256.clone(),
        mode: "dry_run".to_string(),
        compatibility: plan.compatibility.clone(),
        forward_proof,
        rollback_proof,
        tx1_enum_additions: plan.tx1_enum_additions.clone(),
        tx1_enum_catalog_retained: tx1_retained,
        schema_type_epoch_before: epoch_before,
        schema_type_epoch_after_forward: epoch_before,
        schema_type_epoch_after_rollback: epoch_before,
        verified,
    })
}

async fn verify_upgrade_live_roundtrip_locked(
    client: &tokio_postgres::Client,
    plan: &UpgradePlan,
) -> Result<RollbackVerificationReport, String> {
    let epoch_before = read_current_epoch(client).await?;
    let baseline_counts =
        snapshot_entity_counts(client, &plan.schema, &plan.shadow_swapped_entities).await?;

    let fwd = execute_upgrade_locked(client, plan, false).await?;
    let forward_proof = match verify_live_gates_in_tx(client, &plan.schema, &baseline_counts, &[]).await {
        Ok(p) => p,
        Err(gate_err) => {
            let comp = match execute_rollback_locked(client, plan).await {
                Ok(_) => "compensating rollback succeeded".to_string(),
                Err(rb_err) => format!("compensating rollback ALSO failed: {rb_err}"),
            };
            return Err(format!("live round-trip post-forward gate check failed ({comp}): {gate_err}"));
        }
    };

    let rbk = execute_rollback_locked(client, plan)
        .await
        .map_err(|e| format!("live round-trip rollback failed (forward upgrade remains committed; manual recovery required): {e}"))?;
    let rollback_proof = verify_live_gates_in_tx(
        client,
        &plan.schema,
        &baseline_counts,
        &plan.tx1_enum_additions,
    )
    .await?;

    let tx1_retained = !plan.tx1_enum_additions.is_empty();
    let epochs_monotonic = fwd.epoch > epoch_before && rbk.epoch > fwd.epoch;
    let verified =
        forward_proof.passed(false) && rollback_proof.passed(tx1_retained) && epochs_monotonic;

    Ok(RollbackVerificationReport {
        schema_version: ROLLBACK_REPORT_SCHEMA_VERSION.to_string(),
        schema: plan.schema.clone(),
        from_sha256: plan.from_sha256.clone(),
        to_sha256: plan.to_sha256.clone(),
        mode: "live".to_string(),
        compatibility: plan.compatibility.clone(),
        forward_proof,
        rollback_proof,
        tx1_enum_additions: plan.tx1_enum_additions.clone(),
        tx1_enum_catalog_retained: tx1_retained,
        schema_type_epoch_before: epoch_before,
        schema_type_epoch_after_forward: fwd.epoch,
        schema_type_epoch_after_rollback: rbk.epoch,
        verified,
    })
}
