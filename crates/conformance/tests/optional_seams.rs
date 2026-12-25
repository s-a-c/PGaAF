#![forbid(unsafe_code)]

use pgaaf_conformance::{gateway_password, operator_password, worker_password};
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

const SEAMS_DB: &str = "pgaaf_seams_verify";
const ERR_PARTMAN_SEAM_ABSENT: &str = "ERR_PARTMAN_SEAM_ABSENT";
const AUDIT_PII_SENTINEL: &str = "SECRET_PII_SENTINEL_9981";
const EXPLAIN_PII_SENTINEL: &str = "AUTO_EXPLAIN_SECRET_7742";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn dba_ops_bin() -> PathBuf {
    let bin = workspace_root().join("target").join("debug").join("dba-ops");
    assert!(
        bin.is_file(),
        "dba-ops binary missing at {} (build pgaaf-bin-dba-ops first)",
        bin.display()
    );
    bin
}

fn run_dba_ops(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(dba_ops_bin())
        .args(args)
        .output()
        .expect("invoke dba-ops");
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    (code, stdout, stderr)
}

fn seams_dsn() -> String {
    std::env::var("PGAAF_SEAMS_DSN")
        .unwrap_or_else(|_| "postgres://postgres:pgaaf_test_pw@127.0.0.1:55434/postgres".to_string())
}

fn dsn_for_db(base_dsn: &str, db: &str) -> String {
    let idx = base_dsn.rfind('/').expect("dsn must contain /db");
    format!("{}/{db}", &base_dsn[..idx])
}

fn dsn_for_role(base_dsn: &str, role: &str, password: &str, db: &str) -> String {
    let without_scheme = base_dsn
        .strip_prefix("postgres://")
        .or_else(|| base_dsn.strip_prefix("postgresql://"))
        .expect("postgres:// scheme");
    let at_idx = without_scheme.find('@').expect("user:pass@host");
    let host_and_db = &without_scheme[at_idx + 1..];
    let slash_idx = host_and_db.rfind('/').expect("host/db");
    let host_port = &host_and_db[..slash_idx];
    format!("postgres://{role}:{password}@{host_port}/{db}")
}

async fn connect(dsn: &str) -> Client {
    let (client, connection) = tokio_postgres::connect(dsn, NoTls)
        .await
        .unwrap_or_else(|e| panic!("connect to {dsn} failed: {e}"));
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
}

async fn set_pooled_ctx(client: &Client, tenant: Uuid, instance: Uuid, principal: Uuid) {
    client
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'desk_operator', true)",
            &[&tenant.to_string(), &instance.to_string(), &principal.to_string()],
        )
        .await
        .expect("set pooled session context");
}

async fn setup_seams_db(admin: &Client, base_dsn: &str) -> Client {
    let _ = admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{SEAMS_DB}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {SEAMS_DB};"))
        .await;
    admin
        .batch_execute(&format!("CREATE DATABASE {SEAMS_DB};"))
        .await
        .expect("create seams db");

    let db_admin = connect(&dsn_for_db(base_dsn, SEAMS_DB)).await;
    db_admin
        .execute(
            "SELECT set_config('pgaaf.gateway_password', $1, false), \
                    set_config('pgaaf.worker_password', $2, false), \
                    set_config('pgaaf.operator_password', $3, false)",
            &[&gateway_password(), &worker_password(), &operator_password()],
        )
        .await
        .expect("configure role passwords");

    let root = workspace_root();
    for rel in [
        "sql/kernel/01_roles_and_extensions.sql",
        "sql/kernel/02_runtime_schema.sql",
        "sql/kernel/03_ledgerdesk_reference.sql",
        "sql/kernel/05_b3zl_app.sql",
        "sql/seams/01_contrib_optin.sql",
        "sql/seams/02_pgaudit_seam.sql",
        "sql/seams/03_pgvector_rls_seam.sql",
        "sql/seams/04_pg_partman_a3_seam.sql",
        "sql/seams/05_b3zl_vector_seam.sql",
    ] {
        let sql = std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("read {rel}: {e}"));
        db_admin
            .batch_execute(&sql)
            .await
            .unwrap_or_else(|e| panic!("apply {rel}: {e:?}"));
    }
    db_admin
}

