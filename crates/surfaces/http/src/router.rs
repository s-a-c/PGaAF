use crate::openapi::project_openapi_3_1;
use async_trait::async_trait;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream;
use pgaaf_core_axioms::IdempotencyKey;
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, AuthContext, COMMIT_TOKEN_HEADER, CommandRequest, IDEMPOTENCY_KEY_HEADER,
    OBSERVED_TOKEN_HEADER, POLICY_EPOCH_HEADER, ProblemDetails, QueryRequest, READ_ROUTE_HEADER,
    SurfaceBackend, SurfaceError, format_causal_token_header, parse_causal_token_header,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

/// Authenticates incoming HTTP headers into a verified `AuthContext`.
#[async_trait]
pub trait RequestAuthenticator: Send + Sync {
    async fn authenticate(&self, headers: &HeaderMap) -> Result<AuthContext, SurfaceError>;
}

#[derive(Clone)]
pub struct HttpSurfaceState {
    pub backend: Arc<dyn SurfaceBackend>,
    pub authenticator: Arc<dyn RequestAuthenticator>,
    pub public_base_url: String,
}

/// Converts a `ProblemDetails` into an RFC 9457 `application/problem+json` HTTP response.
pub fn problem_response(problem: &ProblemDetails, public_base_url: &str) -> Response {
    let status = StatusCode::from_u16(problem.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = serde_json::to_string(problem).unwrap_or_else(|_| {
        r#"{"type":"urn:pgaaf:error:internal","title":"Internal Error","status":500}"#.to_string()
    });
    let mut resp = (
        status,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        )],
        body,
    )
        .into_response();

    if status == StatusCode::UNAUTHORIZED {
        let resource_meta = format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource\"",
            public_base_url.trim_end_matches('/')
        );
        if let Ok(val) = HeaderValue::from_str(&resource_meta) {
            resp.headers_mut().insert(header::WWW_AUTHENTICATE, val);
        }
    }
    resp
}

pub fn build_http_router(state: HttpSurfaceState) -> Router {
    Router::new()
        .route(
            "/.well-known/oauth-protected-resource",
            get(handle_protected_resource_metadata),
        )
        .route("/openapi.json", get(handle_openapi))
        .route("/v3/surface", get(handle_discover_surface))
        .route("/v3/commands/{contract_id}", post(handle_command))
        .route("/v3/queries/{contract_id}", get(handle_query))
        .route("/v3/resources/{contract_id}/{key}", get(handle_resource))
        .route("/v3/events/{contract_id}", get(handle_events))
        .with_state(state)
}

async fn handle_protected_resource_metadata(State(state): State<HttpSurfaceState>) -> Response {
    Json(state.backend.protected_resource_metadata(&state.public_base_url)).into_response()
}

