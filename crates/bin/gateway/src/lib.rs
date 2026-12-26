#![forbid(unsafe_code)]

pub mod auth;
pub mod backend;
pub mod registry;

pub use registry::{DomainModule, DomainRegistry};

use auth::Ed25519JwksAuthenticator;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use backend::PgGatewayBackend;
use pgaaf_core_axioms::PrincipalId;
use pgaaf_decision_ledgerdesk::generated::FORMA_SCHEMA_NAME;
use pgaaf_foundation::{BearerTokenVerifier, MCP_SESSION_ID_HEADER, SurfaceBackend};
use pgaaf_strata::{
    CausalReadRouter, DEFAULT_NOTIFY_QUEUE_POLL_INTERVAL, KekRing, MasterKek, OtlpTracer,
    OutboxFifoWorker, PROMETHEUS_CONTENT_TYPE, PolicyEpochCoordinator, PoolBudgetConfig,
    SchemaHashError, SchemaTypeEpochHandle, TelemetrySink, connect_checked, parse_dsn_list,
    verify_schema_hash,
};
use pgaaf_surface_a2ui::{A2uiSurfaceState, build_a2ui_router};
use pgaaf_surface_http::{
    HttpSurfaceState, RequestAuthenticator, build_http_router, problem_response,
};
use pgaaf_surface_mcp::McpServer;
use pgaaf_surface_web::{WebSurfaceState, build_web_router};
use serde_json::Value;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, oneshot, watch};

/// Default loopback bind address for admin `/metrics` when `PGAAF_METRICS_BIND=default`.
pub const DEFAULT_METRICS_BIND_ADDR: &str = "127.0.0.1:9090";

/// Default cache TTL for unauthenticated `GET /readyz` probes to protect the primary pool.
pub const DEFAULT_READINESS_CACHE_TTL: Duration = Duration::from_secs(1);
const READINESS_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Boxed async readiness probe callback returning `true` when the gateway can serve traffic.
pub type ReadinessProbe =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

#[derive(Clone)]
struct HealthRouteState {
    probe: ReadinessProbe,
    cache_ttl: Duration,
    cached: Arc<Mutex<Option<(Instant, bool)>>>,
}

/// Builds the unauthenticated `/healthz` (liveness) and `/readyz` (cached readiness) router (`S-1116`).
pub fn build_health_router(probe: ReadinessProbe, cache_ttl: Duration) -> Router {
    let state = HealthRouteState {
        probe,
        cache_ttl,
        cached: Arc::new(Mutex::new(None)),
    };
    Router::new()
        .route("/healthz", get(handle_healthz))
        .route("/readyz", get(handle_readyz))
        .with_state(state)
}

fn health_json_response(status: StatusCode, body: Value) -> Response {
    let mut resp = (status, Json(body)).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

async fn handle_healthz() -> Response {
    health_json_response(
        StatusCode::OK,
        serde_json::json!({
            "status": "ok",
            "service": "pgaaf-gateway",
        }),
    )
}

async fn handle_readyz(State(state): State<HealthRouteState>) -> Response {
    let mut guard = state.cached.lock().await;
    let ready = match *guard {
        Some((ts, prev)) if !state.cache_ttl.is_zero() && ts.elapsed() < state.cache_ttl => prev,
        _ => {
            let fresh = (state.probe)().await;
            *guard = Some((Instant::now(), fresh));
            fresh
        }
    };
    drop(guard);
    if ready {
        health_json_response(
            StatusCode::OK,
            serde_json::json!({
                "status": "ready",
                "service": "pgaaf-gateway",
            }),
        )
    } else {
        health_json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            serde_json::json!({
                "status": "unavailable",
                "service": "pgaaf-gateway",
            }),
        )
    }
}

/// Parses `PGAAF_METRICS_BIND`:
/// - `None` or empty => disabled (`Ok(None)`)
/// - `"default"` => `127.0.0.1:9090`
/// - explicit `SocketAddr` (e.g. `127.0.0.1:0`, `127.0.0.1:9090`) => `Ok(Some(addr))`
/// - malformed => fail closed (`Err`)
pub fn parse_metrics_bind(raw: Option<&str>) -> Result<Option<SocketAddr>, String> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if val.eq_ignore_ascii_case("default") {
        let addr: SocketAddr = DEFAULT_METRICS_BIND_ADDR
            .parse()
            .map_err(|e| format!("invalid default metrics bind address: {e}"))?;
        return Ok(Some(addr));
    }
    val.parse::<SocketAddr>()
        .map(Some)
        .map_err(|e| format!("invalid PGAAF_METRICS_BIND '{val}': {e}"))
}

/// Builds the dedicated admin Prometheus `/metrics` Axum router (`ADR-059`).
pub fn build_metrics_router(telemetry_sink: Arc<TelemetrySink>) -> Router {
    Router::new()
        .route("/metrics", get(handle_admin_metrics))
        .with_state(telemetry_sink)
}

