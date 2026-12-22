#![forbid(unsafe_code)]

use crate::inspect::{
    DEFAULT_APP_SCHEMAS, DIRECT_OPERATOR_ROLE, DEFAULT_LOCK_TIMEOUT_MS,
    DEFAULT_STATEMENT_TIMEOUT_MS, EXIT_OK, EXIT_OPERATIONAL_ERROR, InspectOutput, OperatorError,
    OutputFormat, SessionTimeouts, apply_operator_session_timeouts, format_json_envelope,
    render_ascii_table, validate_operator_dsn_mtls, verify_direct_operator_preflight,
};
use crate::is_safe_ident;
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
pub const ERR_PARTITION_INVALID_ARGS: &str = "ERR_PARTITION_INVALID_ARGS";
pub const ERR_PARTITION_CONNECT_FAILED: &str = "ERR_PARTITION_CONNECT_FAILED";
pub const ERR_PARTITION_QUERY_FAILED: &str = "ERR_PARTITION_QUERY_FAILED";

pub const HELP_PARTITION_OVERVIEW: &str = "\
dba-ops partition <rollover|detach|status> --dsn DSN [OPTIONS]
  rollover  Create future idempotency (--days-ahead 14) and Fact Ledger partitions (--months-ahead 2 or next year) as pgaaf_migration_owner.
  detach    Detach an expired Fact Ledger partition concurrently outside any transaction block using SET ROLE pgaaf_migration_owner and RESET ROLE. Pass --finalize to finish a PENDING DETACH state.
  status    Report active, upcoming, and overdue partitions with tgenabled = 'A' leaf trigger coverage as JSON.";

pub const HELP_PARTITION_ROLLOVER: &str = "\
dba-ops partition rollover --dsn MIGRATION_DSN [--days-ahead N] [--months-ahead N] [--partman-adapter] [--format json|table]
Create future idempotency (--days-ahead 14) and Fact Ledger partitions (--months-ahead 2 or next year) as pgaaf_migration_owner.";

