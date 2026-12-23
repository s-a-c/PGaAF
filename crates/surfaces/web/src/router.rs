use crate::auth::{AuthSource, build_session_cookie_header, extract_token, verify_same_origin};
use crate::views::{
    WorkItemRow, render_app_region, render_atelier_preview_fragment, render_board,
    render_generic_app_page, render_login_page, render_revoked_fragment,
    render_session_lost_fragment, render_state_strip, render_variant_a_page,
};
use axum::Router;
use axum::extract::rejection::{BytesRejection, FailedToBufferBody, FormRejection};
use axum::extract::{DefaultBodyLimit, Form, FromRequest, Json, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use futures_util::{StreamExt, stream};
use pgaaf_foundation::IdempotencyKey;
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, AuthContext, BearerTokenVerifier, COMMIT_TOKEN_HEADER, CoalescedEvent,
    CommandRequest, DiscoveredOperation, FormaPreviewRequest, FormaPreviewResult, ProblemDetails,
    QueryRequest, SurfaceBackend, SurfaceError, TypeCatalog, coalesce_event_stream,
    format_causal_token_header, json_to_generic_table, parse_causal_token_header,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

const COALESCE_WINDOW: Duration = Duration::from_millis(50);
const DEFAULT_EVENTS_CONTRACT: &str = "all";
const LIST_WORK_ITEMS_CONTRACT: &str = "desk.list_work_items";
const ATELIER_PREVIEW_MAX_BODY_BYTES: usize = 256 * 1024;

/// Deep-module state for `crates/surfaces/web` (`0518` q4).
#[derive(Clone)]
pub struct WebSurfaceState {
    pub backend: Arc<dyn SurfaceBackend>,
    pub verifier: Arc<dyn BearerTokenVerifier>,
}

/// Builds the Wave 2 Server-Driven Hypermedia Axum router mounted under `/web/*`.
pub fn build_web_router(state: WebSurfaceState) -> Router {
    Router::new()
        .route("/web", get(handle_web_index))
        .route("/web/", get(handle_web_index))
        .route("/web/apps/{schema}", get(handle_web_app))
        .route(
            "/web/apps/atelier/preview",
            post(handle_atelier_preview).layer(DefaultBodyLimit::max(ATELIER_PREVIEW_MAX_BODY_BYTES)),
        )
        .route("/web/session", post(handle_session_bootstrap))
        .route("/web/commands/{contract_id}", post(handle_web_command))
        .route("/web/events", get(handle_web_events))
        .with_state(state)
}

#[derive(Debug, Deserialize)]
struct SessionBootstrapPayload {
    token: String,
}

fn problem_response(problem: &ProblemDetails) -> Response {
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
    if let Some(secs) = problem.retry_after_secs {
        if let Ok(val) = HeaderValue::from_str(&secs.max(1).to_string()) {
            resp.headers_mut().insert(header::RETRY_AFTER, val);
        }
    } else if status == StatusCode::SERVICE_UNAVAILABLE
        || status == StatusCode::TOO_MANY_REQUESTS
    {
        resp.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    }
    resp
}

async fn authenticate_request(
    state: &WebSurfaceState,
    headers: &HeaderMap,
) -> Result<(AuthContext, AuthSource), Box<SurfaceError>> {
    let Some((token, source)) = extract_token(headers) else {
        return Err(Box::new(SurfaceError::unauthorized(
            "Missing pgaaf_session cookie or Authorization Bearer token",
            "web-auth",
        )));
    };
    let auth = state
        .verifier
        .verify_bearer_token(&token)
        .await
        .map_err(Box::new)?;
    Ok((auth, source))
}

async fn handle_web_index(State(state): State<WebSurfaceState>, headers: HeaderMap) -> Response {
    let (auth, _) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) if err.problem.status == StatusCode::UNAUTHORIZED.as_u16() => {
            return (StatusCode::UNAUTHORIZED, render_login_page(&err.problem.detail))
                .into_response();
        }
        Err(err) => return problem_response(&err.problem),
    };

    let envelope = match state.backend.discover(&auth, "web", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };

    let causal_token = headers
        .get(AFTER_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| parse_causal_token_header(s).ok());

    let query_res = match state
        .backend
        .execute_query(
            &auth,
            QueryRequest {
                contract_id: LIST_WORK_ITEMS_CONTRACT.to_string(),
                params: json!({}),
                causal_token,
                resource_key: None,
            },
        )
        .await
    {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    let items = WorkItemRow::from_json_list(&query_res.payload);
    (
        StatusCode::OK,
        render_variant_a_page(&envelope, &items, query_res.causal_token),
    )
        .into_response()
}

