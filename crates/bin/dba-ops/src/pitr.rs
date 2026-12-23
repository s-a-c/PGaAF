#![forbid(unsafe_code)]

use crate::inspect::{
    DEFAULT_APP_SCHEMAS, EXIT_CORRUPTION_DETECTED, EXIT_OK, EXIT_OPERATIONAL_ERROR, InspectOutput,
    OperatorError, OutputFormat, parse_format_with, render_ascii_table, validate_operator_dsn_mtls,
};
use crate::{flag_value, is_safe_ident};
use pgaaf_core_axioms::Uuid;
use pgaaf_strata::connect_checked;
use serde::Serialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const DEFAULT_PG19_IMAGE: &str = "pgaaf/postgres19-plpgsql-check:19.0-2.11.1";
pub const DEFAULT_MAX_RTO_SECS: u64 = 60;
pub const DEFAULT_RESTORE_PORT: u16 = 55453;
pub const MAX_ALLOWED_RTO_SECS: u64 = 3600;

pub const ERR_PITR_VERIFY_FAILED: &str = "ERR_PITR_VERIFY_FAILED";
pub const ERR_PITR_RTO_EXCEEDED: &str = "ERR_PITR_RTO_EXCEEDED";
pub const ERR_PITR_ASSERTION_FAILED: &str = "ERR_PITR_ASSERTION_FAILED";
pub const ERR_PITR_INVALID_ARGS: &str = "ERR_PITR_INVALID_ARGS";
pub const ERR_PITR_EXEC_FAILED: &str = "ERR_PITR_EXEC_FAILED";

pub const HELP_PITR_OVERVIEW: &str = "\
dba-ops pitr <backup|verify|drill> [OPTIONS]
  backup  Create a SHA-256 checksummed base backup with pg_basebackup.
  verify  Validate backup manifest checksums with pg_verifybackup.
  drill   Run a full PITR restore drill, verify RPO=0 and RTO, and run amcheck.";

pub const HELP_PITR_BACKUP: &str = "\
dba-ops pitr backup --dsn DSN --out DIR [--format json|table]
Create a SHA-256 checksummed base backup with pg_basebackup.";

pub const HELP_PITR_VERIFY: &str = "\
dba-ops pitr verify --backup-dir DIR [--format json|table]
Validate backup manifest checksums with pg_verifybackup.";

pub const HELP_PITR_DRILL: &str = "\
dba-ops pitr drill --dsn DSN --backup-dir DIR --archive-dir DIR --restore-point NAME [--max-rto-secs N] [--restore-port N] [--expect-sql SQL] [--exclude-sql SQL] [--docker-image IMAGE] [--format json|table]
Run a full PITR restore drill, verify RPO=0 and RTO, and run amcheck.";

pub fn err_pitr_verify_failed(dir: &str) -> OperatorError {
    OperatorError {
        code: ERR_PITR_VERIFY_FAILED,
        message: format!(
            "Backup verification failed for '{dir}'. Inspect the manifest output and take a new base backup."
        ),
        exit_code: EXIT_CORRUPTION_DETECTED,
    }
}

pub fn err_pitr_rto_exceeded(actual_secs: u64, max_secs: u64) -> OperatorError {
    OperatorError {
        code: ERR_PITR_RTO_EXCEEDED,
        message: format!(
            "Recovery took '{actual_secs}s' and exceeded the '{max_secs}s' RTO limit."
        ),
        exit_code: EXIT_CORRUPTION_DETECTED,
    }
}

fn err_pitr_assertion_failed(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_PITR_ASSERTION_FAILED,
        message: message.into(),
        exit_code: EXIT_CORRUPTION_DETECTED,
    }
}

