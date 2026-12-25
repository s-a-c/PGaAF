#![forbid(unsafe_code)]

use super::*;

/// Deep module encapsulating Core PG 19 partition rollover, concurrent detach, status inspection,
/// and fail-closed Gate 5 `--partman-adapter` delegation (`ADR-062`).
pub struct PartitionRollover {
    client: tokio_postgres::Client,
}

impl PartitionRollover {
    /// Connects for mutating partition DDL (`rollover`, `detach`), enforcing pre-connect and
    /// post-connect mTLS (`ERR_OPERATOR_MTLS_REQUIRED`) on non-loopback DSNs and applying bounded
    /// session `lock_timeout` and `statement_timeout` guards before running DDL.
    /// Role verification (`pgaaf_migration_owner`) happens per operation with guaranteed `RESET ROLE`.
    pub async fn connect_migration(
        dsn: &str,
        timeouts: SessionTimeouts,
    ) -> Result<Self, OperatorError> {
        validate_operator_dsn_mtls(dsn)?;
        let client = pgaaf_strata::connect_checked(dsn)
            .await
            .map_err(err_connect_failed)?;
        verify_post_connect_mtls(dsn, &client).await?;
        apply_operator_session_timeouts(&client, timeouts).await?;
        Ok(Self { client })
    }

    /// Connects for read-only `partition status`, enforcing `pgaaf_direct_operator` + mTLS pre-flight.
    pub async fn connect_status(
        dsn: &str,
        timeouts: SessionTimeouts,
    ) -> Result<Self, OperatorError> {
        validate_operator_dsn_mtls(dsn)?;
        let client = pgaaf_strata::connect_checked(dsn)
            .await
            .map_err(err_connect_failed)?;
        verify_direct_operator_preflight(dsn, &client).await?;
        apply_operator_session_timeouts(&client, timeouts).await?;
        Ok(Self { client })
    }

    async fn enter_migration_owner_role(&self) -> Result<(), OperatorError> {
        let row = self
            .client
            .query_one("SELECT session_user::text", &[])
            .await
            .map_err(|e| err_query_failed(format!("verify session_user failed: {e}")))?;
        let session_user: String = row.get(0);
        if session_user == DIRECT_OPERATOR_ROLE {
            return Err(err_migration_role_required());
        }
        self.client
            .batch_execute("SET ROLE pgaaf_migration_owner;")
            .await
            .map_err(|_| err_migration_role_required())?;
        Ok(())
    }

    async fn reset_role_best_effort(&self) {
        let _ = self.client.batch_execute("RESET ROLE;").await;
    }

    async fn query_utc_today(&self) -> Result<UtcDate, OperatorError> {
        let row = self
            .client
            .query_one(
                "SELECT \
                    EXTRACT(YEAR FROM d)::integer, \
                    EXTRACT(MONTH FROM d)::integer, \
                    EXTRACT(DAY FROM d)::integer \
                 FROM (SELECT (pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date AS d) t",
                &[],
            )
            .await
            .map_err(|e| err_query_failed(format!("query UTC date failed: {e}")))?;
        Ok(UtcDate::new(
            row.get::<_, i32>(0),
            row.get::<_, i32>(1) as u32,
            row.get::<_, i32>(2) as u32,
        ))
    }

    /// Provisions `runtime.command_idempotency` UTC day partitions for `0..=days_ahead`.
    /// Used by both `partition rollover` and the backward-compatible `idempotency ensure-partitions` alias.
    pub async fn ensure_idempotency_partitions(
        &self,
        days_ahead: i32,
    ) -> Result<Vec<RolloverRow>, OperatorError> {
        self.enter_migration_owner_role().await?;
        let res = self.ensure_idempotency_partitions_inner(days_ahead).await;
        self.reset_role_best_effort().await;
        res
    }

