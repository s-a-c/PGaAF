#![forbid(unsafe_code)]

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use pgaaf_bin_dba_ops::inspect::ERR_OPERATOR_ROLE_REQUIRED;
use pgaaf_bin_dba_ops::partition::{ERR_MIGRATION_ROLE_REQUIRED, ERR_PARTMAN_SEAM_ABSENT};
use pgaaf_bin_gateway::{GatewayConfig, GatewayServer};
use pgaaf_conformance::harness::{
    MockIdp, connect, dsn_for_db, dsn_for_role, sql_dir, workspace_root,
};
use pgaaf_conformance::{gateway_password, operator_password, worker_password};
use pgaaf_core_axioms::Sha256Digest;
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
    GatewayHttpClient, IDEMPOTENCY_KEY_HEADER, MCP_SESSION_ID_HEADER, parse_causal_token_header,
};
use pgaaf_strata::{PROMETHEUS_CONTENT_TYPE, PgWire, PoolBudgetConfig};
use pgaaf_surface_tui::client::TuiClient;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use uuid::Uuid;

const DEFAULT_CHAOS_PRIMARY_DSN: &str =
    "postgres://postgres:pgaaf_test_pw@127.0.0.1:55442/postgres";
const DEFAULT_CHAOS_STANDBY1_DSN: &str =
    "postgres://postgres:pgaaf_test_pw@127.0.0.1:55443/postgres";
const DEFAULT_CHAOS_STANDBY2_DSN: &str =
    "postgres://postgres:pgaaf_test_pw@127.0.0.1:55444/postgres";
const DEFAULT_CHAOS_PRIMARY_CONTAINER: &str = "pgaaf-chaos-pg19-primary";

fn chaos_primary_dsn() -> String {
    std::env::var("PGAAF_CHAOS_PRIMARY_DSN")
        .unwrap_or_else(|_| DEFAULT_CHAOS_PRIMARY_DSN.to_string())
}

fn chaos_standby1_dsn() -> String {
    std::env::var("PGAAF_CHAOS_STANDBY1_DSN")
        .unwrap_or_else(|_| DEFAULT_CHAOS_STANDBY1_DSN.to_string())
}

fn chaos_standby2_dsn() -> String {
    std::env::var("PGAAF_CHAOS_STANDBY2_DSN")
        .unwrap_or_else(|_| DEFAULT_CHAOS_STANDBY2_DSN.to_string())
}

fn chaos_primary_container() -> String {
    std::env::var("PGAAF_CHAOS_PRIMARY_CONTAINER")
        .unwrap_or_else(|_| DEFAULT_CHAOS_PRIMARY_CONTAINER.to_string())
}

struct MockOtlpCollector {
    endpoint: String,
    received: Arc<Mutex<Vec<Value>>>,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl MockOtlpCollector {
    async fn start() -> Self {
        let received: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new()
            .route(
                "/v1/traces",
                post(
                    |State(store): State<Arc<Mutex<Vec<Value>>>>, Json(payload): Json<Value>| async move {
                        store.lock().expect("lock received").push(payload);
                        (StatusCode::OK, Json(json!({})))
                    },
                ),
            )
            .with_state(Arc::clone(&received));

        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("bind mock OTLP collector");
        let addr = listener.local_addr().expect("collector addr");
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });

        Self {
            endpoint: format!("http://{addr}"),
            received,
            shutdown_tx: Some(shutdown_tx),
        }
    }

    fn captured_spans(&self) -> Vec<(String, String)> {
        let guard = self.received.lock().expect("lock received");
        let mut out = Vec::new();
        for payload in guard.iter() {
            let Some(resource_spans) = payload.get("resourceSpans").and_then(Value::as_array)
            else {
                continue;
            };
            for rs in resource_spans {
                let Some(scope_spans) = rs.get("scopeSpans").and_then(Value::as_array) else {
                    continue;
                };
                for ss in scope_spans {
                    let Some(spans) = ss.get("spans").and_then(Value::as_array) else {
                        continue;
                    };
                    for span in spans {
                        let name = span
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let trace_id = span
                            .get("traceId")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        out.push((name, trace_id));
                    }
                }
            }
        }
        out
    }

    fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