async fn render_app_page(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    schema: &str,
    preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>,
) -> Response {
    let envelope = match backend.discover(auth, "web", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };

    if !envelope.discovered_schemas().iter().any(|s| s == schema) {
        let err = SurfaceError::not_found(
            format!("No discovered operations for schema '{schema}'"),
            "web-app",
        );
        return problem_response(&err.problem);
    }

    let list_op = envelope.default_list_query(schema);
    let (list_contract_id, payload, causal_token, query_error) = if let Some(op) = list_op {
        match backend
            .execute_query(
                auth,
                QueryRequest {
                    contract_id: op.contract_id.clone(),
                    params: json!({}),
                    causal_token: None,
                    resource_key: None,
                },
            )
            .await
        {
            Ok(res) => (
                Some(op.contract_id.as_str()),
                res.payload,
                res.causal_token,
                None,
            ),
            Err(err) if err.problem.status == StatusCode::NOT_FOUND.as_u16() => (
                Some(op.contract_id.as_str()),
                json!([]),
                None,
                Some(err.problem.detail),
            ),
            Err(err) => return problem_response(&err.problem),
        }
    } else {
        (None, json!([]), None, None)
    };

    (
        StatusCode::OK,
        render_generic_app_page(
            &envelope,
            schema,
            list_contract_id,
            &payload,
            causal_token,
            query_error.as_deref(),
            preview,
        ),
    )
        .into_response()
}

async fn handle_web_app(
    State(state): State<WebSurfaceState>,
    Path(schema): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (auth, _) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) if err.problem.status == StatusCode::UNAUTHORIZED.as_u16() => {
            return (StatusCode::UNAUTHORIZED, render_login_page(&err.problem.detail))
                .into_response();
        }
        Err(err) => return problem_response(&err.problem),
    };

    render_app_page(state.backend.as_ref(), &auth, &schema, None).await
}

async fn handle_atelier_preview(State(state): State<WebSurfaceState>, req: Request) -> Response {
    let headers = req.headers().clone();
    let (auth, source) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    if source == AuthSource::SessionCookie
        && let Err(err) = verify_same_origin(&headers)
    {
        return problem_response(&err.problem);
    }

    let preview_req = match Form::<FormaPreviewRequest>::from_request(req, &state).await {
        Ok(Form(payload)) => payload,
        Err(rej) => {
            if matches!(
                rej,
                FormRejection::BytesRejection(BytesRejection::FailedToBufferBody(
                    FailedToBufferBody::LengthLimitError(_)
                ))
            ) {
                return rej.into_response();
            }
            let err = SurfaceError::bad_request(
                format!("Invalid preview form payload: {rej}"),
                "web-atelier-preview",
            );
            return problem_response(&err.problem);
        }
    };

    let result = match state
        .backend
        .preview_forma_revision(&auth, preview_req.clone())
        .await
    {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    let is_fetch = headers
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("fetch"));

    if is_fetch {
        (StatusCode::OK, render_atelier_preview_fragment(&result)).into_response()
    } else {
        render_app_page(
            state.backend.as_ref(),
            &auth,
            "atelier",
            Some((&preview_req, &result)),
        )
        .await
    }
}