    async fn ensure_idempotency_partitions_inner(
        &self,
        days_ahead: i32,
    ) -> Result<Vec<RolloverRow>, OperatorError> {
        let mut rows = Vec::with_capacity((days_ahead + 1) as usize);
        for offset in 0..=days_ahead {
            let row = self
                .client
                .query_one(
                    "WITH d AS ( \
                        SELECT ((pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date + $1::integer) AS day \
                     ) \
                     SELECT \
                        'command_idempotency_' || pg_catalog.to_char(d.day, 'YYYYMMDD'), \
                        d.day::text, \
                        (d.day + 1)::text, \
                        runtime.ensure_idempotency_partition(d.day) \
                     FROM d",
                    &[&offset],
                )
                .await
                .map_err(|e| {
                    err_query_failed(format!(
                        "ensure_idempotency_partition(offset={offset}) failed: {e}"
                    ))
                })?;
            rows.push(RolloverRow {
                target: "runtime.command_idempotency".to_string(),
                partition: row.get(0),
                interval: "daily".to_string(),
                from: row.get(1),
                to: row.get(2),
                action: "ensured".to_string(),
            });
        }
        Ok(rows)
    }

    pub async fn rollover(&self, opts: &RolloverOptions) -> Result<Vec<RolloverRow>, OperatorError> {
        self.enter_migration_owner_role().await?;
        let res = self.rollover_inner(opts).await;
        self.reset_role_best_effort().await;
        res
    }

    async fn rollover_inner(&self, opts: &RolloverOptions) -> Result<Vec<RolloverRow>, OperatorError> {
        self.client
            .batch_execute("SET TIME ZONE 'UTC';")
            .await
            .map_err(|e| err_query_failed(format!("set UTC timezone failed: {e}")))?;

        // Fail closed before mutating when --partman-adapter is requested without Gate 5 seam_partman.
        let partman_prokind: Option<String> = if opts.partman_adapter {
            let seam_row = self
                .client
                .query_one(
                    "SELECT \
                        EXISTS( \
                            SELECT 1 \
                            FROM pg_catalog.pg_proc p \
                            JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
                            WHERE n.nspname = 'seam_partman' \
                              AND p.proname = 'enforce_leaf_immutability_triggers' \
                        ) AS has_seam_fn, \
                        ( \
                            SELECT p.prokind::text \
                            FROM pg_catalog.pg_proc p \
                            JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
                            WHERE n.nspname = 'partman' \
                              AND p.proname = 'run_maintenance' \
                            LIMIT 1 \
                        ) AS partman_prokind",
                    &[],
                )
                .await
                .map_err(|e| err_query_failed(format!("check seam_partman failed: {e}")))?;

            let has_seam_fn: bool = seam_row.get(0);
            let prokind: Option<String> = seam_row.get(1);
            if !has_seam_fn || prokind.is_none() {
                return Err(err_partman_seam_absent());
            }
            prokind
        } else {
            None
        };

        let mut results = self
            .ensure_idempotency_partitions_inner(opts.days_ahead)
            .await?;

        let today_utc = self.query_utc_today().await?;
        let schemas: Vec<String> = DEFAULT_APP_SCHEMAS.iter().map(|s| (*s).to_string()).collect();

        let parents = self
            .client
            .query(
                "SELECT n.nspname::text AS schema_name, c.relname::text AS table_name \
                 FROM pg_catalog.pg_partitioned_table pt \
                 JOIN pg_catalog.pg_class c ON c.oid = pt.partrelid \
                 JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = ANY($1) \
                   AND pt.partstrat = 'r' \
                 ORDER BY n.nspname ASC, c.relname ASC",
                &[&schemas],
            )
            .await
            .map_err(|e| err_query_failed(format!("discover partitioned Fact Ledgers failed: {e}")))?;

