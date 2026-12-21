#![forbid(unsafe_code)]

use pgaaf_conformance::harness::{MultiAppEnv, dsn_for_role, workspace_root};
use pgaaf_conformance::{gateway_password, operator_password, primary_dsn};
use pgaaf_decision_b3zl::generated::FORMA_IR_SHA256 as B3ZL_IR_SHA256;
use pgaaf_foundation::{IDEMPOTENCY_KEY_HEADER, MCP_SESSION_ID_HEADER, estimate_mcp_tokens};
use pgaaf_surface_mcp::MCP_CORE_TOKEN_CAP;
use serde_json::{Value, json};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

struct Wave6Env(MultiAppEnv);

impl std::ops::Deref for Wave6Env {
    type Target = MultiAppEnv;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Wave6Env {
    async fn start() -> Self {
        Self(MultiAppEnv::start("pgaaf_w6", [0x66; 32], "pgaaf-wave6-ed25519-1").await)
    }

    async fn teardown(self) {
        self.0.teardown().await;
    }
}

async fn connect_raw(dsn: &str) -> Client {
    let (client, connection) = tokio_postgres::connect(dsn, NoTls)
        .await
        .unwrap_or_else(|e| panic!("connect to {dsn} failed: {e}"));
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave6_b3zl_cycles_period_fks_trgm_search_and_pg19_guard() {
    let env = Wave6Env::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    // 1. plpgsql_check_function across all PL/pgSQL functions in atelier and b3zl -> 0 errors
    let check_errors: Vec<String> = env
        .admin
        .query(
            "SELECT p.oid::regprocedure::text || ': ' || msg
             FROM pg_proc p
             JOIN pg_namespace n ON n.oid = p.pronamespace
             JOIN pg_language l ON l.oid = p.prolang
             CROSS JOIN LATERAL plpgsql_check_function(p.oid, fatal_errors => true) AS msg
             WHERE n.nspname IN ('atelier', 'b3zl')
               AND l.lanname = 'plpgsql'
               AND p.prorettype <> 'trigger'::regtype",
            &[],
        )
        .await
        .expect("run plpgsql_check on atelier and b3zl")
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .collect();
    assert!(
        check_errors.is_empty(),
        "plpgsql_check reported errors in atelier/b3zl: {check_errors:?}"
    );

    // 2. v_contract_realization parity across all contracts
    let all_matched: bool = env
        .admin
        .query_one(
            "SELECT pg_catalog.bool_and(constraint_hash_matches) FROM runtime.v_contract_realization",
            &[],
        )
        .await
        .expect("query v_contract_realization")
        .get(0);
    assert!(
        all_matched,
        "v_contract_realization.constraint_hash_matches must be true for all contracts"
    );

    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let actor = Uuid::now_v7();
    let jwt_a = env
        .idp
        .mint_jwt(tenant_a, instance, actor, &["b3zl_operator", "b3zl_viewer"], 1);
    let jwt_b = env
        .idp
        .mint_jwt(tenant_b, instance, actor, &["b3zl_operator", "b3zl_viewer"], 1);

    // 3. Create 4 beads in Tenant A: A, B, C, D
    let mut bead_ids = Vec::new();
    for (idx, label) in [
        "Lattice compiler kernel",
        "Temporal schedule engine",
        "Fuzzy trigram matcher",
        "Diamond convergence node",
    ]
    .into_iter()
    .enumerate()
    {
        let resp: Value = http
            .post(format!("{base}/v3/commands/b3zl.create_bead"))
            .bearer_auth(&jwt_a)
            .header(
                IDEMPOTENCY_KEY_HEADER,
                format!("w6-bead-{idx}-{}", Uuid::now_v7()),
            )
            .json(&json!({ "label": label, "owner": "alice" }))
            .send()
            .await
            .expect("create bead")
            .json()
            .await
            .expect("bead json");
        bead_ids.push(
            resp["public_id"]
                .as_str()
                .expect("bead public_id")
                .to_string(),
        );
    }
    let (a, b, c, d) = (&bead_ids[0], &bead_ids[1], &bead_ids[2], &bead_ids[3]);

    // 4. Directed DAG links: A -> B -> C, diamond A -> D -> C
    for (src, dst, rel) in [
        (a, b, "depends_on"),
        (b, c, "blocks"),
        (a, d, "refines"),
        (d, c, "depends_on"),
    ] {
        let link_key = format!("w6-link-{}", Uuid::now_v7());
        let resp = http
            .post(format!("{base}/v3/commands/b3zl.link_beads"))
            .bearer_auth(&jwt_a)
            .header(IDEMPOTENCY_KEY_HEADER, &link_key)
            .json(&json!({
                "source_bead_id": src,
                "target_bead_id": dst,
                "relation": rel
            }))
            .send()
            .await
            .expect("POST valid link_beads");
        assert_eq!(resp.status().as_u16(), 202, "valid DAG link must succeed");
        let first_body: Value = resp.json().await.expect("first link_beads json");

        // Retrying the exact same link with the same idempotency key must replay cleanly (200, replayed=true)
        let replay_resp = http
            .post(format!("{base}/v3/commands/b3zl.link_beads"))
            .bearer_auth(&jwt_a)
            .header(IDEMPOTENCY_KEY_HEADER, &link_key)
            .json(&json!({
                "source_bead_id": src,
                "target_bead_id": dst,
                "relation": rel
            }))
            .send()
            .await
            .expect("POST replay link_beads");
        assert_eq!(
            replay_resp.status().as_u16(),
            200,
            "idempotent retry of b3zl.link_beads must succeed with 200 replay"
        );
        let replay_body: Value = replay_resp.json().await.expect("replay link_beads json");
        assert_eq!(replay_body["replayed"], json!(true));
        assert_eq!(replay_body["public_id"], first_body["public_id"]);
    }

    // 5. Multi-hop cycle C -> A via directed relation must fail with 422 (P0001)
    let cycle_resp = http
        .post(format!("{base}/v3/commands/b3zl.link_beads"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-cycle-{}", Uuid::now_v7()))
        .json(&json!({
            "source_bead_id": c,
            "target_bead_id": a,
            "relation": "depends_on"
        }))
        .send()
        .await
        .expect("POST cyclic link_beads");
    assert_eq!(
        cycle_resp.status().as_u16(),
        422,
        "multi-hop cycle C -> A must fail closed with 422 (P0001)"
    );

    // 6. Direct-SQL PG 19 Commit guard check (bypassing Rust Decide): C -> A must still raise P0001!
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), &env.db_name);
    let gw_sql = connect_raw(&gw_dsn).await;
    gw_sql.batch_execute("BEGIN;").await.expect("begin direct pg cycle test");
    gw_sql
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'b3zl_operator', true)",
            &[&tenant_a.to_string(), &instance.to_string(), &actor.to_string()],
        )
        .await
        .expect("set pooled ctx");
    let c_uuid = Uuid::parse_str(c).expect("c uuid");
    let a_uuid = Uuid::parse_str(a).expect("a uuid");
    let pg_cycle_err = gw_sql
        .query_one(
            "SELECT b3zl.link_beads('direct-sql-cycle-key', $1, $2, 'depends_on'::b3zl.relation_kind)",
            &[&c_uuid, &a_uuid],
        )
        .await
        .expect_err("PG 19 commit-time WITH RECURSIVE CYCLE guard must reject C -> A");
    assert_eq!(
        pg_cycle_err.code().map(|e| e.code()),
        Some("P0001"),
        "PG 19 cycle guard must raise P0001"
    );
    gw_sql.batch_execute("ROLLBACK;").await.expect("rollback direct pg cycle test");

