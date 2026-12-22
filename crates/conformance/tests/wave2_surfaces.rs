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
use pgaaf_foundation::{AFTER_TOKEN_HEADER, COMMIT_TOKEN_HEADER};
use pgaaf_surface_tui::{DEFAULT_SSE_CONTRACT_ID, TuiClient, TuiConfig, run_smoke};
use reqwest::header;
use reqwest::redirect::Policy;
use serde_json::json;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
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
        let secret_bytes: [u8; 32] = [0x42; 32];
        let signing_key = SigningKey::from_bytes(&secret_bytes);
        let verifying_key = signing_key.verifying_key();
        let x = URL_SAFE_NO_PAD.encode(verifying_key.as_bytes());
        let kid = "pgaaf-wave2-ed25519-1".to_string();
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
        let db_name = format!("pgaaf_w2_{suffix}");
        let admin = {
            let _guard = CLUSTER_DDL_LOCK.lock().await;
            let admin_root = connect(&primary_dsn()).await;
            admin_root
                .batch_execute(&format!("CREATE DATABASE {db_name};"))
                .await
                .expect("create ephemeral wave2 db");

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
    received_at: Instant,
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
                        let _ = tx.send(SseFrame {
                            event: ev,
                            data,
                            received_at: Instant::now(),
                        });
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
                received_at: Instant::now(),
            });
        }
    });
    (rx, handle)
}