async fn verify_preloads_extensions_and_plpgsql_check(db_admin: &Client) {
    let preloaded: String = db_admin
        .query_one("SHOW shared_preload_libraries", &[])
        .await
        .expect("show shared_preload_libraries")
        .get(0);
    assert!(
        preloaded.contains("pgaudit") && preloaded.contains("auto_explain"),
        "expected pgaudit and auto_explain in shared_preload_libraries, got: {preloaded}"
    );
    assert!(
        !preloaded.contains("pg_partman_bgw"),
        "pg_partman_bgw must stay excluded per ADR-073, got: {preloaded}"
    );

    let ext_names: Vec<String> = db_admin
        .query(
            "SELECT extname FROM pg_catalog.pg_extension
             WHERE extname IN ('pgcrypto', 'ltree', 'pgaudit', 'vector', 'pg_partman')
             ORDER BY extname",
            &[],
        )
        .await
        .expect("query seam extensions")
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(
        ext_names,
        vec!["ltree", "pg_partman", "pgaudit", "pgcrypto", "vector"],
        "all 5 SQL Wave 1 seam extensions must be installed"
    );

    let checks = [
        "SELECT message FROM public.plpgsql_check_function_tb('seam_vector.search_similar(public.vector, integer, text)'::regprocedure)",
        "SELECT message FROM public.plpgsql_check_function_tb('seam_vector.search_similar_beads(public.vector, integer, text)'::regprocedure)",
        "SELECT message FROM public.plpgsql_check_function_tb('seam_partman.forbid_fact_mutation()'::regprocedure, 'seam_partman.audit_fact'::regclass)",
        "SELECT message FROM public.plpgsql_check_function_tb('seam_partman.enforce_leaf_immutability_triggers()'::regprocedure)",
    ];
    for sql in checks {
        let issues: Vec<String> = db_admin
            .query(sql, &[])
            .await
            .unwrap_or_else(|e| panic!("plpgsql_check failed for {sql}: {e:?}"))
            .into_iter()
            .map(|r| r.get(0))
            .collect();
        assert!(
            issues.is_empty(),
            "plpgsql_check reported issues for {sql}: {issues:?}"
        );
    }
}

async fn verify_pgvector_wrapper_metadata(db_admin: &Client) {
    let rows = db_admin
        .query(
            "SELECT p.proname, p.prosecdef, pg_catalog.pg_get_userbyid(p.proowner), p.proconfig
             FROM pg_catalog.pg_proc p
             JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
             WHERE n.nspname = 'seam_vector'
               AND p.proname IN ('search_similar', 'search_similar_beads')
             ORDER BY p.proname",
            &[],
        )
        .await
        .expect("query seam_vector wrapper metadata");
    assert_eq!(rows.len(), 2, "expected 2 seam_vector wrapper functions");
    for row in rows {
        let name: String = row.get(0);
        let prosecdef: bool = row.get(1);
        let owner: String = row.get(2);
        let proconfig: Option<Vec<String>> = row.get(3);
        assert!(!prosecdef, "{name} must be SECURITY INVOKER");
        assert_eq!(owner, "pgaaf_migration_owner", "{name} owner mismatch");
        let cfg = proconfig.unwrap_or_default();
        assert!(
            cfg.iter().any(|c| c == "search_path=pg_catalog, pg_temp"),
            "{name} must pin search_path=pg_catalog, pg_temp, got {cfg:?}"
        );
    }
}

