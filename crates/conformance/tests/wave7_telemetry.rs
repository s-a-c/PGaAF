#![forbid(unsafe_code)]

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use pgaaf_bin_gateway::{GatewayConfig, GatewayServer};
use pgaaf_conformance::harness::{MockIdp, connect, dsn_for_db, dsn_for_role, sql_dir};
use pgaaf_conformance::{
    gateway_password, operator_password, primary_dsn, standby_dsn, worker_password,
};
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_decision_ledgerdesk::generated::{FORMA_IR_SHA256, FORMA_SCHEMA_NAME};
use pgaaf_strata::{
    OutboxFifoWorker, PROMETHEUS_CONTENT_TYPE, PgWire, TelemetrySink, format_application_name,
};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use uuid::Uuid;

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
        let addr = listener.local_addr().expect("collector local addr");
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

    fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

fn extract_spans(payloads: &[Value]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for payload in payloads {
        let Some(resource_spans) = payload.get("resourceSpans").and_then(Value::as_array) else {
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

#[tokio::test]
async fn wave7_live_metrics_scrape_otlp_span_capture_and_pg_application_name() {
    let suffix = &Uuid::now_v7().simple().to_string()[..12];
    let db_name = format!("pgaaf_w7_tel_{suffix}");
    let admin_root = connect(&primary_dsn()).await;
    admin_root
        .batch_execute(&format!("CREATE DATABASE {db_name};"))
        .await
        .expect("create ephemeral wave7 telemetry db");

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

    let desk_sha = PgWire(Sha256Digest::from_hex(FORMA_IR_SHA256).expect("desk sha"));
    admin
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
             VALUES ($1, $2, '3.0')",
            &[&desk_sha, &FORMA_SCHEMA_NAME],
        )
        .await
        .expect("seed schema_migrations");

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

    let collector = MockOtlpCollector::start().await;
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
        metrics_bind: Some(SocketAddr::from(([127, 0, 0, 1], 0))),
        telemetry_sink: None,
        otlp_endpoint: Some(collector.endpoint.clone()),
    })
    .await
    .expect("start GatewayServer with metrics + OTLP");

    let metrics_addr = gw.metrics_addr.expect("metrics listener must be bound");
    let tenant_id = Uuid::now_v7();
    let app_instance_id = Uuid::now_v7();
    let principal_id = Uuid::now_v7();
    let token = idp.mint_jwt(
        tenant_id,
        app_instance_id,
        principal_id,
        &["desk_operator", "desk_viewer"],
        1,
    );

    let trace_id = "4bf92f3577b34da6a3ce929d0e0e4736";
    let incoming_traceparent = format!("00-{trace_id}-00f067aa0ba902b7-01");
    let http = reqwest::Client::new();

    // 1. Execute a live command with W3C traceparent.
    let cmd_resp = http
        .post(format!("{}/v3/commands/desk.create_work_item", gw.public_base_url))
        .bearer_auth(&token)
        .header("idempotency-key", format!("idem-tel-{}", Uuid::now_v7()))
        .header("traceparent", &incoming_traceparent)
        .json(&json!({
            "title": "Telemetry Verification Item",
            "priority": 1
        }))
        .send()
        .await
        .expect("POST desk.create_work_item");
    assert!(
        cmd_resp.status().is_success(),
        "command failed: {}",
        cmd_resp.status()
    );
    let commit_token = cmd_resp
        .headers()
        .get("x-pg-commit-token")
        .and_then(|v| v.to_str().ok())
        .expect("x-pg-commit-token header")
        .to_string();

    // 2. Execute a causal standby query with the same W3C traceparent.
    let qry_resp = http
        .get(format!("{}/v3/queries/desk.list_work_items", gw.public_base_url))
        .bearer_auth(&token)
        .header("x-pg-after-token", &commit_token)
        .header("traceparent", &incoming_traceparent)
        .send()
        .await
        .expect("GET desk.list_work_items");
    assert!(
        qry_resp.status().is_success(),
        "query failed: {}",
        qry_resp.status()
    );

    // 3. Flush OTLP spans and verify collector captured both spans with correlated W3C traceId.
    gw.otlp_tracer.flush(Duration::from_secs(5)).await;
    let spans = {
        let guard = collector.received.lock().expect("lock received");
        extract_spans(&guard)
    };
    assert!(
        spans
            .iter()
            .any(|(name, tid)| name == "gateway.command" && tid == trace_id),
        "expected gateway.command span with traceId {trace_id}, got: {spans:?}"
    );
    assert!(
        spans
            .iter()
            .any(|(name, tid)| name == "gateway.query" && tid == trace_id),
        "expected gateway.query span with traceId {trace_id}, got: {spans:?}"
    );

    // 4. Verify fast command execution did NOT record command latency as pgaaf_outbox_lag_seconds,
    //    then sample real queued outbox age via runtime.outbox_lag_snapshot and scrape GET /metrics.
    let pre_sample_metrics = http
        .get(format!("http://{metrics_addr}/metrics"))
        .send()
        .await
        .expect("GET /metrics pre-sample")
        .text()
        .await
        .expect("pre-sample metrics text");
    assert!(
        pre_sample_metrics
            .contains("pgaaf_outbox_lag_seconds_count{app_db=\"desk\",state=\"pending\"} 0\n"),
        "command latency must never be recorded as pgaaf_outbox_lag_seconds:\n{pre_sample_metrics}"
    );

    tokio::time::sleep(Duration::from_millis(25)).await;
    let gw_sampled = gw
        .sample_outbox_lag_now()
        .await
        .expect("pgaaf_gateway_role must execute runtime.outbox_lag_snapshot");
    assert!(
        gw_sampled >= 1,
        "expected gateway outbox sampler to observe at least 1 pending row"
    );

    let metrics_resp = http
        .get(format!("http://{metrics_addr}/metrics"))
        .send()
        .await
        .expect("GET /metrics");
    assert_eq!(metrics_resp.status(), StatusCode::OK);
    let ct = metrics_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert_eq!(ct, PROMETHEUS_CONTENT_TYPE);
    let metrics_body = metrics_resp.text().await.expect("metrics text");
    assert!(
        metrics_body.contains("pgaaf_wait_for_lsn_outcome_total{outcome=\"success\",role=\"standby\"} 1\n"),
        "missing standby WAIT FOR LSN success increment:\n{metrics_body}"
    );
    assert!(
        metrics_body.contains("pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"acquired\"} ")
            && !metrics_body
                .contains("pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"acquired\"} 0\n"),
        "missing primary pool wait count:\n{metrics_body}"
    );
    assert!(
        metrics_body.contains("pgaaf_pool_wait_ms_count{pool_role=\"standby\",outcome=\"acquired\"} 1\n"),
        "missing standby pool wait count:\n{metrics_body}"
    );
    assert!(
        metrics_body.contains("pgaaf_outbox_lag_seconds_count{app_db=\"desk\",state=\"pending\"} 1\n"),
        "missing desk outbox lag count:\n{metrics_body}"
    );
    assert!(metrics_body.contains("pgaaf_notify_queue_usage_ratio{cluster=\"primary\"} "));
    assert!(metrics_body.contains("pgaaf_otel_spans_dropped_total 0\n"));

    // 5. Verify transaction-local PG 19 application_name correlation (61-byte pgaaf:<traceparent>).
    let expected_app_name = format_application_name(&incoming_traceparent);
    assert_eq!(expected_app_name.len(), 61);
    let mut admin = admin;
    let tx = admin.transaction().await.expect("start tx");
    tx.execute(
        "SELECT set_config('application_name', $1, true)",
        &[&expected_app_name],
    )
    .await
    .expect("set_config application_name");
    let observed_in_tx: String = tx
        .query_one("SELECT current_setting('application_name')", &[])
        .await
        .expect("read current_setting")
        .get(0);
    assert_eq!(observed_in_tx, expected_app_name);
    let observed_stat_activity: String = tx
        .query_one(
            "SELECT application_name FROM pg_stat_activity WHERE pid = pg_backend_pid()",
            &[],
        )
        .await
        .expect("read pg_stat_activity")
        .get(0);
    assert_eq!(observed_stat_activity, expected_app_name);
    tx.commit().await.expect("commit tx");

    // 5b. Verify least-privilege pgaaf_gateway_role cannot call runtime.outbox_claimed_ages,
    //     while pgaaf_outbox_worker obtains real enqueue age via runtime.outbox_claimed_ages.
    let gw_client = gw
        .router
        .primary_checked()
        .await
        .expect("acquire gateway primary connection");
    let gw_claimed_res = gw_client
        .query("SELECT seq, lag_seconds FROM runtime.outbox_claimed_ages($1)", &[&vec![1_i64]])
        .await;
    assert!(
        gw_claimed_res.is_err(),
        "pgaaf_gateway_role must NOT have EXECUTE on runtime.outbox_claimed_ages (A2)"
    );
    drop(gw_client);

    let worker_dsn =
        dsn_for_role(&primary_dsn(), "pgaaf_outbox_worker", &worker_password(), &db_name);
    let worker_client = connect(&worker_dsn).await;
    let worker_sink = TelemetrySink::with_allowed_app_dbs(["desk"]);
    let sampled = OutboxFifoWorker::sample_lag_metrics(&worker_client, &worker_sink, 200)
        .await
        .expect("pgaaf_outbox_worker must read runtime.outbox_lag_snapshot");
    assert!(sampled >= 1, "expected at least 1 pending outbox row sampled");
    let dispatched = OutboxFifoWorker::run_once(&worker_client, 16, 30_000)
        .await
        .expect("pgaaf_outbox_worker run_once");
    assert!(
        dispatched
            .iter()
            .any(|item| item.enqueue_lag_secs.is_some()),
        "expected dispatched outbox intent to include real enqueue_lag_secs from runtime.outbox_claimed_ages"
    );
    drop(worker_client);

    // 6. Cleanly shut down gateway (including admin /metrics listener) and drop ephemeral DB.
    gw.shutdown();
    idp.shutdown();
    collector.shutdown();
    drop(admin);

    let _ = admin_root
        .execute(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = $1",
            &[&db_name],
        )
        .await;
    let _ = admin_root
        .batch_execute(&format!("DROP DATABASE IF EXISTS {db_name};"))
        .await;
}