fn err_invalid_args(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_PITR_INVALID_ARGS,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_exec_failed(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_PITR_EXEC_FAILED,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitrBackupOptions {
    pub dsn: String,
    pub out_dir: PathBuf,
    pub docker_image: String,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitrVerifyOptions {
    pub backup_dir: PathBuf,
    pub docker_image: String,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitrDrillOptions {
    pub dsn: String,
    pub archive_dir: PathBuf,
    pub restore_point: String,
    pub backup_dir: PathBuf,
    pub max_rto_secs: u64,
    pub restore_port: u16,
    pub expect_sql: Option<String>,
    pub exclude_sql: Option<String>,
    pub docker_image: String,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PitrCommand {
    Help(&'static str),
    Backup(PitrBackupOptions),
    Verify(PitrVerifyOptions),
    Drill(PitrDrillOptions),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PitrBackupReport {
    pub command: String,
    pub ok: bool,
    pub out_dir: String,
    pub manifest_exists: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PitrVerifyReport {
    pub command: String,
    pub ok: bool,
    pub backup_dir: String,
    pub backup_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PitrDrillReport {
    pub command: String,
    pub ok: bool,
    pub restore_point: String,
    pub backup_verified: bool,
    pub rpo_zero_verified: bool,
    pub post_target_excluded: bool,
    pub amcheck_clean: bool,
    pub indexes_checked: usize,
    pub rto_secs: f64,
    pub max_rto_secs: u64,
}

fn default_pg19_image() -> String {
    env::var("PGAAF_PG19_IMAGE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_PG19_IMAGE.to_string())
}

pub fn is_valid_restore_point_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        && !name.starts_with('-')
}

fn parse_format(args: &[String]) -> Result<OutputFormat, OperatorError> {
    parse_format_with(args, err_invalid_args)
}

pub fn parse_pitr_args(args: &[String]) -> Result<PitrCommand, OperatorError> {
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h" | "help") {
        return Ok(PitrCommand::Help(HELP_PITR_OVERVIEW));
    }

    let sub = args[0].as_str();
    let rest = &args[1..];
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        return match sub {
            "backup" => Ok(PitrCommand::Help(HELP_PITR_BACKUP)),
            "verify" => Ok(PitrCommand::Help(HELP_PITR_VERIFY)),
            "drill" => Ok(PitrCommand::Help(HELP_PITR_DRILL)),
            _ => Ok(PitrCommand::Help(HELP_PITR_OVERVIEW)),
        };
    }

    let format = parse_format(rest)?;
    let docker_image = flag_value(rest, "--docker-image")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(default_pg19_image);

    match sub {
        "backup" => {
            let dsn = flag_value(rest, "--dsn")
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| err_invalid_args("Missing required --dsn argument."))?;
            let out_dir = flag_value(rest, "--out")
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| err_invalid_args("Missing required --out DIR argument."))?;
            Ok(PitrCommand::Backup(PitrBackupOptions {
                dsn,
                out_dir,
                docker_image,
                format,
            }))
        }
        "verify" => {
            let backup_dir = flag_value(rest, "--backup-dir")
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| err_invalid_args("Missing required --backup-dir DIR argument."))?;
            Ok(PitrCommand::Verify(PitrVerifyOptions {
                backup_dir,
                docker_image,
                format,
            }))
        }
        "drill" => {
            let dsn = flag_value(rest, "--dsn")
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| err_invalid_args("Missing required --dsn argument."))?;
            let archive_dir = flag_value(rest, "--archive-dir")
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| err_invalid_args("Missing required --archive-dir DIR argument."))?;
            let restore_point = flag_value(rest, "--restore-point")
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| err_invalid_args("Missing required --restore-point NAME argument."))?;
            if !is_valid_restore_point_name(&restore_point) {
                return Err(err_invalid_args(format!(
                    "Invalid --restore-point '{restore_point}'. Use 1-63 ASCII alphanumeric, '_', '-', or '.' characters."
                )));
            }
            let backup_dir = flag_value(rest, "--backup-dir")
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| {
                    err_invalid_args(
                        "Missing required --backup-dir DIR argument. Provide a base backup taken before --restore-point.",
                    )
                })?;
            let max_rto_secs = match flag_value(rest, "--max-rto-secs") {
                Some(raw) => {
                    let parsed: u64 = raw.parse().map_err(|_| {
                        err_invalid_args(format!(
                            "Invalid --max-rto-secs value '{raw}'. Use an integer between 1 and {MAX_ALLOWED_RTO_SECS}."
                        ))
                    })?;
                    if !(1..=MAX_ALLOWED_RTO_SECS).contains(&parsed) {
                        return Err(err_invalid_args(format!(
                            "--max-rto-secs must be between 1 and {MAX_ALLOWED_RTO_SECS}, got {parsed}."
                        )));
                    }
                    parsed
                }
                None => DEFAULT_MAX_RTO_SECS,
            };
            let restore_port = match flag_value(rest, "--restore-port") {
                Some(raw) => {
                    let parsed: u16 = raw.parse().map_err(|_| {
                        err_invalid_args(format!("Invalid --restore-port value '{raw}'."))
                    })?;
                    if parsed == 0 {
                        return Err(err_invalid_args("--restore-port must be > 0."));
                    }
                    parsed
                }
                None => DEFAULT_RESTORE_PORT,
            };
            let expect_sql = flag_value(rest, "--expect-sql").filter(|s| !s.trim().is_empty());
            let exclude_sql = flag_value(rest, "--exclude-sql").filter(|s| !s.trim().is_empty());

            Ok(PitrCommand::Drill(PitrDrillOptions {
                dsn,
                archive_dir,
                restore_point,
                backup_dir,
                max_rto_secs,
                restore_port,
                expect_sql,
                exclude_sql,
                docker_image,
                format,
            }))
        }
        other => Err(err_invalid_args(format!(
            "Unknown pitr subcommand '{other}'. Expected backup, verify, or drill."
        ))),
    }
}

