#![forbid(unsafe_code)]

use crate::health::{HealthListenerHandle, parse_health_bind, run_healthcheck, start_health_listener};
use crate::{
    DEFAULT_READINESS_CACHE_TTL, DomainRegistry, GatewayConfig, GatewayServer, ReadinessProbe,
    parse_metrics_bind, start_metrics_listener,
};
use pgaaf_decision_ledgerdesk::CreateWorkItem;
use pgaaf_decision_ledgerdesk::generated::{FORMA_IR_SHA256, FORMA_SCHEMA_NAME};
use pgaaf_strata::{
    OtlpTracer, OutboxFifoWorker, OutboxState, PoolBudgetConfig, TelemetrySink, parse_dsn_list,
};
use std::env;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Dispatches `pgaaf-gateway` / `pgaaf-bin-gateway` CLI modes (`serve`, `worker`, `healthcheck`, verify).
pub async fn run_gateway_cli() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("healthcheck") => run_healthcheck(&args[1..]).await,
        Some("worker") => run_worker(&args).await,
        Some("serve") => run_serve().await,
        Some("--version") | Some("-V") => {
            println!("pgaaf-gateway {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => run_verify_schema(&args).await,
    }
}

async fn start_optional_worker_health(
    health_bind: Option<SocketAddr>,
    ready: Arc<AtomicBool>,
) -> Result<Option<HealthListenerHandle>, String> {
    let Some(bind_addr) = health_bind else {
        return Ok(None);
    };
    let probe: ReadinessProbe = Arc::new(move || {
        let is_ready = ready.load(Ordering::Acquire);
        Box::pin(async move { is_ready })
    });
    start_health_listener(
        bind_addr,
        "pgaaf-outbox-worker",
        probe,
        DEFAULT_READINESS_CACHE_TTL,
    )
    .await
    .map(Some)
}

async fn shutdown_worker_listeners(
    metrics_handle: Option<crate::MetricsListenerHandle>,
    health_handle: Option<HealthListenerHandle>,
) {
    if let Some(handle) = metrics_handle {
        handle.shutdown_and_wait().await;
    }
    if let Some(handle) = health_handle {
        handle.shutdown_and_wait().await;
    }
}

