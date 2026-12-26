#![forbid(unsafe_code)]

pub mod dev_bootstrap;
pub mod inspect;
pub mod offboard;
pub mod partition;
pub mod pitr;
pub mod repack;
pub mod rotate_kek;
mod upgrade;

use pgaaf_forma::{FormaIR, FormaManifest, FormaPackage, plan_upgrade, sha256_hex};
use pgaaf_strata::tokio_postgres;
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_strata::{PgWire, SchemaHashError, connect_checked, verify_schema_hash};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use uuid::Uuid;

const CLI_USAGE: &str = "usage: dba-ops <dev-bootstrap --admin-dsn DSN [OPTIONS] | inspect <statements|bloat|integrity> --dsn DSN [OPTIONS] | partition <rollover|detach|status> --dsn DSN [OPTIONS] | pitr <backup|verify|drill> [OPTIONS] | repack <plan|run|status> --dsn DSN [OPTIONS] | tenant <offboard|rotate-kek> --dsn DSN [OPTIONS] | migrate apply --dsn DSN --package DIR | migrate apply-atelier --dsn DSN --atelier-dsn OPERATOR_DSN --project UUID (--revision UUID | --channel CHANNEL) [--allow-upgrade] [--allow-self-upgrade] [--from-manifest FILE] [--contract] [--report-out FILE] | migrate upgrade|rollback|verify-upgrade --dsn DSN --from-manifest FILE --to-manifest FILE [--allow-self-upgrade] [--contract] [--dry-run] [--allow-tx1-dry-run] [--report-out FILE] | epoch-sync --dsn DSN | backfill --dsn DSN --script FILE | outbox replay|skip --dsn DSN --seq SEQ | idempotency ensure-partitions --dsn DSN [--days-ahead N]>";

pub async fn run_cli() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        return run_default_ready();
    };

    match cmd.as_str() {
        "dev-bootstrap" => emit_operator_output(dev_bootstrap::run_dev_bootstrap_command(rest).await),
        "inspect" => emit_operator_output(inspect::run_inspect_command(rest).await),
        "partition" => emit_operator_output(partition::run_partition_command(rest).await),
        "pitr" => emit_operator_output(pitr::run_pitr_command(rest).await),
        "repack" => emit_operator_output(repack::run_repack_command(rest).await),
        "tenant" => emit_operator_output(offboard::run_tenant_command(rest).await),
        _ => run_text_command(&args).await,
    }
}

fn run_default_ready() -> ExitCode {
    let artifact = pgaaf_forma::SchemaArtifact::pg19_tenant_schema("desk");
    let _recycle = pgaaf_strata::clean_recycling_method();
    println!(
        "pgaaf-bin-dba-ops ready: schema={} compiler={}",
        artifact.schema_name,
        pgaaf_forma::COMPILER_VERSION
    );
    ExitCode::SUCCESS
}

fn emit_operator_output(
    res: Result<inspect::InspectOutput, inspect::OperatorError>,
) -> ExitCode {
    match res {
        Ok(out) => {
            println!("{}", out.stdout);
            ExitCode::from(out.exit_code)
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(err.exit_code)
        }
    }
}

async fn run_text_command(args: &[String]) -> ExitCode {
    let result = match args.split_first() {
        Some((cmd, rest)) if cmd == "migrate" => dispatch_migrate(rest).await,
        Some((cmd, rest)) if cmd == "outbox" => dispatch_outbox(rest).await,
        Some((cmd, rest)) if cmd == "idempotency" => dispatch_idempotency(rest).await,
        Some((cmd, rest)) => dispatch_ops(cmd, rest).await,
        None => Err(CLI_USAGE.to_string()),
    };

    match result {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("dba-ops error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn dispatch_migrate(args: &[String]) -> Result<String, String> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CLI_USAGE.to_string());
    };
    match sub.as_str() {
        "apply" => cmd_migrate_apply(rest).await,
        "apply-atelier" => cmd_migrate_apply_atelier(rest).await,
        "upgrade" => cmd_migrate_upgrade(rest).await,
        "rollback" => cmd_migrate_rollback(rest).await,
        "verify-upgrade" => cmd_migrate_verify_upgrade(rest).await,
        _ => Err(CLI_USAGE.to_string()),
    }
}

async fn dispatch_outbox(args: &[String]) -> Result<String, String> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CLI_USAGE.to_string());
    };
    match sub.as_str() {
        "replay" => cmd_outbox_op(rest, "outbox_operator_replay").await,
        "skip" => cmd_outbox_op(rest, "outbox_operator_skip").await,
        _ => Err(CLI_USAGE.to_string()),
    }
}

async fn dispatch_idempotency(args: &[String]) -> Result<String, String> {
    match args.split_first() {
        Some((sub, rest)) if sub == "ensure-partitions" => {
            cmd_idempotency_ensure_partitions(rest).await
        }
        _ => Err(CLI_USAGE.to_string()),
    }
}

async fn dispatch_ops(cmd: &str, rest: &[String]) -> Result<String, String> {
    match cmd {
        "backfill" => cmd_backfill(rest).await,
        "epoch-sync" => cmd_epoch_sync(rest).await,
        _ => Err(CLI_USAGE.to_string()),
    }
}

pub(crate) fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

pub(crate) fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