fn local_pg_tool_is_v19(tool: &str) -> bool {
    let Ok(output) = Command::new(tool).arg("--version").output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace().any(|tok| {
        tok.split('.')
            .next()
            .and_then(|maj| maj.parse::<u32>().ok())
            .is_some_and(|maj| maj >= 19)
    })
}

fn rewrite_dsn_for_docker_host(dsn: &str) -> String {
    if cfg!(target_os = "linux") {
        dsn.to_string()
    } else {
        dsn.replace("@127.0.0.1:", "@host.docker.internal:")
            .replace("@localhost:", "@host.docker.internal:")
    }
}

fn rewrite_dsn_host_port(dsn: &str, new_host: &str, new_port: u16) -> Result<String, OperatorError> {
    let (scheme, rest) = if let Some(r) = dsn.strip_prefix("postgres://") {
        ("postgres://", r)
    } else if let Some(r) = dsn.strip_prefix("postgresql://") {
        ("postgresql://", r)
    } else {
        return Err(err_invalid_args(
            "DSN must use postgres:// or postgresql:// URI syntax for PITR drill.",
        ));
    };
    let (auth, host_and_path) = match rest.split_once('@') {
        Some((a, h)) => (format!("{a}@"), h),
        None => (String::new(), rest),
    };
    let path = match host_and_path.find('/') {
        Some(idx) => &host_and_path[idx..],
        None => "/postgres",
    };
    // Strip any query params that may conflict with local ephemeral container connect
    let db_path = path.split('?').next().unwrap_or("/postgres");
    Ok(format!("{scheme}{auth}{new_host}:{new_port}{db_path}"))
}

fn canonicalize_or_abs(path: &Path) -> Result<PathBuf, OperatorError> {
    if path.exists() {
        fs::canonicalize(path).map_err(|e| {
            err_exec_failed(format!("failed to resolve path '{}': {e}", path.display()))
        })
    } else if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        let cwd = env::current_dir()
            .map_err(|e| err_exec_failed(format!("failed to read current directory: {e}")))?;
        Ok(cwd.join(path))
    }
}

fn prepare_docker_dsn_and_cert_mounts(
    dsn: &str,
) -> Result<(String, Vec<(PathBuf, String)>), OperatorError> {
    let rewritten_host = rewrite_dsn_for_docker_host(dsn);
    let mut mounts: Vec<(PathBuf, String)> = Vec::new();
    let cert_map = [
        ("sslrootcert", "/pitr-certs/root.crt"),
        ("sslcert", "/pitr-certs/client.crt"),
        ("sslkey", "/pitr-certs/client.key"),
    ];

    if rewritten_host.starts_with("postgres://") || rewritten_host.starts_with("postgresql://") {
        let Some((base, query)) = rewritten_host.split_once('?') else {
            return Ok((rewritten_host, mounts));
        };
        let mut new_params: Vec<String> = Vec::new();
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            if let Some((k, v)) = pair.split_once('=')
                && let Some((_, container_path)) = cert_map.iter().find(|(ck, _)| *ck == k)
                && !v.is_empty()
                && !(k == "sslrootcert" && v == "system")
            {
                let host_path = fs::canonicalize(Path::new(v)).map_err(|e| {
                    err_exec_failed(format!(
                        "failed to resolve host TLS file for '{k}': {e}"
                    ))
                })?;
                if !mounts.iter().any(|(_, cp)| cp == container_path) {
                    mounts.push((host_path, (*container_path).to_string()));
                }
                new_params.push(format!("{k}={container_path}"));
                continue;
            }
            new_params.push(pair.to_string());
        }
        let rebuilt = if new_params.is_empty() {
            base.to_string()
        } else {
            format!("{base}?{}", new_params.join("&"))
        };
        return Ok((rebuilt, mounts));
    }

    let mut tokens: Vec<String> = Vec::new();
    for tok in rewritten_host.split_whitespace() {
        if let Some((k, raw_v)) = tok.split_once('=')
            && let Some((_, container_path)) = cert_map.iter().find(|(ck, _)| *ck == k)
        {
            let v = raw_v.trim_matches('\'').trim_matches('"');
            if !v.is_empty() && !(k == "sslrootcert" && v == "system") {
                let host_path = fs::canonicalize(Path::new(v)).map_err(|e| {
                    err_exec_failed(format!(
                        "failed to resolve host TLS file for '{k}': {e}"
                    ))
                })?;
                if !mounts.iter().any(|(_, cp)| cp == container_path) {
                    mounts.push((host_path, (*container_path).to_string()));
                }
                tokens.push(format!("{k}={container_path}"));
                continue;
            }
        }
        tokens.push(tok.to_string());
    }
    Ok((tokens.join(" "), mounts))
}

