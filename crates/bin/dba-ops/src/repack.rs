#![forbid(unsafe_code)]

use crate::inspect::{
    BloatOptions, DEFAULT_LOCK_TIMEOUT_MS, EXIT_OK, EXIT_OPERATIONAL_ERROR, InspectOutput,
    MAX_LOCK_TIMEOUT_MS, MAX_STATEMENT_TIMEOUT_MS, OperatorError, OperatorIntrospector,
    OutputFormat, SessionTimeouts, parse_format_with, render_ascii_table,
};
use crate::{flag_value, has_flag, is_safe_ident};
use pgaaf_strata::tokio_postgres;
use serde::Serialize;
use std::time::Instant;

pub const DEFAULT_REPACK_LOCK_TIMEOUT_MS: u64 = DEFAULT_LOCK_TIMEOUT_MS;
pub const DEFAULT_REPACK_STATEMENT_TIMEOUT_MS: u64 = 300_000;
pub const DEFAULT_REPACK_MIN_DEAD_PCT: f64 = 10.0;

pub const ERR_REPACK_MAINTAIN_REQUIRED: &str = "ERR_REPACK_MAINTAIN_REQUIRED";
pub const ERR_REPACK_INDEX_MISSING: &str = "ERR_REPACK_INDEX_MISSING";
pub const ERR_REPACK_INVALID_ARGS: &str = "ERR_REPACK_INVALID_ARGS";
pub const ERR_REPACK_FAILED: &str = "ERR_REPACK_FAILED";

pub const HELP_REPACK_OVERVIEW: &str = "\
dba-ops repack <plan|run|status> --dsn DSN [OPTIONS]
  plan    List bloated tables that pass the repack threshold and resolve their target indexes.
  run     Compact target tables with native PG 19 REPACK (CONCURRENTLY) as pgaaf_direct_operator.
  status  Read active compaction progress from pg_stat_progress_repack.";

pub const HELP_REPACK_PLAN: &str = "\
dba-ops repack plan --dsn DSN [--schema NAME] [--min-dead-pct N] [--include-ledgers] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
List bloated tables that pass the repack threshold and resolve their target indexes.";

pub const HELP_REPACK_RUN: &str = "\
dba-ops repack run --dsn DSN [--table SCHEMA.TABLE [--index IDX] | --from-bloat [--schema NAME] [--min-dead-pct N]] [--lock-timeout MS] [--statement-timeout MS] [--include-ledgers] [--dry-run] [--format json|table]
Compact target tables with native PG 19 REPACK (CONCURRENTLY) as pgaaf_direct_operator.";

pub const HELP_REPACK_STATUS: &str = "\
dba-ops repack status --dsn DSN [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Read active compaction progress from pg_stat_progress_repack.";