/// Handle to a running admin Prometheus `/metrics` listener (`ADR-059`).
pub struct MetricsListenerHandle {
    pub addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl MetricsListenerHandle {
    pub fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }

    pub async fn shutdown_and_wait(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for MetricsListenerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Starts the dedicated admin Prometheus `/metrics` listener (`ADR-059`) for gateway or worker mode.
pub async fn start_metrics_listener(
    bind_addr: SocketAddr,
    telemetry_sink: Arc<TelemetrySink>,
) -> Result<MetricsListenerHandle, String> {
    let listener = TcpListener::bind(bind_addr)
        .await
        .map_err(|e| format!("failed to bind admin metrics listener on {bind_addr}: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("failed to inspect metrics local addr: {e}"))?;
    let app = build_metrics_router(telemetry_sink);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
    });
    Ok(MetricsListenerHandle {
        addr,
        shutdown_tx: Some(shutdown_tx),
        task: Some(task),
    })
}

async fn handle_admin_metrics(State(sink): State<Arc<TelemetrySink>>) -> Response {
    let body = sink.render_prometheus();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, PROMETHEUS_CONTENT_TYPE)],
        body,
    )
        .into_response()
}

#[derive(Debug, Clone)]
pub struct GatewayConfig {
    pub bind_addr: SocketAddr,
    pub primary_dsn: String,
    pub primary_dsns: Vec<String>,
    pub standby_dsn: Option<String>,
    pub standby_dsns: Vec<String>,
    pub jwks_url: String,
    pub oauth_issuer: String,
    pub oauth_audience: String,
    pub pool_size: usize,
    pub max_standby_waiters: usize,
    pub standby_timeout_ms: u32,
    pub pool_budget: Option<PoolBudgetConfig>,
    pub metrics_bind: Option<SocketAddr>,
    pub telemetry_sink: Option<Arc<TelemetrySink>>,
    pub otlp_endpoint: Option<String>,
}

impl GatewayConfig {
    /// Resolves ordered primary failover candidate DSNs, preferring `primary_dsns` and
    /// falling back to `primary_dsn`.
    pub fn resolved_primary_dsns(&self) -> Vec<String> {
        if !self.primary_dsns.is_empty() {
            return self.primary_dsns.clone();
        }
        parse_dsn_list(None, Some(&self.primary_dsn))
    }

    /// Resolves ordered standby ring DSNs, preferring `standby_dsns` and falling back to
    /// `standby_dsn`.
    pub fn resolved_standby_dsns(&self) -> Vec<String> {
        if !self.standby_dsns.is_empty() {
            return self.standby_dsns.clone();
        }
        parse_dsn_list(None, self.standby_dsn.as_deref())
    }

    /// Resolves the pod-wide [`PoolBudgetConfig`], using `pool_budget` when explicitly provided
    /// or deriving compatible defaults from `pool_size` and `standby_timeout_ms`.
    pub fn resolved_pool_budget(&self) -> PoolBudgetConfig {
        if let Some(budget) = &self.pool_budget {
            return budget.clone();
        }
        let has_standby = !self.resolved_standby_dsns().is_empty();
        let global_max = if has_standby {
            (self.pool_size * 2).max(2)
        } else {
            self.pool_size.max(1)
        };
        PoolBudgetConfig {
            global_max,
            primary_floor: self.pool_size.min(global_max).max(1),
            wait_for_lsn_timeout_ms: self.standby_timeout_ms.max(1),
            ..PoolBudgetConfig::default()
        }
    }
}

pub struct GatewayHandle {
    pub addr: SocketAddr,
    pub public_base_url: String,
    pub mcp_server: Arc<McpServer>,
    pub router: CausalReadRouter,
    pub metrics_addr: Option<SocketAddr>,
    pub telemetry_sink: Arc<TelemetrySink>,
    pub otlp_tracer: OtlpTracer,
    shutdown_tx: Option<oneshot::Sender<()>>,
    metrics_handle: Option<MetricsListenerHandle>,
    outbox_sampler_shutdown_tx: watch::Sender<bool>,
}

impl GatewayHandle {
    /// Immediately samples real queued outbox ages from `runtime.outbox_lag_snapshot(200)`
    /// into `self.telemetry_sink`.
    pub async fn sample_outbox_lag_now(&self) -> Result<usize, String> {
        let client = self
            .router
            .primary_checked()
            .await
            .map_err(|e| format!("outbox lag sample primary acquire failed: {e}"))?;
        OutboxFifoWorker::sample_lag_metrics(&client, &self.telemetry_sink, 200).await
    }

    pub fn shutdown(mut self) {
        let _ = self.outbox_sampler_shutdown_tx.send_replace(true);
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.metrics_handle.take() {
            handle.shutdown();
        }
        self.otlp_tracer.shutdown();
    }
}