async fn handle_session_bootstrap(
    State(state): State<WebSurfaceState>,
    req: Request,
) -> Response {
    let is_json = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("application/json"));

    let payload = if is_json {
        match Json::<SessionBootstrapPayload>::from_request(req, &state).await {
            Ok(Json(p)) => p,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid JSON session payload: {rej}"),
                    "web-session",
                );
                return problem_response(&err.problem);
            }
        }
    } else {
        match Form::<SessionBootstrapPayload>::from_request(req, &state).await {
            Ok(Form(p)) => p,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid form session payload: {rej}"),
                    "web-session",
                );
                return problem_response(&err.problem);
            }
        }
    };

    let token = payload.token.trim().to_string();
    if token.is_empty() {
        let err = SurfaceError::bad_request("Session token must not be empty", "web-session");
        return problem_response(&err.problem);
    }

    if let Err(err) = state.verifier.verify_bearer_token(&token).await {
        return problem_response(&err.problem);
    }

    let cookie_val = match build_session_cookie_header(&token) {
        Ok(val) => val,
        Err(err) => return problem_response(&err.problem),
    };

    let mut resp = if is_json {
        StatusCode::NO_CONTENT.into_response()
    } else {
        Redirect::to("/web").into_response()
    };
    resp.headers_mut().insert(header::SET_COOKIE, cookie_val);
    resp
}

async fn handle_web_command(
    State(state): State<WebSurfaceState>,
    Path(contract_id): Path<String>,
    req: Request,
) -> Response {
    let headers = req.headers().clone();
    let (auth, source) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    // Cookie-authenticated POST requests MUST pass strict Origin/Host validation (`0518` q1).
    if source == AuthSource::SessionCookie
        && let Err(err) = verify_same_origin(&headers)
    {
        return problem_response(&err.problem);
    }

    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("application/json"));

    let payload = if is_json {
        match Json::<Value>::from_request(req, &state).await {
            Ok(Json(v)) => v,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid JSON command payload: {rej}"),
                    "web-cmd",
                );
                return problem_response(&err.problem);
            }
        }
    } else {
        let form = match Form::<HashMap<String, String>>::from_request(req, &state).await {
            Ok(Form(f)) => f,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid form command payload: {rej}"),
                    "web-cmd",
                );
                return problem_response(&err.problem);
            }
        };
        let discovered_env = if matches!(
            contract_id.as_str(),
            "desk.create_work_item" | "desk.assign_work_item"
        ) {
            None
        } else {
            match state.backend.discover(&auth, "web", 3, "all").await {
                Ok(env) => Some(env),
                Err(err) => return problem_response(&err.problem),
            }
        };
        let discovered_op = discovered_env.as_ref().and_then(|env| {
            env.operations
                .iter()
                .find(|op| op.contract_id == contract_id)
        });
        let empty_catalog = TypeCatalog::default();
        let type_catalog = discovered_env
            .as_ref()
            .map(|env| &env.type_catalog)
            .unwrap_or(&empty_catalog);
        match form_to_command_payload(&contract_id, discovered_op, type_catalog, form) {
            Ok(v) => v,
            Err(err) => return problem_response(&err.problem),
        }
    };

    let redirect_target = match contract_id.split_once('.') {
        Some((schema, _)) if schema != "desk" && !schema.is_empty() => {
            format!("/web/apps/{schema}")
        }
        _ => "/web".to_string(),
    };

    let cmd_req = CommandRequest {
        contract_id,
        idempotency_key: IdempotencyKey(Uuid::now_v7().to_string()),
        payload,
    };

    match state.backend.execute_command(&auth, cmd_req).await {
        Ok(cmd_resp) => {
            let mut resp = Redirect::to(&redirect_target).into_response();
            if let Ok(token_hdr) =
                HeaderValue::from_str(&format_causal_token_header(cmd_resp.causal_token))
            {
                resp.headers_mut().insert(
                    header::HeaderName::from_static(COMMIT_TOKEN_HEADER),
                    token_hdr,
                );
            }
            resp
        }
        Err(err) => problem_response(&err.problem),
    }
}

fn coerce_form_value(
    key: &str,
    raw: &str,
    type_ref: &str,
    type_catalog: &TypeCatalog,
) -> Result<Value, Box<SurfaceError>> {
    type_catalog.coerce_arg(type_ref, raw).map_err(|err| {
        Box::new(SurfaceError::bad_request(
            format!("invalid value for '{key}': {}", err.problem.detail),
            "web-cmd",
        ))
    })
}