async fn verify_pgvector_rls_overfiltering(
    db_admin: &Client,
    gw: &Client,
    tenant_a: Uuid,
    tenant_b: Uuid,
    inst: Uuid,
    principal: Uuid,
) -> Uuid {
    verify_pgvector_wrapper_metadata(db_admin).await;

    // Seed 250 Tenant A decoy vectors very close to [1,0,0] and 5 Tenant B target vectors farther away.
    gw.batch_execute("BEGIN;").await.expect("begin decoy seed");
    set_pooled_ctx(gw, tenant_a, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_vector.document_embedding (tenant_id, app_instance_id, title, embedding)
         SELECT $1, $2, 'decoy-' || g,
                ('[' || (1.0 - g * 0.0001)::text || ',' || (g * 0.0001)::text || ',0]')::public.vector
         FROM pg_catalog.generate_series(1, 250) AS g",
        &[&tenant_a, &inst],
    )
    .await
    .expect("insert 250 tenant A decoys");
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit decoy seed");

    gw.batch_execute("BEGIN;").await.expect("begin target seed");
    set_pooled_ctx(gw, tenant_b, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_vector.document_embedding (tenant_id, app_instance_id, title, embedding)
         SELECT $1, $2, 'target-' || g,
                ('[' || (0.2 + g * 0.05)::text || ',0.8,' || (g * 0.01)::text || ']')::public.vector
         FROM pg_catalog.generate_series(1, 5) AS g",
        &[&tenant_b, &inst],
    )
    .await
    .expect("insert 5 tenant B targets");
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit target seed");

    // Analyze so planner uses HNSW index when seqscan is disabled.
    db_admin
        .batch_execute("ANALYZE seam_vector.document_embedding;")
        .await
        .expect("analyze document_embedding");

    // Positive control: direct HNSW query with iterative_scan='off' starves below 5 rows under FORCE RLS.
    gw.batch_execute("BEGIN;").await.expect("begin starvation proof");
    set_pooled_ctx(gw, tenant_b, inst, principal).await;
    gw.batch_execute(
        "SET LOCAL hnsw.iterative_scan = 'off';
         SET LOCAL hnsw.ef_search = 10;
         SET LOCAL enable_seqscan = off;",
    )
    .await
    .expect("disable iterative scan");
    let starved_hits = gw
        .query(
            "SELECT title FROM seam_vector.document_embedding
             ORDER BY embedding OPERATOR(public.<->) '[1,0,0]'::public.vector
             LIMIT 5",
            &[],
        )
        .await
        .expect("starved HNSW query");
    assert!(
        starved_hits.len() < 5,
        "positive control failed: expected RLS overfiltering starvation (< 5 rows), got {}",
        starved_hits.len()
    );
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("rollback starvation proof");

    // Invalid or NULL scan mode must fail with SQLSTATE 22023 (no 3VL bypass to reset iterative_scan).
    gw.batch_execute("BEGIN;").await.expect("begin mode test");
    set_pooled_ctx(gw, tenant_b, inst, principal).await;
    for sql in [
        "SELECT * FROM seam_vector.search_similar('[1,0,0]'::public.vector, 5, 'invalid_mode')",
        "SELECT * FROM seam_vector.search_similar('[1,0,0]'::public.vector, 5, NULL::text)",
        "SELECT * FROM seam_vector.search_similar_beads('[1,0,0]'::public.vector, 5, NULL::text)",
    ] {
        gw.batch_execute("SAVEPOINT sp_mode;").await.expect("sp_mode");
        let err = gw
            .query(sql, &[])
            .await
            .expect_err(&format!("expected 22023 for {sql}"));
        assert_eq!(err.code().map(|c| c.code()), Some("22023"), "for {sql}");
        gw.batch_execute("ROLLBACK TO SAVEPOINT sp_mode;").await.expect("rollback sp_mode");
    }
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("rollback mode test");

    // Both relaxed_order and strict_order must recover all 5 Tenant B targets via HNSW iterative scan
    // with zero Tenant A leaks (disable seqscan so the 255-row table cannot bypass HNSW).
    for mode in ["relaxed_order", "strict_order"] {
        gw.batch_execute("BEGIN;").await.expect("begin recall tx");
        set_pooled_ctx(gw, tenant_b, inst, principal).await;
        gw.batch_execute("SET LOCAL enable_seqscan = off;")
            .await
            .expect("disable seqscan for HNSW recall verification");
        let rows = gw
            .query(
                "SELECT title FROM seam_vector.search_similar('[1,0,0]'::public.vector, 5, $1)",
                &[&mode],
            )
            .await
            .unwrap_or_else(|e| panic!("search_similar({mode}) failed: {e}"));
        let titles: Vec<String> = rows.into_iter().map(|r| r.get(0)).collect();
        assert_eq!(titles.len(), 5, "{mode} must recover all 5 Tenant B rows");
        assert!(
            titles.iter().all(|t| t.starts_with("target-")),
            "{mode} leaked cross-tenant rows: {titles:?}"
        );
        let plan: Value = gw
            .query_one(
                "EXPLAIN (FORMAT JSON)
                 SELECT d.public_id, d.title, (d.embedding OPERATOR(public.<->) '[1,0,0]'::public.vector)::double precision
                 FROM seam_vector.document_embedding d
                 ORDER BY d.embedding OPERATOR(public.<->) '[1,0,0]'::public.vector
                 LIMIT 5",
                &[],
            )
            .await
            .expect("explain HNSW recall query")
            .get(0);
        let plan_text = plan.to_string();
        assert!(
            plan_text.contains("document_embedding_hnsw_idx"),
            "{mode} must execute via document_embedding_hnsw_idx, got: {plan_text}"
        );
        gw.batch_execute("ROLLBACK; RESET ALL;")
            .await
            .expect("rollback recall tx");
    }

    // Wave 6 B3ZL pgvector wrapper under FORCE RLS + commit bead for Gate 5 persistence check.
    gw.batch_execute("BEGIN;").await.expect("begin b3zl vector tx");
    set_pooled_ctx(gw, tenant_a, inst, principal).await;
    let bead_a: Uuid = gw
        .query_one(
            "SELECT (b3zl.create_bead('seam-vec-bead-a', 'Semantic lattice node', 'alice')).public_id",
            &[],
        )
        .await
        .expect("create tenant A bead")
        .get(0);
    gw.execute(
        "INSERT INTO seam_vector.b3zl_bead_embedding (tenant_id, app_instance_id, bead_public_id, embedding)
         VALUES ($1, $2, $3, '[0.9,0.1,0.0]'::public.vector)",
        &[&tenant_a, &inst, &bead_a],
    )
    .await
    .expect("insert tenant A bead embedding");
    let b3zl_a = gw
        .query(
            "SELECT bead_id, label::text FROM seam_vector.search_similar_beads('[1,0,0]'::public.vector, 5, 'strict_order')",
            &[],
        )
        .await
        .expect("search_similar_beads as tenant A");
    assert_eq!(b3zl_a.len(), 1);
    assert_eq!(b3zl_a[0].get::<_, Uuid>(0), bead_a);

    set_pooled_ctx(gw, tenant_b, inst, principal).await;
    let b3zl_b = gw
        .query(
            "SELECT bead_id FROM seam_vector.search_similar_beads('[1,0,0]'::public.vector, 5)",
            &[],
        )
        .await
        .expect("search_similar_beads as tenant B");
    assert_eq!(b3zl_b.len(), 0);
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit b3zl bead");
    bead_a
}