#[derive(Clone)]
struct McpRouteState {
    mcp: Arc<McpServer>,
    authenticator: Arc<dyn RequestAuthenticator>,
    public_base_url: String,
}

async fn verify_runtime_m9_1_compat(
    client: &pgaaf_strata::tokio_postgres::Client,
) -> Result<(), String> {
    let row = client
        .query_one(
            "SELECT \
                 (SELECT count(*) = 3 \
                    FROM pg_catalog.pg_attribute a \
                    JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
                    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                   WHERE n.nspname = 'runtime' \
                     AND c.relname = 'tenant_entitlements' \
                     AND a.attname IN ('max_storage_bytes', 'max_writes_per_minute', 'lifecycle_state') \
                     AND NOT a.attisdropped) AS has_entitlement_cols, \
                 pg_catalog.to_regclass('runtime.tenant_quota_usage') IS NOT NULL AS has_quota_usage, \
                 pg_catalog.to_regclass('runtime.tenant_keys') IS NOT NULL AS has_tenant_keys, \
                 pg_catalog.to_regclass('runtime.tenant_offboarding_receipt') IS NOT NULL AS has_offboard_receipt, \
                 EXISTS (SELECT 1 FROM runtime.error_catalog WHERE sqlstate = 'P0016') AS has_p0016",
            &[],
        )
        .await
        .map_err(|e| format!("failed to verify M9.1 runtime schema compatibility: {e}"))?;

    let has_entitlement_cols: bool = row.get(0);
    let has_quota_usage: bool = row.get(1);
    let has_tenant_keys: bool = row.get(2);
    let has_offboard_receipt: bool = row.get(3);
    let has_p0016: bool = row.get(4);

    if !(has_entitlement_cols
        && has_quota_usage
        && has_tenant_keys
        && has_offboard_receipt
        && has_p0016)
    {
        return Err(format!(
            "incompatible runtime schema for M9.1 gateway (entitlement_cols={has_entitlement_cols}, \
             tenant_quota_usage={has_quota_usage}, tenant_keys={has_tenant_keys}, \
             tenant_offboarding_receipt={has_offboard_receipt}, p0016={has_p0016}); \
             apply sql/kernel/migrations/20261223_m9_1_quotas_keys_offboarding.sql before starting the gateway"
        ));
    }
    Ok(())
}

async fn verify_runtime_m10_compat(
    client: &pgaaf_strata::tokio_postgres::Client,
) -> Result<(), String> {
    let row = client
        .query_one(
            "SELECT \
                 (SELECT count(*) = 4 \
                    FROM pg_catalog.pg_attribute a \
                    JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
                    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                   WHERE n.nspname = 'runtime' \
                     AND c.relname = 'outbox' \
                     AND a.attname IN ('commit_tli', 'commit_lsn', 'contract_id', 'channel') \
                     AND NOT a.attisdropped) AS has_outbox_cols, \
                 pg_catalog.to_regclass('runtime.idx_outbox_sse_backfill') IS NOT NULL AS has_idx_backfill, \
                 pg_catalog.to_regclass('runtime.idx_outbox_delivered_prune') IS NOT NULL AS has_idx_prune, \
                 EXISTS ( \
                     SELECT 1 FROM pg_catalog.pg_proc p \
                      WHERE p.oid = pg_catalog.to_regprocedure('runtime.read_sse_backfill(bigint, integer, text[], integer)') \
                        AND p.prosecdef \
                 ) AS has_read_sse_backfill, \
                 EXISTS ( \
                     SELECT 1 FROM pg_catalog.pg_proc p \
                      WHERE p.oid = pg_catalog.to_regprocedure('runtime.list_tenant_keys_for_rotation(smallint, smallint, uuid, uuid, uuid, integer)') \
                        AND p.prosecdef \
                 ) AS has_list_keys_rotation, \
                 EXISTS ( \
                     SELECT 1 FROM pg_catalog.pg_proc p \
                      WHERE p.oid = pg_catalog.to_regprocedure('runtime.rotate_tenant_key(uuid, uuid, smallint, smallint, bytea, text)') \
                        AND p.prosecdef \
                 ) AS has_rotate_tenant_key, \
                 pg_catalog.has_function_privilege('pgaaf_kernel_exec', 'pg_catalog.pg_control_checkpoint()', 'EXECUTE') AS has_checkpoint_exec, \
                 pg_catalog.has_function_privilege('pgaaf_kernel_exec', 'pg_catalog.pg_current_wal_lsn()', 'EXECUTE') AS has_wal_lsn_exec, \
                 NOT EXISTS ( \
                     SELECT 1 \
                       FROM pg_catalog.pg_proc p \
                       JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
                      WHERE n.nspname IN (SELECT sm.schema_name FROM runtime.schema_migrations sm) \
                        AND p.prosecdef \
                        AND ( \
                            (p.prosrc LIKE '%INSERT INTO runtime.outbox%' AND p.prosrc NOT LIKE '%commit_tli%') \
                            OR (p.prosrc LIKE '%ERRCODE = ''P0009''%' AND p.prosrc NOT LIKE '%DETAIL =%') \
                        ) \
                 ) AS has_m10_domain_routines",
            &[],
        )
        .await
        .map_err(|e| format!("failed to verify M10 runtime schema compatibility: {e}"))?;

    let has_outbox_cols: bool = row.get(0);
    let has_idx_backfill: bool = row.get(1);
    let has_idx_prune: bool = row.get(2);
    let has_read_sse_backfill: bool = row.get(3);
    let has_list_keys_rotation: bool = row.get(4);
    let has_rotate_tenant_key: bool = row.get(5);
    let has_checkpoint_exec: bool = row.get(6);
    let has_wal_lsn_exec: bool = row.get(7);
    let has_m10_domain_routines: bool = row.get(8);

    if !(has_outbox_cols
        && has_idx_backfill
        && has_idx_prune
        && has_read_sse_backfill
        && has_list_keys_rotation
        && has_rotate_tenant_key
        && has_checkpoint_exec
        && has_wal_lsn_exec
        && has_m10_domain_routines)
    {
        return Err(format!(
            "incompatible runtime schema for M10 gateway (outbox_cols={has_outbox_cols}, \
             idx_outbox_sse_backfill={has_idx_backfill}, idx_outbox_delivered_prune={has_idx_prune}, \
             read_sse_backfill={has_read_sse_backfill}, list_tenant_keys_for_rotation={has_list_keys_rotation}, \
             rotate_tenant_key={has_rotate_tenant_key}, pg_control_checkpoint_exec={has_checkpoint_exec}, \
             pg_current_wal_lsn_exec={has_wal_lsn_exec}, m10_domain_routines={has_m10_domain_routines}); \
             apply sql/kernel/migrations/20261223_m10_sse_backfill_and_kek_rotation.sql and refresh \
             installed domain routines via `dba-ops migrate apply ... --allow-upgrade` before starting the gateway"
        ));
    }
    Ok(())
}