async fn run_worker(args: &[String]) -> ExitCode {
    let metrics_bind = match parse_metrics_bind(env::var("PGAAF_METRICS_BIND").ok().as_deref()) {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("pgaaf-bin-gateway worker config error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let health_bind = match parse_health_bind(env::var("PGAAF_HEALTH_BIND").ok().as_deref()) {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("pgaaf-bin-gateway worker health config error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let dsn = env::var("PGAAF_WORKER_DSN")
        .or_else(|_| env::var("PGAAF_PRIMARY_DSN"))
        .unwrap_or_default();
    if dsn.is_empty() {
        eprintln!("pgaaf-bin-gateway worker requires PGAAF_WORKER_DSN");
        return ExitCode::FAILURE;
    }
    let ready = Arc::new(AtomicBool::new(false));
    let health_handle = match start_optional_worker_health(health_bind, Arc::clone(&ready)).await {
        Ok(h) => h,
        Err(err) => {
            eprintln!("worker health listener failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let client = match pgaaf_strata::connect_checked(&dsn).await {
        Ok(c) => c,
        Err(err) => {
            eprintln!("worker connect failed: {err}");
            shutdown_worker_listeners(None, health_handle).await;
            return ExitCode::FAILURE;
        }
    };
    ready.store(true, Ordering::Release);
    let telemetry_sink = Arc::new(TelemetrySink::with_allowed_app_dbs(
        DomainRegistry::default_registry()
            .modules()
            .iter()
            .map(|m| m.schema_name()),
    ));
    let otlp_tracer = match OtlpTracer::from_env("pgaaf-outbox-worker", Arc::clone(&telemetry_sink))
    {
        Ok(t) => t,
        Err(err) => {
            eprintln!("worker OTLP init failed: {err}");
            shutdown_worker_listeners(None, health_handle).await;
            return ExitCode::FAILURE;
        }
    };
    let metrics_handle = if let Some(bind_addr) = metrics_bind {
        match start_metrics_listener(bind_addr, Arc::clone(&telemetry_sink)).await {
            Ok(handle) => Some(handle),
            Err(err) => {
                eprintln!("worker metrics listener failed: {err}");
                otlp_tracer.shutdown();
                shutdown_worker_listeners(None, health_handle).await;
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    let once = args.iter().any(|a| a == "--once");
    loop {
        if let Some(code) =
            run_worker_cycle(&client, &telemetry_sink, &otlp_tracer, &ready, once).await
        {
            shutdown_worker_listeners(metrics_handle, health_handle).await;
            return code;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn run_worker_cycle(
    client: &pgaaf_strata::tokio_postgres::Client,
    telemetry_sink: &TelemetrySink,
    otlp_tracer: &OtlpTracer,
    ready: &AtomicBool,
    once: bool,
) -> Option<ExitCode> {
    let mut span = otlp_tracer.start_span(
        "gateway.outbox.dispatch",
        None,
        &[("pgaaf.operation", "outbox_dispatch".to_string())],
    );
    let _ = OutboxFifoWorker::sample_lag_metrics(client, telemetry_sink, 200).await;
    match OutboxFifoWorker::run_once(client, 32, 30_000).await {
        Ok(items) => {
            ready.store(true, Ordering::Release);
            record_dispatched_lag(telemetry_sink, &items);
            span.set_attribute("pgaaf.outbox.dispatched", items.len().to_string());
            drop(span);
            if !items.is_empty() {
                println!("pgaaf-outbox-worker dispatched {} intent(s)", items.len());
            }
            if once {
                otlp_tracer.flush(Duration::from_secs(2)).await;
                otlp_tracer.shutdown();
                return Some(ExitCode::SUCCESS);
            }
        }
        Err(err) => {
            ready.store(false, Ordering::Release);
            span.set_status_error("outbox dispatch error");
            drop(span);
            eprintln!("worker cycle error: {err}");
            if once {
                otlp_tracer.flush(Duration::from_secs(2)).await;
                otlp_tracer.shutdown();
                return Some(ExitCode::FAILURE);
            }
        }
    }
    None
}

fn record_dispatched_lag(
    telemetry_sink: &TelemetrySink,
    items: &[pgaaf_strata::DispatchedIntent],
) {
    for item in items {
        if let Some(lag_secs) = item.enqueue_lag_secs {
            OutboxFifoWorker::record_lag_sample(
                telemetry_sink,
                &item.intent_type,
                &item.aggregate_key,
                OutboxState::InFlight,
                lag_secs,
            );
        }
    }
}

async fn run_serve() -> ExitCode {
    let bind_addr: SocketAddr = env::var("PGAAF_BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8080".to_string())
        .parse()
        .unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], 8080)));
    let primary_dsns = parse_dsn_list(
        env::var("PGAAF_PRIMARY_DSNS").ok().as_deref(),
        env::var("PGAAF_PRIMARY_DSN").ok().as_deref(),
    );
    if primary_dsns.is_empty() {
        eprintln!("pgaaf-bin-gateway serve requires PGAAF_PRIMARY_DSN or PGAAF_PRIMARY_DSNS");
        return ExitCode::FAILURE;
    }
    let standby_dsns = parse_dsn_list(
        env::var("PGAAF_STANDBY_DSNS").ok().as_deref(),
        env::var("PGAAF_STANDBY_DSN").ok().as_deref(),
    );
    let pool_budget = match PoolBudgetConfig::from_env() {
        Ok(b) => b,
        Err(err) => {
            eprintln!("pgaaf-bin-gateway serve pool config error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let metrics_bind = match parse_metrics_bind(env::var("PGAAF_METRICS_BIND").ok().as_deref()) {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("pgaaf-bin-gateway serve config error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let primary_dsn = primary_dsns[0].clone();
    let standby_dsn = standby_dsns.first().cloned();
    let cfg = GatewayConfig {
        bind_addr,
        primary_dsn,
        primary_dsns,
        standby_dsn,
        standby_dsns,
        jwks_url: env::var("PGAAF_JWKS_URL").unwrap_or_default(),
        oauth_issuer: env::var("PGAAF_OAUTH_ISSUER").unwrap_or_default(),
        oauth_audience: env::var("PGAAF_OAUTH_AUDIENCE")
            .unwrap_or_else(|_| "pgaaf-gateway".to_string()),
        pool_size: pool_budget.per_node_cap(),
        max_standby_waiters: pool_budget.standby_waiters_cap(),
        standby_timeout_ms: pool_budget.wait_for_lsn_timeout_ms,
        pool_budget: Some(pool_budget),
        metrics_bind,
        telemetry_sink: None,
        otlp_endpoint: None,
    };
    match GatewayServer::start(cfg).await {
        Ok(handle) => {
            println!(
                "pgaaf-bin-gateway listening on {} (schema={FORMA_SCHEMA_NAME} ir_sha256={FORMA_IR_SHA256})",
                handle.addr
            );
            std::future::pending::<()>().await;
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("pgaaf-bin-gateway serve failed: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_verify_schema(args: &[String]) -> ExitCode {
    let verify_dsn = args
        .windows(2)
        .find(|w| w[0] == "--verify-schema")
        .map(|w| w[1].clone())
        .or_else(|| env::var("PGAAF_VERIFY_SCHEMA_DSN").ok());

    if let Some(dsn) = verify_dsn {
        match verify_startup_schema(&dsn).await {
            Ok(()) => {
                println!(
                    "pgaaf-bin-gateway schema handshake ok: schema={FORMA_SCHEMA_NAME} ir_sha256={FORMA_IR_SHA256}"
                );
            }
            Err(err) => {
                eprintln!("pgaaf-bin-gateway startup failed (fail-closed): {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    let surfaces = [
        pgaaf_surface_http::surface_id(),
        pgaaf_surface_mcp::surface_id(),
        pgaaf_surface_web::surface_id(),
        pgaaf_surface_a2ui::surface_id(),
        pgaaf_surface_rex::surface_id(),
    ];
    let _pool_cfg = pgaaf_strata::clean_pool_config(16);
    let _handler = std::any::type_name::<CreateWorkItem>();
    println!(
        "pgaaf-bin-gateway ready: schema={FORMA_SCHEMA_NAME} ir_sha256={FORMA_IR_SHA256} surfaces={surfaces:?}"
    );
    ExitCode::SUCCESS
}

async fn verify_startup_schema(dsn: &str) -> Result<(), String> {
    let client = pgaaf_strata::connect_checked(dsn).await?;
    pgaaf_strata::verify_schema_hash(&client, FORMA_SCHEMA_NAME, FORMA_IR_SHA256)
        .await
        .map_err(|e| e.to_string())?;
    let present_rows = client
        .query("SELECT DISTINCT schema_name FROM runtime.schema_migrations", &[])
        .await
        .map_err(|e| format!("query runtime.schema_migrations: {e}"))?;
    let present: std::collections::BTreeSet<String> =
        present_rows.into_iter().map(|r| r.get(0)).collect();
    let registry = DomainRegistry::default_registry();
    for module in registry.modules() {
        let schema = module.schema_name();
        if schema == FORMA_SCHEMA_NAME || !present.contains(schema) {
            continue;
        }
        pgaaf_strata::verify_schema_hash(&client, schema, module.forma_ir_sha256())
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_strata::DispatchedIntent;
    use serde_json::json;

    #[test]
    fn record_dispatched_lag_skips_missing_enqueue_lag_and_records_genuine_samples() {
        let sink = TelemetrySink::with_allowed_app_dbs(["desk"]);
        let items = vec![
            DispatchedIntent {
                outbox_seq: 1,
                aggregate_key: "agg-1".to_string(),
                intent_type: "desk".to_string(),
                payload_json: json!({}),
                enqueue_lag_secs: None,
            },
            DispatchedIntent {
                outbox_seq: 2,
                aggregate_key: "agg-2".to_string(),
                intent_type: "desk".to_string(),
                payload_json: json!({}),
                enqueue_lag_secs: Some(2.5),
            },
        ];

        record_dispatched_lag(&sink, &items);

        let prom = sink.render_prometheus();
        assert!(
            prom.contains("pgaaf_outbox_lag_seconds_count{app_db=\"desk\",state=\"in_flight\"} 1\n"),
            "expected exactly 1 genuine lag sample (not 2), got:\n{prom}"
        );
        assert!(
            prom.contains("pgaaf_outbox_lag_seconds_sum{app_db=\"desk\",state=\"in_flight\"} 2.5\n"),
            "expected lag sum 2.5, got:\n{prom}"
        );
    }

    #[tokio::test]
    async fn worker_metrics_listener_serves_outbox_lag_and_shuts_down_cleanly() {
        let sink = Arc::new(TelemetrySink::with_allowed_app_dbs(["desk"]));
        let items = vec![DispatchedIntent {
            outbox_seq: 7,
            aggregate_key: "desk.work_item:abc".to_string(),
            intent_type: "ledgerdesk.work_item.created".to_string(),
            payload_json: json!({}),
            enqueue_lag_secs: Some(1.75),
        }];
        record_dispatched_lag(&sink, &items);

        let handle = start_metrics_listener(SocketAddr::from(([127, 0, 0, 1], 0)), Arc::clone(&sink))
            .await
            .expect("bind worker metrics listener");
        let addr = handle.addr;

        let resp = reqwest::Client::new()
            .get(format!("http://{addr}/metrics"))
            .send()
            .await
            .expect("GET worker /metrics");
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let body = resp.text().await.expect("worker metrics body");
        assert!(
            body.contains("pgaaf_outbox_lag_seconds_count{app_db=\"desk\",state=\"in_flight\"} 1\n"),
            "expected worker in_flight lag count, got:\n{body}"
        );
        assert!(
            body.contains("pgaaf_outbox_lag_seconds_sum{app_db=\"desk\",state=\"in_flight\"} 1.75\n"),
            "expected worker in_flight lag sum, got:\n{body}"
        );

        handle.shutdown_and_wait().await;
    }
}
