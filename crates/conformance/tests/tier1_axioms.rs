#![forbid(unsafe_code)]

use pgaaf_conformance::{gateway_password, operator_password, primary_dsn, worker_password};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

const TIER1_LOCK_KEY: i64 = 19001003;
const TEMPLATE_DB: &str = "pgaaf_tier1_template";
const WORK_DB: &str = "pgaaf_tier1_work";

fn sql_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("sql")
        .join("kernel")
}

fn load_kernel_sql() -> (String, String, String, String) {
    let dir = sql_dir();
    let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("read 01");
    let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("read 02");
    let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("read 03");

    let mut hasher = Sha256::new();
    hasher.update(s1.as_bytes());
    hasher.update(s2.as_bytes());
    hasher.update(s3.as_bytes());
    let checksum = format!("{:x}", hasher.finalize());
    (s1, s2, s3, checksum)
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

async fn ensure_tier1_work_db() -> String {
    let admin_dsn = primary_dsn();
    let admin = connect(&admin_dsn).await;
    admin
        .execute("SELECT pg_advisory_lock($1)", &[&TIER1_LOCK_KEY])
        .await
        .expect("acquire advisory lock");

    let (s1, s2, s3, checksum) = load_kernel_sql();

    let template_exists: bool = admin
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_database WHERE datname = $1)",
            &[&TEMPLATE_DB],
        )
        .await
        .expect("check template")
        .get(0);

    let mut rebuild = !template_exists;
    if template_exists {
        let tmpl_client = connect(&dsn_for_db(&admin_dsn, TEMPLATE_DB)).await;
        let stored: Option<String> = tmpl_client
            .query_opt(
                "SELECT checksum FROM runtime.schema_migrations WHERE version = 'kernel_v1'",
                &[],
            )
            .await
            .ok()
            .flatten()
            .map(|r| r.get(0));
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
            .expect("create template db");

        let tmpl = connect(&dsn_for_db(&admin_dsn, TEMPLATE_DB)).await;
        tmpl.execute(
            "SELECT set_config('pgaaf.gateway_password', $1, false), set_config('pgaaf.worker_password', $2, false), set_config('pgaaf.operator_password', $3, false)",
            &[&gateway_password(), &worker_password(), &operator_password()],
        )
        .await
        .expect("configure role password settings");
        tmpl.batch_execute(&s1).await.expect("apply 01_roles");
        tmpl.batch_execute(&s2).await.expect("apply 02_runtime");
        tmpl.batch_execute(&s3).await.expect("apply 03_ledgerdesk");
        tmpl.execute(
            "INSERT INTO runtime.schema_migrations (version, checksum) VALUES ('kernel_v1', $1)",
            &[&checksum],
        )
        .await
        .expect("record migration checksum");
        drop(tmpl);

        admin
            .batch_execute(&format!(
                "ALTER DATABASE {TEMPLATE_DB} WITH IS_TEMPLATE true;"
            ))
            .await
            .expect("mark template");
    }

    let work_exists: bool = admin
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_database WHERE datname = $1)",
            &[&WORK_DB],
        )
        .await
        .expect("check work db")
        .get(0);

    if !work_exists {
        admin
            .batch_execute(&format!("CREATE DATABASE {WORK_DB} TEMPLATE {TEMPLATE_DB};"))
            .await
            .expect("clone work db from template");
    }

    admin
        .execute("SELECT pg_advisory_unlock($1)", &[&TIER1_LOCK_KEY])
        .await
        .expect("release advisory lock");

    dsn_for_db(&admin_dsn, WORK_DB)
}

#[tokio::test]
async fn a1_temporal_without_overlaps_rejects_overlap_with_23p01() {
    let _ = ensure_tier1_work_db().await;
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let client = connect(&gw_dsn).await;

    let tenant = Uuid::now_v7();
    let resource = Uuid::now_v7();

    client.batch_execute("BEGIN; SAVEPOINT sp_a1;").await.expect("begin");
    client
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), set_config('app.principal_id', 'alice', true)",
            &[&tenant.to_string()],
        )
        .await
        .expect("set tenant");

    client
        .execute(
            "INSERT INTO desk.resource_reservation (tenant_id, resource_id, valid_during, holder)
             VALUES ($1, $2, tstzrange('2026-06-01 10:00:00+00', '2026-06-01 12:00:00+00'), 'alice')",
            &[&tenant, &resource],
        )
        .await
        .expect("first reservation must succeed");

    let overlap_err = client
        .execute(
            "INSERT INTO desk.resource_reservation (tenant_id, resource_id, valid_during, holder)
             VALUES ($1, $2, tstzrange('2026-06-01 11:00:00+00', '2026-06-01 13:00:00+00'), 'bob')",
            &[&tenant, &resource],
        )
        .await
        .expect_err("overlapping reservation must fail with 23P01");

    assert_eq!(
        overlap_err.code().map(|c| c.code()),
        Some("23P01"),
        "expected SQLSTATE 23P01, got {overlap_err:?}"
    );

    client
        .batch_execute("ROLLBACK TO SAVEPOINT sp_a1; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup");
}

