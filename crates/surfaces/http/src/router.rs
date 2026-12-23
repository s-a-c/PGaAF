use crate::openapi::project_openapi_3_1;
use async_trait::async_trait;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{StreamExt, stream};
use pgaaf_foundation::IdempotencyKey;
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, AuthContext, COMMIT_TOKEN_HEADER, CoalescedEvent, CommandRequest,
    EventNotification, IDEMPOTENCY_KEY_HEADER, LAST_EVENT_ID_HEADER, OBSERVED_TOKEN_HEADER,
    POLICY_EPOCH_HEADER, ProblemDetails, QueryRequest, READ_ROUTE_HEADER, SseBackfillCursor,
    SurfaceBackend, SurfaceError, coalesce_event_stream, format_causal_token_header,
    parse_causal_token_header,
};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

const MAX_SSE_BACKFILL_EVENTS: u32 = 256;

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
    if let Some(secs) = problem.effective_retry_after_secs()
        && let Ok(val) = HeaderValue::from_str(&secs.to_string())
    {
        resp.headers_mut().insert(header::RETRY_AFTER, val);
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

    let is_task = state
        .backend
        .discover(&auth, "http", 3, "all")
        .await
        .ok()
        .and_then(|env| {
            env.operations
                .into_iter()
                .find(|op| op.contract_id == contract_id)
                .map(|op| op.is_task)
        })
        .unwrap_or(false);

    let req = CommandRequest {
        contract_id,
        idempotency_key: IdempotencyKey(idem_key.to_string()),
        payload: body,
    };
    match state.backend.execute_command(&auth, req).await {
        Ok(res) => {
            let status = if res.replayed {
                StatusCode::OK
            } else if is_task {
                StatusCode::ACCEPTED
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

fn batch_max_event_id(events: &[EventNotification]) -> Option<String> {
    events
        .iter()
        .filter_map(|ev| Some((ev.outbox_seq?, ev.causal_token?)))
        .max_by_key(|(seq, _)| *seq)
        .map(|(seq, tok)| format!("{}:{}:{}", tok.timeline_id, tok.lsn, seq))
}

struct HttpSseState {
    contract_id: String,
    tenant_id: pgaaf_foundation::TenantId,
    instance_id: pgaaf_foundation::AppInstanceId,
    principal_id: pgaaf_foundation::PrincipalId,
    initial_epoch: i64,
    coalesced: Pin<Box<dyn futures_util::Stream<Item = CoalescedEvent> + Send + 'static>>,
    evict_watch: Option<tokio::sync::broadcast::Receiver<(pgaaf_foundation::PrincipalId, i64)>>,
    seen_seqs: HashSet<i64>,
    pending: VecDeque<Event>,
    terminated: bool,
}

fn poll_http_eviction(
    rx: &mut tokio::sync::broadcast::Receiver<(pgaaf_foundation::PrincipalId, i64)>,
    principal_id: pgaaf_foundation::PrincipalId,
    initial_epoch: i64,
) -> Option<i64> {
    loop {
        match rx.try_recv() {
            Ok((ev_principal, _)) if ev_principal.0.is_nil() => {
                return Some(initial_epoch.saturating_add(1));
            }
            Ok((ev_principal, new_epoch))
                if ev_principal == principal_id && new_epoch > initial_epoch =>
            {
                return Some(new_epoch);
            }
            Ok(_) => continue,
            Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {
                return Some(initial_epoch.saturating_add(1));
            }
            Err(_) => return None,
        }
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

    let cursor = match headers.get(LAST_EVENT_ID_HEADER) {
        Some(raw_hdr) => {
            let raw = raw_hdr.to_str().unwrap_or("");
            match SseBackfillCursor::parse(raw) {
                Ok(c) => Some(c),
                Err(msg) => {
                    let err = SurfaceError::bad_request(msg, "http-events");
                    return problem_response(&err.problem, &state.public_base_url);
                }
            }
        }
        None => None,
    };

    // Eviction-first, subscribe-before-query handoff (`ADR-069`).
    let evict_rx = state.backend.subscribe_policy_evictions();
    let evict_watch = state.backend.subscribe_policy_evictions();
    let rx = match state.backend.subscribe_events(&auth, &contract_id).await {
        Ok(rx) => rx,
        Err(err) => return problem_response(&err.problem, &state.public_base_url),
    };

    let backfill = if let Some(ref cur) = cursor {
        match state
            .backend
            .read_sse_backfill(&auth, &contract_id, cur, MAX_SSE_BACKFILL_EVENTS)
            .await
        {
            Ok(res) => Some(res),
            Err(err) => return problem_response(&err.problem, &state.public_base_url),
        }
    } else {
        if let Err(err) = state.backend.verify_policy_epoch(&auth).await {
            return problem_response(&err.problem, &state.public_base_url);
        }
        None
    };

    let tenant_id = auth.tenant_id;
    let instance_id = auth.app_instance_id;
    let principal_id = auth.principal_id;
    let auth_epoch = auth.policy_epoch;

    let mut pending = VecDeque::new();
    let mut seen_seqs = HashSet::new();

    if let Some(bf) = backfill {
        if bf.resync_required {
            let data = json!({
                "reason": bf.resync_reason.as_deref().unwrap_or("resync_required"),
                "server_tli": bf.server_tli,
                "latest_cursor": bf.latest_cursor,
            });
            pending.push_back(Event::default().event("resync").data(data.to_string()));
        } else {
            for ev in bf.events {
                if ev.tenant_id != tenant_id
                    || ev.app_instance_id != instance_id
                    || (contract_id != "all"
                        && ev.contract_id != contract_id
                        && ev.channel != contract_id)
                {
                    continue;
                }
                if let Some(seq) = ev.outbox_seq {
                    seen_seqs.insert(seq);
                }
                let event_id = ev.sse_event_id();
                let item_json = json!({
                    "channel": ev.channel,
                    "contract_id": ev.contract_id,
                    "payload": ev.payload,
                    "causal_token": ev.causal_token.map(format_causal_token_header),
                });
                let data = json!({
                    "contract_id": contract_id,
                    "count": 1,
                    "events": [item_json],
                });
                let mut sse_ev = Event::default().event("delta").data(data.to_string());
                if let Some(id) = event_id {
                    sse_ev = sse_ev.id(id);
                }
                pending.push_back(sse_ev);
            }
        }
    }

    let coalesced = Box::pin(coalesce_event_stream(
        principal_id,
        auth_epoch,
        rx,
        evict_rx,
        Duration::from_millis(50),
    ));

    let init = HttpSseState {
        contract_id,
        tenant_id,
        instance_id,
        principal_id,
        initial_epoch: auth_epoch,
        coalesced,
        evict_watch: Some(evict_watch),
        seen_seqs,
        pending,
        terminated: false,
    };

    let sse_stream = stream::unfold(init, |mut st| async move {
        if st.terminated {
            return None;
        }
        if let Some(ref mut watch) = st.evict_watch
            && let Some(policy_epoch) =
                poll_http_eviction(watch, st.principal_id, st.initial_epoch)
        {
            st.pending.clear();
            st.evict_watch = None;
            st.terminated = true;
            let data = json!({ "policy_epoch": policy_epoch });
            return Some((
                Ok::<Event, Infallible>(Event::default().event("revoked").data(data.to_string())),
                st,
            ));
        }
        if let Some(ev) = st.pending.pop_front() {
            if st.pending.is_empty() {
                st.evict_watch = None;
            }
            return Some((Ok::<Event, Infallible>(ev), st));
        }
        st.evict_watch = None;

        loop {
            match st.coalesced.next().await {
                Some(CoalescedEvent::Delta(batch)) => {
                    let matched_events: Vec<EventNotification> = batch
                        .into_iter()
                        .filter(|ev| {
                            ev.tenant_id == st.tenant_id
                                && ev.app_instance_id == st.instance_id
                                && (st.contract_id == "all"
                                    || ev.contract_id == st.contract_id
                                    || ev.channel == st.contract_id)
                                && ev.outbox_seq.is_none_or(|seq| !st.seen_seqs.contains(&seq))
                        })
                        .collect();
                    if matched_events.is_empty() {
                        continue;
                    }
                    let event_id = batch_max_event_id(&matched_events);
                    let matched: Vec<Value> = matched_events
                        .into_iter()
                        .map(|ev| {
                            json!({
                                "channel": ev.channel,
                                "contract_id": ev.contract_id,
                                "payload": ev.payload,
                                "causal_token": ev.causal_token.map(format_causal_token_header),
                            })
                        })
                        .collect();
                    let data = json!({
                        "contract_id": st.contract_id,
                        "count": matched.len(),
                        "events": matched,
                    });
                    let mut sse_ev = Event::default().event("delta").data(data.to_string());
                    if let Some(id) = event_id {
                        sse_ev = sse_ev.id(id);
                    }
                    return Some((Ok(sse_ev), st));
                }
                Some(CoalescedEvent::Resync { reason }) => {
                    let data = json!({
                        "reason": reason,
                        "server_tli": Value::Null,
                        "latest_cursor": Value::Null,
                    });
                    return Some((
                        Ok(Event::default().event("resync").data(data.to_string())),
                        st,
                    ));
                }
                Some(CoalescedEvent::Revoked { policy_epoch }) => {
                    st.terminated = true;
                    let data = json!({ "policy_epoch": policy_epoch });
                    return Some((
                        Ok(Event::default().event("revoked").data(data.to_string())),
                        st,
                    ));
                }
                None => return None,
            }
        }
    });

    Sse::new(sse_stream)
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
