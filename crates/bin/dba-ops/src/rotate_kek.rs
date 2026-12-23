#![forbid(unsafe_code)]

use crate::inspect::{
    EXIT_OK, EXIT_OPERATIONAL_ERROR, InspectOutput, OperatorError, OutputFormat, SessionTimeouts,
    apply_operator_session_timeouts, parse_format_with, parse_timeouts_with, render_ascii_table,
    validate_operator_dsn_mtls, verify_direct_operator_preflight,
};
use crate::offboard::ERR_TENANT_INVALID_ARGS;
use crate::{flag_value, has_flag};
use pgaaf_core_axioms::{TenantId, Uuid};
use pgaaf_strata::tokio_postgres::{Client, Row};
use pgaaf_strata::{
    ERR_KEK_RING_INVALID, KekProvider, KekRing, MasterKek, TelemetrySink, TenantDek,
    connect_checked,
};
use serde::Serialize;
use std::time::Instant;

pub const DEFAULT_ROTATE_BATCH_SIZE: i32 = 100;
pub const MAX_ROTATE_BATCH_SIZE: i32 = 1_000;

pub const ERR_KEK_VERSION_MISSING: &str = "ERR_KEK_VERSION_MISSING";
pub const ERR_KEK_DIGEST_MISMATCH: &str = "ERR_KEK_DIGEST_MISMATCH";
pub const ERR_TENANT_ROTATE_KEK_FAILED: &str = "ERR_TENANT_ROTATE_KEK_FAILED";

pub const HELP_TENANT_ROTATE_KEK: &str = "\
dba-ops tenant rotate-kek --dsn DSN --from-version V_OLD --to-version V_NEW [--tenant-id UUID] [--batch-size N] [--dry-run] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Re-wrap active tenant DEKs in runtime.tenant_keys from V_OLD to V_NEW as pgaaf_direct_operator over verified mTLS without modifying A3 Fact Ledgers. Defaults: --batch-size 100, --lock-timeout 5000, --statement-timeout 30000.";