fn form_to_command_payload(
    contract_id: &str,
    discovered_op: Option<&DiscoveredOperation>,
    type_catalog: &TypeCatalog,
    form: HashMap<String, String>,
) -> Result<Value, Box<SurfaceError>> {
    match contract_id {
        "desk.create_work_item" => {
            let title = form
                .get("title")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    Box::new(SurfaceError::bad_request(
                        "Missing required form field 'title'",
                        "web-cmd",
                    ))
                })?;
            let priority = match form.get("priority").map(|s| s.trim()).filter(|s| !s.is_empty()) {
                Some(raw) => raw.parse::<i16>().map_err(|_| {
                    Box::new(SurfaceError::bad_request(
                        "Invalid integer for 'priority'",
                        "web-cmd",
                    ))
                })?,
                None => 2,
            };
            Ok(json!({
                "title": title,
                "priority": priority,
            }))
        }
        "desk.assign_work_item" => {
            let work_item_id = form
                .get("work_item_id")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    Box::new(SurfaceError::bad_request(
                        "Missing required form field 'work_item_id'",
                        "web-cmd",
                    ))
                })?;
            let assignee = form
                .get("assignee")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    Box::new(SurfaceError::bad_request(
                        "Missing required form field 'assignee'",
                        "web-cmd",
                    ))
                })?;
            let expected_ledger_seq = match form
                .get("expected_ledger_seq")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                Some(raw) => raw.parse::<i64>().map_err(|_| {
                    Box::new(SurfaceError::bad_request(
                        "Invalid integer for 'expected_ledger_seq'",
                        "web-cmd",
                    ))
                })?,
                None => 1,
            };
            Ok(json!({
                "work_item_id": work_item_id,
                "assignee": assignee,
                "expected_ledger_seq": expected_ledger_seq,
            }))
        }
        _ => {
            let arg_types: HashMap<&str, &str> = discovered_op
                .map(|op| {
                    op.arg_specs
                        .iter()
                        .map(|spec| (spec.name.as_str(), spec.type_ref.as_str()))
                        .collect()
                })
                .unwrap_or_default();

            let mut map = Map::new();
            for (k, v) in form {
                let type_ref = arg_types.get(k.as_str()).copied().unwrap_or("text");
                let coerced = coerce_form_value(&k, &v, type_ref, type_catalog)?;
                map.insert(k, coerced);
            }
            Ok(Value::Object(map))
        }
    }
}

#[derive(Debug, Deserialize)]
struct EventsQuery {
    schema: Option<String>,
}

struct WebSseState {
    backend: Arc<dyn SurfaceBackend>,
    auth: AuthContext,
    schema: String,
    coalesced: Pin<Box<dyn futures_util::Stream<Item = CoalescedEvent> + Send + 'static>>,
    evict_watch: tokio::sync::broadcast::Receiver<(pgaaf_foundation::PrincipalId, i64)>,
    pending: VecDeque<Event>,
    terminated: bool,
}

fn poll_pending_eviction(
    rx: &mut tokio::sync::broadcast::Receiver<(pgaaf_foundation::PrincipalId, i64)>,
    principal_id: pgaaf_foundation::PrincipalId,
    auth_epoch: i64,
) -> Option<i64> {
    loop {
        match rx.try_recv() {
            Ok((pid, epoch)) if pid == principal_id && epoch > auth_epoch => return Some(epoch),
            Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => continue,
            Err(_) => return None,
        }
    }
}

async fn next_matching_eviction(
    rx: &mut tokio::sync::broadcast::Receiver<(pgaaf_foundation::PrincipalId, i64)>,
    principal_id: pgaaf_foundation::PrincipalId,
    auth_epoch: i64,
) -> i64 {
    loop {
        match rx.recv().await {
            Ok((pid, epoch)) if pid == principal_id && epoch > auth_epoch => return epoch,
            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                std::future::pending::<()>().await;
            }
        }
    }
}

fn sse_terminal_error_event(st: &mut WebSseState, err: &SurfaceError) -> Option<Event> {
    match err.problem.status {
        401 | 403 => {
            st.terminated = true;
            let html = render_session_lost_fragment(&err.problem.title).into_string();
            Some(Event::default().event("revoked").data(html))
        }
        409 => {
            st.terminated = true;
            let html = render_revoked_fragment(st.auth.policy_epoch).into_string();
            Some(Event::default().event("revoked").data(html))
        }
        _ => None,
    }
}

