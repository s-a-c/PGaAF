#![forbid(unsafe_code)]

pub mod inspect;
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

pub async fn run_cli() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        let artifact = pgaaf_forma::SchemaArtifact::pg19_tenant_schema("desk");
        let _recycle = pgaaf_strata::clean_recycling_method();
        println!(
            "pgaaf-bin-dba-ops ready: schema={} compiler={}",
            artifact.schema_name,
            pgaaf_forma::COMPILER_VERSION
        );
        return ExitCode::SUCCESS;
    }

    if let [a, rest @ ..] = args.as_slice()
        && a == "inspect"
    {
        return match inspect::run_inspect_command(rest).await {
            Ok(out) => {
                println!("{}", out.stdout);
                ExitCode::from(out.exit_code)
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::from(err.exit_code)
            }
        };
    }

    let result = match args.as_slice() {
        [a, b, rest @ ..] if a == "migrate" && b == "apply" => cmd_migrate_apply(rest).await,
        [a, b, rest @ ..] if a == "migrate" && b == "apply-atelier" => {
            cmd_migrate_apply_atelier(rest).await
        }
        [a, b, rest @ ..] if a == "migrate" && b == "upgrade" => cmd_migrate_upgrade(rest).await,
        [a, b, rest @ ..] if a == "migrate" && b == "rollback" => cmd_migrate_rollback(rest).await,
        [a, b, rest @ ..] if a == "migrate" && b == "verify-upgrade" => {
            cmd_migrate_verify_upgrade(rest).await
        }
        [a, b, rest @ ..] if a == "outbox" && b == "replay" => {
            cmd_outbox_op(rest, "outbox_operator_replay").await
        }
        [a, b, rest @ ..] if a == "outbox" && b == "skip" => {
            cmd_outbox_op(rest, "outbox_operator_skip").await
        }
        [a, rest @ ..] if a == "backfill" => cmd_backfill(rest).await,
        [a, rest @ ..] if a == "repack" => cmd_repack(rest).await,
        [a, b, rest @ ..] if a == "idempotency" && b == "ensure-partitions" => {
            cmd_idempotency_ensure_partitions(rest).await
        }
        [a, rest @ ..] if a == "epoch-sync" => cmd_epoch_sync(rest).await,
        _ => Err(
            "usage: dba-ops <inspect <statements|bloat|integrity> --dsn DSN [OPTIONS] | migrate apply --dsn DSN --package DIR | migrate apply-atelier --dsn DSN --atelier-dsn OPERATOR_DSN --project UUID (--revision UUID | --channel CHANNEL) [--allow-upgrade] [--allow-self-upgrade] [--from-manifest FILE] [--contract] [--report-out FILE] | migrate upgrade|rollback|verify-upgrade --dsn DSN --from-manifest FILE --to-manifest FILE [--allow-self-upgrade] [--contract] [--dry-run] [--allow-tx1-dry-run] [--report-out FILE] | epoch-sync --dsn DSN | backfill --dsn DSN --script FILE | repack --dsn DSN --table SCHEMA.TABLE --index IDX | outbox replay|skip --dsn DSN --seq SEQ | idempotency ensure-partitions --dsn DSN [--days-ahead N]>"
                .to_string(),
        ),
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

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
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
    let client = connect_checked(&dsn).await?;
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

    let client = connect_checked(&dsn).await?;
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
        Occupancy::AlreadyApplied => Ok(format!(
            "dba-ops migrate apply ok: schema={} sha256={} (already applied)",
            pkg.manifest.schema, pkg.manifest.package_sha256
        )),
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

    let client = connect_checked(&dsn).await?;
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
    let client = connect_checked(&dsn).await?;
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
    let client = connect_checked(&dsn).await?;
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

    let client = connect_checked(&dsn).await?;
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

async fn cmd_repack(args: &[String]) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let table = flag_value(args, "--table").ok_or("missing --table")?;
    let index = flag_value(args, "--index").ok_or("missing --index")?;

    let (schema, rel) = table
        .split_once('.')
        .ok_or("table must be schema-qualified as <schema>.<table>")?;
    if !is_safe_ident(schema) || !is_safe_ident(rel) || !is_safe_ident(&index) {
        return Err("table and index names must be lowercase ASCII SQL identifiers".to_string());
    }

    let client = connect_checked(&dsn).await?;
    let sql = format!("REPACK (CONCURRENTLY) {schema}.{rel} USING INDEX {index};");
    client
        .simple_query(&sql)
        .await
        .map_err(|e| format!("REPACK (CONCURRENTLY) failed: {e}"))?;
    Ok(format!("dba-ops repack ok: table={schema}.{rel} index={index}"))
}

