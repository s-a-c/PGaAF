#![forbid(unsafe_code)]

use pgaaf_conformance::{gateway_password, operator_password, worker_password};
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

const POSTGIS_DB: &str = "pgaaf_postgis_verify";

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

fn postgis_dsn() -> String {
    std::env::var("PGAAF_POSTGIS_DSN")
        .unwrap_or_else(|_| "postgres://postgres:pgaaf_test_pw@127.0.0.1:55435/postgres".to_string())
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

async fn setup_postgis_db(admin: &Client, base_dsn: &str) -> Client {
    let _ = admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{POSTGIS_DB}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {POSTGIS_DB};"))
        .await;
    admin
        .batch_execute(&format!("CREATE DATABASE {POSTGIS_DB};"))
        .await
        .expect("create postgis db");

    let db_admin = connect(&dsn_for_db(base_dsn, POSTGIS_DB)).await;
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
        "sql/seams/06_postgis_spatial_seam.sql",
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

async fn verify_isolation_and_plpgsql_check(db_admin: &Client) {
    let preloaded: String = db_admin
        .query_one("SHOW shared_preload_libraries", &[])
        .await
        .expect("show shared_preload_libraries")
        .get(0);
    assert_eq!(
        preloaded, "pg_stat_statements",
        "PostGIS container must keep Core shared_preload_libraries only, got: {preloaded}"
    );

    let postgis_ver: String = db_admin
        .query_one(
            "SELECT extversion FROM pg_catalog.pg_extension WHERE extname = 'postgis'",
            &[],
        )
        .await
        .expect("query postgis version")
        .get(0);
    assert_eq!(
        postgis_ver, "3.7.1",
        "expected pinned PostGIS 3.7.1, got {postgis_ver}"
    );

    let forbidden: Vec<String> = db_admin
        .query(
            "SELECT extname FROM pg_catalog.pg_extension
             WHERE extname IN ('pgaudit', 'vector', 'pg_partman', 'hypopg', 'pg_ivm', 'pg_search', 'timescaledb')
             ORDER BY extname",
            &[],
        )
        .await
        .expect("query forbidden extensions")
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    assert!(
        forbidden.is_empty(),
        "isolated PostGIS profile must exclude Wave 1 and deferred extensions, found: {forbidden:?}"
    );

    for sql in [
        "SELECT message FROM public.plpgsql_check_function_tb('seam_spatial.find_within_degrees(double precision, double precision, double precision, integer)'::regprocedure)",
        "SELECT message FROM public.plpgsql_check_function_tb('seam_spatial.find_in_bbox(double precision, double precision, double precision, double precision, integer)'::regprocedure)",
        "SELECT message FROM public.plpgsql_check_function_tb('seam_spatial.enforce_tenant_active()'::regprocedure, 'seam_spatial.geo_asset'::regclass)",
    ] {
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

    let idx_row = db_admin
        .query_one(
            "SELECT am.amname,
                    ARRAY(
                        SELECT a.attname::text
                        FROM pg_catalog.unnest(i.indkey::smallint[]) WITH ORDINALITY AS k(attnum, ord)
                        JOIN pg_catalog.pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.attnum
                        ORDER BY k.ord
                    ) AS key_cols
             FROM pg_catalog.pg_index i
             JOIN pg_catalog.pg_class c ON c.oid = i.indexrelid
             JOIN pg_catalog.pg_am am ON am.oid = c.relam
             WHERE c.relname = 'geo_asset_tenant_geom_gist_idx'",
            &[],
        )
        .await
        .expect("query geo_asset_tenant_geom_gist_idx metadata");
    let am_name: String = idx_row.get(0);
    let key_cols: Vec<String> = idx_row.get(1);
    assert_eq!(am_name, "gist", "spatial index must use GiST access method");
    assert_eq!(
        key_cols,
        vec!["tenant_id", "app_instance_id", "geom"],
        "composite GiST index must list (tenant_id, app_instance_id, geom) in order"
    );

    let rows = db_admin
        .query(
            "SELECT p.proname, p.prosecdef, pg_catalog.pg_get_userbyid(p.proowner), p.proconfig
             FROM pg_catalog.pg_proc p
             JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
             WHERE n.nspname = 'seam_spatial'
               AND p.proname IN ('find_within_degrees', 'find_in_bbox')
             ORDER BY p.proname",
            &[],
        )
        .await
        .expect("query seam_spatial wrapper metadata");
    assert_eq!(rows.len(), 2, "expected 2 seam_spatial wrapper functions");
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

async fn verify_invalid_bounds_and_srid_privileges(
    gw: &Client,
    tenant_b: Uuid,
    inst: Uuid,
    principal: Uuid,
) {
    gw.batch_execute("BEGIN;").await.expect("begin bounds tx");
    set_pooled_ctx(gw, tenant_b, inst, principal).await;
    for sql in [
        "SELECT * FROM seam_spatial.find_within_degrees(200.0, 37.7, 0.1, 10)",
        "SELECT * FROM seam_spatial.find_within_degrees(-122.4, 95.0, 0.1, 10)",
        "SELECT * FROM seam_spatial.find_within_degrees(-122.4, 37.7, -0.5, 10)",
        "SELECT * FROM seam_spatial.find_within_degrees(-122.4, 37.7, 0.0, 10)",
        "SELECT * FROM seam_spatial.find_within_degrees(-122.4, 37.7, 181.0, 10)",
        "SELECT * FROM seam_spatial.find_within_degrees(NULL, 37.7, 0.1, 10)",
        "SELECT * FROM seam_spatial.find_within_degrees('NaN'::double precision, 37.7, 0.1, 10)",
        "SELECT * FROM seam_spatial.find_within_degrees('Infinity'::double precision, 37.7, 0.1, 10)",
        "SELECT * FROM seam_spatial.find_within_degrees('-Infinity'::double precision, 37.7, 0.1, 10)",
        "SELECT * FROM seam_spatial.find_in_bbox(-122.0, 37.0, -122.5, 38.0, 10)",
        "SELECT * FROM seam_spatial.find_in_bbox(-122.5, 38.0, -122.0, 37.0, 10)",
        "SELECT * FROM seam_spatial.find_in_bbox(-122.5, NULL, -122.0, 38.0, 10)",
    ] {
        gw.batch_execute("SAVEPOINT sp_bounds;").await.expect("sp_bounds");
        let err = gw
            .query(sql, &[])
            .await
            .expect_err(&format!("expected 22023 for {sql}"));
        assert_eq!(err.code().map(|c| c.code()), Some("22023"), "for {sql}");
        gw.batch_execute("ROLLBACK TO SAVEPOINT sp_bounds;")
            .await
            .expect("rollback sp_bounds");
    }

    gw.batch_execute("SAVEPOINT sp_srid;").await.expect("sp_srid");
    let err = gw
        .execute(
            "INSERT INTO public.spatial_ref_sys (srid, auth_name, auth_srid, srtext, proj4text)
             VALUES (999999, 'TEST', 999999, '', '')",
            &[],
        )
        .await
        .expect_err("gateway must not insert into public.spatial_ref_sys");
    assert_eq!(err.code().map(|c| c.code()), Some("42501"));
    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_srid;")
        .await
        .expect("rollback sp_srid");
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("rollback bounds tx");
}

async fn seed_spatial_and_b3zl_fixtures(
    db_admin: &Client,
    gw: &Client,
    tenant_a: Uuid,
    tenant_b: Uuid,
    inst: Uuid,
    principal: Uuid,
) -> Uuid {
    gw.batch_execute("BEGIN;").await.expect("begin tenant A seed");
    set_pooled_ctx(gw, tenant_a, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_spatial.geo_asset (tenant_id, app_instance_id, label, geom)
         SELECT $1, $2, 'tenant-a-' || g,
                public.ST_SetSRID(public.ST_MakePoint(-122.4194 + g * 0.0002, 37.7749 + g * 0.0002), 4326)
         FROM pg_catalog.generate_series(1, 120) AS g",
        &[&tenant_a, &inst],
    )
    .await
    .expect("seed 120 tenant A points");
    let bead_a: Uuid = gw
        .query_one(
            "SELECT (b3zl.create_bead('postgis-gate5-bead-a', 'Spatial persistence node', 'alice')).public_id",
            &[],
        )
        .await
        .expect("create tenant A bead")
        .get(0);
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit tenant A seed");

    gw.batch_execute("BEGIN;").await.expect("begin tenant B seed");
    set_pooled_ctx(gw, tenant_b, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_spatial.geo_asset (tenant_id, app_instance_id, label, geom)
         VALUES
             ($1, $2, 'target-1', public.ST_SetSRID(public.ST_MakePoint(-122.4194, 37.7749), 4326)),
             ($1, $2, 'target-2', public.ST_SetSRID(public.ST_MakePoint(-122.4100, 37.7800), 4326))",
        &[&tenant_b, &inst],
    )
    .await
    .expect("seed 2 tenant B points");
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit tenant B seed");

    db_admin
        .batch_execute("ANALYZE seam_spatial.geo_asset;")
        .await
        .expect("analyze geo_asset");
    bead_a
}

fn plan_uses_rls_gist_index(node: &Value) -> bool {
    let is_gist_node = node
        .get("Index Name")
        .and_then(Value::as_str)
        .is_some_and(|n| n == "geo_asset_tenant_geom_gist_idx")
        && node
            .get("Node Type")
            .and_then(Value::as_str)
            .is_some_and(|t| t.contains("Index"));
    if is_gist_node {
        let index_cond = node
            .get("Index Cond")
            .and_then(Value::as_str)
            .unwrap_or("");
        if index_cond.contains("tenant_id") && index_cond.contains("app_instance_id") {
            return true;
        }
    }
    node.get("Plans")
        .and_then(Value::as_array)
        .is_some_and(|plans| plans.iter().any(plan_uses_rls_gist_index))
}

fn plan_filters_predicate_post_barrier(node: &Value, fn_needle: &str) -> bool {
    let in_filter = node
        .get("Filter")
        .and_then(Value::as_str)
        .is_some_and(|f| f.to_ascii_lowercase().contains(fn_needle));
    if in_filter {
        return true;
    }
    node.get("Plans")
        .and_then(Value::as_array)
        .is_some_and(|plans| plans.iter().any(|p| plan_filters_predicate_post_barrier(p, fn_needle)))
}

async fn verify_rls_and_composite_gist(
    gw: &Client,
    tenant_b: Uuid,
    inst: Uuid,
    principal: Uuid,
) {
    // Fail-closed A2: no tenant context returns 0 rows.
    let no_ctx = gw
        .query("SELECT public_id FROM seam_spatial.geo_asset", &[])
        .await
        .expect("query without tenant context");
    assert!(no_ctx.is_empty(), "query without tenant context must return 0 rows");

    // Cross-app_instance_id isolation within the same tenant_id returns 0 rows.
    let other_inst = Uuid::now_v7();
    gw.batch_execute("BEGIN;").await.expect("begin cross-instance tx");
    set_pooled_ctx(gw, tenant_b, other_inst, principal).await;
    let other_inst_rows = gw
        .query(
            "SELECT label FROM seam_spatial.find_within_degrees(-122.4194, 37.7749, 0.1, 20)",
            &[],
        )
        .await
        .expect("cross-instance find_within_degrees");
    assert!(
        other_inst_rows.is_empty(),
        "same tenant with different app_instance_id must see 0 rows"
    );
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("rollback cross-instance tx");

    gw.batch_execute("BEGIN;").await.expect("begin rls spatial tx");
    set_pooled_ctx(gw, tenant_b, inst, principal).await;

    let within: Vec<String> = gw
        .query(
            "SELECT label FROM seam_spatial.find_within_degrees(-122.4194, 37.7749, 0.1, 20)",
            &[],
        )
        .await
        .expect("find_within_degrees")
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(within, vec!["target-1", "target-2"], "find_within_degrees tenant isolation");

    let bbox: Vec<String> = gw
        .query(
            "SELECT label FROM seam_spatial.find_in_bbox(-122.5, 37.7, -122.3, 37.85, 20)",
            &[],
        )
        .await
        .expect("find_in_bbox")
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(bbox, vec!["target-1", "target-2"], "find_in_bbox tenant isolation");

    gw.batch_execute("SET LOCAL enable_seqscan = off;")
        .await
        .expect("disable seqscan");
    for (name, fn_needle, sql) in [
        (
            "ST_DWithin",
            "st_dwithin",
            "EXPLAIN (FORMAT JSON)
             SELECT public_id FROM seam_spatial.geo_asset
             WHERE public.ST_DWithin(geom, public.ST_SetSRID(public.ST_MakePoint(-122.4194, 37.7749), 4326), 0.1)",
        ),
        (
            "ST_Intersects",
            "st_intersects",
            "EXPLAIN (FORMAT JSON)
             SELECT public_id FROM seam_spatial.geo_asset
             WHERE public.ST_Intersects(geom, public.ST_MakeEnvelope(-122.5, 37.7, -122.3, 37.85, 4326))",
        ),
    ] {
        let plan: Value = gw
            .query_one(sql, &[])
            .await
            .unwrap_or_else(|e| panic!("explain {name}: {e}"))
            .get(0);
        let root_plan = plan
            .as_array()
            .and_then(|a| a.first())
            .and_then(|entry| entry.get("Plan"))
            .expect("EXPLAIN JSON root Plan node");
        // Under FORCE RLS, PG 19 keeps non-LEAKPROOF PostGIS operators (&&, st_dwithin, st_intersects)
        // in Filter after pruning (tenant_id, app_instance_id) via geo_asset_tenant_geom_gist_idx.
        assert!(
            plan_uses_rls_gist_index(root_plan),
            "{name} must prune (tenant_id, app_instance_id) via geo_asset_tenant_geom_gist_idx, got: {plan}"
        );
        assert!(
            plan_filters_predicate_post_barrier(root_plan, fn_needle),
            "{name} must apply {fn_needle} in Filter after the FORCE RLS barrier, got: {plan}"
        );
    }

    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("rollback rls spatial tx");
}

async fn verify_gate5_clean_removal(
    db_admin: &Client,
    gw: &Client,
    tenant_a: Uuid,
    inst: Uuid,
    principal: Uuid,
    bead_a: Uuid,
) {
    db_admin
        .batch_execute("DROP SCHEMA seam_spatial CASCADE; DROP EXTENSION postgis CASCADE;")
        .await
        .expect("drop seam_spatial and postgis cleanly");

    let postgis_left: i64 = db_admin
        .query_one(
            "SELECT count(*) FROM pg_catalog.pg_extension WHERE extname = 'postgis'",
            &[],
        )
        .await
        .expect("count postgis extension")
        .get(0);
    assert_eq!(postgis_left, 0, "postgis extension must be removed");

    let ns_left: i64 = db_admin
        .query_one(
            "SELECT count(*) FROM pg_catalog.pg_namespace WHERE nspname = 'seam_spatial'",
            &[],
        )
        .await
        .expect("count seam_spatial namespace")
        .get(0);
    assert_eq!(ns_left, 0, "seam_spatial schema must be removed");

    let srs_left: Option<String> = db_admin
        .query_one("SELECT pg_catalog.to_regclass('public.spatial_ref_sys')::text", &[])
        .await
        .expect("check spatial_ref_sys removed")
        .get(0);
    assert!(srs_left.is_none(), "public.spatial_ref_sys must be removed");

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

    let core_contracts: i64 = db_admin
        .query_one("SELECT count(*) FROM runtime.contract_metadata", &[])
        .await
        .expect("core runtime.contract_metadata intact")
        .get(0);
    assert!(core_contracts >= 7, "core runtime.contract_metadata must remain intact");

    gw.batch_execute("BEGIN;").await.expect("begin post-drop b3zl tx");
    set_pooled_ctx(gw, tenant_a, inst, principal).await;
    let hits = gw
        .query(
            "SELECT bead_id FROM b3zl.search_beads('Spatial persistence'::b3zl.search_query, 0.1)",
            &[],
        )
        .await
        .expect("b3zl.search_beads must still work after dropping PostGIS");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].get::<_, Uuid>(0), bead_a);
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup post-drop b3zl tx");
}

async fn verify_offboarding_clears_and_blocks_spatial(
    db_admin: &Client,
    gw: &Client,
    migration_dsn: &str,
    tenant_b: Uuid,
    inst: Uuid,
    principal: Uuid,
) {
    let victim = Uuid::now_v7();
    gw.batch_execute("BEGIN;").await.expect("begin victim seed");
    set_pooled_ctx(gw, victim, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_spatial.geo_asset (tenant_id, app_instance_id, label, geom)
         VALUES
             ($1, $2, 'victim-home', public.ST_SetSRID(public.ST_MakePoint(-122.42, 37.77), 4326)),
             ($1, $2, 'victim-work', public.ST_SetSRID(public.ST_MakePoint(-122.40, 37.79), 4326))",
        &[&victim, &inst],
    )
    .await
    .expect("seed victim spatial rows");
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit victim seed");

    let out = Command::new(dba_ops_bin())
        .args([
            "tenant",
            "offboard",
            "--dsn",
            migration_dsn,
            "--tenant-id",
            &victim.to_string(),
            "--confirm-shred",
        ])
        .output()
        .expect("invoke dba-ops tenant offboard");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "dba-ops tenant offboard failed: stdout={stdout}\nstderr={stderr}"
    );
    let cert: Value = serde_json::from_str(&stdout).expect("parse OffboardingCertificate JSON");
    assert_eq!(cert["ok"], Value::Bool(true));
    assert!(
        cert["heads_scrubbed"].as_i64().unwrap_or(0) >= 2,
        "expected >= 2 scrubbed spatial rows, got: {cert}"
    );

    let victim_left: i64 = db_admin
        .query_one(
            "SELECT count(*) FROM seam_spatial.geo_asset WHERE tenant_id = $1",
            &[&victim],
        )
        .await
        .expect("count victim spatial rows after offboard")
        .get(0);
    assert_eq!(victim_left, 0, "offboarding must remove all victim spatial rows");

    let tenant_b_left: i64 = db_admin
        .query_one(
            "SELECT count(*) FROM seam_spatial.geo_asset WHERE tenant_id = $1",
            &[&tenant_b],
        )
        .await
        .expect("count tenant_b spatial rows after offboard")
        .get(0);
    assert_eq!(tenant_b_left, 2, "offboarding victim must not affect other tenants");

    gw.batch_execute("BEGIN;").await.expect("begin post-offboard write");
    set_pooled_ctx(gw, victim, inst, principal).await;
    let err = gw
        .execute(
            "INSERT INTO seam_spatial.geo_asset (tenant_id, app_instance_id, label, geom)
             VALUES ($1, $2, 'restored-home', public.ST_SetSRID(public.ST_MakePoint(-122.42, 37.77), 4326))",
            &[&victim, &inst],
        )
        .await
        .expect_err("offboarded tenant must not write new spatial rows");
    assert_eq!(err.code().map(|c| c.code()), Some("P0016"));
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("rollback post-offboard write");
}

#[tokio::test]
#[ignore = "opt-in S-1029 PostGIS GPL-2.0+ seam lane (run with --ignored against PGAAF_POSTGIS_DSN)"]
async fn s1029_postgis_gpl_seam_gate4_and_gate5_falsifiers() {
    let base_dsn = postgis_dsn();
    let admin = connect(&base_dsn).await;
    let db_admin = setup_postgis_db(&admin, &base_dsn).await;
    let migration_dsn = dsn_for_db(&base_dsn, POSTGIS_DB);
    let gw_dsn = dsn_for_role(&base_dsn, "pgaaf_gateway_role", &gateway_password(), POSTGIS_DB);
    let gw = connect(&gw_dsn).await;

    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let inst = Uuid::now_v7();
    let principal = Uuid::now_v7();

    verify_isolation_and_plpgsql_check(&db_admin).await;
    verify_invalid_bounds_and_srid_privileges(&gw, tenant_b, inst, principal).await;
    let bead_a = seed_spatial_and_b3zl_fixtures(&db_admin, &gw, tenant_a, tenant_b, inst, principal).await;
    verify_rls_and_composite_gist(&gw, tenant_b, inst, principal).await;
    verify_offboarding_clears_and_blocks_spatial(&db_admin, &gw, &migration_dsn, tenant_b, inst, principal).await;
    verify_gate5_clean_removal(&db_admin, &gw, tenant_a, inst, principal, bead_a).await;
}
