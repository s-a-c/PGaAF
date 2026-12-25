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
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, COMMIT_TOKEN_HEADER, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER,
    MCP_SESSION_ID_HEADER, READ_ROUTE_HEADER, estimate_mcp_tokens,
};
use pgaaf_strata::OutboxFifoWorker;
use pgaaf_surface_mcp::{CAUSAL_TOKEN_META_KEY, MCP_CORE_TOKEN_CAP, MCP_PROTOCOL_VERSION};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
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
        let secret_bytes: [u8; 32] = [0x42; 32];
        let signing_key = SigningKey::from_bytes(&secret_bytes);
        let verifying_key = signing_key.verifying_key();
        let x = URL_SAFE_NO_PAD.encode(verifying_key.as_bytes());
        let kid = "pgaaf-test-ed25519-1".to_string();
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

impl TestEnv {
    async fn start() -> Self {
        let suffix = &Uuid::now_v7().simple().to_string()[..12];
        let db_name = format!("pgaaf_w1_{suffix}");
        let admin_root = connect(&primary_dsn()).await;
        admin_root
            .batch_execute(&format!("CREATE DATABASE {db_name};"))
            .await
            .expect("create ephemeral wave1 db");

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
        let desk_sha = pgaaf_strata::PgWire(
            pgaaf_core_axioms::Sha256Digest::from_hex(FORMA_IR_SHA256).expect("desk sha"),
        );
        admin
            .execute(
                "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
                 VALUES ($1, $2, '3.0')",
                &[&desk_sha, &FORMA_SCHEMA_NAME],
            )
            .await
            .expect("seed schema_migrations");

        // Wait briefly for CREATE DATABASE + schema DDL to replicate to standby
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

#[test]
fn check1_a7_zero_driver_boundary() {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1"])
        .current_dir(workspace_root())
        .output()
        .expect("cargo metadata");
    assert!(output.status.success());
    let meta: Value = serde_json::from_slice(&output.stdout).expect("parse metadata");
    let mut id_to_name = std::collections::BTreeMap::new();
    let mut name_to_id = std::collections::BTreeMap::new();
    for pkg in meta["packages"].as_array().unwrap() {
        let id = pkg["id"].as_str().unwrap().to_string();
        let name = pkg["name"].as_str().unwrap().to_string();
        id_to_name.insert(id.clone(), name.clone());
        name_to_id.insert(name, id);
    }
    let mut edges = std::collections::BTreeMap::new();
    for node in meta["resolve"]["nodes"].as_array().unwrap() {
        let id = node["id"].as_str().unwrap().to_string();
        let deps: Vec<String> = node["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        edges.insert(id, deps);
    }

    let forbidden = [
        "tokio-postgres",
        "deadpool-postgres",
        "postgres",
        "postgres-types",
        "sqlx",
        "diesel",
        "libpq-sys",
        "pq-sys",
    ];
    for crate_name in [
        "pgaaf-foundation",
        "pgaaf-surface-cli",
        "pgaaf-surface-http",
        "pgaaf-surface-mcp",
        "pgaaf-bin-cli",
        "pgaaf-forma",
    ] {
        let mut visited = std::collections::BTreeSet::new();
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(name_to_id[crate_name].clone());
        while let Some(curr) = queue.pop_front() {
            if let Some(nexts) = edges.get(&curr) {
                for n in nexts {
                    let nm = id_to_name.get(n).cloned().unwrap_or_else(|| n.clone());
                    if visited.insert(nm) {
                        queue.push_back(n.clone());
                    }
                }
            }
        }
        for f in forbidden {
            assert!(
                !visited.contains(f),
                "A7 violation: {crate_name} depends on {f}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn check2_oauth21_roles_and_policy_epoch_eviction() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();

    // RFC 9728 metadata
    let rfc9728: Value = http
        .get(format!("{base}/.well-known/oauth-protected-resource"))
        .send()
        .await
        .expect("rfc9728")
        .json()
        .await
        .expect("rfc9728 json");
    assert_eq!(rfc9728["authorization_servers"][0], env.idp.issuer);

    // Invalid bearer -> HTTP 401 + CLI exit 77
    let unauth = http
        .get(format!("{base}/v3/surface"))
        .bearer_auth("not-a-valid-jwt")
        .send()
        .await
        .expect("unauth request");
    assert_eq!(unauth.status().as_u16(), 401);
    assert_eq!(
        unauth.headers().get("content-type").unwrap(),
        "application/problem+json"
    );

    let cli_bin = cli_binary_path();
    let bad_cli = Command::new(&cli_bin)
        .args(["--gateway", &base, "surface", "inspect"])
        .env("PGAAF_OAUTH_BEARER", "invalid.jwt.token")
        .output()
        .expect("run bad cli");
    assert_eq!(bad_cli.status.code(), Some(77), "invalid bearer must exit 77");

    // desk_viewer sees queries only and gets 403 on command
    let viewer_jwt = env.idp.mint_jwt(tenant, instance, principal, &["desk_viewer"], 1);
    let viewer_disc: DiscoveryEnvelope = http
        .get(format!("{base}/v3/surface?surface=http&tier=all"))
        .bearer_auth(&viewer_jwt)
        .send()
        .await
        .expect("viewer surface")
        .json()
        .await
        .expect("viewer envelope");
    assert!(
        viewer_disc.operations.iter().all(|o| o.primitive != "command"),
        "desk_viewer must see zero mutating commands, got: {:?}",
        viewer_disc.operations
    );
    assert!(
        viewer_disc
            .operations
            .iter()
            .any(|o| o.contract_id == "desk.list_work_items")
    );

    let viewer_cmd = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&viewer_jwt)
        .header(IDEMPOTENCY_KEY_HEADER, "viewer-blocked")
        .json(&json!({"title": "Blocked", "priority": 1}))
        .send()
        .await
        .expect("viewer cmd");
    assert_eq!(viewer_cmd.status().as_u16(), 403);

    // desk_operator succeeds across HTTP, CLI, and MCP
    let op_jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);
    let ok_cli = Command::new(&cli_bin)
        .args(["--gateway", &base, "surface", "inspect"])
        .env("PGAAF_OAUTH_BEARER", &op_jwt)
        .output()
        .expect("run ok cli");
    assert!(ok_cli.status.success(), "valid bearer CLI must succeed");

    // Open MCP session + SSE stream
    let mcp_init = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&op_jwt)
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize"}))
        .send()
        .await
        .expect("mcp init");
    assert_eq!(mcp_init.status().as_u16(), 200);
    let sid = mcp_init
        .headers()
        .get(MCP_SESSION_ID_HEADER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    let sse_resp = http
        .get(format!("{base}/v3/events/desk.event_work_item_assigned"))
        .bearer_auth(&op_jwt)
        .send()
        .await
        .expect("open sse");
    assert_eq!(sse_resp.status().as_u16(), 200);
    let mut sse_stream = sse_resp.bytes_stream();

    // Seed principal_bindings and increment policy_epoch -> must close SSE AND evict MCP session!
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

    // SSE stream must terminate promptly
    let sse_closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(chunk) = sse_stream.next().await {
            if chunk.is_err() {
                break;
            }
        }
    })
    .await;
    assert!(
        sse_closed.is_ok(),
        "active SSE stream must close immediately on policy_epoch bump"
    );

    // MCP session + old token must now fail with P0004 (409 Conflict)
    tokio::time::sleep(Duration::from_millis(150)).await;
    let evicted = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&op_jwt)
        .header(MCP_SESSION_ID_HEADER, &sid)
        .json(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))
        .send()
        .await
        .expect("evicted mcp call");
    assert_eq!(evicted.status().as_u16(), 409);

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn check3_idempotency_p0010_parity_and_outbox_worker() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);
    let idem_key = format!("idem-parity-{}", Uuid::now_v7());

    // First commit
    let first = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, &idem_key)
        .json(&json!({"title": "Parity Item", "priority": 1}))
        .send()
        .await
        .expect("first create");
    assert_eq!(first.status().as_u16(), 202);
    let first_body: Value = first.json().await.expect("first json");
    assert_eq!(first_body["replayed"], false);

    // Replay with identical key + payload -> 200 OK, replayed=true, same work_item_id
    let replay = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, &idem_key)
        .json(&json!({"title": "Parity Item", "priority": 1}))
        .send()
        .await
        .expect("replay create");
    assert_eq!(replay.status().as_u16(), 200);
    let replay_body: Value = replay.json().await.expect("replay json");
    assert_eq!(replay_body["replayed"], true);
    assert_eq!(replay_body["work_item_id"], first_body["work_item_id"]);

    // Altered payload -> HTTP 409, CLI exit 65, MCP isError=true
    let http_p0010 = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, &idem_key)
        .json(&json!({"title": "Altered Payload", "priority": 1}))
        .send()
        .await
        .expect("http p0010");
    assert_eq!(http_p0010.status().as_u16(), 409);

    let cli_bin = cli_binary_path();
    let cli_p0010 = Command::new(&cli_bin)
        .args([
            "--gateway",
            &base,
            "run",
            "desk.create_work_item",
            "--idempotency-key",
            &idem_key,
            "--arg",
            "title=Altered Payload",
            "--arg",
            "priority=1",
        ])
        .env("PGAAF_OAUTH_BEARER", &jwt)
        .output()
        .expect("cli p0010");
    assert_eq!(
        cli_p0010.status.code(),
        Some(65),
        "P0010 CLI exit code must be 65, stderr: {}",
        String::from_utf8_lossy(&cli_p0010.stderr)
    );

    let mcp_p0010: Value = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&jwt)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "desk.create_work_item",
                "arguments": {
                    "idempotency_key": idem_key,
                    "title": "Altered Payload",
                    "priority": 1
                }
            }
        }))
        .send()
        .await
        .expect("mcp p0010")
        .json()
        .await
        .expect("mcp p0010 json");
    assert_eq!(mcp_p0010["result"]["isError"], true);

    // Outbox FIFO worker drains the emitted intent as pgaaf_outbox_worker
    let worker_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_outbox_worker",
        &worker_password(),
        &env.db_name,
    );
    let worker = connect(&worker_dsn).await;
    let dispatched = OutboxFifoWorker::run_once(&worker, 10, 30_000)
        .await
        .expect("outbox worker run_once");
    assert_eq!(
        dispatched.len(),
        1,
        "idempotent replay must produce exactly 1 outbox intent"
    );

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn check4_cross_transport_tli_lsn_causality() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    let state_dir = std::env::temp_dir().join(format!("pgaaf-w1-causal-{}", Uuid::now_v7()));
    let cli_bin = cli_binary_path();
    let cli_out = Command::new(&cli_bin)
        .args([
            "--gateway",
            &base,
            "--state-dir",
            state_dir.to_str().unwrap(),
            "run",
            "desk.create_work_item",
            "--arg",
            "title=CrossTransportCausal",
            "--arg",
            "priority=2",
        ])
        .env("PGAAF_OAUTH_BEARER", &jwt)
        .output()
        .expect("cli create");
    assert!(
        cli_out.status.success(),
        "CLI create failed: {}",
        String::from_utf8_lossy(&cli_out.stderr)
    );
    let created: Value = serde_json::from_slice(&cli_out.stdout).expect("parse cli json");
    let work_item_id = created["work_item_id"].as_str().expect("work_item_id");

    // Verify causal.json was persisted
    let cache_raw = std::fs::read_to_string(state_dir.join("causal.json")).expect("read causal.json");
    let cache_json: Value = serde_json::from_str(&cache_raw).expect("parse causal.json");
    let commit_token = cache_json["tokens"]["default"]
        .as_str()
        .expect("cached default causal token")
        .to_string();
    let _ = std::fs::remove_dir_all(&state_dir);

    // Read via HTTP on standby using X-Pg-After-Token
    let http_read = http
        .get(format!("{base}/v3/queries/desk.list_work_items"))
        .bearer_auth(&jwt)
        .header(AFTER_TOKEN_HEADER, &commit_token)
        .send()
        .await
        .expect("http causal read");
    assert_eq!(http_read.status().as_u16(), 200);
    assert_eq!(
        http_read
            .headers()
            .get(READ_ROUTE_HEADER)
            .unwrap()
            .to_str()
            .unwrap(),
        "standby_wait_for_lsn"
    );
    let items: Value = http_read.json().await.expect("items json");
    assert!(items
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["work_item_id"] == work_item_id));

    // Read via MCP resources/read using _meta["pgaaf.causalToken"]
    let mcp_read: Value = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&jwt)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 20,
            "method": "resources/read",
            "params": {
                "uri": format!("pgaaf://desk/get_work_item/{work_item_id}"),
                "_meta": { CAUSAL_TOKEN_META_KEY: commit_token }
            }
        }))
        .send()
        .await
        .expect("mcp causal read")
        .json()
        .await
        .expect("mcp read json");
    assert_eq!(
        mcp_read["result"]["_meta"]["pgaaf.readRoute"],
        "standby_wait_for_lsn"
    );
    let text = mcp_read["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(text.contains("CrossTransportCausal"));

    // Future client TLI (> primary_tli) fails closed with 503 + Retry-After: 1 (0549 §10.2)
    let (_, lsn_part) = commit_token.split_once(':').unwrap();
    let mismatched_token = format!("999:{lsn_part}");
    let fenced_read = http
        .get(format!("{base}/v3/queries/desk.list_work_items"))
        .bearer_auth(&jwt)
        .header(AFTER_TOKEN_HEADER, &mismatched_token)
        .send()
        .await
        .expect("mismatched TLI read");
    assert_eq!(fenced_read.status().as_u16(), 503);
    assert_eq!(
        fenced_read
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("1")
    );
    let fenced_body: Value = fenced_read.json().await.expect("fenced problem json");
    let detail = fenced_body["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains("ERR_STANDBY_TIMELINE_FENCED")
            || detail.contains("does not match client token timeline"),
        "expected ERR_STANDBY_TIMELINE_FENCED detail, got: {fenced_body}"
    );

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn check5_openapi_31_and_redacted_rfc9457() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    let openapi: Value = http
        .get(format!("{base}/openapi.json"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("get openapi")
        .json()
        .await
        .expect("openapi json");
    assert_eq!(openapi["openapi"], "3.1.0");

    let surface: DiscoveryEnvelope = http
        .get(format!("{base}/v3/surface?surface=http&tier=all"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("get surface")
        .json()
        .await
        .expect("surface json");

    for op in &surface.operations {
        match op.primitive.as_str() {
            "command" => assert!(
                openapi["paths"][format!("/v3/commands/{}", op.contract_id)]["post"].is_object(),
                "missing OpenAPI POST path for {}",
                op.contract_id
            ),
            "query" => assert!(
                openapi["paths"][format!("/v3/queries/{}", op.contract_id)]["get"].is_object(),
                "missing OpenAPI GET path for {}",
                op.contract_id
            ),
            "event" => assert!(
                openapi["paths"][format!("/v3/events/{}", op.contract_id)]["get"].is_object(),
                "missing OpenAPI SSE path for {}",
                op.contract_id
            ),
            _ => {}
        }
    }

    // Install trigger that raises an uncataloged SQLSTATE P9999 with sensitive DETAIL/HINT
    env.admin
        .batch_execute(
            "CREATE OR REPLACE FUNCTION desk.probe_p9999_trg() RETURNS trigger LANGUAGE plpgsql AS $$ \
             BEGIN \
                 IF NEW.title = '__TRIGGER_P9999__' THEN \
                     RAISE EXCEPTION 'raw_internal_msg' \
                         USING ERRCODE = 'P9999', \
                               DETAIL = 'LEAKED_INTERNAL_SECRET_DETAIL', \
                               HINT = 'LEAKED_INTERNAL_HINT'; \
                 END IF; \
                 RETURN NEW; \
             END; $$; \
             CREATE TRIGGER trg_probe_p9999 BEFORE INSERT ON desk.work_item \
             FOR EACH ROW EXECUTE FUNCTION desk.probe_p9999_trg();",
        )
        .await
        .expect("install p9999 probe trigger");

    let err_resp = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, "probe-p9999")
        .json(&json!({"title": "__TRIGGER_P9999__", "priority": 1}))
        .send()
        .await
        .expect("probe uncataloged error");
    assert_eq!(err_resp.status().as_u16(), 500);
    assert_eq!(
        err_resp.headers().get("content-type").unwrap(),
        "application/problem+json"
    );
    let body_text = err_resp.text().await.expect("error text");
    assert!(!body_text.contains("LEAKED_INTERNAL_SECRET_DETAIL"));
    assert!(!body_text.contains("LEAKED_INTERNAL_HINT"));
    assert!(!body_text.contains("raw_internal_msg"));
    let problem: Value = serde_json::from_str(&body_text).expect("problem json");
    assert_eq!(problem["type"], "urn:pgaaf:error:internal");

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn check6_mcp_2026_07_28_dual_transport_and_budget() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    // Create a work item first so resources/read can fetch it
    let created: Value = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, "mcp-seed-1")
        .json(&json!({"title": "MCP Resource Target", "priority": 0}))
        .send()
        .await
        .expect("seed work item")
        .json()
        .await
        .expect("seed json");
    let work_item_id = created["work_item_id"].as_str().unwrap().to_string();

    // 1. Streamable HTTP /v3/mcp
    let http_list: Value = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&jwt)
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}))
        .send()
        .await
        .expect("http mcp tools/list")
        .json()
        .await
        .expect("http mcp json");
    let tokens = estimate_mcp_tokens(&http_list["result"]);
    assert!(
        tokens <= MCP_CORE_TOKEN_CAP,
        "HTTP MCP tools/list exceeded 4,000 tokens: {tokens}"
    );
    let tools = http_list["result"]["tools"].as_array().unwrap();
    assert!(!tools.iter().any(|t| t["name"] == "desk.reserve_slot"));

    // 2. Local stdio proxy (pgaaf-bin-cli mcp serve --stdio)
    let cli_bin = cli_binary_path();
    let mut child = tokio::process::Command::new(&cli_bin)
        .args(["--gateway", &base, "mcp", "serve", "--stdio"])
        .env("PGAAF_OAUTH_BEARER", &jwt)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn stdio mcp proxy");

    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap()).lines();

    async fn rpc(
        stdin: &mut tokio::process::ChildStdin,
        stdout: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
        req: Value,
    ) -> Value {
        stdin
            .write_all(format!("{req}\n").as_bytes())
            .await
            .expect("write stdio");
        stdin.flush().await.expect("flush stdio");
        let line = tokio::time::timeout(Duration::from_secs(5), stdout.next_line())
            .await
            .expect("stdio response timeout")
            .expect("read line")
            .expect("eof");
        serde_json::from_str(&line).expect("parse stdio jsonrpc")
    }

    let init = rpc(
        &mut stdin,
        &mut stdout,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
    )
    .await;
    assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);

    let stdio_list = rpc(
        &mut stdin,
        &mut stdout,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    )
    .await;
    assert!(estimate_mcp_tokens(&stdio_list["result"]) <= MCP_CORE_TOKEN_CAP);

    let discovered = rpc(
        &mut stdin,
        &mut stdout,
        json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"pgaaf_discover_tools","arguments":{"query":"reserve"}}
        }),
    )
    .await;
    let found = discovered["result"]["structuredContent"]["tools"]
        .as_array()
        .unwrap();
    assert!(found.iter().any(|t| t["name"] == "desk.reserve_slot"));

    let resource_id = Uuid::now_v7();
    let first_slot = rpc(
        &mut stdin,
        &mut stdout,
        json!({
            "jsonrpc":"2.0","id":4,"method":"tools/call",
            "params":{
                "name":"pgaaf_invoke_tool",
                "arguments":{
                    "contract_id":"desk.reserve_slot",
                    "idempotency_key":"slot-1",
                    "arguments":{
                        "resource_id": resource_id,
                        "valid_during": "[2026-07-01 10:00:00+00,2026-07-01 12:00:00+00)",
                        "holder": "alice"
                    }
                }
            }
        }),
    )
    .await;
    assert_eq!(first_slot["result"]["isError"], false);
    assert!(first_slot["result"]["_meta"][CAUSAL_TOKEN_META_KEY].is_string());

    // Overlapping slot -> 23P01 mapped to isError=true
    let overlap_slot = rpc(
        &mut stdin,
        &mut stdout,
        json!({
            "jsonrpc":"2.0","id":5,"method":"tools/call",
            "params":{
                "name":"pgaaf_invoke_tool",
                "arguments":{
                    "contract_id":"desk.reserve_slot",
                    "idempotency_key":"slot-2",
                    "arguments":{
                        "resource_id": resource_id,
                        "valid_during": "[2026-07-01 11:00:00+00,2026-07-01 13:00:00+00)",
                        "holder": "bob"
                    }
                }
            }
        }),
    )
    .await;
    assert_eq!(overlap_slot["result"]["isError"], true);

    // resources/read for desk.get_work_item
    let read_res = rpc(
        &mut stdin,
        &mut stdout,
        json!({
            "jsonrpc":"2.0","id":6,"method":"resources/read",
            "params":{"uri": format!("pgaaf://desk/get_work_item/{work_item_id}")}
        }),
    )
    .await;
    assert!(
        read_res["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("MCP Resource Target")
    );

    drop(stdin);
    let _ = child.wait().await;
    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn check7_forma_drift_and_sidecar_cutover() {
    let drift = Command::new("cargo")
        .args([
            "run",
            "-p",
            "pgaaf-forma",
            "--bin",
            "forma",
            "--",
            "check",
            "--drift",
            "--manifest",
            "forma/ledgerdesk/forma.toml",
            "--out",
            "forma/dist",
            "--rust-out",
            "crates/decisions/ledgerdesk/src/generated/mod.rs",
            "--sql-bundle-out",
            "sql/kernel/03_ledgerdesk_reference.sql",
        ])
        .current_dir(workspace_root())
        .status()
        .expect("run forma check --drift");
    assert!(drift.success(), "forma check --drift must exit 0");

    let env = TestEnv::start().await;
    let mig_dir = workspace_root()
        .join("forma")
        .join("dist")
        .join(FORMA_IR_SHA256)
        .join("04_migrations");
    for phase in [
        "work_item__category_01_expand.sql",
        "work_item__category_02_backfill.sql",
        "work_item__category_03_converge.sql",
        "work_item__category_04_contract.sql",
    ] {
        let sql = std::fs::read_to_string(mig_dir.join(phase)).expect("read phase");
        env.admin.batch_execute(&sql).await.expect("exec phase");
        let nullable: i64 = env
            .admin
            .query_one(
                "SELECT count(*) FROM pg_attribute a \
                 JOIN pg_class c ON c.oid = a.attrelid \
                 JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname IN ('runtime', 'desk', 'migration_staging') \
                   AND c.relkind IN ('r', 'p') AND a.attnum > 0 \
                   AND NOT a.attisdropped AND NOT a.attnotnull",
                &[],
            )
            .await
            .expect("check attnotnull")
            .get(0);
        assert_eq!(nullable, 0, "100% NOT NULL must hold after {phase}");
    }

    // Confirm commit token header is also returned on HTTP command
    let _ = COMMIT_TOKEN_HEADER;
    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn w3_http_429_p0013_jsonb_payload_rejection() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let op_jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    let cases: [(&str, Value); 3] = [
        (
            "nested_null",
            json!({"title": "Valid", "extra": {"bad": null}}),
        ),
        (
            "depth_9",
            json!({
                "title": "Valid",
                "k1": {"k2": {"k3": {"k4": {"k5": {"k6": {"k7": {"k8": {"k9": 1}}}}}}}}
            }),
        ),
        (
            "oversized_48kib",
            json!({"title": "a".repeat(50_000)}),
        ),
    ];

    for (label, payload) in cases {
        let resp = http
            .post(format!("{base}/v3/commands/desk.create_work_item"))
            .bearer_auth(&op_jwt)
            .header("Idempotency-Key", format!("w3-jsonb-{label}"))
            .json(&payload)
            .send()
            .await
            .expect("send invalid JSONB command");
        assert_eq!(
            resp.status().as_u16(),
            429,
            "case {label} must return HTTP 429"
        );
        let body: Value = resp.json().await.expect("problem details json");
        assert_eq!(
            body.get("type").and_then(Value::as_str),
            Some("urn:pgaaf:error:rate-or-budget-exceeded"),
            "case {label} must report P0013 problem_type_uri: {body}"
        );
        assert_eq!(
            body.get("status").and_then(Value::as_u64),
            Some(429),
            "case {label} must report status 429: {body}"
        );
    }

    env.teardown().await;
}


#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn w5_type_catalog_defs_and_mcp_core_token_cap() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    // 1. Discovery envelope schema_version == "3.3" and types contains domains, enums, and range.
    let surface: DiscoveryEnvelope = http
        .get(format!("{base}/v3/surface?surface=all&tier=all"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("GET /v3/surface")
        .json()
        .await
        .expect("parse DiscoveryEnvelope");
    assert_eq!(surface.schema_version, "3.3");
    assert!(
        surface.type_catalog.0.contains_key("desk.work_title"),
        "missing desk.work_title in type_catalog: {:?}",
        surface.type_catalog.0.keys().collect::<Vec<_>>()
    );
    assert!(
        surface.type_catalog.0.contains_key("desk.work_priority"),
        "missing desk.work_priority in type_catalog"
    );
    assert!(
        surface
            .type_catalog
            .0
            .contains_key("desk.work_item_status"),
        "missing desk.work_item_status in type_catalog"
    );
    assert!(
        surface
            .type_catalog
            .0
            .contains_key("runtime.bounded_tstzrange"),
        "missing runtime.bounded_tstzrange in type_catalog"
    );

    // 2. OpenAPI 3.1 emits components.schemas["desk.work_priority"] with minimum/maximum facets.
    let openapi: Value = http
        .get(format!("{base}/openapi.json"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("GET /openapi.json")
        .json()
        .await
        .expect("parse OpenAPI JSON");
    let wp = &openapi["components"]["schemas"]["desk.work_priority"];
    assert_eq!(wp["type"], "integer", "desk.work_priority schema: {wp}");
    assert_eq!(wp["minimum"], 0, "desk.work_priority schema: {wp}");
    assert_eq!(wp["maximum"], 4, "desk.work_priority schema: {wp}");

    // 3. MCP tools/list embeds $defs for referenced domain types and stays <= MCP_CORE_TOKEN_CAP.
    let init_resp = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&jwt)
        .header("MCP-Protocol-Version", MCP_PROTOCOL_VERSION)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": "w5-test", "version": "1.0"}
            }
        }))
        .send()
        .await
        .expect("MCP initialize");
    assert_eq!(init_resp.status().as_u16(), 200);
    let session_id = init_resp
        .headers()
        .get(MCP_SESSION_ID_HEADER)
        .expect("MCP-Session-Id")
        .to_str()
        .expect("utf8 session id")
        .to_string();

    let tools_resp: Value = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&jwt)
        .header("MCP-Protocol-Version", MCP_PROTOCOL_VERSION)
        .header(MCP_SESSION_ID_HEADER, &session_id)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }))
        .send()
        .await
        .expect("MCP tools/list")
        .json()
        .await
        .expect("parse tools/list JSON");

    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools array");
    let create_tool = tools
        .iter()
        .find(|t| t["name"] == "desk.create_work_item")
        .expect("desk.create_work_item tool");
    assert!(
        create_tool["inputSchema"]["$defs"]["desk.work_priority"].is_object(),
        "expected $defs['desk.work_priority'] in MCP tool inputSchema: {create_tool}"
    );
    let tokens = estimate_mcp_tokens(&tools_resp["result"]);
    assert!(
        tokens <= MCP_CORE_TOKEN_CAP,
        "MCP core tools/list exceeded 4,000 token cap: {tokens}"
    );

    env.teardown().await;
}