fn host_uid_gid_for_docker() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let uid = Command::new("id").arg("-u").output().ok()?;
    let gid = Command::new("id").arg("-g").output().ok()?;
    if !uid.status.success() || !gid.status.success() {
        return None;
    }
    let u = String::from_utf8_lossy(&uid.stdout).trim().to_string();
    let g = String::from_utf8_lossy(&gid.stdout).trim().to_string();
    if u.is_empty() || g.is_empty() {
        return None;
    }
    Some(format!("{u}:{g}"))
}

fn run_pg_basebackup(dsn: &str, out_dir: &Path, docker_image: &str) -> Result<(), OperatorError> {
    validate_operator_dsn_mtls(dsn)?;
    let abs_out = canonicalize_or_abs(out_dir)?;
    if abs_out.exists() {
        let mut entries = fs::read_dir(&abs_out).map_err(|e| {
            err_exec_failed(format!(
                "failed to inspect output directory '{}': {e}",
                abs_out.display()
            ))
        })?;
        if entries.next().is_some() {
            return Err(err_exec_failed(format!(
                "Backup output directory '{}' is not empty. Provide an empty or new directory.",
                abs_out.display()
            )));
        }
    } else {
        fs::create_dir_all(&abs_out).map_err(|e| {
            err_exec_failed(format!(
                "failed to create backup directory '{}': {e}",
                abs_out.display()
            ))
        })?;
    }

    let output = if local_pg_tool_is_v19("pg_basebackup") {
        Command::new("pg_basebackup")
            .arg("--dbname")
            .arg(dsn)
            .arg("--pgdata")
            .arg(&abs_out)
            .arg("--format=plain")
            .arg("--wal-method=stream")
            .arg("--checkpoint=fast")
            .arg("--manifest-checksums=SHA256")
            .output()
            .map_err(|e| err_exec_failed(format!("failed to spawn pg_basebackup: {e}")))?
    } else {
        let (docker_dsn, cert_mounts) = prepare_docker_dsn_and_cert_mounts(dsn)?;
        let mut cmd = Command::new("docker");
        cmd.arg("run").arg("--rm");
        if let Some(uid_gid) = host_uid_gid_for_docker() {
            cmd.arg("--user").arg(uid_gid);
        }
        if cfg!(target_os = "linux") {
            cmd.arg("--network").arg("host");
        } else {
            cmd.arg("--add-host=host.docker.internal:host-gateway");
        }
        cmd.arg("-v")
            .arg(format!("{}:/pitr-out", abs_out.display()));
        for (host_path, container_path) in &cert_mounts {
            cmd.arg("-v")
                .arg(format!("{}:{}:ro", host_path.display(), container_path));
        }
        cmd.arg(docker_image)
            .arg("pg_basebackup")
            .arg("--dbname")
            .arg(&docker_dsn)
            .arg("--pgdata=/pitr-out")
            .arg("--format=plain")
            .arg("--wal-method=stream")
            .arg("--checkpoint=fast")
            .arg("--manifest-checksums=SHA256");
        cmd.output()
            .map_err(|e| err_exec_failed(format!("failed to spawn docker pg_basebackup: {e}")))?
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(err_exec_failed(format!(
            "pg_basebackup failed (exit {:?}): {}",
            output.status.code(),
            stderr.trim()
        )));
    }

    Ok(())
}

