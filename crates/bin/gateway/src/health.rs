#![forbid(unsafe_code)]

use crate::ReadinessProbe;
use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::Value;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, oneshot};

/// Default loopback bind address for worker `/healthz` and `/readyz` when `PGAAF_HEALTH_BIND=default`.
pub const DEFAULT_WORKER_HEALTH_BIND_ADDR: &str = "127.0.0.1:8081";

/// Default URL used by `pgaaf-gateway healthcheck` when `--url` and `PGAAF_HEALTHCHECK_URL` are unset.
pub const DEFAULT_HEALTHCHECK_URL: &str = "http://127.0.0.1:8080/healthz";

/// Default HTTP probe timeout in milliseconds for `pgaaf-gateway healthcheck`.
pub const DEFAULT_HEALTHCHECK_TIMEOUT_MS: u64 = 2_000;

#[derive(Clone)]
struct ServiceHealthState {
    service: &'static str,
    probe: ReadinessProbe,
    cache_ttl: Duration,
    cached: Arc<Mutex<Option<(Instant, bool)>>>,
}

/// Parses an optional socket bind env var:
/// - `None` or empty => disabled (`Ok(None)`)
/// - `"default"` => `default_addr`
/// - explicit `SocketAddr` => `Ok(Some(addr))`
/// - malformed => fail closed (`Err`)
pub fn parse_optional_bind(
    raw: Option<&str>,
    default_addr: &str,
    env_name: &str,
) -> Result<Option<SocketAddr>, String> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if val.eq_ignore_ascii_case("default") {
        let addr: SocketAddr = default_addr
            .parse()
            .map_err(|e| format!("invalid default {env_name} bind address: {e}"))?;
        return Ok(Some(addr));
    }
    val.parse::<SocketAddr>()
        .map(Some)
        .map_err(|e| format!("invalid {env_name} '{val}': {e}"))
}

/// Parses `PGAAF_HEALTH_BIND` (`"default"` => `127.0.0.1:8081`).
pub fn parse_health_bind(raw: Option<&str>) -> Result<Option<SocketAddr>, String> {
    parse_optional_bind(raw, DEFAULT_WORKER_HEALTH_BIND_ADDR, "PGAAF_HEALTH_BIND")
}

/// Builds an unauthenticated `/healthz` (liveness) and `/readyz` (cached readiness) router.
pub fn build_service_health_router(
    service: &'static str,
    probe: ReadinessProbe,
    cache_ttl: Duration,
) -> Router {
    let state = ServiceHealthState {
        service,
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

async fn handle_healthz(State(state): State<ServiceHealthState>) -> Response {
    health_json_response(
        StatusCode::OK,
        serde_json::json!({
            "status": "ok",
            "service": state.service,
        }),
    )
}

async fn handle_readyz(State(state): State<ServiceHealthState>) -> Response {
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
                "service": state.service,
            }),
        )
    } else {
        health_json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            serde_json::json!({
                "status": "unavailable",
                "service": state.service,
            }),
        )
    }
}

/// Shared handle to a gracefully shut-down auxiliary Axum listener (metrics or health).
pub struct ListenerHandle {
    pub addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl ListenerHandle {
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

impl Drop for ListenerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Type alias retained for health listener callers (`ADR-088`).
pub type HealthListenerHandle = ListenerHandle;

/// Binds and serves an auxiliary Axum router with graceful shutdown support.
pub async fn start_axum_listener(
    bind_addr: SocketAddr,
    label: &str,
    app: Router,
) -> Result<ListenerHandle, String> {
    let listener = TcpListener::bind(bind_addr)
        .await
        .map_err(|e| format!("failed to bind {label} listener on {bind_addr}: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("failed to inspect {label} listener addr: {e}"))?;
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
    });
    Ok(ListenerHandle {
        addr,
        shutdown_tx: Some(shutdown_tx),
        task: Some(task),
    })
}

/// Starts a standalone HTTP `/healthz` and `/readyz` listener for worker mode (`ADR-088`).
pub async fn start_health_listener(
    bind_addr: SocketAddr,
    service: &'static str,
    probe: ReadinessProbe,
    cache_ttl: Duration,
) -> Result<HealthListenerHandle, String> {
    let app = build_service_health_router(service, probe, cache_ttl);
    start_axum_listener(bind_addr, "health", app).await
}

/// Parses arguments for `pgaaf-gateway healthcheck [--url <URL>] [--timeout-ms <N>]`.
pub fn parse_healthcheck_args(args: &[String]) -> Result<(String, Duration), String> {
    let mut url = std::env::var("PGAAF_HEALTHCHECK_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_HEALTHCHECK_URL.to_string());
    let mut timeout_ms = DEFAULT_HEALTHCHECK_TIMEOUT_MS;

    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--url" => {
                let value = args
                    .get(idx + 1)
                    .ok_or_else(|| "healthcheck --url requires a value".to_string())?;
                url = value.trim().to_string();
                idx += 2;
            }
            "--timeout-ms" => {
                let value = args
                    .get(idx + 1)
                    .ok_or_else(|| "healthcheck --timeout-ms requires a value".to_string())?;
                let parsed: u64 = value
                    .parse()
                    .map_err(|e| format!("invalid --timeout-ms '{value}': {e}"))?;
                timeout_ms = parsed.clamp(100, 30_000);
                idx += 2;
            }
            other => {
                return Err(format!("unknown healthcheck flag '{other}'"));
            }
        }
    }

    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!(
            "healthcheck URL must use http:// or https:// scheme, got '{url}'"
        ));
    }
    Ok((url, Duration::from_millis(timeout_ms)))
}