pub(crate) fn is_safe_ident(ident: &str) -> bool {
    !ident.is_empty()
        && ident
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && ident
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevisionSelector {
    Revision(Uuid),
    Channel(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyAtelierArgs {
    pub dsn: String,
    pub atelier_dsn: String,
    pub project: Uuid,
    pub selector: RevisionSelector,
    pub allow_upgrade: bool,
    pub allow_self_upgrade: bool,
    pub from_manifest: Option<PathBuf>,
    pub contract: bool,
    pub report_out: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Occupancy {
    AlreadyApplied,
    Proceed,
    Upgrade { from_sha256: String },
}

fn parse_apply_atelier_args(args: &[String]) -> Result<ApplyAtelierArgs, String> {
    let dsn = flag_value(args, "--dsn")
        .filter(|s| !s.trim().is_empty())
        .ok_or("missing --dsn")?;
    let atelier_dsn = flag_value(args, "--atelier-dsn")
        .filter(|s| !s.trim().is_empty())
        .ok_or("missing --atelier-dsn")?;
    let project_raw = flag_value(args, "--project").ok_or("missing --project")?;
    let project = Uuid::parse_str(&project_raw)
        .map_err(|e| format!("invalid --project UUID `{project_raw}`: {e}"))?;

    let revision = flag_value(args, "--revision");
    let channel = flag_value(args, "--channel");
    let selector = match (revision, channel) {
        (Some(_), Some(_)) => {
            return Err("specify exactly one of --revision or --channel, not both".to_string());
        }
        (None, None) => return Err("missing --revision or --channel".to_string()),
        (Some(rev_raw), None) => {
            let rev = Uuid::parse_str(&rev_raw)
                .map_err(|e| format!("invalid --revision UUID `{rev_raw}`: {e}"))?;
            RevisionSelector::Revision(rev)
        }
        (None, Some(ch)) => {
            if ch.trim().is_empty() {
                return Err("--channel must be non-empty".to_string());
            }
            RevisionSelector::Channel(ch)
        }
    };

    Ok(ApplyAtelierArgs {
        dsn,
        atelier_dsn,
        project,
        selector,
        allow_upgrade: has_flag(args, "--allow-upgrade"),
        allow_self_upgrade: has_flag(args, "--allow-self-upgrade"),
        from_manifest: flag_value(args, "--from-manifest").map(PathBuf::from),
        contract: has_flag(args, "--contract"),
        report_out: flag_value(args, "--report-out").map(PathBuf::from),
    })
}

fn check_target_schema_allowed(schema: &str, allow_self_upgrade: bool) -> Result<(), String> {
    if schema == "atelier" && allow_self_upgrade {
        return Ok(());
    }
    if matches!(
        schema,
        "runtime" | "atelier" | "desk" | "public" | "migration_staging" | "information_schema"
    ) || schema.starts_with("pg_")
    {
        return Err(format!("reserved target schema '{schema}'"));
    }
    if !is_safe_ident(schema) {
        return Err(format!(
            "invalid target schema '{schema}'; use lowercase ASCII snake_case"
        ));
    }
    Ok(())
}

#[cfg(test)]
fn compile_and_verify_atelier_revision(
    manifest_toml: &str,
    models_toml: &str,
    expected_sha256: &str,
) -> Result<FormaPackage, String> {
    compile_and_verify_atelier_revision_with_guard(manifest_toml, models_toml, expected_sha256, false)
        .map(|(_, pkg)| pkg)
}

fn compile_and_verify_atelier_revision_with_guard(
    manifest_toml: &str,
    models_toml: &str,
    expected_sha256: &str,
    allow_self_upgrade: bool,
) -> Result<(FormaIR, FormaPackage), String> {
    if expected_sha256.trim().is_empty() {
        return Err("expected forma_ir_sha256 must be non-empty".to_string());
    }

    let ir = FormaIR::load_from_toml_strings(manifest_toml, &[("models.toml", models_toml)])
        .map_err(|e| format!("FormaIR load failed: {e}"))?;

    check_target_schema_allowed(ir.package.schema.as_str(), allow_self_upgrade)?;

    let pkg = FormaPackage::compile_ir(&ir).map_err(|e| format!("FormaPackage compile failed: {e}"))?;

    if pkg.manifest.package_sha256 != expected_sha256 {
        return Err(format!(
            "forma_ir_sha256 mismatch: expected {expected_sha256}, compiled {}",
            pkg.manifest.package_sha256
        ));
    }

    Ok((ir, pkg))
}

fn pick_release_revision(revision_ids: &[Uuid], channel: &str) -> Result<Uuid, String> {
    match revision_ids {
        [] => Err(format!("no active release window on channel '{channel}'")),
        [id] => Ok(*id),
        many => Err(format!(
            "ambiguous active release windows on channel '{channel}': {} match",
            many.len()
        )),
    }
}

fn ensure_target_schema(project_target: Option<&str>, package_schema: &str) -> Result<(), String> {
    match project_target {
        None => Err("project has no target_schema".to_string()),
        Some(t) if t != package_schema => Err(format!(
            "project target_schema '{t}' does not match package schema '{package_schema}'"
        )),
        Some(_) => Ok(()),
    }
}

#[cfg(test)]
fn occupancy_outcome(
    result: Result<(), SchemaHashError>,
    schema_exists: bool,
    tx1_resumable: bool,
) -> Result<Occupancy, String> {
    occupancy_outcome_with_upgrade(result, schema_exists, tx1_resumable, false)
}

fn occupancy_outcome_with_upgrade(
    result: Result<(), SchemaHashError>,
    schema_exists: bool,
    tx1_resumable: bool,
    allow_upgrade: bool,
) -> Result<Occupancy, String> {
    match result {
        Ok(()) => Ok(Occupancy::AlreadyApplied),
        Err(SchemaHashError::HashMismatch { actual, .. }) if allow_upgrade => {
            Ok(Occupancy::Upgrade {
                from_sha256: actual,
            })
        }
        Err(SchemaHashError::HashMismatch { schema, actual, .. }) => Err(format!(
            "schema '{schema}' is already deployed with package_sha256 {actual}; pass --allow-upgrade to execute expand/contract upgrade"
        )),
        Err(SchemaHashError::MissingMigration { .. }) if !schema_exists || tx1_resumable => {
            Ok(Occupancy::Proceed)
        }
        Err(SchemaHashError::MissingMigration { schema }) => Err(format!(
            "schema '{schema}' exists without a runtime.schema_migrations row"
        )),
        Err(SchemaHashError::QueryFailed(e)) => Err(e),
    }
}

fn atelier_core_units(pkg: &FormaPackage) -> Result<Vec<(String, String, bool)>, String> {
    let mut units = pkg.sql_units.clone();
    units.sort_by_key(|u| u.order);
    let mut core = Vec::with_capacity(units.len());
    for unit in units {
        if unit.path.starts_with("04_migrations/") {
            return Err(format!(
                "apply-atelier does not deploy sidecar units: {}; sidecar packages are deferred to M8.1",
                unit.path
            ));
        }
        core.push((unit.path, unit.content, unit.pre_commit_tx));
    }
    Ok(core)
}

pub(crate) async fn acquire_schema_migration_lock(
    client: &tokio_postgres::Client,
    schema: &str,
) -> Result<(), String> {
    client
        .batch_execute("SET SESSION lock_timeout = '30s';")
        .await
        .map_err(|e| format!("SET SESSION lock_timeout failed: {e}"))?;
    client
        .execute(
            "SELECT pg_catalog.pg_advisory_lock(pg_catalog.hashtextextended('pgaaf:migrate:' || $1, 0))",
            &[&schema],
        )
        .await
        .map_err(|e| format!("acquire session migration advisory lock failed: {e}"))?;
    Ok(())
}

pub(crate) async fn release_schema_migration_lock(client: &tokio_postgres::Client, schema: &str) {
    let _ = client
        .execute(
            "SELECT pg_catalog.pg_advisory_unlock(pg_catalog.hashtextextended('pgaaf:migrate:' || $1, 0))",
            &[&schema],
        )
        .await;
    let _ = client.batch_execute("RESET lock_timeout;").await;
}

pub(crate) async fn bump_schema_type_epoch(
    client: &tokio_postgres::Client,
) -> Result<(i64, i32, String), String> {
    // Capture checkpoint timeline + WAL LSN before switching to pgaaf_migration_owner so both
    // freshly-bootstrapped DBs (with explicit migration-owner grants) and pre-existing DBs succeed.
    let ckpt_row = client
        .query_one(
            "SELECT timeline_id, pg_catalog.pg_current_wal_lsn()::text \
             FROM pg_catalog.pg_control_checkpoint()",
            &[],
        )
        .await
        .map_err(|e| format!("read pg_control_checkpoint failed: {e}"))?;
    let ckpt_tli: i32 = ckpt_row.get(0);
    let ckpt_lsn: String = ckpt_row.get(1);

    client
        .batch_execute("BEGIN; SET LOCAL ROLE pgaaf_migration_owner;")
        .await
        .map_err(|e| format!("epoch-sync BEGIN failed: {e}"))?;

    let row = match client
        .query_one(
            "UPDATE runtime.schema_type_epoch
                SET epoch = epoch + 1,
                    ddl_timeline_id = $1,
                    ddl_lsn = $2::text::pg_lsn
              WHERE id = 1
             RETURNING epoch, ddl_timeline_id, ddl_lsn::text",
            &[&ckpt_tli, &ckpt_lsn],
        )
        .await
    {
        Ok(r) => r,
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("update runtime.schema_type_epoch failed: {e}"));
        }
    };

    let epoch: i64 = row.get(0);
    let ddl_timeline_id: i32 = row.get(1);
    let ddl_lsn: String = row.get(2);
    let payload = serde_json::json!({
        "epoch": epoch,
        "ddl_timeline_id": ddl_timeline_id,
        "ddl_lsn": ddl_lsn,
    })
    .to_string();

    if let Err(e) = client
        .execute(
            "SELECT pg_catalog.pg_notify('pgaaf_schema_type_epoch', $1)",
            &[&payload],
        )
        .await
    {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!("pg_notify pgaaf_schema_type_epoch failed: {e}"));
    }

    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("epoch-sync COMMIT failed: {e}"))?;

    Ok((epoch, ddl_timeline_id, ddl_lsn))
}