fn run_pg_verifybackup(backup_dir: &Path, docker_image: &str) -> Result<(), OperatorError> {
    let dir_display = backup_dir.display().to_string();
    if !backup_dir.exists() {
        return Err(err_pitr_verify_failed(&dir_display));
    }
    let abs_dir = canonicalize_or_abs(backup_dir)?;

    let output = if local_pg_tool_is_v19("pg_verifybackup") {
        Command::new("pg_verifybackup")
            .arg(&abs_dir)
            .output()
            .map_err(|e| err_exec_failed(format!("failed to spawn pg_verifybackup: {e}")))?
    } else {
        Command::new("docker")
            .arg("run")
            .arg("--rm")
            .arg("-v")
            .arg(format!("{}:/pitr-backup:ro", abs_dir.display()))
            .arg(docker_image)
            .arg("pg_verifybackup")
            .arg("/pitr-backup")
            .output()
            .map_err(|e| err_exec_failed(format!("failed to spawn docker pg_verifybackup: {e}")))?
    };

    if !output.status.success() {
        return Err(err_pitr_verify_failed(&dir_display));
    }

    Ok(())
}

struct EphemeralContainerGuard {
    name: String,
}

impl Drop for EphemeralContainerGuard {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-f", &self.name])
            .output();
    }
}

