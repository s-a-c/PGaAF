#![forbid(unsafe_code)]

use pgaaf_bin_dba_ops::inspect::ERR_OPERATOR_ROLE_REQUIRED;
use pgaaf_bin_dba_ops::partition::{
    ERR_DETACH_DEFAULT_PARTITION, ERR_DETACH_PARTITION_NOT_EXPIRED, ERR_DETACH_TRIGGER_MISSING,
    ERR_MIGRATION_ROLE_REQUIRED, ERR_PARTMAN_SEAM_ABSENT,
};
use pgaaf_conformance::harness::{connect, dsn_for_db, dsn_for_role, sql_dir, workspace_root};
use pgaaf_conformance::{gateway_password, operator_password, primary_dsn, worker_password};
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_decision_atelier::generated::{
    FORMA_IR_SHA256 as ATELIER_IR_SHA256, FORMA_SCHEMA_NAME as ATELIER_SCHEMA_NAME,
};
use pgaaf_decision_b3zl::generated::{
    FORMA_IR_SHA256 as B3ZL_IR_SHA256, FORMA_SCHEMA_NAME as B3ZL_SCHEMA_NAME,
};
use pgaaf_decision_ledgerdesk::generated::{
    FORMA_IR_SHA256 as DESK_IR_SHA256, FORMA_SCHEMA_NAME as DESK_SCHEMA_NAME,
};
use pgaaf_strata::PgWire;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::process::Command;
use uuid::Uuid;

const PARTITION_LOCK_KEY: i64 = 19001079;
const TEMPLATE_DB: &str = "pgaaf_wave7_partition_template";
const WORK_DB: &str = "pgaaf_wave7_partition_work";

fn load_kernel_sql() -> (String, String, String, String, String, String) {
    let dir = sql_dir();
    let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("read 01");
    let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("read 02");
    let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("read 03");
    let s4 = std::fs::read_to_string(dir.join("04_atelier_app.sql")).expect("read 04");
    let s5 = std::fs::read_to_string(dir.join("05_b3zl_app.sql")).expect("read 05");

    let mut hasher = Sha256::new();
    hasher.update(s1.as_bytes());
    hasher.update(s2.as_bytes());
    hasher.update(s3.as_bytes());
    hasher.update(s4.as_bytes());
    hasher.update(s5.as_bytes());
    let checksum = format!("{:x}", hasher.finalize());
    (s1, s2, s3, s4, s5, checksum)
}