pub fn err_repack_maintain_required(table: &str) -> OperatorError {
    OperatorError {
        code: ERR_REPACK_MAINTAIN_REQUIRED,
        message: format!(
            "Role 'pgaaf_direct_operator' lacks MAINTAIN privilege on '{table}'. Grant MAINTAIN and retry."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_repack_index_missing(table: &str) -> OperatorError {
    OperatorError {
        code: ERR_REPACK_INDEX_MISSING,
        message: format!(
            "Table '{table}' has no primary key or replica identity index for REPACK (CONCURRENTLY)."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_invalid_args(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_REPACK_INVALID_ARGS,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_repack_failed(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_REPACK_FAILED,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepackPlanOptions {
    pub dsn: String,
    pub schema: Option<String>,
    pub min_dead_pct: f64,
    pub include_ledgers: bool,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RepackTarget {
    Table {
        schema: String,
        table: String,
        index: Option<String>,
    },
    FromBloat {
        schema: Option<String>,
        min_dead_pct: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepackRunOptions {
    pub dsn: String,
    pub target: RepackTarget,
    pub include_ledgers: bool,
    pub dry_run: bool,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepackStatusOptions {
    pub dsn: String,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RepackCommand {
    Help(&'static str),
    Plan(RepackPlanOptions),
    Run(RepackRunOptions),
    Status(RepackStatusOptions),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RepackPlanRow {
    pub schema: String,
    pub table: String,
    pub index: Option<String>,
    pub dead_tuple_percent: f64,
    pub has_maintain: bool,
    pub is_a3_ledger: bool,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepackRunRow {
    pub schema: String,
    pub table: String,
    pub index: String,
    pub sql: String,
    pub status: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepackStatusRow {
    pub pid: i32,
    pub datname: String,
    pub schema: String,
    pub table: String,
    pub command: String,
    pub phase: String,
    pub heap_tuples_scanned: i64,
    pub heap_tuples_inserted: i64,
    pub heap_blks_total: i64,
    pub heap_blks_scanned: i64,
    pub index_rebuild_count: i64,
}

#[derive(Serialize)]
struct RepackPlanEnvelope<'a> {
    command: &'a str,
    ok: bool,
    rows: &'a [RepackPlanRow],
}

#[derive(Serialize)]
struct RepackRunEnvelope<'a> {
    command: &'a str,
    ok: bool,
    dry_run: bool,
    rows: &'a [RepackRunRow],
}

#[derive(Serialize)]
struct RepackStatusEnvelope<'a> {
    command: &'a str,
    ok: bool,
    rows: &'a [RepackStatusRow],
}

fn parse_repack_timeouts(args: &[String]) -> Result<SessionTimeouts, OperatorError> {
    let lock_timeout_ms = match flag_value(args, "--lock-timeout") {
        Some(raw) => {
            let val: u64 = raw.parse().map_err(|_| {
                err_invalid_args(format!(
                    "Invalid --lock-timeout value '{raw}'. Use milliseconds between 1 and {MAX_LOCK_TIMEOUT_MS}."
                ))
            })?;
            if !(1..=MAX_LOCK_TIMEOUT_MS).contains(&val) {
                return Err(err_invalid_args(format!(
                    "--lock-timeout must be between 1 and {MAX_LOCK_TIMEOUT_MS}, got {val}."
                )));
            }
            val
        }
        None => DEFAULT_REPACK_LOCK_TIMEOUT_MS,
    };

    let statement_timeout_ms = match flag_value(args, "--statement-timeout") {
        Some(raw) => {
            let val: u64 = raw.parse().map_err(|_| {
                err_invalid_args(format!(
                    "Invalid --statement-timeout value '{raw}'. Use milliseconds between 1 and {MAX_STATEMENT_TIMEOUT_MS}."
                ))
            })?;
            if !(1..=MAX_STATEMENT_TIMEOUT_MS).contains(&val) {
                return Err(err_invalid_args(format!(
                    "--statement-timeout must be between 1 and {MAX_STATEMENT_TIMEOUT_MS}, got {val}."
                )));
            }
            val
        }
        None => DEFAULT_REPACK_STATEMENT_TIMEOUT_MS,
    };

    Ok(SessionTimeouts {
        lock_timeout_ms,
        statement_timeout_ms,
    })
}

fn parse_min_dead_pct(args: &[String]) -> Result<f64, OperatorError> {
    match flag_value(args, "--min-dead-pct") {
        Some(raw) => {
            let val: f64 = raw.parse().map_err(|_| {
                err_invalid_args(format!(
                    "Invalid --min-dead-pct value '{raw}'. Expected a number between 0 and 100."
                ))
            })?;
            if !val.is_finite() || !(0.0..=100.0).contains(&val) {
                return Err(err_invalid_args(format!(
                    "--min-dead-pct must be between 0 and 100, got {val}."
                )));
            }
            Ok(val)
        }
        None => Ok(DEFAULT_REPACK_MIN_DEAD_PCT),
    }
}

fn parse_optional_schema(args: &[String]) -> Result<Option<String>, OperatorError> {
    match flag_value(args, "--schema") {
        Some(s) => {
            if !is_safe_ident(&s) {
                return Err(err_invalid_args(format!(
                    "Invalid --schema '{s}'. Use a lowercase ASCII SQL identifier."
                )));
            }
            Ok(Some(s))
        }
        None => Ok(None),
    }
}

pub fn parse_repack_args(args: &[String]) -> Result<RepackCommand, OperatorError> {
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h" | "help") {
        return Ok(RepackCommand::Help(HELP_REPACK_OVERVIEW));
    }

    let sub = args[0].as_str();
    let rest = &args[1..];
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        return match sub {
            "plan" => Ok(RepackCommand::Help(HELP_REPACK_PLAN)),
            "run" => Ok(RepackCommand::Help(HELP_REPACK_RUN)),
            "status" => Ok(RepackCommand::Help(HELP_REPACK_STATUS)),
            _ => Ok(RepackCommand::Help(HELP_REPACK_OVERVIEW)),
        };
    }

    let dsn = flag_value(rest, "--dsn")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| err_invalid_args("Missing required --dsn argument."))?;
    let timeouts = parse_repack_timeouts(rest)?;
    let format = parse_format_with(rest, err_invalid_args)?;

    match sub {
        "plan" => Ok(RepackCommand::Plan(RepackPlanOptions {
            dsn,
            schema: parse_optional_schema(rest)?,
            min_dead_pct: parse_min_dead_pct(rest)?,
            include_ledgers: has_flag(rest, "--include-ledgers"),
            timeouts,
            format,
        })),
        "run" => {
            let from_bloat = has_flag(rest, "--from-bloat");
            let table_raw = flag_value(rest, "--table").filter(|s| !s.trim().is_empty());
            let index_raw = flag_value(rest, "--index").filter(|s| !s.trim().is_empty());

            let target = match (table_raw, from_bloat) {
                (Some(_), true) => {
                    return Err(err_invalid_args(
                        "Specify either --table SCHEMA.TABLE or --from-bloat, not both.",
                    ));
                }
                (None, false) => {
                    return Err(err_invalid_args(
                        "Specify either --table SCHEMA.TABLE or --from-bloat.",
                    ));
                }
                (Some(raw), false) => {
                    let (schema, table) = raw.split_once('.').ok_or_else(|| {
                        err_invalid_args(format!(
                            "Invalid --table '{raw}'. Expected SCHEMA.TABLE."
                        ))
                    })?;
                    if !is_safe_ident(schema) || !is_safe_ident(table) {
                        return Err(err_invalid_args(format!(
                            "Invalid --table '{raw}'. Use lowercase ASCII SQL identifiers."
                        )));
                    }
                    if let Some(ref idx) = index_raw
                        && !is_safe_ident(idx)
                    {
                        return Err(err_invalid_args(format!(
                            "Invalid --index '{idx}'. Use a lowercase ASCII SQL identifier."
                        )));
                    }
                    RepackTarget::Table {
                        schema: schema.to_string(),
                        table: table.to_string(),
                        index: index_raw,
                    }
                }
                (None, true) => {
                    if index_raw.is_some() {
                        return Err(err_invalid_args(
                            "--index cannot be combined with --from-bloat.",
                        ));
                    }
                    RepackTarget::FromBloat {
                        schema: parse_optional_schema(rest)?,
                        min_dead_pct: parse_min_dead_pct(rest)?,
                    }
                }
            };

            Ok(RepackCommand::Run(RepackRunOptions {
                dsn,
                target,
                include_ledgers: has_flag(rest, "--include-ledgers"),
                dry_run: has_flag(rest, "--dry-run"),
                timeouts,
                format,
            }))
        }
        "status" => Ok(RepackCommand::Status(RepackStatusOptions {
            dsn,
            timeouts,
            format,
        })),
        other => Err(err_invalid_args(format!(
            "Unknown repack subcommand '{other}'. Expected plan, run, or status."
        ))),
    }
}

async fn is_a3_ledger_table(
    client: &tokio_postgres::Client,
    schema: &str,
    table: &str,
) -> Result<bool, OperatorError> {
    let row = client
        .query_one(
            "SELECT EXISTS ( \
                SELECT 1 \
                FROM pg_catalog.pg_trigger t \
                JOIN pg_catalog.pg_class c ON c.oid = t.tgrelid \
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                JOIN pg_catalog.pg_proc p ON p.oid = t.tgfoid \
                JOIN pg_catalog.pg_namespace pn ON pn.oid = p.pronamespace \
                WHERE n.nspname = $1 \
                  AND c.relname = $2 \
                  AND NOT t.tgisinternal \
                  AND ( \
                      (pn.nspname = 'runtime' AND p.proname = 'forbid_ledger_mutation') \
                      OR (pn.nspname = 'seam_partman' AND p.proname = 'forbid_fact_mutation') \
                  ) \
             )",
            &[&schema, &table],
        )
        .await
        .map_err(|e| err_repack_failed(format!("check A3 ledger trigger failed: {e}")))?;
    Ok(row.get::<_, bool>(0))
}

async fn has_maintain_privilege(
    client: &tokio_postgres::Client,
    schema: &str,
    table: &str,
) -> Result<bool, OperatorError> {
    let fq = format!("{schema}.{table}");
    let row = client
        .query_one(
            "SELECT pg_catalog.has_table_privilege(current_user, $1::text::regclass, 'MAINTAIN')",
            &[&fq],
        )
        .await
        .map_err(|e| {
            err_repack_failed(format!("check MAINTAIN privilege on '{fq}' failed: {e}"))
        })?;
    Ok(row.get::<_, bool>(0))
}

async fn resolve_repack_index(
    client: &tokio_postgres::Client,
    schema: &str,
    table: &str,
    requested: Option<&str>,
) -> Result<Option<String>, OperatorError> {
    if let Some(idx) = requested {
        let row = client
            .query_opt(
                "SELECT ic.relname::text \
                 FROM pg_catalog.pg_index i \
                 JOIN pg_catalog.pg_class tc ON tc.oid = i.indrelid \
                 JOIN pg_catalog.pg_namespace n ON n.oid = tc.relnamespace \
                 JOIN pg_catalog.pg_class ic ON ic.oid = i.indexrelid \
                 WHERE n.nspname = $1 \
                   AND tc.relname = $2 \
                   AND ic.relname = $3 \
                   AND i.indisvalid \
                   AND i.indisready \
                 LIMIT 1",
                &[&schema, &table, &idx],
            )
            .await
            .map_err(|e| err_repack_failed(format!("verify index '{idx}' failed: {e}")))?;
        return Ok(row.map(|r| r.get::<_, String>(0)));
    }

    let row = client
        .query_opt(
            "SELECT ic.relname::text \
             FROM pg_catalog.pg_index i \
             JOIN pg_catalog.pg_class tc ON tc.oid = i.indrelid \
             JOIN pg_catalog.pg_namespace n ON n.oid = tc.relnamespace \
             JOIN pg_catalog.pg_class ic ON ic.oid = i.indexrelid \
             JOIN pg_catalog.pg_am am ON am.oid = ic.relam \
             WHERE n.nspname = $1 \
               AND tc.relname = $2 \
               AND i.indisvalid \
               AND i.indisready \
               AND (i.indisprimary OR i.indisreplident) \
               AND am.amname = 'btree' \
             ORDER BY i.indisprimary DESC, i.indisreplident DESC, ic.relname ASC \
             LIMIT 1",
            &[&schema, &table],
        )
        .await
        .map_err(|e| err_repack_failed(format!("resolve PK/replica index failed: {e}")))?;
    Ok(row.map(|r| r.get::<_, String>(0)))
}

async fn expand_table_targets(
    client: &tokio_postgres::Client,
    schema: &str,
    table: &str,
) -> Result<Vec<(String, String)>, OperatorError> {
    let row = client
        .query_opt(
            "SELECT c.oid::bigint, c.relkind::text \
             FROM pg_catalog.pg_class c \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = $1 AND c.relname = $2",
            &[&schema, &table],
        )
        .await
        .map_err(|e| err_repack_failed(format!("lookup table '{schema}.{table}' failed: {e}")))?;

    let Some(row) = row else {
        return Err(err_repack_failed(format!(
            "Table '{schema}.{table}' does not exist."
        )));
    };

    let rel_oid: i64 = row.get(0);
    let relkind: String = row.get(1);
    if relkind == "p" {
        let leaves = client
            .query(
                "WITH RECURSIVE parts(oid) AS ( \
                    SELECT i.inhrelid \
                    FROM pg_catalog.pg_inherits i \
                    WHERE i.inhparent = $1::bigint::oid \
                    UNION ALL \
                    SELECT i.inhrelid \
                    FROM pg_catalog.pg_inherits i \
                    JOIN parts p ON p.oid = i.inhparent \
                ) \
                SELECT n.nspname::text, c.relname::text \
                FROM parts p \
                JOIN pg_catalog.pg_class c ON c.oid = p.oid \
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                WHERE c.relkind = 'r' \
                ORDER BY n.nspname ASC, c.relname ASC",
                &[&rel_oid],
            )
            .await
            .map_err(|e| {
                err_repack_failed(format!("list leaf partitions for '{schema}.{table}' failed: {e}"))
            })?;
        return Ok(leaves
            .into_iter()
            .map(|r| (r.get::<_, String>(0), r.get::<_, String>(1)))
            .collect());
    }

    Ok(vec![(schema.to_string(), table.to_string())])
}

async fn execute_plan(opts: &RepackPlanOptions) -> Result<InspectOutput, OperatorError> {
    let introspector = OperatorIntrospector::connect(&opts.dsn, opts.timeouts).await?;
    let bloat_rows = introspector
        .inspect_bloat(&BloatOptions {
            dsn: opts.dsn.clone(),
            schema: opts.schema.clone(),
            min_dead_pct: opts.min_dead_pct,
            exact: false,
            timeouts: opts.timeouts,
            format: opts.format,
        })
        .await?;

    let client = introspector.client();
    let mut plan_rows = Vec::new();
    for row in bloat_rows {
        if !row.repack_candidate {
            continue;
        }
        let is_ledger = is_a3_ledger_table(client, &row.schema, &row.table).await?;
        let has_maintain = has_maintain_privilege(client, &row.schema, &row.table).await?;
        let index = resolve_repack_index(client, &row.schema, &row.table, None).await?;
        let action = if is_ledger && !opts.include_ledgers {
            "skip_a3_ledger".to_string()
        } else if !has_maintain {
            "missing_maintain".to_string()
        } else if index.is_none() {
            "missing_index".to_string()
        } else {
            "repack".to_string()
        };
        plan_rows.push(RepackPlanRow {
            schema: row.schema,
            table: row.table,
            index,
            dead_tuple_percent: row.dead_tuple_percent,
            has_maintain,
            is_a3_ledger: is_ledger,
            action,
        });
    }

    let stdout = match opts.format {
        OutputFormat::Json => serde_json::to_string_pretty(&RepackPlanEnvelope {
            command: "repack plan",
            ok: true,
            rows: &plan_rows,
        })
        .map_err(|e| err_repack_failed(format!("serialize repack plan json failed: {e}")))?,
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = plan_rows
                .iter()
                .map(|r| {
                    vec![
                        format!("{}.{}", r.schema, r.table),
                        r.index.clone().unwrap_or_else(|| "<none>".to_string()),
                        format!("{:.2}", r.dead_tuple_percent),
                        r.has_maintain.to_string(),
                        r.is_a3_ledger.to_string(),
                        r.action.clone(),
                    ]
                })
                .collect();
            render_ascii_table(
                &[
                    "table",
                    "index",
                    "dead_tuple_pct",
                    "has_maintain",
                    "is_a3_ledger",
                    "action",
                ],
                &table_rows,
            )
        }
    };

    Ok(InspectOutput {
        stdout,
        exit_code: EXIT_OK,
    })
}

async fn execute_run(opts: &RepackRunOptions) -> Result<InspectOutput, OperatorError> {
    let introspector = OperatorIntrospector::connect(&opts.dsn, opts.timeouts).await?;
    let client = introspector.client();

    let targets: Vec<(String, String, Option<String>)> = match &opts.target {
        RepackTarget::Table {
            schema,
            table,
            index,
        } => {
            let expanded = expand_table_targets(client, schema, table).await?;
            let is_partitioned_walk = expanded.len() > 1
                || expanded
                    .first()
                    .is_some_and(|(s, t)| s != schema || t != table);
            expanded
                .into_iter()
                .map(|(s, t)| {
                    // Leaf partitions have distinct child index names; auto-resolve per leaf.
                    let leaf_idx = if is_partitioned_walk {
                        None
                    } else {
                        index.clone()
                    };
                    (s, t, leaf_idx)
                })
                .collect()
        }
        RepackTarget::FromBloat {
            schema,
            min_dead_pct,
        } => {
            let bloat_rows = introspector
                .inspect_bloat(&BloatOptions {
                    dsn: opts.dsn.clone(),
                    schema: schema.clone(),
                    min_dead_pct: *min_dead_pct,
                    exact: false,
                    timeouts: opts.timeouts,
                    format: opts.format,
                })
                .await?;
            bloat_rows
                .into_iter()
                .filter(|r| r.repack_candidate)
                .map(|r| (r.schema, r.table, None))
                .collect()
        }
    };

    let mut run_rows = Vec::with_capacity(targets.len());
    for (schema, table, requested_idx) in targets {
        let fq = format!("{schema}.{table}");
        let is_ledger = is_a3_ledger_table(client, &schema, &table).await?;
        if is_ledger && !opts.include_ledgers {
            run_rows.push(RepackRunRow {
                schema,
                table,
                index: String::new(),
                sql: String::new(),
                status: "skipped_a3_ledger".to_string(),
                elapsed_ms: 0,
            });
            continue;
        }

        if !has_maintain_privilege(client, &schema, &table).await? {
            return Err(err_repack_maintain_required(&fq));
        }

        let Some(index) =
            resolve_repack_index(client, &schema, &table, requested_idx.as_deref()).await?
        else {
            return Err(err_repack_index_missing(&fq));
        };

        let sql = format!("REPACK (CONCURRENTLY) {schema}.{table} USING INDEX {index};");
        if opts.dry_run {
            run_rows.push(RepackRunRow {
                schema,
                table,
                index,
                sql,
                status: "dry_run".to_string(),
                elapsed_ms: 0,
            });
            continue;
        }

        let start = Instant::now();
        client.simple_query(&sql).await.map_err(|e| {
            if e.code().map(|c| c.code()) == Some("42501") {
                err_repack_maintain_required(&fq)
            } else {
                err_repack_failed(format!("REPACK (CONCURRENTLY) on '{fq}' failed: {e}"))
            }
        })?;
        let elapsed_ms = start.elapsed().as_millis() as u64;
        run_rows.push(RepackRunRow {
            schema,
            table,
            index,
            sql,
            status: "repacked".to_string(),
            elapsed_ms,
        });
    }

    let stdout = match opts.format {
        OutputFormat::Json => serde_json::to_string_pretty(&RepackRunEnvelope {
            command: "repack run",
            ok: true,
            dry_run: opts.dry_run,
            rows: &run_rows,
        })
        .map_err(|e| err_repack_failed(format!("serialize repack run json failed: {e}")))?,
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = run_rows
                .iter()
                .map(|r| {
                    vec![
                        format!("{}.{}", r.schema, r.table),
                        r.index.clone(),
                        r.status.clone(),
                        r.elapsed_ms.to_string(),
                    ]
                })
                .collect();
            render_ascii_table(&["table", "index", "status", "elapsed_ms"], &table_rows)
        }
    };

    Ok(InspectOutput {
        stdout,
        exit_code: EXIT_OK,
    })
}

async fn execute_status(opts: &RepackStatusOptions) -> Result<InspectOutput, OperatorError> {
    let introspector = OperatorIntrospector::connect(&opts.dsn, opts.timeouts).await?;
    let rows = introspector
        .client()
        .query(
            "SELECT \
                p.pid, \
                COALESCE(p.datname::text, ''), \
                COALESCE(n.nspname::text, ''), \
                COALESCE(c.relname::text, ''), \
                COALESCE(p.command, ''), \
                COALESCE(p.phase, ''), \
                COALESCE(p.heap_tuples_scanned, 0), \
                COALESCE(p.heap_tuples_inserted, 0), \
                COALESCE(p.heap_blks_total, 0), \
                COALESCE(p.heap_blks_scanned, 0), \
                COALESCE(p.index_rebuild_count, 0) \
             FROM pg_catalog.pg_stat_progress_repack p \
             LEFT JOIN pg_catalog.pg_class c ON c.oid = p.relid \
             LEFT JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             ORDER BY p.pid ASC",
            &[],
        )
        .await
        .map_err(|e| {
            err_repack_failed(format!("query pg_stat_progress_repack failed: {e}"))
        })?;

    let status_rows: Vec<RepackStatusRow> = rows
        .into_iter()
        .map(|r| RepackStatusRow {
            pid: r.get(0),
            datname: r.get(1),
            schema: r.get(2),
            table: r.get(3),
            command: r.get(4),
            phase: r.get(5),
            heap_tuples_scanned: r.get(6),
            heap_tuples_inserted: r.get(7),
            heap_blks_total: r.get(8),
            heap_blks_scanned: r.get(9),
            index_rebuild_count: r.get(10),
        })
        .collect();

    let stdout = match opts.format {
        OutputFormat::Json => serde_json::to_string_pretty(&RepackStatusEnvelope {
            command: "repack status",
            ok: true,
            rows: &status_rows,
        })
        .map_err(|e| err_repack_failed(format!("serialize repack status json failed: {e}")))?,
        OutputFormat::Table => {
            let table_rows: Vec<Vec<String>> = status_rows
                .iter()
                .map(|r| {
                    vec![
                        r.pid.to_string(),
                        format!("{}.{}", r.schema, r.table),
                        r.command.clone(),
                        r.phase.clone(),
                        r.heap_tuples_scanned.to_string(),
                        r.heap_blks_scanned.to_string(),
                    ]
                })
                .collect();
            render_ascii_table(
                &[
                    "pid",
                    "table",
                    "command",
                    "phase",
                    "heap_tuples_scanned",
                    "heap_blks_scanned",
                ],
                &table_rows,
            )
        }
    };

    Ok(InspectOutput {
        stdout,
        exit_code: EXIT_OK,
    })
}

pub async fn run_repack_command(args: &[String]) -> Result<InspectOutput, OperatorError> {
    match parse_repack_args(args)? {
        RepackCommand::Help(text) => Ok(InspectOutput {
            stdout: text.to_string(),
            exit_code: EXIT_OK,
        }),
        RepackCommand::Plan(opts) => execute_plan(&opts).await,
        RepackCommand::Run(opts) => execute_run(&opts).await,
        RepackCommand::Status(opts) => execute_status(&opts).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn parse_repack_help_and_default_timeouts() {
        assert_eq!(
            parse_repack_args(&[]).unwrap(),
            RepackCommand::Help(HELP_REPACK_OVERVIEW)
        );
        assert_eq!(
            parse_repack_args(&s(&["plan", "--help"])).unwrap(),
            RepackCommand::Help(HELP_REPACK_PLAN)
        );
        let cmd = parse_repack_args(&s(&[
            "run",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
            "--table",
            "desk.work_item",
            "--dry-run",
        ]))
        .expect("valid repack run");
        match cmd {
            RepackCommand::Run(opts) => {
                assert_eq!(opts.timeouts.lock_timeout_ms, 5_000);
                assert_eq!(opts.timeouts.statement_timeout_ms, 300_000);
                assert!(opts.dry_run);
                assert!(!opts.include_ledgers);
            }
            other => panic!("expected Run, got {other:?}"),
        }
    }

    #[test]
    fn parse_repack_rejects_conflicting_table_and_from_bloat() {
        let err = parse_repack_args(&s(&[
            "run",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
            "--table",
            "desk.work_item",
            "--from-bloat",
        ]))
        .expect_err("conflicting target flags must fail");
        assert_eq!(err.code, ERR_REPACK_INVALID_ARGS);
    }

    #[test]
    fn ste100_repack_error_messages_match_spec() {
        let e1 = err_repack_maintain_required("desk.work_item");
        assert_eq!(e1.code, ERR_REPACK_MAINTAIN_REQUIRED);
        assert_eq!(
            e1.message,
            "Role 'pgaaf_direct_operator' lacks MAINTAIN privilege on 'desk.work_item'. Grant MAINTAIN and retry."
        );
        let e2 = err_repack_index_missing("desk.heap_only");
        assert_eq!(e2.code, ERR_REPACK_INDEX_MISSING);
        assert_eq!(
            e2.message,
            "Table 'desk.heap_only' has no primary key or replica identity index for REPACK (CONCURRENTLY)."
        );
    }
}
