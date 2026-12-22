#![forbid(unsafe_code)]

use pgaaf_bin_dba_ops::inspect::{
    ERR_OPERATOR_MTLS_REQUIRED, ERR_OPERATOR_ROLE_REQUIRED, verify_direct_operator_preflight,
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

const INSPECT_LOCK_KEY: i64 = 19001078;
const TEMPLATE_DB: &str = "pgaaf_wave7_inspect_template";
const WORK_DB: &str = "pgaaf_wave7_inspect_work";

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

async fn ensure_inspect_work_db() -> String {
    let admin_dsn = primary_dsn();
    let admin = connect(&admin_dsn).await;
    admin
        .execute("SELECT pg_advisory_lock($1)", &[&INSPECT_LOCK_KEY])
        .await
        .expect("acquire inspect advisory lock");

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
            .expect("create inspect template db");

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
        .execute("SELECT pg_advisory_unlock($1)", &[&INSPECT_LOCK_KEY])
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

#[tokio::test]
async fn dba_ops_inspect_statements_bloat_integrity_live_pg19_and_negative_controls() {
    let work_dsn = ensure_inspect_work_db().await;
    let dba_ops = build_dba_ops_bin("dba-ops");
    let legacy_bin = build_dba_ops_bin("pgaaf-bin-dba-ops");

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
    let worker_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_outbox_worker",
        &worker_password(),
        WORK_DB,
    );

    // 1. Help strings (Strict STE100)
    let help_out = Command::new(&dba_ops)
        .args(["inspect", "--help"])
        .output()
        .expect("run inspect --help");
    assert!(help_out.status.success());
    let help_stdout = String::from_utf8_lossy(&help_out.stdout);
    assert!(help_stdout.contains("pg_stat_statements"));
    assert!(help_stdout.contains("pgstattuple_approx"));
    assert!(help_stdout.contains("bt_index_check"));

    // 2. inspect statements (JSON default + table + legacy binary name)
    let stmts_json_out = Command::new(&dba_ops)
        .args([
            "inspect",
            "statements",
            "--dsn",
            &op_dsn,
            "--limit",
            "10",
            "--min-calls",
            "1",
            "--lock-timeout",
            "4000",
            "--statement-timeout",
            "20000",
        ])
        .output()
        .expect("run inspect statements json");
    assert!(
        stmts_json_out.status.success(),
        "inspect statements failed: {}",
        String::from_utf8_lossy(&stmts_json_out.stderr)
    );
    let stmts_val: Value =
        serde_json::from_slice(&stmts_json_out.stdout).expect("parse statements json");
    assert_eq!(stmts_val["command"], "inspect statements");
    assert_eq!(stmts_val["ok"], true);
    let stmts_rows = stmts_val["rows"].as_array().expect("rows array");
    assert!(
        !stmts_rows.is_empty(),
        "pg_stat_statements must return at least 1 row"
    );
    assert!(stmts_rows.len() <= 10);
    // Verify descending total_exec_time_ms ordering
    let exec_times: Vec<f64> = stmts_rows
        .iter()
        .map(|r| r["total_exec_time_ms"].as_f64().expect("total_exec_time_ms"))
        .collect();
    for pair in exec_times.windows(2) {
        assert!(
            pair[0] >= pair[1],
            "statements must be sorted by total_exec_time DESC: {exec_times:?}"
        );
    }

    let stmts_table_out = Command::new(&dba_ops)
        .args([
            "inspect",
            "statements",
            "--dsn",
            &op_dsn,
            "--limit",
            "3",
            "--format",
            "table",
        ])
        .output()
        .expect("run inspect statements table");
    assert!(stmts_table_out.status.success());
    let stmts_table = String::from_utf8_lossy(&stmts_table_out.stdout);
    assert!(stmts_table.contains("queryid"));
    assert!(stmts_table.contains("total_exec_ms"));

    // Backward-compatible pgaaf-bin-dba-ops binary name works identically
    let legacy_out = Command::new(&legacy_bin)
        .args(["inspect", "statements", "--dsn", &op_dsn, "--limit", "2"])
        .output()
        .expect("run pgaaf-bin-dba-ops inspect statements");
    assert!(legacy_out.status.success());
    let legacy_val: Value = serde_json::from_slice(&legacy_out.stdout).expect("legacy json");
    assert_eq!(legacy_val["command"], "inspect statements");
    assert_eq!(legacy_val["ok"], true);

    // 3. inspect bloat (default approx across all 3 app schemas, --exact on desk, and table)
    let bloat_json_out = Command::new(&dba_ops)
        .args(["inspect", "bloat", "--dsn", &op_dsn])
        .output()
        .expect("run inspect bloat json");
    assert!(
        bloat_json_out.status.success(),
        "inspect bloat failed: {}",
        String::from_utf8_lossy(&bloat_json_out.stderr)
    );
    let bloat_val: Value = serde_json::from_slice(&bloat_json_out.stdout).expect("bloat json");
    assert_eq!(bloat_val["command"], "inspect bloat");
    assert_eq!(bloat_val["ok"], true);
    let bloat_rows = bloat_val["rows"].as_array().expect("bloat rows");
    assert!(!bloat_rows.is_empty());
    let schemas_seen: std::collections::BTreeSet<&str> = bloat_rows
        .iter()
        .filter_map(|r| r["schema"].as_str())
        .collect();
    assert!(
        schemas_seen.contains("desk")
            && schemas_seen.contains("atelier")
            && schemas_seen.contains("b3zl"),
        "expected desk, atelier, and b3zl in bloat output, got {schemas_seen:?}"
    );
    assert!(bloat_rows.iter().all(|r| r["exact"] == false));
    assert!(
        bloat_rows
            .iter()
            .all(|r| r["repack_candidate"].is_boolean())
    );

    let bloat_exact_out = Command::new(&dba_ops)
        .args([
            "inspect",
            "bloat",
            "--dsn",
            &op_dsn,
            "--schema",
            "desk",
            "--min-dead-pct",
            "0",
            "--exact",
        ])
        .output()
        .expect("run inspect bloat exact");
    assert!(bloat_exact_out.status.success());
    let bloat_exact_val: Value =
        serde_json::from_slice(&bloat_exact_out.stdout).expect("bloat exact json");
    let exact_rows = bloat_exact_val["rows"].as_array().expect("exact rows");
    assert!(!exact_rows.is_empty());
    assert!(exact_rows.iter().all(|r| r["schema"] == "desk"));
    assert!(exact_rows.iter().all(|r| r["exact"] == true));
    assert!(exact_rows.iter().all(|r| r["repack_candidate"] == true));

    let bloat_table_out = Command::new(&dba_ops)
        .args([
            "inspect",
            "bloat",
            "--dsn",
            &op_dsn,
            "--schema",
            "desk",
            "--format",
            "table",
        ])
        .output()
        .expect("run inspect bloat table");
    assert!(bloat_table_out.status.success());
    assert!(String::from_utf8_lossy(&bloat_table_out.stdout).contains("repack_candidate"));

    // 4. inspect integrity (default bt_index_check across all 3 app schemas + --parent-check --heapallindexed + table)
    let int_json_out = Command::new(&dba_ops)
        .args(["inspect", "integrity", "--dsn", &op_dsn])
        .output()
        .expect("run inspect integrity json");
    assert_eq!(
        int_json_out.status.code(),
        Some(0),
        "inspect integrity failed: {}",
        String::from_utf8_lossy(&int_json_out.stderr)
    );
    let int_val: Value = serde_json::from_slice(&int_json_out.stdout).expect("integrity json");
    assert_eq!(int_val["command"], "inspect integrity");
    assert_eq!(int_val["ok"], true);
    let int_rows = int_val["rows"].as_array().expect("integrity rows");
    assert!(!int_rows.is_empty());
    let int_schemas: std::collections::BTreeSet<&str> = int_rows
        .iter()
        .filter_map(|r| r["schema"].as_str())
        .collect();
    assert!(
        int_schemas.contains("desk")
            && int_schemas.contains("atelier")
            && int_schemas.contains("b3zl"),
        "expected desk, atelier, and b3zl indexes in integrity output, got {int_schemas:?}"
    );
    assert!(
        int_rows
            .iter()
            .all(|r| r["check_mode"] == "bt_index_check" && r["status"] == "ok")
    );

    let int_parent_out = Command::new(&dba_ops)
        .args([
            "inspect",
            "integrity",
            "--dsn",
            &op_dsn,
            "--schema",
            "desk",
            "--heapallindexed",
            "--parent-check",
            "--format",
            "table",
        ])
        .output()
        .expect("run inspect integrity parent-check table");
    assert_eq!(int_parent_out.status.code(), Some(0));
    let int_table = String::from_utf8_lossy(&int_parent_out.stdout);
    assert!(int_table.contains("bt_index_parent_check"));
    assert!(int_table.contains("work_item_pkey"));

    // 5. Negative controls: pgaaf_gateway_role, pgaaf_outbox_worker, and superuser must fail closed
    for (role_label, bad_dsn) in [
        ("pgaaf_gateway_role", &gw_dsn),
        ("pgaaf_outbox_worker", &worker_dsn),
        ("postgres", &work_dsn),
    ] {
        let out = Command::new(&dba_ops)
            .args(["inspect", "statements", "--dsn", bad_dsn])
            .output()
            .expect("run negative control");
        assert_eq!(
            out.status.code(),
            Some(1),
            "role {role_label} must exit 1"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(ERR_OPERATOR_ROLE_REQUIRED),
            "role {role_label} stderr must contain {ERR_OPERATOR_ROLE_REQUIRED}, got: {stderr}"
        );
        assert!(
            stderr.contains(&format!("Session role '{role_label}'")),
            "role {role_label} stderr must name session_user, got: {stderr}"
        );
    }

    // 6. Negative control: superuser executing `SET ROLE pgaaf_direct_operator` must STILL fail closed
    //    because session_user ('postgres') != 'pgaaf_direct_operator' (prevents SET ROLE spoofing).
    let su_client = connect(&work_dsn).await;
    su_client
        .batch_execute("SET ROLE pgaaf_direct_operator;")
        .await
        .expect("superuser SET ROLE pgaaf_direct_operator");
    let spoof_err = verify_direct_operator_preflight(&work_dsn, &su_client)
        .await
        .expect_err("SET ROLE spoofing must fail closed");
    assert_eq!(spoof_err.code, ERR_OPERATOR_ROLE_REQUIRED);
    assert_eq!(
        spoof_err.message,
        "Session role 'postgres' or current role 'pgaaf_direct_operator' is not 'pgaaf_direct_operator'. Connect as pgaaf_direct_operator and retry."
    );

    // 7. Negative control: non-loopback DSN without mTLS must fail closed pre-connect
    let mtls_out = Command::new(&dba_ops)
        .args([
            "inspect",
            "statements",
            "--dsn",
            "postgres://pgaaf_direct_operator:pw@db.prod.internal:5432/pgaaf",
        ])
        .output()
        .expect("run non-loopback mTLS negative control");
    assert_eq!(mtls_out.status.code(), Some(1));
    let mtls_stderr = String::from_utf8_lossy(&mtls_out.stderr);
    assert!(
        mtls_stderr.contains(ERR_OPERATOR_MTLS_REQUIRED),
        "expected {ERR_OPERATOR_MTLS_REQUIRED}, got: {mtls_stderr}"
    );
    assert!(
        mtls_stderr.contains("Non-loopback operator connections require sslmode=verify-full and client certificates."),
        "unexpected mTLS error: {mtls_stderr}"
    );
}
