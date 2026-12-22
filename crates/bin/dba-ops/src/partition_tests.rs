#![forbid(unsafe_code)]

use super::*;

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|v| (*v).to_string()).collect()
}

#[test]
fn parse_partition_rollover_defaults_overrides_and_bounds() {
    let default_cmd = parse_partition_args(&s(&[
        "rollover",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
    ]))
    .expect("default rollover args");

    assert_eq!(
        default_cmd,
        PartitionCommand::Rollover(RolloverOptions {
            dsn: "postgres://postgres:pw@127.0.0.1:55432/db".to_string(),
            days_ahead: 14,
            months_ahead: 2,
            partman_adapter: false,
            timeouts: SessionTimeouts::default(),
            format: OutputFormat::Json,
        })
    );

    let custom_cmd = parse_partition_args(&s(&[
        "rollover",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
        "--days-ahead",
        "30",
        "--months-ahead",
        "6",
        "--partman-adapter",
        "--lock-timeout",
        "2500",
        "--statement-timeout",
        "45000",
        "--format",
        "table",
    ]))
    .expect("custom rollover args");

    assert_eq!(
        custom_cmd,
        PartitionCommand::Rollover(RolloverOptions {
            dsn: "postgres://postgres:pw@127.0.0.1:55432/db".to_string(),
            days_ahead: 30,
            months_ahead: 6,
            partman_adapter: true,
            timeouts: SessionTimeouts {
                lock_timeout_ms: 2_500,
                statement_timeout_ms: 45_000,
            },
            format: OutputFormat::Table,
        })
    );

    let bad_days = parse_partition_args(&s(&[
        "rollover",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
        "--days-ahead",
        "400",
    ]))
    .expect_err("days-ahead > 365 rejected");
    assert_eq!(bad_days.code, ERR_PARTITION_INVALID_ARGS);

    let bad_months = parse_partition_args(&s(&[
        "rollover",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
        "--months-ahead",
        "-1",
    ]))
    .expect_err("negative months-ahead rejected");
    assert_eq!(bad_months.code, ERR_PARTITION_INVALID_ARGS);
}

#[test]
fn parse_partition_detach_and_status_validate_identifiers() {
    let detach = parse_partition_args(&s(&[
        "detach",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
        "--table",
        "desk.work_item_fact",
        "--partition",
        "work_item_fact_2025",
        "--finalize",
        "--lock-timeout",
        "3000",
        "--statement-timeout",
        "60000",
        "--format",
        "table",
    ]))
    .expect("valid detach args");

    assert_eq!(
        detach,
        PartitionCommand::Detach(DetachOptions {
            dsn: "postgres://postgres:pw@127.0.0.1:55432/db".to_string(),
            schema: "desk".to_string(),
            table: "work_item_fact".to_string(),
            partition: "work_item_fact_2025".to_string(),
            finalize: true,
            timeouts: SessionTimeouts {
                lock_timeout_ms: 3_000,
                statement_timeout_ms: 60_000,
            },
            format: OutputFormat::Table,
        })
    );

    let bad_table = parse_partition_args(&s(&[
        "detach",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
        "--table",
        "desk.work_item_fact; DROP TABLE x",
        "--partition",
        "work_item_fact_2025",
    ]))
    .expect_err("unsafe table rejected");
    assert_eq!(bad_table.code, ERR_PARTITION_INVALID_ARGS);

    let bad_part = parse_partition_args(&s(&[
        "detach",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
        "--table",
        "desk.work_item_fact",
        "--partition",
        "BadUpper",
    ]))
    .expect_err("unsafe partition ident rejected");
    assert_eq!(bad_part.code, ERR_PARTITION_INVALID_ARGS);

    let status = parse_partition_args(&s(&[
        "status",
        "--dsn",
        "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
        "--schema",
        "desk",
    ]))
    .expect("valid status args");

    assert_eq!(
        status,
        PartitionCommand::Status(StatusOptions {
            dsn: "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db".to_string(),
            schema: Some("desk".to_string()),
            timeouts: SessionTimeouts::default(),
            format: OutputFormat::Json,
        })
    );
}