async fn run_amcheck_on_restored(
    client: &pgaaf_strata::tokio_postgres::Client,
) -> Result<(bool, usize), OperatorError> {
    let schemas: Vec<String> = DEFAULT_APP_SCHEMAS.iter().map(|s| (*s).to_string()).collect();
    let indexes = client
        .query(
            "SELECT n.nspname::text, tc.relname::text, ic.relname::text, ic.oid::bigint \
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
        .map_err(|e| err_exec_failed(format!("failed to list restored B-tree indexes: {e}")))?;

    let mut checked = 0usize;
    for row in indexes {
        let schema: String = row.get(0);
        let index: String = row.get(2);
        let oid: i64 = row.get(3);
        if !is_safe_ident(&schema) {
            continue;
        }
        if let Err(e) = client
            .execute("SELECT public.bt_index_check($1::bigint::oid)", &[&oid])
            .await
        {
            return Err(err_pitr_assertion_failed(format!(
                "amcheck bt_index_check failed on {schema}.{index}: {e}"
            )));
        }
        checked += 1;
    }

    Ok((true, checked))
}

async fn evaluate_sql_assertion(
    client: &pgaaf_strata::tokio_postgres::Client,
    sql: &str,
) -> Result<bool, OperatorError> {
    let rows = client
        .query(sql, &[])
        .await
        .map_err(|e| err_exec_failed(format!("PITR assertion SQL failed: {e}")))?;
    let Some(first) = rows.first() else {
        return Ok(false);
    };
    if let Ok(b) = first.try_get::<_, bool>(0) {
        return Ok(b);
    }
    if let Ok(n) = first.try_get::<_, i64>(0) {
        return Ok(n > 0);
    }
    if let Ok(n) = first.try_get::<_, i32>(0) {
        return Ok(n > 0);
    }
    Err(err_pitr_assertion_failed(
        "PITR assertion must return a non-NULL boolean or integer.",
    ))
}

async fn execute_backup(opts: &PitrBackupOptions) -> Result<InspectOutput, OperatorError> {
    let start = Instant::now();
    run_pg_basebackup(&opts.dsn, &opts.out_dir, &opts.docker_image)?;
    let elapsed_ms = start.elapsed().as_millis() as u64;
    let manifest_exists = opts.out_dir.join("backup_manifest").is_file();
    if !manifest_exists {
        return Err(err_exec_failed(format!(
            "backup_manifest missing in '{}' after pg_basebackup.",
            opts.out_dir.display()
        )));
    }
    let report = PitrBackupReport {
        command: "pitr backup".to_string(),
        ok: true,
        out_dir: opts.out_dir.display().to_string(),
        manifest_exists,
        elapsed_ms,
    };
    let stdout = match opts.format {
        OutputFormat::Json => serde_json::to_string_pretty(&report)
            .map_err(|e| err_exec_failed(format!("serialize pitr backup json failed: {e}")))?,
        OutputFormat::Table => render_ascii_table(
            &["out_dir", "manifest_exists", "elapsed_ms"],
            &[vec![
                report.out_dir.clone(),
                report.manifest_exists.to_string(),
                report.elapsed_ms.to_string(),
            ]],
        ),
    };
    Ok(InspectOutput {
        stdout,
        exit_code: EXIT_OK,
    })
}

async fn execute_verify(opts: &PitrVerifyOptions) -> Result<InspectOutput, OperatorError> {
    run_pg_verifybackup(&opts.backup_dir, &opts.docker_image)?;
    let report = PitrVerifyReport {
        command: "pitr verify".to_string(),
        ok: true,
        backup_dir: opts.backup_dir.display().to_string(),
        backup_verified: true,
    };
    let stdout = match opts.format {
        OutputFormat::Json => serde_json::to_string_pretty(&report)
            .map_err(|e| err_exec_failed(format!("serialize pitr verify json failed: {e}")))?,
        OutputFormat::Table => render_ascii_table(
            &["backup_dir", "backup_verified"],
            &[vec![report.backup_dir.clone(), "true".to_string()]],
        ),
    };
    Ok(InspectOutput {
        stdout,
        exit_code: EXIT_OK,
    })
}

async fn execute_drill(opts: &PitrDrillOptions) -> Result<InspectOutput, OperatorError> {
    validate_operator_dsn_mtls(&opts.dsn)?;
    let abs_archive = canonicalize_or_abs(&opts.archive_dir)?;
    if !abs_archive.is_dir() {
        return Err(err_invalid_args(format!(
            "WAL archive directory '{}' does not exist.",
            abs_archive.display()
        )));
    }

    let backup_path = canonicalize_or_abs(&opts.backup_dir)?;
    if !backup_path.is_dir() {
        return Err(err_invalid_args(format!(
            "Base backup directory '{}' does not exist.",
            backup_path.display()
        )));
    }

    // Mandatory pg_verifybackup check before booting ephemeral recovery container
    run_pg_verifybackup(&backup_path, &opts.docker_image)?;

    let container_name = format!("pgaaf-pitr-restore-{}", Uuid::now_v7());
    let restore_script = format!(
        "rm -rf /tmp/pgdata-restore \
         && cp -a /pitr-backup /tmp/pgdata-restore \
         && rm -f /tmp/pgdata-restore/postmaster.pid /tmp/pgdata-restore/standby.signal \
         && chown -R postgres:postgres /tmp/pgdata-restore \
         && chmod 0700 /tmp/pgdata-restore \
         && touch /tmp/pgdata-restore/recovery.signal \
         && chown postgres:postgres /tmp/pgdata-restore/recovery.signal \
         && printf \"restore_command = 'cp /pitr-wal/%%f %%p'\\nrecovery_target_name = '{}'\\nrecovery_target_action = 'promote'\\narchive_mode = off\\nlisten_addresses = '*'\\n\" >> /tmp/pgdata-restore/postgresql.auto.conf \
         && exec gosu postgres postgres -D /tmp/pgdata-restore",
        opts.restore_point
    );

    let rto_start = Instant::now();
    let start_out = Command::new("docker")
        .arg("run")
        .arg("-d")
        .arg("--rm")
        .arg("--name")
        .arg(&container_name)
        .arg("-p")
        .arg(format!("127.0.0.1:{}:5432", opts.restore_port))
        .arg("-v")
        .arg(format!("{}:/pitr-backup:ro", backup_path.display()))
        .arg("-v")
        .arg(format!("{}:/pitr-wal:ro", abs_archive.display()))
        .arg("--entrypoint")
        .arg("/bin/bash")
        .arg(&opts.docker_image)
        .arg("-ceu")
        .arg(&restore_script)
        .output()
        .map_err(|e| err_exec_failed(format!("failed to start ephemeral PITR container: {e}")))?;

    if !start_out.status.success() {
        return Err(err_exec_failed(format!(
            "failed to launch ephemeral PITR container: {}",
            String::from_utf8_lossy(&start_out.stderr).trim()
        )));
    }
    let _container_guard = EphemeralContainerGuard {
        name: container_name.clone(),
    };

    let restore_dsn = rewrite_dsn_host_port(&opts.dsn, "127.0.0.1", opts.restore_port)?;
    let deadline = rto_start + Duration::from_secs(opts.max_rto_secs);

    let client = loop {
        let now = Instant::now();
        if now >= deadline {
            let actual = rto_start.elapsed().as_secs().max(opts.max_rto_secs);
            return Err(err_pitr_rto_exceeded(actual, opts.max_rto_secs));
        }
        let remaining = deadline.saturating_duration_since(now);
        let probe_timeout = remaining.min(Duration::from_secs(2));
        let probe = tokio::time::timeout(probe_timeout, async {
            let c = connect_checked(&restore_dsn).await.ok()?;
            let row = c
                .query_one("SELECT pg_catalog.pg_is_in_recovery()", &[])
                .await
                .ok()?;
            if !row.get::<_, bool>(0) {
                Some(c)
            } else {
                None
            }
        })
        .await;
        if let Ok(Some(c)) = probe {
            break c;
        }
        let sleep_dur = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(250));
        if !sleep_dur.is_zero() {
            tokio::time::sleep(sleep_dur).await;
        }
    };

    let rto_elapsed = rto_start.elapsed();
    let rto_secs = (rto_elapsed.as_secs_f64() * 100.0).round() / 100.0;
    if rto_elapsed > Duration::from_secs(opts.max_rto_secs) {
        return Err(err_pitr_rto_exceeded(
            rto_elapsed.as_secs().max(opts.max_rto_secs),
            opts.max_rto_secs,
        ));
    }

    let rpo_zero_verified = match &opts.expect_sql {
        Some(sql) => evaluate_sql_assertion(&client, sql).await?,
        None => {
            let tli: i32 = client
                .query_one("SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()", &[])
                .await
                .map_err(|e| err_exec_failed(format!("failed to query restored timeline: {e}")))?
                .get(0);
            tli >= 2
        }
    };
    if !rpo_zero_verified {
        return Err(err_pitr_assertion_failed(
            "RPO=0 verification failed: expected committed data or promoted timeline missing after restore.",
        ));
    }

    let post_target_excluded = match &opts.exclude_sql {
        Some(sql) => !evaluate_sql_assertion(&client, sql).await?,
        None => true,
    };
    if !post_target_excluded {
        return Err(err_pitr_assertion_failed(
            "Post-target exclusion failed: post-restore-point rows leaked into restored database.",
        ));
    }

    let (amcheck_clean, indexes_checked) = run_amcheck_on_restored(&client).await?;

    let report = PitrDrillReport {
        command: "pitr drill".to_string(),
        ok: true,
        restore_point: opts.restore_point.clone(),
        backup_verified: true,
        rpo_zero_verified,
        post_target_excluded,
        amcheck_clean,
        indexes_checked,
        rto_secs,
        max_rto_secs: opts.max_rto_secs,
    };

    let stdout = match opts.format {
        OutputFormat::Json => serde_json::to_string_pretty(&report)
            .map_err(|e| err_exec_failed(format!("serialize pitr drill json failed: {e}")))?,
        OutputFormat::Table => render_ascii_table(
            &[
                "restore_point",
                "backup_verified",
                "rpo_zero_verified",
                "post_target_excluded",
                "amcheck_clean",
                "indexes_checked",
                "rto_secs",
                "max_rto_secs",
            ],
            &[vec![
                report.restore_point.clone(),
                report.backup_verified.to_string(),
                report.rpo_zero_verified.to_string(),
                report.post_target_excluded.to_string(),
                report.amcheck_clean.to_string(),
                report.indexes_checked.to_string(),
                format!("{:.2}", report.rto_secs),
                report.max_rto_secs.to_string(),
            ]],
        ),
    };

    Ok(InspectOutput {
        stdout,
        exit_code: EXIT_OK,
    })
}

