#![forbid(unsafe_code)]

use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use pgaaf_core_axioms::PrincipalId;
use pgaaf_foundation::sse_router::{EvictionAction, match_eviction_epoch, poll_pending_eviction};
use pgaaf_foundation::{AuthContext, MCP_SESSION_ID_HEADER, SurfaceBackend};
use pgaaf_strata::PolicyEpochCoordinator;
use pgaaf_surface_http::{RequestAuthenticator, problem_response};
use pgaaf_surface_mcp::{McpServer, ScopedTaskNotification};
use serde_json::{Value, json};
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

#[derive(Clone)]
pub struct McpRouteState {
    pub mcp: Arc<McpServer>,
    pub authenticator: Arc<dyn RequestAuthenticator>,
    pub backend: Arc<dyn SurfaceBackend>,
    pub public_base_url: String,
}

/// Builds the Axum router mounting `POST`/`GET`/`DELETE /v3/mcp`.
pub fn build_mcp_router(state: McpRouteState) -> Router {
    Router::new()
        .route(
            "/v3/mcp",
            post(handle_mcp_post)
                .get(handle_mcp_get_sse)
                .delete(handle_mcp_delete),
        )
        .with_state(state)
}

/// Bridges `LISTEN pgaaf_policy_epoch` events into MCP session/task eviction.
/// On `RecvError::Lagged(_)`, evicts all principals fail-closed via wildcard `Uuid::nil()`.
pub fn spawn_mcp_policy_eviction_bridge(
    coordinator: PolicyEpochCoordinator,
    mcp_server: Arc<McpServer>,
) {
    let evict_rx = coordinator.subscribe_policy_evictions();
    tokio::spawn(run_mcp_policy_eviction_bridge(evict_rx, mcp_server));
}

async fn run_mcp_policy_eviction_bridge(
    mut evict_rx: broadcast::Receiver<(Uuid, i64)>,
    mcp_server: Arc<McpServer>,
) {
    loop {
        match evict_rx.recv().await {
            Ok((pid, epoch)) => {
                let _ = mcp_server
                    .evict_principal_below_epoch(PrincipalId(pid), epoch)
                    .await;
            }
            Err(RecvError::Lagged(_)) => {
                let _ = mcp_server
                    .evict_principal_below_epoch(PrincipalId(Uuid::nil()), i64::MAX)
                    .await;
            }
            Err(RecvError::Closed) => break,
        }
    }
}

