#![forbid(unsafe_code)]

use crate::{flag_value, has_flag};
use pgaaf_strata::tokio_postgres;
use pgaaf_strata::tokio_postgres::error::SqlState;
use serde::Serialize;
use std::env;
use std::fmt;

pub const DIRECT_OPERATOR_ROLE: &str = "pgaaf_direct_operator";
pub const DEFAULT_LOCK_TIMEOUT_MS: u64 = 5_000;
pub const MAX_LOCK_TIMEOUT_MS: u64 = 300_000;
pub const DEFAULT_STATEMENT_TIMEOUT_MS: u64 = 30_000;
pub const MAX_STATEMENT_TIMEOUT_MS: u64 = 3_600_000;
pub const DEFAULT_APP_SCHEMAS: &[&str] = &["desk", "atelier", "b3zl"];

pub const EXIT_OK: u8 = 0;
pub const EXIT_OPERATIONAL_ERROR: u8 = 1;
pub const EXIT_CORRUPTION_DETECTED: u8 = 2;

pub const ERR_OPERATOR_ROLE_REQUIRED: &str = "ERR_OPERATOR_ROLE_REQUIRED";
pub const ERR_OPERATOR_MTLS_REQUIRED: &str = "ERR_OPERATOR_MTLS_REQUIRED";
pub const ERR_PG_STAT_STATEMENTS_UNLOADED: &str = "ERR_PG_STAT_STATEMENTS_UNLOADED";
pub const ERR_INSPECT_INVALID_ARGS: &str = "ERR_INSPECT_INVALID_ARGS";
pub const ERR_INSPECT_CONNECT_FAILED: &str = "ERR_INSPECT_CONNECT_FAILED";
pub const ERR_INSPECT_QUERY_FAILED: &str = "ERR_INSPECT_QUERY_FAILED";

pub const HELP_INSPECT_OVERVIEW: &str = "\
dba-ops inspect <statements|bloat|integrity> --dsn DSN [OPTIONS]
  statements  Read normalized query statistics from pg_stat_statements as pgaaf_direct_operator. Defaults: --limit 25, --min-calls 1, sorted by total_exec_time DESC.
  bloat       Measure table bloat with pgstattuple_approx and flag REPACK (CONCURRENTLY) candidates. Defaults: all app schemas, --min-dead-pct 10.
  integrity   Verify B-tree index integrity with bt_index_check under AccessShareLock. Exit 2 when corruption is found.";

pub const HELP_INSPECT_STATEMENTS: &str = "\
dba-ops inspect statements --dsn DSN [--limit N] [--min-calls N] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Read normalized query statistics from pg_stat_statements as pgaaf_direct_operator. Defaults: --limit 25, --min-calls 1, sorted by total_exec_time DESC.";

pub const HELP_INSPECT_BLOAT: &str = "\
dba-ops inspect bloat --dsn DSN [--schema NAME] [--min-dead-pct N] [--exact] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Measure table bloat with pgstattuple_approx and flag REPACK (CONCURRENTLY) candidates. Defaults: all app schemas, --min-dead-pct 10.";

pub const HELP_INSPECT_INTEGRITY: &str = "\
dba-ops inspect integrity --dsn DSN [--schema NAME] [--heapallindexed] [--parent-check] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Verify B-tree index integrity with bt_index_check under AccessShareLock. Exit 2 when corruption is found.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperatorError {
    pub code: &'static str,
    pub message: String,
    pub exit_code: u8,
}

impl OperatorError {
    pub fn mtls_required() -> Self {
        Self {
            code: ERR_OPERATOR_MTLS_REQUIRED,
            message: "Non-loopback operator connections require sslmode=verify-full and client certificates. Configure mTLS parameters in --dsn and retry.".to_string(),
            exit_code: EXIT_OPERATIONAL_ERROR,
        }
    }

    pub fn role_required(session_user: &str, current_user: &str) -> Self {
        Self {
            code: ERR_OPERATOR_ROLE_REQUIRED,
            message: format!(
                "Session role '{session_user}' or current role '{current_user}' is not '{DIRECT_OPERATOR_ROLE}'. Connect as {DIRECT_OPERATOR_ROLE} and retry."
            ),
            exit_code: EXIT_OPERATIONAL_ERROR,
        }
    }

    pub fn pg_stat_statements_unloaded() -> Self {
        Self {
            code: ERR_PG_STAT_STATEMENTS_UNLOADED,
            message: "Extension pg_stat_statements is not preloaded in shared_preload_libraries (SQLSTATE 55000). Preload it and restart PostgreSQL.".to_string(),
            exit_code: EXIT_OPERATIONAL_ERROR,
        }
    }

    pub fn invalid_args(message: impl Into<String>) -> Self {
        Self {
            code: ERR_INSPECT_INVALID_ARGS,
            message: message.into(),
            exit_code: EXIT_OPERATIONAL_ERROR,
        }
    }

    pub fn connect_failed(message: impl Into<String>) -> Self {
        Self {
            code: ERR_INSPECT_CONNECT_FAILED,
            message: message.into(),
            exit_code: EXIT_OPERATIONAL_ERROR,
        }
    }

    pub fn query_failed(message: impl Into<String>) -> Self {
        Self {
            code: ERR_INSPECT_QUERY_FAILED,
            message: message.into(),
            exit_code: EXIT_OPERATIONAL_ERROR,
        }
    }
}

impl fmt::Display for OperatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for OperatorError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Json,
    Table,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTimeouts {
    pub lock_timeout_ms: u64,
    pub statement_timeout_ms: u64,
}

