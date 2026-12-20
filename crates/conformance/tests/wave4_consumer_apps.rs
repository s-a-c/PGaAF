#![forbid(unsafe_code)]

use pgaaf_conformance::harness::{MultiAppEnv, spawn_sse_reader, workspace_root};
use pgaaf_decision_b3zl::generated::FORMA_IR_SHA256 as B3ZL_IR_SHA256;
use pgaaf_foundation::{
    IDEMPOTENCY_KEY_HEADER, MCP_SESSION_ID_HEADER, estimate_mcp_tokens,
};
use pgaaf_surface_a2ui::{A2UI_VERSION, assert_no_raw_null, surface_id_for_schema};
use pgaaf_surface_mcp::MCP_CORE_TOKEN_CAP;
use reqwest::header;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

struct Wave4Env(MultiAppEnv);

impl std::ops::Deref for Wave4Env {
    type Target = MultiAppEnv;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Wave4Env {
    async fn start() -> Self {
        Self(MultiAppEnv::start("pgaaf_w4", [0x44; 32], "pgaaf-wave4-ed25519-1").await)
    }

    async fn teardown(self) {
        self.0.teardown().await;
    }
}

fn a2ui_agent_to_renderer_validator() -> jsonschema::Validator {
    let schema_dir = workspace_root().join("crates/surfaces/a2ui/schemas/v1_0");
    let common: Value = serde_json::from_str(
        &std::fs::read_to_string(schema_dir.join("common_types.json")).expect("common_types.json"),
    )
    .expect("parse common_types.json");
    let catalog: Value = serde_json::from_str(
        &std::fs::read_to_string(schema_dir.join("catalog.json")).expect("catalog.json"),
    )
    .expect("parse catalog.json");
    let root: Value = serde_json::from_str(
        &std::fs::read_to_string(schema_dir.join("agent_to_renderer.json"))
            .expect("agent_to_renderer.json"),
    )
    .expect("parse agent_to_renderer.json");

    jsonschema::draft202012::options()
        .with_resource(
            "https://a2ui.org/schemas/v1_0/common_types.json",
            jsonschema::Resource::from_contents(common).expect("common_types resource"),
        )
        .with_resource(
            "https://a2ui.org/schemas/v1_0/catalog.json",
            jsonschema::Resource::from_contents(catalog).expect("catalog resource"),
        )
        .build(&root)
        .expect("compile Draft 2020-12 validator")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave4_atelier_builds_and_publishes_b3zl_live_pg19() {
    let env = Wave4Env::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    // 1. plpgsql_check_function across all PL/pgSQL functions in atelier and b3zl schemas -> 0 errors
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

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let author = Uuid::now_v7();
    let viewer = Uuid::now_v7();
    let author_jwt = env
        .idp
        .mint_jwt(tenant, instance, author, &["atelier_author"], 1);
    let viewer_jwt = env
        .idp
        .mint_jwt(tenant, instance, viewer, &["atelier_viewer"], 1);

    // 2. atelier.create_project for b3zl
    let create_proj_resp = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&author_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("atelier-proj-{}", Uuid::now_v7()))
        .json(&json!({
            "slug": "b3zl",
            "title": "B3ZL Consumer App",
            "target_schema": "b3zl"
        }))
        .send()
        .await
        .expect("POST atelier.create_project");
    assert_eq!(create_proj_resp.status().as_u16(), 202);
    let proj_receipt: Value = create_proj_resp.json().await.expect("project receipt json");
    let project_id = proj_receipt["public_id"]
        .as_str()
        .expect("project public_id")
        .to_string();

    // 3. atelier.register_revision with REAL forma/b3zl/forma.toml & forma/b3zl/models/b3zl.toml
    let b3zl_manifest =
        std::fs::read_to_string(workspace_root().join("forma/b3zl/forma.toml"))
            .expect("read forma/b3zl/forma.toml");
    let b3zl_models =
        std::fs::read_to_string(workspace_root().join("forma/b3zl/models/b3zl.toml"))
            .expect("read forma/b3zl/models/b3zl.toml");

    let reg_rev_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&author_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("atelier-rev-{}", Uuid::now_v7()))
        .json(&json!({
            "project_id": project_id,
            "version_label": "0.1.0",
            "manifest_toml": b3zl_manifest,
            "models_toml": b3zl_models
        }))
        .send()
        .await
        .expect("POST atelier.register_revision");
    assert_eq!(reg_rev_resp.status().as_u16(), 202);
    let rev_receipt: Value = reg_rev_resp.json().await.expect("revision receipt json");
    assert_eq!(
        rev_receipt["forma_ir_sha256"].as_str(),
        Some(B3ZL_IR_SHA256),
        "atelier.register_revision must verify and return exact B3ZL FORMA_IR_SHA256"
    );
    let revision_id = rev_receipt["public_id"]
        .as_str()
        .expect("revision public_id")
        .to_string();

