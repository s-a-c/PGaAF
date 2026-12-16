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
use pgaaf_forma::{FormaIR, FormaPackage};
use pgaaf_foundation::IDEMPOTENCY_KEY_HEADER;
use pgaaf_surface_tui::{
    SseMessage, SseRefreshDecision, TuiClient, TuiConfig, run_smoke, sse_refresh_decision,
};
use reqwest::header;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

const INVENTORY_MANIFEST_TOML: &str = r#"[package]
name = "inventory"
schema = "inventory"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/inventory"
"#;

const INVENTORY_MODELS_TOML: &str = r#"[entities.item]
aggregate_head = true
columns = [
   { name = "sku", type = "text" },
   { name = "stock", type = "integer", default = "0" },
]

[entities.item.ledger]
table_name = "item_fact"
partition_interval = "yearly"
partitions = [
   { suffix = "2026", from = "2026-01-01 00:00:00+00", to = "2027-01-01 00:00:00+00" },
   { suffix = "2027", from = "2027-01-01 00:00:00+00", to = "2028-01-01 00:00:00+00" },
]

[queries.list_items]
summary = "List inventory items in the active tenant and app instance."
required_roles = []
surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint"]
mcp_tier = "core"
resource_key_columns = []
params = []
returns = [
   { name = "item_id", pg_type = "uuid" },
   { name = "sku", pg_type = "text" },
   { name = "stock", pg_type = "integer" },
   { name = "ledger_seq", pg_type = "bigint" },
]
sql_body = """
SELECT
     i.public_id,
     i.sku,
     i.stock,
     i.ledger_seq
FROM inventory.item i
ORDER BY i.created_at DESC
"""
"#;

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

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn encode_form_body(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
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
        let secret_bytes: [u8; 32] = [0x55; 32];
        let signing_key = SigningKey::from_bytes(&secret_bytes);
        let verifying_key = signing_key.verifying_key();
        let x = URL_SAFE_NO_PAD.encode(verifying_key.as_bytes());
        let kid = "pgaaf-wave5-ed25519-1".to_string();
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

struct Wave5Env {
    db_name: String,
    idp: MockIdp,
    gw: GatewayHandle,
    admin: Client,
}

static CLUSTER_DDL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl Wave5Env {
    async fn start() -> Self {
        let simple = Uuid::now_v7().simple().to_string();
        let suffix = &simple[simple.len() - 12..];
        let db_name = format!("pgaaf_w5_{suffix}");
        let admin = {
            let _guard = CLUSTER_DDL_LOCK.lock().await;
            let admin_root = connect(&primary_dsn()).await;
            admin_root
                .batch_execute(&format!("CREATE DATABASE {db_name};"))
                .await
                .expect("create ephemeral wave5 db");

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

fn canonical_inventory_sha256() -> String {
    let ir = FormaIR::load_from_toml_strings(
        INVENTORY_MANIFEST_TOML,
        &[("models.toml", INVENTORY_MODELS_TOML)],
    )
    .expect("load inventory FormaIR");
    let pkg = FormaPackage::compile_ir(&ir).expect("compile inventory FormaPackage");
    pkg.manifest.package_sha256
}

async fn register_inventory_revision(env: &Wave5Env, author_jwt: &str) -> (Uuid, Uuid) {
    let http = reqwest::Client::new();
    let base = &env.gw.public_base_url;

    let create_proj_resp = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-inv-proj-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "slug": "inventory",
            "title": "Inventory",
            "target_schema": "inventory"
        }))
        .send()
        .await
        .expect("POST atelier.create_project");
    assert_eq!(create_proj_resp.status().as_u16(), 202);
    let proj_receipt: Value = create_proj_resp.json().await.expect("project receipt");
    let project_id = Uuid::parse_str(
        proj_receipt["public_id"]
            .as_str()
            .expect("project public_id"),
    )
    .expect("project UUID");

    let reg_rev_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-inv-rev-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "project_id": project_id,
            "version_label": "0.1.0",
            "manifest_toml": INVENTORY_MANIFEST_TOML,
            "models_toml": INVENTORY_MODELS_TOML
        }))
        .send()
        .await
        .expect("POST atelier.register_revision");
    assert_eq!(reg_rev_resp.status().as_u16(), 202);
    let rev_receipt: Value = reg_rev_resp.json().await.expect("revision receipt");
    let expected_sha = canonical_inventory_sha256();
    assert_eq!(
        rev_receipt["forma_ir_sha256"].as_str(),
        Some(expected_sha.as_str()),
        "register_revision must return canonical inventory forma_ir_sha256"
    );
    let revision_id = Uuid::parse_str(
        rev_receipt["public_id"]
            .as_str()
            .expect("revision public_id"),
    )
    .expect("revision UUID");

    let pub_resp = http
        .post(format!("{base}/v3/commands/atelier.publish_release"))
        .bearer_auth(author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-inv-rel-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "project_id": project_id,
            "revision_id": revision_id,
            "active_during": "[2020-01-01 00:00:00+00, 9999-01-01 00:00:00+00)",
            "channel": "stable"
        }))
        .send()
        .await
        .expect("POST atelier.publish_release");
    assert_eq!(pub_resp.status().as_u16(), 202);

    (project_id, revision_id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave5_web_atelier_preview_csrf_rbac_and_schema_scoped_sse() {
    let env = Wave5Env::start().await;
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("http client");
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let author = Uuid::now_v7();
    let atelier_viewer = Uuid::now_v7();
    let desk_viewer = Uuid::now_v7();

    let author_jwt = env.idp.mint_jwt(
        tenant,
        instance,
        author,
        &["atelier_author", "desk_operator", "b3zl_operator"],
        1,
    );
    let atelier_viewer_jwt =
        env.idp
            .mint_jwt(tenant, instance, atelier_viewer, &["atelier_viewer"], 1);
    let desk_viewer_jwt = env
        .idp
        .mint_jwt(tenant, instance, desk_viewer, &["desk_viewer"], 1);

    let (inv_project_id, _inv_rev_id) = register_inventory_revision(&env, &author_jwt).await;
    let expected_sha = canonical_inventory_sha256();

    // 1. POST /web/apps/atelier/preview as atelier_author -> 200 OK with canonical SHA-256
    let valid_form = encode_form_body(&[
        ("manifest_toml", INVENTORY_MANIFEST_TOML),
        ("models_toml", INVENTORY_MODELS_TOML),
        ("expected_sha256", ""),
    ]);
    let preview_ok = http
        .post(format!("{base}/web/apps/atelier/preview"))
        .bearer_auth(&author_jwt)
        .header("x-requested-with", "fetch")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(valid_form.clone())
        .send()
        .await
        .expect("POST preview as atelier_author");
    assert_eq!(preview_ok.status().as_u16(), 200);
    let preview_ok_html = preview_ok.text().await.expect("preview ok text");
    assert!(
        preview_ok_html.contains("badge ok") && preview_ok_html.contains(&expected_sha),
        "expected valid preview with canonical SHA {expected_sha}, got:\n{preview_ok_html}"
    );

    // 2. 3VL-violating LEFT JOIN TOML -> 200 OK with invalid badge and 3VL diagnostic
    let bad_3vl_models = INVENTORY_MODELS_TOML.replace(
        "FROM inventory.item i\nORDER BY i.created_at DESC",
        "FROM inventory.item i LEFT JOIN inventory.item i2 ON i2.public_id = i.public_id ORDER BY i.created_at DESC",
    );
    assert_ne!(bad_3vl_models, INVENTORY_MODELS_TOML);
    let bad_3vl_form = encode_form_body(&[
        ("manifest_toml", INVENTORY_MANIFEST_TOML),
        ("models_toml", &bad_3vl_models),
        ("expected_sha256", ""),
    ]);
    let preview_3vl = http
        .post(format!("{base}/web/apps/atelier/preview"))
        .bearer_auth(&author_jwt)
        .header("x-requested-with", "fetch")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(bad_3vl_form)
        .send()
        .await
        .expect("POST 3VL preview");
    assert_eq!(preview_3vl.status().as_u16(), 200);
    let preview_3vl_html = preview_3vl.text().await.expect("preview 3vl text");
    assert!(
        preview_3vl_html.contains("badge danger")
            && (preview_3vl_html.to_ascii_lowercase().contains("outer join")
                || preview_3vl_html.to_ascii_lowercase().contains("left")
                || preview_3vl_html.to_ascii_lowercase().contains("3vl")),
        "expected invalid 3VL diagnostic for LEFT JOIN, got:\n{preview_3vl_html}"
    );

    // 3. POST /web/apps/atelier/preview as atelier_viewer -> 200 OK (pins atelier.list_projects RBAC coupling)
    let preview_viewer = http
        .post(format!("{base}/web/apps/atelier/preview"))
        .bearer_auth(&atelier_viewer_jwt)
        .header("x-requested-with", "fetch")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(valid_form.clone())
        .send()
        .await
        .expect("POST preview as atelier_viewer");
    assert_eq!(preview_viewer.status().as_u16(), 200);
    let preview_viewer_html = preview_viewer.text().await.expect("viewer preview text");
    assert!(preview_viewer_html.contains(&expected_sha));

    // 4. POST /web/apps/atelier/preview as desk_viewer -> 403 Forbidden
    let preview_desk_viewer = http
        .post(format!("{base}/web/apps/atelier/preview"))
        .bearer_auth(&desk_viewer_jwt)
        .header("x-requested-with", "fetch")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(valid_form.clone())
        .send()
        .await
        .expect("POST preview as desk_viewer");
    assert_eq!(
        preview_desk_viewer.status().as_u16(),
        403,
        "desk_viewer must receive 403 Forbidden on Atelier preview"
    );

    // 5. Cookie-authenticated POST /web/apps/atelier/preview without Origin -> 403 Forbidden
    let session_resp = http
        .post(format!("{base}/web/session"))
        .json(&json!({ "token": author_jwt }))
        .send()
        .await
        .expect("POST /web/session");
    assert_eq!(session_resp.status().as_u16(), 204);
    let set_cookie = session_resp
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("Set-Cookie header")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string();

    let csrf_resp = http
        .post(format!("{base}/web/apps/atelier/preview"))
        .header(header::COOKIE, &set_cookie)
        .header("x-requested-with", "fetch")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(valid_form.clone())
        .send()
        .await
        .expect("cookie POST preview without Origin");
    assert_eq!(
        csrf_resp.status().as_u16(),
        403,
        "cookie-authenticated preview without Origin must fail closed with 403"
    );

    // 6. Schema-scoped Web SSE: open GET /web/events?schema=atelier with multi-role JWT
    let atelier_sse_resp = http
        .get(format!("{base}/web/events?schema=atelier"))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET /web/events?schema=atelier");
    assert_eq!(atelier_sse_resp.status().as_u16(), 200);
    let (mut atelier_rx, atelier_sse_handle) = spawn_sse_reader(atelier_sse_resp);

    tokio::time::sleep(Duration::from_secs(1)).await;

    // Unrelated desk command
    let desk_cmd = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-sse-desk-{}", Uuid::now_v7()),
        )
        .json(&json!({ "title": "Wave5 unrelated desk item", "priority": 2 }))
        .send()
        .await
        .expect("POST desk.create_work_item");
    assert_eq!(desk_cmd.status().as_u16(), 202);
    tokio::time::sleep(Duration::from_secs(1)).await;

    // Unrelated b3zl command
    let b3zl_cmd = http
        .post(format!("{base}/v3/commands/b3zl.create_bead"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-sse-b3zl-{}", Uuid::now_v7()),
        )
        .json(&json!({ "label": "wave5-bead", "owner": "alice" }))
        .send()
        .await
        .expect("POST b3zl.create_bead");
    assert_eq!(b3zl_cmd.status().as_u16(), 202);
    tokio::time::sleep(Duration::from_secs(1)).await;

    // Assert zero event: app and zero event: board arrived before the atelier command
    let mut pre_frames = Vec::new();
    while let Ok(frame) = atelier_rx.try_recv() {
        pre_frames.push(frame);
    }
    assert!(
        !pre_frames
            .iter()
            .any(|f| f.event == "app" || f.event == "board"),
        "atelier SSE stream must ignore desk and b3zl events; got frames: {pre_frames:?}"
    );

    // Matching atelier command -> first event: app arrives
    let atelier_cmd = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-sse-atelier-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "slug": "sse-proj",
            "title": "SSE Project",
            "target_schema": "sseproj"
        }))
        .send()
        .await
        .expect("POST atelier.create_project");
    assert_eq!(atelier_cmd.status().as_u16(), 202);

    let atelier_app_frame = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(frame) = atelier_rx.recv().await {
            if frame.event == "app" {
                return frame;
            }
        }
        panic!("atelier SSE stream closed before emitting event: app");
    })
    .await
    .expect("timeout waiting for event: app on ?schema=atelier");
    assert!(
        atelier_app_frame.data.contains("sse-proj"),
        "atelier event: app should include newly created project, got:\n{}",
        atelier_app_frame.data
    );

    // Open GET /web/events?schema=b3zl, run b3zl.create_bead, assert event: app
    let b3zl_sse_resp = http
        .get(format!("{base}/web/events?schema=b3zl"))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET /web/events?schema=b3zl");
    assert_eq!(b3zl_sse_resp.status().as_u16(), 200);
    let (mut b3zl_rx, b3zl_sse_handle) = spawn_sse_reader(b3zl_sse_resp);

    let b3zl_cmd2 = http
        .post(format!("{base}/v3/commands/b3zl.create_bead"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-sse-b3zl-2-{}", Uuid::now_v7()),
        )
        .json(&json!({ "label": "wave5-bead-live", "owner": "bob" }))
        .send()
        .await
        .expect("POST b3zl.create_bead #2");
    assert_eq!(b3zl_cmd2.status().as_u16(), 202);

    let b3zl_app_frame = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(frame) = b3zl_rx.recv().await {
            if frame.event == "app" {
                return frame;
            }
        }
        panic!("b3zl SSE stream closed before emitting event: app");
    })
    .await
    .expect("timeout waiting for event: app on ?schema=b3zl");
    assert!(
        b3zl_app_frame.data.contains("wave5-bead-live"),
        "b3zl event: app should include newly created bead, got:\n{}",
        b3zl_app_frame.data
    );

    // Drain any trailing event: state from the previous atelier command
    tokio::time::sleep(Duration::from_millis(200)).await;
    while atelier_rx.try_recv().is_ok() {}

    // Cross-tenant isolation: different (tenant_id, app_instance_id) runs atelier.create_project
    let other_tenant_jwt = env.idp.mint_jwt(
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        &["atelier_author"],
        1,
    );
    let cross_tenant_cmd = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&other_tenant_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-sse-other-tenant-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "slug": "other-tenant-proj",
            "title": "Other Tenant",
            "target_schema": "othertenant"
        }))
        .send()
        .await
        .expect("POST cross-tenant atelier.create_project");
    assert_eq!(cross_tenant_cmd.status().as_u16(), 202);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(
        atelier_rx.try_recv().is_err(),
        "cross-tenant atelier command must emit zero frames on first tenant's SSE stream"
    );

    atelier_sse_handle.abort();
    b3zl_sse_handle.abort();

    // 7. Commit after preview via POST /web/commands/atelier.register_revision (form-encoded author session)
    let commit_form = encode_form_body(&[
        ("project_id", &inv_project_id.to_string()),
        ("version_label", "0.2.0"),
        ("manifest_toml", INVENTORY_MANIFEST_TOML),
        ("models_toml", INVENTORY_MODELS_TOML),
    ]);
    let web_commit = http
        .post(format!("{base}/web/commands/atelier.register_revision"))
        .header(header::COOKIE, &set_cookie)
        .header(header::ORIGIN, &base)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(commit_form)
        .send()
        .await
        .expect("POST /web/commands/atelier.register_revision");
    assert_eq!(
        web_commit.status().as_u16(),
        303,
        "form-encoded Web command must redirect on success"
    );

    let revs_after_commit: Value = http
        .get(format!(
            "{base}/v3/queries/atelier.list_revisions?project_id={inv_project_id}"
        ))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET atelier.list_revisions")
        .json()
        .await
        .expect("list_revisions json");
    let revs_arr = revs_after_commit
        .as_array()
        .expect("revisions array");
    assert!(
        revs_arr.iter().any(|r| {
            r["version_label"].as_str() == Some("0.2.0")
                && r["forma_ir_sha256"].as_str() == Some(expected_sha.as_str())
        }),
        "committed revision 0.2.0 must carry canonical preview digest {expected_sha}; got {revs_after_commit}"
    );
    let rev_count_before_hostile = revs_arr.len();

    // 8. Hostile query sql_body breaking out of BEGIN ATOMIC ... END
    let hostile_sql_body = "SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1";
    let original_sql_body = "SELECT\n     i.public_id,\n     i.sku,\n     i.stock,\n     i.ledger_seq\nFROM inventory.item i\nORDER BY i.created_at DESC";
    let hostile_models = INVENTORY_MODELS_TOML.replace(original_sql_body, hostile_sql_body);
    assert_ne!(hostile_models, INVENTORY_MODELS_TOML);

    let hostile_reg = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-hostile-rev-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "project_id": inv_project_id,
            "version_label": "0.9.9-hostile",
            "manifest_toml": INVENTORY_MANIFEST_TOML,
            "models_toml": hostile_models
        }))
        .send()
        .await
        .expect("POST hostile atelier.register_revision");
    assert_eq!(
        hostile_reg.status().as_u16(),
        400,
        "hostile multi-statement sql_body must fail closed with 400 Bad Request"
    );

    let revs_after_hostile: Value = http
        .get(format!(
            "{base}/v3/queries/atelier.list_revisions?project_id={inv_project_id}"
        ))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET atelier.list_revisions after hostile")
        .json()
        .await
        .expect("list_revisions json");
    assert_eq!(
        revs_after_hostile.as_array().map(Vec::len),
        Some(rev_count_before_hostile),
        "hostile revision must insert zero atelier.model_revision rows"
    );

    let hostile_form = encode_form_body(&[
        ("manifest_toml", INVENTORY_MANIFEST_TOML),
        ("models_toml", &hostile_models),
        ("expected_sha256", ""),
    ]);
    let hostile_preview = http
        .post(format!("{base}/web/apps/atelier/preview"))
        .bearer_auth(&author_jwt)
        .header("x-requested-with", "fetch")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(hostile_form)
        .send()
        .await
        .expect("POST hostile preview");
    assert_eq!(hostile_preview.status().as_u16(), 200);
    let hostile_preview_html = hostile_preview.text().await.expect("hostile preview html");
    assert!(
        hostile_preview_html.contains("badge danger")
            && hostile_preview_html
                .contains("must be exactly one SQL statement: trailing SQL after statement 1"),
        "hostile preview must report invalid with exact multi-statement diagnostic, got:\n{hostile_preview_html}"
    );

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave5_tui_smoke_supports_default_desk_and_non_desk_schema() {
    let env = Wave5Env::start().await;
    let base = env.gw.public_base_url.clone();
    let http = reqwest::Client::new();

    let jwt = env.idp.mint_jwt(
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        &["desk_operator", "atelier_author"],
        1,
    );

    // 1. Default desk smoke (schema: None)
    let desk_report = run_smoke(TuiConfig::new(base.clone(), Some(jwt.clone())))
        .await
        .expect("TUI smoke for default desk schema");
    assert_eq!(desk_report.marker, "PGAAF_TUI_SMOKE_OK");
    assert_eq!(desk_report.active_schema, "desk");

    // 2. Non-desk atelier smoke (schema: Some("atelier"))
    let mut atelier_cfg = TuiConfig::new(base.clone(), Some(jwt.clone()));
    atelier_cfg.schema = Some("atelier".to_string());
    let atelier_report = run_smoke(atelier_cfg)
        .await
        .expect("TUI smoke for atelier schema");
    assert_eq!(atelier_report.marker, "PGAAF_TUI_SMOKE_OK");
    assert_eq!(atelier_report.active_schema, "atelier");

    // 3. Subscribe to TUI multiplexed "all" SSE and verify sse_refresh_decision on live atelier delta
    let client = TuiClient::new(base.clone(), Some(jwt.clone()));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sse_handle = client
        .subscribe_events("all", tx)
        .await
        .expect("TUI subscribe_events(all)");

    let create_proj = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-tui-sse-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "slug": "tui-sse-proj",
            "title": "TUI SSE Project",
            "target_schema": "tuisseproj"
        }))
        .send()
        .await
        .expect("POST atelier.create_project for TUI SSE");
    assert_eq!(create_proj.status().as_u16(), 202);

    let saw_atelier_delta = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(msg) = rx.recv().await {
            if let SseMessage::Delta { payload, .. } = msg {
                let top_matches = payload["contract_id"]
                    .as_str()
                    .is_some_and(|c| c.starts_with("atelier."));
                let nested_matches = payload["events"]
                    .as_array()
                    .is_some_and(|events| {
                        events.iter().any(|ev| {
                            ev["contract_id"]
                                .as_str()
                                .is_some_and(|c| c.starts_with("atelier."))
                        })
                    });
                let has_atelier = top_matches || nested_matches;
                let decision = sse_refresh_decision(&payload, "atelier");
                if has_atelier {
                    assert_eq!(
                        decision,
                        SseRefreshDecision::Refresh,
                        "atelier.* delta must produce Refresh: {payload}"
                    );
                    return true;
                } else {
                    assert_eq!(
                        decision,
                        SseRefreshDecision::Skip,
                        "non-atelier delta must produce Skip: {payload}"
                    );
                }
            }
        }
        false
    })
    .await
    .expect("timeout waiting for atelier.* delta on TUI SSE");
    assert!(saw_atelier_delta, "expected at least one atelier.* delta");

    sse_handle.abort();
    env.teardown().await;
}