async fn handle_openapi(State(state): State<HttpSurfaceState>, headers: HeaderMap) -> Response {
    let auth = match state.authenticator.authenticate(&headers).await {
        Ok(a) => a,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    match state.backend.discover(&auth, "http", 3, "all").await {
        Ok(envelope) => Json(project_openapi_3_1(&envelope, &state.public_base_url)).into_response(),
        Err(err) => problem_response(&err.problem, &state.public_base_url),
    }
}

async fn handle_discover_surface(
    State(state): State<HttpSurfaceState>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let auth = match state.authenticator.authenticate(&headers).await {
        Ok(a) => a,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    let surface = params.get("surface").map(String::as_str).unwrap_or("http");
    let tier = params.get("tier").map(String::as_str).unwrap_or("all");
    match state.backend.discover(&auth, surface, 3, tier).await {
        Ok(envelope) => {
            let epoch = envelope.policy_epoch;
            let etag = format!("\"v{}-e{}-{surface}-{tier}\"", envelope.schema_version, epoch);
            if headers
                .get(header::IF_NONE_MATCH)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.trim() == etag)
            {
                let mut resp = StatusCode::NOT_MODIFIED.into_response();
                insert_header(&mut resp, "etag", &etag);
                insert_header(&mut resp, POLICY_EPOCH_HEADER, &epoch.to_string());
                return resp;
            }
            let mut resp = Json(envelope).into_response();
            insert_header(&mut resp, "etag", &etag);
            insert_header(&mut resp, POLICY_EPOCH_HEADER, &epoch.to_string());
            resp
        }
        Err(err) => problem_response(&err.problem, &state.public_base_url),
    }
}

async fn handle_command(
    State(state): State<HttpSurfaceState>,
    Path(contract_id): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let auth = match state.authenticator.authenticate(&headers).await {
        Ok(a) => a,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    let idem_raw = headers
        .get(IDEMPOTENCY_KEY_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(idem_key) = idem_raw else {
        let err = SurfaceError::bad_request("Missing required Idempotency-Key header", "http-cmd");
        return problem_response(&err.problem, &state.public_base_url);
    };
    let body = match payload {
        Ok(Json(v)) => v,
        Err(rej) => {
            let err = SurfaceError::bad_request(
                format!("Invalid JSON command payload: {rej}"),
                "http-cmd",
            );
            return problem_response(&err.problem, &state.public_base_url);
        }
    };

    let req = CommandRequest {
        contract_id,
        idempotency_key: IdempotencyKey(idem_key.to_string()),
        payload: body,
    };
    match state.backend.execute_command(&auth, req).await {
        Ok(res) => {
            let status = if res.replayed {
                StatusCode::OK
            } else {
                StatusCode::CREATED
            };
            let mut resp = (status, Json(res.payload)).into_response();
            insert_header(
                &mut resp,
                COMMIT_TOKEN_HEADER,
                &format_causal_token_header(res.causal_token),
            );
            insert_header(&mut resp, POLICY_EPOCH_HEADER, &res.policy_epoch.to_string());
            resp
        }
        Err(err) => problem_response(&err.problem, &state.public_base_url),
    }
}

async fn handle_query(
    State(state): State<HttpSurfaceState>,
    Path(contract_id): Path<String>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    execute_query_inner(&state, &headers, contract_id, params, None).await
}

async fn handle_resource(
    State(state): State<HttpSurfaceState>,
    Path((contract_id, key)): Path<(String, String)>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    execute_query_inner(&state, &headers, contract_id, params, Some(key)).await
}

async fn execute_query_inner(
    state: &HttpSurfaceState,
    headers: &HeaderMap,
    contract_id: String,
    params: HashMap<String, String>,
    resource_key: Option<String>,
) -> Response {
    let auth = match state.authenticator.authenticate(headers).await {
        Ok(a) => a,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    let causal_token = match headers.get(AFTER_TOKEN_HEADER).and_then(|v| v.to_str().ok()) {
        Some(raw) => match parse_causal_token_header(raw) {
            Ok(tok) => Some(tok),
            Err(msg) => {
                let err = SurfaceError::bad_request(msg, "http-query");
                return problem_response(&err.problem, &state.public_base_url);
            }
        },
        None => None,
    };

    let mut map = Map::new();
    for (k, v) in params {
        map.insert(k, Value::String(v));
    }

    let req = QueryRequest {
        contract_id,
        params: Value::Object(map),
        causal_token,
        resource_key,
    };
    match state.backend.execute_query(&auth, req).await {
        Ok(res) => {
            let mut resp = (StatusCode::OK, Json(res.payload)).into_response();
            insert_header(&mut resp, READ_ROUTE_HEADER, &res.read_route);
            insert_header(&mut resp, POLICY_EPOCH_HEADER, &res.policy_epoch.to_string());
            if let Some(tok) = res.causal_token {
                insert_header(
                    &mut resp,
                    OBSERVED_TOKEN_HEADER,
                    &format_causal_token_header(tok),
                );
            }
            resp
        }
        Err(err) => problem_response(&err.problem, &state.public_base_url),
    }
}

async fn handle_events(
    State(state): State<HttpSurfaceState>,
    Path(contract_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let auth = match state.authenticator.authenticate(&headers).await {
        Ok(a) => a,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    let rx = match state.backend.subscribe_events(&auth, &contract_id).await {
        Ok(rx) => rx,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };
    let evict_rx = state.backend.subscribe_policy_evictions();
    let tenant_id = auth.tenant_id;
    let instance_id = auth.app_instance_id;
    let principal_id = auth.principal_id;
    let auth_epoch = auth.policy_epoch;

    let stream = stream::unfold(
        (rx, evict_rx, true, false),
        move |(mut ev_rx, mut pol_rx, mut pol_open, done)| {
            let contract_id = contract_id.clone();
            async move {
                if done {
                    return None;
                }
                loop {
                    tokio::select! {
                        biased;
                        pol = pol_rx.recv(), if pol_open => {
                            match pol {
                                Ok((evicted_principal, new_epoch))
                                    if evicted_principal == principal_id && new_epoch > auth_epoch =>
                                {
                                    return None;
                                }
                                Ok(_) => continue,
                                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                    pol_open = false;
                                    continue;
                                }
                            }
                        }
                        ev = ev_rx.recv() => {
                            match ev {
                                Ok(ev)
                                    if ev.tenant_id == tenant_id
                                        && ev.app_instance_id == instance_id
                                        && (ev.contract_id == contract_id || ev.channel == contract_id) =>
                                {
                                    let data = json!({
                                        "channel": ev.channel,
                                        "contract_id": ev.contract_id,
                                        "payload": ev.payload,
                                        "causal_token": ev.causal_token.map(format_causal_token_header),
                                    });
                                    let item = Ok::<Event, Infallible>(
                                        Event::default().event(ev.contract_id).data(data.to_string()),
                                    );
                                    return Some((item, (ev_rx, pol_rx, pol_open, false)));
                                }
                                Ok(_) => continue,
                                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
                            }
                        }
                    }
                }
            }
        },
    );
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

fn insert_header(resp: &mut Response, name: &'static str, value: &str) {
    if let (Ok(hname), Ok(hval)) = (
        HeaderName::from_bytes(name.as_bytes()),
        HeaderValue::from_str(value),
    ) {
        resp.headers_mut().insert(hname, hval);
    }
}