fn extract_inline_script_bytes(html: &str) -> usize {
    let start = html
        .find("<script")
        .expect("Variant A page must contain inline <script>");
    let body_start = html[start..]
        .find('>')
        .map(|i| start + i + 1)
        .expect("closing '>' on <script>");
    let body_end = html[body_start..]
        .find("</script>")
        .map(|i| body_start + i)
        .expect("closing </script>");
    html[body_start..body_end].len()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn web_variant_a_session_prg_and_csrf_fail_closed() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::builder()
        .redirect(Policy::none())
        .build()
        .expect("build http client");
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    // 1. POST /web/session -> sets HttpOnly; SameSite=Lax pgaaf_session cookie
    let session_resp = http
        .post(format!("{base}/web/session"))
        .json(&json!({ "token": jwt }))
        .send()
        .await
        .expect("POST /web/session");
    assert_eq!(session_resp.status().as_u16(), 204);
    let set_cookie = session_resp
        .headers()
        .get(header::SET_COOKIE)
        .expect("Set-Cookie header")
        .to_str()
        .expect("Set-Cookie utf8")
        .to_string();
    assert!(
        set_cookie.starts_with("pgaaf_session="),
        "expected pgaaf_session cookie, got: {set_cookie}"
    );
    assert!(
        set_cookie.contains("HttpOnly") && set_cookie.contains("SameSite=Lax"),
        "cookie must enforce HttpOnly; SameSite=Lax, got: {set_cookie}"
    );
    let cookie_pair = set_cookie
        .split(';')
        .next()
        .expect("cookie name=value")
        .to_string();

    // 2. GET /web with cookie -> 200 OK, 3.2, Variant A <dialog id="create-modal">, [popover],
    //    inline <script> <= 2,048 UTF-8 bytes, zero role="dialog" / aria-modal
    let index_resp = http
        .get(format!("{base}/web"))
        .header(header::COOKIE, &cookie_pair)
        .send()
        .await
        .expect("GET /web");
    assert_eq!(index_resp.status().as_u16(), 200);
    let html = index_resp.text().await.expect("GET /web body");
    assert!(html.contains("3.3"), "expected schema_version 3.3 in /web");
    assert!(
        html.contains(r#"<dialog id="create-modal""#),
        "expected Variant A native <dialog id=\"create-modal\">"
    );
    assert!(
        html.contains("popover"),
        "expected native [popover] attribute in Variant A HTML"
    );
    let script_bytes = extract_inline_script_bytes(&html);
    assert!(
        script_bytes <= 2048,
        "inline <script> exceeded 2,048 UTF-8 byte cap: {script_bytes} bytes"
    );
    assert!(
        !html.contains(r#"role="dialog""#),
        "Variant A HTML must not emit role=\"dialog\""
    );
    assert!(
        !html.contains("aria-modal"),
        "Variant A HTML must not emit aria-modal"
    );

    // 3. POST /web/commands/desk.create_work_item with cookie + missing Origin -> 403
    let missing_origin = http
        .post(format!("{base}/web/commands/desk.create_work_item"))
        .header(header::COOKIE, &cookie_pair)
        .form(&[("title", "CSRF Missing Origin"), ("priority", "2")])
        .send()
        .await
        .expect("POST missing origin");
    assert_eq!(
        missing_origin.status().as_u16(),
        403,
        "cookie-authenticated POST without Origin must fail closed with 403"
    );

    // 4. POST /web/commands/desk.create_work_item with cookie + mismatched Origin -> 403
    let bad_origin = http
        .post(format!("{base}/web/commands/desk.create_work_item"))
        .header(header::COOKIE, &cookie_pair)
        .header(header::ORIGIN, "https://evil.example")
        .form(&[("title", "CSRF Bad Origin"), ("priority", "2")])
        .send()
        .await
        .expect("POST mismatched origin");
    assert_eq!(
        bad_origin.status().as_u16(),
        403,
        "cookie-authenticated POST with mismatched Origin must fail closed with 403"
    );

    // 5. POST /web/commands/desk.create_work_item with cookie + matching Origin/Host -> 303 -> /web
    let prg_title = format!("Wave2 PRG Item {}", Uuid::now_v7());
    let ok_post = http
        .post(format!("{base}/web/commands/desk.create_work_item"))
        .header(header::COOKIE, &cookie_pair)
        .header(header::ORIGIN, &base)
        .form(&[("title", prg_title.as_str()), ("priority", "1")])
        .send()
        .await
        .expect("POST valid PRG");
    assert_eq!(
        ok_post.status().as_u16(),
        303,
        "valid form POST must return 303 See Other"
    );
    assert_eq!(
        ok_post
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok()),
        Some("/web"),
        "303 Location must redirect to /web"
    );

    let commit_token = ok_post
        .headers()
        .get(COMMIT_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    // 6. Subsequent GET /web shows the created work item (passing causal commit token when present)
    let mut after_req = http
        .get(format!("{base}/web"))
        .header(header::COOKIE, &cookie_pair);
    if let Some(tok) = commit_token {
        after_req = after_req.header(AFTER_TOKEN_HEADER, tok);
    }
    let after_resp = after_req
        .send()
        .await
        .expect("GET /web after PRG");
    assert_eq!(after_resp.status().as_u16(), 200);
    let after_html = after_resp.text().await.expect("GET /web after PRG body");
    assert!(
        after_html.contains(&prg_title),
        "expected created item '{prg_title}' in /web HTML after PRG"
    );

    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tui_smoke_pushes_coalesced_html_sse_to_web_under_200ms() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    // Bootstrap cookie session
    let session_resp = http
        .post(format!("{base}/web/session"))
        .json(&json!({ "token": jwt }))
        .send()
        .await
        .expect("POST /web/session");
    assert_eq!(session_resp.status().as_u16(), 204);
    let cookie_pair = session_resp
        .headers()
        .get(header::SET_COOKIE)
        .expect("Set-Cookie")
        .to_str()
        .expect("utf8")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string();

    // Open GET /web/events with cookie auth and wait until connected
    let sse_resp = http
        .get(format!("{base}/web/events"))
        .header(header::COOKIE, &cookie_pair)
        .send()
        .await
        .expect("open /web/events");
    assert_eq!(sse_resp.status().as_u16(), 200);
    let (mut web_rx, web_handle) = spawn_sse_reader(sse_resp);

    // Allow initial SSE subscription registration to settle BEFORE timing any mutation
    tokio::time::sleep(Duration::from_millis(80)).await;

    // 1. Run pgaaf_surface_tui::run_smoke end-to-end against live gateway
    let smoke_title = format!("TuiSmokeWebSse {}", Uuid::now_v7());
    let mut cfg = TuiConfig::new(&base, Some(jwt.clone()));
    cfg.smoke_title = Some(smoke_title.clone());
    cfg.sse_contract_id = DEFAULT_SSE_CONTRACT_ID.to_string();

    let report = run_smoke(cfg).await.expect("pgaaf_surface_tui::run_smoke");
    assert_eq!(report.marker, "PGAAF_TUI_SMOKE_OK");
    assert_eq!(report.schema_version, "3.3");
    assert!(report.sse_event_received);

    // Confirm /web/events received the coalesced `event: board` HTML fragment containing smoke_title
    let smoke_board_received = tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(frame) = web_rx.recv().await {
            if frame.event == "board" && frame.data.contains(&smoke_title) {
                return true;
            }
        }
        false
    })
    .await
    .expect("timeout waiting for smoke_title on /web/events");
    assert!(
        smoke_board_received,
        "expected `event: board` containing '{smoke_title}' on /web/events"
    );

    // 2. Measure exact mutation-completion -> /web/events `event: board` latency (< 200ms)
    let latency_title = format!("TuiLatencyProbe {}", Uuid::now_v7());
    let tui_client = TuiClient::new(&base, Some(jwt.clone()));
    let _created = tui_client
        .create_work_item(&latency_title, 1)
        .await
        .expect("TuiClient::create_work_item");
    let cmd_completed_at = Instant::now();

    let arrived_at = tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(frame) = web_rx.recv().await {
            if frame.event == "board" && frame.data.contains(&latency_title) {
                return Some(frame.received_at);
            }
        }
        None
    })
    .await
    .expect("timeout waiting for latency_title on /web/events")
    .expect("/web/events closed before latency_title arrived");

    let latency = arrived_at.saturating_duration_since(cmd_completed_at);
    eprintln!(
        "PGAAF_WAVE2_SSE_LATENCY_MS={:.2}",
        latency.as_secs_f64() * 1000.0
    );
    assert!(
        latency < Duration::from_millis(200),
        "expected TUI->Web coalesced HTML SSE latency < 200ms, got {:?}",
        latency
    );

    web_handle.abort();
    env.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn policy_epoch_bump_emits_revoked_and_closes_web_and_tui_sse_streams() {
    let env = TestEnv::start().await;
    let http = reqwest::Client::new();
    let base = env.gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    // Bootstrap cookie for /web/events
    let session_resp = http
        .post(format!("{base}/web/session"))
        .json(&json!({ "token": jwt }))
        .send()
        .await
        .expect("POST /web/session");
    assert_eq!(session_resp.status().as_u16(), 204);
    let cookie_pair = session_resp
        .headers()
        .get(header::SET_COOKIE)
        .expect("Set-Cookie")
        .to_str()
        .expect("utf8")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string();

    // Open BOTH Web SSE (`/web/events`) and TUI/HTTP SSE (`/v3/events/desk.event_work_item_created`)
    let web_sse_resp = http
        .get(format!("{base}/web/events"))
        .header(header::COOKIE, &cookie_pair)
        .send()
        .await
        .expect("open /web/events");
    assert_eq!(web_sse_resp.status().as_u16(), 200);
    let (mut web_rx, web_handle) = spawn_sse_reader(web_sse_resp);

    let tui_sse_resp = http
        .get(format!("{base}/v3/events/{DEFAULT_SSE_CONTRACT_ID}"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("open /v3/events");
    assert_eq!(tui_sse_resp.status().as_u16(), 200);
    let (mut tui_rx, tui_handle) = spawn_sse_reader(tui_sse_resp);

    // Let both subscriptions register
    tokio::time::sleep(Duration::from_millis(80)).await;

    // Seed principal_bindings and increment policy_epoch -> triggers NOTIFY pgaaf_policy_epoch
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

    // Both streams MUST emit `event: revoked` and immediately reach EOF before any delta
    let web_frames = tokio::time::timeout(Duration::from_secs(5), async {
        let mut frames = Vec::new();
        while let Some(f) = web_rx.recv().await {
            frames.push(f);
        }
        frames
    })
    .await
    .expect("/web/events must emit event: revoked and close promptly on policy_epoch bump");

    let tui_frames = tokio::time::timeout(Duration::from_secs(5), async {
        let mut frames = Vec::new();
        while let Some(f) = tui_rx.recv().await {
            frames.push(f);
        }
        frames
    })
    .await
    .expect("/v3/events must emit event: revoked and close promptly on policy_epoch bump");

    assert!(
        web_frames.iter().any(|f| f.event == "revoked"),
        "/web/events must emit event: revoked before EOF, got: {web_frames:?}"
    );
    assert!(
        !web_frames.iter().any(|f| f.event == "board"),
        "/web/events must not emit board delta after revocation, got: {web_frames:?}"
    );

    assert!(
        tui_frames.iter().any(|f| f.event == "revoked"),
        "/v3/events must emit event: revoked before EOF, got: {tui_frames:?}"
    );
    assert!(
        !tui_frames.iter().any(|f| f.event == "delta"),
        "/v3/events must not emit delta after revocation, got: {tui_frames:?}"
    );

    let _ = web_handle.await;
    let _ = tui_handle.await;
    env.teardown().await;
}