async fn ensure_partition_work_db() -> String {
    let admin_dsn = primary_dsn();
    let admin = connect(&admin_dsn).await;
    admin
        .execute("SELECT pg_advisory_lock($1)", &[&PARTITION_LOCK_KEY])
        .await
        .expect("acquire partition advisory lock");

    let (s1, s2, s3, s4, s5, checksum) = load_kernel_sql();

    let template_exists: bool = admin
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_database WHERE datname = $1)",
            &[&TEMPLATE_DB],
        )
        .await
        .expect("check template db")
        .get(0);

    let mut rebuild = !template_exists;
    if template_exists {
        let tmpl_client = connect(&dsn_for_db(&admin_dsn, TEMPLATE_DB)).await;
        let stored: Option<String> = tmpl_client
            .query_opt(
                "SELECT package_sha256 FROM runtime.schema_migrations WHERE schema_name = '_kernel_bundle'",
                &[],
            )
            .await
            .ok()
            .flatten()
            .and_then(|r| r.try_get::<_, PgWire<Sha256Digest>>(0).ok())
            .map(|w| w.0.to_hex());
        if stored.as_deref() != Some(checksum.as_str()) {
            rebuild = true;
        }
        drop(tmpl_client);
    }

    if rebuild {
        let _ = admin
            .batch_execute(&format!(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname IN ('{WORK_DB}', '{TEMPLATE_DB}') AND pid <> pg_backend_pid();"
            ))
            .await;
        let _ = admin
            .batch_execute(&format!("DROP DATABASE IF EXISTS {WORK_DB};"))
            .await;
        let _ = admin
            .batch_execute(&format!(
                "ALTER DATABASE {TEMPLATE_DB} WITH IS_TEMPLATE false;"
            ))
            .await;
        let _ = admin
            .batch_execute(&format!("DROP DATABASE IF EXISTS {TEMPLATE_DB};"))
            .await;

        admin
            .batch_execute(&format!("CREATE DATABASE {TEMPLATE_DB};"))
            .await
            .expect("create partition template db");

        let tmpl = connect(&dsn_for_db(&admin_dsn, TEMPLATE_DB)).await;
        tmpl.execute(
            "SELECT set_config('pgaaf.gateway_password', $1, false), set_config('pgaaf.worker_password', $2, false), set_config('pgaaf.operator_password', $3, false)",
            &[&gateway_password(), &worker_password(), &operator_password()],
        )
        .await
        .expect("set role passwords");
        for (label, sql) in [
            ("01_roles_and_extensions", &s1),
            ("02_runtime_schema", &s2),
            ("03_ledgerdesk_reference", &s3),
            ("04_atelier_app", &s4),
            ("05_b3zl_app", &s5),
        ] {
            tmpl.batch_execute(sql)
                .await
                .unwrap_or_else(|e| panic!("apply {label} failed: {e}"));
        }

        for (sha, schema) in [
            (checksum.as_str(), "_kernel_bundle"),
            (DESK_IR_SHA256, DESK_SCHEMA_NAME),
            (ATELIER_IR_SHA256, ATELIER_SCHEMA_NAME),
            (B3ZL_IR_SHA256, B3ZL_SCHEMA_NAME),
        ] {
            let digest = PgWire(Sha256Digest::from_hex(sha).expect("valid sha256"));
            tmpl.execute(
                "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver, action) \
                 VALUES ($1, $2, '1.0', 'apply'::runtime.migration_action) \
                 ON CONFLICT DO NOTHING",
                &[&digest, &schema],
            )
            .await
            .expect("record schema migration");
        }
        drop(tmpl);

        admin
            .batch_execute(&format!(
                "ALTER DATABASE {TEMPLATE_DB} WITH IS_TEMPLATE true;"
            ))
            .await
            .expect("mark template");
    }

    let _ = admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{WORK_DB}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {WORK_DB};"))
        .await;
    admin
        .batch_execute(&format!("CREATE DATABASE {WORK_DB} TEMPLATE {TEMPLATE_DB};"))
        .await
        .expect("clone work db");

    let _ = admin
        .execute("SELECT pg_advisory_unlock($1)", &[&PARTITION_LOCK_KEY])
        .await;

    dsn_for_db(&admin_dsn, WORK_DB)
}

fn build_dba_ops_bin(bin_name: &str) -> PathBuf {
    let root = workspace_root();
    let status = Command::new("cargo")
        .args(["build", "--package", "pgaaf-bin-dba-ops", "--bin", bin_name])
        .current_dir(&root)
        .status()
        .expect("cargo build dba-ops bin");
    assert!(status.success(), "cargo build --bin {bin_name} failed");
    root.join("target").join("debug").join(bin_name)
}

async fn assert_p0007_under_replica(client: &tokio_postgres::Client, fq_table: &str) {
    client
        .batch_execute("SET session_replication_role = replica;")
        .await
        .expect("set session_replication_role = replica");

    let upd_err = client
        .execute(
            &format!("UPDATE {fq_table} SET event_type = 'tampered'"),
            &[],
        )
        .await
        .expect_err("UPDATE under replica must fail with P0007");
    assert_eq!(
        upd_err.code().map(|c| c.code()),
        Some("P0007"),
        "expected P0007 on UPDATE {fq_table}, got: {upd_err}"
    );

    let del_err = client
        .execute(&format!("DELETE FROM {fq_table}"), &[])
        .await
        .expect_err("DELETE under replica must fail with P0007");
    assert_eq!(
        del_err.code().map(|c| c.code()),
        Some("P0007"),
        "expected P0007 on DELETE {fq_table}, got: {del_err}"
    );

    let trunc_err = client
        .execute(&format!("TRUNCATE TABLE {fq_table}"), &[])
        .await
        .expect_err("TRUNCATE under replica must fail with P0007");
    assert_eq!(
        trunc_err.code().map(|c| c.code()),
        Some("P0007"),
        "expected P0007 on TRUNCATE {fq_table}, got: {trunc_err}"
    );

    client
        .batch_execute("RESET session_replication_role;")
        .await
        .expect("reset session_replication_role");
}

