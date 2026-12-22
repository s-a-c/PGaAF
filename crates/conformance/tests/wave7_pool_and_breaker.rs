#![forbid(unsafe_code)]

use pgaaf_bin_gateway::{GatewayConfig, GatewayServer};
use pgaaf_conformance::harness::{MockIdp, connect, dsn_for_db, dsn_for_role, sql_dir};
use pgaaf_conformance::{
    gateway_password, operator_password, primary_dsn, standby_dsn, worker_password,
};
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_decision_ledgerdesk::generated::{FORMA_IR_SHA256, FORMA_SCHEMA_NAME};
use pgaaf_foundation::{GatewayHttpClient, MCP_SESSION_ID_HEADER};
use pgaaf_strata::{
    CausalReadRouter, PgWire, PolicyEpochCoordinator, PoolBudgetConfig, SchemaTypeEpochHandle,
    TelemetrySink,
};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

async fn setup_ephemeral_desk_db(prefix: &str) -> String {
    let simple = Uuid::now_v7().simple().to_string();
    let suffix = &simple[simple.len() - 12..];
    let db_name = format!("{prefix}_{suffix}");

    let admin_root = connect(&primary_dsn()).await;
    admin_root
        .batch_execute(&format!("CREATE DATABASE {db_name};"))
        .await
        .expect("create ephemeral db");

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
        .expect("set role passwords");
    admin.batch_execute(&s1).await.expect("01");
    admin.batch_execute(&s2).await.expect("02");
    admin.batch_execute(&s3).await.expect("03");

    let desk_sha = PgWire(Sha256Digest::from_hex(FORMA_IR_SHA256).expect("desk sha"));
    admin
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
             VALUES ($1, $2, '3.2')",
            &[&desk_sha, &FORMA_SCHEMA_NAME],
        )
        .await
        .expect("seed desk migration");

    db_name
}

#[tokio::test]
async fn live_pg19_bounded_manager_cross_pool_eviction_ttl_sweep_and_notify_queue_poller() {
    let db_name = setup_ephemeral_desk_db("w7_pool").await;
    let gw_primary = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), &db_name);
    let gw_standby = dsn_for_role(&standby_dsn(), "pgaaf_gateway_role", &gateway_password(), &db_name);

    let sink = Arc::new(TelemetrySink::new());
    let budget = PoolBudgetConfig {
        global_max: 2,
        primary_floor: 1,
        acquire_timeout_ms: 400,
        idle_ttl_secs: 1,
        max_lifetime_secs: 60,
        sweeper_interval_secs: 1,
        wait_for_lsn_timeout_ms: 250,
        fallback_burst: 2,
        fallback_refill_per_sec: 0.0,
        reprobe_interval_secs: 5,
    };

    let epoch_handle = SchemaTypeEpochHandle::new();
    let router = CausalReadRouter::with_config(
        std::slice::from_ref(&gw_primary),
        std::slice::from_ref(&gw_standby),
        budget,
        epoch_handle.clone(),
        Arc::clone(&sink),
    )
    .expect("build CausalReadRouter");

    // 1. Acquire 1 standby connection (uses 1 of 2 global permits, 1 of 1 standby permits)
    //    and 1 primary connection (uses 2 of 2 global permits).
    let (s_conn, s_route) = router
        .acquire_read_connection_checked(None)
        .await
        .expect("standby default read");
    assert_eq!(s_route, "standby_default");
    let p1 = router.primary_checked().await.expect("primary conn 1");
    assert_eq!(router.coordinator().global_available_permits(), 0);

    // 2. Return standby connection so it sits idle in standby_pool (still holding its global permit).
    drop(s_conn);
    assert_eq!(router.coordinator().global_available_permits(), 0);

    // 3. Acquire a 2nd primary connection while p1 is still held:
    //    global_sem is 0, so BoundedManager must evict the idle standby connection via single-flight LRU!
    let p2 = router
        .primary_checked()
        .await
        .expect("cross-pool LRU eviction should unblock 2nd primary connection");
    let row = p2.query_one("SELECT 1::int4", &[]).await.expect("select 1");
    assert_eq!(row.get::<_, i32>(0), 1);

    let prom_after_evict = sink.render_prometheus();
    assert!(
        prom_after_evict
            .contains("pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"evicted_retry\"} 1"),
        "expected primary evicted_retry metric, got:\n{prom_after_evict}"
    );

    // 4. Release both primary connections and let the 1s Pool::retain sweeper reclaim permits.
    drop(p1);
    drop(p2);
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert_eq!(
        router.coordinator().global_available_permits(),
        2,
        "1s idle TTL sweeper must evict idle connections and release global semaphore permits"
    );

    // 5. Verify PolicyEpochCoordinator polls pg_notification_queue_usage() into TelemetrySink.
    let _coordinator = PolicyEpochCoordinator::start_with_telemetry(
        &gw_primary,
        epoch_handle,
        Arc::clone(&sink),
        Duration::from_millis(200),
    )
    .await
    .expect("start PolicyEpochCoordinator with telemetry");
    tokio::time::sleep(Duration::from_millis(300)).await;

    let prom_after_poll = sink.render_prometheus();
    assert!(
        prom_after_poll.contains("pgaaf_notify_queue_usage_ratio{cluster=\"primary\"} "),
        "expected notify queue gauge in Prometheus output:\n{prom_after_poll}"
    );
}