async fn assert_a3_p0007_replica(db_admin: &Client, leaf_fq: &str) {
    db_admin
        .batch_execute("BEGIN; SET LOCAL session_replication_role = replica;")
        .await
        .expect("begin replica tx");
    for (op, sql) in [
        ("UPDATE", format!("UPDATE {leaf_fq} SET payload_hash = payload_hash")),
        ("DELETE", format!("DELETE FROM {leaf_fq}")),
        ("TRUNCATE", format!("TRUNCATE TABLE {leaf_fq}")),
    ] {
        db_admin.batch_execute("SAVEPOINT sp_a3;").await.expect("sp_a3");
        let err = db_admin
            .execute(&sql, &[])
            .await
            .expect_err(&format!("{op} on {leaf_fq} under replica must hit P0007"));
        assert_eq!(
            err.code().map(|c| c.code()),
            Some("P0007"),
            "expected P0007 on {op} {leaf_fq}, got: {err}"
        );
        db_admin
            .batch_execute("ROLLBACK TO SAVEPOINT sp_a3;")
            .await
            .expect("rollback sp_a3");
    }
    db_admin.batch_execute("ROLLBACK;").await.expect("rollback replica tx");
}

fn parse_status_rows(stdout: &str) -> Vec<Value> {
    let parsed: Value = serde_json::from_str(stdout).expect("status JSON envelope");
    assert_eq!(parsed["ok"], Value::Bool(true), "status ok must be true: {stdout}");
    parsed["rows"].as_array().expect("rows array").clone()
}