impl Default for SessionTimeouts {
    fn default() -> Self {
        Self {
            lock_timeout_ms: DEFAULT_LOCK_TIMEOUT_MS,
            statement_timeout_ms: DEFAULT_STATEMENT_TIMEOUT_MS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementsOptions {
    pub dsn: String,
    pub limit: i64,
    pub min_calls: i64,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BloatOptions {
    pub dsn: String,
    pub schema: Option<String>,
    pub min_dead_pct: f64,
    pub exact: bool,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityOptions {
    pub dsn: String,
    pub schema: Option<String>,
    pub heapallindexed: bool,
    pub parent_check: bool,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InspectCommand {
    Help(&'static str),
    Statements(StatementsOptions),
    Bloat(BloatOptions),
    Integrity(IntegrityOptions),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatementRow {
    pub queryid: i64,
    pub calls: i64,
    pub total_exec_time_ms: f64,
    pub mean_exec_time_ms: f64,
    pub rows: i64,
    pub shared_blks_hit: i64,
    pub shared_blks_read: i64,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BloatRow {
    pub schema: String,
    pub table: String,
    pub table_len_bytes: i64,
    pub dead_tuple_count: i64,
    pub dead_tuple_percent: f64,
    pub free_percent: f64,
    pub scanned_percent: f64,
    pub exact: bool,
    pub repack_candidate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IntegrityRow {
    pub schema: String,
    pub table: String,
    pub index: String,
    pub check_mode: String,
    pub heapallindexed: bool,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectOutput {
    pub stdout: String,
    pub exit_code: u8,
}

#[derive(Serialize)]
struct JsonEnvelope<'a, T: Serialize> {
    command: &'a str,
    ok: bool,
    rows: &'a [T],
}

pub fn is_loopback_dsn(dsn: &str) -> bool {
    pgaaf_strata::is_loopback_dsn(dsn)
}

/// Pure pre-connect mTLS validator with injectable env lookup for deterministic unit testing.
pub fn validate_operator_dsn_mtls_with_env(
    dsn: &str,
    env_lookup: impl Fn(&str) -> Option<String>,
) -> Result<(), OperatorError> {
    if is_loopback_dsn(dsn) {
        return Ok(());
    }

    let sslmode_ok = pgaaf_strata::dsn_param(dsn, "sslmode").as_deref() == Some("verify-full");
    let has_cert = pgaaf_strata::dsn_param(dsn, "sslcert").is_some()
        || env_lookup("PGSSLCERT").is_some_and(|v| !v.trim().is_empty());
    let has_key = pgaaf_strata::dsn_param(dsn, "sslkey").is_some()
        || env_lookup("PGSSLKEY").is_some_and(|v| !v.trim().is_empty());
    let has_root = pgaaf_strata::dsn_param(dsn, "sslrootcert").is_some()
        || env_lookup("PGSSLROOTCERT").is_some_and(|v| !v.trim().is_empty());

    if !(sslmode_ok && has_cert && has_key && has_root) {
        return Err(OperatorError::mtls_required());
    }

    Ok(())
}

/// Pre-connect mTLS validation for direct operator connections (`ADR-060`).
///
/// Non-loopback DSNs must specify `sslmode=verify-full` and supply `sslcert`, `sslkey`,
/// and `sslrootcert` (via DSN query parameters or `PGSSLCERT`/`PGSSLKEY`/`PGSSLROOTCERT`).
pub fn validate_operator_dsn_mtls(dsn: &str) -> Result<(), OperatorError> {
    validate_operator_dsn_mtls_with_env(dsn, |k| env::var(k).ok())
}

/// SQL query verifying post-connect TLS + peer client certificate presence in `pg_stat_ssl`.
pub const POST_CONNECT_MTLS_SQL: &str = "\
    SELECT COALESCE(ssl, false) \
           AND (NULLIF(client_dn, '') IS NOT NULL OR client_serial IS NOT NULL) \
    FROM pg_catalog.pg_stat_ssl \
    WHERE pid = pg_catalog.pg_backend_pid()";

/// Pure evaluator for `pg_stat_ssl` mTLS verification (requires active TLS plus a non-empty peer
/// client certificate DN or serial number).
pub fn is_post_connect_mtls_verified(
    ssl: bool,
    client_dn: Option<&str>,
    client_serial: Option<&str>,
) -> bool {
    let has_dn = client_dn.is_some_and(|s| !s.is_empty());
    let has_serial = client_serial.is_some_and(|s| !s.is_empty());
    ssl && (has_dn || has_serial)
}

/// Verifies post-connect `pg_stat_ssl` TLS + peer client certificate presence on non-loopback
/// DSNs (`ERR_OPERATOR_MTLS_REQUIRED`).
pub async fn verify_post_connect_mtls(
    dsn: &str,
    client: &tokio_postgres::Client,
) -> Result<(), OperatorError> {
    if !is_loopback_dsn(dsn) {
        let mtls_active: bool = client
            .query_opt(POST_CONNECT_MTLS_SQL, &[])
            .await
            .map_err(|e| OperatorError::query_failed(format!("verify pg_stat_ssl failed: {e}")))?
            .map(|r| r.get::<_, bool>(0))
            .unwrap_or(false);
        if !mtls_active {
            return Err(OperatorError::mtls_required());
        }
    }
    Ok(())
}

/// Reusable pre-flight guard for `pgaaf_direct_operator` commands (`inspect` and `partition status`).
///
/// Enforces:
/// 1. Pre-connect mTLS parameters on non-loopback DSNs (`ERR_OPERATOR_MTLS_REQUIRED`).
/// 2. Post-connect `pg_stat_ssl.ssl = true` on non-loopback DSNs (`ERR_OPERATOR_MTLS_REQUIRED`).
/// 3. Exact `current_user = 'pgaaf_direct_operator' AND session_user = 'pgaaf_direct_operator'`
///    to block `SET ROLE` spoofing (`ERR_OPERATOR_ROLE_REQUIRED`).
pub async fn verify_direct_operator_preflight(
    dsn: &str,
    client: &tokio_postgres::Client,
) -> Result<(), OperatorError> {
    validate_operator_dsn_mtls(dsn)?;
    verify_post_connect_mtls(dsn, client).await?;

    let role_row = client
        .query_one("SELECT current_user::text, session_user::text", &[])
        .await
        .map_err(|e| OperatorError::query_failed(format!("verify operator role failed: {e}")))?;
    let current_user: String = role_row.get(0);
    let session_user: String = role_row.get(1);

    if current_user != DIRECT_OPERATOR_ROLE || session_user != DIRECT_OPERATOR_ROLE {
        return Err(OperatorError::role_required(&session_user, &current_user));
    }

    Ok(())
}

/// Applies bounded session `lock_timeout` and `statement_timeout` guards for operator queries.
pub async fn apply_operator_session_timeouts(
    client: &tokio_postgres::Client,
    timeouts: SessionTimeouts,
) -> Result<(), OperatorError> {
    let sql = format!(
        "SET lock_timeout = '{}ms'; SET statement_timeout = '{}ms';",
        timeouts.lock_timeout_ms, timeouts.statement_timeout_ms
    );
    client
        .batch_execute(&sql)
        .await
        .map_err(|e| OperatorError::query_failed(format!("set session timeouts failed: {e}")))
}

pub(crate) fn parse_format_with(
    args: &[String],
    invalid_args: impl Fn(String) -> OperatorError,
) -> Result<OutputFormat, OperatorError> {
    match flag_value(args, "--format").as_deref() {
        None | Some("json") => Ok(OutputFormat::Json),
        Some("table") => Ok(OutputFormat::Table),
        Some(other) => Err(invalid_args(format!(
            "Invalid --format value '{other}'. Use 'json' or 'table'."
        ))),
    }
}

pub(crate) fn parse_timeouts_with(
    args: &[String],
    invalid_args: impl Fn(String) -> OperatorError,
) -> Result<SessionTimeouts, OperatorError> {
    let lock_timeout_ms = match flag_value(args, "--lock-timeout") {
        Some(raw) => {
            let ms: u64 = raw.parse().map_err(|_| {
                invalid_args(format!(
                    "Invalid --lock-timeout value '{raw}'. Specify a positive integer in milliseconds."
                ))
            })?;
            if ms == 0 || ms > MAX_LOCK_TIMEOUT_MS {
                return Err(invalid_args(format!(
                    "--lock-timeout must be between 1 and {MAX_LOCK_TIMEOUT_MS} ms, got {ms}."
                )));
            }
            ms
        }
        None => DEFAULT_LOCK_TIMEOUT_MS,
    };

    let statement_timeout_ms = match flag_value(args, "--statement-timeout") {
        Some(raw) => {
            let ms: u64 = raw.parse().map_err(|_| {
                invalid_args(format!(
                    "Invalid --statement-timeout value '{raw}'. Specify a positive integer in milliseconds."
                ))
            })?;
            if ms == 0 || ms > MAX_STATEMENT_TIMEOUT_MS {
                return Err(invalid_args(format!(
                    "--statement-timeout must be between 1 and {MAX_STATEMENT_TIMEOUT_MS} ms, got {ms}."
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

fn parse_format(args: &[String]) -> Result<OutputFormat, OperatorError> {
    parse_format_with(args, OperatorError::invalid_args)
}

fn parse_timeouts(args: &[String]) -> Result<SessionTimeouts, OperatorError> {
    parse_timeouts_with(args, OperatorError::invalid_args)
}

fn parse_schema(args: &[String]) -> Result<Option<String>, OperatorError> {
    match flag_value(args, "--schema") {
        Some(schema) => {
            if !crate::is_safe_ident(&schema) {
                return Err(OperatorError::invalid_args(format!(
                    "Invalid --schema value '{schema}'. Use a lowercase ASCII SQL identifier."
                )));
            }
            Ok(Some(schema))
        }
        None => Ok(None),
    }
}

pub fn parse_inspect_args(args: &[String]) -> Result<InspectCommand, OperatorError> {
    let Some((sub, rest)) = args.split_first() else {
        return Ok(InspectCommand::Help(HELP_INSPECT_OVERVIEW));
    };

    if matches!(sub.as_str(), "--help" | "-h" | "help") {
        return Ok(InspectCommand::Help(HELP_INSPECT_OVERVIEW));
    }

    let wants_help = has_flag(rest, "--help") || has_flag(rest, "-h");

    match sub.as_str() {
        "statements" => {
            if wants_help {
                return Ok(InspectCommand::Help(HELP_INSPECT_STATEMENTS));
            }
            let dsn = flag_value(rest, "--dsn")
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    OperatorError::invalid_args(
                        "Missing --dsn. Specify --dsn DSN and retry.",
                    )
                })?;
            let limit = match flag_value(rest, "--limit") {
                Some(raw) => {
                    let n: i64 = raw.parse().map_err(|_| {
                        OperatorError::invalid_args(format!(
                            "Invalid --limit value '{raw}'. Specify an integer between 1 and 1000."
                        ))
                    })?;
                    if !(1..=1000).contains(&n) {
                        return Err(OperatorError::invalid_args(format!(
                            "--limit must be between 1 and 1000, got {n}."
                        )));
                    }
                    n
                }
                None => 25,
            };
            let min_calls = match flag_value(rest, "--min-calls") {
                Some(raw) => {
                    let n: i64 = raw.parse().map_err(|_| {
                        OperatorError::invalid_args(format!(
                            "Invalid --min-calls value '{raw}'. Specify a non-negative integer."
                        ))
                    })?;
                    if n < 0 {
                        return Err(OperatorError::invalid_args(format!(
                            "--min-calls must be >= 0, got {n}."
                        )));
                    }
                    n
                }
                None => 1,
            };
            let timeouts = parse_timeouts(rest)?;
            let format = parse_format(rest)?;
            Ok(InspectCommand::Statements(StatementsOptions {
                dsn,
                limit,
                min_calls,
                timeouts,
                format,
            }))
        }
        "bloat" => {
            if wants_help {
                return Ok(InspectCommand::Help(HELP_INSPECT_BLOAT));
            }
            let dsn = flag_value(rest, "--dsn")
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    OperatorError::invalid_args(
                        "Missing --dsn. Specify --dsn DSN and retry.",
                    )
                })?;
            let schema = parse_schema(rest)?;
            let min_dead_pct = match flag_value(rest, "--min-dead-pct") {
                Some(raw) => {
                    let v: f64 = raw.parse().map_err(|_| {
                        OperatorError::invalid_args(format!(
                            "Invalid --min-dead-pct value '{raw}'. Specify a number between 0 and 100."
                        ))
                    })?;
                    if !v.is_finite() || !(0.0..=100.0).contains(&v) {
                        return Err(OperatorError::invalid_args(format!(
                            "--min-dead-pct must be between 0 and 100, got {raw}."
                        )));
                    }
                    v
                }
                None => 10.0,
            };
            let exact = has_flag(rest, "--exact");
            let timeouts = parse_timeouts(rest)?;
            let format = parse_format(rest)?;
            Ok(InspectCommand::Bloat(BloatOptions {
                dsn,
                schema,
                min_dead_pct,
                exact,
                timeouts,
                format,
            }))
        }
        "integrity" => {
            if wants_help {
                return Ok(InspectCommand::Help(HELP_INSPECT_INTEGRITY));
            }
            let dsn = flag_value(rest, "--dsn")
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    OperatorError::invalid_args(
                        "Missing --dsn. Specify --dsn DSN and retry.",
                    )
                })?;
            let schema = parse_schema(rest)?;
            let heapallindexed = has_flag(rest, "--heapallindexed");
            let parent_check = has_flag(rest, "--parent-check");
            let timeouts = parse_timeouts(rest)?;
            let format = parse_format(rest)?;
            Ok(InspectCommand::Integrity(IntegrityOptions {
                dsn,
                schema,
                heapallindexed,
                parent_check,
                timeouts,
                format,
            }))
        }
        other => Err(OperatorError::invalid_args(format!(
            "Unknown inspect subcommand '{other}'. Use 'statements', 'bloat', or 'integrity'."
        ))),
    }
}

pub fn format_json_envelope<T: Serialize>(
    command: &str,
    ok: bool,
    rows: &[T],
) -> Result<String, OperatorError> {
    let env = JsonEnvelope { command, ok, rows };
    serde_json::to_string_pretty(&env)
        .map_err(|e| OperatorError::query_failed(format!("serialize JSON output failed: {e}")))
}

pub fn render_ascii_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(i) {
                *w = (*w).max(cell.len());
            }
        }
    }

    let format_row = |cells: &[String]| -> String {
        cells
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{:<width$}", c, width = widths[i]))
            .collect::<Vec<_>>()
            .join(" | ")
    };

    let header_cells: Vec<String> = headers.iter().map(|h| (*h).to_string()).collect();
    let sep: String = widths
        .iter()
        .map(|w| "-".repeat(*w))
        .collect::<Vec<_>>()
        .join("-+-");

    let mut lines = Vec::with_capacity(rows.len() + 3);
    lines.push(format_row(&header_cells));
    lines.push(sep);
    if rows.is_empty() {
        lines.push("(0 rows)".to_string());
    } else {
        for row in rows {
            lines.push(format_row(row));
        }
    }
    lines.join("\n")
}

pub fn format_statements_output(
    rows: &[StatementRow],
    format: OutputFormat,
) -> Result<String, OperatorError> {
    match format {
        OutputFormat::Json => format_json_envelope("inspect statements", true, rows),
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = rows
                .iter()
                .map(|r| {
                    let single_line = r.query.split_whitespace().collect::<Vec<_>>().join(" ");
                    let truncated = if single_line.chars().count() > 80 {
                        format!("{}...", single_line.chars().take(77).collect::<String>())
                    } else {
                        single_line
                    };
                    vec![
                        r.queryid.to_string(),
                        r.calls.to_string(),
                        format!("{:.2}", r.total_exec_time_ms),
                        format!("{:.2}", r.mean_exec_time_ms),
                        r.rows.to_string(),
                        truncated,
                    ]
                })
                .collect();
            Ok(render_ascii_table(
                &[
                    "queryid",
                    "calls",
                    "total_exec_ms",
                    "mean_exec_ms",
                    "rows",
                    "query",
                ],
                &table_rows,
            ))
        }
    }
}

pub fn format_bloat_output(
    rows: &[BloatRow],
    format: OutputFormat,
) -> Result<String, OperatorError> {
    match format {
        OutputFormat::Json => format_json_envelope("inspect bloat", true, rows),
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = rows
                .iter()
                .map(|r| {
                    vec![
                        r.schema.clone(),
                        r.table.clone(),
                        r.table_len_bytes.to_string(),
                        r.dead_tuple_count.to_string(),
                        format!("{:.2}", r.dead_tuple_percent),
                        format!("{:.2}", r.free_percent),
                        r.repack_candidate.to_string(),
                    ]
                })
                .collect();
            Ok(render_ascii_table(
                &[
                    "schema",
                    "table",
                    "table_len_bytes",
                    "dead_tuples",
                    "dead_pct",
                    "free_pct",
                    "repack_candidate",
                ],
                &table_rows,
            ))
        }
    }
}

pub fn format_integrity_output(
    rows: &[IntegrityRow],
    format: OutputFormat,
) -> Result<InspectOutput, OperatorError> {
    let any_corrupted = rows.iter().any(|r| r.status != "ok");
    let ok = !any_corrupted;
    let exit_code = if any_corrupted {
        EXIT_CORRUPTION_DETECTED
    } else {
        EXIT_OK
    };

    let stdout = match format {
        OutputFormat::Json => format_json_envelope("inspect integrity", ok, rows)?,
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = rows
                .iter()
                .map(|r| {
                    vec![
                        r.schema.clone(),
                        r.table.clone(),
                        r.index.clone(),
                        r.check_mode.clone(),
                        r.heapallindexed.to_string(),
                        r.status.clone(),
                        r.error.clone().unwrap_or_default(),
                    ]
                })
                .collect();
            render_ascii_table(
                &[
                    "schema",
                    "table",
                    "index",
                    "check_mode",
                    "heapallindexed",
                    "status",
                    "error",
                ],
                &table_rows,
            )
        }
    };

    Ok(InspectOutput { stdout, exit_code })
}

fn is_corruption_sqlstate(code: &SqlState) -> bool {
    matches!(
        *code,
        SqlState::INDEX_CORRUPTED | SqlState::DATA_CORRUPTED | SqlState::INTERNAL_ERROR
    )
}

/// Deep module encapsulating least-privilege Core PG 19 introspection under `pgaaf_direct_operator`.
pub struct OperatorIntrospector {
    client: tokio_postgres::Client,
}

impl OperatorIntrospector {
    /// Validates mTLS pre-connect, opens the connection, verifies `pgaaf_direct_operator`
    /// (`current_user` and `session_user`) + post-connect `pg_stat_ssl`, and applies
    /// session timeout guards. Never executes `SET ROLE`.
    pub async fn connect(dsn: &str, timeouts: SessionTimeouts) -> Result<Self, OperatorError> {
        validate_operator_dsn_mtls(dsn)?;
        let client = pgaaf_strata::connect_checked(dsn)
            .await
            .map_err(OperatorError::connect_failed)?;
        Self::from_client(dsn, client, timeouts).await
    }

    pub async fn from_client(
        dsn: &str,
        client: tokio_postgres::Client,
        timeouts: SessionTimeouts,
    ) -> Result<Self, OperatorError> {
        verify_direct_operator_preflight(dsn, &client).await?;
        apply_operator_session_timeouts(&client, timeouts).await?;
        Ok(Self { client })
    }

    pub fn client(&self) -> &tokio_postgres::Client {
        &self.client
    }

    pub async fn inspect_statements(
        &self,
        opts: &StatementsOptions,
    ) -> Result<Vec<StatementRow>, OperatorError> {
        let rows = self
            .client
            .query(
                "SELECT \
                    COALESCE(queryid, 0)::bigint, \
                    calls::bigint, \
                    total_exec_time::double precision, \
                    mean_exec_time::double precision, \
                    rows::bigint, \
                    shared_blks_hit::bigint, \
                    shared_blks_read::bigint, \
                    query::text \
                 FROM public.pg_stat_statements \
                 WHERE calls >= $1 \
                 ORDER BY total_exec_time DESC \
                 LIMIT $2",
                &[&opts.min_calls, &opts.limit],
            )
            .await
            .map_err(|e| {
                if e.code() == Some(&SqlState::OBJECT_NOT_IN_PREREQUISITE_STATE) {
                    OperatorError::pg_stat_statements_unloaded()
                } else {
                    OperatorError::query_failed(format!(
                        "query public.pg_stat_statements failed: {e}"
                    ))
                }
            })?;

        Ok(rows
            .into_iter()
            .map(|r| StatementRow {
                queryid: r.get(0),
                calls: r.get(1),
                total_exec_time_ms: r.get(2),
                mean_exec_time_ms: r.get(3),
                rows: r.get(4),
                shared_blks_hit: r.get(5),
                shared_blks_read: r.get(6),
                query: r.get(7),
            })
            .collect())
    }

    pub async fn inspect_bloat(&self, opts: &BloatOptions) -> Result<Vec<BloatRow>, OperatorError> {
        let schemas: Vec<String> = match &opts.schema {
            Some(s) => vec![s.clone()],
            None => DEFAULT_APP_SCHEMAS.iter().map(|s| (*s).to_string()).collect(),
        };

        let sql = if opts.exact {
            "WITH target_tables AS MATERIALIZED ( \
                SELECT c.oid, n.nspname::text AS schema_name, c.relname::text AS table_name \
                FROM pg_catalog.pg_class c \
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                WHERE n.nspname = ANY($1) \
                  AND c.relkind = 'r' \
            ) \
            SELECT \
                t.schema_name, \
                t.table_name, \
                s.table_len::bigint, \
                s.dead_tuple_count::bigint, \
                s.dead_tuple_percent::double precision, \
                s.free_percent::double precision, \
                100.0::double precision AS scanned_percent \
            FROM target_tables t \
            CROSS JOIN LATERAL public.pgstattuple(t.oid) AS s \
            ORDER BY s.dead_tuple_percent DESC, t.schema_name ASC, t.table_name ASC"
        } else {
            "WITH target_tables AS MATERIALIZED ( \
                SELECT c.oid, n.nspname::text AS schema_name, c.relname::text AS table_name \
                FROM pg_catalog.pg_class c \
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                WHERE n.nspname = ANY($1) \
                  AND c.relkind = 'r' \
            ) \
            SELECT \
                t.schema_name, \
                t.table_name, \
                s.table_len::bigint, \
                s.dead_tuple_count::bigint, \
                s.dead_tuple_percent::double precision, \
                s.approx_free_percent::double precision AS free_percent, \
                s.scanned_percent::double precision \
            FROM target_tables t \
            CROSS JOIN LATERAL public.pgstattuple_approx(t.oid) AS s \
            ORDER BY s.dead_tuple_percent DESC, t.schema_name ASC, t.table_name ASC"
        };

        let rows = self
            .client
            .query(sql, &[&schemas])
            .await
            .map_err(|e| OperatorError::query_failed(format!("inspect bloat query failed: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let dead_tuple_percent: f64 = r.get(4);
                BloatRow {
                    schema: r.get(0),
                    table: r.get(1),
                    table_len_bytes: r.get(2),
                    dead_tuple_count: r.get(3),
                    dead_tuple_percent,
                    free_percent: r.get(5),
                    scanned_percent: r.get(6),
                    exact: opts.exact,
                    repack_candidate: dead_tuple_percent >= opts.min_dead_pct,
                }
            })
            .collect())
    }

    pub async fn inspect_integrity(
        &self,
        opts: &IntegrityOptions,
    ) -> Result<Vec<IntegrityRow>, OperatorError> {
        let schemas: Vec<String> = match &opts.schema {
            Some(s) => vec![s.clone()],
            None => DEFAULT_APP_SCHEMAS.iter().map(|s| (*s).to_string()).collect(),
        };

        let indexes = self
            .client
            .query(
                "SELECT \
                    n.nspname::text AS schema_name, \
                    tc.relname::text AS table_name, \
                    ic.relname::text AS index_name, \
                    ic.oid::bigint AS index_oid \
                 FROM pg_catalog.pg_index i \
                 JOIN pg_catalog.pg_class ic ON ic.oid = i.indexrelid \
                 JOIN pg_catalog.pg_class tc ON tc.oid = i.indrelid \
                 JOIN pg_catalog.pg_namespace n ON n.oid = tc.relnamespace \
                 JOIN pg_catalog.pg_am am ON am.oid = ic.relam \
                 WHERE n.nspname = ANY($1) \
                   AND am.amname = 'btree' \
                   AND ic.relkind = 'i' \
                   AND i.indisvalid \
                   AND i.indisready \
                 ORDER BY n.nspname ASC, tc.relname ASC, ic.relname ASC",
                &[&schemas],
            )
            .await
            .map_err(|e| {
                OperatorError::query_failed(format!("list B-tree indexes failed: {e}"))
            })?;

        let check_mode = if opts.parent_check {
            "bt_index_parent_check"
        } else {
            "bt_index_check"
        };
        let check_sql = if opts.parent_check {
            "SELECT public.bt_index_parent_check($1::bigint::oid, heapallindexed => $2)"
        } else {
            "SELECT public.bt_index_check($1::bigint::oid, heapallindexed => $2)"
        };

        let mut results = Vec::with_capacity(indexes.len());
        for idx in indexes {
            let schema: String = idx.get(0);
            let table: String = idx.get(1);
            let index: String = idx.get(2);
            let index_oid: i64 = idx.get(3);

            match self
                .client
                .execute(check_sql, &[&index_oid, &opts.heapallindexed])
                .await
            {
                Ok(_) => results.push(IntegrityRow {
                    schema,
                    table,
                    index,
                    check_mode: check_mode.to_string(),
                    heapallindexed: opts.heapallindexed,
                    status: "ok".to_string(),
                    error: None,
                }),
                Err(e) if e.code().is_some_and(is_corruption_sqlstate) => {
                    results.push(IntegrityRow {
                        schema,
                        table,
                        index,
                        check_mode: check_mode.to_string(),
                        heapallindexed: opts.heapallindexed,
                        status: "corrupted".to_string(),
                        error: Some(e.to_string()),
                    });
                }
                Err(e) => {
                    return Err(OperatorError::query_failed(format!(
                        "{check_mode} on {schema}.{index} failed: {e}"
                    )));
                }
            }
        }

        Ok(results)
    }
}

pub async fn run_inspect_command(args: &[String]) -> Result<InspectOutput, OperatorError> {
    match parse_inspect_args(args)? {
        InspectCommand::Help(text) => Ok(InspectOutput {
            stdout: text.to_string(),
            exit_code: EXIT_OK,
        }),
        InspectCommand::Statements(opts) => {
            let introspector = OperatorIntrospector::connect(&opts.dsn, opts.timeouts).await?;
            let rows = introspector.inspect_statements(&opts).await?;
            let stdout = format_statements_output(&rows, opts.format)?;
            Ok(InspectOutput {
                stdout,
                exit_code: EXIT_OK,
            })
        }
        InspectCommand::Bloat(opts) => {
            let introspector = OperatorIntrospector::connect(&opts.dsn, opts.timeouts).await?;
            let rows = introspector.inspect_bloat(&opts).await?;
            let stdout = format_bloat_output(&rows, opts.format)?;
            Ok(InspectOutput {
                stdout,
                exit_code: EXIT_OK,
            })
        }
        InspectCommand::Integrity(opts) => {
            let introspector = OperatorIntrospector::connect(&opts.dsn, opts.timeouts).await?;
            let rows = introspector.inspect_integrity(&opts).await?;
            format_integrity_output(&rows, opts.format)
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
    fn parse_inspect_statements_defaults_and_overrides() {
        let cmd = parse_inspect_args(&s(&[
            "statements",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
        ]))
        .expect("default statements args");

        assert_eq!(
            cmd,
            InspectCommand::Statements(StatementsOptions {
                dsn: "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db".to_string(),
                limit: 25,
                min_calls: 1,
                timeouts: SessionTimeouts {
                    lock_timeout_ms: 5_000,
                    statement_timeout_ms: 30_000,
                },
                format: OutputFormat::Json,
            })
        );

        let custom = parse_inspect_args(&s(&[
            "statements",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
            "--limit",
            "10",
            "--min-calls",
            "5",
            "--lock-timeout",
            "2000",
            "--statement-timeout",
            "15000",
            "--format",
            "table",
        ]))
        .expect("custom statements args");

        assert_eq!(
            custom,
            InspectCommand::Statements(StatementsOptions {
                dsn: "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db".to_string(),
                limit: 10,
                min_calls: 5,
                timeouts: SessionTimeouts {
                    lock_timeout_ms: 2_000,
                    statement_timeout_ms: 15_000,
                },
                format: OutputFormat::Table,
            })
        );
    }

    #[test]
    fn parse_inspect_bloat_and_integrity_flags_and_bounds() {
        let bloat = parse_inspect_args(&s(&[
            "bloat",
            "--dsn",
            "postgres://op:pw@127.0.0.1:55432/db",
            "--schema",
            "desk",
            "--min-dead-pct",
            "20.5",
            "--exact",
        ]))
        .expect("bloat args");
        assert_eq!(
            bloat,
            InspectCommand::Bloat(BloatOptions {
                dsn: "postgres://op:pw@127.0.0.1:55432/db".to_string(),
                schema: Some("desk".to_string()),
                min_dead_pct: 20.5,
                exact: true,
                timeouts: SessionTimeouts::default(),
                format: OutputFormat::Json,
            })
        );

        let integrity = parse_inspect_args(&s(&[
            "integrity",
            "--dsn",
            "postgres://op:pw@127.0.0.1:55432/db",
            "--heapallindexed",
            "--parent-check",
            "--format",
            "table",
        ]))
        .expect("integrity args");
        assert_eq!(
            integrity,
            InspectCommand::Integrity(IntegrityOptions {
                dsn: "postgres://op:pw@127.0.0.1:55432/db".to_string(),
                schema: None,
                heapallindexed: true,
                parent_check: true,
                timeouts: SessionTimeouts::default(),
                format: OutputFormat::Table,
            })
        );

        let bad_schema = parse_inspect_args(&s(&[
            "bloat",
            "--dsn",
            "postgres://op:pw@127.0.0.1:55432/db",
            "--schema",
            "desk; DROP TABLE x",
        ]))
        .expect_err("unsafe schema rejected");
        assert_eq!(bad_schema.code, ERR_INSPECT_INVALID_ARGS);
        assert_eq!(bad_schema.exit_code, EXIT_OPERATIONAL_ERROR);

        let bad_limit = parse_inspect_args(&s(&[
            "statements",
            "--dsn",
            "postgres://op:pw@127.0.0.1:55432/db",
            "--limit",
            "0",
        ]))
        .expect_err("limit 0 rejected");
        assert_eq!(bad_limit.code, ERR_INSPECT_INVALID_ARGS);
    }

    #[test]
    fn mtls_preconnect_enforces_verify_full_and_client_certs_on_non_loopback() {
        let no_env = |_: &str| None;

        // Loopback permits non-TLS harness DSNs
        assert!(
            validate_operator_dsn_mtls_with_env(
                "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/pgaaf",
                no_env
            )
            .is_ok()
        );
        assert!(
            validate_operator_dsn_mtls_with_env(
                "postgres://pgaaf_direct_operator:pw@localhost:55432/pgaaf",
                no_env
            )
            .is_ok()
        );
        assert!(
            validate_operator_dsn_mtls_with_env(
                "postgres://pgaaf_direct_operator:pw@[::1]:55432/pgaaf",
                no_env
            )
            .is_ok()
        );

        // Non-loopback without sslmode=verify-full fails closed with ERR_OPERATOR_MTLS_REQUIRED
        let err = validate_operator_dsn_mtls_with_env(
            "postgres://pgaaf_direct_operator:pw@db.prod.internal:5432/pgaaf",
            no_env,
        )
        .expect_err("non-loopback without TLS must fail");
        assert_eq!(err.code, ERR_OPERATOR_MTLS_REQUIRED);
        assert_eq!(err.exit_code, EXIT_OPERATIONAL_ERROR);
        assert_eq!(
            err.message,
            "Non-loopback operator connections require sslmode=verify-full and client certificates. Configure mTLS parameters in --dsn and retry."
        );

        // Non-loopback with sslmode=verify-full but missing client certs fails closed
        let err_missing_certs = validate_operator_dsn_mtls_with_env(
            "postgres://pgaaf_direct_operator:pw@db.prod.internal:5432/pgaaf?sslmode=verify-full&sslrootcert=/etc/ca.pem",
            no_env,
        )
        .expect_err("missing sslcert/sslkey must fail");
        assert_eq!(err_missing_certs.code, ERR_OPERATOR_MTLS_REQUIRED);

        // Non-loopback with sslmode=require (not verify-full) fails closed
        let err_wrong_mode = validate_operator_dsn_mtls_with_env(
            "postgres://pgaaf_direct_operator:pw@db.prod.internal:5432/pgaaf?sslmode=require&sslcert=/c.pem&sslkey=/k.pem&sslrootcert=/ca.pem",
            no_env,
        )
        .expect_err("sslmode=require must fail");
        assert_eq!(err_wrong_mode.code, ERR_OPERATOR_MTLS_REQUIRED);

        // Non-loopback with full DSN mTLS params passes
        assert!(
            validate_operator_dsn_mtls_with_env(
                "postgres://pgaaf_direct_operator:pw@db.prod.internal:5432/pgaaf?sslmode=verify-full&sslcert=/c.pem&sslkey=/k.pem&sslrootcert=/ca.pem",
                no_env
            )
            .is_ok()
        );

        // Spaced keyword-value assignments, quoted paths with spaces, and last-wins repeated params
        assert!(
            validate_operator_dsn_mtls_with_env(
                "host = db.prod.internal dbname = pgaaf user = pgaaf_direct_operator sslmode = verify-full sslcert = '/etc/my certs/op.crt' sslkey = '/etc/my certs/op.key' sslrootcert = '/etc/my certs/ca.crt'",
                no_env
            )
            .is_ok()
        );
        assert!(
            validate_operator_dsn_mtls_with_env(
                "host=db.prod.internal dbname=pgaaf sslmode=disable sslmode = verify-full sslcert=/c.pem sslkey=/k.pem sslrootcert=/ca.pem",
                no_env
            )
            .is_ok()
        );
        assert_eq!(
            validate_operator_dsn_mtls_with_env(
                "host=db.prod.internal dbname=pgaaf sslmode=verify-full sslmode = disable sslcert=/c.pem sslkey=/k.pem sslrootcert=/ca.pem",
                no_env
            )
            .expect_err("last sslmode=disable must fail")
            .code,
            ERR_OPERATOR_MTLS_REQUIRED
        );

        // Non-loopback with sslmode=verify-full and PGSSL* env vars passes
        let with_env = |key: &str| match key {
            "PGSSLCERT" => Some("/etc/op.crt".to_string()),
            "PGSSLKEY" => Some("/etc/op.key".to_string()),
            "PGSSLROOTCERT" => Some("/etc/ca.crt".to_string()),
            _ => None,
        };
        assert!(
            validate_operator_dsn_mtls_with_env(
                "postgres://pgaaf_direct_operator:pw@db.prod.internal:5432/pgaaf?sslmode=verify-full",
                with_env
            )
            .is_ok()
        );
    }

    #[test]
    fn json_and_table_formatting_and_exit_codes_match_spec() {
        let stmt_rows = vec![StatementRow {
            queryid: 42,
            calls: 7,
            total_exec_time_ms: 12.5,
            mean_exec_time_ms: 1.78,
            rows: 14,
            shared_blks_hit: 100,
            shared_blks_read: 2,
            query: "SELECT 1".to_string(),
        }];
        let json_out =
            format_statements_output(&stmt_rows, OutputFormat::Json).expect("json format");
        let parsed: serde_json::Value = serde_json::from_str(&json_out).expect("valid json");
        assert_eq!(parsed["command"], "inspect statements");
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["rows"][0]["queryid"], 42);

        let table_out =
            format_statements_output(&stmt_rows, OutputFormat::Table).expect("table format");
        assert!(table_out.contains("queryid"));
        assert!(table_out.contains("SELECT 1"));

        let ok_integrity = vec![IntegrityRow {
            schema: "desk".to_string(),
            table: "work_item".to_string(),
            index: "work_item_pkey".to_string(),
            check_mode: "bt_index_check".to_string(),
            heapallindexed: false,
            status: "ok".to_string(),
            error: None,
        }];
        let ok_out = format_integrity_output(&ok_integrity, OutputFormat::Json).expect("ok out");
        assert_eq!(ok_out.exit_code, EXIT_OK);
        let ok_json: serde_json::Value = serde_json::from_str(&ok_out.stdout).expect("ok json");
        assert_eq!(ok_json["ok"], true);

        let corrupt_integrity = vec![IntegrityRow {
            schema: "desk".to_string(),
            table: "work_item".to_string(),
            index: "work_item_pkey".to_string(),
            check_mode: "bt_index_check".to_string(),
            heapallindexed: true,
            status: "corrupted".to_string(),
            error: Some("index tuple out of order".to_string()),
        }];
        let corrupt_out =
            format_integrity_output(&corrupt_integrity, OutputFormat::Json).expect("corrupt out");
        assert_eq!(corrupt_out.exit_code, EXIT_CORRUPTION_DETECTED);
        let corrupt_json: serde_json::Value =
            serde_json::from_str(&corrupt_out.stdout).expect("corrupt json");
        assert_eq!(corrupt_json["command"], "inspect integrity");
        assert_eq!(corrupt_json["ok"], false);
        assert_eq!(corrupt_json["rows"][0]["status"], "corrupted");
    }

    #[test]
    fn ste100_error_messages_match_0530_verbatim() {
        let role_err = OperatorError::role_required("postgres", "pgaaf_direct_operator");
        assert_eq!(role_err.code, ERR_OPERATOR_ROLE_REQUIRED);
        assert_eq!(
            role_err.message,
            "Session role 'postgres' or current role 'pgaaf_direct_operator' is not 'pgaaf_direct_operator'. Connect as pgaaf_direct_operator and retry."
        );

        let pgss_err = OperatorError::pg_stat_statements_unloaded();
        assert_eq!(pgss_err.code, ERR_PG_STAT_STATEMENTS_UNLOADED);
        assert_eq!(
            pgss_err.message,
            "Extension pg_stat_statements is not preloaded in shared_preload_libraries (SQLSTATE 55000). Preload it and restart PostgreSQL."
        );
    }

    #[test]
    fn multi_host_dsn_treated_as_non_loopback_when_any_host_is_remote() {
        let no_env = |_: &str| None;

        assert!(!is_loopback_dsn(
            "postgres://u:p@127.0.0.1:5432,db.prod.internal:5432/db"
        ));
        assert!(!is_loopback_dsn("host=127.0.0.1,db.prod.internal dbname=db"));
        assert!(is_loopback_dsn(
            "postgres://u:p@127.0.0.1:5432,localhost:5433,[::1]:5434/db"
        ));
        assert!(is_loopback_dsn("host=127.0.0.1,localhost dbname=db"));

        let uri_err = validate_operator_dsn_mtls_with_env(
            "postgres://u:p@127.0.0.1:5432,db.prod.internal:5432/db",
            no_env,
        )
        .expect_err("multi-host URI with remote host must require mTLS");
        assert_eq!(uri_err.code, ERR_OPERATOR_MTLS_REQUIRED);

        let kv_err = validate_operator_dsn_mtls_with_env(
            "host=127.0.0.1,db.prod.internal dbname=db",
            no_env,
        )
        .expect_err("multi-host key-value DSN with remote host must require mTLS");
        assert_eq!(kv_err.code, ERR_OPERATOR_MTLS_REQUIRED);
    }

    #[test]
    fn statements_table_truncation_handles_multibyte_utf8_across_byte_77() {
        // 75 ASCII bytes + multi-byte UTF-8 characters crossing byte 77 and exceeding 80 chars.
        let query = format!("SELECT '{}'", "a".repeat(68) + &"é€🚀".repeat(6));
        let rows = vec![StatementRow {
            queryid: 99,
            calls: 1,
            total_exec_time_ms: 1.0,
            mean_exec_time_ms: 1.0,
            rows: 1,
            shared_blks_hit: 1,
            shared_blks_read: 0,
            query,
        }];
        let table = format_statements_output(&rows, OutputFormat::Table)
            .expect("UTF-8 statement truncation must not panic");
        assert!(table.contains("..."));
    }

    #[test]
    fn post_connect_mtls_requires_ssl_and_peer_client_certificate() {
        assert!(POST_CONNECT_MTLS_SQL.contains("COALESCE(ssl, false)"));
        assert!(POST_CONNECT_MTLS_SQL.contains("NULLIF(client_dn, '') IS NOT NULL"));
        assert!(POST_CONNECT_MTLS_SQL.contains("client_serial IS NOT NULL"));

        // Server-only TLS without peer client cert must fail closed.
        assert!(!is_post_connect_mtls_verified(true, None, None));
        assert!(!is_post_connect_mtls_verified(true, Some(""), None));
        assert!(!is_post_connect_mtls_verified(true, Some(""), Some("")));

        // Plaintext connection must fail closed even if fields are populated.
        assert!(!is_post_connect_mtls_verified(
            false,
            Some("CN=pgaaf_direct_operator"),
            Some("12345")
        ));

        // Active TLS with peer client DN or serial passes.
        assert!(is_post_connect_mtls_verified(
            true,
            Some("CN=pgaaf_direct_operator"),
            None
        ));
        assert!(is_post_connect_mtls_verified(true, None, Some("12345")));
        assert!(is_post_connect_mtls_verified(
            true,
            Some("CN=pgaaf_direct_operator"),
            Some("12345")
        ));
    }
}