async fn run_dba_ops_apply_atelier(args: &[&str]) -> std::process::Output {
    let mut cmd_args = vec![
        "run",
        "-q",
        "-p",
        "pgaaf-bin-dba-ops",
        "--",
        "migrate",
        "apply-atelier",
    ];
    cmd_args.extend_from_slice(args);
    Command::new(env!("CARGO"))
        .args(cmd_args)
        .current_dir(workspace_root())
        .output()
        .await
        .expect("spawn pgaaf-bin-dba-ops")
}

async fn schema_migrations_count(admin: &Client) -> i64 {
    admin
        .query_one("SELECT count(*) FROM runtime.schema_migrations", &[])
        .await
        .expect("count runtime.schema_migrations")
        .get(0)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave5_dba_ops_apply_atelier_deploys_verified_revision_to_pg19_and_discover_surface() {
    let env = Wave5Env::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let author = Uuid::now_v7();
    let author_jwt = env.idp.mint_jwt(
        tenant,
        instance,
        author,
        &["atelier_author", "desk_operator", "b3zl_operator"],
        1,
    );

    let (inv_project_id, _inv_rev_id) = register_inventory_revision(&env, &author_jwt).await;
    let inv_project_str = inv_project_id.to_string();
    let expected_inv_sha = canonical_inventory_sha256();

    // 1. Bind the direct PG operator session under A2 FORCE RLS
    let atelier_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_direct_operator",
        &operator_password(),
        &env.db_name,
    );
    let op_client = connect(&atelier_dsn).await;
    let op_sys_user: Option<String> = op_client
        .query_one("SELECT SYSTEM_USER", &[])
        .await
        .expect("query SYSTEM_USER")
        .get(0);
    let op_sys_user = op_sys_user.expect("SYSTEM_USER must not be NULL under scram-sha-256");
    drop(op_client);

    env.admin
        .execute(
            "INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) \
             VALUES ($1, $2, $3, $4, '{}'::text[]) \
             ON CONFLICT (system_user_dn) DO UPDATE SET tenant_id = EXCLUDED.tenant_id, app_instance_id = EXCLUDED.app_instance_id",
            &[&tenant, &instance, &author, &op_sys_user],
        )
        .await
        .expect("bind pgaaf_direct_operator in runtime.principal_bindings");

    // 2. Create per-run unique least-privilege apply login role
    let suffix = env
        .db_name
        .strip_prefix("pgaaf_w5_")
        .expect("wave5 db suffix");
    let apply_role = format!("pgaaf_apply_{suffix}");
    let op_pw = operator_password();
    let op_pw_escaped = op_pw.replace('\'', "''");
    env.admin
        .batch_execute(&format!(
            "CREATE ROLE {apply_role} LOGIN PASSWORD '{op_pw_escaped}' NOSUPERUSER NOBYPASSRLS INHERIT;\n\
             GRANT pgaaf_migration_owner, pgaaf_kernel_exec TO {apply_role};\n\
             GRANT CREATE ON DATABASE {} TO {apply_role};",
            env.db_name
        ))
        .await
        .expect("create least-privilege apply login role");

    let apply_dsn = dsn_for_role(&primary_dsn(), &apply_role, &op_pw, &env.db_name);
    let superuser_dsn = dsn_for_db(&primary_dsn(), &env.db_name);

    let initial_migrations_count = schema_migrations_count(&env.admin).await;

    // 3. Negative: --channel missing fails non-zero before mutating DB
    let out_missing_ch = run_dba_ops_apply_atelier(&[
        "--dsn",
        &apply_dsn,
        "--atelier-dsn",
        &atelier_dsn,
        "--project",
        &inv_project_str,
        "--channel",
        "missing",
    ])
    .await;
    assert!(
        !out_missing_ch.status.success(),
        "--channel missing must fail non-zero"
    );
    assert_eq!(
        schema_migrations_count(&env.admin).await,
        initial_migrations_count
    );

    // 4. Negative (i): --atelier-dsn = superuser DSN -> stderr contains "non-superuser"
    let out_super_atelier = run_dba_ops_apply_atelier(&[
        "--dsn",
        &apply_dsn,
        "--atelier-dsn",
        &superuser_dsn,
        "--project",
        &inv_project_str,
        "--channel",
        "stable",
    ])
    .await;
    assert!(!out_super_atelier.status.success());
    let stderr_i = String::from_utf8_lossy(&out_super_atelier.stderr);
    assert!(
        stderr_i.contains("non-superuser"),
        "expected 'non-superuser' in stderr, got: {stderr_i}"
    );
    assert_eq!(
        schema_migrations_count(&env.admin).await,
        initial_migrations_count
    );

    // 5. Negative (ii): --dsn = superuser DSN -> stderr contains "non-superuser"
    let out_super_dsn = run_dba_ops_apply_atelier(&[
        "--dsn",
        &superuser_dsn,
        "--atelier-dsn",
        &atelier_dsn,
        "--project",
        &inv_project_str,
        "--channel",
        "stable",
    ])
    .await;
    assert!(!out_super_dsn.status.success());
    let stderr_ii = String::from_utf8_lossy(&out_super_dsn.stderr);
    assert!(
        stderr_ii.contains("non-superuser"),
        "expected 'non-superuser' in stderr, got: {stderr_ii}"
    );
    assert_eq!(
        schema_migrations_count(&env.admin).await,
        initial_migrations_count
    );

    // 6. Negative (iii): project target_schema ("catalog") != compiled package schema ("inventory")
    let catalog_proj_resp = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-cat-proj-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "slug": "catalog",
            "title": "Catalog Mismatch",
            "target_schema": "catalog"
        }))
        .send()
        .await
        .expect("POST catalog project");
    assert_eq!(catalog_proj_resp.status().as_u16(), 202);
    let catalog_proj_id = catalog_proj_resp
        .json::<Value>()
        .await
        .expect("catalog proj json")["public_id"]
        .as_str()
        .expect("catalog project_id")
        .to_string();

    let catalog_rev_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-cat-rev-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "project_id": catalog_proj_id,
            "version_label": "0.1.0",
            "manifest_toml": INVENTORY_MANIFEST_TOML,
            "models_toml": INVENTORY_MODELS_TOML
        }))
        .send()
        .await
        .expect("POST catalog mismatch revision");
    assert_eq!(catalog_rev_resp.status().as_u16(), 202);
    let catalog_rev_id = catalog_rev_resp
        .json::<Value>()
        .await
        .expect("catalog rev json")["public_id"]
        .as_str()
        .expect("catalog revision_id")
        .to_string();

    let out_mismatch = run_dba_ops_apply_atelier(&[
        "--dsn",
        &apply_dsn,
        "--atelier-dsn",
        &atelier_dsn,
        "--project",
        &catalog_proj_id,
        "--revision",
        &catalog_rev_id,
    ])
    .await;
    assert!(!out_mismatch.status.success());
    let stderr_iii = String::from_utf8_lossy(&out_mismatch.stderr);
    assert!(
        stderr_iii.contains("does not match"),
        "expected 'does not match' in stderr, got: {stderr_iii}"
    );
    assert_eq!(
        schema_migrations_count(&env.admin).await,
        initial_migrations_count
    );

    // 7. Negative (iv): project in another tenant/app_instance invisible under FORCE RLS
    let other_author_jwt = env.idp.mint_jwt(
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        &["atelier_author"],
        1,
    );
    let (other_proj_id, other_rev_id) =
        register_inventory_revision(&env, &other_author_jwt).await;
    let out_rls = run_dba_ops_apply_atelier(&[
        "--dsn",
        &apply_dsn,
        "--atelier-dsn",
        &atelier_dsn,
        "--project",
        &other_proj_id.to_string(),
        "--revision",
        &other_rev_id.to_string(),
    ])
    .await;
    assert!(!out_rls.status.success());
    let stderr_iv = String::from_utf8_lossy(&out_rls.stderr);
    assert!(
        stderr_iv.contains("not found or not visible under FORCE RLS"),
        "expected FORCE RLS visibility error in stderr, got: {stderr_iv}"
    );
    assert_eq!(
        schema_migrations_count(&env.admin).await,
        initial_migrations_count
    );

    // 8. Positive: apply inventory via --channel stable
    let out_apply = run_dba_ops_apply_atelier(&[
        "--dsn",
        &apply_dsn,
        "--atelier-dsn",
        &atelier_dsn,
        "--project",
        &inv_project_str,
        "--channel",
        "stable",
    ])
    .await;
    let stdout_apply = String::from_utf8_lossy(&out_apply.stdout);
    let stderr_apply = String::from_utf8_lossy(&out_apply.stderr);
    assert!(
        out_apply.status.success(),
        "apply-atelier for inventory failed:\nstdout={stdout_apply}\nstderr={stderr_apply}"
    );
    assert!(
        stdout_apply.contains("dba-ops migrate apply ok: schema=inventory"),
        "unexpected apply stdout: {stdout_apply}"
    );

    let inv_sha_in_ledger: Option<String> = env
        .admin
        .query_opt(
            "SELECT package_sha256 FROM runtime.schema_migrations WHERE schema_name = 'inventory' ORDER BY applied_at DESC LIMIT 1",
            &[],
        )
        .await
        .expect("query inventory schema_migrations")
        .map(|r| r.get(0));
    assert_eq!(inv_sha_in_ledger.as_deref(), Some(expected_inv_sha.as_str()));

    let surface_doc: Value = http
        .get(format!("{base}/v3/surface?surface=http&tier=all"))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET /v3/surface")
        .json()
        .await
        .expect("surface json");
    assert!(
        surface_doc["operations"]
            .as_array()
            .is_some_and(|ops| ops
                .iter()
                .any(|op| op["contract_id"].as_str() == Some("inventory.list_items"))),
        "GET /v3/surface must expose inventory.list_items (A5), got: {surface_doc}"
    );

    // Re-run exact same --channel stable -> exit 0 with (already applied)
    let out_reapply = run_dba_ops_apply_atelier(&[
        "--dsn",
        &apply_dsn,
        "--atelier-dsn",
        &atelier_dsn,
        "--project",
        &inv_project_str,
        "--channel",
        "stable",
    ])
    .await;
    let stdout_reapply = String::from_utf8_lossy(&out_reapply.stdout);
    assert!(
        out_reapply.status.success() && stdout_reapply.contains("(already applied)"),
        "expected idempotent (already applied), status={:?}, stdout={stdout_reapply}, stderr={}",
        out_reapply.status,
        String::from_utf8_lossy(&out_reapply.stderr)
    );

    // 9. Occupied schema refusal for second inventory revision with different SHA
    let inv_models_v2 = INVENTORY_MODELS_TOML.replace("default = \"0\"", "default = \"1\"");
    assert_ne!(inv_models_v2, INVENTORY_MODELS_TOML);
    let rev2_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-inv-rev2-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "project_id": inv_project_id,
            "version_label": "0.2.0",
            "manifest_toml": INVENTORY_MANIFEST_TOML,
            "models_toml": inv_models_v2
        }))
        .send()
        .await
        .expect("POST inventory rev2");
    assert_eq!(rev2_resp.status().as_u16(), 202);
    let rev2_id = rev2_resp.json::<Value>().await.expect("rev2 json")["public_id"]
        .as_str()
        .expect("rev2 public_id")
        .to_string();

    let count_before_refusal = schema_migrations_count(&env.admin).await;
    let out_occupied = run_dba_ops_apply_atelier(&[
        "--dsn",
        &apply_dsn,
        "--atelier-dsn",
        &atelier_dsn,
        "--project",
        &inv_project_str,
        "--revision",
        &rev2_id,
    ])
    .await;
    assert!(!out_occupied.status.success());
    let stderr_occupied = String::from_utf8_lossy(&out_occupied.stderr);
    assert!(
        stderr_occupied.contains("already deployed with package_sha256"),
        "expected occupied schema error, got: {stderr_occupied}"
    );
    assert_eq!(
        schema_migrations_count(&env.admin).await,
        count_before_refusal
    );

    // 10. A4 negative and cross-surface visibility
    let inv_query_resp = http
        .get(format!("{base}/v3/queries/inventory.list_items"))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET /v3/queries/inventory.list_items");
    assert_eq!(
        inv_query_resp.status().as_u16(),
        404,
        "uncompiled inventory schema must return 404 on /v3/queries (A4)"
    );

    let inv_web_resp = http
        .get(format!("{base}/web/apps/inventory"))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET /web/apps/inventory");
    assert_eq!(inv_web_resp.status().as_u16(), 200);
    let inv_web_html = inv_web_resp.text().await.expect("web inventory html");
    assert!(
        inv_web_html.contains("error-banner") && inv_web_html.contains("Query unavailable:"),
        "GET /web/apps/inventory must render inline uncompiled-schema banner, got:\n{inv_web_html}"
    );

    let gw_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &env.db_name,
    );
    let gw_client = connect(&gw_dsn).await;
    gw_client.batch_execute("BEGIN;").await.expect("begin gw tx");
    gw_client
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.app_instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'atelier_author,desk_operator,b3zl_operator', true)",
            &[&tenant.to_string(), &instance.to_string(), &author.to_string()],
        )
        .await
        .expect("set pooled ctx on gateway client");
    for surface in ["http", "tui", "desktop-slint"] {
        let envelope: Value = gw_client
            .query_one("SELECT runtime.discover_surface($1, 3, 'all')", &[&surface])
            .await
            .unwrap_or_else(|e| panic!("discover_surface('{surface}') failed: {e}"))
            .get(0);
        assert!(
            envelope["operations"]
                .as_array()
                .is_some_and(|ops| ops
                    .iter()
                    .any(|op| op["contract_id"].as_str() == Some("inventory.list_items"))),
            "discover_surface('{surface}', 3, 'all') must include inventory.list_items"
        );
    }
    gw_client
        .batch_execute("ROLLBACK;")
        .await
        .expect("rollback gw tx");
    drop(gw_client);

    // 11. Register b3zl revision and prove --revision exact-SHA short-circuit
    let b3zl_proj_resp = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-b3zl-proj-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "slug": "b3zl",
            "title": "B3ZL",
            "target_schema": "b3zl"
        }))
        .send()
        .await
        .expect("POST b3zl project");
    assert_eq!(b3zl_proj_resp.status().as_u16(), 202);
    let b3zl_proj_id = b3zl_proj_resp
        .json::<Value>()
        .await
        .expect("b3zl proj json")["public_id"]
        .as_str()
        .expect("b3zl project_id")
        .to_string();

    let b3zl_manifest =
        std::fs::read_to_string(workspace_root().join("forma/b3zl/forma.toml"))
            .expect("read forma/b3zl/forma.toml");
    let b3zl_models =
        std::fs::read_to_string(workspace_root().join("forma/b3zl/models/b3zl.toml"))
            .expect("read forma/b3zl/models/b3zl.toml");

    let b3zl_rev_resp = http
        .post(format!("{base}/v3/commands/atelier.register_revision"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-b3zl-rev-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "project_id": b3zl_proj_id,
            "version_label": "0.1.0",
            "manifest_toml": b3zl_manifest,
            "models_toml": b3zl_models
        }))
        .send()
        .await
        .expect("POST b3zl revision");
    assert_eq!(b3zl_rev_resp.status().as_u16(), 202);
    let b3zl_rev_id = b3zl_rev_resp
        .json::<Value>()
        .await
        .expect("b3zl rev json")["public_id"]
        .as_str()
        .expect("b3zl rev public_id")
        .to_string();

    let out_b3zl = run_dba_ops_apply_atelier(&[
        "--dsn",
        &apply_dsn,
        "--atelier-dsn",
        &atelier_dsn,
        "--project",
        &b3zl_proj_id,
        "--revision",
        &b3zl_rev_id,
    ])
    .await;
    let stdout_b3zl = String::from_utf8_lossy(&out_b3zl.stdout);
    assert!(
        out_b3zl.status.success() && stdout_b3zl.contains("(already applied)"),
        "expected b3zl exact-SHA short-circuit, status={:?}, stdout={stdout_b3zl}, stderr={}",
        out_b3zl.status,
        String::from_utf8_lossy(&out_b3zl.stderr)
    );

    // 12. Compiled DomainModule execution still passes
    let post_atelier = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&author_jwt)
        .header(
            IDEMPOTENCY_KEY_HEADER,
            format!("w5-post-atelier-{}", Uuid::now_v7()),
        )
        .json(&json!({
            "slug": "post-deploy-check",
            "title": "Post Deploy Check",
            "target_schema": "postcheck"
        }))
        .send()
        .await
        .expect("POST atelier.create_project post-deploy");
    assert_eq!(post_atelier.status().as_u16(), 202);

    let post_desk = http
        .get(format!("{base}/v3/queries/desk.list_work_items"))
        .bearer_auth(&author_jwt)
        .send()
        .await
        .expect("GET desk.list_work_items post-deploy");
    assert_eq!(post_desk.status().as_u16(), 200);

    // Clean up per-run apply role before dropping DB
    env.admin
        .batch_execute(&format!(
            "REVOKE CREATE ON DATABASE {} FROM {apply_role};\n\
             DROP ROLE IF EXISTS {apply_role};",
            env.db_name
        ))
        .await
        .expect("cleanup per-run apply role");

    env.teardown().await;
}