pub async fn handle_mcp_post(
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
                Json(json!({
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

pub async fn handle_mcp_get_sse(State(state): State<McpRouteState>, headers: HeaderMap) -> Response {
    let auth = match state.authenticator.authenticate(&headers).await {
        Ok(a) => a,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    if let Err(err) = state.backend.verify_policy_epoch(&auth).await {
        return problem_response(&err.problem, &state.public_base_url);
    }
    let rx = state.mcp.subscribe_task_notifications();
    let evict_rx = state.mcp.subscribe_policy_evictions();
    build_mcp_sse_response(rx, evict_rx, auth)
}

pub async fn handle_mcp_delete(State(state): State<McpRouteState>, headers: HeaderMap) -> Response {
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

fn revoked_sse_event(min_policy_epoch: i64) -> Event {
    let data = json!({
        "revoked": true,
        "min_policy_epoch": min_policy_epoch
    });
    Event::default().event("revoked").data(data.to_string())
}

struct McpSseState {
    rx: broadcast::Receiver<ScopedTaskNotification>,
    evict_rx: broadcast::Receiver<(PrincipalId, i64)>,
    auth: AuthContext,
    pending_revoked: Option<i64>,
    terminated: bool,
}

fn build_mcp_sse_response(
    rx: broadcast::Receiver<ScopedTaskNotification>,
    mut evict_rx: broadcast::Receiver<(PrincipalId, i64)>,
    auth: AuthContext,
) -> Response {
    let pending_revoked = poll_pending_eviction(&mut evict_rx, auth.principal_id, auth.policy_epoch);
    let init = McpSseState {
        rx,
        evict_rx,
        auth,
        pending_revoked,
        terminated: false,
    };

    let stream = futures_util::stream::unfold(init, |mut st| async move {
        if st.terminated {
            return None;
        }
        if let Some(min_epoch) = st.pending_revoked.take() {
            st.terminated = true;
            return Some((Ok::<Event, Infallible>(revoked_sse_event(min_epoch)), st));
        }

        loop {
            tokio::select! {
                biased;
                evict = st.evict_rx.recv() => {
                    match match_eviction_epoch(st.auth.principal_id, st.auth.policy_epoch, evict) {
                        EvictionAction::Revoked(min_epoch) => {
                            st.terminated = true;
                            return Some((Ok(revoked_sse_event(min_epoch)), st));
                        }
                        EvictionAction::Ignore => continue,
                        EvictionAction::Closed => return None,
                    }
                }
                msg = st.rx.recv() => {
                    match msg {
                        Ok(notif) if notif.matches_auth(&st.auth) => {
                            let ev = Event::default()
                                .event("message")
                                .data(notif.payload.to_string());
                            return Some((Ok(ev), st));
                        }
                        Ok(_) => continue,
                        Err(RecvError::Lagged(_)) => {
                            st.terminated = true;
                            let min_epoch = st.auth.policy_epoch.saturating_add(1);
                            return Some((Ok(revoked_sse_event(min_epoch)), st));
                        }
                        Err(RecvError::Closed) => return None,
                    }
                }
            }
        }
    });

    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use pgaaf_foundation::{
        AppInstanceId, CommandRequest, CommandResponse, DiscoveryEnvelope, EventNotification,
        ProblemDetails, QueryRequest, QueryResponse, SurfaceError, TenantId, TypeCatalog,
    };
    use std::net::SocketAddr;
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    struct StaticAuth {
        auth: AuthContext,
    }

    #[async_trait]
    impl RequestAuthenticator for StaticAuth {
        async fn authenticate(&self, _headers: &HeaderMap) -> Result<AuthContext, SurfaceError> {
            Ok(self.auth.clone())
        }
    }

    struct StubBackend {
        stale_epoch: bool,
    }

    #[async_trait]
    impl SurfaceBackend for StubBackend {
        async fn discover(
            &self,
            _auth: &AuthContext,
            surface: &str,
            _major: i32,
            _tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            Ok(DiscoveryEnvelope {
                schema_version: "3.3".into(),
                surface: surface.into(),
                policy_epoch: 1,
                operations: vec![],
                type_catalog: TypeCatalog::default(),
                error_catalog: vec![],
            })
        }

        async fn execute_command(
            &self,
            _auth: &AuthContext,
            _req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            Err(SurfaceError::not_found("unused", "test"))
        }

        async fn execute_query(
            &self,
            _auth: &AuthContext,
            _req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            Err(SurfaceError::not_found("unused", "test"))
        }

        async fn subscribe_events(
            &self,
            _auth: &AuthContext,
            _contract_id: &str,
        ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
            let (_tx, rx) = broadcast::channel(1);
            Ok(rx)
        }

        async fn verify_policy_epoch(&self, _auth: &AuthContext) -> Result<(), SurfaceError> {
            if self.stale_epoch {
                return Err(SurfaceError::from_problem(ProblemDetails {
                    r#type: "urn:pgaaf:error:policy-epoch-stale".into(),
                    title: "Policy Epoch Stale".into(),
                    status: 409,
                    instance: "test".into(),
                    cli_exit_code: 77,
                    mcp_is_error: true,
                    retryable: false,
                    detail: "policy epoch expired".into(),
                    correlation_id: "test".into(),
                    quota_dimension: None,
                    limit: None,
                    current: None,
                    retry_after_secs: None,
                    conflict: None,
                }));
            }
            Ok(())
        }
    }

    fn make_auth(seed: u128, epoch: i64) -> AuthContext {
        AuthContext {
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            principal_id: PrincipalId(Uuid::from_u128(seed)),
            roles: vec!["operator".into()],
            policy_epoch: epoch,
            traceparent: None,
        }
    }

    async fn serve_single_response(resp: Response) -> (SocketAddr, oneshot::Sender<()>) {
        let slot = Arc::new(tokio::sync::Mutex::new(Some(resp)));
        let app = Router::new()
            .route(
                "/sse",
                axum::routing::get(|State(s): State<Arc<tokio::sync::Mutex<Option<Response>>>>| async move {
                    s.lock().await.take().expect("response served once")
                }),
            )
            .with_state(slot);
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });
        (addr, tx)
    }

    async fn read_sse_body(resp: Response) -> String {
        let (addr, tx) = serve_single_response(resp).await;
        let text = reqwest::Client::new()
            .get(format!("http://{addr}/sse"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let _ = tx.send(());
        text
    }

    #[tokio::test]
    async fn stale_policy_epoch_returns_409_upfront() {
        let auth = make_auth(10, 1);
        let backend: Arc<dyn SurfaceBackend> = Arc::new(StubBackend { stale_epoch: true });
        let mcp = Arc::new(McpServer::new(Arc::clone(&backend)));
        let router = build_mcp_router(McpRouteState {
            mcp,
            authenticator: Arc::new(StaticAuth { auth }),
            backend,
            public_base_url: "http://127.0.0.1:0".into(),
        });

        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });

        let resp = reqwest::Client::new()
            .get(format!("http://{addr}/v3/mcp"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["title"], "Policy Epoch Stale");
        let _ = tx.send(());
    }

    #[tokio::test]
    async fn poll_pending_eviction_emits_revoked_and_closes_immediately() {
        let (_msg_tx, msg_rx) = broadcast::channel(4);
        let (evict_tx, evict_rx) = broadcast::channel(4);
        let auth = make_auth(11, 3);
        let _ = evict_tx.send((auth.principal_id, 7));

        let resp = build_mcp_sse_response(msg_rx, evict_rx, auth);
        let body = read_sse_body(resp).await;
        assert!(body.contains("event: revoked"), "body: {body}");
        assert!(
            body.contains(r#"{"min_policy_epoch":7,"revoked":true}"#)
                || body.contains(r#"{"revoked":true,"min_policy_epoch":7}"#),
            "body: {body}"
        );
    }

    #[tokio::test]
    async fn lagged_and_wildcard_eviction_emit_revoked_with_i64_max_saturation() {
        let auth = make_auth(12, i64::MAX);
        let other = PrincipalId(Uuid::from_u128(99));

        // 1. Lagged receiver saturates at i64::MAX.
        let (_msg_tx, msg_rx) = broadcast::channel(4);
        let (evict_tx, evict_rx) = broadcast::channel(1);
        let _ = evict_tx.send((other, 1));
        let _ = evict_tx.send((other, 2));
        let resp = build_mcp_sse_response(msg_rx, evict_rx, auth.clone());
        let body = read_sse_body(resp).await;
        assert!(body.contains("event: revoked"), "lagged body: {body}");
        assert!(
            body.contains(&format!("\"min_policy_epoch\":{}", i64::MAX)),
            "lagged body must saturate at i64::MAX: {body}"
        );

        // 2. Live wildcard Uuid::nil() eviction emits revoked and closes SSE.
        let (_msg_tx2, msg_rx2) = broadcast::channel(4);
        let (evict_tx2, evict_rx2) = broadcast::channel(4);
        let resp2 = build_mcp_sse_response(msg_rx2, evict_rx2, auth);
        let (addr, tx) = serve_single_response(resp2).await;

        let mut sse_resp = reqwest::Client::new()
            .get(format!("http://{addr}/sse"))
            .send()
            .await
            .unwrap();
        let _ = evict_tx2.send((PrincipalId(Uuid::nil()), 1));

        let mut collected = String::new();
        while let Some(chunk) = sse_resp.chunk().await.unwrap() {
            collected.push_str(&String::from_utf8_lossy(&chunk));
        }
        assert!(collected.contains("event: revoked"), "wildcard body: {collected}");
        assert!(
            collected.contains(&format!("\"min_policy_epoch\":{}", i64::MAX)),
            "wildcard body must saturate at i64::MAX: {collected}"
        );
        let _ = tx.send(());
    }

    #[tokio::test]
    async fn eviction_bridge_triggers_wildcard_eviction_on_lagged() {
        let backend: Arc<dyn SurfaceBackend> = Arc::new(StubBackend { stale_epoch: false });
        let mcp = Arc::new(McpServer::new(backend));
        let auth = make_auth(30, 5);
        let _ = mcp
            .handle_jsonrpc(&auth, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize"}))
            .await;
        assert_eq!(mcp.active_session_count().await, 1);

        let (tx, rx) = broadcast::channel::<(Uuid, i64)>(1);
        let bridge = tokio::spawn(run_mcp_policy_eviction_bridge(rx, Arc::clone(&mcp)));
        let _ = tx.send((Uuid::from_u128(999), 1));
        let _ = tx.send((Uuid::from_u128(999), 2));
        drop(tx);
        let _ = bridge.await;
        assert_eq!(mcp.active_session_count().await, 0);
    }
}
