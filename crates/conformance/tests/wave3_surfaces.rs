#![forbid(unsafe_code)]

use axum::routing::get;
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use futures_util::StreamExt;
use pgaaf_bin_gateway::{GatewayConfig, GatewayHandle, GatewayServer};
use pgaaf_conformance::{
    gateway_password, operator_password, primary_dsn, standby_dsn, worker_password,
};
use pgaaf_decision_ledgerdesk::generated::{FORMA_IR_SHA256, FORMA_SCHEMA_NAME};
use pgaaf_foundation::{COMMIT_TOKEN_HEADER, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER};
use pgaaf_surface_a2ui::{A2UI_VERSION, LEDGERDESK_SURFACE_ID, assert_no_raw_null};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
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

fn cli_binary_path() -> PathBuf {
    let status = Command::new("cargo")
        .args(["build", "-p", "pgaaf-bin-cli"])
        .current_dir(workspace_root())
        .status()
        .expect("build pgaaf-bin-cli");
    assert!(status.success(), "cargo build -p pgaaf-bin-cli must succeed");
    workspace_root()
        .join("target")
        .join("debug")
        .join("pgaaf-bin-cli")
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
        let secret_bytes: [u8; 32] = [0x43; 32];
        let signing_key = SigningKey::from_bytes(&secret_bytes);
        let verifying_key = signing_key.verifying_key();
        let x = URL_SAFE_NO_PAD.encode(verifying_key.as_bytes());
        let kid = "pgaaf-wave3-ed25519-1".to_string();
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

struct TestEnv {
    db_name: String,
    idp: MockIdp,
    gw: GatewayHandle,
    admin: Client,
}

static CLUSTER_DDL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl TestEnv {
    async fn start() -> Self {
        let simple = Uuid::now_v7().simple().to_string();
        let suffix = &simple[simple.len() - 12..];
        let db_name = format!("pgaaf_w3_{suffix}");
        let admin = {
            let _guard = CLUSTER_DDL_LOCK.lock().await;
            let admin_root = connect(&primary_dsn()).await;
            admin_root
                .batch_execute(&format!("CREATE DATABASE {db_name};"))
                .await
                .expect("create ephemeral wave3 db");

            let dir = sql_dir();
            let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("01");
            let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("02");
            let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("03");

            let admin = connect(&dsn_for_db(&primary_dsn(), &db_name)).await;
            admin
                .execute(
                    "SELECT set_config('pgaaf.gateway_password', $1, false), \
                            set_config('pgaaf.worker_password', $2, false), \
                            set_config('pgaaf.operator_password', $3, false)",
                    &[&gateway_password(), &worker_password(), &operator_password()],
                )
                .await
                .expect("configure passwords");
            admin.batch_execute(&s1).await.expect("apply 01");
            admin.batch_execute(&s2).await.expect("apply 02");
            admin.batch_execute(&s3).await.expect("apply 03");
            admin
        };
        let desk_sha = pgaaf_strata::PgWire(
            pgaaf_core_axioms::Sha256Digest::from_hex(FORMA_IR_SHA256).expect("desk sha"),
        );
        admin
            .execute(
                "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
                 VALUES ($1, $2, '3.2')",
                &[&desk_sha, &FORMA_SCHEMA_NAME],
            )
            .await
            .expect("seed schema_migrations");

        // Wait for CREATE DATABASE + schema DDL to replicate to standby
        let lsn_str: String = admin
            .query_one("SELECT pg_current_wal_lsn()::text", &[])
            .await
            .expect("read primary lsn")
            .get(0);
        let standby_root = connect(&standby_dsn()).await;
        let _ = standby_root
            .simple_query(&format!(
                "WAIT FOR LSN '{lsn_str}' WITH (TIMEOUT '5000ms', NO_THROW)"
            ))
            .await;

        let idp = MockIdp::start().await;
        let gw_primary_dsn =
            dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), &db_name);
        let gw_standby_dsn =
            dsn_for_role(&standby_dsn(), "pgaaf_gateway_role", &gateway_password(), &db_name);

        let gw = GatewayServer::start(GatewayConfig {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            primary_dsn: gw_primary_dsn,
            primary_dsns: Vec::new(),
            standby_dsn: Some(gw_standby_dsn),
            standby_dsns: Vec::new(),
            jwks_url: idp.jwks_url.clone(),
            oauth_issuer: idp.issuer.clone(),
            oauth_audience: "pgaaf-gateway".to_string(),
            pool_size: 8,
            max_standby_waiters: 4,
            standby_timeout_ms: 3_000,
            pool_budget: None,
            metrics_bind: None,
            telemetry_sink: None,
            otlp_endpoint: None,
        })
        .await
        .expect("start GatewayServer");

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
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{}' AND pid <> pg_backend_pid();",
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
                    data_lines.push(d.trim().to_string());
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a2ui_live_stream_action_and_policy_epoch_revocation() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    // 1. Connect to GET /v3/a2ui/stream with Bearer JWT -> initial 3 A2UI v1.0 frames
    let sse_resp = http
        .get(format!("{base}/v3/a2ui/stream"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("GET /v3/a2ui/stream");
    assert_eq!(sse_resp.status().as_u16(), 200);
    let (mut rx, sse_handle) = spawn_sse_reader(sse_resp);

    let initial_frames: Vec<Value> = tokio::time::timeout(Duration::from_secs(5), async {
        let mut out = Vec::with_capacity(3);
        while out.len() < 3 {
            let frame = rx.recv().await.expect("a2ui stream closed prematurely");
            assert_eq!(frame.event, "a2ui", "expected event: a2ui, got {:?}", frame);
            assert!(
                !frame.data.contains("\"value\":null") && !frame.data.contains("\"value\": null"),
                "initial A2UI frame must contain zero raw \"value\": null: {}",
                frame.data
            );
            let parsed: Value = serde_json::from_str(&frame.data).expect("valid A2UI JSON frame");
            assert_eq!(parsed["version"], A2UI_VERSION);
            assert_no_raw_null(&parsed).expect("initial A2UI frame must contain zero raw null");
            out.push(parsed);
        }
        out
    })
    .await
    .expect("timeout waiting for initial 3 A2UI v1.0 frames");

    assert!(initial_frames[0]["agent_to_renderer"]["createSurface"].is_object());
    assert_eq!(
        initial_frames[0]["agent_to_renderer"]["createSurface"]["schemaVersion"],
        "3.3"
    );
    assert!(initial_frames[1]["agent_to_renderer"]["updateComponents"].is_object());
    assert!(initial_frames[2]["agent_to_renderer"]["updateDataModel"].is_object());

    // 2a. POST /v3/a2ui/action with uncataloged contract_id -> rejected (404 or 400)
    let uncataloged_resp = http
        .post(format!("{base}/v3/a2ui/action"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "version": A2UI_VERSION,
            "renderer_to_agent": {
                "userAction": {
                    "surfaceId": LEDGERDESK_SURFACE_ID,
                    "call": "desk.uncataloged_mutation",
                    "args": {}
                }
            }
        }))
        .send()
        .await
        .expect("POST uncataloged /v3/a2ui/action");
    let uncataloged_status = uncataloged_resp.status().as_u16();
    assert!(
        uncataloged_status == 404 || uncataloged_status == 400,
        "uncataloged contract_id must be rejected with 404 or 400, got {uncataloged_status}"
    );

    // 2b. POST /v3/a2ui/action with missing Idempotency-Key -> rejected (400)
    let item_title = format!("Wave3 A2UI Item {}", Uuid::now_v7());
    let valid_action_body = json!({
        "version": A2UI_VERSION,
        "renderer_to_agent": {
            "userAction": {
                "surfaceId": LEDGERDESK_SURFACE_ID,
                "call": "desk.create_work_item",
                "args": {
                    "title": item_title,
                    "priority": 1
                }
            }
        }
    });
    let missing_idem_resp = http
        .post(format!("{base}/v3/a2ui/action"))
        .bearer_auth(&jwt)
        .json(&valid_action_body)
        .send()
        .await
        .expect("POST missing idempotency key");
    assert_eq!(
        missing_idem_resp.status().as_u16(),
        400,
        "missing Idempotency-Key must be rejected with 400"
    );

    // 2c. POST /v3/a2ui/action with valid desk.create_work_item + UUIDv7 Idempotency-Key
    //     -> 200 OK + X-Pg-Commit-Token + live coalesced updateDataModel on /v3/a2ui/stream
    let ok_action_resp = http
        .post(format!("{base}/v3/a2ui/action"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&valid_action_body)
        .send()
        .await
        .expect("POST valid /v3/a2ui/action");
    assert_eq!(ok_action_resp.status().as_u16(), 200);
    let commit_token = ok_action_resp
        .headers()
        .get(COMMIT_TOKEN_HEADER)
        .expect("X-Pg-Commit-Token header must be present")
        .to_str()
        .expect("commit token utf8")
        .to_string();
    assert!(
        commit_token.contains(':') && commit_token.contains('/'),
        "expected <tli>:<lsn> commit token, got {commit_token}"
    );
    let action_frame: Value = ok_action_resp.json().await.expect("action JSON frame");
    assert_eq!(action_frame["version"], A2UI_VERSION);
    assert!(action_frame["agent_to_renderer"]["updateDataModel"].is_object());
    assert_no_raw_null(&action_frame).expect("action updateDataModel must contain zero raw null");

    let live_delta_received = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(frame) = rx.recv().await {
            if frame.event == "a2ui" && frame.data.contains(&item_title) {
                let parsed: Value =
                    serde_json::from_str(&frame.data).expect("valid live updateDataModel JSON");
                assert_eq!(parsed["version"], A2UI_VERSION);
                assert!(parsed["agent_to_renderer"]["updateDataModel"].is_object());
                assert_no_raw_null(&parsed)
                    .expect("live coalesced updateDataModel must contain zero raw null");
                return true;
            }
        }
        false
    })
    .await
    .expect("timeout waiting for live coalesced updateDataModel on /v3/a2ui/stream");
    assert!(
        live_delta_received,
        "expected live coalesced updateDataModel containing '{item_title}'"
    );

    // 3. Bump policy_epoch in PG 19 -> triggers NOTIFY pgaaf_policy_epoch
    //    -> /v3/a2ui/stream emits deleteSurface + event: revoked and closes immediately
    env.admin
        .execute(
            "INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) \
             VALUES ($1, $2, $3, $4, ARRAY['desk_operator']::text[])",
            &[&tenant, &instance, &principal, &format!("cn={principal},o=pgaaf")],
        )
        .await
        .expect("seed principal_bindings");
    env.admin
        .execute(
            "UPDATE runtime.principal_bindings SET policy_epoch = policy_epoch + 1 WHERE principal_id = $1",
            &[&principal],
        )
        .await
        .expect("bump policy_epoch");

    let revoked_frames = tokio::time::timeout(Duration::from_secs(5), async {
        let mut frames = Vec::new();
        while let Some(frame) = rx.recv().await {
            frames.push(frame);
        }
        frames
    })
    .await
    .expect("/v3/a2ui/stream must emit deleteSurface + event: revoked and close promptly");

    assert!(
        revoked_frames.iter().any(|f| {
            f.event == "a2ui"
                && serde_json::from_str::<Value>(&f.data)
                    .ok()
                    .is_some_and(|v| v["agent_to_renderer"]["deleteSurface"].is_object())
        }),
        "expected deleteSurface frame on policy_epoch revocation, got: {revoked_frames:?}"
    );
    assert!(
        revoked_frames.iter().any(|f| f.event == "revoked"),
        "expected event: revoked frame before EOF, got: {revoked_frames:?}"
    );

    let _ = sse_handle.await;
    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rex_cli_emit_lua_and_osc7501_live_discovery() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    // 1. Verify GET /v3/surface?surface=rex&tier=all returns schema_version = "3.2" with 7 LedgerDesk ops
    let disc_resp = http
        .get(format!("{base}/v3/surface?surface=rex&tier=all"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("GET /v3/surface?surface=rex&tier=all");
    assert_eq!(disc_resp.status().as_u16(), 200);
    let envelope: DiscoveryEnvelope = disc_resp.json().await.expect("parse rex DiscoveryEnvelope");
    assert_eq!(envelope.schema_version, "3.3");
    assert_eq!(envelope.surface, "rex");
    assert_eq!(
        envelope.operations.len(),
        8,
        "expected 8 LedgerDesk operations for rex surface, got {:?}",
        envelope.operations
    );

    // 2. Invoke built `pgaaf` CLI binary twice -> deterministic init.lua + valid Lua 5.4 AST
    let cli_bin = cli_binary_path();
    let osc_secret = "rex-wave3-ephemeral-osc7577-secret";

    let run_emit_lua = || {
        Command::new(&cli_bin)
            .args(["--gateway", &base, "rex", "emit-lua"])
            .env("PGAAF_OAUTH_BEARER", &jwt)
            .env("OSC7577_TOKEN", osc_secret)
            .output()
            .expect("execute pgaaf rex emit-lua")
    };

    let out1 = run_emit_lua();
    assert!(
        out1.status.success(),
        "pgaaf rex emit-lua failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let out2 = run_emit_lua();
    assert!(out2.status.success());

    let lua1 = String::from_utf8(out1.stdout).expect("utf8 init.lua 1");
    let lua2 = String::from_utf8(out2.stdout).expect("utf8 init.lua 2");
    assert_eq!(lua1, lua2, "pgaaf rex emit-lua output must be byte-deterministic");
    assert!(
        lua1.contains("desk.create_work_item"),
        "init.lua must include desk.create_work_item"
    );
    assert!(
        lua1.contains(r#"argv = { "pgaaf", "run", "desk.create_work_item", "--format", "json" }"#),
        "init.lua must include pgaaf run argv dispatch for desk.create_work_item"
    );
    assert!(
        !lua1.contains(&jwt) && !lua1.contains(osc_secret),
        "init.lua must never leak PGAAF_OAUTH_BEARER or OSC7577_TOKEN"
    );

    // Validate generated init.lua with pure-Rust Lua 5.4 AST parser
    let parser = luaparse_rs::Parser::<luaparse_rs::Lua54>::new(&lua1)
        .expect("luaparse-rs must tokenize live emitted init.lua");
    let _ast = parser
        .parse()
        .expect("live emitted init.lua must parse as valid Lua 5.4 AST");

    // 3. Invoke `pgaaf run` with --rex-osc -> verify OSC 7501 working + done frames on stderr
    let state_dir = std::env::temp_dir().join(format!("pgaaf-wave3-state-{}", Uuid::now_v7()));
    let run_out = Command::new(&cli_bin)
        .args([
            "--gateway",
            &base,
            "--state-dir",
            state_dir.to_str().expect("utf8 state_dir"),
            "run",
            "desk.create_work_item",
            "--arg",
            "title=Wave3 Rex OSC Probe",
            "--arg",
            "priority=2",
            "--rex-osc",
        ])
        .env("PGAAF_OAUTH_BEARER", &jwt)
        .env("OSC7577_TOKEN", osc_secret)
        .output()
        .expect("execute pgaaf run --rex-osc");
    let _ = std::fs::remove_dir_all(&state_dir);
    assert!(
        run_out.status.success(),
        "pgaaf run --rex-osc failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    let stderr_str = String::from_utf8_lossy(&run_out.stderr);
    assert!(
        stderr_str.contains("\x1b]7501;state=working:")
            && stderr_str.contains("\x1b]7501;state=done:"),
        "expected OSC 7501 state=working and state=done frames on stderr, got: {stderr_str:?}"
    );

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn desktop_slint_live_discovery_3_2() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    let resp = http
        .get(format!("{base}/v3/surface?surface=desktop-slint&tier=all"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("GET /v3/surface?surface=desktop-slint&tier=all");
    assert_eq!(resp.status().as_u16(), 200);

    let envelope: DiscoveryEnvelope = resp
        .json()
        .await
        .expect("parse desktop-slint DiscoveryEnvelope");
    assert_eq!(envelope.schema_version, "3.3");
    assert_eq!(envelope.surface, "desktop-slint");
    assert_eq!(
        envelope.operations.len(),
        8,
        "expected 8 LedgerDesk operations for desktop-slint surface, got {:?}",
        envelope.operations
    );

    env.teardown().await;
}