#[tokio::test]
async fn a2_rls_force_zero_worker_tables_pinned_search_path_and_spoof_blocked() {
    let work_dsn = ensure_tier1_work_db().await;
    let admin = connect(&work_dsn).await;

    // 1. FORCE RLS on every tenant-scoped table
    let missing_rls: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_class c
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname IN ('runtime', 'desk', 'migration_staging')
               AND c.relkind IN ('r', 'p')
               AND c.relname NOT IN ('error_catalog', 'schema_migrations')
               AND NOT c.relispartition
               AND NOT (c.relrowsecurity AND c.relforcerowsecurity)",
            &[],
        )
        .await
        .expect("query rls")
        .get(0);
    assert_eq!(missing_rls, 0, "every tenant table must have ENABLE + FORCE RLS");

    // 2. Zero tables owned by pgaaf_kernel_exec or pgaaf_outbox_worker
    let worker_owned: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_class c
             JOIN pg_roles r ON r.oid = c.relowner
             WHERE c.relkind IN ('r', 'p')
               AND r.rolname IN ('pgaaf_kernel_exec', 'pgaaf_outbox_worker')",
            &[],
        )
        .await
        .expect("query worker tables")
        .get(0);
    assert_eq!(worker_owned, 0, "kernel_exec and outbox_worker must own 0 tables");

    // 3. Every SECURITY DEFINER function has pinned search_path = pg_catalog, pg_temp
    let unpinned: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_proc p
             JOIN pg_namespace n ON n.oid = p.pronamespace
             WHERE n.nspname IN ('runtime', 'desk')
               AND p.prosecdef = true
               AND NOT (COALESCE(p.proconfig, ARRAY[]::text[]) @> ARRAY['search_path=pg_catalog, pg_temp'])",
            &[],
        )
        .await
        .expect("query proconfig")
        .get(0);
    assert_eq!(unpinned, 0, "every SECURITY DEFINER must pin search_path=pg_catalog, pg_temp");

    // 4. Tenant isolation & direct-operator set_config spoof blocked
    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();

    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let gw = connect(&gw_dsn).await;
    gw.batch_execute("BEGIN; SAVEPOINT sp_a2;").await.expect("begin");
    gw.execute(
        "SELECT set_config('app.tenant_id', $1, true), set_config('app.principal_id', 'alice', true)",
        &[&tenant_a.to_string()],
    )
    .await
    .expect("set tenant_a");

    let _: serde_json::Value = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Tenant A Secret', 1::smallint)",
            &[&format!("k-a2-{tenant_a}")],
        )
        .await
        .expect("create in tenant_a")
        .get(0);

    // Same session switched to tenant_b sees 0 rows
    gw.execute(
        "SELECT set_config('app.tenant_id', $1, true)",
        &[&tenant_b.to_string()],
    )
    .await
    .expect("switch to tenant_b");
    let visible_to_b = gw
        .query("SELECT * FROM desk.list_work_items()", &[])
        .await
        .expect("list as tenant_b");
    assert_eq!(visible_to_b.len(), 0, "tenant_b must see 0 rows of tenant_a");

    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_a2; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup gw");

    // Direct operator attempting set_config spoof is rejected
    let op_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_direct_operator",
        &operator_password(),
        WORK_DB,
    );
    let op = connect(&op_dsn).await;
    op.batch_execute("BEGIN;").await.expect("begin op");
    op.execute(
        "SELECT set_config('app.tenant_id', $1, true), set_config('app.principal_id', 'alice', true)",
        &[&tenant_a.to_string()],
    )
    .await
    .expect("spoof attempt");

    let trusted: bool = op
        .query_one("SELECT runtime.is_trusted_pooled_session()", &[])
        .await
        .expect("check trusted")
        .get(0);
    assert!(!trusted, "direct operator must never pass is_trusted_pooled_session()");

    let spoof_err = op
        .query_one(
            "SELECT desk.create_work_item('spoof-key', 'Spoofed', 2::smallint)",
            &[],
        )
        .await
        .expect_err("direct operator must not execute desk.create_work_item");
    assert_eq!(spoof_err.code().map(|c| c.code()), Some("42501"));

    op.batch_execute("ROLLBACK; RESET ALL;").await.expect("cleanup op");
}