#[test]
fn parse_bounds_infer_intervals_and_plan_upcoming_partitions() {
    let yearly_bound = parse_partition_bound(
        "FOR VALUES FROM ('2025-01-01 00:00:00+00') TO ('2026-01-01 00:00:00+00')",
    )
    .expect("yearly bound");
    assert_eq!(
        yearly_bound,
        ParsedPartitionBound::Range {
            from: UtcDate::new(2025, 1, 1),
            to: UtcDate::new(2026, 1, 1),
        }
    );
    assert_eq!(
        infer_partition_interval(std::slice::from_ref(&yearly_bound)),
        PartitionInterval::Yearly
    );

    let monthly_bound = parse_partition_bound(
        "FOR VALUES FROM ('2026-11-01 00:00:00+00') TO ('2026-12-01 00:00:00+00')",
    )
    .expect("monthly bound");
    assert_eq!(
        infer_partition_interval(std::slice::from_ref(&monthly_bound)),
        PartitionInterval::Monthly
    );

    assert_eq!(
        parse_partition_bound("DEFAULT"),
        Some(ParsedPartitionBound::Default)
    );

    let today = UtcDate::new(2026, 12, 22);
    let yearly_plan =
        plan_ledger_partitions("work_item_fact", today, PartitionInterval::Yearly, 2);
    assert_eq!(yearly_plan.len(), 2);
    assert_eq!(yearly_plan[0].leaf_table, "work_item_fact_2026");
    assert_eq!(yearly_plan[0].from_iso, "2026-01-01 00:00:00+00");
    assert_eq!(yearly_plan[0].to_iso, "2027-01-01 00:00:00+00");
    assert_eq!(yearly_plan[1].leaf_table, "work_item_fact_2027");
    assert_eq!(yearly_plan[1].from_iso, "2027-01-01 00:00:00+00");
    assert_eq!(yearly_plan[1].to_iso, "2028-01-01 00:00:00+00");

    let monthly_plan = plan_ledger_partitions("audit_fact", today, PartitionInterval::Monthly, 2);
    assert_eq!(monthly_plan.len(), 3);
    assert_eq!(monthly_plan[0].leaf_table, "audit_fact_2026_12");
    assert_eq!(monthly_plan[1].leaf_table, "audit_fact_2027_01");
    assert_eq!(monthly_plan[2].leaf_table, "audit_fact_2027_02");
    assert_eq!(monthly_plan[2].from_iso, "2027-02-01 00:00:00+00");
    assert_eq!(monthly_plan[2].to_iso, "2027-03-01 00:00:00+00");

    assert_eq!(
        classify_partition_state(Some(&yearly_bound), false, today),
        "overdue"
    );
    assert_eq!(
        classify_partition_state(
            Some(&ParsedPartitionBound::Range {
                from: UtcDate::new(2026, 1, 1),
                to: UtcDate::new(2027, 1, 1),
            }),
            false,
            today,
        ),
        "active"
    );
    assert_eq!(
        classify_partition_state(
            Some(&ParsedPartitionBound::Range {
                from: UtcDate::new(2027, 1, 1),
                to: UtcDate::new(2028, 1, 1),
            }),
            false,
            today,
        ),
        "upcoming"
    );
    assert_eq!(
        classify_partition_state(Some(&yearly_bound), true, today),
        "pending_detach"
    );
}

#[test]
fn error_codes_messages_and_json_table_formatting_match_spec() {
    let e_role = err_migration_role_required();
    assert_eq!(e_role.code, ERR_MIGRATION_ROLE_REQUIRED);
    assert_eq!(
        e_role.message,
        "Partition DDL requires 'pgaaf_migration_owner'. Connect with $MIGRATION_DSN and retry."
    );

    let e_partman = err_partman_seam_absent();
    assert_eq!(e_partman.code, ERR_PARTMAN_SEAM_ABSENT);
    assert_eq!(
        e_partman.message,
        "Gate 5 seam_partman is absent from this database. Remove --partman-adapter for Core rollover, or install seam_partman first."
    );

    let e_trig = err_detach_trigger_missing("work_item_fact_2025");
    assert_eq!(e_trig.code, ERR_DETACH_TRIGGER_MISSING);
    assert_eq!(
        e_trig.message,
        "Partition 'work_item_fact_2025' lacks required A3 ENABLE ALWAYS triggers (tgenabled='A'). Attach leaf immutability triggers before detaching."
    );

    let status_rows = vec![PartitionStatusRow {
        schema: "desk".to_string(),
        parent_table: "work_item_fact".to_string(),
        partition: "work_item_fact_2026".to_string(),
        bound: "FOR VALUES FROM ('2026-01-01 00:00:00+00') TO ('2027-01-01 00:00:00+00')"
            .to_string(),
        state: "active".to_string(),
        detach_pending: false,
        row_update_delete_always: true,
        stmt_truncate_always: true,
        a3_triggers_always: true,
    }];

    let json_out = format_status_output(&status_rows, OutputFormat::Json).expect("json");
    let parsed: serde_json::Value = serde_json::from_str(&json_out).expect("valid json");
    assert_eq!(parsed["command"], "partition status");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["rows"][0]["a3_triggers_always"], true);

    let table_out = format_status_output(&status_rows, OutputFormat::Table).expect("table");
    assert!(table_out.contains("work_item_fact_2026"));
    assert!(table_out.contains("a3_triggers_always"));
}

#[tokio::test]
async fn non_loopback_partition_rollover_and_detach_fail_closed_with_mtls_required() {
    let non_mtls_dsn = "postgres://pgaaf_migration_owner:pw@db.prod.internal:5432/pgaaf";
    let partial_tls_dsn =
        "postgres://pgaaf_migration_owner:pw@db.prod.internal:5432/pgaaf?sslmode=verify-full";

    let rollover_err = run_partition_command(&s(&["rollover", "--dsn", non_mtls_dsn]))
        .await
        .expect_err("non-loopback rollover without mTLS must fail closed");
    assert_eq!(rollover_err.code, crate::inspect::ERR_OPERATOR_MTLS_REQUIRED);

    let detach_err = run_partition_command(&s(&[
        "detach",
        "--dsn",
        partial_tls_dsn,
        "--table",
        "desk.work_item_fact",
        "--partition",
        "work_item_fact_2025",
    ]))
    .await
    .expect_err("non-loopback detach missing client certs must fail closed");
    assert_eq!(detach_err.code, crate::inspect::ERR_OPERATOR_MTLS_REQUIRED);
}