async fn cmd_outbox_op(args: &[String], func_name: &str) -> Result<String, String> {
    let dsn = flag_value(args, "--dsn").ok_or("missing --dsn")?;
    let seq: i64 = flag_value(args, "--seq")
        .ok_or("missing --seq")?
        .parse()
        .map_err(|e| format!("invalid --seq: {e}"))?;

    let client = connect_checked(&dsn).await?;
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

    let client = connect_checked(&dsn).await?;
    client
        .batch_execute("BEGIN; SET LOCAL ROLE pgaaf_migration_owner;")
        .await
        .map_err(|e| format!("begin failed: {e}"))?;

    for offset in 0..=days_ahead {
        if let Err(e) = client
            .execute(
                "SELECT runtime.ensure_idempotency_partition(((pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date + $1::integer))",
                &[&offset],
            )
            .await
        {
            let _ = client.batch_execute("ROLLBACK;").await;
            return Err(format!(
                "ensure_idempotency_partition(offset={offset}) failed: {e}"
            ));
        }
    }

    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("commit failed: {e}"))?;

    Ok(format!(
        "dba-ops idempotency ensure-partitions ok: provisioned {} UTC day partition(s) (0..={days_ahead})",
        days_ahead + 1
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_days_ahead_defaults_and_bounds() {
        assert_eq!(parse_days_ahead(&[]).unwrap(), 14);
        assert_eq!(
            parse_days_ahead(&["--days-ahead".to_string(), "30".to_string()]).unwrap(),
            30
        );
        assert!(parse_days_ahead(&["--days-ahead".to_string(), "-1".to_string()]).is_err());
        assert!(parse_days_ahead(&["--days-ahead".to_string(), "366".to_string()]).is_err());
    }

    const B3ZL_IR_SHA256: &str =
        "8f961c6ebda0d8a6749e372ac2cbf2b63e11be764cada496965fbbc4afa9f86a";

    fn b3zl_toml_pair() -> (String, String) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let manifest =
            fs::read_to_string(root.join("forma/b3zl/forma.toml")).expect("read b3zl forma.toml");
        let models = fs::read_to_string(root.join("forma/b3zl/models/b3zl.toml"))
            .expect("read b3zl models/b3zl.toml");
        (manifest, models)
    }

    #[test]
    fn parse_apply_atelier_args_validates_dual_dsn_and_mutually_exclusive_selector() {
        let project_id = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000001").unwrap();
        let rev_id = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000002").unwrap();
        let s = |v: &str| v.to_string();

        let ok_rev = parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--project"),
            project_id.to_string(),
            s("--revision"),
            rev_id.to_string(),
        ])
        .expect("valid --revision args");
        assert_eq!(ok_rev.dsn, "postgres://mig@127.0.0.1/db");
        assert_eq!(ok_rev.atelier_dsn, "postgres://op@127.0.0.1/db");
        assert_eq!(ok_rev.project, project_id);
        assert_eq!(ok_rev.selector, RevisionSelector::Revision(rev_id));

        let ok_ch = parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--project"),
            project_id.to_string(),
            s("--channel"),
            s("prod"),
        ])
        .expect("valid --channel args");
        assert_eq!(ok_ch.selector, RevisionSelector::Channel("prod".to_string()));

        // Missing --dsn
        assert!(parse_apply_atelier_args(&[
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--project"),
            project_id.to_string(),
            s("--channel"),
            s("prod"),
        ])
        .is_err());

        // Missing --atelier-dsn
        assert!(parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--project"),
            project_id.to_string(),
            s("--channel"),
            s("prod"),
        ])
        .is_err());

        // Missing --project
        assert!(parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--channel"),
            s("prod"),
        ])
        .is_err());

        // Empty --channel
        assert!(parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--project"),
            project_id.to_string(),
            s("--channel"),
            s(""),
        ])
        .is_err());

        // Both --revision and --channel
        assert!(parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--project"),
            project_id.to_string(),
            s("--revision"),
            rev_id.to_string(),
            s("--channel"),
            s("prod"),
        ])
        .is_err());

        // Neither selector
        assert!(parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--project"),
            project_id.to_string(),
        ])
        .is_err());

        // Invalid UUID
        assert!(parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--project"),
            s("not-a-uuid"),
            s("--channel"),
            s("prod"),
        ])
        .is_err());
    }

    #[test]
    fn compile_and_verify_atelier_revision_fails_closed_on_digest_mismatch_empty_reserved_or_3vl() {
        let (manifest, models) = b3zl_toml_pair();

        // Valid b3zl TOML + matching SHA-256
        let pkg = compile_and_verify_atelier_revision(&manifest, &models, B3ZL_IR_SHA256)
            .expect("valid b3zl revision must compile and verify");
        assert!(pkg.sql_units.len() >= 3);

        // Empty expected_sha256 fails closed
        assert!(compile_and_verify_atelier_revision(&manifest, &models, "").is_err());

        // Tampered expected_sha256 fails closed with forma_ir_sha256 mismatch
        let err = compile_and_verify_atelier_revision(
            &manifest,
            &models,
            "0000000000000000000000000000000000000000000000000000000000000000",
        )
        .expect_err("tampered sha must fail");
        assert!(
            err.contains("forma_ir_sha256 mismatch"),
            "unexpected error: {err}"
        );

        // Reserved target schemas
        for reserved in [
            "runtime",
            "atelier",
            "desk",
            "public",
            "migration_staging",
            "information_schema",
            "pg_temp",
        ] {
            let mutated_manifest = manifest.replace("schema = \"b3zl\"", &format!("schema = \"{reserved}\""));
            let mutated_models = models.replace("b3zl.", &format!("{reserved}."));
            let err = compile_and_verify_atelier_revision(
                &mutated_manifest,
                &mutated_models,
                B3ZL_IR_SHA256,
            )
            .expect_err("reserved schema must fail");
            assert!(
                err.contains("reserved target schema"),
                "expected 'reserved target schema' for {reserved}, got: {err}"
            );
        }

        // 3VL LEFT JOIN query fails in memory
        let bad_models = models.replace(
            "WHERE b.public_id = p_bead_id",
            "LEFT JOIN b3zl.bead b2 ON b2.id = b.id WHERE b.public_id = p_bead_id",
        );
        assert!(
            compile_and_verify_atelier_revision(&manifest, &bad_models, B3ZL_IR_SHA256).is_err()
        );
    }

    #[test]
    fn pick_release_revision_and_ensure_target_schema_fail_closed() {
        let id1 = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000010").unwrap();
        let id2 = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000011").unwrap();

        let err0 = pick_release_revision(&[], "prod").expect_err("zero rows must fail");
        assert!(
            err0.contains("no active release window"),
            "unexpected error: {err0}"
        );

        let err2 = pick_release_revision(&[id1, id2], "prod").expect_err("two rows must fail");
        assert!(err2.contains("ambiguous"), "unexpected error: {err2}");

        assert_eq!(pick_release_revision(&[id1], "prod").unwrap(), id1);

        let err_mismatch =
            ensure_target_schema(Some("b3zl"), "inventory").expect_err("mismatch must fail");
        assert!(
            err_mismatch.contains("does not match"),
            "unexpected error: {err_mismatch}"
        );

        let err_none = ensure_target_schema(None, "inventory").expect_err("None must fail");
        assert!(
            err_none.contains("no target_schema"),
            "unexpected error: {err_none}"
        );

        ensure_target_schema(Some("inventory"), "inventory").expect("matching schema passes");

        assert_eq!(
            occupancy_outcome(Ok(()), true, false).unwrap(),
            Occupancy::AlreadyApplied
        );
        assert_eq!(
            occupancy_outcome(Ok(()), false, false).unwrap(),
            Occupancy::AlreadyApplied
        );

        let err_hash = occupancy_outcome(
            Err(pgaaf_strata::SchemaHashError::HashMismatch {
                schema: "inventory".to_string(),
                expected: "aaa".to_string(),
                actual: "bbb".to_string(),
            }),
            true,
            false,
        )
        .expect_err("HashMismatch must fail");
        assert!(
            err_hash.contains("already deployed with package_sha256"),
            "unexpected error: {err_hash}"
        );

        assert_eq!(
            occupancy_outcome(
                Err(pgaaf_strata::SchemaHashError::MissingMigration {
                    schema: "inventory".to_string(),
                }),
                false,
                false,
            )
            .unwrap(),
            Occupancy::Proceed
        );

        assert_eq!(
            occupancy_outcome(
                Err(pgaaf_strata::SchemaHashError::MissingMigration {
                    schema: "inventory".to_string(),
                }),
                true,
                true,
            )
            .unwrap(),
            Occupancy::Proceed
        );

        let err_untracked = occupancy_outcome(
            Err(pgaaf_strata::SchemaHashError::MissingMigration {
                schema: "inventory".to_string(),
            }),
            true,
            false,
        )
        .expect_err("existing schema without migration row must fail");
        assert!(
            err_untracked.contains("exists without a runtime.schema_migrations row"),
            "unexpected error: {err_untracked}"
        );

        let err_query = occupancy_outcome(
            Err(pgaaf_strata::SchemaHashError::QueryFailed("boom".to_string())),
            false,
            false,
        )
        .expect_err("QueryFailed must propagate");
        assert_eq!(err_query, "boom");
    }

    #[test]
    fn atelier_core_units_fails_closed_on_sidecar_units() {
        let (manifest, models) = b3zl_toml_pair();
        let pkg = compile_and_verify_atelier_revision(&manifest, &models, B3ZL_IR_SHA256)
            .expect("valid b3zl package");
        let core = atelier_core_units(&pkg).expect("b3zl has no sidecar units");
        assert_eq!(core.len(), pkg.sql_units.len());
        assert_eq!(core[0].0, "01_types.sql");
        assert!(core[0].2, "01_types.sql must be marked pre_commit_tx = true");
        assert!(core[1..].iter().all(|u| !u.2), "Tx 2 units must have pre_commit_tx = false");

        let mut with_sidecar = pkg.clone();
        with_sidecar.sql_units.push(pgaaf_forma::codegen_sql::GeneratedSqlUnit {
            order: 40,
            path: "04_migrations/item__note_01_expand.sql".to_string(),
            content: "-- expand".to_string(),
            pre_commit_tx: false,
        });
        let err = atelier_core_units(&with_sidecar).expect_err("sidecar unit must fail");
        assert!(
            err.contains("does not deploy sidecar units"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn self_upgrade_guard_and_upgrade_flags_work_as_specified() {
        let project_id = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000001").unwrap();
        let rev_id = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000002").unwrap();
        let s = |v: &str| v.to_string();

        let parsed = parse_apply_atelier_args(&[
            s("--dsn"),
            s("postgres://mig@127.0.0.1/db"),
            s("--atelier-dsn"),
            s("postgres://op@127.0.0.1/db"),
            s("--project"),
            project_id.to_string(),
            s("--revision"),
            rev_id.to_string(),
            s("--allow-upgrade"),
            s("--allow-self-upgrade"),
            s("--contract"),
            s("--from-manifest"),
            s("forma/atelier/forma.toml"),
        ])
        .expect("parse upgrade flags");
        assert!(parsed.allow_upgrade);
        assert!(parsed.allow_self_upgrade);
        assert!(parsed.contract);
        assert_eq!(
            parsed.from_manifest,
            Some(PathBuf::from("forma/atelier/forma.toml"))
        );

        // Self-upgrade guard allows atelier only with --allow-self-upgrade, never runtime/desk/pg_*
        assert!(check_target_schema_allowed("atelier", false).is_err());
        assert!(check_target_schema_allowed("atelier", true).is_ok());
        assert!(check_target_schema_allowed("runtime", true).is_err());
        assert!(check_target_schema_allowed("desk", true).is_err());
        assert!(check_target_schema_allowed("pg_temp", true).is_err());

        // Occupancy upgrade transition
        assert_eq!(
            occupancy_outcome_with_upgrade(
                Err(pgaaf_strata::SchemaHashError::HashMismatch {
                    schema: "atelier".to_string(),
                    expected: "aaa".to_string(),
                    actual: "bbb".to_string(),
                }),
                true,
                false,
                true,
            )
            .unwrap(),
            Occupancy::Upgrade {
                from_sha256: "bbb".to_string()
            }
        );
    }
}
