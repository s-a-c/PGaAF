#![forbid(unsafe_code)]

use axum::routing::get;
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use futures_util::StreamExt;
use pgaaf_bin_gateway::{GatewayConfig, GatewayHandle, GatewayServer};
use pgaaf_conformance::{gateway_password, operator_password, primary_dsn, worker_password};
use pgaaf_decision_atelier::generated::{
    FORMA_IR_SHA256 as ATELIER_IR_SHA256, FORMA_SCHEMA_NAME as ATELIER_SCHEMA_NAME,
};
use pgaaf_decision_b3zl::generated::{
    FORMA_IR_SHA256 as B3ZL_IR_SHA256, FORMA_SCHEMA_NAME as B3ZL_SCHEMA_NAME,
};
use pgaaf_decision_ledgerdesk::generated::{
    FORMA_IR_SHA256 as DESK_IR_SHA256, FORMA_SCHEMA_NAME as DESK_SCHEMA_NAME,
};
use pgaaf_foundation::{
    IDEMPOTENCY_KEY_HEADER, MCP_SESSION_ID_HEADER, estimate_mcp_tokens,
};
use pgaaf_surface_a2ui::{A2UI_VERSION, assert_no_raw_null, surface_id_for_schema};
use pgaaf_surface_mcp::MCP_CORE_TOKEN_CAP;
use reqwest::header;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn sql_dir() -> PathBuf {
    workspace_root().join("sql").join("kernel")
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

struct MockIdp {
    signing_key: SigningKey,
    kid: String,
    issuer: String,
    jwks_url: String,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl MockIdp {
    async fn start() -> Self {
        let secret_bytes: [u8; 32] = [0x44; 32];
        let signing_key = SigningKey::from_bytes(&secret_bytes);
        let verifying_key = signing_key.verifying_key();
        let x = URL_SAFE_NO_PAD.encode(verifying_key.as_bytes());
        let kid = "pgaaf-wave4-ed25519-1".to_string();
        let jwks = json!({
            "keys": [{
                "kty": "OKP",
                "crv": "Ed25519",
                "kid": kid,
                "use": "sig",
                "x": x
            }]
        });

        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("bind mock idp");
        let addr = listener.local_addr().expect("mock idp addr");
        let issuer = format!("http://{addr}");
        let jwks_url = format!("{issuer}/.well-known/jwks.json");

        let app = Router::new().route(
            "/.well-known/jwks.json",
            get(move || {
                let doc = jwks.clone();
                async move { Json(doc) }
            }),
        );

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });

        Self {
            signing_key,
            kid,
            issuer,
            jwks_url,
            shutdown_tx: Some(shutdown_tx),
        }
    }

    fn mint_jwt(
        &self,
        tenant: Uuid,
        instance: Uuid,
        principal: Uuid,
        roles: &[&str],
        policy_epoch: i64,
    ) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let header = json!({ "alg": "EdDSA", "typ": "JWT", "kid": self.kid });
        let claims = json!({
            "iss": self.issuer,
            "aud": "pgaaf-gateway",
            "sub": principal.to_string(),
            "exp": now + 3600,
            "tenant_id": tenant.to_string(),
            "app_instance_id": instance.to_string(),
            "roles": roles,
            "policy_epoch": policy_epoch,
        });
        let h_b64 = URL_SAFE_NO_PAD.encode(header.to_string().as_bytes());
        let p_b64 = URL_SAFE_NO_PAD.encode(claims.to_string().as_bytes());
        let signing_input = format!("{h_b64}.{p_b64}");
        let sig = self.signing_key.sign(signing_input.as_bytes());
        let s_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        format!("{signing_input}.{s_b64}")
    }

    fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

struct Wave4Env {
    db_name: String,
    idp: MockIdp,
    gw: GatewayHandle,
    admin: Client,
}

