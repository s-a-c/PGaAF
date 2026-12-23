#![forbid(unsafe_code)]

use pgaaf_bin_gateway::backend::PgGatewayBackend;
use pgaaf_bin_gateway::{GatewayConfig, GatewayServer};
use pgaaf_conformance::harness::{
    MockIdp, connect, dsn_for_db, dsn_for_role, sql_dir, workspace_root,
};
use pgaaf_conformance::{gateway_password, operator_password, primary_dsn, worker_password};
use pgaaf_core_axioms::{AppInstanceId, Sha256Digest, TenantId};
use pgaaf_decision_atelier::generated::{
    FORMA_IR_SHA256 as ATELIER_IR_SHA256, FORMA_SCHEMA_NAME as ATELIER_SCHEMA_NAME,
};
use pgaaf_decision_b3zl::generated::{
    FORMA_IR_SHA256 as B3ZL_IR_SHA256, FORMA_SCHEMA_NAME as B3ZL_SCHEMA_NAME,
};
use pgaaf_decision_ledgerdesk::generated::{
    FORMA_IR_SHA256 as DESK_IR_SHA256, FORMA_SCHEMA_NAME as DESK_SCHEMA_NAME,
};
use pgaaf_strata::{MasterKek, PgWire, TelemetrySink, is_encrypted_envelope};
use reqwest::Client as HttpClient;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use tokio_postgres::Client;
use uuid::Uuid;

fn pitr_primary_dsn() -> String {
    std::env::var("PGAAF_PITR_PRIMARY_DSN").unwrap_or_else(|_| primary_dsn())
}

fn pitr_archive_dir() -> Option<PathBuf> {
    std::env::var("PGAAF_PITR_ARCHIVE_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

fn dba_ops_bin() -> PathBuf {
    let bin = workspace_root().join("target/debug/dba-ops");
    assert!(
        bin.is_file(),
        "dba-ops binary not found at {}; build it with `cargo build --package pgaaf-bin-dba-ops`",
        bin.display()
    );
    bin
}

async fn create_m9_1_db(base_dsn: &str, prefix: &str) -> (String, Client) {
    let simple = Uuid::now_v7().simple().to_string();
    let suffix = &simple[simple.len() - 12..];
    let db_name = format!("{prefix}_{suffix}");

    let root = connect(base_dsn).await;
    root.batch_execute(&format!("CREATE DATABASE {db_name};"))
        .await
        .expect("create ephemeral m9.1 db");

    let admin = connect(&dsn_for_db(base_dsn, &db_name)).await;
    let dir = sql_dir();
    let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("01");
    let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("02");
    let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("03");
    let s4 = std::fs::read_to_string(dir.join("04_atelier_app.sql")).expect("04");
    let s5 = std::fs::read_to_string(dir.join("05_b3zl_app.sql")).expect("05");

    admin
        .execute(
            "SELECT set_config('pgaaf.gateway_password', $1, false), \
                    set_config('pgaaf.worker_password', $2, false), \
                    set_config('pgaaf.operator_password', $3, false)",
            &[&gateway_password(), &worker_password(), &operator_password()],
        )
        .await
        .expect("set role passwords");

    admin.batch_execute(&s1).await.expect("apply 01");
    admin.batch_execute(&s2).await.expect("apply 02");
    admin.batch_execute(&s3).await.expect("apply 03");
    admin.batch_execute(&s4).await.expect("apply 04");
    admin.batch_execute(&s5).await.expect("apply 05");

    let desk_sha = PgWire(Sha256Digest::from_hex(DESK_IR_SHA256).expect("desk sha"));
    let atelier_sha = PgWire(Sha256Digest::from_hex(ATELIER_IR_SHA256).expect("atelier sha"));
    let b3zl_sha = PgWire(Sha256Digest::from_hex(B3ZL_IR_SHA256).expect("b3zl sha"));
    admin
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
             VALUES ($1, $2, '3.2'), ($3, $4, '3.2'), ($5, $6, '3.2')",
            &[
                &desk_sha,
                &DESK_SCHEMA_NAME,
                &atelier_sha,
                &ATELIER_SCHEMA_NAME,
                &b3zl_sha,
                &B3ZL_SCHEMA_NAME,
            ],
        )
        .await
        .expect("seed schema_migrations");

    (db_name, admin)
}

async fn drop_m9_1_db(base_dsn: &str, db_name: &str) {
    let root = connect(base_dsn).await;
    let _ = root
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{db_name}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = root
        .batch_execute(&format!("DROP DATABASE IF EXISTS {db_name};"))
        .await;
}

async fn set_pooled_ctx(client: &Client, tenant: Uuid, instance: Uuid, principal: Uuid, roles: &str) {
    client
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', $4, true)",
            &[
                &tenant.to_string(),
                &instance.to_string(),
                &principal.to_string(),
                &roles,
            ],
        )
        .await
        .expect("set pooled ctx");
}