async fn verify_pg_partman_a3_and_dba_ops(
    db_admin: &Client,
    gw: &Client,
    migration_dsn: &str,
    operator_dsn: &str,
    tenant_a: Uuid,
    inst: Uuid,
    principal: Uuid,
) {
    // 1. Zero DEFAULT partition and explicit template table registered.
    let has_default: bool = db_admin
        .query_one(
            "SELECT EXISTS(
                 SELECT 1 FROM pg_catalog.pg_inherits i
                 JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid
                 WHERE i.inhparent = 'seam_partman.audit_fact'::regclass
                   AND pg_catalog.pg_get_expr(c.relpartbound, c.oid) = 'DEFAULT'
             )",
            &[],
        )
        .await
        .expect("check DEFAULT partition")
        .get(0);
    assert!(!has_default, "seam_partman.audit_fact must have zero DEFAULT partition");

    let tmpl: String = db_admin
        .query_one(
            "SELECT template_table FROM partman.part_config WHERE parent_table = 'seam_partman.audit_fact'",
            &[],
        )
        .await
        .expect("query template_table")
        .get(0);
    assert_eq!(tmpl, "seam_partman.audit_fact_template");

    // 2. Seed a current-month fact so pg_partman sees active data, verify 42501 for gateway +
    // P0007 under replica, then raise premake to 4 and run `dba-ops partition rollover --partman-adapter`.
    gw.batch_execute("BEGIN;").await.expect("begin partman tx");
    set_pooled_ctx(gw, tenant_a, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_partman.audit_fact (tenant_id, app_instance_id, recorded_at, payload_hash)
         VALUES ($1, $2, now(), public.digest('fact-1', 'sha256'))",
        &[&tenant_a, &inst],
    )
    .await
    .expect("insert into pg_partman managed A3 ledger");
    for (op, sql) in [
        ("UPDATE", "UPDATE seam_partman.audit_fact SET payload_hash = payload_hash"),
        ("DELETE", "DELETE FROM seam_partman.audit_fact"),
        ("TRUNCATE", "TRUNCATE TABLE seam_partman.audit_fact"),
    ] {
        gw.batch_execute("SAVEPOINT sp_gw;").await.expect("sp_gw");
        let err = gw
            .execute(sql, &[])
            .await
            .expect_err(&format!("gateway {op} on A3 ledger must fail"));
        assert_eq!(err.code().map(|c| c.code()), Some("42501"));
        gw.batch_execute("ROLLBACK TO SAVEPOINT sp_gw;").await.expect("rollback sp_gw");
    }
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit partman fact");

    let before_count: i64 = db_admin
        .query_one(
            "SELECT count(*) FROM pg_catalog.pg_inherits WHERE inhparent = 'seam_partman.audit_fact'::regclass",
            &[],
        )
        .await
        .expect("count leaves before")
        .get(0);
    db_admin
        .execute(
            "UPDATE partman.part_config SET premake = 4 WHERE parent_table = 'seam_partman.audit_fact'",
            &[],
        )
        .await
        .expect("raise premake to 4");

    let (code, stdout, stderr) = run_dba_ops(&[
        "partition",
        "rollover",
        "--dsn",
        migration_dsn,
        "--partman-adapter",
    ]);
    assert_eq!(code, 0, "dba-ops rollover --partman-adapter failed: {stdout}\n{stderr}");
    assert!(stdout.contains("partman_maintenance"), "missing partman_maintenance row: {stdout}");

    let after_count: i64 = db_admin
        .query_one(
            "SELECT count(*) FROM pg_catalog.pg_inherits WHERE inhparent = 'seam_partman.audit_fact'::regclass",
            &[],
        )
        .await
        .expect("count leaves after")
        .get(0);
    assert!(after_count > before_count, "expected new leaves ({after_count} > {before_count})");

    // 3. Verify `dba-ops partition status --schema seam_partman` reports a3_triggers_always: true on all leaves.
    let (sc, s_out, s_err) = run_dba_ops(&[
        "partition",
        "status",
        "--dsn",
        operator_dsn,
        "--schema",
        "seam_partman",
    ]);
    assert_eq!(sc, 0, "dba-ops status failed: {s_out}\n{s_err}");
    let status_rows = parse_status_rows(&s_out);
    assert!(!status_rows.is_empty());
    assert!(
        status_rows.iter().all(|r| r["a3_triggers_always"] == Value::Bool(true)),
        "all seam_partman leaves must report a3_triggers_always=true: {s_out}"
    );

    // 4. Verify superuser under replica role hits P0007 on UPDATE, DELETE, and TRUNCATE.
    assert_a3_p0007_replica(db_admin, "seam_partman.audit_fact").await;

    // 5. Drift-repair falsifier: downgrade one leaf trigger to tgenabled='O', detect, and repair.
    let target_leaf: String = db_admin
        .query_one(
            "SELECT c.relname::text FROM pg_catalog.pg_inherits i
             JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid
             WHERE i.inhparent = 'seam_partman.audit_fact'::regclass
             ORDER BY c.relname DESC LIMIT 1",
            &[],
        )
        .await
        .expect("pick leaf")
        .get(0);
    db_admin
        .batch_execute(&format!(
            "ALTER TABLE seam_partman.{target_leaf} ENABLE TRIGGER trg_audit_fact_no_update_delete;"
        ))
        .await
        .expect("downgrade trigger to tgenabled='O'");

    let (_, d_out, _) = run_dba_ops(&[
        "partition",
        "status",
        "--dsn",
        operator_dsn,
        "--schema",
        "seam_partman",
    ]);
    let drifted = parse_status_rows(&d_out)
        .into_iter()
        .find(|r| r["partition"].as_str() == Some(target_leaf.as_str()))
        .expect("find target leaf");
    assert_eq!(drifted["a3_triggers_always"], Value::Bool(false), "must detect drifted trigger");

    db_admin
        .query_one("SELECT seam_partman.enforce_leaf_immutability_triggers()", &[])
        .await
        .expect("repair drifted trigger");
    let (_, r_out, _) = run_dba_ops(&[
        "partition",
        "status",
        "--dsn",
        operator_dsn,
        "--schema",
        "seam_partman",
    ]);
    assert!(
        parse_status_rows(&r_out)
            .iter()
            .all(|r| r["a3_triggers_always"] == Value::Bool(true)),
        "enforce_leaf_immutability_triggers must restore tgenabled='A': {r_out}"
    );

    // 6. Concurrent detach falsifier on an expired past-month leaf partition.
    let expired_leaf = "audit_fact_p20240101";
    db_admin
        .batch_execute(&format!(
            "CREATE TABLE seam_partman.{expired_leaf} PARTITION OF seam_partman.audit_fact
             FOR VALUES FROM ('2024-01-01 00:00:00+00') TO ('2024-02-01 00:00:00+00');
             SELECT seam_partman.enforce_leaf_immutability_triggers();"
        ))
        .await
        .expect("create expired leaf");
    let (dc, det_out, det_err) = run_dba_ops(&[
        "partition",
        "detach",
        "--dsn",
        migration_dsn,
        "--table",
        "seam_partman.audit_fact",
        "--partition",
        expired_leaf,
    ]);
    assert_eq!(dc, 0, "dba-ops detach failed: {det_out}\n{det_err}");
    assert!(det_out.contains("\"status\": \"detached\""), "unexpected detach output: {det_out}");
}