pub struct GatewayServer;

impl GatewayServer {
    /// Starts the combined Wave 1–4 HTTP/OpenAPI + MCP 2026-07-28 + Web + A2UI gateway server.
    /// Verifies `"desk"` unconditionally and verifies any other registered `DomainModule` schema
    /// that already has a row in `runtime.schema_migrations` (failing closed on any hash mismatch).
    pub async fn start(cfg: GatewayConfig) -> Result<GatewayHandle, String> {
        Self::start_with_required_schemas(cfg, vec![FORMA_SCHEMA_NAME.to_string()]).await
    }

    /// Starts the gateway server requiring every schema in `required_schemas` to be registered in
    /// `DomainRegistry`, present in `runtime.schema_migrations`, and matching its compiled
    /// `FORMA_IR_SHA256`. Any other registered schema present in `runtime.schema_migrations` is
    /// also verified fail-closed against its compiled `FORMA_IR_SHA256`.
    pub async fn start_with_required_schemas(
        cfg: GatewayConfig,
        required_schemas: Vec<String>,
    ) -> Result<GatewayHandle, String> {
        let kek_ring = KekRing::from_env()
            .map_err(|e| format!("invalid KEK ring configuration: {e}"))?
            .map(Arc::new);
        Self::start_with_required_schemas_and_kek_ring(cfg, required_schemas, kek_ring).await
    }

    /// Starts the gateway server with an explicit optional `MasterKek` for `ADR-067` AEAD
    /// crypto-shredding envelopes (wrapped as a single-key [`KekRing`]).
    pub async fn start_with_required_schemas_and_kek(
        cfg: GatewayConfig,
        required_schemas: Vec<String>,
        master_kek: Option<Arc<MasterKek>>,
    ) -> Result<GatewayHandle, String> {
        let kek_ring = master_kek.map(|k| Arc::new(KekRing::from_single((*k).clone())));
        Self::start_with_required_schemas_and_kek_ring(cfg, required_schemas, kek_ring).await
    }

