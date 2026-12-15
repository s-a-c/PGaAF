#![forbid(unsafe_code)]

use pgaaf_forma::{FormaManifest, sha256_hex};
use pgaaf_strata::connect_checked;
use pgaaf_strata::tokio_postgres;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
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

    let result = match args.as_slice() {
        [a, b, rest @ ..] if a == "migrate" && b == "apply" => cmd_migrate_apply(rest).await,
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
        _ => Err(
            "usage: pgaaf-bin-dba-ops <migrate apply --dsn DSN --package DIR | backfill --dsn DSN --script FILE | repack --dsn DSN --table SCHEMA.TABLE --index IDX | outbox replay|skip --dsn DSN --seq SEQ | idempotency ensure-partitions --dsn DSN [--days-ahead N]>"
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

fn is_safe_ident(ident: &str) -> bool {
    !ident.is_empty()
        && ident
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && ident
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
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
        core_sql_units.push((unit.path.clone(), sql));
    }

    let client = connect_checked(&dsn).await?;
    client
        .batch_execute("BEGIN;")
        .await
        .map_err(|e| format!("BEGIN failed: {e}"))?;

    for (path, sql) in &core_sql_units {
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
            &[&manifest.schema],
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
    let rec = client
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver)
             VALUES ($1, $2, $3)
             ON CONFLICT (package_sha256) DO NOTHING",
            &[
                &manifest.package_sha256,
                &manifest.schema,
                &manifest.forma_ir_version,
            ],
        )
        .await;
    if let Err(e) = rec {
        let _ = client.batch_execute("ROLLBACK;").await;
        return Err(format!("record runtime.schema_migrations failed: {e}"));
    }

    client
        .batch_execute("COMMIT;")
        .await
        .map_err(|e| format!("COMMIT failed: {e}"))?;

    Ok(format!(
        "dba-ops migrate apply ok: schema={} sha256={} contracts={meta_cnt}",
        manifest.schema, manifest.package_sha256
    ))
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
}