async fn cmd_epoch_sync(args: &[String]) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let client = {
        inspect::validate_operator_dsn_mtls(&dsn).map_err(|e| e.message)?;
        connect_checked(&dsn).await?
    };
    let (epoch, tli, lsn) = bump_schema_type_epoch(&client).await?;
    Ok(format!(
        "dba-ops epoch-sync ok: epoch={epoch} ddl_timeline_id={tli} ddl_lsn={lsn}"
    ))
}

async fn apply_compiled_sql_units(
    client: &tokio_postgres::Client,
    schema: &str,
    package_sha256: &str,
    forma_ir_version: &str,
    core_sql_units: &[(String, String, bool)],
) -> Result<String, String> {
    let tx1_units: Vec<&(String, String, bool)> =
        core_sql_units.iter().filter(|u| u.2).collect();
    let tx2_units: Vec<&(String, String, bool)> =
        core_sql_units.iter().filter(|u| !u.2).collect();

    // Tx 1: Pre-commit enum/schema unit (`01_types.sql`) to prevent SQLSTATE 55P04 (`0526 §7.4`).
    if !tx1_units.is_empty() {
        client
            .batch_execute("BEGIN;")
            .await
            .map_err(|e| format!("Tx 1 BEGIN failed: {e}"))?;
        for (path, sql, _) in &tx1_units {
            if let Err(e) = client.batch_execute(sql).await {
                let _ = client.batch_execute("ROLLBACK;").await;
                return Err(format!("apply Tx 1 {path} failed: {e}"));
            }
        }
        // Mark schema as Tx 1 pending so retries after a crash/rollback before Tx 2 can resume safely.
        if is_safe_ident(schema) && package_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mark_sql = format!(
                "SET LOCAL ROLE pgaaf_migration_owner; COMMENT ON SCHEMA {schema} IS 'pgaaf:tx1_pending:{package_sha256}'; RESET ROLE;"
            );
            if let Err(e) = client.batch_execute(&mark_sql).await {
                let _ = client.batch_execute("ROLLBACK;").await;
                return Err(format!("mark Tx 1 pending comment failed: {e}"));
            }
        }
        client
            .batch_execute("COMMIT;")
            .await
            .map_err(|e| format!("Tx 1 COMMIT failed: {e}"))?;
    }

    // Tx 2: Atomic domains, tables, RLS, routines, metadata, facets, gates, and schema_migrations.
    client
        .batch_execute("BEGIN;")
        .await
        .map_err(|e| format!("Tx 2 BEGIN failed: {e}"))?;

    for (path, sql, _) in &tx2_units {
        if let Err(e) = client.batch_execute(sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("apply {path} failed: {e}"));
        }
    }

    // Gate 1: zero-orphan runtime.v_contract_realization under pgaaf_migration_owner (0507 §4.5, 0508 §5)
    let orphan_check: Result<(i64, i64), _> = async {
        client
            .batch_execute("SET LOCAL ROLE pgaaf_migration_owner;")
            .await?;
        let meta_cnt: i64 = client
            .query_one("SELECT count(*) FROM runtime.contract_metadata", &[])
            .await?
            .get(0);
        let real_cnt: i64 = client
            .query_one("SELECT count(*) FROM runtime.v_contract_realization", &[])
            .await?
            .get(0);
        client.batch_execute("RESET ROLE;").await?;
        Ok::<_, tokio_postgres::Error>((meta_cnt, real_cnt))
    }
    .await;

    let (meta_cnt, real_cnt) = match orphan_check {
        Ok(counts) => counts,
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("orphan check failed: {e}"));
        }
    };
    if meta_cnt != real_cnt {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!(
            "contract realization orphan detected: contract_metadata={meta_cnt}, v_contract_realization={real_cnt}"
        ));
    }

    // Gate 2: zero-error plpgsql_check across runtime and target schema (0508 §5)
    let plpgsql_errors = client
        .query(
            "SELECT p.oid::regprocedure::text || ': ' || msg
             FROM pg_catalog.pg_proc p
             JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
             JOIN pg_catalog.pg_language l ON l.oid = p.prolang
             CROSS JOIN LATERAL plpgsql_check_function(p.oid, fatal_errors => true) AS msg
             WHERE n.nspname IN ('runtime', $1)
               AND l.lanname = 'plpgsql'
               AND p.prorettype <> 'trigger'::regtype",
            &[&schema],
        )
        .await;

    match plpgsql_errors {
        Ok(rows) if !rows.is_empty() => {
            let _ = client.batch_execute("ROLLBACK;").await;
            let msgs: Vec<String> = rows.into_iter().map(|r| r.get(0)).collect();
            return Err(format!("plpgsql_check failed: {}", msgs.join("; ")));
        }
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("plpgsql_check query failed: {e}"));
        }
        Ok(_) => {}
    }

    // Record checksum in runtime.schema_migrations
    let package_sha_wire = match Sha256Digest::from_hex(package_sha256) {
        Ok(d) => PgWire(d),
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("invalid package_sha256 `{package_sha256}`: {e}"));
        }
    };
    let rec = client
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver, action)
             VALUES ($1, $2, $3, 'apply'::runtime.migration_action)",
            &[&package_sha_wire, &schema, &forma_ir_version],
        )
        .await;
    if let Err(e) = rec {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!("record runtime.schema_migrations failed: {e}"));
    }
    if is_safe_ident(schema) && package_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        let deployed_sql = format!(
            "SET LOCAL ROLE pgaaf_migration_owner; COMMENT ON SCHEMA {schema} IS 'pgaaf:deployed:{package_sha256}'; RESET ROLE;"
        );
        if let Err(e) = client.batch_execute(&deployed_sql).await {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!("update deployed schema comment failed: {e}"));
        }
    }

    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("Tx 2 COMMIT failed: {e}"))?;

    // Post-commit follow-up: capture post-Tx-2 (ddl_timeline_id, ddl_lsn) and notify pools (`0526 §7.4-7.5`).
    let (epoch, ddl_tli, ddl_lsn) = bump_schema_type_epoch(client).await?;

    Ok(format!(
        "dba-ops migrate apply ok: schema={schema} sha256={package_sha256} contracts={meta_cnt} epoch={epoch} ddl_timeline_id={ddl_tli} ddl_lsn={ddl_lsn}"
    ))
}