#[tokio::test]
async fn dba_ops_partition_rollover_status_detach_and_negative_controls_core_pg19() {
    let migration_dsn = ensure_partition_work_db().await;
    let dba_ops = build_dba_ops_bin("dba-ops");

    let op_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_direct_operator",
        &operator_password(),
        WORK_DB,
    );
    let gw_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        WORK_DB,
    );

    let admin = connect(&migration_dsn).await;

    // 0. Verify Core PG 19 has zero pg_partman / seam_partman installed
    let has_seam: bool = admin
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_namespace WHERE nspname IN ('partman', 'seam_partman'))",
            &[],
        )
        .await
        .expect("check partman absent")
        .get(0);
    assert!(!has_seam, "Core PG 19 must not have partman or seam_partman");

    // 1. Help strings (Strict STE100)
    let help_out = Command::new(&dba_ops)
        .args(["partition", "--help"])
        .output()
        .expect("run partition --help");
    assert!(help_out.status.success());
    let help_stdout = String::from_utf8_lossy(&help_out.stdout);
    assert!(help_stdout.contains("rollover"));
    assert!(help_stdout.contains("detach"));
    assert!(help_stdout.contains("status"));

    // 2. Also add a monthly partitioned Fact Ledger table in desk to verify monthly bound inference
    admin
        .batch_execute(
            "SET ROLE pgaaf_migration_owner; \
             CREATE TABLE desk.monthly_audit_fact ( \
                 fact_seq bigint GENERATED ALWAYS AS IDENTITY, \
                 occurred_at timestamptz NOT NULL, \
                 PRIMARY KEY (fact_seq, occurred_at) \
             ) PARTITION BY RANGE (occurred_at); \
             SELECT runtime.ensure_ledger_partition( \
                 'desk.monthly_audit_fact'::regclass, \
                 'desk', \
                 'monthly_audit_fact_2026_01', \
                 '2026-01-01 00:00:00+00'::timestamptz, \
                 '2026-02-01 00:00:00+00'::timestamptz \
             ); \
             RESET ROLE;",
        )
        .await
        .expect("create monthly ledger test table");

    // 3. partition rollover (Core PG 19, zero pg_partman)
    let rollover_out = Command::new(&dba_ops)
        .args([
            "partition",
            "rollover",
            "--dsn",
            &migration_dsn,
            "--days-ahead",
            "15",
            "--months-ahead",
            "24",
        ])
        .output()
        .expect("run partition rollover");
    assert!(
        rollover_out.status.success(),
        "partition rollover failed: {}",
        String::from_utf8_lossy(&rollover_out.stderr)
    );
    let rollover_json: Value =
        serde_json::from_slice(&rollover_out.stdout).expect("parse rollover json");
    assert_eq!(rollover_json["command"], "partition rollover");
    assert_eq!(rollover_json["ok"], true);
    let rollover_rows = rollover_json["rows"].as_array().expect("rollover rows");
    assert!(
        rollover_rows
            .iter()
            .any(|r| r["target"] == "runtime.command_idempotency"),
        "expected idempotency partitions in rollover output"
    );
    assert!(
        rollover_rows
            .iter()
            .any(|r| r["target"] == "desk.work_item_fact" && r["interval"] == "yearly"),
        "expected desk.work_item_fact yearly rollover"
    );
    assert!(
        rollover_rows
            .iter()
            .any(|r| r["target"] == "atelier.model_project_fact" && r["interval"] == "yearly"),
        "expected atelier.model_project_fact yearly rollover"
    );
    assert!(
        rollover_rows
            .iter()
            .any(|r| r["target"] == "b3zl.bead_fact" && r["interval"] == "yearly"),
        "expected b3zl.bead_fact yearly rollover"
    );
    assert!(
        rollover_rows
            .iter()
            .any(|r| r["target"] == "desk.monthly_audit_fact" && r["interval"] == "monthly"),
        "expected desk.monthly_audit_fact monthly rollover"
    );

    // 4. partition status under pgaaf_direct_operator (JSON + table)
    let status_json_out = Command::new(&dba_ops)
        .args(["partition", "status", "--dsn", &op_dsn])
        .output()
        .expect("run partition status json");
    assert!(
        status_json_out.status.success(),
        "partition status failed: {}",
        String::from_utf8_lossy(&status_json_out.stderr)
    );
    let status_json: Value =
        serde_json::from_slice(&status_json_out.stdout).expect("parse status json");
    assert_eq!(status_json["command"], "partition status");
    assert_eq!(status_json["ok"], true);
    let status_rows = status_json["rows"].as_array().expect("status rows");
    assert!(
        status_rows.iter().any(|r| r["schema"] == "desk"
            && r["parent_table"] == "work_item_fact"
            && r["partition"] == "work_item_fact_2025"
            && r["a3_triggers_always"] == true),
        "expected desk.work_item_fact_2025 with a3_triggers_always=true"
    );
    assert!(
        status_rows.iter().any(|r| r["state"] == "active"),
        "expected at least one active partition"
    );
    assert!(
        status_rows.iter().any(|r| r["state"] == "upcoming"),
        "expected at least one upcoming partition"
    );
    assert!(
        status_rows.iter().any(|r| r["state"] == "overdue"),
        "expected at least one overdue partition (e.g. 2025)"
    );

    let status_table_out = Command::new(&dba_ops)
        .args([
            "partition",
            "status",
            "--dsn",
            &op_dsn,
            "--schema",
            "desk",
            "--format",
            "table",
        ])
        .output()
        .expect("run partition status table");
    assert!(status_table_out.status.success());
    let status_table_str = String::from_utf8_lossy(&status_table_out.stdout);
    assert!(status_table_str.contains("work_item_fact_2025"));
    assert!(status_table_str.contains("a3_triggers_always"));

    // Negative control: partition status rejects non-direct-operator roles
    let status_bad_role = Command::new(&dba_ops)
        .args(["partition", "status", "--dsn", &gw_dsn])
        .output()
        .expect("run partition status as gateway");
    assert!(!status_bad_role.status.success());
    assert!(
        String::from_utf8_lossy(&status_bad_role.stderr).contains(ERR_OPERATOR_ROLE_REQUIRED),
        "expected {ERR_OPERATOR_ROLE_REQUIRED}, got: {}",
        String::from_utf8_lossy(&status_bad_role.stderr)
    );

    // 5. partition detach concurrently + P0007 under session_replication_role = replica BEFORE and AFTER
    let tenant_id = Uuid::now_v7();
    let app_instance_id = Uuid::now_v7();
    let work_item_public_id = Uuid::now_v7();
    admin
        .execute(
            "INSERT INTO desk.work_item_fact \
                (tenant_id, app_instance_id, work_item_id, work_item_public_id, ledger_seq, event_type, payload, occurred_at) \
             VALUES ($1, $2, 1, $3, 1, 'created', '{}'::jsonb, '2025-06-15 12:00:00+00'::timestamptz)",
            &[&tenant_id, &app_instance_id, &work_item_public_id],
        )
        .await
        .expect("seed 2025 fact row");

    // Verify P0007 BEFORE DETACH PARTITION CONCURRENTLY
    assert_p0007_under_replica(&admin, "desk.work_item_fact_2025").await;

    let detach_out = Command::new(&dba_ops)
        .args([
            "partition",
            "detach",
            "--dsn",
            &migration_dsn,
            "--table",
            "desk.work_item_fact",
            "--partition",
            "work_item_fact_2025",
        ])
        .output()
        .expect("run partition detach");
    assert!(
        detach_out.status.success(),
        "partition detach failed: {}",
        String::from_utf8_lossy(&detach_out.stderr)
    );
    let detach_json: Value =
        serde_json::from_slice(&detach_out.stdout).expect("parse detach json");
    assert_eq!(detach_json["command"], "partition detach");
    assert_eq!(detach_json["ok"], true);
    assert_eq!(detach_json["rows"][0]["mode"], "concurrently");
    assert_eq!(detach_json["rows"][0]["status"], "detached");

    let still_attached: bool = admin
        .query_one(
            "SELECT EXISTS( \
                SELECT 1 \
                FROM pg_inherits i \
                JOIN pg_class c ON c.oid = i.inhrelid \
                JOIN pg_namespace n ON n.oid = c.relnamespace \
                WHERE n.nspname = 'desk' AND c.relname = 'work_item_fact_2025' \
             )",
            &[],
        )
        .await
        .expect("check detached")
        .get(0);
    assert!(!still_attached, "work_item_fact_2025 must be detached");

    // Verify P0007 AFTER DETACH PARTITION CONCURRENTLY
    assert_p0007_under_replica(&admin, "desk.work_item_fact_2025").await;

    // 6. Negative controls: pgaaf_direct_operator rejected on rollover and detach
    let op_rollover = Command::new(&dba_ops)
        .args(["partition", "rollover", "--dsn", &op_dsn])
        .output()
        .expect("run rollover as direct operator");
    assert!(!op_rollover.status.success());
    assert!(
        String::from_utf8_lossy(&op_rollover.stderr).contains(ERR_MIGRATION_ROLE_REQUIRED),
        "expected {ERR_MIGRATION_ROLE_REQUIRED}, got: {}",
        String::from_utf8_lossy(&op_rollover.stderr)
    );

    let op_detach = Command::new(&dba_ops)
        .args([
            "partition",
            "detach",
            "--dsn",
            &op_dsn,
            "--table",
            "desk.work_item_fact",
            "--partition",
            "work_item_fact_2026",
        ])
        .output()
        .expect("run detach as direct operator");
    assert!(!op_detach.status.success());
    assert!(
        String::from_utf8_lossy(&op_detach.stderr).contains(ERR_MIGRATION_ROLE_REQUIRED),
        "expected {ERR_MIGRATION_ROLE_REQUIRED}, got: {}",
        String::from_utf8_lossy(&op_detach.stderr)
    );

    // 7. Negative control: --partman-adapter fails closed on Core PG 19
    let partman_out = Command::new(&dba_ops)
        .args([
            "partition",
            "rollover",
            "--dsn",
            &migration_dsn,
            "--partman-adapter",
        ])
        .output()
        .expect("run rollover --partman-adapter on core");
    assert!(!partman_out.status.success());
    assert!(
        String::from_utf8_lossy(&partman_out.stderr).contains(ERR_PARTMAN_SEAM_ABSENT),
        "expected {ERR_PARTMAN_SEAM_ABSENT}, got: {}",
        String::from_utf8_lossy(&partman_out.stderr)
    );

    // 8. Negative control: detach rejects partition lacking A3 ENABLE ALWAYS triggers
    admin
        .batch_execute(
            "SET ROLE pgaaf_migration_owner; \
             CREATE TABLE desk.work_item_fact_2024 PARTITION OF desk.work_item_fact \
                 FOR VALUES FROM ('2024-01-01 00:00:00+00') TO ('2025-01-01 00:00:00+00'); \
             RESET ROLE;",
        )
        .await
        .expect("create unguarded partition");

    let detach_no_trig = Command::new(&dba_ops)
        .args([
            "partition",
            "detach",
            "--dsn",
            &migration_dsn,
            "--table",
            "desk.work_item_fact",
            "--partition",
            "work_item_fact_2024",
        ])
        .output()
        .expect("detach unguarded partition");
    assert!(!detach_no_trig.status.success());
    assert!(
        String::from_utf8_lossy(&detach_no_trig.stderr).contains(ERR_DETACH_TRIGGER_MISSING),
        "expected {ERR_DETACH_TRIGGER_MISSING}, got: {}",
        String::from_utf8_lossy(&detach_no_trig.stderr)
    );

    // 8b. Negative control: detach rejects active/current (non-expired) partition
    let detach_active = Command::new(&dba_ops)
        .args([
            "partition",
            "detach",
            "--dsn",
            &migration_dsn,
            "--table",
            "desk.work_item_fact",
            "--partition",
            "work_item_fact_2026",
        ])
        .output()
        .expect("detach active partition");
    assert!(!detach_active.status.success());
    assert!(
        String::from_utf8_lossy(&detach_active.stderr).contains(ERR_DETACH_PARTITION_NOT_EXPIRED),
        "expected {ERR_DETACH_PARTITION_NOT_EXPIRED}, got: {}",
        String::from_utf8_lossy(&detach_active.stderr)
    );

    // 9. Negative control: detach rejects parent with a DEFAULT partition
    admin
        .batch_execute(
            "SET ROLE pgaaf_migration_owner; \
             CREATE TABLE desk.monthly_audit_fact_default PARTITION OF desk.monthly_audit_fact DEFAULT; \
             RESET ROLE;",
        )
        .await
        .expect("create DEFAULT partition");

    let detach_with_default = Command::new(&dba_ops)
        .args([
            "partition",
            "detach",
            "--dsn",
            &migration_dsn,
            "--table",
            "desk.monthly_audit_fact",
            "--partition",
            "monthly_audit_fact_2026_01",
        ])
        .output()
        .expect("detach with DEFAULT partition");
    assert!(!detach_with_default.status.success());
    assert!(
        String::from_utf8_lossy(&detach_with_default.stderr).contains(ERR_DETACH_DEFAULT_PARTITION),
        "expected {ERR_DETACH_DEFAULT_PARTITION}, got: {}",
        String::from_utf8_lossy(&detach_with_default.stderr)
    );

    // 10. Backward-compatible alias: idempotency ensure-partitions
    let legacy_out = Command::new(&dba_ops)
        .args([
            "idempotency",
            "ensure-partitions",
            "--dsn",
            &migration_dsn,
            "--days-ahead",
            "16",
        ])
        .output()
        .expect("run legacy idempotency ensure-partitions");
    assert!(
        legacy_out.status.success(),
        "idempotency ensure-partitions failed: {}",
        String::from_utf8_lossy(&legacy_out.stderr)
    );
    let legacy_stdout = String::from_utf8_lossy(&legacy_out.stdout);
    assert!(
        legacy_stdout.contains("provisioned 17 UTC day partition(s) (0..=16)"),
        "unexpected legacy stdout: {legacy_stdout}"
    );
}

