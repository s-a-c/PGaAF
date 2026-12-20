#![forbid(unsafe_code)]

use pgaaf_conformance::{gateway_password, operator_password, worker_password};
use std::path::PathBuf;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

const SEAMS_DB: &str = "pgaaf_seams_verify";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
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

#[tokio::test]
#[ignore = "opt-in S-1014 optional seams lane (run with --ignored against PGAAF_SEAMS_DSN)"]
async fn s1014_wave1_optional_seams_gate4_and_gate5_falsifiers() {
    let base_dsn = seams_dsn();
    let admin = connect(&base_dsn).await;

    // 1. Verify shared_preload_libraries includes pgaudit and pg_partman_bgw
    let preloaded: String = admin
        .query_one("SHOW shared_preload_libraries", &[])
        .await
        .expect("show shared_preload_libraries")
        .get(0);
    assert!(
        preloaded.contains("pgaudit") && preloaded.contains("pg_partman_bgw"),
        "expected pgaudit and pg_partman_bgw in shared_preload_libraries, got: {preloaded}"
    );

    // 2. Create fresh verification database with Core kernel + Wave 1 seams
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

    let db_admin = connect(&dsn_for_db(&base_dsn, SEAMS_DB)).await;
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

    // 3. Verify all Wave 1 optional extensions exist in pg_extension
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

    // 4. Gate 4 falsifier: pgvector under FORCE RLS + SECURITY INVOKER iterative scan (A2)
    let gw = connect(&dsn_for_role(
        &base_dsn,
        "pgaaf_gateway_role",
        &gateway_password(),
        SEAMS_DB,
    ))
    .await;

    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let inst = Uuid::now_v7();
    let principal = Uuid::now_v7();

    gw.batch_execute("BEGIN;").await.expect("begin vector tx");
    set_pooled_ctx(&gw, tenant_a, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_vector.document_embedding (tenant_id, app_instance_id, title, embedding)
         VALUES ($1, $2, 'Tenant A Vector', '[1,0,0]'::public.vector)",
        &[&tenant_a, &inst],
    )
    .await
    .expect("insert tenant A vector");

    let hits_a = gw
        .query(
            "SELECT title FROM seam_vector.search_similar('[1,0,0]'::public.vector, 5)",
            &[],
        )
        .await
        .expect("search as tenant A");
    assert_eq!(hits_a.len(), 1, "tenant A must see its own vector");
    let title_a: String = hits_a[0].get(0);
    assert_eq!(title_a, "Tenant A Vector");

    // Tenant B must see 0 vectors from Tenant A
    set_pooled_ctx(&gw, tenant_b, inst, principal).await;
    let hits_b = gw
        .query(
            "SELECT title FROM seam_vector.search_similar('[1,0,0]'::public.vector, 5)",
            &[],
        )
        .await
        .expect("search as tenant B");
    assert_eq!(
        hits_b.len(),
        0,
        "tenant B must see 0 vectors from tenant A under FORCE RLS"
    );
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup vector tx");

    // 4b. Wave 6 Gate 4 falsifier: B3ZL pgvector seam under FORCE RLS + SECURITY INVOKER (0527 q4)
    gw.batch_execute("BEGIN;").await.expect("begin b3zl vector tx");
    set_pooled_ctx(&gw, tenant_a, inst, principal).await;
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

    let b3zl_hits_a = gw
        .query(
            "SELECT bead_id, label::text FROM seam_vector.search_similar_beads('[1,0,0]'::public.vector, 5)",
            &[],
        )
        .await
        .expect("search_similar_beads as tenant A");
    assert_eq!(b3zl_hits_a.len(), 1, "tenant A must see its own bead embedding");
    assert_eq!(b3zl_hits_a[0].get::<_, Uuid>(0), bead_a);
    assert_eq!(b3zl_hits_a[0].get::<_, String>(1), "Semantic lattice node");

    // Tenant B must see 0 B3ZL bead embeddings from Tenant A
    set_pooled_ctx(&gw, tenant_b, inst, principal).await;
    let b3zl_hits_b = gw
        .query(
            "SELECT bead_id FROM seam_vector.search_similar_beads('[1,0,0]'::public.vector, 5)",
            &[],
        )
        .await
        .expect("search_similar_beads as tenant B");
    assert_eq!(
        b3zl_hits_b.len(),
        0,
        "tenant B must see 0 B3ZL bead embeddings from tenant A under FORCE RLS"
    );
    gw.batch_execute("COMMIT; RESET ALL;")
        .await
        .expect("commit b3zl bead for Gate 5 persistence check");

    // 5. Gate 4 falsifier: pg_partman leaf partitions enforce A3 ENABLE ALWAYS trigger (P0007)
    gw.batch_execute("BEGIN;").await.expect("begin partman tx");
    set_pooled_ctx(&gw, tenant_a, inst, principal).await;
    gw.execute(
        "INSERT INTO seam_partman.audit_fact (tenant_id, app_instance_id, recorded_at, payload_hash)
         VALUES ($1, $2, now(), public.digest('fact-1', 'sha256'))",
        &[&tenant_a, &inst],
    )
    .await
    .expect("insert into pg_partman managed A3 ledger");

    gw.batch_execute("SAVEPOINT sp_del;").await.expect("sp_del");
    let gw_del_err = gw
        .execute("DELETE FROM seam_partman.audit_fact", &[])
        .await
        .expect_err("gateway DELETE on A3 ledger must fail");
    assert_eq!(
        gw_del_err.code().map(|c| c.code()),
        Some("42501"),
        "gateway DELETE must fail with 42501"
    );
    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_del; COMMIT; RESET ALL;")
        .await
        .expect("commit partman fact");

    // Superuser even under session_replication_role = replica must hit P0007 (ENABLE ALWAYS)
    db_admin
        .batch_execute("BEGIN; SET LOCAL session_replication_role = replica;")
        .await
        .expect("begin replica tx");
    let su_del_err = db_admin
        .execute("DELETE FROM seam_partman.audit_fact", &[])
        .await
        .expect_err("superuser DELETE under replica role must hit P0007");
    assert_eq!(
        su_del_err.code().map(|c| c.code()),
        Some("P0007"),
        "A3 ENABLE ALWAYS trigger must raise P0007 on pg_partman child partition"
    );
    db_admin
        .batch_execute("ROLLBACK;")
        .await
        .expect("rollback replica tx");

    // 6. Gate 5 containment: removing all seams leaves Core runtime + desk intact
    db_admin
        .batch_execute(
            "DROP SCHEMA seam_vector CASCADE;
             DROP SCHEMA seam_partman CASCADE;
             DROP EXTENSION pg_partman CASCADE;
             DROP SCHEMA partman CASCADE;
             DROP EXTENSION vector CASCADE;
             DROP EXTENSION pgaudit CASCADE;
             DROP EXTENSION ltree CASCADE;
             DROP EXTENSION pgcrypto CASCADE;",
        )
        .await
        .expect("drop optional seams cleanly");

    let core_contracts: i64 = db_admin
        .query_one("SELECT count(*) FROM runtime.contract_metadata", &[])
        .await
        .expect("core runtime.contract_metadata intact after seam removal")
        .get(0);
    assert!(
        core_contracts >= 7,
        "core runtime.contract_metadata must remain intact after Gate 5 seam removal"
    );

    // Gate 5 containment for B3ZL: b3zl.bead and Core pg_trgm b3zl.search_beads remain intact after dropping seam_vector + vector
    gw.batch_execute("BEGIN;").await.expect("begin post-drop b3zl tx");
    set_pooled_ctx(&gw, tenant_a, inst, principal).await;
    let trgm_after_drop = gw
        .query(
            "SELECT bead_id, label::text FROM b3zl.search_beads('Semantic lattice'::b3zl.search_query, 0.1)",
            &[],
        )
        .await
        .expect("b3zl.search_beads must still work after dropping seam_vector + vector");
    assert_eq!(
        trgm_after_drop.len(),
        1,
        "b3zl Core pg_trgm search must remain intact after Gate 5 seam removal"
    );
    assert_eq!(trgm_after_drop[0].get::<_, Uuid>(0), bead_a);
    gw.batch_execute("ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup post-drop b3zl tx");
}