async fn cmd_migrate_apply(args: &[String]) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let pkg_dir = PathBuf::from(flag_value(args, "--package").ok_or("missing --package")?);
    let manifest_path = pkg_dir.join("manifest.json");
    let manifest_src = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("read {}: {e}", manifest_path.display()))?;
    let manifest: FormaManifest = serde_json::from_str(&manifest_src)
        .map_err(|e| format!("parse {}: {e}", manifest_path.display()))?;

    let mut units = manifest.sql_units.clone();
    units.sort_by_key(|u| u.order);

    let mut core_sql_units = Vec::new();
    for unit in units
        .iter()
        .filter(|u| !u.path.starts_with("04_migrations/"))
    {
        let unit_path = pkg_dir.join(&unit.path);
        let sql = fs::read_to_string(&unit_path)
            .map_err(|e| format!("read {}: {e}", unit_path.display()))?;
        let actual_sha = sha256_hex(sql.as_bytes());
        if actual_sha != unit.sha256 {
            return Err(format!(
                "unit {} checksum mismatch: manifest={} actual={actual_sha}",
                unit.path, unit.sha256
            ));
        }
        core_sql_units.push((unit.path.clone(), sql, unit.pre_commit_tx));
    }

    let client = {
        inspect::validate_operator_dsn_mtls(&dsn).map_err(|e| e.message)?;
        connect_checked(&dsn).await?
    };
    acquire_schema_migration_lock(&client, &manifest.schema).await?;
    let res = apply_compiled_sql_units(
        &client,
        &manifest.schema,
        &manifest.package_sha256,
        &manifest.forma_ir_version,
        &core_sql_units,
    )
    .await;
    release_schema_migration_lock(&client, &manifest.schema).await;
    res
}