        for parent in parents {
            let schema_name: String = parent.get(0);
            let table_name: String = parent.get(1);
            let parent_fq = format!("{schema_name}.{table_name}");

            let leaf_rows = self
                .client
                .query(
                    "SELECT pg_catalog.pg_get_expr(c.relpartbound, c.oid)::text \
                     FROM pg_catalog.pg_inherits i \
                     JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid \
                     JOIN pg_catalog.pg_class p ON p.oid = i.inhparent \
                     JOIN pg_catalog.pg_namespace pn ON pn.oid = p.relnamespace \
                     WHERE pn.nspname = $1 AND p.relname = $2 \
                     ORDER BY c.relname ASC",
                    &[&schema_name, &table_name],
                )
                .await
                .map_err(|e| {
                    err_query_failed(format!(
                        "inspect leaf bounds for {parent_fq} failed: {e}"
                    ))
                })?;

            let parsed_bounds: Vec<ParsedPartitionBound> = leaf_rows
                .iter()
                .filter_map(|r| r.get::<_, Option<String>>(0))
                .filter_map(|expr| parse_partition_bound(&expr))
                .collect();

            let interval = infer_partition_interval(&parsed_bounds);
            let planned = plan_ledger_partitions(&table_name, today_utc, interval, opts.months_ahead);

            for plan in planned {
                self.client
                    .execute(
                        "SELECT runtime.ensure_ledger_partition( \
                            $1::text::regclass, \
                            $2::text, \
                            $3::text, \
                            $4::text::timestamptz, \
                            $5::text::timestamptz \
                         )",
                        &[
                            &parent_fq,
                            &schema_name,
                            &plan.leaf_table,
                            &plan.from_iso,
                            &plan.to_iso,
                        ],
                    )
                    .await
                    .map_err(|e| {
                        err_query_failed(format!(
                            "ensure_ledger_partition({parent_fq}, {}) failed: {e}",
                            plan.leaf_table
                        ))
                    })?;

                results.push(RolloverRow {
                    target: parent_fq.clone(),
                    partition: plan.leaf_table,
                    interval: plan.interval.as_str().to_string(),
                    from: plan.from_iso,
                    to: plan.to_iso,
                    action: "ensured".to_string(),
                });
            }
        }

        if let Some(prokind) = partman_prokind {
            let leaf_count: i32 = match select_partman_maintenance_mode(&prokind)? {
                PartmanMaintenanceMode::ProcedureThenEnforce => {
                    self.client
                        .batch_execute("CALL partman.run_maintenance();")
                        .await
                        .map_err(|e| {
                            err_query_failed(format!("CALL partman.run_maintenance() failed: {e}"))
                        })?;

                    self.client
                        .query_one(
                            "SELECT seam_partman.enforce_leaf_immutability_triggers()",
                            &[],
                        )
                        .await
                        .map_err(|e| {
                            err_query_failed(format!(
                                "seam_partman.enforce_leaf_immutability_triggers() failed: {e}"
                            ))
                        })?
                        .get(0)
                }
                PartmanMaintenanceMode::AtomicFunctionTransaction => {
                    self.client.batch_execute("BEGIN;").await.map_err(|e| {
                        err_query_failed(format!(
                            "BEGIN for atomic partman maintenance failed: {e}"
                        ))
                    })?;

                    let tx_res: Result<i32, OperatorError> = async {
                        self.client
                            .execute("SELECT partman.run_maintenance()", &[])
                            .await
                            .map_err(|e| {
                                err_query_failed(format!(
                                    "SELECT partman.run_maintenance() failed: {e}"
                                ))
                            })?;

                        let count: i32 = self
                            .client
                            .query_one(
                                "SELECT seam_partman.enforce_leaf_immutability_triggers()",
                                &[],
                            )
                            .await
                            .map_err(|e| {
                                err_query_failed(format!(
                                    "seam_partman.enforce_leaf_immutability_triggers() failed: {e}"
                                ))
                            })?
                            .get(0);
                        Ok(count)
                    }
                    .await;

                    match tx_res {
                        Ok(count) => {
                            if let Err(e) = self.client.batch_execute("COMMIT;").await {
                                let _ = self.client.batch_execute("ROLLBACK;").await;
                                return Err(err_query_failed(format!(
                                    "COMMIT for atomic partman maintenance failed: {e}"
                                )));
                            }
                            count
                        }
                        Err(err) => {
                            let _ = self.client.batch_execute("ROLLBACK;").await;
                            return Err(err);
                        }
                    }
                }
            };

            results.push(RolloverRow {
                target: "seam_partman.audit_fact".to_string(),
                partition: format!("partman_adapter({leaf_count} leaves)"),
                interval: "partman".to_string(),
                from: String::new(),
                to: String::new(),
                action: "partman_maintenance".to_string(),
            });
        }