async fn wait_for_standby_catchup(standby_root_dsn: &str, db_name: &str, target_lsn: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    let standby_root = connect(standby_root_dsn).await;
    loop {
        let _ = standby_root
            .simple_query(&format!(
                "WAIT FOR LSN '{target_lsn}' WITH (TIMEOUT '2000ms', NO_THROW)"
            ))
            .await;

        let db_dsn = dsn_for_db(standby_root_dsn, db_name);
        if let Ok((client, connection)) =
            tokio_postgres::connect(&db_dsn, tokio_postgres::NoTls).await
        {
            tokio::spawn(async move {
                let _ = connection.await;
            });
            let ok = client
                .query_one(
                    "SELECT pg_catalog.pg_is_in_recovery(), \
                            (SELECT count(*) FROM runtime.schema_migrations)",
                    &[],
                )
                .await;
            if let Ok(row) = ok
                && row.get::<_, bool>(0)
                && row.get::<_, i64>(1) >= 3
            {
                return;
            }
        }

        assert!(
            Instant::now() < deadline,
            "standby {standby_root_dsn} did not catch up to LSN {target_lsn} for db {db_name}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn seed_chaos_database() -> String {
    let simple = Uuid::now_v7().simple().to_string();
    let suffix = &simple[simple.len() - 12..];
    let db_name = format!("pgaaf_w7_chaos_{suffix}");

    let primary_root = connect(&chaos_primary_dsn()).await;
    primary_root
        .batch_execute(&format!("CREATE DATABASE {db_name};"))
        .await
        .expect("create ephemeral chaos db");

    let dir = sql_dir();
    let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("read 01");
    let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("read 02");
    let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("read 03");
    let s4 = std::fs::read_to_string(dir.join("04_atelier_app.sql")).expect("read 04");
    let s5 = std::fs::read_to_string(dir.join("05_b3zl_app.sql")).expect("read 05");

    let admin = connect(&dsn_for_db(&chaos_primary_dsn(), &db_name)).await;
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

    let desk_sha = PgWire(Sha256Digest::from_hex(DESK_IR_SHA256).expect("desk sha"));
    let atelier_sha = PgWire(Sha256Digest::from_hex(ATELIER_IR_SHA256).expect("atelier sha"));
    let b3zl_sha = PgWire(Sha256Digest::from_hex(B3ZL_IR_SHA256).expect("b3zl sha"));
    admin
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
             VALUES ($1, $2, '3.2'), ($3, $4, '3.2'), ($5, $6, '3.2')",
            &[
                &desk_sha,
                &DESK_SCHEMA_NAME,
                &atelier_sha,
                &ATELIER_SCHEMA_NAME,
                &b3zl_sha,
                &B3ZL_SCHEMA_NAME,
            ],
        )
        .await
        .expect("seed runtime.schema_migrations for desk, atelier, b3zl");

    let lsn_str: String = admin
        .query_one("SELECT pg_current_wal_lsn()::text", &[])
        .await
        .expect("read primary WAL LSN")
        .get(0);

    wait_for_standby_catchup(&chaos_standby1_dsn(), &db_name, &lsn_str).await;
    wait_for_standby_catchup(&chaos_standby2_dsn(), &db_name, &lsn_str).await;

    db_name
}

async fn assert_http_503_problem(resp: reqwest::Response, label: &str) -> Value {
    assert_eq!(resp.status(), 503, "{label}: expected HTTP 503");
    assert_eq!(
        resp.headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("1"),
        "{label}: expected Retry-After: 1"
    );
    let body: Value = resp
        .json()
        .await
        .unwrap_or_else(|e| panic!("{label}: expected RFC 9457 JSON body: {e}"));
    assert_eq!(body["status"], 503, "{label}: problem.status != 503");
    assert_eq!(body["retryable"], true, "{label}: problem.retryable != true");
    assert_eq!(
        body["cli_exit_code"], 75,
        "{label}: problem.cli_exit_code != 75"
    );
    assert_eq!(
        body["type"], "urn:pgaaf:error:service_unavailable",
        "{label}: unexpected problem.type"
    );
    body
}

fn parse_prometheus_metric(body: &str, metric_prefix: &str) -> Option<f64> {
    body.lines().find_map(|line| {
        let rest = line.strip_prefix(metric_prefix)?;
        rest.trim().parse::<f64>().ok()
    })
}

fn assert_metric_positive(body: &str, metric_prefix: &str) {
    let val = parse_prometheus_metric(body, metric_prefix)
        .unwrap_or_else(|| panic!("metric '{metric_prefix}' not found in /metrics:\n{body}"));
    assert!(
        val > 0.0,
        "expected metric '{metric_prefix}' > 0, got {val}\n{body}"
    );
}

fn locate_or_build_dba_ops() -> PathBuf {
    let root = workspace_root();
    let bin = root.join("target").join("debug").join("dba-ops");
    if bin.exists() {
        return bin;
    }
    let status = Command::new("cargo")
        .args(["build", "--package", "pgaaf-bin-dba-ops", "--bin", "dba-ops"])
        .current_dir(&root)
        .status()
        .expect("build dba-ops");
    assert!(status.success(), "cargo build --bin dba-ops failed");
    bin
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wave7_chaos_3node_7surface_503_failover_fencing_and_dba_ops() {
    let db_name = seed_chaos_database().await;

    let gw_primary = dsn_for_role(
        &chaos_primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db_name,
    );
    let gw_standby1 = dsn_for_role(
        &chaos_standby1_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db_name,
    );
    let gw_standby2 = dsn_for_role(
        &chaos_standby2_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db_name,
    );

    let collector = MockOtlpCollector::start().await;
    let idp = MockIdp::start_with_seed([0x99; 32], "pgaaf-w7-chaos-kid").await;

    let budget = PoolBudgetConfig {
        global_max: 4,
        primary_floor: 2,
        acquire_timeout_ms: 150,
        idle_ttl_secs: 60,
        max_lifetime_secs: 1800,
        sweeper_interval_secs: 15,
        wait_for_lsn_timeout_ms: 1_000,
        fallback_burst: 0,
        fallback_refill_per_sec: 0.0,
        reprobe_interval_secs: 5,
    };

    let gw = GatewayServer::start_with_required_schemas(
        GatewayConfig {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            primary_dsn: gw_primary.clone(),
            primary_dsns: vec![gw_primary, gw_standby1.clone()],
            standby_dsn: Some(gw_standby1.clone()),
            standby_dsns: vec![gw_standby1, gw_standby2],
            jwks_url: idp.jwks_url.clone(),
            oauth_issuer: idp.issuer.clone(),
            oauth_audience: "pgaaf-gateway".to_string(),
            pool_size: 4,
            max_standby_waiters: 2,
            standby_timeout_ms: 1_000,
            pool_budget: Some(budget),
            metrics_bind: Some(SocketAddr::from(([127, 0, 0, 1], 0))),
            telemetry_sink: None,
            otlp_endpoint: Some(collector.endpoint.clone()),
        },
        vec![
            DESK_SCHEMA_NAME.to_string(),
            ATELIER_SCHEMA_NAME.to_string(),
            B3ZL_SCHEMA_NAME.to_string(),
        ],
    )
    .await
    .expect("start GatewayServer on 3-node chaos cluster");

    let metrics_addr = gw.metrics_addr.expect("metrics listener bound");
    let http = reqwest::Client::new();
    let base = gw.public_base_url.clone();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let token = idp.mint_jwt(
        tenant,
        instance,
        principal,
        &[
            "desk_operator",
            "desk_viewer",
            "atelier_author",
            "atelier_viewer",
            "b3zl_operator",
        ],
        1,
    );

    // =========================================================================
    // PART A: Baseline Telemetry + 503 Pool Saturation Across desk, atelier,
    //         b3zl on All 7 Headless Surfaces (http, mcp, web, a2ui, cli, tui, rex)
    // =========================================================================
    let baseline_trace_id = "6af92f3577b34da6a3ce929d0e0e4799";
    let baseline_tp = format!("00-{baseline_trace_id}-00f067aa0ba902b9-01");

    let baseline_ops = [
        (
            "desk",
            "desk.create_work_item",
            json!({ "title": "Chaos Baseline Desk Item", "priority": 1 }),
            "desk.list_work_items",
        ),
        (
            "atelier",
            "atelier.create_project",
            json!({
                "slug": "chaos-baseline",
                "title": "Chaos Baseline Atelier Project",
                "target_schema": "b3zl"
            }),
            "atelier.list_projects",
        ),
        (
            "b3zl",
            "b3zl.create_bead",
            json!({ "label": "chaos-baseline-bead", "owner": "alice" }),
            "b3zl.list_beads",
        ),
    ];

    for (app, cmd_contract, payload, qry_contract) in &baseline_ops {
        let cmd_resp = http
            .post(format!("{base}/v3/commands/{cmd_contract}"))
            .bearer_auth(&token)
            .header(
                IDEMPOTENCY_KEY_HEADER,
                format!("chaos-base-{app}-{}", Uuid::now_v7()),
            )
            .header("traceparent", &baseline_tp)
            .json(payload)
            .send()
            .await
            .unwrap_or_else(|e| panic!("baseline command {cmd_contract} failed: {e}"));
        assert!(
            cmd_resp.status().is_success(),
            "baseline command {cmd_contract} returned {}",
            cmd_resp.status()
        );
        let commit_token = cmd_resp
            .headers()
            .get("x-pg-commit-token")
            .and_then(|v| v.to_str().ok())
            .expect("x-pg-commit-token")
            .to_string();

        let qry_resp = http
            .get(format!("{base}/v3/queries/{qry_contract}"))
            .bearer_auth(&token)
            .header("x-pg-after-token", &commit_token)
            .header("traceparent", &baseline_tp)
            .send()
            .await
            .unwrap_or_else(|e| panic!("baseline query {qry_contract} failed: {e}"));
        assert!(
            qry_resp.status().is_success(),
            "baseline query {qry_contract} returned {}",
            qry_resp.status()
        );
    }

    // Flush OTLP spans and verify traceparent correlation
    gw.otlp_tracer.flush(Duration::from_secs(5)).await;
    let spans = collector.captured_spans();
    assert!(
        spans
            .iter()
            .any(|(name, tid)| name == "gateway.command" && tid == baseline_trace_id),
        "expected gateway.command OTLP span for traceId {baseline_trace_id}, got: {spans:?}"
    );
    assert!(
        spans
            .iter()
            .any(|(name, tid)| name == "gateway.query" && tid == baseline_trace_id),
        "expected gateway.query OTLP span for traceId {baseline_trace_id}, got: {spans:?}"
    );

    // Sample real queued outbox ages via runtime.outbox_lag_snapshot before scraping /metrics
    let baseline_sampled = gw
        .sample_outbox_lag_now()
        .await
        .expect("sample baseline outbox lag");
    assert!(
        baseline_sampled >= 3,
        "expected >= 3 pending outbox rows sampled, got {baseline_sampled}"
    );

    // Verify Prometheus 0.0.4 scrape on baseline
    let baseline_metrics_resp = http
        .get(format!("http://{metrics_addr}/metrics"))
        .send()
        .await
        .expect("GET /metrics baseline");
    assert_eq!(baseline_metrics_resp.status(), StatusCode::OK);
    assert_eq!(
        baseline_metrics_resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some(PROMETHEUS_CONTENT_TYPE)
    );
    let baseline_metrics = baseline_metrics_resp.text().await.expect("metrics text");
    for app in ["desk", "atelier", "b3zl"] {
        assert_metric_positive(
            &baseline_metrics,
            &format!("pgaaf_outbox_lag_seconds_count{{app_db=\"{app}\",state=\"pending\"}}"),
        );
    }

    // Initialize MCP session before saturating pool
    let mcp_init = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2026-07-28",
                "clientInfo": { "name": "wave7-chaos", "version": "1.0" }
            }
        }))
        .send()
        .await
        .expect("MCP initialize");
    assert_eq!(mcp_init.status(), 200);
    let mcp_session = mcp_init
        .headers()
        .get(MCP_SESSION_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .expect("MCP session header")
        .to_string();

    // Saturate C_global (2 primary + 2 standby permits -> 0 available) with fallback_burst = 0
    let held_p1 = gw.router.primary_checked().await.expect("hold primary 1");
    let held_p2 = gw.router.primary_checked().await.expect("hold primary 2");
    let (held_s1, _) = gw
        .router
        .acquire_read_connection_checked(None)
        .await
        .expect("hold standby 1");
    let (held_s2, _) = gw
        .router
        .acquire_read_connection_checked(None)
        .await
        .expect("hold standby 2");
    assert_eq!(gw.router.coordinator().global_available_permits(), 0);

    let app_queries = [
        ("desk", "desk.list_work_items"),
        ("atelier", "atelier.list_projects"),
        ("b3zl", "b3zl.list_beads"),
    ];
    let app_commands = [
        (
            "desk",
            "desk.create_work_item",
            json!({ "title": "Saturated Desk", "priority": 1 }),
        ),
        (
            "atelier",
            "atelier.create_project",
            json!({
                "slug": "saturated-atelier",
                "title": "Saturated Atelier",
                "target_schema": "b3zl"
            }),
        ),
        (
            "b3zl",
            "b3zl.create_bead",
            json!({ "label": "saturated-bead", "owner": "alice" }),
        ),
    ];

    // Surface 1: http (queries + commands across desk, atelier, b3zl)
    for (app, contract) in &app_queries {
        let resp = http
            .get(format!("{base}/v3/queries/{contract}"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("http query under saturation");
        assert_http_503_problem(resp, &format!("http query {app}")).await;
    }
    for (app, contract, payload) in &app_commands {
        let resp = http
            .post(format!("{base}/v3/commands/{contract}"))
            .bearer_auth(&token)
            .header(
                IDEMPOTENCY_KEY_HEADER,
                format!("sat-http-{app}-{}", Uuid::now_v7()),
            )
            .json(payload)
            .send()
            .await
            .expect("http command under saturation");
        assert_http_503_problem(resp, &format!("http command {app}")).await;
    }

    // Surface 2: mcp (tools/list + tools/call across desk, atelier, b3zl)
    let mcp_list_resp = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(&token)
        .header(MCP_SESSION_ID_HEADER, &mcp_session)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }))
        .send()
        .await
        .expect("mcp tools/list under saturation");
    assert_eq!(mcp_list_resp.status(), 503, "mcp tools/list: expected HTTP 503");
    assert_eq!(
        mcp_list_resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("1"),
        "mcp tools/list: expected Retry-After: 1"
    );
    let mcp_list_body: Value = mcp_list_resp.json().await.expect("mcp tools/list json");
    assert_eq!(mcp_list_body["jsonrpc"], "2.0");
    assert!(
        mcp_list_body["error"].is_object() || mcp_list_body["status"] == 503,
        "mcp tools/list: expected JSON-RPC error or problem details, got {mcp_list_body}"
    );

    for (idx, (app, contract)) in app_queries.iter().enumerate() {
        let mcp_call_resp = http
            .post(format!("{base}/v3/mcp"))
            .bearer_auth(&token)
            .header(MCP_SESSION_ID_HEADER, &mcp_session)
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 10 + idx,
                "method": "tools/call",
                "params": { "name": contract, "arguments": {} }
            }))
            .send()
            .await
            .expect("mcp tools/call under saturation");
        if mcp_call_resp.status() == 503 {
            assert_eq!(
                mcp_call_resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok()),
                Some("1"),
                "mcp tools/call {app}: expected Retry-After: 1"
            );
        } else {
            let body: Value = mcp_call_resp.json().await.expect("mcp call json");
            assert_eq!(
                body["result"]["isError"], true,
                "mcp tools/call {app}: expected HTTP 503 or isError=true, got {body}"
            );
            assert!(
                body.to_string().contains("503"),
                "mcp tools/call {app}: expected 503 in error body, got {body}"
            );
        }
    }

    // Surface 3: web (/web and /web/apps/{desk,atelier,b3zl})
    for path in ["/web", "/web/apps/desk", "/web/apps/atelier", "/web/apps/b3zl"] {
        let web_resp = http
            .get(format!("{base}{path}"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("web under saturation");
        assert_eq!(web_resp.status(), 503, "web {path}: expected HTTP 503");
        assert_eq!(
            web_resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()),
            Some("1"),
            "web {path}: expected Retry-After: 1"
        );
    }

    // Surface 4: a2ui (/v3/a2ui/stream across desk, atelier, b3zl)
    for path in [
        "/v3/a2ui/stream",
        "/v3/a2ui/stream?schema=desk",
        "/v3/a2ui/stream?schema=atelier",
        "/v3/a2ui/stream?schema=b3zl",
    ] {
        let a2ui_resp = http
            .get(format!("{base}{path}"))
            .bearer_auth(&token)
            .send()
            .await
            .expect("a2ui under saturation");
        assert_eq!(a2ui_resp.status(), 503, "a2ui {path}: expected HTTP 503");
        assert_eq!(
            a2ui_resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()),
            Some("1"),
            "a2ui {path}: expected Retry-After: 1"
        );
    }

    // Surface 5: cli (GatewayHttpClient("cli") + /v3/surface?surface=cli&tier=all cli_exit_code == 75)
    let cli_client = GatewayHttpClient::new("cli", &base, Some(token.clone()));
    for (app, contract) in &app_queries {
        let err = cli_client
            .execute_query_raw(contract, None)
            .await
            .expect_err("cli query must fail with 503");
        assert!(err.is_service_unavailable(), "cli {app}: expected 503");
        assert!(err.retryable, "cli {app}: expected retryable");
        assert_eq!(err.retry_after_secs, Some(1), "cli {app}: Retry-After != 1");
    }
    let cli_discover = http
        .get(format!("{base}/v3/surface?surface=cli&tier=all"))
        .bearer_auth(&token)
        .send()
        .await
        .expect("cli discover under saturation");
    assert_http_503_problem(cli_discover, "cli discover").await;

    // Surface 6: tui (GatewayHttpClient("tui") + TuiClient across desk, atelier, b3zl)
    let tui_http = GatewayHttpClient::new("tui", &base, Some(token.clone()));
    let tui_client = TuiClient::new(&base, Some(token.clone()));
    for (app, contract) in &app_queries {
        let err = tui_http
            .execute_query_raw(contract, None)
            .await
            .expect_err("tui query must fail with 503");
        assert!(err.is_service_unavailable(), "tui {app}: expected 503");
        assert!(err.retryable, "tui {app}: expected retryable");
        assert_eq!(err.retry_after_secs, Some(1), "tui {app}: Retry-After != 1");

        let tui_str_err = tui_client
            .execute_query_raw(contract, None)
            .await
            .expect_err("TuiClient query must fail with 503");
        assert!(
            tui_str_err.starts_with("HTTP 503"),
            "TuiClient {app}: expected HTTP 503 prefix, got: {tui_str_err}"
        );
    }

    // Surface 7: rex (GatewayHttpClient("rex") + /v3/surface?surface=rex&tier=all)
    let rex_client = GatewayHttpClient::new("rex", &base, Some(token.clone()));
    for (app, contract) in &app_queries {
        let err = rex_client
            .execute_query_raw(contract, None)
            .await
            .expect_err("rex query must fail with 503");
        assert!(err.is_service_unavailable(), "rex {app}: expected 503");
        assert!(err.retryable, "rex {app}: expected retryable");
        assert_eq!(err.retry_after_secs, Some(1), "rex {app}: Retry-After != 1");
    }
    let rex_discover = http
        .get(format!("{base}/v3/surface?surface=rex&tier=all"))
        .bearer_auth(&token)
        .send()
        .await
        .expect("rex discover under saturation");
    assert_http_503_problem(rex_discover, "rex discover").await;

    // Release all held permits and verify recovery + /metrics increments
    drop(held_p1);
    drop(held_p2);
    drop(held_s1);
    drop(held_s2);

    for (app, contract) in &app_queries {
        let rec_resp = http
            .get(format!("{base}/v3/queries/{contract}"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap_or_else(|e| panic!("recovery query {app} failed: {e}"));
        assert_eq!(rec_resp.status(), 200, "recovery query {app} must succeed");
    }

    let post_sat_metrics = http
        .get(format!("http://{metrics_addr}/metrics"))
        .send()
        .await
        .expect("GET /metrics post-saturation")
        .text()
        .await
        .expect("metrics text");
    assert_metric_positive(
        &post_sat_metrics,
        "pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"timeout\"}",
    );
    assert_metric_positive(
        &post_sat_metrics,
        "pgaaf_wait_for_lsn_outcome_total{outcome=\"fallback_503\",role=\"standby\"}",
    );
    assert!(
        post_sat_metrics.contains("pgaaf_notify_queue_usage_ratio{cluster=\"primary\"} "),
        "expected notify queue ratio gauge in /metrics:\n{post_sat_metrics}"
    );

    // =========================================================================
    // PART B: Live pg_promote() Multi-Standby Failover & Timeline Fencing
    // =========================================================================
    // 1. Stop pg19-primary FIRST to prevent split-brain.
    let container = chaos_primary_container();
    let stop_out = Command::new("docker")
        .args(["stop", &container])
        .output()
        .expect("run docker stop on chaos primary");
    assert!(
        stop_out.status.success(),
        "docker stop {container} failed: {}",
        String::from_utf8_lossy(&stop_out.stderr)
    );

    // 2. Promote pg19-standby-1 (:55443), flush end-of-recovery CHECKPOINT so pg_control
    //    records timeline_id >= 2 immediately, and verify in_recovery == false & tli >= 2.
    let standby1_admin = connect(&dsn_for_db(&chaos_standby1_dsn(), &db_name)).await;
    let promoted: bool = standby1_admin
        .query_one("SELECT pg_promote(wait => true, wait_seconds => 30)", &[])
        .await
        .expect("SELECT pg_promote() on pg19-standby-1")
        .get(0);
    assert!(promoted, "pg_promote() must return true");
    standby1_admin
        .batch_execute("CHECKPOINT;")
        .await
        .expect("CHECKPOINT on promoted pg19-standby-1");

    let promote_deadline = Instant::now() + Duration::from_secs(15);
    let promoted_tli: u32 = loop {
        let row = standby1_admin
            .query_one(
                "SELECT pg_catalog.pg_is_in_recovery(), \
                        (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint())",
                &[],
            )
            .await
            .expect("query promoted standby-1 state");
        let in_rec: bool = row.get(0);
        let tli = row.get::<_, i32>(1) as u32;
        if !in_rec && tli >= 2 {
            break tli;
        }
        assert!(
            Instant::now() < promote_deadline,
            "standby-1 did not finish promotion to timeline >= 2 (in_recovery={in_rec}, tli={tli})"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert!(promoted_tli >= 2, "promoted timeline must be >= 2");

    // Verify pg19-standby-2 (:55444) remains in recovery on old timeline 1
    let standby2_admin = connect(&dsn_for_db(&chaos_standby2_dsn(), &db_name)).await;
    let s2_row = standby2_admin
        .query_one(
            "SELECT pg_catalog.pg_is_in_recovery(), \
                    (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint())",
            &[],
        )
        .await
        .expect("query standby-2 state");
    assert!(s2_row.get::<_, bool>(0), "standby-2 must remain in recovery");
    assert_eq!(
        s2_row.get::<_, i32>(1),
        1,
        "standby-2 must remain on old timeline 1"
    );

    // 3. Verify GatewayServer cuts over writes and causal reads to promoted pg19-standby-1
    //    across desk, atelier, and b3zl, and quarantines standby-2 on tli_mismatch.
    let failover_ops = [
        (
            "desk",
            "desk.create_work_item",
            json!({ "title": "Post-Failover Desk Item", "priority": 2 }),
            "desk.list_work_items",
        ),
        (
            "atelier",
            "atelier.create_project",
            json!({
                "slug": "post-failover",
                "title": "Post-Failover Atelier Project",
                "target_schema": "b3zl"
            }),
            "atelier.list_projects",
        ),
        (
            "b3zl",
            "b3zl.create_bead",
            json!({ "label": "post-failover-bead", "owner": "bob" }),
            "b3zl.list_beads",
        ),
    ];

    let mut last_post_failover_token = None;
    for (app, cmd_contract, payload, qry_contract) in &failover_ops {
        let cmd_resp = http
            .post(format!("{base}/v3/commands/{cmd_contract}"))
            .bearer_auth(&token)
            .header(
                IDEMPOTENCY_KEY_HEADER,
                format!("chaos-failover-{app}-{}", Uuid::now_v7()),
            )
            .json(payload)
            .send()
            .await
            .unwrap_or_else(|e| panic!("post-failover command {cmd_contract} failed: {e}"));
        assert!(
            cmd_resp.status().is_success(),
            "post-failover command {cmd_contract} returned {}",
            cmd_resp.status()
        );
        let commit_header = cmd_resp
            .headers()
            .get("x-pg-commit-token")
            .and_then(|v| v.to_str().ok())
            .expect("post-failover x-pg-commit-token")
            .to_string();
        let parsed = parse_causal_token_header(&commit_header).expect("parse causal token");
        assert!(
            parsed.timeline_id >= 2,
            "post-failover commit token must have timeline >= 2, got {commit_header}"
        );
        last_post_failover_token = Some(parsed);

        // Causal read with new timeline token exercises standby ring & triggers quarantine
        let qry_resp = http
            .get(format!("{base}/v3/queries/{qry_contract}"))
            .bearer_auth(&token)
            .header("x-pg-after-token", &commit_header)
            .send()
            .await
            .unwrap_or_else(|e| panic!("post-failover query {qry_contract} failed: {e}"));
        assert_eq!(
            qry_resp.status(),
            200,
            "post-failover causal query {qry_contract} must succeed via promoted primary"
        );
    }

    assert_eq!(
        gw.router.active_primary_index(),
        1,
        "CausalReadRouter must cut over to primary_slots[1] (promoted pg19-standby-1)"
    );
    assert_eq!(
        gw.router.standby_ring().quarantined_count(),
        2,
        "standby ring must proactively quarantine all standbys on primary cutover"
    );

    // Also verify a fresh pod connecting to (promoted standby-1, stale standby-2)
    // detects tli_mismatch on standby-2, quarantines it, routes to primary, and records the metric.
    let promoted_gw_dsn = dsn_for_role(
        &chaos_standby1_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db_name,
    );
    let stale_standby2_gw_dsn = dsn_for_role(
        &chaos_standby2_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db_name,
    );
    let post_cutover_router = pgaaf_strata::CausalReadRouter::with_config(
        std::slice::from_ref(&promoted_gw_dsn),
        std::slice::from_ref(&stale_standby2_gw_dsn),
        PoolBudgetConfig::default(),
        pgaaf_strata::SchemaTypeEpochHandle::new(),
        Arc::clone(&gw.telemetry_sink),
    )
    .expect("build post-cutover router");
    let (_, route) = post_cutover_router
        .acquire_read_connection_checked(last_post_failover_token)
        .await
        .expect("post-cutover causal read must fall back safely to promoted primary");
    assert_eq!(route, "primary_failover_fallback");
    assert_eq!(
        post_cutover_router.standby_ring().quarantined_count(),
        1,
        "stale standby-2 on old timeline 1 must be quarantined on tli_mismatch"
    );

    let failover_metrics = http
        .get(format!("http://{metrics_addr}/metrics"))
        .send()
        .await
        .expect("GET /metrics post-failover")
        .text()
        .await
        .expect("metrics text");
    assert_metric_positive(
        &failover_metrics,
        "pgaaf_wait_for_lsn_outcome_total{outcome=\"tli_mismatch\",role=\"standby\"}",
    );

    // 4. Verify fail-closed timeline fencing against divergent future timeline reads (client_tli > primary_tli)
    let fenced_resp = http
        .get(format!("{base}/v3/queries/desk.list_work_items"))
        .bearer_auth(&token)
        .header("x-pg-after-token", "99:0/1")
        .send()
        .await
        .expect("divergent timeline query");
    assert_eq!(
        fenced_resp.status(),
        503,
        "divergent future timeline token must fail closed with 503"
    );
    let fenced_body: Value = fenced_resp.json().await.expect("fenced problem json");
    let fenced_detail = fenced_body["detail"].as_str().unwrap_or("");
    assert!(
        fenced_detail.contains("timeline") && fenced_detail.contains("99"),
        "expected timeline fence detail mentioning client_tli 99, got: {fenced_body}"
    );

    // =========================================================================
    // PART C: dba-ops inspect & dba-ops partition Positive + Negative Role
    //         Controls on Promoted Primary (pg19-standby-1 :55443)
    // =========================================================================
    let dba_ops = locate_or_build_dba_ops();
    let promoted_migration_dsn = dsn_for_db(&chaos_standby1_dsn(), &db_name);
    let promoted_op_dsn = dsn_for_role(
        &chaos_standby1_dsn(),
        "pgaaf_direct_operator",
        &operator_password(),
        &db_name,
    );
    let promoted_gw_dsn = dsn_for_role(
        &chaos_standby1_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db_name,
    );

    // Positive: dba-ops inspect statements|bloat|integrity as pgaaf_direct_operator
    for subcmd in ["statements", "bloat", "integrity"] {
        let out = Command::new(&dba_ops)
            .args(["inspect", subcmd, "--dsn", &promoted_op_dsn])
            .output()
            .unwrap_or_else(|e| panic!("run dba-ops inspect {subcmd}: {e}"));
        assert!(
            out.status.success(),
            "dba-ops inspect {subcmd} on promoted primary failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed: Value = serde_json::from_slice(&out.stdout).expect("parse inspect json");
        assert_eq!(parsed["ok"], true, "inspect {subcmd} ok != true");
    }

    // Negative: dba-ops inspect statements as pgaaf_gateway_role -> ERR_OPERATOR_ROLE_REQUIRED
    let bad_inspect = Command::new(&dba_ops)
        .args(["inspect", "statements", "--dsn", &promoted_gw_dsn])
        .output()
        .expect("run inspect statements as gateway role");
    assert_eq!(bad_inspect.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&bad_inspect.stderr).contains(ERR_OPERATOR_ROLE_REQUIRED),
        "expected {ERR_OPERATOR_ROLE_REQUIRED}, got: {}",
        String::from_utf8_lossy(&bad_inspect.stderr)
    );

    // Positive: dba-ops partition status as pgaaf_direct_operator
    let part_status = Command::new(&dba_ops)
        .args(["partition", "status", "--dsn", &promoted_op_dsn])
        .output()
        .expect("run partition status on promoted primary");
    assert!(
        part_status.status.success(),
        "partition status failed: {}",
        String::from_utf8_lossy(&part_status.stderr)
    );
    let part_status_json: Value =
        serde_json::from_slice(&part_status.stdout).expect("parse partition status json");
    assert_eq!(part_status_json["ok"], true);

    // Negative: dba-ops partition status as pgaaf_gateway_role -> ERR_OPERATOR_ROLE_REQUIRED
    let bad_part_status = Command::new(&dba_ops)
        .args(["partition", "status", "--dsn", &promoted_gw_dsn])
        .output()
        .expect("run partition status as gateway role");
    assert_eq!(bad_part_status.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&bad_part_status.stderr).contains(ERR_OPERATOR_ROLE_REQUIRED),
        "expected {ERR_OPERATOR_ROLE_REQUIRED}, got: {}",
        String::from_utf8_lossy(&bad_part_status.stderr)
    );

    // Positive: dba-ops partition rollover as pgaaf_migration_owner
    let rollover_ok = Command::new(&dba_ops)
        .args([
            "partition",
            "rollover",
            "--dsn",
            &promoted_migration_dsn,
            "--days-ahead",
            "14",
            "--months-ahead",
            "2",
        ])
        .output()
        .expect("run partition rollover on promoted primary");
    assert!(
        rollover_ok.status.success(),
        "partition rollover failed: {}",
        String::from_utf8_lossy(&rollover_ok.stderr)
    );
    let rollover_json: Value =
        serde_json::from_slice(&rollover_ok.stdout).expect("parse partition rollover json");
    assert_eq!(rollover_json["ok"], true);

    // Negative: dba-ops partition rollover as pgaaf_direct_operator -> ERR_MIGRATION_ROLE_REQUIRED
    let bad_rollover = Command::new(&dba_ops)
        .args(["partition", "rollover", "--dsn", &promoted_op_dsn])
        .output()
        .expect("run partition rollover as direct operator");
    assert_eq!(bad_rollover.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&bad_rollover.stderr).contains(ERR_MIGRATION_ROLE_REQUIRED),
        "expected {ERR_MIGRATION_ROLE_REQUIRED}, got: {}",
        String::from_utf8_lossy(&bad_rollover.stderr)
    );

    // Negative: dba-ops partition rollover --partman-adapter -> ERR_PARTMAN_SEAM_ABSENT
    let bad_partman = Command::new(&dba_ops)
        .args([
            "partition",
            "rollover",
            "--dsn",
            &promoted_migration_dsn,
            "--partman-adapter",
        ])
        .output()
        .expect("run partition rollover --partman-adapter");
    assert_eq!(bad_partman.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&bad_partman.stderr).contains(ERR_PARTMAN_SEAM_ABSENT),
        "expected {ERR_PARTMAN_SEAM_ABSENT}, got: {}",
        String::from_utf8_lossy(&bad_partman.stderr)
    );

    gw.shutdown();
    idp.shutdown();
    collector.shutdown();
}
