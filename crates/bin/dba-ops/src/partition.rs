#![forbid(unsafe_code)]

use crate::inspect::{
    DEFAULT_APP_SCHEMAS, DIRECT_OPERATOR_ROLE, EXIT_OK, EXIT_OPERATIONAL_ERROR, InspectOutput,
    OperatorError, OutputFormat, SessionTimeouts, apply_operator_session_timeouts,
    format_json_envelope, parse_format_with, parse_timeouts_with, render_ascii_table,
    validate_operator_dsn_mtls, verify_direct_operator_preflight, verify_post_connect_mtls,
};
use crate::{flag_value, has_flag, is_safe_ident};
use pgaaf_strata::tokio_postgres;
use serde::Serialize;

pub const MIGRATION_OWNER_ROLE: &str = "pgaaf_migration_owner";
pub const DEFAULT_DAYS_AHEAD: i32 = 14;
pub const MAX_DAYS_AHEAD: i32 = 365;
pub const DEFAULT_MONTHS_AHEAD: i32 = 2;
pub const MAX_MONTHS_AHEAD: i32 = 60;
pub const DEFAULT_STATUS_SCHEMAS: &[&str] = &["runtime", "desk", "atelier", "b3zl"];

pub const ERR_MIGRATION_ROLE_REQUIRED: &str = "ERR_MIGRATION_ROLE_REQUIRED";
pub const ERR_PARTMAN_SEAM_ABSENT: &str = "ERR_PARTMAN_SEAM_ABSENT";
pub const ERR_DETACH_TRIGGER_MISSING: &str = "ERR_DETACH_TRIGGER_MISSING";
pub const ERR_DETACH_DEFAULT_PARTITION: &str = "ERR_DETACH_DEFAULT_PARTITION";
pub const ERR_DETACH_PARTITION_NOT_EXPIRED: &str = "ERR_DETACH_PARTITION_NOT_EXPIRED";
pub const ERR_PARTITION_INVALID_ARGS: &str = "ERR_PARTITION_INVALID_ARGS";
pub const ERR_PARTITION_CONNECT_FAILED: &str = "ERR_PARTITION_CONNECT_FAILED";
pub const ERR_PARTITION_QUERY_FAILED: &str = "ERR_PARTITION_QUERY_FAILED";

pub const HELP_PARTITION_OVERVIEW: &str = "\
dba-ops partition <rollover|detach|status> --dsn DSN [OPTIONS]
  rollover  Create future idempotency (--days-ahead 14) and Fact Ledger partitions (--months-ahead 2 or next year) as pgaaf_migration_owner.
  detach    Detach an expired Fact Ledger partition concurrently outside any transaction block using SET ROLE pgaaf_migration_owner and RESET ROLE. Pass --finalize to finish a PENDING DETACH state.
  status    Report active, upcoming, and overdue partitions with tgenabled = 'A' leaf trigger coverage as JSON.";

pub const HELP_PARTITION_ROLLOVER: &str = "\
dba-ops partition rollover --dsn MIGRATION_DSN [--days-ahead N] [--months-ahead N] [--partman-adapter] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Create future idempotency (--days-ahead 14) and Fact Ledger partitions (--months-ahead 2 or next year) as pgaaf_migration_owner.";

pub const HELP_PARTITION_DETACH: &str = "\
dba-ops partition detach --dsn MIGRATION_DSN --table SCHEMA.TABLE --partition NAME [--finalize] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Detach an expired Fact Ledger partition concurrently outside any transaction block using SET ROLE pgaaf_migration_owner and RESET ROLE. Pass --finalize to finish a PENDING DETACH state.";

pub const HELP_PARTITION_STATUS: &str = "\
dba-ops partition status --dsn DSN [--schema NAME] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Report active, upcoming, and overdue partitions with tgenabled = 'A' leaf trigger coverage as JSON.";