async fn handle_web_events(
    State(state): State<WebSurfaceState>,
    Query(params): Query<EventsQuery>,
    headers: HeaderMap,
) -> Response {
    let (auth, _) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    let schema = params
        .schema
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("desk")
        .to_string();

    let envelope = match state.backend.discover(&auth, "web", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };
    if !envelope.discovered_schemas().iter().any(|s| s == &schema) {
        let err = SurfaceError::not_found(
            format!("No discovered operations for schema '{schema}'"),
            "web-events",
        );
        return problem_response(&err.problem);
    }

    let events_rx = match state
        .backend
        .subscribe_events(&auth, DEFAULT_EVENTS_CONTRACT)
        .await
    {
        Ok(rx) => rx,
        Err(err) => return problem_response(&err.problem),
    };
    let evictions_rx = state.backend.subscribe_policy_evictions();
    let evict_watch = state.backend.subscribe_policy_evictions();

    let coalesced = Box::pin(coalesce_event_stream(
        auth.principal_id,
        auth.policy_epoch,
        events_rx,
        evictions_rx,
        COALESCE_WINDOW,
    ));

    let init = WebSseState {
        backend: state.backend,
        auth,
        schema,
        coalesced,
        evict_watch,
        pending: VecDeque::new(),
        terminated: false,
    };

    let sse_stream = stream::unfold(init, |mut st| async move {
        if st.terminated {
            return None;
        }
        if let Some(policy_epoch) =
            poll_pending_eviction(&mut st.evict_watch, st.auth.principal_id, st.auth.policy_epoch)
        {
            st.pending.clear();
            st.terminated = true;
            let html = render_revoked_fragment(policy_epoch).into_string();
            return Some((Ok::<Event, Infallible>(Event::default().event("revoked").data(html)), st));
        }
        if let Some(ev) = st.pending.pop_front() {
            return Some((Ok::<Event, Infallible>(ev), st));
        }

        let schema_prefix = format!("{}.", st.schema);

        loop {
            match st.coalesced.next().await {
                Some(CoalescedEvent::Revoked { policy_epoch }) => {
                    st.terminated = true;
                    let html = render_revoked_fragment(policy_epoch).into_string();
                    let ev = Event::default().event("revoked").data(html);
                    return Some((Ok(ev), st));
                }
                Some(CoalescedEvent::Delta(batch)) => {
                    let matched: Vec<_> = batch
                        .into_iter()
                        .filter(|ev| {
                            ev.tenant_id == st.auth.tenant_id
                                && ev.app_instance_id == st.auth.app_instance_id
                                && ev.contract_id.starts_with(&schema_prefix)
                        })
                        .collect();
                    if matched.is_empty() {
                        continue;
                    }

                    let after_token = matched.iter().rev().find_map(|e| e.causal_token);
                    let summary = format!(
                        "Coalesced {} event(s): {}",
                        matched.len(),
                        matched
                            .last()
                            .map(|e| e.contract_id.as_str())
                            .unwrap_or("update")
                    );

                    let refresh_fut = async {
                        let envelope = st.backend.discover(&st.auth, "web", 3, "all").await?;
                        if st.schema == "desk" {
                            let query_res = st
                                .backend
                                .execute_query(
                                    &st.auth,
                                    QueryRequest {
                                        contract_id: LIST_WORK_ITEMS_CONTRACT.to_string(),
                                        params: json!({}),
                                        causal_token: after_token,
                                        resource_key: None,
                                    },
                                )
                                .await?;
                            let items = WorkItemRow::from_json_list(&query_res.payload);
                            let board_html = render_board(&items).into_string();
                            let strip_html = render_state_strip(
                                &envelope,
                                items.len(),
                                query_res.causal_token.or(after_token),
                                &summary,
                            )
                            .into_string();
                            return Ok::<Option<(Event, Event)>, SurfaceError>(Some((
                                Event::default().event("board").data(board_html),
                                Event::default().event("state").data(strip_html),
                            )));
                        }

                        let Some(list_op) = envelope.default_list_query(&st.schema) else {
                            return Ok(None);
                        };
                        let query_res = st
                            .backend
                            .execute_query(
                                &st.auth,
                                QueryRequest {
                                    contract_id: list_op.contract_id.clone(),
                                    params: json!({}),
                                    causal_token: after_token,
                                    resource_key: None,
                                },
                            )
                            .await?;
                        let (_, rows) = json_to_generic_table(&query_res.payload);
                        let app_html = render_app_region(
                            &envelope,
                            &st.schema,
                            &list_op.contract_id,
                            &query_res.payload,
                        )
                        .into_string();
                        let strip_html = render_state_strip(
                            &envelope,
                            rows.len(),
                            query_res.causal_token.or(after_token),
                            &summary,
                        )
                        .into_string();
                        Ok(Some((
                            Event::default().event("app").data(app_html),
                            Event::default().event("state").data(strip_html),
                        )))
                    };

                    let evict_result = tokio::select! {
                        biased;
                        policy_epoch = next_matching_eviction(&mut st.evict_watch, st.auth.principal_id, st.auth.policy_epoch) => {
                            Err(policy_epoch)
                        }
                        res = refresh_fut => Ok(res),
                    };

                    match evict_result {
                        Err(policy_epoch) => {
                            st.pending.clear();
                            st.terminated = true;
                            let html = render_revoked_fragment(policy_epoch).into_string();
                            return Some((Ok(Event::default().event("revoked").data(html)), st));
                        }
                        Ok(Ok(Some((primary_ev, state_ev)))) => {
                            if let Some(policy_epoch) = poll_pending_eviction(
                                &mut st.evict_watch,
                                st.auth.principal_id,
                                st.auth.policy_epoch,
                            ) {
                                st.pending.clear();
                                st.terminated = true;
                                let html = render_revoked_fragment(policy_epoch).into_string();
                                return Some((Ok(Event::default().event("revoked").data(html)), st));
                            }
                            st.pending.push_back(state_ev);
                            return Some((Ok(primary_ev), st));
                        }
                        Ok(Ok(None)) => continue,
                        Ok(Err(err)) => {
                            if let Some(ev) = sse_terminal_error_event(&mut st, &err) {
                                return Some((Ok(ev), st));
                            }
                            continue;
                        }
                    }
                }
                None => return None,
            }
        }
    });

    Sse::new(sse_stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}


#[cfg(test)]
mod router_tests {
    use super::*;
    use pgaaf_foundation::OperationArgSpec;

    #[test]
    fn desk_unassign_form_coerces_expected_ledger_seq_as_integer() {
        let op = DiscoveredOperation {
            contract_id: "desk.unassign_work_item".to_string(),
            schema: "desk".to_string(),
            proc: "unassign_work_item".to_string(),
            primitive: "command".to_string(),
            summary: "Unassign work item".to_string(),
            args: "(p_idempotency_key text, p_work_item_id uuid, p_expected_ledger_seq bigint)"
                .to_string(),
            arg_specs: vec![
                OperationArgSpec {
                    name: "work_item_id".to_string(),
                    type_ref: "uuid".to_string(),
                    required: true,
                },
                OperationArgSpec {
                    name: "expected_ledger_seq".to_string(),
                    type_ref: "bigint".to_string(),
                    required: true,
                },
            ],
            returns: "runtime.strict_command_receipt_v1".to_string(),
            idempotent: true,
            read_only: false,
            is_resource: false,
            resource_key_columns: vec![],
            is_task: true,
            mcp_tier: "core".to_string(),
        };
        let mut form = HashMap::new();
        let id = Uuid::now_v7().to_string();
        form.insert("work_item_id".to_string(), id.clone());
        form.insert("expected_ledger_seq".to_string(), "2".to_string());

        let payload = form_to_command_payload(
            "desk.unassign_work_item",
            Some(&op),
            &TypeCatalog::default(),
            form,
        )
        .expect("unassign form payload must coerce cleanly");
        assert_eq!(payload["work_item_id"], json!(id));
        assert_eq!(payload["expected_ledger_seq"], json!(2));
    }
}