    // 4. Invalid/3VL-violating TOML payload fails closed with 400 Bad Request and commits 0 rows
    let bad_3vl_models = b3zl_models.replace(
        "ORDER BY b.created_at DESC",
        "LEFT JOIN b3zl.lattice_link l ON l.source_bead_id = b.public_id ORDER BY b.created_at DESC",
    );
    assert_ne!(bad_3vl_models, b3zl_models);
    let bad_rev_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&author_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("atelier-bad-rev-{}", Uuid::now_v7()))
        .json(&json!({
            "project_id": project_id,
            "version_label": "0.1.1-bad-3vl",
            "manifest_toml": b3zl_manifest,
            "models_toml": bad_3vl_models
        }))
        .send()
        .await
        .expect("POST invalid 3VL atelier.register_revision");
    assert_eq!(
        bad_rev_resp.status().as_u16(),
        400,
        "3VL-violating TOML must fail closed with 400 Bad Request"
    );

    let revs_after_bad: Value = http
        .get(format!(
            "{base}/v3/queries/atelier.list_revisions?project_id={project_id}"
        ))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET atelier.list_revisions")
        .json()
        .await
        .expect("list_revisions json");
    assert_eq!(
        revs_after_bad.as_array().map(Vec::len),
        Some(1),
        "failed 3VL revision must leave zero additional rows committed"
    );

    // 5. atelier.publish_release with valid tstzrange succeeds; overlapping window fails with 409 (23P01)
    let pub_resp = http
        .post(format!("{base}/v3/commands/atelier.publish_release"))
        .bearer_auth(&author_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("atelier-rel-1-{}", Uuid::now_v7()))
        .json(&json!({
            "project_id": project_id,
            "revision_id": revision_id,
            "active_during": "[2026-06-01 00:00:00+00, 2026-07-01 00:00:00+00)",
            "channel": "stable"
        }))
        .send()
        .await
        .expect("POST atelier.publish_release");
    assert_eq!(pub_resp.status().as_u16(), 202);

    let overlap_resp = http
        .post(format!("{base}/v3/commands/atelier.publish_release"))
        .bearer_auth(&author_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("atelier-rel-2-{}", Uuid::now_v7()))
        .json(&json!({
            "project_id": project_id,
            "revision_id": revision_id,
            "active_during": "[2026-06-15 00:00:00+00, 2026-07-15 00:00:00+00)",
            "channel": "stable"
        }))
        .send()
        .await
        .expect("POST overlapping atelier.publish_release");
    assert_eq!(
        overlap_resp.status().as_u16(),
        409,
        "overlapping release_window must be rejected by PG 19 WITHOUT OVERLAPS with 409 Conflict (23P01)"
    );

    // 6. atelier_viewer receives 403 on atelier.create_project and can read list_projects / list_revisions / list_releases
    let viewer_create = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&viewer_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("atelier-viewer-{}", Uuid::now_v7()))
        .json(&json!({
            "slug": "forbidden-proj",
            "title": "Forbidden",
            "target_schema": "nope"
        }))
        .send()
        .await
        .expect("POST atelier.create_project as viewer");
    assert_eq!(
        viewer_create.status().as_u16(),
        403,
        "atelier_viewer must receive 403 Forbidden on atelier.create_project"
    );

    let viewer_projects = http
        .get(format!("{base}/v3/queries/atelier.list_projects"))
        .bearer_auth(&viewer_jwt)
        .send()
        .await
        .expect("GET atelier.list_projects as viewer");
    assert_eq!(viewer_projects.status().as_u16(), 200);
    let viewer_projects_json: Value = viewer_projects.json().await.expect("projects json");
    assert_eq!(viewer_projects_json.as_array().map(Vec::len), Some(1));

    let viewer_revs = http
        .get(format!(
            "{base}/v3/queries/atelier.list_revisions?project_id={project_id}"
        ))
        .bearer_auth(&viewer_jwt)
        .send()
        .await
        .expect("GET atelier.list_revisions as viewer");
    assert_eq!(viewer_revs.status().as_u16(), 200);
    let viewer_revs_json: Value = viewer_revs.json().await.expect("revisions json");
    assert_eq!(viewer_revs_json.as_array().map(Vec::len), Some(1));

    let viewer_rels = http
        .get(format!("{base}/v3/queries/atelier.list_releases"))
        .bearer_auth(&viewer_jwt)
        .send()
        .await
        .expect("GET atelier.list_releases as viewer");
    assert_eq!(viewer_rels.status().as_u16(), 200);
    let viewer_rels_json: Value = viewer_rels.json().await.expect("releases json");
    assert_eq!(viewer_rels_json.as_array().map(Vec::len), Some(1));

    // 7. Direct UPDATE/DELETE/TRUNCATE on atelier.model_project_fact fails with P0007 (A3 immutability)
    let upd_err = env
        .admin
        .execute(
            "UPDATE atelier.model_project_fact SET event_type = 'tampered'",
            &[],
        )
        .await
        .expect_err("UPDATE on atelier.model_project_fact must fail");
    assert_eq!(
        upd_err.code().map(|c| c.code()),
        Some("P0007"),
        "UPDATE on ledger fact must raise P0007, got {upd_err:?}"
    );

    let del_err = env
        .admin
        .execute("DELETE FROM atelier.model_project_fact", &[])
        .await
        .expect_err("DELETE on atelier.model_project_fact must fail");
    assert_eq!(
        del_err.code().map(|c| c.code()),
        Some("P0007"),
        "DELETE on ledger fact must raise P0007, got {del_err:?}"
    );

    let trunc_err = env
        .admin
        .execute("TRUNCATE atelier.model_project_fact", &[])
        .await
        .expect_err("TRUNCATE on atelier.model_project_fact must fail");
    assert_eq!(
        trunc_err.code().map(|c| c.code()),
        Some("P0007"),
        "TRUNCATE on ledger fact must raise P0007, got {trunc_err:?}"
    );

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave4_three_app_coexistence_and_multi_surface_projection() {
    let env = Wave4Env::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let b3zl_op = Uuid::now_v7();
    let desk_op = Uuid::now_v7();
    let multi_op = Uuid::now_v7();

    let b3zl_jwt = env
        .idp
        .mint_jwt(tenant, instance, b3zl_op, &["b3zl_operator"], 1);
    let desk_jwt = env
        .idp
        .mint_jwt(tenant, instance, desk_op, &["desk_operator"], 1);
    let multi_jwt = env.idp.mint_jwt(
        tenant,
        instance,
        multi_op,
        &["desk_operator", "atelier_author", "b3zl_operator"],
        1,
    );

    // Seed one Atelier project so GET /web/apps/atelier has a discovered entity row to render
    let seed_proj = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&multi_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-seed-proj-{}", Uuid::now_v7()))
        .json(&json!({
            "slug": "coexist-app",
            "title": "Coexistence Project",
            "target_schema": "b3zl"
        }))
        .send()
        .await
        .expect("seed atelier project");
    assert_eq!(seed_proj.status().as_u16(), 202);

    // 1. b3zl.create_bead (two beads)
    let bead1_label = "wave4-primary-bead";
    let bead2_label = "wave4-linked-bead";
    let b1_resp = http
        .post(format!("{base}/v3/commands/b3zl.create_bead"))
        .bearer_auth(&b3zl_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("b3zl-c1-{}", Uuid::now_v7()))
        .json(&json!({ "label": bead1_label, "owner": "alice" }))
        .send()
        .await
        .expect("POST b3zl.create_bead #1");
    assert_eq!(b1_resp.status().as_u16(), 202);
    let b1_receipt: Value = b1_resp.json().await.expect("b1 receipt");
    let bead1_id = b1_receipt["public_id"]
        .as_str()
        .expect("bead1 public_id")
        .to_string();

    let b2_resp = http
        .post(format!("{base}/v3/commands/b3zl.create_bead"))
        .bearer_auth(&b3zl_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("b3zl-c2-{}", Uuid::now_v7()))
        .json(&json!({ "label": bead2_label, "owner": "bob" }))
        .send()
        .await
        .expect("POST b3zl.create_bead #2");
    assert_eq!(b2_resp.status().as_u16(), 202);
    let b2_receipt: Value = b2_resp.json().await.expect("b2 receipt");
    let bead2_id = b2_receipt["public_id"]
        .as_str()
        .expect("bead2 public_id")
        .to_string();

    // 2. b3zl.transition_bead: stale expected_ledger_seq -> 409 (P0009), valid -> 200
    let stale_trans = http
        .post(format!("{base}/v3/commands/b3zl.transition_bead"))
        .bearer_auth(&b3zl_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("b3zl-t-stale-{}", Uuid::now_v7()))
        .json(&json!({
            "bead_id": bead1_id,
            "state": "active",
            "owner": "alice",
            "expected_ledger_seq": 99
        }))
        .send()
        .await
        .expect("POST stale b3zl.transition_bead");
    assert_eq!(
        stale_trans.status().as_u16(),
        409,
        "stale expected_ledger_seq must fail with 409 Conflict (P0009)"
    );

    let ok_trans = http
        .post(format!("{base}/v3/commands/b3zl.transition_bead"))
        .bearer_auth(&b3zl_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("b3zl-t-ok-{}", Uuid::now_v7()))
        .json(&json!({
            "bead_id": bead1_id,
            "state": "active",
            "owner": "carol",
            "expected_ledger_seq": 1
        }))
        .send()
        .await
        .expect("POST valid b3zl.transition_bead");
    assert_eq!(ok_trans.status().as_u16(), 202);

    // 3. b3zl.link_beads: self-link -> 400, valid link -> 202
    let self_link = http
        .post(format!("{base}/v3/commands/b3zl.link_beads"))
        .bearer_auth(&b3zl_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("b3zl-self-link-{}", Uuid::now_v7()))
        .json(&json!({
            "source_bead_id": bead1_id,
            "target_bead_id": bead1_id,
            "relation": "blocks"
        }))
        .send()
        .await
        .expect("POST self-link b3zl.link_beads");
    let self_link_status = self_link.status().as_u16();
    assert!(
        self_link_status == 400 || self_link_status == 422,
        "self-link must fail closed with 400 or 422 (P0001 DOMAIN_RULE_VIOLATION), got {self_link_status}"
    );

    let ok_link = http
        .post(format!("{base}/v3/commands/b3zl.link_beads"))
        .bearer_auth(&b3zl_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("b3zl-ok-link-{}", Uuid::now_v7()))
        .json(&json!({
            "source_bead_id": bead1_id,
            "target_bead_id": bead2_id,
            "relation": "blocks"
        }))
        .send()
        .await
        .expect("POST valid b3zl.link_beads");
    assert_eq!(ok_link.status().as_u16(), 202);

    // 4. b3zl.schedule_warp: valid -> 200, overlapping -> 409 (23P01)
    let ok_warp = http
        .post(format!("{base}/v3/commands/b3zl.schedule_warp"))
        .bearer_auth(&b3zl_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("b3zl-warp-1-{}", Uuid::now_v7()))
        .json(&json!({
            "bead_id": bead1_id,
            "scheduled_during": "[2026-08-01 09:00:00+00, 2026-08-01 11:00:00+00)",
            "strand": "main"
        }))
        .send()
        .await
        .expect("POST valid b3zl.schedule_warp");
    assert_eq!(ok_warp.status().as_u16(), 201);

    let overlap_warp = http
        .post(format!("{base}/v3/commands/b3zl.schedule_warp"))
        .bearer_auth(&b3zl_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("b3zl-warp-2-{}", Uuid::now_v7()))
        .json(&json!({
            "bead_id": bead1_id,
            "scheduled_during": "[2026-08-01 10:00:00+00, 2026-08-01 12:00:00+00)",
            "strand": "main"
        }))
        .send()
        .await
        .expect("POST overlapping b3zl.schedule_warp");
    assert_eq!(
        overlap_warp.status().as_u16(),
        409,
        "overlapping warp_window must fail with 409 Conflict (23P01)"
    );

    // 5. b3zl queries: list_beads, get_bead, list_links
    let beads_resp = http
        .get(format!("{base}/v3/queries/b3zl.list_beads"))
        .bearer_auth(&b3zl_jwt)
        .send()
        .await
        .expect("GET b3zl.list_beads");
    assert_eq!(beads_resp.status().as_u16(), 200);
    let beads_json: Value = beads_resp.json().await.expect("list_beads json");
    assert_eq!(beads_json.as_array().map(Vec::len), Some(2));

    let get_bead_resp = http
        .get(format!("{base}/v3/queries/b3zl.get_bead?bead_id={bead1_id}"))
        .bearer_auth(&b3zl_jwt)
        .send()
        .await
        .expect("GET b3zl.get_bead");
    assert_eq!(get_bead_resp.status().as_u16(), 200);
    let bead1_json: Value = get_bead_resp.json().await.expect("get_bead json");
    assert_eq!(bead1_json["state"].as_str(), Some("active"));
    assert_eq!(bead1_json["owner"].as_str(), Some("carol"));
    assert_eq!(bead1_json["ledger_seq"].as_i64(), Some(2));

    let links_resp = http
        .get(format!("{base}/v3/queries/b3zl.list_links"))
        .bearer_auth(&b3zl_jwt)
        .send()
        .await
        .expect("GET b3zl.list_links");
    assert_eq!(links_resp.status().as_u16(), 200);
    let links_json: Value = links_resp.json().await.expect("list_links json");
    assert_eq!(links_json.as_array().map(Vec::len), Some(1));

    // 6. Cross-app RBAC isolation: desk_operator gets 403 on atelier.* and b3zl.* commands
    let desk_on_atelier = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&desk_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("rbac-desk-at-{}", Uuid::now_v7()))
        .json(&json!({
            "slug": "cross-app-denied",
            "title": "Denied",
            "target_schema": "desk"
        }))
        .send()
        .await
        .expect("desk_operator on atelier.create_project");
    assert_eq!(
        desk_on_atelier.status().as_u16(),
        403,
        "desk_operator must receive 403 Forbidden on atelier.*"
    );

    let desk_on_b3zl = http
        .post(format!("{base}/v3/commands/b3zl.create_bead"))
        .bearer_auth(&desk_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("rbac-desk-b3zl-{}", Uuid::now_v7()))
        .json(&json!({ "label": "denied-bead", "owner": "desk" }))
        .send()
        .await
        .expect("desk_operator on b3zl.create_bead");
    assert_eq!(
        desk_on_b3zl.status().as_u16(),
        403,
        "desk_operator must receive 403 Forbidden on b3zl.*"
    );

    // 7. MCP POST /v3/mcp tools/list for multi-role principal stays within <= 4,000 tokens
    let mcp_init = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&multi_jwt)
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
        .bearer_auth(&multi_jwt)
        .header(MCP_SESSION_ID_HEADER, &sid)
        .json(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .send()
        .await
        .expect("MCP tools/list");
    assert_eq!(tools_resp.status().as_u16(), 200);
    let tools_body: Value = tools_resp.json().await.expect("tools/list json");
    let est_tokens = estimate_mcp_tokens(&tools_body["result"]["tools"]);
    assert!(
        est_tokens <= MCP_CORE_TOKEN_CAP,
        "multi-role MCP tools/list exceeded {MCP_CORE_TOKEN_CAP} token cap: {est_tokens} tokens"
    );

    // 8. GET /web/apps/atelier and GET /web/apps/b3zl return 200 OK with discovered entity rows & <dialog>
    let session_resp = http
        .post(format!("{base}/web/session"))
        .json(&json!({ "token": multi_jwt }))
        .send()
        .await
        .expect("POST /web/session");
    assert_eq!(session_resp.status().as_u16(), 204);
    let cookie_pair = session_resp
        .headers()
        .get(header::SET_COOKIE)
        .expect("Set-Cookie header")
        .to_str()
        .expect("Set-Cookie utf8")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string();

    let web_atelier = http
        .get(format!("{base}/web/apps/atelier"))
        .header(header::COOKIE, &cookie_pair)
        .send()
        .await
        .expect("GET /web/apps/atelier");
    assert_eq!(web_atelier.status().as_u16(), 200);
    let atelier_html = web_atelier.text().await.expect("atelier html");
    assert!(
        atelier_html.contains("Coexistence Project"),
        "GET /web/apps/atelier must render discovered entity rows"
    );
    assert!(
        atelier_html.contains("<dialog"),
        "GET /web/apps/atelier must render command dialogs"
    );

    let web_b3zl = http
        .get(format!("{base}/web/apps/b3zl"))
        .header(header::COOKIE, &cookie_pair)
        .send()
        .await
        .expect("GET /web/apps/b3zl");
    assert_eq!(web_b3zl.status().as_u16(), 200);
    let b3zl_html = web_b3zl.text().await.expect("b3zl html");
    assert!(
        b3zl_html.contains(bead1_label),
        "GET /web/apps/b3zl must render discovered entity rows"
    );
    assert!(
        b3zl_html.contains("<dialog"),
        "GET /web/apps/b3zl must render command dialogs"
    );

    // 9. GET /v3/a2ui/stream?schema=b3zl emits Draft 2020-12 valid A2UI frames containing b3zl surface & records
    let validator = a2ui_agent_to_renderer_validator();
    let expected_surface_id = surface_id_for_schema("b3zl");
    let sse_resp = http
        .get(format!("{base}/v3/a2ui/stream?schema=b3zl"))
        .bearer_auth(&b3zl_jwt)
        .send()
        .await
        .expect("GET /v3/a2ui/stream?schema=b3zl");
    assert_eq!(sse_resp.status().as_u16(), 200);
    let (mut rx, sse_handle) = spawn_sse_reader(sse_resp);

    let initial_frames: Vec<Value> = tokio::time::timeout(Duration::from_secs(5), async {
        let mut out = Vec::with_capacity(3);
        while out.len() < 3 {
            let frame = rx.recv().await.expect("a2ui stream closed prematurely");
            assert_eq!(frame.event, "a2ui", "expected event: a2ui, got {:?}", frame);
            let parsed: Value = serde_json::from_str(&frame.data).expect("valid A2UI JSON frame");
            assert_eq!(parsed["version"], A2UI_VERSION);
            assert_no_raw_null(&parsed).expect("A2UI frame must contain zero raw null");
            let errors: Vec<String> = validator
                .iter_errors(&parsed)
                .map(|e| format!("{}: {}", e.instance_path, e))
                .collect();
            assert!(
                errors.is_empty(),
                "A2UI frame failed Draft 2020-12 validation: {errors:?}\nframe={parsed}"
            );
            out.push(parsed);
        }
        out
    })
    .await
    .expect("timeout waiting for initial 3 A2UI frames for b3zl");

    assert_eq!(
        initial_frames[0]["agent_to_renderer"]["createSurface"]["surfaceId"].as_str(),
        Some(expected_surface_id.as_str()),
        "createSurface must target b3zl surfaceId"
    );
    let data_model_str = serde_json::to_string(&initial_frames[2]).expect("serialize data model");
    assert!(
        data_model_str.contains(bead1_label),
        "b3zl A2UI updateDataModel frame must contain created bead record '{bead1_label}'"
    );

    sse_handle.abort();
    env.teardown().await;
}