pub fn err_migration_role_required() -> OperatorError {
    OperatorError {
        code: ERR_MIGRATION_ROLE_REQUIRED,
        message: "Partition DDL requires 'pgaaf_migration_owner'. Connect with $MIGRATION_DSN and retry.".to_string(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_partman_seam_absent() -> OperatorError {
    OperatorError {
        code: ERR_PARTMAN_SEAM_ABSENT,
        message: "Gate 5 seam_partman is absent from this database. Remove --partman-adapter for Core rollover, or install seam_partman first.".to_string(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_detach_trigger_missing(partition_name: &str) -> OperatorError {
    OperatorError {
        code: ERR_DETACH_TRIGGER_MISSING,
        message: format!(
            "Partition '{partition_name}' lacks required A3 ENABLE ALWAYS triggers (tgenabled='A'). Attach leaf immutability triggers before detaching."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_detach_default_partition(parent_fq: &str) -> OperatorError {
    OperatorError {
        code: ERR_DETACH_DEFAULT_PARTITION,
        message: format!(
            "Parent table '{parent_fq}' has a DEFAULT partition. Remove or migrate the DEFAULT partition before detaching concurrently."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_detach_partition_not_expired(partition_name: &str, bound_expr: &str) -> OperatorError {
    OperatorError {
        code: ERR_DETACH_PARTITION_NOT_EXPIRED,
        message: format!(
            "Partition '{partition_name}' is not expired (bound: '{bound_expr}'). Wait until the partition upper bound is in the past, or pass --finalize only for a PENDING DETACH partition."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_invalid_args(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_PARTITION_INVALID_ARGS,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_connect_failed(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_PARTITION_CONNECT_FAILED,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_query_failed(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_PARTITION_QUERY_FAILED,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolloverOptions {
    pub dsn: String,
    pub days_ahead: i32,
    pub months_ahead: i32,
    pub partman_adapter: bool,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachOptions {
    pub dsn: String,
    pub schema: String,
    pub table: String,
    pub partition: String,
    pub finalize: bool,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusOptions {
    pub dsn: String,
    pub schema: Option<String>,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartitionCommand {
    Help(&'static str),
    Rollover(RolloverOptions),
    Detach(DetachOptions),
    Status(StatusOptions),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct UtcDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl UtcDate {
    pub const fn new(year: i32, month: u32, day: u32) -> Self {
        Self { year, month, day }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartitionInterval {
    Yearly,
    Monthly,
}

impl PartitionInterval {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Yearly => "yearly",
            Self::Monthly => "monthly",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedPartitionBound {
    Default,
    Range { from: UtcDate, to: UtcDate },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLedgerPartition {
    pub leaf_table: String,
    pub from_iso: String,
    pub to_iso: String,
    pub interval: PartitionInterval,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RolloverRow {
    pub target: String,
    pub partition: String,
    pub interval: String,
    pub from: String,
    pub to: String,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DetachRow {
    pub schema: String,
    pub table: String,
    pub partition: String,
    pub mode: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PartitionStatusRow {
    pub schema: String,
    pub parent_table: String,
    pub partition: String,
    pub bound: String,
    pub state: String,
    pub detach_pending: bool,
    pub row_update_delete_always: bool,
    pub stmt_truncate_always: bool,
    pub a3_triggers_always: bool,
}

/// Shared A3 `tgenabled = 'A'` independent leaf trigger (`tgparentid = 0`) coverage SELECT
/// columns (`BEFORE UPDATE/DELETE` row trigger + `BEFORE TRUNCATE` statement trigger backed by
/// PGaAF's `runtime.forbid_ledger_mutation` or `seam_partman.forbid_fact_mutation`) used by both
/// `detach` and `status`.
const A3_TRIGGER_SELECT_COLS: &str = "\
    COALESCE(BOOL_OR( \
        NOT t.tgisinternal \
        AND t.tgparentid = 0 \
        AND t.tgenabled = 'A' \
        AND ( \
            (tpn.nspname = 'runtime' AND tp.proname = 'forbid_ledger_mutation') \
            OR (tpn.nspname = 'seam_partman' AND tp.proname = 'forbid_fact_mutation') \
        ) \
        AND (t.tgtype & 1) <> 0 \
        AND (t.tgtype & 2) <> 0 \
        AND (t.tgtype & 16) <> 0 \
    ), false) AS has_row_update_always, \
    COALESCE(BOOL_OR( \
        NOT t.tgisinternal \
        AND t.tgparentid = 0 \
        AND t.tgenabled = 'A' \
        AND ( \
            (tpn.nspname = 'runtime' AND tp.proname = 'forbid_ledger_mutation') \
            OR (tpn.nspname = 'seam_partman' AND tp.proname = 'forbid_fact_mutation') \
        ) \
        AND (t.tgtype & 1) <> 0 \
        AND (t.tgtype & 2) <> 0 \
        AND (t.tgtype & 8) <> 0 \
    ), false) AS has_row_delete_always, \
    COALESCE(BOOL_OR( \
        NOT t.tgisinternal \
        AND t.tgparentid = 0 \
        AND t.tgenabled = 'A' \
        AND ( \
            (tpn.nspname = 'runtime' AND tp.proname = 'forbid_ledger_mutation') \
            OR (tpn.nspname = 'seam_partman' AND tp.proname = 'forbid_fact_mutation') \
        ) \
        AND (t.tgtype & 1) = 0 \
        AND (t.tgtype & 2) <> 0 \
        AND (t.tgtype & 32) <> 0 \
    ), false) AS has_stmt_truncate_always";

/// Returns `true` iff `(schema, func)` is one of the canonical PGaAF A3 immutability guard
/// trigger functions (`runtime.forbid_ledger_mutation` or `seam_partman.forbid_fact_mutation`).
pub fn is_supported_a3_immutability_guard(schema: &str, func: &str) -> bool {
    matches!(
        (schema, func),
        ("runtime", "forbid_ledger_mutation") | ("seam_partman", "forbid_fact_mutation")
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartmanMaintenanceMode {
    /// `partman.run_maintenance` is a function (`prokind = 'f'`): wrap maintenance and
    /// `seam_partman.enforce_leaf_immutability_triggers()` in one atomic transaction.
    AtomicFunctionTransaction,
    /// `partman.run_maintenance` is a procedure (`prokind = 'p'`): procedures manage their own
    /// transactions, so run `CALL` followed by `enforce_leaf_immutability_triggers()`.
    ProcedureThenEnforce,
}

pub fn select_partman_maintenance_mode(prokind: &str) -> Result<PartmanMaintenanceMode, OperatorError> {
    match prokind {
        "f" => Ok(PartmanMaintenanceMode::AtomicFunctionTransaction),
        "p" => Ok(PartmanMaintenanceMode::ProcedureThenEnforce),
        other => Err(err_query_failed(format!(
            "Unsupported partman.run_maintenance prokind '{other}'."
        ))),
    }
}

fn parse_format(args: &[String]) -> Result<OutputFormat, OperatorError> {
    parse_format_with(args, err_invalid_args)
}

fn parse_timeouts(args: &[String]) -> Result<SessionTimeouts, OperatorError> {
    parse_timeouts_with(args, err_invalid_args)
}

pub fn parse_days_ahead_value(raw: &str) -> Result<i32, OperatorError> {
    let n: i32 = raw.parse().map_err(|_| {
        err_invalid_args(format!(
            "Invalid --days-ahead value '{raw}'. Use an integer between 0 and {MAX_DAYS_AHEAD}."
        ))
    })?;
    if !(0..=MAX_DAYS_AHEAD).contains(&n) {
        return Err(err_invalid_args(format!(
            "--days-ahead must be between 0 and {MAX_DAYS_AHEAD}, got {n}."
        )));
    }
    Ok(n)
}

fn parse_months_ahead_value(raw: &str) -> Result<i32, OperatorError> {
    let n: i32 = raw.parse().map_err(|_| {
        err_invalid_args(format!(
            "Invalid --months-ahead value '{raw}'. Use an integer between 0 and {MAX_MONTHS_AHEAD}."
        ))
    })?;
    if !(0..=MAX_MONTHS_AHEAD).contains(&n) {
        return Err(err_invalid_args(format!(
            "--months-ahead must be between 0 and {MAX_MONTHS_AHEAD}, got {n}."
        )));
    }
    Ok(n)
}

pub fn parse_qualified_table(raw: &str) -> Result<(String, String), OperatorError> {
    let mut parts = raw.split('.');
    let schema = parts.next().unwrap_or("");
    let table = parts.next().unwrap_or("");
    if parts.next().is_some() || !is_safe_ident(schema) || !is_safe_ident(table) {
        return Err(err_invalid_args(format!(
            "Invalid --table '{raw}'. Expected SCHEMA.TABLE with safe lowercase SQL identifiers."
        )));
    }
    Ok((schema.to_string(), table.to_string()))
}

pub fn parse_partition_args(args: &[String]) -> Result<PartitionCommand, OperatorError> {
    if args.is_empty()
        || matches!(args[0].as_str(), "--help" | "-h" | "help")
    {
        return Ok(PartitionCommand::Help(HELP_PARTITION_OVERVIEW));
    }

    let sub = args[0].as_str();
    let rest = &args[1..];

    if has_flag(rest, "--help") || has_flag(rest, "-h") {
        let help = match sub {
            "rollover" => HELP_PARTITION_ROLLOVER,
            "detach" => HELP_PARTITION_DETACH,
            "status" => HELP_PARTITION_STATUS,
            _ => HELP_PARTITION_OVERVIEW,
        };
        return Ok(PartitionCommand::Help(help));
    }

    match sub {
        "rollover" => {
            let dsn = flag_value(rest, "--dsn")
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| err_invalid_args("Missing required --dsn MIGRATION_DSN."))?;
            let days_ahead = match flag_value(rest, "--days-ahead") {
                Some(raw) => parse_days_ahead_value(&raw)?,
                None => DEFAULT_DAYS_AHEAD,
            };
            let months_ahead = match flag_value(rest, "--months-ahead") {
                Some(raw) => parse_months_ahead_value(&raw)?,
                None => DEFAULT_MONTHS_AHEAD,
            };
            let partman_adapter = has_flag(rest, "--partman-adapter");
            let timeouts = parse_timeouts(rest)?;
            let format = parse_format(rest)?;
            Ok(PartitionCommand::Rollover(RolloverOptions {
                dsn,
                days_ahead,
                months_ahead,
                partman_adapter,
                timeouts,
                format,
            }))
        }
        "detach" => {
            let dsn = flag_value(rest, "--dsn")
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| err_invalid_args("Missing required --dsn MIGRATION_DSN."))?;
            let raw_table = flag_value(rest, "--table")
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| err_invalid_args("Missing required --table SCHEMA.TABLE."))?;
            let (schema, table) = parse_qualified_table(&raw_table)?;
            let partition = flag_value(rest, "--partition")
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| err_invalid_args("Missing required --partition NAME."))?;
            if !is_safe_ident(&partition) {
                return Err(err_invalid_args(format!(
                    "Invalid --partition '{partition}'. Expected a safe lowercase SQL identifier."
                )));
            }
            let finalize = has_flag(rest, "--finalize");
            let timeouts = parse_timeouts(rest)?;
            let format = parse_format(rest)?;
            Ok(PartitionCommand::Detach(DetachOptions {
                dsn,
                schema,
                table,
                partition,
                finalize,
                timeouts,
                format,
            }))
        }
        "status" => {
            let dsn = flag_value(rest, "--dsn")
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| err_invalid_args("Missing required --dsn DSN."))?;
            let schema = match flag_value(rest, "--schema") {
                Some(s) => {
                    if !is_safe_ident(&s) {
                        return Err(err_invalid_args(format!(
                            "Invalid --schema '{s}'. Expected a safe lowercase SQL identifier."
                        )));
                    }
                    Some(s)
                }
                None => None,
            };
            let timeouts = parse_timeouts(rest)?;
            let format = parse_format(rest)?;
            Ok(PartitionCommand::Status(StatusOptions {
                dsn,
                schema,
                timeouts,
                format,
            }))
        }
        other => Err(err_invalid_args(format!(
            "Unknown partition subcommand '{other}'. Use rollover, detach, or status."
        ))),
    }
}

fn parse_iso_date_prefix(literal: &str) -> Option<UtcDate> {
    let trimmed = literal.trim();
    if trimmed.len() < 10 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i32 = trimmed[0..4].parse().ok()?;
    let month: u32 = trimmed[5..7].parse().ok()?;
    let day: u32 = trimmed[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(UtcDate::new(year, month, day))
}

fn extract_quoted_literal(s: &str) -> Option<&str> {
    let start = s.find('\'')?;
    let rest = &s[start + 1..];
    let end = rest.find('\'')?;
    Some(&rest[..end])
}

fn extract_range_bound_literals(expr: &str) -> Option<(&str, &str)> {
    let trimmed = expr.trim();
    let after_from = trimmed.strip_prefix("FOR VALUES FROM (")?;
    let (from_part, to_part) = after_from.split_once(") TO (")?;
    let from_lit = extract_quoted_literal(from_part)?;
    let to_lit = extract_quoted_literal(to_part)?;
    Some((from_lit, to_lit))
}

/// Parses a PostgreSQL `pg_get_expr(c.relpartbound, c.oid)` expression into a structured bound.
pub fn parse_partition_bound(expr: &str) -> Option<ParsedPartitionBound> {
    let trimmed = expr.trim();
    if trimmed.eq_ignore_ascii_case("DEFAULT") {
        return Some(ParsedPartitionBound::Default);
    }
    let (from_lit, to_lit) = extract_range_bound_literals(trimmed)?;
    let from = parse_iso_date_prefix(from_lit)?;
    let to = parse_iso_date_prefix(to_lit)?;
    Some(ParsedPartitionBound::Range { from, to })
}

/// Pure fail-closed check verifying that a leaf partition bound is a parseable RANGE whose upper
/// bound is on or before `today_utc` before starting `DETACH PARTITION CONCURRENTLY`.
pub fn ensure_partition_expired_for_detach(
    partition_name: &str,
    bound_expr: &str,
    today_utc: UtcDate,
) -> Result<(), OperatorError> {
    match parse_partition_bound(bound_expr) {
        Some(ParsedPartitionBound::Range { to, .. }) if today_utc >= to => Ok(()),
        _ => Err(err_detach_partition_not_expired(partition_name, bound_expr)),
    }
}

/// Infers yearly vs monthly partition interval from existing leaf partition bounds.
pub fn infer_partition_interval(bounds: &[ParsedPartitionBound]) -> PartitionInterval {
    for bound in bounds {
        if let ParsedPartitionBound::Range { from, to } = bound {
            let months = (to.year - from.year) * 12 + (to.month as i32 - from.month as i32);
            if months >= 12 {
                return PartitionInterval::Yearly;
            }
            if months >= 1 {
                return PartitionInterval::Monthly;
            }
        }
    }
    PartitionInterval::Monthly
}

pub fn add_months(year: i32, month: u32, delta_months: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta_months;
    let new_year = total.div_euclid(12);
    let new_month = (total.rem_euclid(12) + 1) as u32;
    (new_year, new_month)
}

/// Plans upcoming Fact Ledger partitions for a given parent table and inferred interval.
pub fn plan_ledger_partitions(
    table_name: &str,
    today_utc: UtcDate,
    interval: PartitionInterval,
    months_ahead: i32,
) -> Vec<PlannedLedgerPartition> {
    match interval {
        PartitionInterval::Yearly => {
            let (end_year_from_months, _) = add_months(today_utc.year, today_utc.month, months_ahead);
            let last_year = (today_utc.year + 1).max(end_year_from_months);
            (today_utc.year..=last_year)
                .map(|y| PlannedLedgerPartition {
                    leaf_table: format!("{table_name}_{y:04}"),
                    from_iso: format!("{y:04}-01-01 00:00:00+00"),
                    to_iso: format!("{:04}-01-01 00:00:00+00", y + 1),
                    interval: PartitionInterval::Yearly,
                })
                .collect()
        }
        PartitionInterval::Monthly => (0..=months_ahead)
            .map(|offset| {
                let (y, m) = add_months(today_utc.year, today_utc.month, offset);
                let (ny, nm) = add_months(y, m, 1);
                PlannedLedgerPartition {
                    leaf_table: format!("{table_name}_{y:04}_{m:02}"),
                    from_iso: format!("{y:04}-{m:02}-01 00:00:00+00"),
                    to_iso: format!("{ny:04}-{nm:02}-01 00:00:00+00"),
                    interval: PartitionInterval::Monthly,
                }
            })
            .collect(),
    }
}

/// Classifies a leaf partition's lifecycle state relative to `today_utc`.
pub fn classify_partition_state(
    bound: Option<&ParsedPartitionBound>,
    detach_pending: bool,
    today_utc: UtcDate,
) -> &'static str {
    if detach_pending {
        return "pending_detach";
    }
    match bound {
        Some(ParsedPartitionBound::Default) => "default",
        Some(ParsedPartitionBound::Range { from, to }) => {
            if today_utc < *from {
                "upcoming"
            } else if today_utc >= *to {
                "overdue"
            } else {
                "active"
            }
        }
        None => "unknown",
    }
}

pub fn format_rollover_output(
    rows: &[RolloverRow],
    format: OutputFormat,
) -> Result<String, OperatorError> {
    match format {
        OutputFormat::Json => format_json_envelope("partition rollover", true, rows),
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = rows
                .iter()
                .map(|r| {
                    vec![
                        r.target.clone(),
                        r.partition.clone(),
                        r.interval.clone(),
                        r.from.clone(),
                        r.to.clone(),
                        r.action.clone(),
                    ]
                })
                .collect();
            Ok(render_ascii_table(
                &["target", "partition", "interval", "from", "to", "action"],
                &table_rows,
            ))
        }
    }
}

pub fn format_detach_output(
    rows: &[DetachRow],
    format: OutputFormat,
) -> Result<String, OperatorError> {
    match format {
        OutputFormat::Json => format_json_envelope("partition detach", true, rows),
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = rows
                .iter()
                .map(|r| {
                    vec![
                        r.schema.clone(),
                        r.table.clone(),
                        r.partition.clone(),
                        r.mode.clone(),
                        r.status.clone(),
                    ]
                })
                .collect();
            Ok(render_ascii_table(
                &["schema", "table", "partition", "mode", "status"],
                &table_rows,
            ))
        }
    }
}

pub fn format_status_output(
    rows: &[PartitionStatusRow],
    format: OutputFormat,
) -> Result<String, OperatorError> {
    match format {
        OutputFormat::Json => format_json_envelope("partition status", true, rows),
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = rows
                .iter()
                .map(|r| {
                    vec![
                        r.schema.clone(),
                        r.parent_table.clone(),
                        r.partition.clone(),
                        r.state.clone(),
                        r.a3_triggers_always.to_string(),
                        r.detach_pending.to_string(),
                    ]
                })
                .collect();
            Ok(render_ascii_table(
                &[
                    "schema",
                    "parent_table",
                    "partition",
                    "state",
                    "a3_triggers_always",
                    "detach_pending",
                ],
                &table_rows,
            ))
        }
    }
}

#[path = "partition_exec.rs"]
mod partition_exec;

pub use partition_exec::PartitionRollover;

pub async fn run_partition_command(args: &[String]) -> Result<InspectOutput, OperatorError> {
    match parse_partition_args(args)? {
        PartitionCommand::Help(text) => Ok(InspectOutput {
            stdout: text.to_string(),
            exit_code: EXIT_OK,
        }),
        PartitionCommand::Rollover(opts) => {
            let mgr = PartitionRollover::connect_migration(&opts.dsn, opts.timeouts).await?;
            let rows = mgr.rollover(&opts).await?;
            let stdout = format_rollover_output(&rows, opts.format)?;
            Ok(InspectOutput {
                stdout,
                exit_code: EXIT_OK,
            })
        }
        PartitionCommand::Detach(opts) => {
            let mgr = PartitionRollover::connect_migration(&opts.dsn, opts.timeouts).await?;
            let rows = mgr.detach(&opts).await?;
            let stdout = format_detach_output(&rows, opts.format)?;
            Ok(InspectOutput {
                stdout,
                exit_code: EXIT_OK,
            })
        }
        PartitionCommand::Status(opts) => {
            let mgr = PartitionRollover::connect_status(&opts.dsn, opts.timeouts).await?;
            let rows = mgr.status(&opts).await?;
            let stdout = format_status_output(&rows, opts.format)?;
            Ok(InspectOutput {
                stdout,
                exit_code: EXIT_OK,
            })
        }
    }
}

#[cfg(test)]
#[path = "partition_tests.rs"]
mod tests;