pub const HELP_PARTITION_DETACH: &str = "\
dba-ops partition detach --dsn MIGRATION_DSN --table SCHEMA.TABLE --partition NAME [--finalize] [--format json|table]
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
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachOptions {
    pub dsn: String,
    pub schema: String,
    pub table: String,
    pub partition: String,
    pub finalize: bool,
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

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn parse_format(args: &[String]) -> Result<OutputFormat, OperatorError> {
    match flag_value(args, "--format").as_deref() {
        None | Some("json") => Ok(OutputFormat::Json),
        Some("table") => Ok(OutputFormat::Table),
        Some(other) => Err(err_invalid_args(format!(
            "Invalid --format value '{other}'. Use 'json' or 'table'."
        ))),
    }
}

fn parse_timeouts(args: &[String]) -> Result<SessionTimeouts, OperatorError> {
    let lock_timeout_ms = match flag_value(args, "--lock-timeout") {
        Some(raw) => {
            let ms: u64 = raw.parse().map_err(|_| {
                err_invalid_args(format!(
                    "Invalid --lock-timeout value '{raw}'. Use a positive integer in milliseconds."
                ))
            })?;
            if ms == 0 || ms > 300_000 {
                return Err(err_invalid_args(format!(
                    "--lock-timeout must be between 1 and 300000 ms, got {ms}."
                )));
            }
            ms
        }
        None => DEFAULT_LOCK_TIMEOUT_MS,
    };

    let statement_timeout_ms = match flag_value(args, "--statement-timeout") {
        Some(raw) => {
            let ms: u64 = raw.parse().map_err(|_| {
                err_invalid_args(format!(
                    "Invalid --statement-timeout value '{raw}'. Use a positive integer in milliseconds."
                ))
            })?;
            if ms == 0 || ms > 600_000 {
                return Err(err_invalid_args(format!(
                    "--statement-timeout must be between 1 and 600000 ms, got {ms}."
                )));
            }
            ms
        }
        None => DEFAULT_STATEMENT_TIMEOUT_MS,
    };

    Ok(SessionTimeouts {
        lock_timeout_ms,
        statement_timeout_ms,
    })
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
            let format = parse_format(rest)?;
            Ok(PartitionCommand::Rollover(RolloverOptions {
                dsn,
                days_ahead,
                months_ahead,
                partman_adapter,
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
            let format = parse_format(rest)?;
            Ok(PartitionCommand::Detach(DetachOptions {
                dsn,
                schema,
                table,
                partition,
                finalize,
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

/// Parses a PostgreSQL `pg_get_expr(c.relpartbound, c.oid)` expression into a structured bound.
pub fn parse_partition_bound(expr: &str) -> Option<ParsedPartitionBound> {
    let trimmed = expr.trim();
    if trimmed.eq_ignore_ascii_case("DEFAULT") {
        return Some(ParsedPartitionBound::Default);
    }
    let after_from = trimmed.strip_prefix("FOR VALUES FROM (")?;
    let (from_part, to_part) = after_from.split_once(") TO (")?;
    let from_lit = extract_quoted_literal(from_part)?;
    let to_lit = extract_quoted_literal(to_part)?;
    let from = parse_iso_date_prefix(from_lit)?;
    let to = parse_iso_date_prefix(to_lit)?;
    Some(ParsedPartitionBound::Range { from, to })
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

/// Deep module encapsulating Core PG 19 partition rollover, concurrent detach, status inspection,
/// and fail-closed Gate 5 `--partman-adapter` delegation (`ADR-062`).
pub struct PartitionRollover {
    client: tokio_postgres::Client,
}

impl PartitionRollover {
    /// Connects for mutating partition DDL (`rollover`, `detach`).
    /// Role verification (`pgaaf_migration_owner`) happens per operation with guaranteed `RESET ROLE`.
    pub async fn connect_migration(dsn: &str) -> Result<Self, OperatorError> {
        let client = pgaaf_strata::connect_checked(dsn)
            .await
            .map_err(err_connect_failed)?;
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
            if prokind == "p" {
                self.client
                    .batch_execute("CALL partman.run_maintenance();")
                    .await
                    .map_err(|e| {
                        err_query_failed(format!("CALL partman.run_maintenance() failed: {e}"))
                    })?;
            } else {
                self.client
                    .execute("SELECT partman.run_maintenance()", &[])
                    .await
                    .map_err(|e| {
                        err_query_failed(format!("SELECT partman.run_maintenance() failed: {e}"))
                    })?;
            }

            let leaf_count: i32 = self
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

        // 2. Verify target leaf partition exists and has A3 ENABLE ALWAYS triggers (tgenabled = 'A')
        // for BOTH BEFORE UPDATE/DELETE FOR EACH ROW and BEFORE TRUNCATE FOR EACH STATEMENT.
        let trig_row = self
            .client
            .query_opt(
                "SELECT \
                    COALESCE(BOOL_OR( \
                        NOT t.tgisinternal \
                        AND t.tgenabled = 'A' \
                        AND (t.tgtype & 1) <> 0 \
                        AND (t.tgtype & 2) <> 0 \
                        AND (t.tgtype & 16) <> 0 \
                    ), false) AS has_row_update_always, \
                    COALESCE(BOOL_OR( \
                        NOT t.tgisinternal \
                        AND t.tgenabled = 'A' \
                        AND (t.tgtype & 1) <> 0 \
                        AND (t.tgtype & 2) <> 0 \
                        AND (t.tgtype & 8) <> 0 \
                    ), false) AS has_row_delete_always, \
                    COALESCE(BOOL_OR( \
                        NOT t.tgisinternal \
                        AND t.tgenabled = 'A' \
                        AND (t.tgtype & 1) = 0 \
                        AND (t.tgtype & 2) <> 0 \
                        AND (t.tgtype & 32) <> 0 \
                    ), false) AS has_stmt_truncate_always \
                 FROM pg_catalog.pg_inherits i \
                 JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid \
                 JOIN pg_catalog.pg_namespace cn ON cn.oid = c.relnamespace \
                 JOIN pg_catalog.pg_class p ON p.oid = i.inhparent \
                 JOIN pg_catalog.pg_namespace pn ON pn.oid = p.relnamespace \
                 LEFT JOIN pg_catalog.pg_trigger t ON t.tgrelid = c.oid \
                 WHERE pn.nspname = $1 \
                   AND p.relname = $2 \
                   AND cn.nspname = $1 \
                   AND c.relname = $3 \
                 GROUP BY c.oid",
                &[&opts.schema, &opts.table, &opts.partition],
            )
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

        let has_row_update_always: bool = row.get(0);
        let has_row_delete_always: bool = row.get(1);
        let has_stmt_truncate_always: bool = row.get(2);

        if !(has_row_update_always && has_row_delete_always && has_stmt_truncate_always) {
            return Err(err_detach_trigger_missing(&opts.partition));
        }

        // 3. Execute non-transactional DETACH PARTITION CONCURRENTLY (or FINALIZE).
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

        let rows = self
            .client
            .query(
                "SELECT \
                    pn.nspname::text AS schema_name, \
                    p.relname::text AS parent_table, \
                    c.relname::text AS partition_name, \
                    COALESCE(pg_catalog.pg_get_expr(c.relpartbound, c.oid)::text, '') AS bound_expr, \
                    i.inhdetachpending AS detach_pending, \
                    COALESCE(BOOL_OR( \
                        NOT t.tgisinternal \
                        AND t.tgenabled = 'A' \
                        AND (t.tgtype & 1) <> 0 \
                        AND (t.tgtype & 2) <> 0 \
                        AND (t.tgtype & 16) <> 0 \
                    ), false) AS has_row_update_always, \
                    COALESCE(BOOL_OR( \
                        NOT t.tgisinternal \
                        AND t.tgenabled = 'A' \
                        AND (t.tgtype & 1) <> 0 \
                        AND (t.tgtype & 2) <> 0 \
                        AND (t.tgtype & 8) <> 0 \
                    ), false) AS has_row_delete_always, \
                    COALESCE(BOOL_OR( \
                        NOT t.tgisinternal \
                        AND t.tgenabled = 'A' \
                        AND (t.tgtype & 1) = 0 \
                        AND (t.tgtype & 2) <> 0 \
                        AND (t.tgtype & 32) <> 0 \
                    ), false) AS has_stmt_truncate_always \
                 FROM pg_catalog.pg_partitioned_table pt \
                 JOIN pg_catalog.pg_class p ON p.oid = pt.partrelid \
                 JOIN pg_catalog.pg_namespace pn ON pn.oid = p.relnamespace \
                 JOIN pg_catalog.pg_inherits i ON i.inhparent = p.oid \
                 JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid \
                 LEFT JOIN pg_catalog.pg_trigger t ON t.tgrelid = c.oid \
                 WHERE pn.nspname = ANY($1) \
                 GROUP BY pn.nspname, p.relname, c.relname, c.relpartbound, c.oid, i.inhdetachpending \
                 ORDER BY pn.nspname ASC, p.relname ASC, c.relname ASC",
                &[&schemas],
            )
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

pub async fn run_partition_command(args: &[String]) -> Result<InspectOutput, OperatorError> {
    match parse_partition_args(args)? {
        PartitionCommand::Help(text) => Ok(InspectOutput {
            stdout: text.to_string(),
            exit_code: EXIT_OK,
        }),
        PartitionCommand::Rollover(opts) => {
            let mgr = PartitionRollover::connect_migration(&opts.dsn).await?;
            let rows = mgr.rollover(&opts).await?;
            let stdout = format_rollover_output(&rows, opts.format)?;
            Ok(InspectOutput {
                stdout,
                exit_code: EXIT_OK,
            })
        }
        PartitionCommand::Detach(opts) => {
            let mgr = PartitionRollover::connect_migration(&opts.dsn).await?;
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
mod tests {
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

        let monthly_plan =
            plan_ledger_partitions("audit_fact", today, PartitionInterval::Monthly, 2);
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
}