#[test]
fn a3_trigger_query_requires_independent_leaf_triggers_and_canonical_guard_functions() {
    assert!(A3_TRIGGER_SELECT_COLS.contains("t.tgparentid = 0"));
    assert!(A3_TRIGGER_SELECT_COLS.contains("tpn.nspname = 'runtime'"));
    assert!(A3_TRIGGER_SELECT_COLS.contains("tp.proname = 'forbid_ledger_mutation'"));
    assert!(A3_TRIGGER_SELECT_COLS.contains("tpn.nspname = 'seam_partman'"));
    assert!(A3_TRIGGER_SELECT_COLS.contains("tp.proname = 'forbid_fact_mutation'"));

    assert!(is_supported_a3_immutability_guard(
        "runtime",
        "forbid_ledger_mutation"
    ));
    assert!(is_supported_a3_immutability_guard(
        "seam_partman",
        "forbid_fact_mutation"
    ));
    assert!(!is_supported_a3_immutability_guard(
        "public",
        "audit_trigger"
    ));
    assert!(!is_supported_a3_immutability_guard(
        "desk",
        "forbid_ledger_mutation"
    ));
    assert!(!is_supported_a3_immutability_guard(
        "runtime",
        "other_trigger_fn"
    ));
}

#[test]
fn partman_maintenance_mode_wraps_functions_atomically_and_calls_procedures() {
    assert_eq!(
        select_partman_maintenance_mode("f").expect("function prokind"),
        PartmanMaintenanceMode::AtomicFunctionTransaction
    );
    assert_eq!(
        select_partman_maintenance_mode("p").expect("procedure prokind"),
        PartmanMaintenanceMode::ProcedureThenEnforce
    );
    let err = select_partman_maintenance_mode("a").expect_err("aggregate prokind rejected");
    assert_eq!(err.code, ERR_PARTITION_QUERY_FAILED);
}

#[test]
fn detach_expiration_guard_rejects_active_future_default_and_unparseable_bounds() {
    let today = UtcDate::new(2026, 6, 15);

    // Expired partition (upper bound in the past) succeeds.
    assert!(
        ensure_partition_expired_for_detach(
            "work_item_fact_2025",
            "FOR VALUES FROM ('2025-01-01 00:00:00+00') TO ('2026-01-01 00:00:00+00')",
            today,
        )
        .is_ok()
    );

    // Active partition (now < upper_bound) fails closed.
    let active_err = ensure_partition_expired_for_detach(
        "work_item_fact_2026",
        "FOR VALUES FROM ('2026-01-01 00:00:00+00') TO ('2027-01-01 00:00:00+00')",
        today,
    )
    .expect_err("active partition must be rejected");
    assert_eq!(active_err.code, ERR_DETACH_PARTITION_NOT_EXPIRED);

    // Future partition fails closed.
    let future_err = ensure_partition_expired_for_detach(
        "work_item_fact_2027",
        "FOR VALUES FROM ('2027-01-01 00:00:00+00') TO ('2028-01-01 00:00:00+00')",
        today,
    )
    .expect_err("future partition must be rejected");
    assert_eq!(future_err.code, ERR_DETACH_PARTITION_NOT_EXPIRED);

    // DEFAULT and unparseable bounds fail closed.
    let default_err =
        ensure_partition_expired_for_detach("work_item_fact_default", "DEFAULT", today)
            .expect_err("DEFAULT partition must be rejected");
    assert_eq!(default_err.code, ERR_DETACH_PARTITION_NOT_EXPIRED);

    let unparseable_err =
        ensure_partition_expired_for_detach("work_item_fact_weird", "FOR VALUES IN (1)", today)
            .expect_err("unparseable bound must be rejected");
    assert_eq!(unparseable_err.code, ERR_DETACH_PARTITION_NOT_EXPIRED);
}

#[test]
fn rollover_and_detach_reject_invalid_session_timeout_bounds() {
    let bad_rollover = parse_partition_args(&s(&[
        "rollover",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
        "--lock-timeout",
        "0",
    ]))
    .expect_err("zero lock-timeout must fail");
    assert_eq!(bad_rollover.code, ERR_PARTITION_INVALID_ARGS);

    let bad_detach = parse_partition_args(&s(&[
        "detach",
        "--dsn",
        "postgres://postgres:pw@127.0.0.1:55432/db",
        "--table",
        "desk.work_item_fact",
        "--partition",
        "work_item_fact_2025",
        "--statement-timeout",
        "99999999",
    ]))
    .expect_err("excessive statement-timeout must fail");
    assert_eq!(bad_detach.code, ERR_PARTITION_INVALID_ARGS);
}