    // 7. Symmetric relates_to from C -> A is allowed
    let relates_resp = http
        .post(format!("{base}/v3/commands/b3zl.link_beads"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-rel-{}", Uuid::now_v7()))
        .json(&json!({
            "source_bead_id": c,
            "target_bead_id": a,
            "relation": "relates_to"
        }))
        .send()
        .await
        .expect("POST relates_to link_beads");
    assert_eq!(
        relates_resp.status().as_u16(),
        202,
        "symmetric relates_to link must be allowed even when directed path exists"
    );

    // 8. Duplicate edge A -> B (depends_on) must fail with 409 (23505)
    let dup_resp = http
        .post(format!("{base}/v3/commands/b3zl.link_beads"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-dup-{}", Uuid::now_v7()))
        .json(&json!({
            "source_bead_id": a,
            "target_bead_id": b,
            "relation": "depends_on"
        }))
        .send()
        .await
        .expect("POST duplicate link_beads");
    assert_eq!(
        dup_resp.status().as_u16(),
        409,
        "duplicate directed link must fail with 409 Conflict (23505)"
    );

    // 9. Missing bead FK must fail with 422 (23503)
    let missing_fk = http
        .post(format!("{base}/v3/commands/b3zl.link_beads"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-fk-{}", Uuid::now_v7()))
        .json(&json!({
            "source_bead_id": a,
            "target_bead_id": Uuid::now_v7(),
            "relation": "depends_on"
        }))
        .send()
        .await
        .expect("POST missing target bead link_beads");
    assert_eq!(
        missing_fk.status().as_u16(),
        422,
        "link to nonexistent bead must fail with 422 (23503)"
    );

    // 10. list_reachable_beads from A returns B, C, D (3 reachable nodes, no duplicates)
    let reachable: Value = http
        .get(format!("{base}/v3/queries/b3zl.list_reachable_beads?bead_id={a}"))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("GET list_reachable_beads")
        .json()
        .await
        .expect("reachable json");
    let reachable_arr = reachable.as_array().expect("reachable array");
    assert_eq!(
        reachable_arr.len(),
        3,
        "A reaches B, C, D (3 unique beads), got: {reachable}"
    );

    // 11. FOREIGN KEY ... PERIOD temporal links (`b3zl.warp_link`, NO ACTION) + DB CHECK distinct endpoints
    for (bead_id, window) in [
        (a, "[2026-09-01 08:00:00+00, 2026-09-01 12:00:00+00)"),
        (b, "[2026-09-01 09:00:00+00, 2026-09-01 13:00:00+00)"),
    ] {
        let resp = http
            .post(format!("{base}/v3/commands/b3zl.schedule_warp"))
            .bearer_auth(&jwt_a)
            .header(IDEMPOTENCY_KEY_HEADER, format!("w6-warp-{}", Uuid::now_v7()))
            .json(&json!({
                "bead_id": bead_id,
                "scheduled_during": window,
                "strand": "primary"
            }))
            .send()
            .await
            .expect("POST schedule_warp");
        assert_eq!(resp.status().as_u16(), 201);
    }

    // Valid sub-interval contained in both A [08..12) and B [09..13) -> [09:30..11:30)
    let ok_wl = http
        .post(format!("{base}/v3/commands/b3zl.schedule_warp_link"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-wl-ok-{}", Uuid::now_v7()))
        .json(&json!({
            "source_bead_id": a,
            "target_bead_id": b,
            "relation": "depends_on",
            "valid_during": "[2026-09-01 09:30:00+00, 2026-09-01 11:30:00+00)"
        }))
        .send()
        .await
        .expect("POST valid schedule_warp_link");
    assert_eq!(
        ok_wl.status().as_u16(),
        201,
        "valid PERIOD-contained warp_link must succeed"
    );

    // Out-of-range sub-interval [08:30..10:00) violates B's warp_window [09:00..13:00) -> 422 (23503)
    let bad_wl = http
        .post(format!("{base}/v3/commands/b3zl.schedule_warp_link"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-wl-bad-{}", Uuid::now_v7()))
        .json(&json!({
            "source_bead_id": a,
            "target_bead_id": b,
            "relation": "blocks",
            "valid_during": "[2026-09-01 08:30:00+00, 2026-09-01 10:00:00+00)"
        }))
        .send()
        .await
        .expect("POST out-of-range schedule_warp_link");
    assert_eq!(
        bad_wl.status().as_u16(),
        422,
        "out-of-range warp_link must fail with 422 (PG 19 FOREIGN KEY ... PERIOD 23503)"
    );

    // Direct SQL INSERT into b3zl.warp_link with identical endpoints must fail with 23514 (CHECK constraint)
    gw_sql.batch_execute("BEGIN;").await.expect("begin direct warp_link self check");
    gw_sql
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'b3zl_operator', true)",
            &[&tenant_a.to_string(), &instance.to_string(), &actor.to_string()],
        )
        .await
        .expect("set pooled ctx for warp_link check");
    let self_wl_err = gw_sql
        .execute(
            "INSERT INTO b3zl.warp_link (tenant_id, app_instance_id, source_bead_id, target_bead_id, relation, valid_during) \
             VALUES ($1, $2, $3, $3, 'depends_on'::b3zl.relation_kind, '[2026-09-01 09:30:00+00, 2026-09-01 11:30:00+00)'::runtime.bounded_tstzrange)",
            &[&tenant_a, &instance, &a_uuid],
        )
        .await
        .expect_err("direct SQL self-link on b3zl.warp_link must fail CHECK constraint");
    assert_eq!(
        self_wl_err.code().map(|e| e.code()),
        Some("23514"),
        "b3zl.warp_link self-link must raise SQLSTATE 23514 (check_violation)"
    );
    gw_sql.batch_execute("ROLLBACK;").await.expect("rollback direct warp_link self check");

    let warp_links: Value = http
        .get(format!("{base}/v3/queries/b3zl.list_warp_links"))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("GET list_warp_links")
        .json()
        .await
        .expect("warp_links json");
    assert_eq!(warp_links.as_array().map(Vec::len), Some(1));

    // 12. Core pg_trgm fuzzy search (`b3zl.search_beads`) + FORCE RLS cross-tenant isolation
    let search_hits: Value = http
        .get(format!(
            "{base}/v3/queries/b3zl.search_beads?query=trigram+matcher&min_similarity=0.15"
        ))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("GET search_beads")
        .json()
        .await
        .expect("search_beads json");
    let hits_arr = search_hits.as_array().expect("search hits array");
    assert!(
        !hits_arr.is_empty(),
        "pg_trgm search_beads must match 'Fuzzy trigram matcher'"
    );
    assert_eq!(hits_arr[0]["bead_id"].as_str(), Some(c.as_str()));

    let tenant_b_hits: Value = http
        .get(format!(
            "{base}/v3/queries/b3zl.search_beads?query=trigram+matcher&min_similarity=0.15"
        ))
        .bearer_auth(&jwt_b)
        .send()
        .await
        .expect("GET search_beads as tenant B")
        .json()
        .await
        .expect("tenant B search json");
    assert_eq!(
        tenant_b_hits.as_array().map(Vec::len),
        Some(0),
        "Tenant B must see 0 beads from Tenant A via search_beads under FORCE RLS"
    );

    // 13. Verify bead_label_trgm_idx (tenant-scoped composite GiST) is chosen by PG 19's default
    //     planner under FORCE RLS via OPERATOR(public.%), respects caller thresholds, and restores
    //     caller's pg_trgm.similarity_threshold GUC on exit.
    let bench_tenant = Uuid::now_v7();
    env.admin
        .execute(
            "INSERT INTO b3zl.bead (tenant_id, app_instance_id, label, created_by) \
             SELECT $1, $2, (md5(g::text) || ' ' || md5((g * 7)::text))::b3zl.bead_label, $3 \
             FROM generate_series(1, 1000) g",
            &[&bench_tenant, &instance, &actor],
        )
        .await
        .expect("seed 1000 bench_tenant beads for EXPLAIN");
    env.admin
        .execute(
            "INSERT INTO b3zl.bead (tenant_id, app_instance_id, label, created_by) \
             VALUES ($1, $2, 'Fuzzy trigram matcher'::b3zl.bead_label, $3)",
            &[&bench_tenant, &instance, &actor],
        )
        .await
        .expect("seed matching bench_tenant bead");
    env.admin
        .batch_execute("ANALYZE b3zl.bead;")
        .await
        .expect("analyze b3zl.bead");

    gw_sql
        .batch_execute("BEGIN;")
        .await
        .expect("begin trgm explain & threshold test");
    gw_sql
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'b3zl_viewer', true)",
            &[&bench_tenant.to_string(), &instance.to_string(), &actor.to_string()],
        )
        .await
        .expect("set pooled ctx for bench_tenant EXPLAIN");
    let plan_json: Value = gw_sql
        .query_one(
            "EXPLAIN (FORMAT JSON) \
             SELECT b.public_id FROM b3zl.bead b \
             WHERE b.label::text OPERATOR(public.%) 'trigram matcher'::text",
            &[],
        )
        .await
        .expect("explain trgm predicate")
        .get(0);
    let plan_str = plan_json.to_string();
    assert!(
        plan_str.contains("bead_label_trgm_idx") && plan_str.contains("Index Cond"),
        "expected Index Scan/Cond using bead_label_trgm_idx in EXPLAIN plan, got: {plan_str}"
    );
    gw_sql
        .execute(
            "SELECT set_config('app.tenant_id', $1, true)",
            &[&tenant_a.to_string()],
        )
        .await
        .expect("switch pooled ctx back to tenant_a");
    let before_thr: String = gw_sql
        .query_one("SELECT current_setting('pg_trgm.similarity_threshold')", &[])
        .await
        .expect("read before threshold")
        .get(0);
    let low_thr_rows = gw_sql
        .query(
            "SELECT bead_id FROM b3zl.search_beads('trigram matcher'::b3zl.search_query, 0.05::real)",
            &[],
        )
        .await
        .expect("search_beads low threshold");
    assert!(
        !low_thr_rows.is_empty(),
        "search_beads with min_similarity=0.05 must return matches"
    );
    let high_thr_rows = gw_sql
        .query(
            "SELECT bead_id FROM b3zl.search_beads('trigram matcher'::b3zl.search_query, 0.99::real)",
            &[],
        )
        .await
        .expect("search_beads high threshold");
    assert!(
        high_thr_rows.is_empty(),
        "search_beads with min_similarity=0.99 must filter out partial matches"
    );
    let after_thr: String = gw_sql
        .query_one("SELECT current_setting('pg_trgm.similarity_threshold')", &[])
        .await
        .expect("read after threshold")
        .get(0);
    assert_eq!(
        before_thr, after_thr,
        "b3zl.search_beads must not leak pg_trgm.similarity_threshold to caller"
    );
    gw_sql
        .batch_execute("ROLLBACK;")
        .await
        .expect("rollback trgm test");

    // 14. DAG guard rejects REPEATABLE READ on acyclic relations (0A000) while allowing relates_to,
    //     and SERIALIZABLE SSI prevents concurrent stale-snapshot cycles.
    let d_uuid = Uuid::parse_str(d).expect("d uuid");
    gw_sql
        .batch_execute("BEGIN ISOLATION LEVEL REPEATABLE READ;")
        .await
        .expect("begin repeatable read acyclic test");
    gw_sql
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'b3zl_operator', true)",
            &[&tenant_a.to_string(), &instance.to_string(), &actor.to_string()],
        )
        .await
        .expect("set pooled ctx for repeatable read acyclic");
    let rr_err = gw_sql
        .query_one(
            "SELECT b3zl.link_beads('rr-acyclic-key', $1, $2, 'depends_on'::b3zl.relation_kind)",
            &[&c_uuid, &d_uuid],
        )
        .await
        .expect_err("REPEATABLE READ must be rejected by DAG cycle guard");
    assert_eq!(
        rr_err.code().map(|e| e.code()),
        Some("0A000"),
        "REPEATABLE READ DAG guard must raise SQLSTATE 0A000"
    );
    gw_sql
        .batch_execute("ROLLBACK;")
        .await
        .expect("rollback repeatable read acyclic");

    gw_sql
        .batch_execute("BEGIN ISOLATION LEVEL REPEATABLE READ;")
        .await
        .expect("begin repeatable read relates_to test");
    gw_sql
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'b3zl_operator', true)",
            &[&tenant_a.to_string(), &instance.to_string(), &actor.to_string()],
        )
        .await
        .expect("set pooled ctx for repeatable read relates_to");
    gw_sql
        .query_one(
            "SELECT b3zl.link_beads('rr-relates-key', $1, $2, 'relates_to'::b3zl.relation_kind)",
            &[&c_uuid, &d_uuid],
        )
        .await
        .expect("non-acyclic relates_to must remain allowed under REPEATABLE READ");
    gw_sql
        .batch_execute("ROLLBACK;")
        .await
        .expect("rollback repeatable read relates_to");

    // Concurrent SERIALIZABLE stale-snapshot cycle attempt on two fresh isolated beads:
    // tx1 commits E1 -> E2, tx2 tries E2 -> E1 with a pre-existing snapshot.
    let e1_uuid: Uuid = env
        .admin
        .query_one(
            "INSERT INTO b3zl.bead (tenant_id, app_instance_id, label, created_by) \
             VALUES ($1, $2, 'Serializable Bead E1'::b3zl.bead_label, $3) RETURNING public_id",
            &[&tenant_a, &instance, &actor],
        )
        .await
        .expect("seed e1")
        .get(0);
    let e2_uuid: Uuid = env
        .admin
        .query_one(
            "INSERT INTO b3zl.bead (tenant_id, app_instance_id, label, created_by) \
             VALUES ($1, $2, 'Serializable Bead E2'::b3zl.bead_label, $3) RETURNING public_id",
            &[&tenant_a, &instance, &actor],
        )
        .await
        .expect("seed e2")
        .get(0);
    let gw_sql2 = connect_raw(&gw_dsn).await;
    for conn in [&gw_sql, &gw_sql2] {
        conn.batch_execute("BEGIN ISOLATION LEVEL SERIALIZABLE;")
            .await
            .expect("begin serializable");
        conn.execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'b3zl_operator', true)",
            &[&tenant_a.to_string(), &instance.to_string(), &actor.to_string()],
        )
        .await
        .expect("set pooled ctx for serializable");
        // Establish both snapshots before either transaction writes.
        let _: i64 = conn
            .query_one("SELECT count(*) FROM b3zl.lattice_link", &[])
            .await
            .expect("pin serializable snapshot")
            .get(0);
    }
    gw_sql
        .query_one(
            "SELECT b3zl.link_beads('ser-e1e2-key', $1, $2, 'depends_on'::b3zl.relation_kind)",
            &[&e1_uuid, &e2_uuid],
        )
        .await
        .expect("serializable tx1 E1 -> E2");
    gw_sql
        .batch_execute("COMMIT;")
        .await
        .expect("commit serializable tx1");
    let tx2_res = match gw_sql2
        .query_one(
            "SELECT b3zl.link_beads('ser-e2e1-key', $1, $2, 'depends_on'::b3zl.relation_kind)",
            &[&e2_uuid, &e1_uuid],
        )
        .await
    {
        Ok(_) => gw_sql2.batch_execute("COMMIT;").await,
        Err(e) => Err(e),
    };
    let tx2_err = tx2_res.expect_err("concurrent SERIALIZABLE opposite edge E2 -> E1 must abort");
    let tx2_code = tx2_err.code().map(|e| e.code());
    assert!(
        matches!(tx2_code, Some("40001") | Some("P0001")),
        "expected SQLSTATE 40001 or P0001 on concurrent SERIALIZABLE cycle, got {tx2_code:?}: {tx2_err}"
    );
    let _ = gw_sql2.batch_execute("ROLLBACK;").await;

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave6_atelier_derived_sql_ast_projections_and_read_only_isolation() {
    let env = Wave6Env::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let author = Uuid::now_v7();
    let jwt_a = env
        .idp
        .mint_jwt(tenant_a, instance, author, &["atelier_author", "atelier_viewer"], 1);
    let jwt_b = env
        .idp
        .mint_jwt(tenant_b, instance, author, &["atelier_author", "atelier_viewer"], 1);

    // 1. Register Project 1 (b3zl) + Revision 1
    let b3zl_proj: Value = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-p1-{}", Uuid::now_v7()))
        .json(&json!({
            "slug": "b3zl",
            "title": "B3ZL Consumer App",
            "target_schema": "b3zl"
        }))
        .send()
        .await
        .expect("create b3zl project")
        .json()
        .await
        .expect("b3zl project json");
    let b3zl_project_id = b3zl_proj["public_id"].as_str().expect("b3zl project_id");

    let b3zl_manifest =
        std::fs::read_to_string(workspace_root().join("forma/b3zl/forma.toml"))
            .expect("read b3zl forma.toml");
    let b3zl_models =
        std::fs::read_to_string(workspace_root().join("forma/b3zl/models/b3zl.toml"))
            .expect("read b3zl models");

    let rev1_key = format!("w6-r1-{}", Uuid::now_v7());
    let rev1_resp: Value = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, &rev1_key)
        .json(&json!({
            "project_id": b3zl_project_id,
            "version_label": "0.2.0",
            "manifest_toml": b3zl_manifest,
            "models_toml": b3zl_models
        }))
        .send()
        .await
        .expect("register b3zl rev")
        .json()
        .await
        .expect("b3zl rev json");
    assert_eq!(rev1_resp["forma_ir_sha256"].as_str(), Some(B3ZL_IR_SHA256));
    let rev1_id = rev1_resp["public_id"].as_str().expect("rev1 public_id");