static CLUSTER_DDL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl Wave4Env {
    async fn start() -> Self {
        let simple = Uuid::now_v7().simple().to_string();
        let suffix = &simple[simple.len() - 12..];
        let db_name = format!("pgaaf_w4_{suffix}");
        let admin = {
            let _guard = CLUSTER_DDL_LOCK.lock().await;
            let admin_root = connect(&primary_dsn()).await;
            admin_root
                .batch_execute(&format!("CREATE DATABASE {db_name};"))
                .await
                .expect("create ephemeral wave4 db");

            let dir = sql_dir();
            let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("01");
            let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("02");
            let s3 =
                std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("03");
            let s4 = std::fs::read_to_string(dir.join("04_atelier_app.sql")).expect("04");
            let s5 = std::fs::read_to_string(dir.join("05_b3zl_app.sql")).expect("05");

            let admin = connect(&dsn_for_db(&primary_dsn(), &db_name)).await;
            admin
                .execute(
                    "SELECT set_config('pgaaf.gateway_password', $1, false), \
                            set_config('pgaaf.worker_password', $2, false), \
                            set_config('pgaaf.operator_password', $3, false)",
                    &[&gateway_password(), &worker_password(), &operator_password()],
                )
                .await
                .expect("configure role passwords");
            admin.batch_execute(&s1).await.expect("apply 01_roles");
            admin.batch_execute(&s2).await.expect("apply 02_runtime");
            admin.batch_execute(&s3).await.expect("apply 03_ledgerdesk");
            admin.batch_execute(&s4).await.expect("apply 04_atelier");
            admin.batch_execute(&s5).await.expect("apply 05_b3zl");
            admin
        };

        admin
            .execute(
                "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
                 VALUES ($1, $2, '3.2'), ($3, $4, '3.2'), ($5, $6, '3.2')",
                &[
                    &DESK_IR_SHA256,
                    &DESK_SCHEMA_NAME,
                    &ATELIER_IR_SHA256,
                    &ATELIER_SCHEMA_NAME,
                    &B3ZL_IR_SHA256,
                    &B3ZL_SCHEMA_NAME,
                ],
            )
            .await
            .expect("seed runtime.schema_migrations for desk, atelier, b3zl");

        let idp = MockIdp::start().await;
        let gw_primary_dsn = dsn_for_role(
            &primary_dsn(),
            "pgaaf_gateway_role",
            &gateway_password(),
            &db_name,
        );

        let gw = GatewayServer::start_with_required_schemas(
            GatewayConfig {
                bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
                primary_dsn: gw_primary_dsn,
                standby_dsn: None,
                jwks_url: idp.jwks_url.clone(),
                oauth_issuer: idp.issuer.clone(),
                oauth_audience: "pgaaf-gateway".to_string(),
                pool_size: 8,
                max_standby_waiters: 4,
                standby_timeout_ms: 3_000,
            },
            vec![
                DESK_SCHEMA_NAME.to_string(),
                ATELIER_SCHEMA_NAME.to_string(),
                B3ZL_SCHEMA_NAME.to_string(),
            ],
        )
        .await
        .expect("start GatewayServer with desk, atelier, b3zl");

        Self {
            db_name,
            idp,
            gw,
            admin,
        }
    }

    async fn teardown(self) {
        self.gw.shutdown();
        self.idp.shutdown();
        drop(self.admin);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let admin_root = connect(&primary_dsn()).await;
        let _ = admin_root
            .batch_execute(&format!(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
                 WHERE datname = '{}' AND pid <> pg_backend_pid();",
                self.db_name
            ))
            .await;
        let _ = admin_root
            .batch_execute(&format!("DROP DATABASE IF EXISTS {};", self.db_name))
            .await;
    }
}

#[derive(Debug, Clone)]
struct SseFrame {
    event: String,
    data: String,
}

fn spawn_sse_reader(
    resp: reqwest::Response,
) -> (mpsc::UnboundedReceiver<SseFrame>, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = tokio::spawn(async move {
        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        let mut current_event = String::new();
        let mut data_lines: Vec<String> = Vec::new();

        while let Some(chunk_res) = stream.next().await {
            let Ok(bytes) = chunk_res else {
                break;
            };
            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(idx) = buf.find('\n') {
                let line = buf[..idx].trim_end_matches('\r').to_string();
                buf.drain(..=idx);
                if line.is_empty() {
                    if !current_event.is_empty() || !data_lines.is_empty() {
                        let ev = std::mem::take(&mut current_event);
                        let data = std::mem::take(&mut data_lines).join("\n");
                        let _ = tx.send(SseFrame { event: ev, data });
                    }
                } else if line.starts_with(':') {
                    continue;
                } else if let Some(ev) = line.strip_prefix("event:") {
                    current_event = ev.trim().to_string();
                } else if let Some(d) = line.strip_prefix("data:") {
                    data_lines.push(d.trim_start().to_string());
                }
            }
        }
        if !current_event.is_empty() || !data_lines.is_empty() {
            let _ = tx.send(SseFrame {
                event: current_event,
                data: data_lines.join("\n"),
            });
        }
    });
    (rx, handle)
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
        "FROM b3zl.bead b\nORDER BY b.created_at DESC",
        "FROM b3zl.bead b LEFT JOIN b3zl.lattice_link l ON l.source_bead_id = b.public_id ORDER BY b.created_at DESC",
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