pub async fn run_pitr_command(args: &[String]) -> Result<InspectOutput, OperatorError> {
    match parse_pitr_args(args)? {
        PitrCommand::Help(text) => Ok(InspectOutput {
            stdout: text.to_string(),
            exit_code: EXIT_OK,
        }),
        PitrCommand::Backup(opts) => execute_backup(&opts).await,
        PitrCommand::Verify(opts) => execute_verify(&opts).await,
        PitrCommand::Drill(opts) => execute_drill(&opts).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn parse_pitr_help_and_subcommands() {
        assert_eq!(
            parse_pitr_args(&[]).unwrap(),
            PitrCommand::Help(HELP_PITR_OVERVIEW)
        );
        assert_eq!(
            parse_pitr_args(&s(&["backup", "--help"])).unwrap(),
            PitrCommand::Help(HELP_PITR_BACKUP)
        );
        assert_eq!(
            parse_pitr_args(&s(&["verify", "--help"])).unwrap(),
            PitrCommand::Help(HELP_PITR_VERIFY)
        );
        assert_eq!(
            parse_pitr_args(&s(&["drill", "--help"])).unwrap(),
            PitrCommand::Help(HELP_PITR_DRILL)
        );
    }

    #[test]
    fn parse_pitr_drill_defaults_and_validation() {
        let cmd = parse_pitr_args(&s(&[
            "drill",
            "--dsn",
            "postgres://postgres:pw@127.0.0.1:55452/postgres",
            "--backup-dir",
            "/tmp/backup",
            "--archive-dir",
            "/tmp/wal",
            "--restore-point",
            "m9_1.target-1",
        ]))
        .expect("valid drill args");
        match cmd {
            PitrCommand::Drill(opts) => {
                assert_eq!(opts.max_rto_secs, DEFAULT_MAX_RTO_SECS);
                assert_eq!(opts.restore_port, DEFAULT_RESTORE_PORT);
                assert_eq!(opts.backup_dir, PathBuf::from("/tmp/backup"));
                assert_eq!(opts.restore_point, "m9_1.target-1");
                assert_eq!(opts.format, OutputFormat::Json);
            }
            other => panic!("expected Drill, got {other:?}"),
        }

        let missing_backup = parse_pitr_args(&s(&[
            "drill",
            "--dsn",
            "postgres://postgres:pw@127.0.0.1:55452/postgres",
            "--archive-dir",
            "/tmp/wal",
            "--restore-point",
            "m9_1.target-1",
        ]))
        .expect_err("drill without --backup-dir must fail");
        assert_eq!(missing_backup.code, ERR_PITR_INVALID_ARGS);

        let bad = parse_pitr_args(&s(&[
            "drill",
            "--dsn",
            "postgres://postgres:pw@127.0.0.1:55452/postgres",
            "--backup-dir",
            "/tmp/backup",
            "--archive-dir",
            "/tmp/wal",
            "--restore-point",
            "bad;drop",
        ]))
        .expect_err("unsafe restore point must fail");
        assert_eq!(bad.code, ERR_PITR_INVALID_ARGS);
    }

    #[test]
    fn ste100_error_codes_and_exit_codes() {
        let v = err_pitr_verify_failed("/tmp/b");
        assert_eq!(v.code, ERR_PITR_VERIFY_FAILED);
        assert_eq!(v.exit_code, EXIT_CORRUPTION_DETECTED);
        assert!(v.message.contains("Backup verification failed for '/tmp/b'."));

        let rto = err_pitr_rto_exceeded(75, 60);
        assert_eq!(rto.code, ERR_PITR_RTO_EXCEEDED);
        assert_eq!(rto.exit_code, EXIT_CORRUPTION_DETECTED);
        assert_eq!(
            rto.message,
            "Recovery took '75s' and exceeded the '60s' RTO limit."
        );
    }

    #[test]
    fn rewrite_dsn_host_port_replaces_host_and_port() {
        let out = rewrite_dsn_host_port(
            "postgres://postgres:pw@127.0.0.1:55452/pitr_db?sslmode=disable",
            "127.0.0.1",
            55453,
        )
        .unwrap();
        assert_eq!(out, "postgres://postgres:pw@127.0.0.1:55453/pitr_db");
    }

    #[test]
    fn prepare_docker_dsn_mounts_and_rewrites_tls_cert_paths() {
        let dir = env::temp_dir().join(format!("pgaaf-pitr-certs-{}", Uuid::now_v7()));
        fs::create_dir_all(&dir).unwrap();
        let root_ca = dir.join("ca.crt");
        let client_crt = dir.join("op.crt");
        let client_key = dir.join("op.key");
        fs::write(&root_ca, b"dummy-ca").unwrap();
        fs::write(&client_crt, b"dummy-crt").unwrap();
        fs::write(&client_key, b"dummy-key").unwrap();

        let dsn = format!(
            "postgres://pgaaf_direct_operator:pw@db.example.internal:5432/pgaaf?sslmode=verify-full&sslrootcert={}&sslcert={}&sslkey={}",
            root_ca.display(),
            client_crt.display(),
            client_key.display()
        );
        let (rewritten, mounts) = prepare_docker_dsn_and_cert_mounts(&dsn).expect("mounts");
        assert!(rewritten.contains("sslmode=verify-full"));
        assert!(rewritten.contains("sslrootcert=/pitr-certs/root.crt"));
        assert!(rewritten.contains("sslcert=/pitr-certs/client.crt"));
        assert!(rewritten.contains("sslkey=/pitr-certs/client.key"));
        assert_eq!(mounts.len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }
}