    // Idempotent replay of the exact same register_revision must succeed and not duplicate projection rows
    let rev1_replay: Value = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, &rev1_key)
        .json(&json!({
            "project_id": b3zl_project_id,
            "version_label": "0.2.0",
            "manifest_toml": b3zl_manifest,
            "models_toml": b3zl_models
        }))
        .send()
        .await
        .expect("replay register_revision")
        .json()
        .await
        .expect("replay json");
    assert_eq!(rev1_replay["replayed"].as_bool(), Some(true));

    // 2. Register Project 2 (ledgerdesk) + Revision 1 to prove cross-project AST queries
    let desk_proj: Value = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-p2-{}", Uuid::now_v7()))
        .json(&json!({
            "slug": "ledgerdesk",
            "title": "LedgerDesk Reference",
            "target_schema": "desk"
        }))
        .send()
        .await
        .expect("create desk project")
        .json()
        .await
        .expect("desk project json");
    let desk_project_id = desk_proj["public_id"].as_str().expect("desk project_id");

    let desk_manifest =
        std::fs::read_to_string(workspace_root().join("forma/ledgerdesk/forma.toml"))
            .expect("read desk forma.toml");
    let desk_models =
        std::fs::read_to_string(workspace_root().join("forma/ledgerdesk/models/work_item.toml"))
            .expect("read desk models");

    let rev2_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w6-r2-{}", Uuid::now_v7()))
        .json(&json!({
            "project_id": desk_project_id,
            "version_label": "1.0.0",
            "manifest_toml": desk_manifest,
            "models_toml": desk_models
        }))
        .send()
        .await
        .expect("register desk rev");
    assert_eq!(rev2_resp.status().as_u16(), 202);

    // 3. Cross-project AST queries: list_ast_entities, list_ast_columns, list_ast_types, list_ast_operations, find_type_references
    let entities: Value = http
        .get(format!("{base}/v3/queries/atelier.list_ast_entities"))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("GET list_ast_entities")
        .json()
        .await
        .expect("ast entities json");
    let ent_arr = entities.as_array().expect("ast entities array");
    // b3zl has 4 entities (bead, lattice_link, warp_window, warp_link); ledgerdesk has 2 (work_item, resource_reservation)
    assert_eq!(
        ent_arr.len(),
        6,
        "expected 6 derived AST entities across b3zl + ledgerdesk, got: {entities}"
    );

    let rev1_cols: Value = http
        .get(format!(
            "{base}/v3/queries/atelier.list_ast_columns?revision_id={rev1_id}"
        ))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("GET list_ast_columns")
        .json()
        .await
        .expect("ast columns json");
    assert!(
        rev1_cols
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["entity_name"] == "warp_link" && r["column_name"] == "valid_during")),
        "list_ast_columns must include warp_link.valid_during"
    );

    let types: Value = http
        .get(format!("{base}/v3/queries/atelier.list_ast_types"))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("GET list_ast_types")
        .json()
        .await
        .expect("ast types json");
    assert!(
        types
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["type_name"] == "search_query" && r["type_kind"] == "domain")),
        "list_ast_types must include b3zl search_query domain"
    );

    let ops: Value = http
        .get(format!("{base}/v3/queries/atelier.list_ast_operations"))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("GET list_ast_operations")
        .json()
        .await
        .expect("ast ops json");
    assert!(
        ops.as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["operation_name"] == "schedule_warp_link" && r["operation_kind"] == "command")),
        "list_ast_operations must include schedule_warp_link command"
    );

    // Cross-project type reference lookup: both b3zl and ledgerdesk reference runtime.bounded_tstzrange!
    let refs: Value = http
        .get(format!(
            "{base}/v3/queries/atelier.find_type_references?type_ref=runtime.bounded_tstzrange"
        ))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("GET find_type_references")
        .json()
        .await
        .expect("type refs json");
    let refs_arr = refs.as_array().expect("type refs array");
    assert!(
        refs_arr.iter().any(|r| r["project_slug"] == "b3zl")
            && refs_arr.iter().any(|r| r["project_slug"] == "ledgerdesk"),
        "find_type_references('runtime.bounded_tstzrange') must span both b3zl and ledgerdesk, got: {refs}"
    );

    // 4. FORCE RLS isolation: Tenant B sees 0 AST entities
    let tenant_b_ents: Value = http
        .get(format!("{base}/v3/queries/atelier.list_ast_entities"))
        .bearer_auth(&jwt_b)
        .send()
        .await
        .expect("GET list_ast_entities as tenant B")
        .json()
        .await
        .expect("tenant B ast entities json");
    assert_eq!(tenant_b_ents.as_array().map(Vec::len), Some(0));

    // 5. Read-only projection enforcement: direct INSERT/UPDATE/DELETE fails with 42501 for gateway and operator roles
    for (role, pw) in [
        ("pgaaf_gateway_role", gateway_password()),
        ("pgaaf_direct_operator", operator_password()),
    ] {
        let dsn = dsn_for_role(&primary_dsn(), role, &pw, &env.db_name);
        let client = connect_raw(&dsn).await;
        let err = client
            .execute("DELETE FROM atelier.revision_entity_proj", &[])
            .await
            .expect_err("DELETE on read-only AST projection must fail");
        assert_eq!(
            err.code().map(|c| c.code()),
            Some("42501"),
            "{role} DELETE on atelier.revision_entity_proj must fail with 42501"
        );
    }

    // 6. Core MCP token budget across all 3 apps stays <= 4_000 tokens
    let all_jwt = env.idp.mint_jwt(
        tenant_a,
        instance,
        author,
        &[
            "desk_viewer",
            "desk_operator",
            "atelier_viewer",
            "atelier_author",
            "b3zl_viewer",
            "b3zl_operator",
        ],
        1,
    );
    let mcp_init = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&all_jwt)
        .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}))
        .send()
        .await
        .expect("MCP initialize");
    assert_eq!(mcp_init.status().as_u16(), 200);
    let sid = mcp_init
        .headers()
        .get(MCP_SESSION_ID_HEADER)
        .expect("Mcp-Session-Id header")
        .to_str()
        .expect("Mcp-Session-Id utf8")
        .to_string();

    let tools_resp = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&all_jwt)
        .header(MCP_SESSION_ID_HEADER, &sid)
        .json(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .send()
        .await
        .expect("MCP tools/list");
    assert_eq!(tools_resp.status().as_u16(), 200);
    let tools_body: Value = tools_resp.json().await.expect("tools/list json");
    let tokens = estimate_mcp_tokens(&tools_body["result"]["tools"]);
    assert!(
        tokens <= MCP_CORE_TOKEN_CAP,
        "Core MCP token budget exceeded: {tokens} > {MCP_CORE_TOKEN_CAP}"
    );

    env.teardown().await;
}