async fn cmd_migrate_apply_atelier(args: &[String]) -> Result<String, String> {
    let parsed = parse_apply_atelier_args(args)?;

    // 1. Connect to --atelier-dsn under SYSTEM_USER FORCE RLS (never SET LOCAL ROLE pgaaf_migration_owner).
    inspect::validate_operator_dsn_mtls(&parsed.atelier_dsn).map_err(|e| e.message)?;
    let atelier_client = connect_checked(&parsed.atelier_dsn).await?;
    let atelier_role_row = atelier_client
        .query_one(
            "SELECT NOT r.rolsuper
                    AND NOT r.rolbypassrls
                    AND NOT pg_catalog.pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER'),
                    NOT pg_catalog.pg_has_role(current_user, 'pgaaf_gateway_role', 'MEMBER')
                    AND SYSTEM_USER IS NOT NULL
             FROM pg_catalog.pg_roles r
             WHERE r.rolname = current_user",
            &[],
        )
        .await
        .map_err(|e| format!("atelier role privilege check failed: {e}"))?;
    let atelier_role_ok: bool = atelier_role_row.get(0);
    let direct_identity_ok: bool = atelier_role_row.get(1);
    if !atelier_role_ok {
        return Err(
            "--atelier-dsn must be a non-superuser, non-bypassrls role that is not a member of pgaaf_migration_owner"
                .to_string(),
        );
    }
    if !direct_identity_ok {
        return Err(
            "--atelier-dsn must use a direct SYSTEM_USER-bound login role (not pgaaf_gateway_role)"
                .to_string(),
        );
    }

    // 2. Read project, optional active release window, and revision inside one REPEATABLE READ READ ONLY tx.
    atelier_client
        .batch_execute("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;")
        .await
        .map_err(|e| format!("BEGIN READ ONLY on --atelier-dsn failed: {e}"))?;

    let project_row = atelier_client
        .query_opt(
            "SELECT target_schema::text FROM atelier.get_project($1)",
            &[&parsed.project],
        )
        .await
        .map_err(|e| format!("query atelier.get_project failed: {e}"))?;
    let Some(project_row) = project_row else {
        let _ = atelier_client.batch_execute("ROLLBACK;").await;
        return Err(format!(
            "project {} not found or not visible under FORCE RLS; confirm that the --atelier-dsn SYSTEM_USER is bound in runtime.principal_bindings",
            parsed.project
        ));
    };
    let project_target_schema: Option<String> = project_row.get(0);

    let revision_id = match &parsed.selector {
        RevisionSelector::Revision(id) => *id,
        RevisionSelector::Channel(ch) => {
            let rows = atelier_client
                .query(
                    "SELECT rw.revision_id
                     FROM atelier.list_releases() rw
                     WHERE rw.project_id = $1
                       AND rw.channel::text = $2
                       AND rw.active_during @> pg_catalog.clock_timestamp()",
                    &[&parsed.project, ch],
                )
                .await
                .map_err(|e| format!("query atelier.list_releases failed: {e}"))?;
            let ids: Vec<Uuid> = rows.into_iter().map(|r| r.get(0)).collect();
            match pick_release_revision(&ids, ch) {
                Ok(id) => id,
                Err(err) => {
                    let _ = atelier_client.batch_execute("ROLLBACK;").await;
                    return Err(err);
                }
            }
        }
    };

    let all_rev_rows = atelier_client
        .query(
            "SELECT revision_id, manifest_toml, models_toml, forma_ir_sha256
             FROM atelier.list_revisions($1)",
            &[&parsed.project],
        )
        .await
        .map_err(|e| format!("query atelier.list_revisions failed: {e}"))?;
    let mut revision_snapshots: Vec<(Uuid, String, String, String)> =
        Vec::with_capacity(all_rev_rows.len());
    for row in all_rev_rows {
        let rid: Uuid = row.get(0);
        let m_toml: String = row.get(1);
        let mod_toml: String = row.get(2);
        let sha: String = row.get::<_, PgWire<Sha256Digest>>(3).0.to_hex();
        revision_snapshots.push((rid, m_toml, mod_toml, sha));
    }

    let Some((_, manifest_toml, models_toml, forma_ir_sha256)) = revision_snapshots
        .iter()
        .find(|(rid, _, _, _)| *rid == revision_id)
        .cloned()
    else {
        let _ = atelier_client.batch_execute("ROLLBACK;").await;
        return Err(format!(
            "revision {revision_id} for project {} not found or not visible under FORCE RLS; confirm that the --atelier-dsn SYSTEM_USER is bound in runtime.principal_bindings",
            parsed.project
        ));
    };

    atelier_client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("COMMIT READ ONLY on --atelier-dsn failed: {e}"))?;
    drop(atelier_client);

    // 3. Compile & verify in memory before opening --dsn (ADR-044).
    let (to_ir, pkg) = compile_and_verify_atelier_revision_with_guard(
        &manifest_toml,
        &models_toml,
        &forma_ir_sha256,
        parsed.allow_self_upgrade,
    )?;
    ensure_target_schema(project_target_schema.as_deref(), &pkg.manifest.schema)?;
    let core_units = if parsed.allow_upgrade {
        None
    } else {
        Some(atelier_core_units(&pkg)?)
    };

    // 4. Connect to --dsn and enforce non-superuser, non-bypassrls, INHERIT, CREATE, and role memberships.
    inspect::validate_operator_dsn_mtls(&parsed.dsn).map_err(|e| e.message)?;
    let client = connect_checked(&parsed.dsn).await?;
    let dsn_role_ok: bool = client
        .query_one(
            "SELECT NOT r.rolsuper
                    AND NOT r.rolbypassrls
                    AND r.rolinherit
                    AND pg_catalog.has_database_privilege(current_user, current_database(), 'CREATE')
                    AND pg_catalog.pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')
                    AND pg_catalog.pg_has_role(current_user, 'pgaaf_kernel_exec', 'MEMBER')
             FROM pg_catalog.pg_roles r
             WHERE r.rolname = current_user",
            &[],
        )
        .await
        .map_err(|e| format!("migration role privilege check failed: {e}"))?
        .get(0);
    if !dsn_role_ok {
        return Err(
            "--dsn must be a non-superuser, non-bypassrls role with INHERIT, the CREATE privilege on its database, and membership in both pgaaf_migration_owner and pgaaf_kernel_exec"
                .to_string(),
        );
    }

    // 5. Probe occupancy, then execute initial apply OR diff-driven expand/contract upgrade.
    let hash_res = verify_schema_hash(
        &client,
        &pkg.manifest.schema,
        &pkg.manifest.package_sha256,
    )
    .await;
    let schema_row = client
        .query_opt(
            "SELECT pg_catalog.obj_description(n.oid, 'pg_namespace') \
             FROM pg_catalog.pg_namespace n \
             WHERE n.nspname = $1",
            &[&pkg.manifest.schema],
        )
        .await
        .map_err(|e| format!("schema existence probe failed: {e}"))?;
    let schema_exists = schema_row.is_some();
    let schema_comment: Option<String> = schema_row.and_then(|r| r.get(0));
    let expected_pending = format!("pgaaf:tx1_pending:{}", pkg.manifest.package_sha256);
    let tx1_resumable = schema_comment.as_deref() == Some(expected_pending.as_str());

    match occupancy_outcome_with_upgrade(
        hash_res,
        schema_exists,
        tx1_resumable,
        parsed.allow_upgrade,
    )? {
        Occupancy::AlreadyApplied => {
            if !parsed.allow_upgrade {
                return Ok(format!(
                    "dba-ops migrate apply ok: schema={} sha256={} (already applied)",
                    pkg.manifest.schema, pkg.manifest.package_sha256
                ));
            }
            let units = match core_units {
                Some(u) => u,
                None => atelier_core_units(&pkg)?,
            };
            let routines_unit = units
                .iter()
                .find(|(path, _, pre_tx)| !pre_tx && path.contains("03_routines_metadata"));
            let Some((path, sql, _)) = routines_unit else {
                return Ok(format!(
                    "dba-ops migrate apply ok: schema={} sha256={} (already applied)",
                    pkg.manifest.schema, pkg.manifest.package_sha256
                ));
            };
            acquire_schema_migration_lock(&client, &pkg.manifest.schema).await?;
            let refresh_res = async {
                verify_schema_hash(
                    &client,
                    &pkg.manifest.schema,
                    &pkg.manifest.package_sha256,
                )
                .await
                .map_err(|e| format!("schema hash changed while acquiring refresh lock: {e}"))?;
                client
                    .batch_execute("BEGIN;")
                    .await
                    .map_err(|e| format!("routine refresh BEGIN failed: {e}"))?;
                if let Err(e) = client.batch_execute(sql).await {
                    let _ = client.batch_execute("ROLLBACK;").await;
                    return Err(format!("routine refresh {path} failed: {e}"));
                }
                client
                    .batch_execute("COMMIT;")
                    .await
                    .map_err(|e| format!("routine refresh COMMIT failed: {e}"))?;
                Ok(format!(
                    "dba-ops migrate apply ok: schema={} sha256={} (routines refreshed)",
                    pkg.manifest.schema, pkg.manifest.package_sha256
                ))
            }
            .await;
            release_schema_migration_lock(&client, &pkg.manifest.schema).await;
            refresh_res
        }
        Occupancy::Proceed => {
            let units = match core_units {
                Some(u) => u,
                None => atelier_core_units(&pkg)?,
            };
            acquire_schema_migration_lock(&client, &pkg.manifest.schema).await?;
            let res = apply_compiled_sql_units(
                &client,
                &pkg.manifest.schema,
                &pkg.manifest.package_sha256,
                &pkg.manifest.forma_ir_version,
                &units,
            )
            .await;
            release_schema_migration_lock(&client, &pkg.manifest.schema).await;
            res
        }
        Occupancy::Upgrade { from_sha256 } => {
            let from_ir = resolve_baseline_ir(
                &revision_snapshots,
                &from_sha256,
                parsed.from_manifest.as_deref(),
            )?;
            let plan = plan_upgrade(&from_ir, &to_ir)
                .map_err(|e| format!("plan_upgrade failed: {e}"))?;
            if let Some(report_path) = &parsed.report_out {
                let json = plan
                    .compatibility
                    .to_pretty_json()
                    .map_err(|e| e.to_string())?;
                fs::write(report_path, format!("{json}\n"))
                    .map_err(|e| format!("write {}: {e}", report_path.display()))?;
            }
            let out = upgrade::execute_upgrade(&client, &plan, parsed.contract).await?;
            Ok(format!(
                "dba-ops migrate upgrade ok: schema={} from={} to={} contracts={} contracted={} epoch={} ddl_timeline_id={} ddl_lsn={}",
                out.schema,
                out.from_sha256,
                out.to_sha256,
                out.contracts,
                out.contracted,
                out.epoch,
                out.ddl_timeline_id,
                out.ddl_lsn
            ))
        }
    }
}