async fn read_csvlog_until(db_admin: &Client, required: &[&str]) -> String {
    let mut last = String::new();
    for _ in 0..25 {
        let log_path: Option<String> = db_admin
            .query_one("SELECT pg_catalog.pg_current_logfile('csvlog')", &[])
            .await
            .expect("pg_current_logfile")
            .get(0);
        if let Some(path) = log_path
            && let Ok(row) = db_admin
                .query_one("SELECT pg_catalog.pg_read_file($1)", &[&path])
                .await
        {
            let content: String = row.get(0);
            if required.iter().all(|needle| content.contains(needle)) {
                return content;
            }
            last = content;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "timed out waiting for csvlog needles {required:?}; last bytes={}",
        last.len()
    );
}

async fn verify_pgaudit_and_contrib_seams(
    db_admin: &Client,
    gw: &Client,
    op: &Client,
    tenant_a: Uuid,
    tenant_b: Uuid,
    inst: Uuid,
    principal: Uuid,
) {
    // 1. seam_audit.v_compliance_status readable solely by pgaaf_direct_operator.
    let status_row = op
        .query_one("SELECT pgaudit_log, pgaudit_log_parameter, pgaudit_role, auto_explain_log_parameter_max_length FROM seam_audit.v_compliance_status", &[])
        .await
        .expect("operator reads compliance status");
    assert_eq!(status_row.get::<_, String>(0), "ddl,role");
    assert_eq!(status_row.get::<_, String>(1), "off");
    assert_eq!(status_row.get::<_, String>(2), "pgaaf_pgaudit_auditor");
    assert_eq!(status_row.get::<_, String>(3), "0");

    let gw_status_err = gw
        .query("SELECT * FROM seam_audit.v_compliance_status", &[])
        .await
        .expect_err("gateway must not read seam_audit.v_compliance_status");
    assert_eq!(gw_status_err.code().map(|c| c.code()), Some("42501"));

    // 2. Non-superuser gateway cannot weaken pgaudit.log or auto_explain.log_parameter_max_length.
    for sql in [
        "SET pgaudit.log = 'none'",
        "SET auto_explain.log_parameter_max_length = -1",
    ] {
        let err = gw
            .batch_execute(sql)
            .await
            .expect_err(&format!("gateway must not execute `{sql}`"));
        assert_eq!(err.code().map(|c| c.code()), Some("42501"));
    }

    // 3. Emit SESSION DDL + OBJECT audit entries and an auto_explain plan with PII sentinels.
    db_admin
        .batch_execute("COMMENT ON TABLE seam_audit.sensitive_registry IS 's1 audit marker';")
        .await
        .expect("emit pgaudit SESSION DDL");

    gw.batch_execute("BEGIN;").await.expect("begin audit tx");
    set_pooled_ctx(gw, tenant_a, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_audit.sensitive_registry (tenant_id, app_instance_id, classification)
         VALUES ($1, $2, $3)",
        &[&tenant_a, &inst, &AUDIT_PII_SENTINEL],
    )
    .await
    .expect("emit pgaudit OBJECT insert");
    let _ = gw
        .query(
            "SELECT id FROM seam_audit.sensitive_registry WHERE classification = $1",
            &[&AUDIT_PII_SENTINEL],
        )
        .await
        .expect("emit pgaudit OBJECT select");
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit audit tx");

    // Use force_generic_plan so PG 19 does not constant-fold $1 into the Filter: node;
    // auto_explain.log_parameter_max_length = 0 suppresses Query Parameters: output.
    db_admin
        .batch_execute("BEGIN; SET LOCAL auto_explain.log_min_duration = 0; SET LOCAL plan_cache_mode = force_generic_plan;")
        .await
        .expect("begin auto_explain tx");
    let _ = db_admin
        .query(
            "SELECT count(*) FROM seam_audit.sensitive_registry WHERE classification = $1",
            &[&EXPLAIN_PII_SENTINEL],
        )
        .await
        .expect("emit auto_explain plan");
    db_admin.batch_execute("COMMIT;").await.expect("commit auto_explain tx");

    let csvlog = read_csvlog_until(
        db_admin,
        &[
            "AUDIT: SESSION,",
            "AUDIT: OBJECT,",
            "seam_audit.sensitive_registry",
            "duration:",
            "plan:",
        ],
    )
    .await;
    assert!(
        !csvlog.contains("Query Parameters:"),
        "auto_explain logged Query Parameters despite log_parameter_max_length=0"
    );
    assert!(
        !csvlog.contains(AUDIT_PII_SENTINEL),
        "pgaudit leaked bound parameter sentinel into csvlog: {}",
        csvlog
            .lines()
            .filter(|l| l.contains(AUDIT_PII_SENTINEL))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        !csvlog.contains(EXPLAIN_PII_SENTINEL),
        "auto_explain leaked bound parameter sentinel into csvlog: {}",
        csvlog
            .lines()
            .filter(|l| l.contains(EXPLAIN_PII_SENTINEL))
            .collect::<Vec<_>>()
            .join("\n")
    );

    // 4. pgcrypto hash-chain helper works under non-superuser gateway role.
    let link1: Vec<u8> = gw
        .query_one(
            "SELECT seam_contrib.sha256_chain_link('\\x00'::bytea, 'event-1')",
            &[],
        )
        .await
        .expect("sha256_chain_link 1")
        .get(0);
    let link2: Vec<u8> = gw
        .query_one(
            "SELECT seam_contrib.sha256_chain_link($1, 'event-2')",
            &[&link1],
        )
        .await
        .expect("sha256_chain_link 2")
        .get(0);
    assert_eq!(link1.len(), 32);
    assert_eq!(link2.len(), 32);
    assert_ne!(link1, link2);

    // 5. ltree FORCE RLS isolation + GiST index scan.
    gw.batch_execute("BEGIN;").await.expect("begin ltree tx");
    set_pooled_ctx(gw, tenant_a, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_contrib.taxonomy_node (tenant_id, app_instance_id, path, label)
         VALUES ($1, $2, 'org.eng.db'::public.ltree, 'Database')",
        &[&tenant_a, &inst],
    )
    .await
    .expect("insert tenant A ltree node");
    let hits_a = gw
        .query(
            "SELECT label FROM seam_contrib.taxonomy_node WHERE path <@ 'org.eng'::public.ltree",
            &[],
        )
        .await
        .expect("query tenant A ltree");
    assert_eq!(hits_a.len(), 1);

    gw.batch_execute("SET LOCAL enable_seqscan = off;").await.expect("disable seqscan");
    let plan: Value = gw
        .query_one(
            "EXPLAIN (FORMAT JSON) SELECT label FROM seam_contrib.taxonomy_node WHERE path <@ 'org.eng'::public.ltree",
            &[],
        )
        .await
        .expect("explain ltree query")
        .get(0);
    let plan_text = plan.to_string();
    assert!(
        plan_text.contains("taxonomy_node_path_gist_idx"),
        "expected GiST index scan on taxonomy_node_path_gist_idx, got: {plan_text}"
    );

    set_pooled_ctx(gw, tenant_b, inst, principal).await;
    let hits_b = gw
        .query(
            "SELECT label FROM seam_contrib.taxonomy_node WHERE path <@ 'org.eng'::public.ltree",
            &[],
        )
        .await
        .expect("query tenant B ltree");
    assert_eq!(hits_b.len(), 0, "tenant B must see 0 ltree nodes from tenant A");
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("rollback ltree tx");
}

async fn verify_gate5_clean_removal(
    db_admin: &Client,
    gw: &Client,
    migration_dsn: &str,
    tenant_a: Uuid,
    inst: Uuid,
    principal: Uuid,
    bead_a: Uuid,
) {
    db_admin
        .batch_execute(
            "DROP SCHEMA seam_vector CASCADE;
             DROP SCHEMA seam_partman CASCADE;
             DROP SCHEMA seam_audit CASCADE;
             DROP SCHEMA seam_contrib CASCADE;
             DROP EXTENSION pg_partman CASCADE;
             DROP SCHEMA partman CASCADE;
             DROP EXTENSION vector CASCADE;
             DROP EXTENSION pgaudit CASCADE;
             DROP EXTENSION ltree CASCADE;
             DROP EXTENSION pgcrypto CASCADE;
             DROP ROLE pgaaf_pgaudit_auditor;",
        )
        .await
        .expect("drop optional seams cleanly");

    // --partman-adapter must fail closed with ERR_PARTMAN_SEAM_ABSENT after removal.
    let (ac, a_out, a_err) = run_dba_ops(&[
        "partition",
        "rollover",
        "--dsn",
        migration_dsn,
        "--partman-adapter",
    ]);
    assert_ne!(ac, 0, "--partman-adapter must fail closed after seam removal");
    assert!(
        a_out.contains(ERR_PARTMAN_SEAM_ABSENT) || a_err.contains(ERR_PARTMAN_SEAM_ABSENT),
        "expected {ERR_PARTMAN_SEAM_ABSENT}, got stdout={a_out} stderr={a_err}"
    );

    // Core rollover without --partman-adapter must still succeed.
    let (cc, c_out, c_err) = run_dba_ops(&["partition", "rollover", "--dsn", migration_dsn]);
    assert_eq!(cc, 0, "Core rollover must succeed after seam removal: {c_out}\n{c_err}");

    let core_contracts: i64 = db_admin
        .query_one("SELECT count(*) FROM runtime.contract_metadata", &[])
        .await
        .expect("core runtime.contract_metadata intact")
        .get(0);
    assert!(core_contracts >= 7, "core runtime.contract_metadata must remain intact");

    let core_exts: Vec<String> = db_admin
        .query(
            "SELECT extname FROM pg_catalog.pg_extension
             WHERE extname IN ('btree_gist', 'plpgsql_check', 'pg_stat_statements', 'pg_trgm', 'pgstattuple', 'amcheck')
             ORDER BY extname",
            &[],
        )
        .await
        .expect("query core extensions")
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(
        core_exts,
        vec![
            "amcheck",
            "btree_gist",
            "pg_stat_statements",
            "pg_trgm",
            "pgstattuple",
            "plpgsql_check"
        ]
    );

    gw.batch_execute("BEGIN;").await.expect("begin post-drop b3zl tx");
    set_pooled_ctx(gw, tenant_a, inst, principal).await;
    let trgm_after_drop = gw
        .query(
            "SELECT bead_id, label::text FROM b3zl.search_beads('Semantic lattice'::b3zl.search_query, 0.1)",
            &[],
        )
        .await
        .expect("b3zl.search_beads must still work after dropping seam_vector + vector");
    assert_eq!(trgm_after_drop.len(), 1);
    assert_eq!(trgm_after_drop[0].get::<_, Uuid>(0), bead_a);
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup post-drop b3zl tx");
}

#[tokio::test]
#[ignore = "opt-in S-1014/S-1029 optional seams lane (run with --ignored against PGAAF_SEAMS_DSN)"]
async fn s1014_wave1_optional_seams_gate4_and_gate5_falsifiers() {
    let base_dsn = seams_dsn();
    let admin = connect(&base_dsn).await;
    let db_admin = setup_seams_db(&admin, &base_dsn).await;
    let migration_dsn = dsn_for_db(&base_dsn, SEAMS_DB);
    let operator_dsn = dsn_for_role(&base_dsn, "pgaaf_direct_operator", &operator_password(), SEAMS_DB);
    let gw_dsn = dsn_for_role(&base_dsn, "pgaaf_gateway_role", &gateway_password(), SEAMS_DB);

    let gw = connect(&gw_dsn).await;
    let op = connect(&operator_dsn).await;
    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let inst = Uuid::now_v7();
    let principal = Uuid::now_v7();

    verify_preloads_extensions_and_plpgsql_check(&db_admin).await;
    let bead_a = verify_pgvector_rls_overfiltering(&db_admin, &gw, tenant_a, tenant_b, inst, principal).await;
    verify_pg_partman_a3_and_dba_ops(
        &db_admin,
        &gw,
        &migration_dsn,
        &operator_dsn,
        tenant_a,
        inst,
        principal,
    )
    .await;
    verify_pgaudit_and_contrib_seams(&db_admin, &gw, &op, tenant_a, tenant_b, inst, principal).await;
    verify_gate5_clean_removal(&db_admin, &gw, &migration_dsn, tenant_a, inst, principal, bead_a).await;
}