    /// Starts the gateway server with an explicit optional multi-version [`KekRing`] for
    /// `ADR-067` / `ADR-071` AEAD crypto-shredding and online KEK rotation.
    pub async fn start_with_required_schemas_and_kek_ring(
        cfg: GatewayConfig,
        required_schemas: Vec<String>,
        kek_ring: Option<Arc<KekRing>>,
    ) -> Result<GatewayHandle, String> {
        let registry = Arc::new(DomainRegistry::default_registry());
        for schema in &required_schemas {
            if registry.find_by_schema(schema).is_none() {
                return Err(format!(
                    "required schema '{schema}' is not registered in DomainRegistry"
                ));
            }
        }

        let primary_dsns = cfg.resolved_primary_dsns();
        let standby_dsns = cfg.resolved_standby_dsns();
        if primary_dsns.is_empty() {
            return Err("GatewayConfig requires at least one primary DSN".to_string());
        }
        let pool_budget = cfg.resolved_pool_budget();

        let (active_primary_idx, verify_client) = connect_writable_primary(&primary_dsns).await?;
        for module in registry.modules() {
            let schema = module.schema_name();
            let expected_sha = module.forma_ir_sha256();
            let is_required = required_schemas.iter().any(|s| s == schema);
            match verify_schema_hash(&verify_client, schema, expected_sha).await {
                Ok(()) => {}
                Err(SchemaHashError::MissingMigration { .. }) if !is_required => {}
                Err(err) => return Err(err.to_string()),
            }
        }
        verify_runtime_m9_1_compat(&verify_client).await?;
        verify_runtime_m10_compat(&verify_client).await?;
        let error_catalog = PgGatewayBackend::load_error_catalog(&verify_client).await?;
        drop(verify_client);

        let telemetry_sink = cfg.telemetry_sink.unwrap_or_else(|| {
            Arc::new(TelemetrySink::with_allowed_app_dbs(
                registry.modules().iter().map(|m| m.schema_name()),
            ))
        });
        let epoch_handle = SchemaTypeEpochHandle::new();
        let router = CausalReadRouter::with_config_and_max_waiters(
            &primary_dsns,
            &standby_dsns,
            pool_budget,
            Some(cfg.max_standby_waiters),
            epoch_handle.clone(),
            Arc::clone(&telemetry_sink),
        )?;
        router.set_active_primary_index(active_primary_idx);
        let coordinator = PolicyEpochCoordinator::start_with_candidates(
            &primary_dsns,
            epoch_handle,
            Arc::clone(&telemetry_sink),
            DEFAULT_NOTIFY_QUEUE_POLL_INTERVAL,
        )
        .await?;

        let otlp_tracer = match cfg.otlp_endpoint.as_deref() {
            Some(ep) => {
                OtlpTracer::from_endpoint(Some(ep), "pgaaf-gateway", Arc::clone(&telemetry_sink))?
            }
            None => OtlpTracer::from_env("pgaaf-gateway", Arc::clone(&telemetry_sink))?,
        };

        let backend: Arc<dyn SurfaceBackend> = Arc::new(
            PgGatewayBackend::new_with_telemetry_and_catalog(
                router.clone(),
                coordinator.clone(),
                cfg.oauth_issuer.clone(),
                registry,
                Arc::clone(&telemetry_sink),
                otlp_tracer.clone(),
                error_catalog,
            )
            .with_kek_ring(kek_ring),
        );
        let jwks_auth = Arc::new(Ed25519JwksAuthenticator::new(
            cfg.jwks_url,
            cfg.oauth_issuer,
            cfg.oauth_audience,
            coordinator.clone(),
        ));
        let authenticator: Arc<dyn RequestAuthenticator> = jwks_auth.clone();
        let bearer_verifier: Arc<dyn BearerTokenVerifier> = jwks_auth;

        let mcp_server = Arc::new(McpServer::new(backend.clone()));

        // Wire LISTEN pgaaf_policy_epoch directly into MCP session eviction.
        let mut evict_rx = coordinator.subscribe_policy_evictions();
        let mcp_bg = mcp_server.clone();
        tokio::spawn(async move {
            loop {
                match evict_rx.recv().await {
                    Ok((pid, epoch)) => {
                        let _ = mcp_bg
                            .evict_principal_below_epoch(PrincipalId(pid), epoch)
                            .await;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        let listener = TcpListener::bind(cfg.bind_addr)
            .await
            .map_err(|e| format!("failed to bind gateway listener: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("failed to inspect local addr: {e}"))?;
        let public_base_url = format!("http://{addr}");

        let http_router = build_http_router(HttpSurfaceState {
            backend: backend.clone(),
            authenticator: authenticator.clone(),
            public_base_url: public_base_url.clone(),
        });

        let web_router = build_web_router(WebSurfaceState {
            backend: backend.clone(),
            verifier: bearer_verifier.clone(),
        });

        let a2ui_router = build_a2ui_router(A2uiSurfaceState {
            backend,
            verifier: bearer_verifier,
        });

        let mcp_router = Router::new()
            .route(
                "/v3/mcp",
                post(handle_mcp_post)
                    .get(handle_mcp_get_sse)
                    .delete(handle_mcp_delete),
            )
            .with_state(McpRouteState {
                mcp: mcp_server.clone(),
                authenticator,
                public_base_url: public_base_url.clone(),
            });

        let readiness_router = router.clone();
        let readiness_probe: ReadinessProbe = Arc::new(move || {
            let r = readiness_router.clone();
            Box::pin(async move {
                r.sample_primary_causal_token(READINESS_PROBE_TIMEOUT)
                    .await
                    .is_some()
            })
        });
        let health_router = build_health_router(readiness_probe, DEFAULT_READINESS_CACHE_TTL);

        let app = http_router
            .merge(health_router)
            .merge(mcp_router)
            .merge(web_router)
            .merge(a2ui_router);
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });

        let (metrics_addr, metrics_handle) = if let Some(bind) = cfg.metrics_bind {
            let handle = start_metrics_listener(bind, Arc::clone(&telemetry_sink)).await?;
            let bound_addr = handle.addr;
            (Some(bound_addr), Some(handle))
        } else {
            (None, None)
        };

        let (outbox_sampler_shutdown_tx, mut outbox_sampler_shutdown_rx) = watch::channel(false);
        {
            let sampler_router = router.clone();
            let sampler_sink = Arc::clone(&telemetry_sink);
            tokio::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(10));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    tokio::select! {
                        biased;
                        changed = outbox_sampler_shutdown_rx.changed() => {
                            if changed.is_err() || *outbox_sampler_shutdown_rx.borrow() {
                                break;
                            }
                        }
                        _ = ticker.tick() => {
                            if *outbox_sampler_shutdown_rx.borrow() {
                                break;
                            }
                            if let Ok(client) = sampler_router.primary_checked().await {
                                let _ = OutboxFifoWorker::sample_lag_metrics(
                                    &client,
                                    &sampler_sink,
                                    200,
                                )
                                .await;
                            }
                        }
                    }
                }
            });
        }

        Ok(GatewayHandle {
            addr,
            public_base_url,
            mcp_server,
            router,
            metrics_addr,
            telemetry_sink,
            otlp_tracer,
            shutdown_tx: Some(shutdown_tx),
            metrics_handle,
            outbox_sampler_shutdown_tx,
        })
    }
}

const STARTUP_PRIMARY_CANDIDATE_TIMEOUT: Duration = Duration::from_secs(2);

async fn select_writable_primary_candidate_with_timeout<T, F, Fut>(
    candidates: &[String],
    candidate_timeout: Duration,
    mut probe_fn: F,
) -> Result<(usize, T), String>
where
    F: FnMut(usize, String) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    if candidates.is_empty() {
        return Err("GatewayConfig requires at least one primary DSN".to_string());
    }
    let mut last_err: Option<String> = None;
    for (idx, dsn) in candidates.iter().enumerate() {
        match tokio::time::timeout(candidate_timeout, probe_fn(idx, dsn.clone())).await {
            Ok(Ok(val)) => return Ok((idx, val)),
            Ok(Err(err)) => last_err = Some(err),
            Err(_) => {
                last_err = Some(format!(
                    "primary candidate index {idx} connect/recovery probe timed out after {}ms",
                    candidate_timeout.as_millis()
                ));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| "no writable primary candidate available".to_string()))
}

async fn connect_writable_primary(
    candidates: &[String],
) -> Result<(usize, pgaaf_strata::tokio_postgres::Client), String> {
    select_writable_primary_candidate_with_timeout(
        candidates,
        STARTUP_PRIMARY_CANDIDATE_TIMEOUT,
        |idx, dsn| async move {
            let client = connect_checked(&dsn).await?;
            let in_recovery: bool = client
                .query_one("SELECT pg_catalog.pg_is_in_recovery()", &[])
                .await
                .map_err(|e| format!("primary candidate index {idx} recovery check failed: {e}"))?
                .get(0);
            if in_recovery {
                return Err(format!("primary candidate index {idx} is in recovery"));
            }
            Ok(client)
        },
    )
    .await
}

async fn handle_mcp_post(
    State(state): State<McpRouteState>,
    headers: HeaderMap,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let auth = match state.authenticator.authenticate(&headers).await {
        Ok(a) => a,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    let body = match payload {
        Ok(Json(v)) => v,
        Err(rej) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("Parse error: {rej}") }
                })),
            )
                .into_response();
        }
    };
    let session_id = headers
        .get(MCP_SESSION_ID_HEADER)
        .and_then(|v| v.to_str().ok());

    let result = state.mcp.handle_jsonrpc(&auth, session_id, body).await;
    let status = StatusCode::from_u16(result.http_status).unwrap_or(StatusCode::OK);
    let mut resp = (status, Json(result.response)).into_response();
    if status == StatusCode::SERVICE_UNAVAILABLE {
        resp.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    }
    if let Some(sid) = result.session_id
        && let (Ok(hname), Ok(hval)) = (
            HeaderName::from_bytes(MCP_SESSION_ID_HEADER.as_bytes()),
            HeaderValue::from_str(&sid),
        )
    {
        resp.headers_mut().insert(hname, hval);
    }
    resp
}