fn resolve_baseline_ir(
    revision_snapshots: &[(Uuid, String, String, String)],
    deployed_sha256: &str,
    from_manifest: Option<&std::path::Path>,
) -> Result<FormaIR, String> {
    if let Some((_, m_toml, mod_toml, _)) = revision_snapshots
        .iter()
        .find(|(_, _, _, sha)| sha == deployed_sha256)
    {
        let ir = FormaIR::load_from_toml_strings(m_toml, &[("models.toml", mod_toml)])
            .map_err(|e| format!("load baseline FormaIR from Atelier revision failed: {e}"))?;
        let computed = ir
            .ir_sha256(pgaaf_forma::COMPILER_VERSION)
            .map_err(|e| format!("hash baseline Atelier revision failed: {e}"))?;
        if computed != deployed_sha256 {
            return Err(format!(
                "baseline Atelier revision digest mismatch: deployed={deployed_sha256}, compiled={computed}"
            ));
        }
        return Ok(ir);
    }

    let Some(manifest_path) = from_manifest else {
        return Err(format!(
            "deployed baseline package_sha256 {deployed_sha256} not found in Atelier revisions; pass --from-manifest <FILE>"
        ));
    };
    let ir = FormaIR::load_from_manifest(manifest_path)
        .map_err(|e| format!("load --from-manifest {}: {e}", manifest_path.display()))?;
    let computed = ir
        .ir_sha256(pgaaf_forma::COMPILER_VERSION)
        .map_err(|e| format!("hash --from-manifest failed: {e}"))?;
    if computed != deployed_sha256 {
        return Err(format!(
            "--from-manifest digest mismatch: deployed={deployed_sha256}, manifest={computed}"
        ));
    }
    Ok(ir)
}