#[tokio::test]
async fn adr064_pitr_backup_verify_tamper_and_restore_point_drill() {
    let Some(archive_dir) = pitr_archive_dir() else {
        panic!("PGAAF_PITR_ARCHIVE_DIR must be set for ADR-064 PITR drill");
    };
    let base_dsn = pitr_primary_dsn();
    let (db_name, admin) = create_m9_1_db(&base_dsn, "pgaaf_m91_pitr").await;
    let db_dsn = dsn_for_db(&base_dsn, &db_name);

    // Confirm archive_mode = on on the PITR primary
    let archive_mode: String = admin
        .query_one("SHOW archive_mode", &[])
        .await
        .expect("SHOW archive_mode")
        .get(0);
    assert_eq!(archive_mode, "on", "PITR primary must run with archive_mode = on");

    // Take base backup via dba-ops pitr backup
    let tmp_root = std::env::temp_dir().join(format!("pgaaf-m91-pitr-{}", Uuid::now_v7()));
    let backup_dir = tmp_root.join("basebackup");
    std::fs::create_dir_all(&tmp_root).expect("create tmp_root");

    let backup_out = Command::new(dba_ops_bin())
        .args([
            "pitr",
            "backup",
            "--dsn",
            &db_dsn,
            "--out",
            backup_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run dba-ops pitr backup");
    assert!(
        backup_out.status.success(),
        "dba-ops pitr backup failed: stdout={} stderr={}",
        String::from_utf8_lossy(&backup_out.stdout),
        String::from_utf8_lossy(&backup_out.stderr)
    );
    let backup_json: Value =
        serde_json::from_slice(&backup_out.stdout).expect("parse pitr backup json");
    assert_eq!(backup_json["ok"], true);
    assert_eq!(backup_json["manifest_exists"], true);

    // Positive verify via dba-ops pitr verify
    let verify_out = Command::new(dba_ops_bin())
        .args(["pitr", "verify", "--backup-dir", backup_dir.to_str().unwrap()])
        .output()
        .expect("run dba-ops pitr verify");
    assert!(
        verify_out.status.success(),
        "dba-ops pitr verify failed: stderr={}",
        String::from_utf8_lossy(&verify_out.stderr)
    );
    let verify_json: Value =
        serde_json::from_slice(&verify_out.stdout).expect("parse pitr verify json");
    assert_eq!(verify_json["backup_verified"], true);

    // Negative control: tamper with a copied backup and verify exit code 2 + ERR_PITR_VERIFY_FAILED
    let tampered_dir = tmp_root.join("tampered_backup");
    let cp_status = Command::new("cp")
        .args(["-a", backup_dir.to_str().unwrap(), tampered_dir.to_str().unwrap()])
        .status()
        .expect("copy backup for tamper test");
    assert!(cp_status.success());
    let pg_ver = tampered_dir.join("PG_VERSION");
    std::fs::write(&pg_ver, b"99\n").expect("tamper PG_VERSION");
    let tamper_out = Command::new(dba_ops_bin())
        .args([
            "pitr",
            "verify",
            "--backup-dir",
            tampered_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run tampered verify");
    assert_eq!(
        tamper_out.status.code(),
        Some(2),
        "tampered backup must exit 2"
    );
    assert!(
        String::from_utf8_lossy(&tamper_out.stderr).contains("ERR_PITR_VERIFY_FAILED"),
        "tampered verify stderr must report ERR_PITR_VERIFY_FAILED, got: {}",
        String::from_utf8_lossy(&tamper_out.stderr)
    );

    // Seed committed pre-target rows across desk, atelier, and b3zl
    let gw_dsn = dsn_for_role(&base_dsn, "pgaaf_gateway_role", &gateway_password(), &db_name);
    let gw = connect(&gw_dsn).await;
    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();

    gw.batch_execute("BEGIN;").await.expect("begin pre");
    set_pooled_ctx(
        &gw,
        tenant,
        instance,
        principal,
        "desk_operator,atelier_author,b3zl_operator",
    )
    .await;
    gw.query_one(
        "SELECT desk.create_work_item($1, 'PITR Pre-Target WorkItem', 1::smallint)",
        &[&format!("pitr-pre-desk-{tenant}")],
    )
    .await
    .expect("pre desk row");
    gw.query_one(
        "SELECT atelier.create_project($1, 'pitr_pre_proj', 'PITR Pre-Target Project', 'pitr_pre_schema')",
        &[&format!("pitr-pre-atelier-{tenant}")],
    )
    .await
    .expect("pre atelier row");
    gw.query_one(
        "SELECT b3zl.create_bead($1, 'PITR Pre-Target Bead', 'alice')",
        &[&format!("pitr-pre-b3zl-{tenant}")],
    )
    .await
    .expect("pre b3zl row");
    gw.batch_execute("COMMIT;").await.expect("commit pre");

    // Create named restore point
    let restore_point = format!("m91_rp_{}", &Uuid::now_v7().simple().to_string()[20..]);
    admin
        .execute("SELECT pg_catalog.pg_create_restore_point($1)", &[&restore_point])
        .await
        .expect("pg_create_restore_point");

    // Seed post-target rows across desk, atelier, and b3zl (must be excluded after restore!)
    gw.batch_execute("BEGIN;").await.expect("begin post");
    set_pooled_ctx(
        &gw,
        tenant,
        instance,
        principal,
        "desk_operator,atelier_author,b3zl_operator",
    )
    .await;
    gw.query_one(
        "SELECT desk.create_work_item($1, 'PITR Post-Target WorkItem', 2::smallint)",
        &[&format!("pitr-post-desk-{tenant}")],
    )
    .await
    .expect("post desk row");
    gw.query_one(
        "SELECT atelier.create_project($1, 'pitr_post_proj', 'PITR Post-Target Project', 'pitr_post_schema')",
        &[&format!("pitr-post-atelier-{tenant}")],
    )
    .await
    .expect("post atelier row");
    gw.query_one(
        "SELECT b3zl.create_bead($1, 'PITR Post-Target Bead', 'bob')",
        &[&format!("pitr-post-b3zl-{tenant}")],
    )
    .await
    .expect("post b3zl row");
    gw.batch_execute("COMMIT;").await.expect("commit post");

    // Force WAL switch so restore point + post-target WAL are archived to archive_dir
    admin
        .execute("SELECT pg_catalog.pg_switch_wal()", &[])
        .await
        .expect("pg_switch_wal");
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;

    let expect_sql = "SELECT (SELECT count(*) FROM desk.work_item WHERE title = 'PITR Pre-Target WorkItem') = 1 \
                      AND (SELECT count(*) FROM atelier.model_project WHERE slug = 'pitr_pre_proj') = 1 \
                      AND (SELECT count(*) FROM b3zl.bead WHERE label = 'PITR Pre-Target Bead') = 1";
    let exclude_sql = "SELECT (SELECT count(*) FROM desk.work_item WHERE title = 'PITR Post-Target WorkItem') > 0 \
                       OR (SELECT count(*) FROM atelier.model_project WHERE slug = 'pitr_post_proj') > 0 \
                       OR (SELECT count(*) FROM b3zl.bead WHERE label = 'PITR Post-Target Bead') > 0";

    let drill_out = Command::new(dba_ops_bin())
        .args([
            "pitr",
            "drill",
            "--dsn",
            &db_dsn,
            "--backup-dir",
            backup_dir.to_str().unwrap(),
            "--archive-dir",
            archive_dir.to_str().unwrap(),
            "--restore-point",
            &restore_point,
            "--max-rto-secs",
            "60",
            "--expect-sql",
            expect_sql,
            "--exclude-sql",
            exclude_sql,
        ])
        .output()
        .expect("run dba-ops pitr drill");

    assert!(
        drill_out.status.success(),
        "dba-ops pitr drill failed: stdout={} stderr={}",
        String::from_utf8_lossy(&drill_out.stdout),
        String::from_utf8_lossy(&drill_out.stderr)
    );
    let drill_json: Value =
        serde_json::from_slice(&drill_out.stdout).expect("parse pitr drill json");
    assert_eq!(drill_json["ok"], true);

    // Negative control: pitr drill with --restore-point but no --backup-dir must fail closed
    let missing_backup_drill = Command::new(dba_ops_bin())
        .args([
            "pitr",
            "drill",
            "--dsn",
            &db_dsn,
            "--archive-dir",
            archive_dir.to_str().unwrap(),
            "--restore-point",
            &restore_point,
        ])
        .output()
        .expect("run pitr drill without --backup-dir");
    assert!(
        !missing_backup_drill.status.success(),
        "pitr drill without --backup-dir must fail"
    );
    assert!(
        String::from_utf8_lossy(&missing_backup_drill.stderr).contains("ERR_PITR_INVALID_ARGS"),
        "expected ERR_PITR_INVALID_ARGS, got: {}",
        String::from_utf8_lossy(&missing_backup_drill.stderr)
    );

    // Negative control: NULL assertion SQL must fail closed with ERR_PITR_ASSERTION_FAILED
    let null_assert_drill = Command::new(dba_ops_bin())
        .args([
            "pitr",
            "drill",
            "--dsn",
            &db_dsn,
            "--backup-dir",
            backup_dir.to_str().unwrap(),
            "--archive-dir",
            archive_dir.to_str().unwrap(),
            "--restore-point",
            &restore_point,
            "--max-rto-secs",
            "60",
            "--expect-sql",
            "SELECT NULL::boolean",
        ])
        .output()
        .expect("run pitr drill with NULL expect-sql");
    assert!(
        !null_assert_drill.status.success(),
        "NULL expect-sql must fail closed"
    );
    assert!(
        String::from_utf8_lossy(&null_assert_drill.stderr).contains("ERR_PITR_ASSERTION_FAILED"),
        "expected ERR_PITR_ASSERTION_FAILED, got: {}",
        String::from_utf8_lossy(&null_assert_drill.stderr)
    );
    assert_eq!(drill_json["backup_verified"], true);
    assert_eq!(drill_json["rpo_zero_verified"], true);
    assert_eq!(drill_json["post_target_excluded"], true);
    assert_eq!(drill_json["amcheck_clean"], true);
    assert!(
        drill_json["indexes_checked"].as_u64().unwrap_or(0) >= 6,
        "expected amcheck across desk/atelier/b3zl indexes, got {}",
        drill_json["indexes_checked"]
    );
    assert!(
        drill_json["rto_secs"].as_f64().unwrap_or(999.0) <= 60.0,
        "RTO exceeded 60s: {}",
        drill_json["rto_secs"]
    );

    let _ = std::fs::remove_dir_all(&tmp_root);
    drop(gw);
    drop(admin);
    drop_m9_1_db(&base_dsn, &db_name).await;
}

#[tokio::test]
async fn adr065_least_privilege_repack_maintain_bloat_and_negatives() {
    let base_dsn = pitr_primary_dsn();
    let (db_name, admin) = create_m9_1_db(&base_dsn, "pgaaf_m91_repack").await;
    let op_dsn = dsn_for_role(
        &base_dsn,
        "pgaaf_direct_operator",
        &operator_password(),
        &db_name,
    );

    // 1. Verify pgaaf_direct_operator does NOT hold cluster-wide pg_maintain and owns 0 tables
    let (has_pg_maintain, owned_tables): (bool, i64) = admin
        .query_one(
            "SELECT pg_has_role('pgaaf_direct_operator', 'pg_maintain', 'USAGE'), \
                    (SELECT count(*) FROM pg_class c JOIN pg_roles r ON r.oid = c.relowner \
                      WHERE r.rolname = 'pgaaf_direct_operator' AND c.relkind IN ('r', 'p'))",
            &[],
        )
        .await
        .map(|r| (r.get(0), r.get(1)))
        .expect("check pg_maintain and ownership");
    assert!(
        !has_pg_maintain,
        "pgaaf_direct_operator must NEVER hold cluster-wide pg_maintain"
    );
    assert_eq!(owned_tables, 0, "pgaaf_direct_operator must own 0 tables");

    // 2. Verify explicit table-level MAINTAIN on governed tables across desk, atelier, b3zl, runtime
    for tbl in [
        "desk.work_item",
        "atelier.model_project",
        "b3zl.bead",
        "runtime.tenant_quota_usage",
        "runtime.tenant_keys",
        "runtime.tenant_offboarding_receipt",
    ] {
        let can_maintain: bool = admin
            .query_one(
                "SELECT pg_catalog.has_table_privilege('pgaaf_direct_operator', $1::text::regclass, 'MAINTAIN')",
                &[&tbl],
            )
            .await
            .expect("check MAINTAIN privilege")
            .get(0);
        assert!(can_maintain, "pgaaf_direct_operator must hold MAINTAIN on {tbl}");
    }

    // 3. Seed rows + dead tuples on desk.work_item
    let gw_dsn = dsn_for_role(&base_dsn, "pgaaf_gateway_role", &gateway_password(), &db_name);
    let gw = connect(&gw_dsn).await;
    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    gw.batch_execute("BEGIN;").await.expect("begin");
    set_pooled_ctx(&gw, tenant, instance, principal, "desk_operator").await;
    for i in 0..5 {
        let receipt: PgWire<pgaaf_core_axioms::CommandReceiptV1> = gw
            .query_one(
                "SELECT desk.create_work_item($1, $2::text::desk.work_title, 1::smallint)",
                &[&format!("rep-{i}"), &format!("Repack Item {i}")],
            )
            .await
            .expect("seed work_item")
            .get(0);
        gw.query_one(
            "SELECT desk.assign_work_item($1, $2, 'alice', 1::bigint)",
            &[&format!("rep-assign-{i}"), &receipt.0.public_id],
        )
        .await
        .expect("assign work_item to create dead tuple");
    }
    gw.batch_execute("COMMIT;").await.expect("commit");

    // 4. dba-ops repack plan
    let plan_out = Command::new(dba_ops_bin())
        .args(["repack", "plan", "--dsn", &op_dsn, "--min-dead-pct", "0"])
        .output()
        .expect("run repack plan");
    assert!(
        plan_out.status.success(),
        "repack plan failed: stderr={}",
        String::from_utf8_lossy(&plan_out.stderr)
    );
    let plan_json: Value = serde_json::from_slice(&plan_out.stdout).expect("parse repack plan");
    assert_eq!(plan_json["ok"], true);
    assert!(
        plan_json["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["schema"] == "desk" && r["table"] == "work_item" && r["has_maintain"] == true),
        "plan must include desk.work_item with has_maintain=true"
    );

    // 5. dba-ops repack run --dry-run
    let dry_out = Command::new(dba_ops_bin())
        .args([
            "repack",
            "run",
            "--dsn",
            &op_dsn,
            "--table",
            "desk.work_item",
            "--dry-run",
        ])
        .output()
        .expect("run repack dry-run");
    assert!(dry_out.status.success());
    let dry_json: Value = serde_json::from_slice(&dry_out.stdout).expect("parse dry-run json");
    assert_eq!(dry_json["dry_run"], true);
    assert_eq!(dry_json["rows"][0]["status"], "dry_run");

    // 6. Live PG 19 REPACK (CONCURRENTLY) as pgaaf_direct_operator with auto PK index lookup
    let run_out = Command::new(dba_ops_bin())
        .args([
            "repack",
            "run",
            "--dsn",
            &op_dsn,
            "--table",
            "desk.work_item",
            "--lock-timeout",
            "5000",
            "--statement-timeout",
            "300000",
        ])
        .output()
        .expect("run live repack");
    assert!(
        run_out.status.success(),
        "live REPACK under MAINTAIN failed: stdout={} stderr={}",
        String::from_utf8_lossy(&run_out.stdout),
        String::from_utf8_lossy(&run_out.stderr)
    );
    let run_json: Value = serde_json::from_slice(&run_out.stdout).expect("parse run json");
    assert_eq!(run_json["ok"], true);
    assert_eq!(run_json["rows"][0]["status"], "repacked");
    assert_eq!(run_json["rows"][0]["index"], "work_item_pkey");

    // 7. Partitioned A3 Fact Ledger walk skips leaves unless --include-ledgers
    let skip_out = Command::new(dba_ops_bin())
        .args([
            "repack",
            "run",
            "--dsn",
            &op_dsn,
            "--table",
            "desk.work_item_fact",
            "--dry-run",
        ])
        .output()
        .expect("run ledger skip");
    assert!(skip_out.status.success());
    let skip_json: Value = serde_json::from_slice(&skip_out.stdout).expect("parse skip json");
    let skip_rows = skip_json["rows"].as_array().unwrap();
    assert!(!skip_rows.is_empty());
    assert!(
        skip_rows.iter().all(|r| r["status"] == "skipped_a3_ledger"),
        "A3 ledger leaves must be skipped by default"
    );

    // 8. dba-ops repack status queries pg_stat_progress_repack cleanly
    let status_out = Command::new(dba_ops_bin())
        .args(["repack", "status", "--dsn", &op_dsn])
        .output()
        .expect("run repack status");
    assert!(
        status_out.status.success(),
        "repack status failed: stderr={}",
        String::from_utf8_lossy(&status_out.stderr)
    );
    let status_json: Value = serde_json::from_slice(&status_out.stdout).expect("parse status json");
    assert_eq!(status_json["ok"], true);

    // 9. Negative tests: ERR_REPACK_MAINTAIN_REQUIRED and ERR_REPACK_INDEX_MISSING
    admin
        .batch_execute(
            "CREATE TABLE public.neg_no_maintain (id int PRIMARY KEY); \
             GRANT SELECT ON TABLE public.neg_no_maintain TO pgaaf_direct_operator; \
             CREATE TABLE public.neg_no_index (val text NOT NULL); \
             GRANT SELECT, MAINTAIN ON TABLE public.neg_no_index TO pgaaf_direct_operator;",
        )
        .await
        .expect("create negative test tables");

    let no_maint = Command::new(dba_ops_bin())
        .args([
            "repack",
            "run",
            "--dsn",
            &op_dsn,
            "--table",
            "public.neg_no_maintain",
        ])
        .output()
        .expect("run no-maintain negative");
    assert!(!no_maint.status.success());
    assert!(
        String::from_utf8_lossy(&no_maint.stderr).contains("ERR_REPACK_MAINTAIN_REQUIRED"),
        "expected ERR_REPACK_MAINTAIN_REQUIRED, got: {}",
        String::from_utf8_lossy(&no_maint.stderr)
    );

    let no_idx = Command::new(dba_ops_bin())
        .args([
            "repack",
            "run",
            "--dsn",
            &op_dsn,
            "--table",
            "public.neg_no_index",
        ])
        .output()
        .expect("run no-index negative");
    assert!(!no_idx.status.success());
    assert!(
        String::from_utf8_lossy(&no_idx.stderr).contains("ERR_REPACK_INDEX_MISSING"),
        "expected ERR_REPACK_INDEX_MISSING, got: {}",
        String::from_utf8_lossy(&no_idx.stderr)
    );

    drop(gw);
    drop(admin);
    drop_m9_1_db(&base_dsn, &db_name).await;
}

#[tokio::test]
async fn adr066_hybrid_quotas_pg19_gateway_p0013_and_bounded_metrics() {
    let base_dsn = pitr_primary_dsn();
    let (db_name, admin) = create_m9_1_db(&base_dsn, "pgaaf_m91_quota").await;

    let idp = MockIdp::start_with_seed([0x55; 32], "m91-quota-kid").await;
    let telemetry_sink = Arc::new(TelemetrySink::with_allowed_app_dbs(["desk", "atelier", "b3zl"]));
    let gw_primary_dsn = dsn_for_role(&base_dsn, "pgaaf_gateway_role", &gateway_password(), &db_name);

    let gw = GatewayServer::start_with_required_schemas(
        GatewayConfig {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            primary_dsn: gw_primary_dsn.clone(),
            primary_dsns: Vec::new(),
            standby_dsn: None,
            standby_dsns: Vec::new(),
            jwks_url: idp.jwks_url.clone(),
            oauth_issuer: idp.issuer.clone(),
            oauth_audience: "pgaaf-gateway".to_string(),
            pool_size: 8,
            max_standby_waiters: 4,
            standby_timeout_ms: 3_000,
            pool_budget: None,
            metrics_bind: Some(SocketAddr::from(([127, 0, 0, 1], 0))),
            telemetry_sink: Some(Arc::clone(&telemetry_sink)),
            otlp_endpoint: None,
        },
        vec![
            DESK_SCHEMA_NAME.to_string(),
            ATELIER_SCHEMA_NAME.to_string(),
            B3ZL_SCHEMA_NAME.to_string(),
        ],
    )
    .await
    .expect("start gateway for quota test");

    let http = HttpClient::new();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();

    // 1. Entity quota breach (max_entities_per_instance = 1) via direct SQL (A1) & Gateway (429 P0013)
    let t_entities = Uuid::now_v7();
    admin
        .execute(
            "INSERT INTO runtime.tenant_entitlements \
             (tenant_id, subscription_tier, max_app_instances, max_entities_per_instance, max_storage_bytes, max_writes_per_minute) \
             VALUES ($1, 'starter', 2, 1, 1048576, 600)",
            &[&t_entities],
        )
        .await
        .expect("seed entity quota tenant");

    let tok_entities = idp.mint_jwt(
        t_entities,
        instance,
        principal,
        &["desk_operator", "atelier_author", "b3zl_operator"],
        1,
    );
    let r1 = http
        .post(format!("{}/v3/commands/desk.create_work_item", gw.public_base_url))
        .bearer_auth(&tok_entities)
        .header("idempotency-key", format!("q-ent-1-{t_entities}"))
        .json(&json!({"title": "Within Entity Cap", "priority": 1}))
        .send()
        .await
        .expect("first create");
    assert_eq!(r1.status(), reqwest::StatusCode::ACCEPTED);

    let r2 = http
        .post(format!("{}/v3/commands/b3zl.create_bead", gw.public_base_url))
        .bearer_auth(&tok_entities)
        .header("idempotency-key", format!("q-ent-2-{t_entities}"))
        .json(&json!({"label": "Exceeds Entity Cap", "owner": "alice"}))
        .send()
        .await
        .expect("second create exceeding entity quota");
    assert_eq!(r2.status(), reqwest::StatusCode::TOO_MANY_REQUESTS);
    assert!(r2.headers().get("retry-after").is_some());
    let body2: Value = r2.json().await.expect("parse 429 problem");
    assert_eq!(body2["quota_dimension"], "entities");
    assert_eq!(body2["limit"], 1);
    assert_eq!(body2["current"], 1);

    // Direct SQL bypass attempt also hits P0013 (Axiom A1)
    let pg_gw = connect(&gw_primary_dsn).await;
    pg_gw.batch_execute("BEGIN;").await.expect("begin direct");
    set_pooled_ctx(&pg_gw, t_entities, instance, principal, "atelier_author").await;
    let direct_err = pg_gw
        .query_one(
            "SELECT atelier.create_project($1, 'over_cap', 'Over Cap', 'over_cap_s')",
            &[&format!("q-ent-direct-{t_entities}")],
        )
        .await
        .expect_err("direct SQL must fail with P0013");
    assert_eq!(direct_err.code().map(|c| c.code()), Some("P0013"));
    pg_gw.batch_execute("ROLLBACK;").await.expect("rb direct");

    // Raw temporal table INSERT bypass attempt also hits P0013 via BEFORE INSERT trigger
    let res_id = Uuid::now_v7();
    pg_gw
        .batch_execute("BEGIN;")
        .await
        .expect("begin direct temporal");
    set_pooled_ctx(&pg_gw, t_entities, instance, principal, "desk_operator").await;
    let raw_temporal_err = pg_gw
        .execute(
            "INSERT INTO desk.resource_reservation (tenant_id, app_instance_id, resource_id, valid_during, holder) \
             VALUES ($1, $2, $3, tstzrange('2026-06-01 10:00:00+00', '2026-06-01 12:00:00+00'), 'alice')",
            &[&t_entities, &instance, &res_id],
        )
        .await
        .expect_err("raw temporal INSERT must fail with P0013");
    assert_eq!(raw_temporal_err.code().map(|c| c.code()), Some("P0013"));
    pg_gw
        .batch_execute("ROLLBACK;")
        .await
        .expect("rb direct temporal");

    // 2. Storage bytes quota breach (max_storage_bytes = 1024)
    let t_storage = Uuid::now_v7();
    admin
        .execute(
            "INSERT INTO runtime.tenant_entitlements \
             (tenant_id, subscription_tier, max_app_instances, max_entities_per_instance, max_storage_bytes, max_writes_per_minute) \
             VALUES ($1, 'starter', 2, 100, 1024, 600)",
            &[&t_storage],
        )
        .await
        .expect("seed storage quota tenant");
    admin
        .execute(
            "INSERT INTO runtime.tenant_quota_usage (tenant_id, app_instance_id, entity_count, storage_bytes) \
             VALUES ($1, $2, 1, 1020)",
            &[&t_storage, &instance],
        )
        .await
        .expect("seed near-limit storage usage");
    let tok_storage = idp.mint_jwt(t_storage, instance, principal, &["desk_operator"], 1);
    let rs = http
        .post(format!("{}/v3/commands/desk.create_work_item", gw.public_base_url))
        .bearer_auth(&tok_storage)
        .header("idempotency-key", format!("q-stor-1-{t_storage}"))
        .json(&json!({"title": "Exceeds Storage Cap", "priority": 1}))
        .send()
        .await
        .expect("storage quota request");
    assert_eq!(rs.status(), reqwest::StatusCode::TOO_MANY_REQUESTS);
    let body_s: Value = rs.json().await.expect("parse storage 429");
    assert_eq!(body_s["quota_dimension"], "storage_bytes");
    assert_eq!(body_s["limit"], 1024);

    // 2b. Verify storage quota charges head + extension + fact bytes atomically for b3zl.create_bead
    let t_bead_bytes = Uuid::now_v7();
    let tok_bead = idp.mint_jwt(t_bead_bytes, instance, principal, &["b3zl_operator"], 1);
    let r_bead = http
        .post(format!("{}/v3/commands/b3zl.create_bead", gw.public_base_url))
        .bearer_auth(&tok_bead)
        .header("idempotency-key", format!("q-bead-bytes-{t_bead_bytes}"))
        .json(&json!({"label": "Quota Byte Accounting Bead", "owner": "charlie@example.com"}))
        .send()
        .await
        .expect("create bead for byte accounting");
    assert_eq!(r_bead.status(), reqwest::StatusCode::ACCEPTED);
    let (charged_bytes, head_only_bytes): (i64, i64) = {
        let row = admin
            .query_one(
                "SELECT u.storage_bytes, pg_catalog.pg_column_size(b)::bigint \
                   FROM runtime.tenant_quota_usage u \
                   JOIN b3zl.bead b ON b.tenant_id = u.tenant_id AND b.app_instance_id = u.app_instance_id \
                  WHERE u.tenant_id = $1 AND u.app_instance_id = $2",
                &[&t_bead_bytes, &instance],
            )
            .await
            .expect("query bead quota bytes");
        (row.get(0), row.get(1))
    };
    assert!(
        charged_bytes > head_only_bytes,
        "storage_bytes ({charged_bytes}) must exceed main head row ({head_only_bytes}) by including ownership + fact bytes"
    );

    // 3. Gateway write-rate token bucket (max_writes_per_minute = 2)
    let t_rate = Uuid::now_v7();
    admin
        .execute(
            "INSERT INTO runtime.tenant_entitlements \
             (tenant_id, subscription_tier, max_app_instances, max_entities_per_instance, max_storage_bytes, max_writes_per_minute) \
             VALUES ($1, 'starter', 2, 100, 1048576, 2)",
            &[&t_rate],
        )
        .await
        .expect("seed rate quota tenant");
    let tok_rate = idp.mint_jwt(t_rate, instance, principal, &["desk_operator"], 1);
    for i in 0..2 {
        let ok_resp = http
            .post(format!("{}/v3/commands/desk.create_work_item", gw.public_base_url))
            .bearer_auth(&tok_rate)
            .header("idempotency-key", format!("q-rate-{i}-{t_rate}"))
            .json(&json!({"title": format!("Rate Ok {i}"), "priority": 1}))
            .send()
            .await
            .expect("within write_rate");
        assert_eq!(ok_resp.status(), reqwest::StatusCode::ACCEPTED);
    }
    let rate_429 = http
        .post(format!("{}/v3/commands/desk.create_work_item", gw.public_base_url))
        .bearer_auth(&tok_rate)
        .header("idempotency-key", format!("q-rate-3-{t_rate}"))
        .json(&json!({"title": "Rate Flood", "priority": 1}))
        .send()
        .await
        .expect("rate exceeded");
    assert_eq!(rate_429.status(), reqwest::StatusCode::TOO_MANY_REQUESTS);
    assert!(
        rate_429.headers().get("retry-after").is_some(),
        "429 write_rate must emit Retry-After header"
    );
    let body_r: Value = rate_429.json().await.expect("parse rate 429");
    assert_eq!(body_r["quota_dimension"], "write_rate");
    assert_eq!(body_r["limit"], 2);

    // 4. Verify bounded-cardinality Prometheus /metrics counters (zero tenant_id label!)
    let metrics_addr = gw.metrics_addr.expect("metrics listener bound");
    let metrics_text = http
        .get(format!("http://{metrics_addr}/metrics"))
        .send()
        .await
        .expect("fetch /metrics")
        .text()
        .await
        .expect("read /metrics text");
    assert!(
        metrics_text.contains("pgaaf_quota_rejections_total{dimension=\"entities\",layer=\"pg19\"} 1"),
        "missing entities/pg19 counter in /metrics:\n{metrics_text}"
    );
    assert!(
        metrics_text.contains("pgaaf_quota_rejections_total{dimension=\"storage_bytes\",layer=\"pg19\"} 1"),
        "missing storage_bytes/pg19 counter in /metrics"
    );
    assert!(
        metrics_text.contains("pgaaf_quota_rejections_total{dimension=\"write_rate\",layer=\"gateway\"} 1"),
        "missing write_rate/gateway counter in /metrics"
    );
    assert!(
        !metrics_text.contains("tenant_id="),
        "/metrics must never emit unbounded tenant_id labels"
    );

    drop(pg_gw);
    gw.shutdown();
    idp.shutdown();
    drop(admin);
    drop_m9_1_db(&base_dsn, &db_name).await;
}

#[tokio::test]
async fn adr067_tenant_offboarding_crypto_shredding_a3_and_force_rls() {
    let base_dsn = pitr_primary_dsn();
    let (db_name, admin) = create_m9_1_db(&base_dsn, "pgaaf_m91_offboard").await;
    let db_dsn = dsn_for_db(&base_dsn, &db_name);
    let gw_primary_dsn = dsn_for_role(&base_dsn, "pgaaf_gateway_role", &gateway_password(), &db_name);

    let kek = Arc::new(
        MasterKek::from_hex(
            1,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .expect("valid test KEK"),
    );

    let idp = MockIdp::start_with_seed([0x66; 32], "m91-offboard-kid").await;
    let gw = GatewayServer::start_with_required_schemas_and_kek(
        GatewayConfig {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            primary_dsn: gw_primary_dsn.clone(),
            primary_dsns: Vec::new(),
            standby_dsn: None,
            standby_dsns: Vec::new(),
            jwks_url: idp.jwks_url.clone(),
            oauth_issuer: idp.issuer.clone(),
            oauth_audience: "pgaaf-gateway".to_string(),
            pool_size: 8,
            max_standby_waiters: 4,
            standby_timeout_ms: 3_000,
            pool_budget: None,
            metrics_bind: None,
            telemetry_sink: None,
            otlp_endpoint: None,
        },
        vec![
            DESK_SCHEMA_NAME.to_string(),
            ATELIER_SCHEMA_NAME.to_string(),
            B3ZL_SCHEMA_NAME.to_string(),
        ],
        Some(Arc::clone(&kek)),
    )
    .await
    .expect("start gateway with MasterKek");

    let http = HttpClient::new();
    let victim = Uuid::now_v7();
    let bystander = Uuid::now_v7();
    let inst_v = Uuid::now_v7();
    let inst_b = Uuid::now_v7();
    let prin_v = Uuid::now_v7();
    let prin_b = Uuid::now_v7();

    for (tid, iid, pid, dn) in [
        (victim, inst_v, prin_v, format!("victim-{victim}")),
        (bystander, inst_b, prin_b, format!("bystander-{bystander}")),
    ] {
        admin
            .execute(
                "INSERT INTO runtime.tenant_entitlements (tenant_id, subscription_tier, max_app_instances, max_entities_per_instance) \
                 VALUES ($1, 'pro', 5, 100)",
                &[&tid],
            )
            .await
            .expect("seed entitlement");
        admin
            .execute(
                "INSERT INTO runtime.app_instances (tenant_id, app_instance_id, app_slug, instance_name) \
                 VALUES ($1, $2, 'ledgerdesk', 'primary')",
                &[&tid, &iid],
            )
            .await
            .expect("seed app_instance");
        admin
            .execute(
                "INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) \
                 VALUES ($1, $2, $3, $4, ARRAY['desk_operator','atelier_author','b3zl_operator']::text[])",
                &[&tid, &iid, &pid, &dn],
            )
            .await
            .expect("seed principal_binding");
    }

    let tok_v = idp.mint_jwt(
        victim,
        inst_v,
        prin_v,
        &["desk_operator", "atelier_author", "b3zl_operator"],
        1,
    );
    let tok_b = idp.mint_jwt(
        bystander,
        inst_b,
        prin_b,
        &["desk_operator", "atelier_author", "b3zl_operator"],
        1,
    );

    // Write PII across desk, atelier, and b3zl for both victim and bystander
    for (label, tok, tid) in [("Victim", &tok_v, victim), ("Bystander", &tok_b, bystander)] {
        let r_desk = http
            .post(format!("{}/v3/commands/desk.create_work_item", gw.public_base_url))
            .bearer_auth(tok)
            .header("idempotency-key", format!("off-desk-{tid}"))
            .json(&json!({"title": format!("{label} Secret Title"), "priority": 1}))
            .send()
            .await
            .expect("desk create");
        assert_eq!(r_desk.status(), reqwest::StatusCode::ACCEPTED);

        let r_atelier = http
            .post(format!("{}/v3/commands/atelier.create_project", gw.public_base_url))
            .bearer_auth(tok)
            .header("idempotency-key", format!("off-atelier-{tid}"))
            .json(&json!({
                "slug": format!("{}_secret_slug", label.to_ascii_lowercase()),
                "title": format!("{label} Secret Project"),
                "target_schema": format!("{}_schema", label.to_ascii_lowercase()),
            }))
            .send()
            .await
            .expect("atelier create");
        assert_eq!(r_atelier.status(), reqwest::StatusCode::ACCEPTED);

        let r_b3zl = http
            .post(format!("{}/v3/commands/b3zl.create_bead", gw.public_base_url))
            .bearer_auth(tok)
            .header("idempotency-key", format!("off-b3zl-{tid}"))
            .json(&json!({
                "label": format!("{label} Secret Bead"),
                "owner": format!("{label} Owner PII"),
            }))
            .send()
            .await
            .expect("b3zl create");
        assert_eq!(r_b3zl.status(), reqwest::StatusCode::ACCEPTED);
    }

    // Verify encrypted envelopes stored in A3 Fact Ledgers (zero plaintext PII!) and active decode works
    let desk_raw: Value = admin
        .query_one(
            "SELECT payload::jsonb FROM desk.work_item_fact WHERE tenant_id = $1 LIMIT 1",
            &[&victim],
        )
        .await
        .expect("read victim desk fact")
        .get(0);
    assert!(
        is_encrypted_envelope(&desk_raw["title"]),
        "desk.work_item_fact.payload.title must be encrypted envelope, got {desk_raw}"
    );
    assert!(!desk_raw.to_string().contains("Victim Secret Title"));

    let active_decoded = PgGatewayBackend::decode_fact_payload_for_tenant(
        &admin,
        &kek,
        TenantId(victim),
        AppInstanceId(inst_v),
        "desk.work_item_fact",
        &desk_raw,
    )
    .await
    .expect("active decode");
    assert_eq!(active_decoded["title"], "Victim Secret Title");

    let b3zl_raw: Value = admin
        .query_one(
            "SELECT payload::jsonb FROM b3zl.bead_fact WHERE tenant_id = $1 LIMIT 1",
            &[&victim],
        )
        .await
        .expect("read victim b3zl fact")
        .get(0);
    assert!(is_encrypted_envelope(&b3zl_raw["label"]));
    assert!(is_encrypted_envelope(&b3zl_raw["owner"]));

    // Negative control: offboard without --confirm-shred must fail closed
    let no_confirm = Command::new(dba_ops_bin())
        .args([
            "tenant",
            "offboard",
            "--dsn",
            &db_dsn,
            "--tenant-id",
            &victim.to_string(),
        ])
        .output()
        .expect("run offboard without confirm");
    assert!(!no_confirm.status.success());
    assert!(
        String::from_utf8_lossy(&no_confirm.stderr).contains("ERR_TENANT_OFFBOARD_CONFIRM_REQUIRED")
    );

    // Execute atomic offboarding
    let off_out = Command::new(dba_ops_bin())
        .args([
            "tenant",
            "offboard",
            "--dsn",
            &db_dsn,
            "--tenant-id",
            &victim.to_string(),
            "--confirm-shred",
        ])
        .output()
        .expect("run tenant offboard");
    assert!(
        off_out.status.success(),
        "tenant offboard failed: stdout={} stderr={}",
        String::from_utf8_lossy(&off_out.stdout),
        String::from_utf8_lossy(&off_out.stderr)
    );
    let cert: Value = serde_json::from_slice(&off_out.stdout).expect("parse OffboardingCertificate");
    assert_eq!(cert["ok"], true);
    assert_eq!(cert["fact_rows_retained"], 3);
    assert!(cert["heads_scrubbed"].as_i64().unwrap_or(0) >= 4);
    assert!(
        cert["outbox_rows_scrubbed"].as_i64().unwrap_or(0) >= 3,
        "expected >= 3 outbox rows scrubbed, got {cert}"
    );
    assert_eq!(cert["shred_proof_sha256"].as_str().unwrap().len(), 64);

    // Verify retained runtime.outbox PII for victim is scrubbed while bystander outbox stays intact
    let victim_outbox_leak: i64 = admin
        .query_one(
            "SELECT count(*) FROM runtime.outbox \
              WHERE tenant_id = $1 \
                AND payload_json::text <> '{\"shredded\": true}'",
            &[&victim],
        )
        .await
        .expect("check victim outbox scrubbed")
        .get(0);
    assert_eq!(
        victim_outbox_leak, 0,
        "victim runtime.outbox payloads must be scrubbed to {{\"shredded\": true}}"
    );
    let bystander_outbox_intact: i64 = admin
        .query_one(
            "SELECT count(*) FROM runtime.outbox \
              WHERE tenant_id = $1 \
                AND payload_json::text LIKE '%Bystander Secret Title%'",
            &[&bystander],
        )
        .await
        .expect("check bystander outbox intact")
        .get(0);
    assert_eq!(
        bystander_outbox_intact, 1,
        "bystander runtime.outbox must remain intact"
    );

    // Re-running offboard must fail with ERR_TENANT_ALREADY_OFFBOARDED
    let dup_out = Command::new(dba_ops_bin())
        .args([
            "tenant",
            "offboard",
            "--dsn",
            &db_dsn,
            "--tenant-id",
            &victim.to_string(),
            "--confirm-shred",
        ])
        .output()
        .expect("run duplicate offboard");
    assert!(!dup_out.status.success());
    assert!(
        String::from_utf8_lossy(&dup_out.stderr).contains("ERR_TENANT_ALREADY_OFFBOARDED")
    );

    // Verify A3 Fact Ledger rows 100% retained AND receipt table is A3 immutable (P0007)
    let fact_count: i64 = admin
        .query_one(
            "SELECT (SELECT count(*) FROM desk.work_item_fact WHERE tenant_id = $1) \
                  + (SELECT count(*) FROM atelier.model_project_fact WHERE tenant_id = $1) \
                  + (SELECT count(*) FROM b3zl.bead_fact WHERE tenant_id = $1)",
            &[&victim],
        )
        .await
        .expect("count retained facts")
        .get(0);
    assert_eq!(fact_count, 3, "100% of A3 Fact Ledger rows must be retained");

    let receipt_del = admin
        .execute(
            "DELETE FROM runtime.tenant_offboarding_receipt WHERE tenant_id = $1",
            &[&victim],
        )
        .await
        .expect_err("DELETE on tenant_offboarding_receipt must raise P0007");
    assert_eq!(receipt_del.code().map(|c| c.code()), Some("P0007"));

    // Verify victim mutable heads scrubbed while bystander heads remain 100% intact (FORCE RLS)
    let victim_title: String = admin
        .query_one("SELECT title FROM desk.work_item WHERE tenant_id = $1", &[&victim])
        .await
        .expect("victim title")
        .get(0);
    assert_eq!(victim_title, "[SHREDDED]");
    let victim_slug: String = admin
        .query_one("SELECT slug FROM atelier.model_project WHERE tenant_id = $1", &[&victim])
        .await
        .expect("victim slug")
        .get(0);
    assert!(victim_slug.starts_with("shredded_"));
    let victim_bead: String = admin
        .query_one("SELECT label FROM b3zl.bead WHERE tenant_id = $1", &[&victim])
        .await
        .expect("victim bead")
        .get(0);
    assert_eq!(victim_bead, "[SHREDDED]");

    let bystander_title: String = admin
        .query_one("SELECT title FROM desk.work_item WHERE tenant_id = $1", &[&bystander])
        .await
        .expect("bystander title")
        .get(0);
    assert_eq!(bystander_title, "Bystander Secret Title");
    let bystander_bead: String = admin
        .query_one("SELECT label FROM b3zl.bead WHERE tenant_id = $1", &[&bystander])
        .await
        .expect("bystander bead")
        .get(0);
    assert_eq!(bystander_bead, "Bystander Secret Bead");

    // Post-shred audit read decodes victim encrypted facts as RedactedPii tombstones
    let post_shred = PgGatewayBackend::decode_fact_payload_for_tenant(
        &admin,
        &kek,
        TenantId(victim),
        AppInstanceId(inst_v),
        "desk.work_item_fact",
        &desk_raw,
    )
    .await
    .expect("post-shred tombstone decode");
    assert_eq!(post_shred["title"]["_redacted"], "RedactedPii");

    // Victim gateway request returns 410 Gone (or 409 Policy Epoch Stale for old token, and 410 for fresh epoch token!)
    let tok_v_epoch2 = idp.mint_jwt(victim, inst_v, prin_v, &["desk_operator"], 2);
    let gone_resp = http
        .post(format!("{}/v3/commands/desk.create_work_item", gw.public_base_url))
        .bearer_auth(&tok_v_epoch2)
        .header("idempotency-key", format!("off-after-{victim}"))
        .json(&json!({"title": "After Offboard", "priority": 1}))
        .send()
        .await
        .expect("post-offboard command");
    assert_eq!(
        gone_resp.status(),
        reqwest::StatusCode::GONE,
        "offboarded tenant must receive HTTP 410 Gone (P0016)"
    );

    // Direct SQL write for offboarded tenant also raises P0016 (Axiom A1)
    let pg_gw = connect(&gw_primary_dsn).await;
    pg_gw.batch_execute("BEGIN;").await.expect("begin direct");
    set_pooled_ctx(&pg_gw, victim, inst_v, prin_v, "desk_operator").await;
    let p0016_err = pg_gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Direct After Offboard', 1::smallint)",
            &[&format!("off-direct-{victim}")],
        )
        .await
        .expect_err("direct SQL after offboard must raise P0016");
    assert_eq!(p0016_err.code().map(|c| c.code()), Some("P0016"));
    pg_gw.batch_execute("ROLLBACK;").await.expect("rb direct");

    // Raw temporal table INSERT for offboarded tenant also raises P0016 via BEFORE INSERT trigger
    let off_res_id = Uuid::now_v7();
    pg_gw
        .batch_execute("BEGIN;")
        .await
        .expect("begin direct temporal offboard");
    set_pooled_ctx(&pg_gw, victim, inst_v, prin_v, "desk_operator").await;
    let p0016_temporal = pg_gw
        .execute(
            "INSERT INTO desk.resource_reservation (tenant_id, app_instance_id, resource_id, valid_during, holder) \
             VALUES ($1, $2, $3, tstzrange('2026-06-01 10:00:00+00', '2026-06-01 12:00:00+00'), 'alice')",
            &[&victim, &inst_v, &off_res_id],
        )
        .await
        .expect_err("raw temporal INSERT after offboard must raise P0016");
    assert_eq!(p0016_temporal.code().map(|c| c.code()), Some("P0016"));
    pg_gw
        .batch_execute("ROLLBACK;")
        .await
        .expect("rb direct temporal offboard");

    // Negative control: tenant with plaintext historical facts must be rejected with ERR_TENANT_PLAINTEXT_FACTS_PRESENT
    let plain_tenant = Uuid::now_v7();
    let plain_inst = Uuid::now_v7();
    let plain_prin = Uuid::now_v7();
    pg_gw
        .batch_execute("BEGIN;")
        .await
        .expect("begin plaintext seed");
    set_pooled_ctx(&pg_gw, plain_tenant, plain_inst, plain_prin, "desk_operator").await;
    pg_gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Unencrypted Historical PII', 1::smallint)",
            &[&format!("off-plain-{plain_tenant}")],
        )
        .await
        .expect("seed plaintext fact row");
    pg_gw
        .batch_execute("COMMIT;")
        .await
        .expect("commit plaintext seed");

    let plain_off = Command::new(dba_ops_bin())
        .args([
            "tenant",
            "offboard",
            "--dsn",
            &db_dsn,
            "--tenant-id",
            &plain_tenant.to_string(),
            "--confirm-shred",
        ])
        .output()
        .expect("run offboard on plaintext tenant");
    assert!(
        !plain_off.status.success(),
        "offboard on plaintext historical facts must fail closed"
    );
    assert!(
        String::from_utf8_lossy(&plain_off.stderr).contains("ERR_TENANT_PLAINTEXT_FACTS_PRESENT"),
        "expected ERR_TENANT_PLAINTEXT_FACTS_PRESENT, got: {}",
        String::from_utf8_lossy(&plain_off.stderr)
    );
    let plain_receipt_cnt: i64 = admin
        .query_one(
            "SELECT count(*) FROM runtime.tenant_offboarding_receipt WHERE tenant_id = $1",
            &[&plain_tenant],
        )
        .await
        .expect("check zero receipt for rejected plaintext tenant")
        .get(0);
    assert_eq!(plain_receipt_cnt, 0);

    // Verify standalone incremental M9.1 kernel migration runs cleanly and idempotently
    let m9_1_migration_sql = include_str!("../../../sql/kernel/migrations/20261223_m9_1_quotas_keys_offboarding.sql");
    admin
        .batch_execute(m9_1_migration_sql)
        .await
        .expect("apply 20261223_m9_1_quotas_keys_offboarding.sql idempotently");

    drop(pg_gw);
    gw.shutdown();
    idp.shutdown();
    drop(admin);
    drop_m9_1_db(&base_dsn, &db_name).await;
}