async fn handle_mcp_get_sse(State(state): State<McpRouteState>, headers: HeaderMap) -> Response {
    let auth = match state.authenticator.authenticate(&headers).await {
        Ok(a) => a,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    let rx = state.mcp.subscribe_task_notifications();
    let evict_rx = state.mcp.subscribe_policy_evictions();
    let stream = futures_util::stream::unfold(
        (rx, evict_rx, auth),
        |(mut rx, mut evict_rx, auth)| async move {
            loop {
                tokio::select! {
                    evict = evict_rx.recv() => {
                        match evict {
                            Ok((principal_id, min_epoch))
                                if principal_id == auth.principal_id && auth.policy_epoch < min_epoch =>
                            {
                                // Close SSE stream immediately when caller's policy_epoch is revoked.
                                return None;
                            }
                            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
                        }
                    }
                    msg = rx.recv() => {
                        match msg {
                            Ok(notif) if notif.matches_auth(&auth) => {
                                let ev = Event::default()
                                    .event("message")
                                    .data(notif.payload.to_string());
                                return Some((
                                    Ok::<Event, std::convert::Infallible>(ev),
                                    (rx, evict_rx, auth),
                                ));
                            }
                            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
                        }
                    }
                }
            }
        },
    );
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15)))
        .into_response()
}