async fn cmd_migrate_upgrade(args: &[String]) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let from_path = PathBuf::from(flag_value(args, "--from-manifest").ok_or("missing --from-manifest")?);
    let to_path = PathBuf::from(flag_value(args, "--to-manifest").ok_or("missing --to-manifest")?);
    let allow_self_upgrade = has_flag(args, "--allow-self-upgrade");
    let contract = has_flag(args, "--contract");
    let report_out = flag_value(args, "--report-out").map(PathBuf::from);

    let from_ir = FormaIR::load_from_manifest(&from_path).map_err(|e| e.to_string())?;
    let to_ir = FormaIR::load_from_manifest(&to_path).map_err(|e| e.to_string())?;
    check_target_schema_allowed(&to_ir.package.schema, allow_self_upgrade)?;

    let plan = plan_upgrade(&from_ir, &to_ir).map_err(|e| format!("plan_upgrade failed: {e}"))?;
    if let Some(path) = &report_out {
        let json = plan
            .compatibility
            .to_pretty_json()
            .map_err(|e| e.to_string())?;
        fs::write(path, format!("{json}\n"))
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    }

    let client = {
        inspect::validate_operator_dsn_mtls(&dsn).map_err(|e| e.message)?;
        connect_checked(&dsn).await?
    };
    let out = upgrade::execute_upgrade(&client, &plan, contract).await?;
    Ok(format!(
        "dba-ops migrate upgrade ok: schema={} from={} to={} contracts={} contracted={} epoch={} ddl_timeline_id={} ddl_lsn={}",
        out.schema,
        out.from_sha256,
        out.to_sha256,
        out.contracts,
        out.contracted,
        out.epoch,
        out.ddl_timeline_id,
        out.ddl_lsn
    ))
}