fn scan_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.exists() {
        return;
    }
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("target") {
                continue;
            }
            scan_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn contains_forbidden_b3zl_term(content: &str) -> Vec<(usize, &'static str)> {
    const FORBIDDEN_EXACT_SUBSTRINGS: &[&str] = &["b3zl", "lattice_link", "warp_window"];
    let mut hits = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let lower = line.to_ascii_lowercase();
        for &term in FORBIDDEN_EXACT_SUBSTRINGS {
            if lower.contains(term) {
                hits.push((idx + 1, term));
            }
        }
        // Word/identifier-segment match for "bead" / "beads"
        for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
            if token == "bead" || token == "beads" {
                hits.push((idx + 1, "bead"));
            }
        }
    }
    hits
}

#[test]
fn wave4_b3zl_vocabulary_isolation_from_core() {
    let root = workspace_root();
    let mut files_to_scan = vec![root.join("GLOSSARY.md")];
    for rel_dir in [
        "crates/core-axioms",
        "crates/forma",
        "crates/strata",
        "crates/foundation",
        "crates/surfaces",
    ] {
        scan_rs_files(&root.join(rel_dir), &mut files_to_scan);
    }

    assert!(
        files_to_scan.len() > 10,
        "expected to scan GLOSSARY.md and core/surface .rs files, found only {}",
        files_to_scan.len()
    );

    let mut violations = Vec::new();
    for file in files_to_scan {
        let content = std::fs::read_to_string(&file)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", file.display()));
        for (line_no, term) in contains_forbidden_b3zl_term(&content) {
            violations.push(format!(
                "{}:{}: forbidden B3ZL term `{}`",
                file.strip_prefix(&root).unwrap_or(&file).display(),
                line_no,
                term
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "B3ZL vocabulary leaked into core GLOSSARY.md or core/surface crates:\n{}",
        violations.join("\n")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave4_all_events_stream_filters_by_allowed_contracts() {
    let env = Wave4Env::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let atelier_viewer = Uuid::now_v7();
    let atelier_author = Uuid::now_v7();
    let b3zl_op = Uuid::now_v7();

    let viewer_jwt = env
        .idp
        .mint_jwt(tenant, instance, atelier_viewer, &["atelier_viewer"], 1);
    let author_jwt = env
        .idp
        .mint_jwt(tenant, instance, atelier_author, &["atelier_author"], 1);
    let b3zl_jwt = env
        .idp
        .mint_jwt(tenant, instance, b3zl_op, &["b3zl_operator"], 1);

    // Open GET /v3/events/all as an Atelier-only viewer (zero b3zl_* or desk_* roles)
    let mut sse_resp = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&viewer_jwt)
        .send()
        .await
        .expect("GET /v3/events/all as atelier_viewer");
    assert_eq!(sse_resp.status().as_u16(), 200);

    // Trigger a B3ZL event first, then an Atelier event in the same tenant + instance
    let bead_resp = http
        .post(format!("{base}/v3/commands/b3zl.create_bead"))
        .bearer_auth(&b3zl_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w4-sse-b3zl-{}", Uuid::now_v7()),
        )
        .json(&json!({ "label": "secret-b3zl-bead", "owner": "bob" }))
        .send()
        .await
        .expect("POST b3zl.create_bead");
    assert_eq!(bead_resp.status().as_u16(), 202);
    let bead_receipt: Value = bead_resp.json().await.expect("bead receipt");
    let bead_id = bead_receipt["public_id"]
        .as_str()
        .expect("bead public_id")
        .to_string();

    let proj_resp = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w4-sse-atelier-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "slug": "sse-isolation-proj",
            "title": "SSE Isolation Project",
            "target_schema": "b3zl"
        }))
        .send()
        .await
        .expect("POST atelier.create_project");
    assert_eq!(proj_resp.status().as_u16(), 202);
    let proj_receipt: Value = proj_resp.json().await.expect("project receipt");
    let project_id = proj_receipt["public_id"]
        .as_str()
        .expect("project public_id")
        .to_string();

    // Collect SSE chunks until atelier.event_project_created arrives
    let mut collected = String::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, sse_resp.chunk()).await {
            Ok(Ok(Some(bytes))) => {
                collected.push_str(&String::from_utf8_lossy(&bytes));
                if collected.contains("atelier.event_project_created")
                    && collected.contains(&project_id)
                {
                    break;
                }
            }
            _ => break,
        }
    }

    assert!(
        collected.contains("atelier.event_project_created") && collected.contains(&project_id),
        "atelier_viewer must receive authorized atelier.event_project_created ({project_id}), got:\n{collected}"
    );
    assert!(
        !collected.contains("b3zl.event_bead_created") && !collected.contains(&bead_id),
        "atelier_viewer must NOT receive unauthorized b3zl events or bead IDs ({bead_id}), got:\n{collected}"
    );

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn w4_optional_extensions_force_rls_clear_and_bounded_tstzrange() {
    let env = Wave4Env::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    // 1. FORCE RLS & pg_policies parity between parent tables and optional extension tables.
    for (schema, parent, ext) in [
        ("desk", "work_item", "work_item_assignment"),
        ("atelier", "model_project", "model_project_latest_revision"),
        ("b3zl", "bead", "bead_ownership"),
    ] {
        let rls_row = env
            .admin
            .query_one(
                "SELECT c.relrowsecurity, c.relforcerowsecurity
                 FROM pg_catalog.pg_class c
                 JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                 WHERE n.nspname = $1 AND c.relname = $2",
                &[&schema, &ext],
            )
            .await
            .unwrap_or_else(|e| panic!("extension table {schema}.{ext} must exist: {e}"));
        let rls_enabled: bool = rls_row.get(0);
        let rls_forced: bool = rls_row.get(1);
        assert!(
            rls_enabled && rls_forced,
            "{schema}.{ext} must have ENABLE + FORCE ROW LEVEL SECURITY"
        );

        let parent_policies: Vec<(String, Option<String>, Option<String>)> = env
            .admin
            .query(
                "SELECT cmd, qual, with_check
                 FROM pg_catalog.pg_policies
                 WHERE schemaname = $1 AND tablename = $2
                 ORDER BY cmd, qual, with_check",
                &[&schema, &parent],
            )
            .await
            .expect("query parent pg_policies")
            .into_iter()
            .map(|r| (r.get(0), r.get(1), r.get(2)))
            .collect();

        let ext_policies: Vec<(String, Option<String>, Option<String>)> = env
            .admin
            .query(
                "SELECT cmd, qual, with_check
                 FROM pg_catalog.pg_policies
                 WHERE schemaname = $1 AND tablename = $2
                 ORDER BY cmd, qual, with_check",
                &[&schema, &ext],
            )
            .await
            .expect("query extension pg_policies")
            .into_iter()
            .map(|r| (r.get(0), r.get(1), r.get(2)))
            .collect();

        assert_eq!(
            parent_policies, ext_policies,
            "pg_policies expressions must match between {schema}.{parent} and {schema}.{ext}"
        );
    }

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let all_jwt = env.idp.mint_jwt(
        tenant,
        instance,
        principal,
        &[
            "desk_operator",
            "desk_viewer",
            "atelier_author",
            "atelier_viewer",
            "b3zl_operator",
            "b3zl_viewer",
        ],
        1,
    );

    // 2. desk.unassign_work_item DELETE-to-clear round-trip
    let wi_create: Value = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&all_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-wi-c-{}", Uuid::now_v7()))
        .json(&json!({ "title": "Extension clear test", "priority": 2 }))
        .send()
        .await
        .expect("create work item")
        .json()
        .await
        .expect("create receipt");
    let wi_id = wi_create["work_item_id"].as_str().expect("work_item_id");

    // Initially unassigned: assignee key must be absent from get_work_item
    let wi_initial: Value = http
        .get(format!("{base}/v3/queries/desk.get_work_item?work_item_id={wi_id}"))
        .bearer_auth(&all_jwt)
        .send()
        .await
        .expect("get initial work item")
        .json()
        .await
        .expect("initial work item json");
    assert!(
        wi_initial.get("assignee").is_none(),
        "unassigned work item must omit assignee key, got: {wi_initial}"
    );

    let assign_resp = http
        .post(format!("{base}/v3/commands/desk.assign_work_item"))
        .bearer_auth(&all_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-wi-a-{}", Uuid::now_v7()))
        .json(&json!({ "work_item_id": wi_id, "assignee": "alice", "expected_ledger_seq": 1 }))
        .send()
        .await
        .expect("assign work item");
    assert_eq!(assign_resp.status().as_u16(), 202);

    let wi_assigned: Value = http
        .get(format!("{base}/v3/queries/desk.get_work_item?work_item_id={wi_id}"))
        .bearer_auth(&all_jwt)
        .send()
        .await
        .expect("get assigned work item")
        .json()
        .await
        .expect("assigned work item json");
    assert_eq!(wi_assigned["assignee"], "alice");
    assert_eq!(wi_assigned["status"], "assigned");

    let unassign_resp = http
        .post(format!("{base}/v3/commands/desk.unassign_work_item"))
        .bearer_auth(&all_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-wi-u-{}", Uuid::now_v7()))
        .json(&json!({ "work_item_id": wi_id, "expected_ledger_seq": 2 }))
        .send()
        .await
        .expect("unassign work item");
    assert_eq!(unassign_resp.status().as_u16(), 201);

    let wi_cleared: Value = http
        .get(format!("{base}/v3/queries/desk.get_work_item?work_item_id={wi_id}"))
        .bearer_auth(&all_jwt)
        .send()
        .await
        .expect("get cleared work item")
        .json()
        .await
        .expect("cleared work item json");
    assert!(
        wi_cleared.get("assignee").is_none(),
        "unassigned work item must omit assignee after DELETE-to-clear, got: {wi_cleared}"
    );
    assert_eq!(wi_cleared["status"], "open");

    // 3. b3zl.clear_bead_owner DELETE-to-clear round-trip
    let bead_create: Value = http
        .post(format!("{base}/v3/commands/b3zl.create_bead"))
        .bearer_auth(&all_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-b-c-{}", Uuid::now_v7()))
        .json(&json!({ "label": "Clear owner bead", "owner": "bob" }))
        .send()
        .await
        .expect("create bead")
        .json()
        .await
        .expect("bead receipt");
    let bead_id = bead_create["public_id"].as_str().expect("bead public_id");

    let clear_resp = http
        .post(format!("{base}/v3/commands/b3zl.clear_bead_owner"))
        .bearer_auth(&all_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-b-cl-{}", Uuid::now_v7()))
        .json(&json!({ "bead_id": bead_id, "expected_ledger_seq": 1 }))
        .send()
        .await
        .expect("clear bead owner");
    assert_eq!(clear_resp.status().as_u16(), 201);

    let bead_cleared: Value = http
        .get(format!("{base}/v3/queries/b3zl.get_bead?bead_id={bead_id}"))
        .bearer_auth(&all_jwt)
        .send()
        .await
        .expect("get cleared bead")
        .json()
        .await
        .expect("cleared bead json");
    assert!(
        bead_cleared.get("owner").is_none(),
        "cleared bead must omit owner key, got: {bead_cleared}"
    );

    // 4. atelier.register_revision cross-entity extension upsert + P0002 on missing project
    let b3zl_manifest =
        std::fs::read_to_string(workspace_root().join("forma/b3zl/forma.toml"))
            .expect("read b3zl forma.toml");
    let b3zl_models =
        std::fs::read_to_string(workspace_root().join("forma/b3zl/models/b3zl.toml"))
            .expect("read b3zl.toml");

    let missing_proj_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&all_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-at-miss-{}", Uuid::now_v7()))
        .json(&json!({
            "project_id": Uuid::now_v7(),
            "version_label": "0.1.0",
            "manifest_toml": b3zl_manifest,
            "models_toml": b3zl_models
        }))
        .send()
        .await
        .expect("register revision for missing project");
    assert_eq!(
        missing_proj_resp.status().as_u16(),
        404,
        "cross-entity extension upsert for missing parent project must raise P0002 (HTTP 404)"
    );

    let proj_create: Value = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&all_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-at-p-{}", Uuid::now_v7()))
        .json(&json!({
            "slug": "w4-ext-proj",
            "title": "Wave 4 Extension Project",
            "target_schema": "b3zl"
        }))
        .send()
        .await
        .expect("create project")
        .json()
        .await
        .expect("project receipt");
    let proj_id = proj_create["public_id"].as_str().expect("proj public_id");

    let proj_before: Value = http
        .get(format!("{base}/v3/queries/atelier.get_project?project_id={proj_id}"))
        .bearer_auth(&all_jwt)
        .send()
        .await
        .expect("get project before rev")
        .json()
        .await
        .expect("project json");
    assert!(
        proj_before.get("latest_ir_sha256").is_none(),
        "new project must omit latest_ir_sha256 before first revision"
    );

    let reg_ok = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&all_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("w4-at-r-{}", Uuid::now_v7()))
        .json(&json!({
            "project_id": proj_id,
            "version_label": "0.1.0",
            "manifest_toml": b3zl_manifest,
            "models_toml": b3zl_models
        }))
        .send()
        .await
        .expect("register revision");
    assert_eq!(reg_ok.status().as_u16(), 202);

    let proj_after: Value = http
        .get(format!("{base}/v3/queries/atelier.get_project?project_id={proj_id}"))
        .bearer_auth(&all_jwt)
        .send()
        .await
        .expect("get project after rev")
        .json()
        .await
        .expect("project json after rev");
    assert_eq!(
        proj_after["latest_ir_sha256"].as_str(),
        Some(B3ZL_IR_SHA256),
        "cross-entity extension upsert must populate latest_ir_sha256 on get_project"
    );

    // 5. runtime.bounded_tstzrange rejects empty, unbounded, and start >= end ranges
    for bad_range in [
        "empty",
        "[,2026-06-01T00:00:00Z)",
        "[2026-06-01T00:00:00Z,)",
        "[2026-06-02T00:00:00Z,2026-06-01T00:00:00Z)",
        "(2026-06-01T00:00:00Z,2026-06-02T00:00:00Z]",
    ] {
        let resp = http
            .post(format!("{base}/v3/commands/desk.reserve_slot"))
            .bearer_auth(&all_jwt)
            .header(
                IDEMPOTENCY_KEY_HEADER,
                format!("w4-bad-range-{}", Uuid::now_v7()),
            )
            .json(&json!({
                "resource_id": Uuid::now_v7(),
                "valid_during": bad_range,
                "holder": "alice"
            }))
            .send()
            .await
            .expect("send invalid range");
        assert_eq!(
            resp.status().as_u16(),
            400,
            "invalid bounded_tstzrange `{bad_range}` must be rejected with HTTP 400"
        );
    }

    // Direct SQL check on runtime.bounded_tstzrange raises 23514
    for bad_sql in [
        "'empty'::tstzrange",
        "'[,2026-06-01 00:00:00+00)'::tstzrange",
        "'[2026-06-01 00:00:00+00,)'::tstzrange",
        "'(2026-06-01 00:00:00+00,2026-06-02 00:00:00+00]'::tstzrange",
    ] {
        let err = env
            .admin
            .execute(
                &format!("SELECT ({bad_sql})::runtime.bounded_tstzrange"),
                &[],
            )
            .await
            .expect_err("invalid bounded_tstzrange must fail in SQL");
        assert_eq!(
            err.code().map(|c| c.code()),
            Some("23514"),
            "direct SQL `{bad_sql}` must raise 23514"
        );
    }

    env.teardown().await;
}