#[tokio::test]
async fn a3_ledger_immutability_replica_role_not_null_and_negative_control() {
    let work_dsn = ensure_tier1_work_db().await;
    let admin = connect(&work_dsn).await;

    // 1. 100% NOT NULL across all runtime/desk/migration_staging tables
    let nullable_cols: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_attribute a
             JOIN pg_class c ON c.oid = a.attrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname IN ('runtime', 'desk', 'migration_staging')
               AND c.relkind IN ('r', 'p')
               AND a.attnum > 0
               AND NOT a.attisdropped
               AND NOT a.attnotnull",
            &[],
        )
        .await
        .expect("query attnotnull")
        .get(0);
    assert_eq!(nullable_cols, 0, "all kernel and domain columns must have attnotnull = true");

    // 2. Negative control: prove the catalog check catches a nullable column
    admin.batch_execute("BEGIN; SAVEPOINT sp_neg_null;").await.expect("begin");
    admin
        .batch_execute("CREATE TABLE desk._neg_nullable_probe (id uuid NOT NULL, bad_col text NULL);")
        .await
        .expect("create negative probe");
    let detected: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_attribute a
             JOIN pg_class c ON c.oid = a.attrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname = 'desk'
               AND c.relname = '_neg_nullable_probe'
               AND a.attnum > 0
               AND NOT a.attisdropped
               AND NOT a.attnotnull",
            &[],
        )
        .await
        .expect("detect nullable")
        .get(0);
    assert_eq!(detected, 1, "negative control must catch nullable column");
    admin
        .batch_execute("ROLLBACK TO SAVEPOINT sp_neg_null; ROLLBACK;")
        .await
        .expect("rollback neg");

    // 3. Every leaf partition of desk.work_item_fact has ENABLE ALWAYS trigger (tgenabled = 'A')
    let missing_always: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_inherits i
             JOIN pg_class child ON child.oid = i.inhrelid
             WHERE i.inhparent = 'desk.work_item_fact'::regclass
               AND NOT EXISTS (
                   SELECT 1 FROM pg_trigger t
                   WHERE t.tgrelid = child.oid
                     AND NOT t.tgisinternal
                     AND t.tgenabled = 'A'
               )",
            &[],
        )
        .await
        .expect("check leaf triggers")
        .get(0);
    assert_eq!(missing_always, 0, "every ledger leaf must have an ENABLE ALWAYS trigger");

    // 4. Even superuser under session_replication_role = replica hits P0007
    admin.batch_execute("BEGIN; SAVEPOINT sp_rep;").await.expect("begin rep");
    let tenant = Uuid::now_v7();
    let wi = Uuid::now_v7();
    admin
        .execute(
            "INSERT INTO desk.work_item_fact (tenant_id, work_item_id, event_type, payload, occurred_at)
             VALUES ($1, $2, 'probe', '{}'::jsonb, '2026-06-15 12:00:00+00'::timestamptz)",
            &[&tenant, &wi],
        )
        .await
        .expect("seed fact");

    admin
        .batch_execute("SET LOCAL session_replication_role = replica;")
        .await
        .expect("set replica role");

    admin.batch_execute("SAVEPOINT sp_del;").await.expect("sp_del");
    let del_err = admin
        .execute(
            "DELETE FROM desk.work_item_fact WHERE tenant_id = $1",
            &[&tenant],
        )
        .await
        .expect_err("DELETE under replica role must raise P0007");
    assert_eq!(del_err.code().map(|c| c.code()), Some("P0007"));
    admin.batch_execute("ROLLBACK TO SAVEPOINT sp_del;").await.expect("rb del");

    let upd_err = admin
        .execute(
            "UPDATE desk.work_item_fact SET event_type = 'tampered' WHERE tenant_id = $1",
            &[&tenant],
        )
        .await
        .expect_err("UPDATE under replica role must raise P0007");
    assert_eq!(upd_err.code().map(|c| c.code()), Some("P0007"));

    admin
        .batch_execute("ROLLBACK TO SAVEPOINT sp_rep; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup rep");
}