/// Executes a distroless-compatible HTTP probe for Docker `HEALTHCHECK` (`ADR-088`).
pub async fn run_healthcheck(args: &[String]) -> ExitCode {
    let (url, timeout) = match parse_healthcheck_args(args) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("pgaaf-gateway healthcheck error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let client = match reqwest::Client::builder().timeout(timeout).build() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("pgaaf-gateway healthcheck client error: {err}");
            return ExitCode::FAILURE;
        }
    };
    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => ExitCode::SUCCESS,
        Ok(resp) => {
            eprintln!(
                "pgaaf-gateway healthcheck failed: {url} returned HTTP {}",
                resp.status()
            );
            ExitCode::FAILURE
        }
        Err(err) => {
            eprintln!("pgaaf-gateway healthcheck request failed for {url}: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn parse_health_bind_handles_empty_default_explicit_and_invalid() {
        assert_eq!(parse_health_bind(None).unwrap(), None);
        assert_eq!(parse_health_bind(Some("   ")).unwrap(), None);
        assert_eq!(
            parse_health_bind(Some("default")).unwrap(),
            Some(DEFAULT_WORKER_HEALTH_BIND_ADDR.parse().unwrap())
        );
        assert_eq!(
            parse_health_bind(Some("0.0.0.0:8081")).unwrap(),
            Some("0.0.0.0:8081".parse().unwrap())
        );
        assert!(parse_health_bind(Some("not-an-addr")).is_err());
    }

    #[test]
    fn parse_healthcheck_args_validates_flags_and_scheme() {
        let (url, timeout) = parse_healthcheck_args(&[
            "--url".to_string(),
            "http://127.0.0.1:8081/readyz".to_string(),
            "--timeout-ms".to_string(),
            "50".to_string(),
        ])
        .unwrap();
        assert_eq!(url, "http://127.0.0.1:8081/readyz");
        assert_eq!(timeout, Duration::from_millis(100));

        assert!(parse_healthcheck_args(&["--url".to_string(), "file:///etc/passwd".to_string()]).is_err());
        assert!(parse_healthcheck_args(&["--bogus".to_string()]).is_err());
        assert!(parse_healthcheck_args(&["--url".to_string()]).is_err());
    }

    #[tokio::test]
    async fn worker_health_listener_and_probe_cli_toggle_readyz_and_set_no_store() {
        let ready = Arc::new(AtomicBool::new(false));
        let ready_probe = Arc::clone(&ready);
        let probe: ReadinessProbe = Arc::new(move || {
            let flag = ready_probe.load(Ordering::Acquire);
            Box::pin(async move { flag })
        });
        let handle = start_health_listener(
            SocketAddr::from(([127, 0, 0, 1], 0)),
            "pgaaf-outbox-worker",
            probe,
            Duration::ZERO,
        )
        .await
        .expect("start worker health listener");
        let addr = handle.addr;
        let client = reqwest::Client::new();

        let live = client
            .get(format!("http://{addr}/healthz"))
            .send()
            .await
            .unwrap();
        assert_eq!(live.status(), StatusCode::OK);
        assert_eq!(
            live.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let live_json: Value = live.json().await.unwrap();
        assert_eq!(live_json["service"], "pgaaf-outbox-worker");

        let not_ready = client
            .get(format!("http://{addr}/readyz"))
            .send()
            .await
            .unwrap();
        assert_eq!(not_ready.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            run_healthcheck(&[
                "--url".to_string(),
                format!("http://{addr}/readyz"),
                "--timeout-ms".to_string(),
                "1000".to_string(),
            ])
            .await,
            ExitCode::FAILURE
        );

        ready.store(true, Ordering::Release);
        assert_eq!(
            run_healthcheck(&[
                "--url".to_string(),
                format!("http://{addr}/readyz"),
                "--timeout-ms".to_string(),
                "1000".to_string(),
            ])
            .await,
            ExitCode::SUCCESS
        );
        handle.shutdown_and_wait().await;
    }
}