#[tokio::test]
async fn live_pg19_gateway_sheds_503_retry_after_1_across_surfaces_and_increments_metrics() {
    let db_name = setup_ephemeral_desk_db("w7_503").await;
    let gw_primary = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), &db_name);
    let gw_standby = dsn_for_role(&standby_dsn(), "pgaaf_gateway_role", &gateway_password(), &db_name);
    let idp = MockIdp::start_with_seed([0x88; 32], "w7-503-kid").await;

    let budget = PoolBudgetConfig {
        global_max: 2,
        primary_floor: 1,
        acquire_timeout_ms: 150,
        idle_ttl_secs: 60,
        max_lifetime_secs: 1800,
        sweeper_interval_secs: 15,
        wait_for_lsn_timeout_ms: 250,
        fallback_burst: 0,
        fallback_refill_per_sec: 0.0,
        reprobe_interval_secs: 5,
    };

    let gw = GatewayServer::start(GatewayConfig {
        bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
        primary_dsn: gw_primary.clone(),
        primary_dsns: vec![gw_primary],
        standby_dsn: Some(gw_standby.clone()),
        standby_dsns: vec![gw_standby],
        jwks_url: idp.jwks_url.clone(),
        oauth_issuer: idp.issuer.clone(),
        oauth_audience: "pgaaf-gateway".to_string(),
        pool_size: 2,
        max_standby_waiters: 1,
        standby_timeout_ms: 250,
        pool_budget: Some(budget),
        metrics_bind: Some(SocketAddr::from(([127, 0, 0, 1], 0))),
        telemetry_sink: None,
        otlp_endpoint: None,
    })
    .await
    .expect("start GatewayServer with tight pool budget");

    let metrics_addr = gw.metrics_addr.expect("metrics listener bound");
    let token = idp.mint_jwt(
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        &["desk_operator"],
        1,
    );
    let http = reqwest::Client::new();

    // Hold all global permits (1 primary + 1 standby) so every surface request hits 503 Retry-After: 1.
    let held_primary = gw.router.primary_checked().await.expect("hold primary permit");
    let (held_standby, _) = gw
        .router
        .acquire_read_connection_checked(None)
        .await
        .expect("hold standby permit");
    assert_eq!(gw.router.coordinator().global_available_permits(), 0);

    // 1. HTTP surface (/v3/queries/desk.list_work_items) -> 503 + Retry-After: 1
    let http_resp = http
        .get(format!("{}/v3/queries/desk.list_work_items", gw.public_base_url))
        .bearer_auth(&token)
        .send()
        .await
        .expect("HTTP query under saturation");
    assert_eq!(http_resp.status(), 503);
    assert_eq!(
        http_resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("1")
    );
    let http_problem: Value = http_resp.json().await.expect("RFC 9457 problem JSON");
    assert_eq!(http_problem["status"], 503);
    assert_eq!(http_problem["retryable"], true);
    assert_eq!(http_problem["type"], "urn:pgaaf:error:service_unavailable");

    // 2. GatewayHttpClient preserves 503 + retryable + retry_after_secs: Some(1)
    let gw_client = GatewayHttpClient::new("cli", &gw.public_base_url, Some(token.clone()));
    let client_err = gw_client
        .discover()
        .await
        .expect_err("GatewayHttpClient discover must return 503 HttpError");
    assert!(client_err.is_service_unavailable());
    assert!(client_err.retryable);
    assert_eq!(client_err.retry_after_secs, Some(1));

    // 3. Web surface (/web) -> 503 + Retry-After: 1
    let web_resp = http
        .get(format!("{}/web", gw.public_base_url))
        .bearer_auth(&token)
        .send()
        .await
        .expect("Web request under saturation");
    assert_eq!(web_resp.status(), 503);
    assert_eq!(
        web_resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("1")
    );

    // 4. A2UI surface (/v3/a2ui/stream) -> 503 + Retry-After: 1
    let a2ui_resp = http
        .get(format!("{}/v3/a2ui/stream", gw.public_base_url))
        .bearer_auth(&token)
        .send()
        .await
        .expect("A2UI request under saturation");
    assert_eq!(a2ui_resp.status(), 503);
    assert_eq!(
        a2ui_resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("1")
    );

    // 5. MCP surface (/v3/mcp initialize + tools/list) -> 503 + Retry-After: 1
    let mcp_init = http
        .post(format!("{}/v3/mcp", gw.public_base_url))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2026-07-28",
                "clientInfo": { "name": "w7-test", "version": "1.0" }
            }
        }))
        .send()
        .await
        .expect("MCP initialize");
    assert_eq!(mcp_init.status(), 200);
    let session_id = mcp_init
        .headers()
        .get(MCP_SESSION_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .expect("MCP session header")
        .to_string();

    let mcp_tools = http
        .post(format!("{}/v3/mcp", gw.public_base_url))
        .bearer_auth(&token)
        .header(MCP_SESSION_ID_HEADER, &session_id)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }))
        .send()
        .await
        .expect("MCP tools/list under saturation");
    assert_eq!(mcp_tools.status(), 503);
    assert_eq!(
        mcp_tools
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("1")
    );

    // 6. Release permits and verify /metrics recorded timeout + fallback_503 counters AND requests recover!
    drop(held_primary);
    drop(held_standby);

    let recovered = http
        .get(format!("{}/v3/queries/desk.list_work_items", gw.public_base_url))
        .bearer_auth(&token)
        .send()
        .await
        .expect("HTTP query after recovery");
    assert_eq!(recovered.status(), 200);

    let metrics_body = http
        .get(format!("http://{metrics_addr}/metrics"))
        .send()
        .await
        .expect("GET /metrics")
        .text()
        .await
        .expect("metrics text");
    assert!(
        metrics_body.contains("pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"timeout\"}")
            && !metrics_body
                .contains("pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"timeout\"} 0\n"),
        "expected primary pool timeout > 0 in /metrics:\n{metrics_body}"
    );
    assert!(
        metrics_body.contains("pgaaf_wait_for_lsn_outcome_total{outcome=\"fallback_503\",role=\"standby\"}")
            && !metrics_body.contains(
                "pgaaf_wait_for_lsn_outcome_total{outcome=\"fallback_503\",role=\"standby\"} 0\n"
            ),
        "expected fallback_503 counter > 0 in /metrics:\n{metrics_body}"
    );
    assert!(
        metrics_body.contains("pgaaf_notify_queue_usage_ratio{cluster=\"primary\"} "),
        "expected notify queue ratio gauge in /metrics:\n{metrics_body}"
    );

    gw.shutdown();
    idp.shutdown();
}