async fn handle_mcp_delete(State(state): State<McpRouteState>, headers: HeaderMap) -> Response {
    if let Err(err) = state.authenticator.authenticate(&headers).await {
        return problem_response(&err.problem, &state.public_base_url);
    }
    if let Some(sid) = headers
        .get(MCP_SESSION_ID_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        state.mcp.close_session(sid).await;
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_strata::{OutboxState, PoolRole, PoolWaitOutcome, WaitForLsnOutcome};

    #[test]
    fn parse_metrics_bind_handles_unset_default_explicit_and_malformed() {
        assert_eq!(parse_metrics_bind(None).expect("none"), None);
        assert_eq!(parse_metrics_bind(Some("")).expect("empty"), None);
        assert_eq!(parse_metrics_bind(Some("   ")).expect("whitespace"), None);
        assert_eq!(
            parse_metrics_bind(Some("default")).expect("default"),
            Some(SocketAddr::from(([127, 0, 0, 1], 9090)))
        );
        assert_eq!(
            parse_metrics_bind(Some("127.0.0.1:0")).expect("ephemeral"),
            Some(SocketAddr::from(([127, 0, 0, 1], 0)))
        );
        assert!(
            parse_metrics_bind(Some("not-a-socket-addr")).is_err(),
            "malformed PGAAF_METRICS_BIND must fail closed"
        );
    }

    #[tokio::test]
    async fn admin_metrics_listener_serves_prometheus_004_and_shuts_down_cleanly() {
        let sink = Arc::new(TelemetrySink::new());
        sink.record_wait_for_lsn(WaitForLsnOutcome::Success, PoolRole::Standby);
        sink.record_pool_wait_ms(PoolRole::Primary, PoolWaitOutcome::Acquired, 1.5);
        sink.set_notify_queue_usage_ratio(0.125);
        sink.record_outbox_lag("desk", OutboxState::Pending, 0.25);
        sink.inc_otel_spans_dropped(2);

        let handle = start_metrics_listener(SocketAddr::from(([127, 0, 0, 1], 0)), Arc::clone(&sink))
            .await
            .expect("start admin metrics listener");
        let addr = handle.addr;

        let resp = reqwest::Client::new()
            .get(format!("http://{addr}/metrics"))
            .send()
            .await
            .expect("GET /metrics");
        assert_eq!(resp.status(), StatusCode::OK);
        let ct = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert_eq!(ct, PROMETHEUS_CONTENT_TYPE);
        let body = resp.text().await.expect("metrics body");
        assert!(body.contains("pgaaf_wait_for_lsn_outcome_total{outcome=\"success\",role=\"standby\"} 1\n"));
        assert!(body.contains("pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"acquired\"} 1\n"));
        assert!(body.contains("pgaaf_notify_queue_usage_ratio{cluster=\"primary\"} 0.125\n"));
        assert!(body.contains("pgaaf_outbox_lag_seconds_count{app_db=\"desk\",state=\"pending\"} 1\n"));
        assert!(body.contains("pgaaf_otel_spans_dropped_total 2\n"));

        handle.shutdown_and_wait().await;
    }

    #[tokio::test]
    async fn health_router_serves_liveness_readiness_and_caches_within_ttl() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let client = reqwest::Client::new();

        // 1. Zero-TTL router reflects live readiness flips while /healthz stays 200.
        let is_ready = Arc::new(AtomicBool::new(true));
        let ready_flag = Arc::clone(&is_ready);
        let uncached = build_health_router(
            Arc::new(move || {
                let flag = Arc::clone(&ready_flag);
                Box::pin(async move { flag.load(Ordering::SeqCst) })
            }),
            Duration::ZERO,
        );
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("bind health listener");
        let addr = listener.local_addr().expect("health local addr");
        let (tx, rx) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, uncached)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });

        let r_ok = client
            .get(format!("http://{addr}/readyz"))
            .send()
            .await
            .expect("GET /readyz ok");
        assert_eq!(r_ok.status(), StatusCode::OK);
        assert_eq!(
            r_ok.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let r_ok_json: Value = r_ok.json().await.expect("readyz ok json");
        assert_eq!(r_ok_json["status"], "ready");
        assert_eq!(r_ok_json["service"], "pgaaf-gateway");

        is_ready.store(false, Ordering::SeqCst);
        let r_fail = client
            .get(format!("http://{addr}/readyz"))
            .send()
            .await
            .expect("GET /readyz fail");
        assert_eq!(r_fail.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            r_fail
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let r_fail_json: Value = r_fail.json().await.expect("readyz fail json");
        assert_eq!(r_fail_json["status"], "unavailable");
        assert_eq!(r_fail_json["service"], "pgaaf-gateway");

        let live = client
            .get(format!("http://{addr}/healthz"))
            .send()
            .await
            .expect("GET /healthz");
        assert_eq!(live.status(), StatusCode::OK);
        assert_eq!(
            live.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let live_json: Value = live.json().await.expect("healthz json");
        assert_eq!(live_json["status"], "ok");
        assert_eq!(live_json["service"], "pgaaf-gateway");

        let _ = tx.send(());
        let _ = server.await;

        // 2. Cached router coalesces/caches repeated /readyz calls within TTL.
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let cached = build_health_router(
            Arc::new(move || {
                let c = Arc::clone(&calls_ref);
                Box::pin(async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    true
                })
            }),
            Duration::from_secs(60),
        );
        let listener2 = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("bind cached health listener");
        let addr2 = listener2.local_addr().expect("cached health local addr");
        let (tx2, rx2) = oneshot::channel::<()>();
        let server2 = tokio::spawn(async move {
            let _ = axum::serve(listener2, cached)
                .with_graceful_shutdown(async move {
                    let _ = rx2.await;
                })
                .await;
        });

        for _ in 0..3 {
            let resp = client
                .get(format!("http://{addr2}/readyz"))
                .send()
                .await
                .expect("GET cached /readyz");
            assert_eq!(resp.status(), StatusCode::OK);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let _ = tx2.send(());
        let _ = server2.await;
    }

    #[test]
    fn gateway_config_resolves_multi_dsn_lists_and_pool_budget() {
        let cfg = GatewayConfig {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            primary_dsn: "postgres://primary-fallback/db".to_string(),
            primary_dsns: vec![
                "postgres://p1/db".to_string(),
                "postgres://p2/db".to_string(),
            ],
            standby_dsn: Some("postgres://standby-fallback/db".to_string()),
            standby_dsns: vec![
                "postgres://s1/db".to_string(),
                "postgres://s2/db".to_string(),
            ],
            jwks_url: String::new(),
            oauth_issuer: String::new(),
            oauth_audience: "pgaaf-gateway".to_string(),
            pool_size: 8,
            max_standby_waiters: 4,
            standby_timeout_ms: 250,
            pool_budget: Some(PoolBudgetConfig {
                global_max: 10,
                fallback_burst: 3,
                ..PoolBudgetConfig::default()
            }),
            metrics_bind: None,
            telemetry_sink: None,
            otlp_endpoint: None,
        };
        assert_eq!(
            cfg.resolved_primary_dsns(),
            vec!["postgres://p1/db", "postgres://p2/db"]
        );
        assert_eq!(
            cfg.resolved_standby_dsns(),
            vec!["postgres://s1/db", "postgres://s2/db"]
        );
        assert_eq!(cfg.resolved_pool_budget().global_max, 10);
        assert_eq!(cfg.resolved_pool_budget().fallback_burst, 3);
    }

    #[tokio::test]
    async fn select_writable_primary_candidate_skips_unreachable_recovery_and_hanging_nodes() {
        let candidates = vec![
            "postgres://p0/db".to_string(),
            "postgres://p1/db".to_string(),
            "postgres://p2/db".to_string(),
        ];
        let (idx, selected) = select_writable_primary_candidate_with_timeout(
            &candidates,
            Duration::from_millis(50),
            |i, dsn| async move {
                match i {
                    0 => {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        Ok(dsn)
                    }
                    1 => Err("primary candidate index 1 is in recovery".to_string()),
                    _ => Ok(dsn),
                }
            },
        )
        .await
        .expect("should time out hanging candidate 0 and select writable candidate 2");
        assert_eq!(idx, 2);
        assert_eq!(selected, "postgres://p2/db");

        let err = select_writable_primary_candidate_with_timeout::<String, _, _>(
            &candidates,
            Duration::from_millis(50),
            |i, _| async move { Err(format!("candidate {i} unavailable")) },
        )
        .await
        .expect_err("all candidates failing must return last error");
        assert_eq!(err, "candidate 2 unavailable");

        assert!(
            select_writable_primary_candidate_with_timeout::<(), _, _>(
                &[],
                Duration::from_millis(50),
                |_, _| async { Ok(()) }
            )
            .await
            .is_err()
        );
    }
}