#[tokio::test]
#[ignore = "opt-in Gate 5 seam_partman verification (run with --ignored against PGAAF_SEAMS_DSN)"]
async fn dba_ops_partition_rollover_partman_adapter_succeeds_with_seam_partman() {
    let base_dsn = std::env::var("PGAAF_SEAMS_DSN")
        .unwrap_or_else(|_| "postgres://postgres:pgaaf_test_pw@127.0.0.1:55434/postgres".to_string());
    let seams_db = "pgaaf_wave7_partman_adapter_verify";
    let admin = connect(&base_dsn).await;

    let _ = admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{seams_db}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {seams_db};"))
        .await;
    admin
        .batch_execute(&format!("CREATE DATABASE {seams_db};"))
        .await
        .expect("create seams verify db");

    let db_dsn = dsn_for_db(&base_dsn, seams_db);
    let db_admin = connect(&db_dsn).await;
    db_admin
        .execute(
            "SELECT set_config('pgaaf.gateway_password', $1, false), \
                    set_config('pgaaf.worker_password', $2, false), \
                    set_config('pgaaf.operator_password', $3, false)",
            &[&gateway_password(), &worker_password(), &operator_password()],
        )
        .await
        .expect("set role passwords");

    let root = workspace_root();
    for rel in [
        "sql/kernel/01_roles_and_extensions.sql",
        "sql/kernel/02_runtime_schema.sql",
        "sql/kernel/03_ledgerdesk_reference.sql",
        "sql/kernel/04_atelier_app.sql",
        "sql/kernel/05_b3zl_app.sql",
        "sql/seams/04_pg_partman_a3_seam.sql",
    ] {
        let sql = std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("read {rel}: {e}"));
        db_admin
            .batch_execute(&sql)
            .await
            .unwrap_or_else(|e| panic!("apply {rel} failed: {e}"));
    }

    let dba_ops = build_dba_ops_bin("dba-ops");
    let out = Command::new(&dba_ops)
        .args([
            "partition",
            "rollover",
            "--dsn",
            &db_dsn,
            "--days-ahead",
            "7",
            "--months-ahead",
            "2",
            "--partman-adapter",
        ])
        .output()
        .expect("run rollover --partman-adapter on seams db");
    assert!(
        out.status.success(),
        "rollover --partman-adapter failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: Value = serde_json::from_slice(&out.stdout).expect("parse partman json");
    assert_eq!(json["command"], "partition rollover");
    assert_eq!(json["ok"], true);
    let rows = json["rows"].as_array().expect("rows");
    assert!(
        rows.iter()
            .any(|r| r["target"] == "seam_partman.audit_fact"
                && r["action"] == "partman_maintenance"),
        "expected seam_partman.audit_fact partman_maintenance row"
    );
}