#[tokio::test]
async fn a4_on_conflict_do_select_idempotency_and_p0010_conflict() {
    let _ = ensure_tier1_work_db().await;
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let gw = connect(&gw_dsn).await;

    let tenant = Uuid::now_v7();
    let idem_key = format!("idem-{}", Uuid::now_v7());

    gw.batch_execute("BEGIN; SAVEPOINT sp_a4;").await.expect("begin");
    gw.execute(
        "SELECT set_config('app.tenant_id', $1, true), set_config('app.principal_id', 'alice', true)",
        &[&tenant.to_string()],
    )
    .await
    .expect("set ctx");

    let first: serde_json::Value = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Ship PG19 Harness', 1::smallint)",
            &[&idem_key],
        )
        .await
        .expect("first create")
        .get(0);
    assert_eq!(first["replayed"], false);

    let replay: serde_json::Value = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Ship PG19 Harness', 1::smallint)",
            &[&idem_key],
        )
        .await
        .expect("idempotent replay")
        .get(0);
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["work_item_id"], first["work_item_id"]);

    let rows = gw
        .query("SELECT * FROM desk.list_work_items()", &[])
        .await
        .expect("list work items");
    assert_eq!(rows.len(), 1, "idempotent replay must not duplicate work_item");

    gw.batch_execute("SAVEPOINT sp_p0010;").await.expect("sp_p0010");
    let conflict_err = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Mutated Payload', 1::smallint)",
            &[&idem_key],
        )
        .await
        .expect_err("payload mismatch must raise P0010");
    assert_eq!(conflict_err.code().map(|c| c.code()), Some("P0010"));

    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_a4; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup a4");
}

#[tokio::test]
async fn a5_pg_depend_plpgsql_check_discover_surface_and_pruned_error_catalog() {
    let work_dsn = ensure_tier1_work_db().await;
    let admin = connect(&work_dsn).await;

    // 1. pg_depend tracks desk.list_work_items -> desk.work_item
    let dep_count: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_depend d
             WHERE d.classid = 'pg_proc'::regclass
               AND d.objid = 'desk.list_work_items()'::regprocedure
               AND d.refclassid = 'pg_class'::regclass
               AND d.refobjid = 'desk.work_item'::regclass",
            &[],
        )
        .await
        .expect("query pg_depend")
        .get(0);
    assert!(
        dep_count >= 1,
        "BEGIN ATOMIC desk.list_work_items() must record compile-time dependency on desk.work_item"
    );

    // 2. plpgsql_check reports 0 errors across all non-trigger plpgsql functions in runtime & desk
    let check_errors: Vec<String> = admin
        .query(
            "SELECT p.oid::regprocedure::text || ': ' || msg
             FROM pg_proc p
             JOIN pg_namespace n ON n.oid = p.pronamespace
             JOIN pg_language l ON l.oid = p.prolang
             CROSS JOIN LATERAL plpgsql_check_function(p.oid) AS msg
             WHERE n.nspname IN ('runtime', 'desk')
               AND l.lanname = 'plpgsql'
               AND p.prorettype <> 'trigger'::regtype",
            &[],
        )
        .await
        .expect("run plpgsql_check")
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .collect();
    assert!(
        check_errors.is_empty(),
        "plpgsql_check reported errors: {check_errors:?}"
    );

    // 3. discover_surface('mcp', 3, 'core') <= 4,000 tokens
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let gw = connect(&gw_dsn).await;
    let payload: serde_json::Value = gw
        .query_one("SELECT runtime.discover_surface('mcp', 3, 'core')", &[])
        .await
        .expect("discover_surface")
        .get(0);
    assert_eq!(payload["contract_version"], "3.0");
    let ops = payload["operations"].as_array().expect("operations array");
    assert!(ops.len() >= 2, "expected at least 2 core MCP operations");
    let serialized = serde_json::to_string(&payload).expect("serialize discovery");
    let approx_tokens = serialized.len().div_ceil(4);
    assert!(
        approx_tokens <= 4000,
        "MCP core discovery payload exceeded 4,000 token budget: {approx_tokens}"
    );

    // 4. Pruned v3 error_catalog blocks P0008 and P0014
    let pruned_present: i64 = admin
        .query_one(
            "SELECT count(*) FROM runtime.error_catalog WHERE sqlstate IN ('P0008', 'P0014')",
            &[],
        )
        .await
        .expect("query pruned codes")
        .get(0);
    assert_eq!(pruned_present, 0, "P0008 and P0014 must be absent from error_catalog");

    admin.batch_execute("BEGIN; SAVEPOINT sp_errcat;").await.expect("begin");
    for forbidden in ["P0008", "P0014"] {
        admin.batch_execute("SAVEPOINT sp_ins;").await.expect("sp_ins");
        let err = admin
            .execute(
                "INSERT INTO runtime.error_catalog
                 (sqlstate, problem_type, title, http_status, cli_exit_code, mcp_is_error, retryable)
                 VALUES ($1, 'https://pgaaf.local/errors/forbidden', 'Blocked', 500, 70, true, false)",
                &[&forbidden],
            )
            .await
            .expect_err("pruned sqlstate must be rejected by CHECK constraint");
        assert_eq!(err.code().map(|c| c.code()), Some("23514"));
        admin
            .batch_execute("ROLLBACK TO SAVEPOINT sp_ins;")
            .await
            .expect("rb ins");
    }
    admin
        .batch_execute("ROLLBACK TO SAVEPOINT sp_errcat; ROLLBACK;")
        .await
        .expect("cleanup errcat");
}