        Ok(results)
    }

    /// Detaches an expired Fact Ledger partition OUTSIDE any transaction block using
    /// `DETACH PARTITION CONCURRENTLY` (or `FINALIZE` with `--finalize`).
    pub async fn detach(&self, opts: &DetachOptions) -> Result<Vec<DetachRow>, OperatorError> {
        self.enter_migration_owner_role().await?;
        let res = self.detach_inner(opts).await;
        self.reset_role_best_effort().await;
        res
    }

    async fn detach_inner(&self, opts: &DetachOptions) -> Result<Vec<DetachRow>, OperatorError> {
        let parent_fq = format!("{}.{}", opts.schema, opts.table);

        self.client
            .batch_execute("SET TIME ZONE 'UTC';")
            .await
            .map_err(|e| err_query_failed(format!("set UTC timezone failed: {e}")))?;

        // 1. Verify zero DEFAULT partition exists on parent table.
        let has_default: bool = self
            .client
            .query_one(
                "SELECT EXISTS( \
                    SELECT 1 \
                    FROM pg_catalog.pg_inherits i \
                    JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid \
                    JOIN pg_catalog.pg_class p ON p.oid = i.inhparent \
                    JOIN pg_catalog.pg_namespace pn ON pn.oid = p.relnamespace \
                    WHERE pn.nspname = $1 \
                      AND p.relname = $2 \
                      AND pg_catalog.pg_get_expr(c.relpartbound, c.oid) = 'DEFAULT' \
                 )",
                &[&opts.schema, &opts.table],
            )
            .await
            .map_err(|e| {
                err_query_failed(format!("check DEFAULT partition on {parent_fq} failed: {e}"))
            })?
            .get(0);

        if has_default {
            return Err(err_detach_default_partition(&parent_fq));
        }

        // 2. Verify target leaf partition exists, read its partition bound, and verify independent
        // A3 ENABLE ALWAYS triggers (tgparentid = 0, tgenabled = 'A', canonical PGaAF guard
        // function) for BOTH BEFORE UPDATE/DELETE FOR EACH ROW and BEFORE TRUNCATE FOR EACH STATEMENT.
        let trig_sql = format!(
            "SELECT \
                COALESCE(pg_catalog.pg_get_expr(c.relpartbound, c.oid)::text, '') AS bound_expr, \
                {A3_TRIGGER_SELECT_COLS} \
             FROM pg_catalog.pg_inherits i \
             JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid \
             JOIN pg_catalog.pg_namespace cn ON cn.oid = c.relnamespace \
             JOIN pg_catalog.pg_class p ON p.oid = i.inhparent \
             JOIN pg_catalog.pg_namespace pn ON pn.oid = p.relnamespace \
             LEFT JOIN pg_catalog.pg_trigger t ON t.tgrelid = c.oid \
             LEFT JOIN pg_catalog.pg_proc tp ON tp.oid = t.tgfoid \
             LEFT JOIN pg_catalog.pg_namespace tpn ON tpn.oid = tp.pronamespace \
             WHERE pn.nspname = $1 \
               AND p.relname = $2 \
               AND cn.nspname = $1 \
               AND c.relname = $3 \
             GROUP BY c.oid, c.relpartbound"
        );
        let trig_row = self
            .client
            .query_opt(&trig_sql, &[&opts.schema, &opts.table, &opts.partition])
            .await
            .map_err(|e| {
                err_query_failed(format!(
                    "verify A3 triggers on {}.{} failed: {e}",
                    opts.schema, opts.partition
                ))
            })?;

        let Some(row) = trig_row else {
            return Err(err_query_failed(format!(
                "Partition '{}.{}' is not attached to parent '{parent_fq}'.",
                opts.schema, opts.partition
            )));
        };

        let bound_expr: String = row.get(0);
        let has_row_update_always: bool = row.get(1);
        let has_row_delete_always: bool = row.get(2);
        let has_stmt_truncate_always: bool = row.get(3);

        if !(has_row_update_always && has_row_delete_always && has_stmt_truncate_always) {
            return Err(err_detach_trigger_missing(&opts.partition));
        }

        // 3. Unless --finalize is passed (recovering an already-pending detach), verify the leaf's
        // upper bound is in the past (clock_timestamp() >= upper_bound); reject active, future,
        // DEFAULT, or unparseable bounds fail-closed.
        if !opts.finalize {
            let Some((_, upper_bound_lit)) = extract_range_bound_literals(&bound_expr) else {
                return Err(err_detach_partition_not_expired(&opts.partition, &bound_expr));
            };
            if !matches!(
                parse_partition_bound(&bound_expr),
                Some(ParsedPartitionBound::Range { .. })
            ) {
                return Err(err_detach_partition_not_expired(&opts.partition, &bound_expr));
            }
            let is_expired: bool = self
                .client
                .query_one(
                    "SELECT pg_catalog.clock_timestamp() >= $1::text::timestamptz",
                    &[&upper_bound_lit],
                )
                .await
                .map_err(|_| err_detach_partition_not_expired(&opts.partition, &bound_expr))?
                .get(0);
            if !is_expired {
                return Err(err_detach_partition_not_expired(&opts.partition, &bound_expr));
            }
        }

        // 4. Execute non-transactional DETACH PARTITION CONCURRENTLY (or FINALIZE).
        let (mode, sql) = if opts.finalize {
            (
                "finalize",
                format!(
                    "ALTER TABLE {}.{} DETACH PARTITION {}.{} FINALIZE",
                    opts.schema, opts.table, opts.schema, opts.partition
                ),
            )
        } else {
            (
                "concurrently",
                format!(
                    "ALTER TABLE {}.{} DETACH PARTITION {}.{} CONCURRENTLY",
                    opts.schema, opts.table, opts.schema, opts.partition
                ),
            )
        };

        self.client.batch_execute(&sql).await.map_err(|e| {
            err_query_failed(format!(
                "ALTER TABLE {parent_fq} DETACH PARTITION {}.{} {mode} failed: {e}",
                opts.schema, opts.partition
            ))
        })?;

        Ok(vec![DetachRow {
            schema: opts.schema.clone(),
            table: opts.table.clone(),
            partition: opts.partition.clone(),
            mode: mode.to_string(),
            status: "detached".to_string(),
        }])
    }

    /// Reports active, upcoming, and overdue partitions plus `tgenabled = 'A'` leaf trigger coverage.
    pub async fn status(&self, opts: &StatusOptions) -> Result<Vec<PartitionStatusRow>, OperatorError> {
        self.client
            .batch_execute("SET TIME ZONE 'UTC';")
            .await
            .map_err(|e| err_query_failed(format!("set UTC timezone failed: {e}")))?;

        let today_utc = self.query_utc_today().await?;
        let schemas: Vec<String> = match &opts.schema {
            Some(s) => vec![s.clone()],
            None => DEFAULT_STATUS_SCHEMAS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        };

        let status_sql = format!(
            "SELECT \
                pn.nspname::text AS schema_name, \
                p.relname::text AS parent_table, \
                c.relname::text AS partition_name, \
                COALESCE(pg_catalog.pg_get_expr(c.relpartbound, c.oid)::text, '') AS bound_expr, \
                i.inhdetachpending AS detach_pending, \
                {A3_TRIGGER_SELECT_COLS} \
             FROM pg_catalog.pg_partitioned_table pt \
             JOIN pg_catalog.pg_class p ON p.oid = pt.partrelid \
             JOIN pg_catalog.pg_namespace pn ON pn.oid = p.relnamespace \
             JOIN pg_catalog.pg_inherits i ON i.inhparent = p.oid \
             JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid \
             LEFT JOIN pg_catalog.pg_trigger t ON t.tgrelid = c.oid \
             LEFT JOIN pg_catalog.pg_proc tp ON tp.oid = t.tgfoid \
             LEFT JOIN pg_catalog.pg_namespace tpn ON tpn.oid = tp.pronamespace \
             WHERE pn.nspname = ANY($1) \
             GROUP BY pn.nspname, p.relname, c.relname, c.relpartbound, c.oid, i.inhdetachpending \
             ORDER BY pn.nspname ASC, p.relname ASC, c.relname ASC"
        );
        let rows = self
            .client
            .query(&status_sql, &[&schemas])
            .await
            .map_err(|e| err_query_failed(format!("query partition status failed: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let bound_expr: String = r.get(3);
                let detach_pending: bool = r.get(4);
                let has_row_update_always: bool = r.get(5);
                let has_row_delete_always: bool = r.get(6);
                let has_stmt_truncate_always: bool = r.get(7);
                let row_update_delete_always = has_row_update_always && has_row_delete_always;
                let a3_triggers_always = row_update_delete_always && has_stmt_truncate_always;
                let parsed = parse_partition_bound(&bound_expr);
                let state = classify_partition_state(parsed.as_ref(), detach_pending, today_utc);

                PartitionStatusRow {
                    schema: r.get(0),
                    parent_table: r.get(1),
                    partition: r.get(2),
                    bound: bound_expr,
                    state: state.to_string(),
                    detach_pending,
                    row_update_delete_always,
                    stmt_truncate_always: has_stmt_truncate_always,
                    a3_triggers_always,
                }
            })
            .collect())
    }
}