async fn cmd_migrate_rollback(args: &[String]) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let from_path = PathBuf::from(flag_value(args, "--from-manifest").ok_or("missing --from-manifest")?);
    let to_path = PathBuf::from(flag_value(args, "--to-manifest").ok_or("missing --to-manifest")?);
    let allow_self_upgrade = has_flag(args, "--allow-self-upgrade");
    let report_out = flag_value(args, "--report-out").map(PathBuf::from);

    let from_ir = FormaIR::load_from_manifest(&from_path).map_err(|e| e.to_string())?;
    let to_ir = FormaIR::load_from_manifest(&to_path).map_err(|e| e.to_string())?;
    check_target_schema_allowed(&to_ir.package.schema, allow_self_upgrade)?;

    let plan = plan_upgrade(&from_ir, &to_ir).map_err(|e| format!("plan_upgrade failed: {e}"))?;
    let client = {
        inspect::validate_operator_dsn_mtls(&dsn).map_err(|e| e.message)?;
        connect_checked(&dsn).await?
    };
    let out = upgrade::execute_rollback(&client, &plan).await?;
    if let Some(path) = &report_out {
        let json = serde_json::to_string_pretty(&serde_json::json!({
            "schema": out.schema,
            "rolled_back_from": out.rolled_back_from,
            "restored_sha256": out.restored_sha256,
            "contracts": out.contracts,
            "epoch": out.epoch,
            "ddl_timeline_id": out.ddl_timeline_id,
            "ddl_lsn": out.ddl_lsn
        }))
        .map_err(|e| format!("serialize rollback output: {e}"))?;
        fs::write(path, format!("{json}\n"))
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    Ok(format!(
        "dba-ops migrate rollback ok: schema={} from={} restored={} contracts={} epoch={} ddl_timeline_id={} ddl_lsn={}",
        out.schema,
        out.rolled_back_from,
        out.restored_sha256,
        out.contracts,
        out.epoch,
        out.ddl_timeline_id,
        out.ddl_lsn
    ))
}

async fn cmd_migrate_verify_upgrade(args: &[String]) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let from_path = PathBuf::from(flag_value(args, "--from-manifest").ok_or("missing --from-manifest")?);
    let to_path = PathBuf::from(flag_value(args, "--to-manifest").ok_or("missing --to-manifest")?);
    let allow_self_upgrade = has_flag(args, "--allow-self-upgrade");
    let dry_run = has_flag(args, "--dry-run");
    let allow_tx1_dry_run = has_flag(args, "--allow-tx1-dry-run");
    let report_out = flag_value(args, "--report-out").map(PathBuf::from);

    let from_ir = FormaIR::load_from_manifest(&from_path).map_err(|e| e.to_string())?;
    let to_ir = FormaIR::load_from_manifest(&to_path).map_err(|e| e.to_string())?;
    check_target_schema_allowed(&to_ir.package.schema, allow_self_upgrade)?;

    let plan = plan_upgrade(&from_ir, &to_ir).map_err(|e| format!("plan_upgrade failed: {e}"))?;
    let client = {
        inspect::validate_operator_dsn_mtls(&dsn).map_err(|e| e.message)?;
        connect_checked(&dsn).await?
    };
    let report = upgrade::execute_verify_upgrade(&client, &plan, dry_run, allow_tx1_dry_run).await?;
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("serialize rollback verification report: {e}"))?;

    if let Some(path) = &report_out {
        fs::write(path, format!("{json}\n"))
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    if !report.verified {
        return Err(format!("verify-upgrade failed:\n{json}"));
    }
    Ok(json)
}

async fn cmd_backfill(args: &[String]) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let script_path = PathBuf::from(flag_value(args, "--script").ok_or("missing --script")?);
    let sql = fs::read_to_string(&script_path)
        .map_err(|e| format!("read {}: {e}", script_path.display()))?;

    let client = {
        inspect::validate_operator_dsn_mtls(&dsn).map_err(|e| e.message)?;
        connect_checked(&dsn).await?
    };
    client
        .batch_execute("BEGIN; SET LOCAL ROLE pgaaf_migration_owner;")
        .await
        .map_err(|e| format!("begin failed: {e}"))?;
    if let Err(e) = client.batch_execute(&sql).await {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!("backfill failed: {e}"));
    }
    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("commit failed: {e}"))?;
    Ok(format!("dba-ops backfill ok: script={}", script_path.display()))
}

async fn cmd_outbox_op(args: &[String], func_name: &str) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let seq: i64 = flag_value(args, "--seq")
        .ok_or("missing --seq")?
        .parse()
        .map_err(|e| format!("invalid --seq: {e}"))?;

    let client = {
        inspect::validate_operator_dsn_mtls(&dsn).map_err(|e| e.message)?;
        connect_checked(&dsn).await?
    };
    client
        .batch_execute("BEGIN; SET LOCAL ROLE pgaaf_migration_owner;")
        .await
        .map_err(|e| format!("begin failed: {e}"))?;

    let query = format!("SELECT runtime.{func_name}($1)");
    let ok: bool = client
        .query_one(&query, &[&seq])
        .await
        .map_err(|e| format!("{func_name} failed: {e}"))?
        .get(0);

    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("commit failed: {e}"))?;

    if ok {
        Ok(format!("dba-ops {func_name} ok: outbox_seq={seq}"))
    } else {
        Err(format!(
            "outbox_seq={seq} not found in dead_letter state for {func_name}"
        ))
    }
}

fn parse_days_ahead(args: &[String]) -> Result<i32, String> {
    match flag_value(args, "--days-ahead") {
        Some(raw) => {
            let n: i32 = raw
                .parse()
                .map_err(|e| format!("invalid --days-ahead `{raw}`: {e}"))?;
            if !(0..=365).contains(&n) {
                return Err(format!("--days-ahead must be between 0 and 365, got {n}"));
            }
            Ok(n)
        }
        None => Ok(14),
    }
}

async fn cmd_idempotency_ensure_partitions(args: &[String]) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let days_ahead = parse_days_ahead(args)?;

    let mgr = partition::PartitionRollover::connect_migration(
        &dsn,
        inspect::SessionTimeouts::default(),
    )
    .await
    .map_err(|e| e.to_string())?;
    let rows = mgr
        .ensure_idempotency_partitions(days_ahead)
        .await
        .map_err(|e| e.to_string())?;

    Ok(format!(
        "dba-ops idempotency ensure-partitions ok: provisioned {} UTC day partition(s) (0..={days_ahead})",
        rows.len()
    ))
}

#[cfg(test)]
mod tests;