pub fn err_kek_ring_invalid(reason: impl std::fmt::Display) -> OperatorError {
    OperatorError {
        code: ERR_KEK_RING_INVALID,
        message: format!(
            "Invalid KEK ring configuration: '{reason}'. Fix PGAAF_TENANT_KEK_RING or PGAAF_TENANT_KEK_ACTIVE_VERSION and retry."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_kek_version_missing(version: i16) -> OperatorError {
    OperatorError {
        code: ERR_KEK_VERSION_MISSING,
        message: format!(
            "KEK version '{version}' is absent from KekRing. Load the required key version and retry."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_kek_digest_mismatch(tenant_id: Uuid) -> OperatorError {
    OperatorError {
        code: ERR_KEK_DIGEST_MISMATCH,
        message: format!(
            "Unwrapped DEK digest for tenant '{tenant_id}' does not match runtime.tenant_keys.key_digest_sha256. Abort rotation."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_invalid_args(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_TENANT_INVALID_ARGS,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_rotate_failed(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_TENANT_ROTATE_KEK_FAILED,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

/// Options for online zero-ledger-rewrite KEK rotation (`dba-ops tenant rotate-kek`, `ADR-071`).
#[derive(Debug, Clone)]
pub struct TenantRotateKekOptions {
    pub dsn: String,
    pub from_version: i16,
    pub to_version: i16,
    pub tenant_id: Option<Uuid>,
    pub batch_size: i32,
    pub dry_run: bool,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
    pub kek_ring: Option<KekRing>,
}

/// Machine-readable report emitted by `dba-ops tenant rotate-kek` (`0532` §10.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RotateKekReport {
    pub command: String,
    pub ok: bool,
    pub from_version: i16,
    pub to_version: i16,
    pub dry_run: bool,
    pub rotated: u64,
    pub already_current: u64,
    pub skipped_shredded: u64,
    pub failed: u64,
    pub duration_ms: u64,
}

pub fn parse_rotate_kek_args(args: &[String]) -> Result<TenantRotateKekOptions, OperatorError> {
    let dsn = flag_value(args, "--dsn")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| err_invalid_args("Missing required --dsn argument."))?;

    let from_raw = flag_value(args, "--from-version")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| err_invalid_args("Missing required --from-version argument."))?;
    let from_version: i16 = from_raw.parse().map_err(|_| {
        err_invalid_args(format!(
            "Invalid --from-version value '{from_raw}'. Specify an integer >= 1."
        ))
    })?;
    if from_version < 1 {
        return Err(err_invalid_args(format!(
            "--from-version must be >= 1, got {from_version}."
        )));
    }

    let to_raw = flag_value(args, "--to-version")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| err_invalid_args("Missing required --to-version argument."))?;
    let to_version: i16 = to_raw.parse().map_err(|_| {
        err_invalid_args(format!(
            "Invalid --to-version value '{to_raw}'. Specify an integer >= 1."
        ))
    })?;
    if to_version < 1 {
        return Err(err_invalid_args(format!(
            "--to-version must be >= 1, got {to_version}."
        )));
    }
    if from_version == to_version {
        return Err(err_invalid_args(format!(
            "--from-version and --to-version must differ, got {from_version}."
        )));
    }

    let tenant_id = match flag_value(args, "--tenant-id") {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(err_invalid_args("Invalid --tenant-id UUID: value is empty."));
            }
            Some(Uuid::parse_str(trimmed).map_err(|e| {
                err_invalid_args(format!("Invalid --tenant-id UUID '{trimmed}': {e}"))
            })?)
        }
        None => None,
    };

    let batch_size = match flag_value(args, "--batch-size") {
        Some(raw) => {
            let n: i32 = raw.parse().map_err(|_| {
                err_invalid_args(format!(
                    "Invalid --batch-size value '{raw}'. Specify an integer between 1 and {MAX_ROTATE_BATCH_SIZE}."
                ))
            })?;
            if !(1..=MAX_ROTATE_BATCH_SIZE).contains(&n) {
                return Err(err_invalid_args(format!(
                    "--batch-size must be between 1 and {MAX_ROTATE_BATCH_SIZE}, got {n}."
                )));
            }
            n
        }
        None => DEFAULT_ROTATE_BATCH_SIZE,
    };

    let dry_run = has_flag(args, "--dry-run");
    let timeouts = parse_timeouts_with(args, err_invalid_args)?;
    let format = parse_format_with(args, err_invalid_args)?;

    Ok(TenantRotateKekOptions {
        dsn,
        from_version,
        to_version,
        tenant_id,
        batch_size,
        dry_run,
        timeouts,
        format,
        kek_ring: None,
    })
}

fn resolve_kek_ring(opts: &TenantRotateKekOptions) -> Result<KekRing, OperatorError> {
    if opts.from_version < 1 {
        return Err(err_invalid_args(format!(
            "--from-version must be >= 1, got {}.",
            opts.from_version
        )));
    }
    if opts.to_version < 1 {
        return Err(err_invalid_args(format!(
            "--to-version must be >= 1, got {}.",
            opts.to_version
        )));
    }
    if opts.from_version == opts.to_version {
        return Err(err_invalid_args(format!(
            "--from-version and --to-version must differ, got {}.",
            opts.from_version
        )));
    }

    let ring = match &opts.kek_ring {
        Some(ring) => ring.clone(),
        None => match KekRing::from_env() {
            Ok(Some(ring)) => ring,
            Ok(None) => return Err(err_kek_version_missing(opts.from_version)),
            Err(err) => return Err(err_kek_ring_invalid(err)),
        },
    };

    if ring.get(opts.from_version).is_none() {
        return Err(err_kek_version_missing(opts.from_version));
    }
    if ring.get(opts.to_version).is_none() {
        return Err(err_kek_version_missing(opts.to_version));
    }

    Ok(ring)
}

fn resolve_rotation_keys<'a>(
    ring: &'a KekRing,
    opts: &TenantRotateKekOptions,
) -> Result<(&'a MasterKek, &'a MasterKek), OperatorError> {
    let from_kek = ring
        .get(opts.from_version)
        .ok_or_else(|| err_kek_version_missing(opts.from_version))?;
    let to_kek = ring
        .get(opts.to_version)
        .ok_or_else(|| err_kek_version_missing(opts.to_version))?;
    Ok((from_kek, to_kek))
}

#[derive(Default)]
struct RotationCounters {
    rotated: u64,
    already_current: u64,
    skipped_shredded: u64,
    failed: u64,
}

impl RotationCounters {
    fn record_outcome(
        &mut self,
        outcome: &str,
        dry_run: bool,
        telemetry: Option<&TelemetrySink>,
    ) {
        let metric_outcome = match outcome {
            "rotated" => {
                self.rotated += 1;
                "rotated"
            }
            "already_current" => {
                self.already_current += 1;
                "already_current"
            }
            "skipped_shredded" => {
                self.skipped_shredded += 1;
                "skipped_shredded"
            }
            _ => {
                self.failed += 1;
                "failed"
            }
        };
        if !dry_run
            && let Some(sink) = telemetry
        {
            sink.record_kek_rotation(metric_outcome);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn commit_rotated_key(
    client: &mut Client,
    opts: &TenantRotateKekOptions,
    tenant_id: Uuid,
    kid: Uuid,
    new_wrapped: &[u8],
    key_digest_sha256: &str,
    counters: &mut RotationCounters,
    telemetry: Option<&TelemetrySink>,
) -> Result<(), OperatorError> {
    let tx = client.transaction().await.map_err(|e| {
        err_rotate_failed(format!(
            "begin rotate transaction for tenant '{tenant_id}' failed: {e}"
        ))
    })?;

    let outcome_res = tx
        .query_one(
            "SELECT runtime.rotate_tenant_key($1, $2, $3, $4, $5, $6)",
            &[
                &tenant_id,
                &kid,
                &opts.from_version,
                &opts.to_version,
                &new_wrapped,
                &key_digest_sha256,
            ],
        )
        .await;

    match outcome_res {
        Ok(outcome_row) => {
            let outcome: String = outcome_row.get(0);
            tx.commit().await.map_err(|e| {
                err_rotate_failed(format!(
                    "commit rotate transaction for tenant '{tenant_id}' failed: {e}"
                ))
            })?;
            counters.record_outcome(&outcome, false, telemetry);
            Ok(())
        }
        Err(pg_err) if pg_err.code().map(|c| c.code()) == Some("55P03") => {
            let _ = tx.rollback().await;
            counters.record_outcome("failed", false, telemetry);
            Ok(())
        }
        Err(pg_err) => {
            let _ = tx.rollback().await;
            Err(err_rotate_failed(format!(
                "runtime.rotate_tenant_key for tenant '{tenant_id}' failed: {pg_err}"
            )))
        }
    }
}

async fn process_rotation_row(
    client: &mut Client,
    opts: &TenantRotateKekOptions,
    from_kek: &MasterKek,
    to_kek: &MasterKek,
    row: &Row,
    counters: &mut RotationCounters,
    telemetry: Option<&TelemetrySink>,
) -> Result<(Uuid, Uuid), OperatorError> {
    let tenant_id: Uuid = row.get(0);
    let kid: Uuid = row.get(1);
    let kek_version: i16 = row.get(2);
    let wrapped_dek: Vec<u8> = row.get(3);
    let key_digest_sha256: String = row.get(4);
    let key_state: String = row.get(5);

    if key_state == "shredded" {
        counters.record_outcome("skipped_shredded", opts.dry_run, telemetry);
        return Ok((tenant_id, kid));
    }
    if kek_version == opts.to_version {
        counters.record_outcome("already_current", opts.dry_run, telemetry);
        return Ok((tenant_id, kid));
    }
    if kek_version != opts.from_version {
        return Ok((tenant_id, kid));
    }

    let dek = TenantDek::unwrap(&wrapped_dek, from_kek, TenantId(tenant_id), kid).map_err(|e| {
        err_rotate_failed(format!(
            "unwrap tenant DEK for tenant '{tenant_id}' under KEK version {} failed: {e}",
            opts.from_version
        ))
    })?;

    if dek.digest_sha256_hex() != key_digest_sha256 {
        return Err(err_kek_digest_mismatch(tenant_id));
    }

    let new_wrapped = dek.wrap(to_kek, TenantId(tenant_id)).map_err(|e| {
        err_rotate_failed(format!(
            "re-wrap tenant DEK for tenant '{tenant_id}' under KEK version {} failed: {e}",
            opts.to_version
        ))
    })?;

    if opts.dry_run {
        counters.rotated += 1;
        return Ok((tenant_id, kid));
    }

    commit_rotated_key(
        client,
        opts,
        tenant_id,
        kid,
        &new_wrapped,
        &key_digest_sha256,
        counters,
        telemetry,
    )
    .await?;
    Ok((tenant_id, kid))
}

/// Runs online KEK rotation with optional [`TelemetrySink`] instrumentation (`ADR-071`).
pub async fn run_rotate_kek_with_telemetry(
    opts: &TenantRotateKekOptions,
    telemetry: Option<&TelemetrySink>,
) -> Result<RotateKekReport, OperatorError> {
    let started = Instant::now();
    let ring = resolve_kek_ring(opts)?;
    let (from_kek, to_kek) = resolve_rotation_keys(&ring, opts)?;

    validate_operator_dsn_mtls(&opts.dsn)?;
    let mut client = connect_checked(&opts.dsn)
        .await
        .map_err(err_rotate_failed)?;
    verify_direct_operator_preflight(&opts.dsn, &client).await?;
    apply_operator_session_timeouts(&client, opts.timeouts).await?;

    let mut after_tenant_id: Option<Uuid> = None;
    let mut after_kid: Option<Uuid> = None;
    let mut counters = RotationCounters::default();

    loop {
        let rows = client
            .query(
                "SELECT tenant_id, kid, kek_version, wrapped_dek, key_digest_sha256, key_state \
                 FROM runtime.list_tenant_keys_for_rotation($1, $2, $3, $4, $5, $6)",
                &[
                    &opts.from_version,
                    &opts.to_version,
                    &opts.tenant_id,
                    &after_tenant_id,
                    &after_kid,
                    &opts.batch_size,
                ],
            )
            .await
            .map_err(|e| {
                err_rotate_failed(format!(
                    "query runtime.list_tenant_keys_for_rotation failed: {e}"
                ))
            })?;

        if rows.is_empty() {
            break;
        }

        let batch_len = rows.len() as i32;
        for row in &rows {
            let (tenant_id, kid) = process_rotation_row(
                &mut client,
                opts,
                from_kek,
                to_kek,
                row,
                &mut counters,
                telemetry,
            )
            .await?;
            after_tenant_id = Some(tenant_id);
            after_kid = Some(kid);
        }

        if batch_len < opts.batch_size {
            break;
        }
    }

    Ok(RotateKekReport {
        command: "tenant rotate-kek".to_string(),
        ok: counters.failed == 0,
        from_version: opts.from_version,
        to_version: opts.to_version,
        dry_run: opts.dry_run,
        rotated: counters.rotated,
        already_current: counters.already_current,
        skipped_shredded: counters.skipped_shredded,
        failed: counters.failed,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

/// Runs online KEK rotation without telemetry instrumentation.
pub async fn run_rotate_kek(opts: &TenantRotateKekOptions) -> Result<RotateKekReport, OperatorError> {
    run_rotate_kek_with_telemetry(opts, None).await
}

pub(crate) async fn execute_rotate_kek(
    opts: &TenantRotateKekOptions,
) -> Result<InspectOutput, OperatorError> {
    let report = run_rotate_kek(opts).await?;
    let stdout = match opts.format {
        OutputFormat::Json => serde_json::to_string_pretty(&report)
            .map_err(|e| err_rotate_failed(format!("serialize RotateKekReport failed: {e}")))?,
        OutputFormat::Table => render_ascii_table(
            &[
                "from_version",
                "to_version",
                "dry_run",
                "rotated",
                "already_current",
                "skipped_shredded",
                "failed",
                "duration_ms",
            ],
            &[vec![
                report.from_version.to_string(),
                report.to_version.to_string(),
                report.dry_run.to_string(),
                report.rotated.to_string(),
                report.already_current.to_string(),
                report.skipped_shredded.to_string(),
                report.failed.to_string(),
                report.duration_ms.to_string(),
            ]],
        ),
    };

    Ok(InspectOutput {
        stdout,
        exit_code: if report.ok {
            EXIT_OK
        } else {
            EXIT_OPERATIONAL_ERROR
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::{DEFAULT_LOCK_TIMEOUT_MS, DEFAULT_STATEMENT_TIMEOUT_MS};
    use crate::offboard::{TenantCommand, parse_tenant_args};
    use pgaaf_strata::MasterKek;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn rotate_kek_parses_defaults_and_flags() {
        let cmd = parse_tenant_args(&s(&[
            "rotate-kek",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
            "--from-version",
            "1",
            "--to-version",
            "2",
        ]))
        .expect("valid rotate-kek args");

        let TenantCommand::RotateKek(opts) = cmd else {
            panic!("expected RotateKek command");
        };
        assert_eq!(opts.from_version, 1);
        assert_eq!(opts.to_version, 2);
        assert_eq!(opts.tenant_id, None);
        assert_eq!(opts.batch_size, 100);
        assert!(!opts.dry_run);
        assert_eq!(opts.timeouts.lock_timeout_ms, DEFAULT_LOCK_TIMEOUT_MS);
        assert_eq!(opts.timeouts.statement_timeout_ms, DEFAULT_STATEMENT_TIMEOUT_MS);
        assert_eq!(opts.format, OutputFormat::Json);

        let tid = Uuid::now_v7();
        let tid_str = tid.to_string();
        let cmd2 = parse_tenant_args(&s(&[
            "rotate-kek",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
            "--from-version",
            "1",
            "--to-version",
            "2",
            "--tenant-id",
            &tid_str,
            "--batch-size",
            "50",
            "--dry-run",
            "--lock-timeout",
            "2500",
            "--statement-timeout",
            "15000",
            "--format",
            "table",
        ]))
        .expect("valid explicit rotate-kek args");

        let TenantCommand::RotateKek(opts2) = cmd2 else {
            panic!("expected RotateKek command");
        };
        assert_eq!(opts2.tenant_id, Some(tid));
        assert_eq!(opts2.batch_size, 50);
        assert!(opts2.dry_run);
        assert_eq!(opts2.timeouts.lock_timeout_ms, 2500);
        assert_eq!(opts2.timeouts.statement_timeout_ms, 15000);
        assert_eq!(opts2.format, OutputFormat::Table);
    }

    #[test]
    fn rotate_kek_help_and_validation_errors() {
        let help = parse_tenant_args(&s(&["rotate-kek", "--help"])).expect("help");
        assert!(matches!(help, TenantCommand::Help(h) if h == HELP_TENANT_ROTATE_KEK));
        assert!(HELP_TENANT_ROTATE_KEK.contains("--batch-size 100"));
        assert!(HELP_TENANT_ROTATE_KEK.contains("--lock-timeout 5000"));
        assert!(HELP_TENANT_ROTATE_KEK.contains("--statement-timeout 30000"));

        let same_ver = parse_tenant_args(&s(&[
            "rotate-kek",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
            "--from-version",
            "2",
            "--to-version",
            "2",
        ]))
        .expect_err("identical versions must fail");
        assert_eq!(same_ver.code, ERR_TENANT_INVALID_ARGS);

        let zero_ver = parse_tenant_args(&s(&[
            "rotate-kek",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db",
            "--from-version",
            "0",
            "--to-version",
            "2",
        ]))
        .expect_err("version < 1 must fail");
        assert_eq!(zero_ver.code, ERR_TENANT_INVALID_ARGS);
    }

    #[test]
    fn ste100_error_strings_and_missing_version_preflight() {
        let ring_err = err_kek_ring_invalid("duplicate KEK version 1");
        assert_eq!(ring_err.code, ERR_KEK_RING_INVALID);
        assert_eq!(
            ring_err.message,
            "Invalid KEK ring configuration: 'duplicate KEK version 1'. Fix PGAAF_TENANT_KEK_RING or PGAAF_TENANT_KEK_ACTIVE_VERSION and retry."
        );

        let ver_err = err_kek_version_missing(2);
        assert_eq!(ver_err.code, ERR_KEK_VERSION_MISSING);
        assert_eq!(
            ver_err.message,
            "KEK version '2' is absent from KekRing. Load the required key version and retry."
        );

        let tid = Uuid::now_v7();
        let dig_err = err_kek_digest_mismatch(tid);
        assert_eq!(dig_err.code, ERR_KEK_DIGEST_MISMATCH);
        assert_eq!(
            dig_err.message,
            format!(
                "Unwrapped DEK digest for tenant '{tid}' does not match runtime.tenant_keys.key_digest_sha256. Abort rotation."
            )
        );

        let v1_only = KekRing::from_single(
            MasterKek::from_hex(
                1,
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            )
            .expect("v1"),
        );
        let opts = TenantRotateKekOptions {
            dsn: "postgres://pgaaf_direct_operator:pw@127.0.0.1:55432/db".to_string(),
            from_version: 1,
            to_version: 2,
            tenant_id: None,
            batch_size: DEFAULT_ROTATE_BATCH_SIZE,
            dry_run: true,
            timeouts: SessionTimeouts::default(),
            format: OutputFormat::Json,
            kek_ring: Some(v1_only),
        };
        let missing = resolve_kek_ring(&opts).expect_err("missing v2 must fail fast");
        assert_eq!(missing.code, ERR_KEK_VERSION_MISSING);
        assert!(missing.message.contains("KEK version '2' is absent from KekRing"));
    }

    #[test]
    fn rotate_kek_report_json_schema_matches_spec() {
        let report = RotateKekReport {
            command: "tenant rotate-kek".to_string(),
            ok: true,
            from_version: 1,
            to_version: 2,
            dry_run: false,
            rotated: 3,
            already_current: 1,
            skipped_shredded: 2,
            failed: 0,
            duration_ms: 42,
        };
        let val = serde_json::to_value(&report).expect("serialize report");
        let obj = val.as_object().expect("json object");
        assert_eq!(obj.len(), 10);
        assert_eq!(obj["command"], "tenant rotate-kek");
        assert_eq!(obj["ok"], true);
        assert_eq!(obj["from_version"], 1);
        assert_eq!(obj["to_version"], 2);
        assert_eq!(obj["dry_run"], false);
        assert_eq!(obj["rotated"], 3);
        assert_eq!(obj["already_current"], 1);
        assert_eq!(obj["skipped_shredded"], 2);
        assert_eq!(obj["failed"], 0);
        assert_eq!(obj["duration_ms"], 42);
    }
}
