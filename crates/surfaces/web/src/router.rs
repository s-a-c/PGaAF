use crate::auth::{AuthSource, build_session_cookie_header, extract_token, verify_same_origin};
use crate::views::{
    ConflictDialogProps, WorkItemRow, render_app_region, render_atelier_preview_fragment,
    render_board, render_conflict_dialog, render_generic_app_page,
    render_generic_app_page_with_conflict, render_login_page, render_revoked_fragment,
    render_session_lost_fragment, render_state_strip, render_variant_a_page,
    render_variant_a_page_with_conflict,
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
    AFTER_TOKEN_HEADER, AuthContext, BearerTokenVerifier, COMMIT_TOKEN_HEADER, CausalToken,
    CoalescedEvent, CommandRequest, DiscoveredOperation, EventNotification, FormaPreviewRequest,
    FormaPreviewResult, LAST_EVENT_ID_HEADER, ProblemDetails, QueryRequest, SseBackfillCursor,
    SurfaceBackend, SurfaceError, TypeCatalog, advance_causal_token, coalesce_event_stream,
    format_causal_token_header, json_to_generic_table, parse_causal_token_header,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

const COALESCE_WINDOW: Duration = Duration::from_millis(50);
const DEFAULT_EVENTS_CONTRACT: &str = "all";
const LIST_WORK_ITEMS_CONTRACT: &str = "desk.list_work_items";
const ATELIER_PREVIEW_MAX_BODY_BYTES: usize = 256 * 1024;
const MAX_SSE_BACKFILL_EVENTS: u32 = 256;
const PRECONDITION_CONFLICT_TYPE: &str = "urn:pgaaf:error:precondition-conflict";
const POLICY_EPOCH_STALE_TYPE: &str = "urn:pgaaf:error:policy-epoch-stale";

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
    if let Some(secs) = problem.effective_retry_after_secs()
        && let Ok(val) = HeaderValue::from_str(&secs.to_string())
    {
        resp.headers_mut().insert(header::RETRY_AFTER, val);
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

#[derive(Debug, Default, Deserialize)]
struct WebPageQuery {
    after_token: Option<String>,
}

fn resolve_web_after_token(headers: &HeaderMap, query: &WebPageQuery) -> Option<CausalToken> {
    let hdr_tok = headers
        .get(AFTER_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| parse_causal_token_header(s).ok());
    let qry_tok = query
        .after_token
        .as_deref()
        .and_then(|s| parse_causal_token_header(s).ok());
    advance_causal_token(hdr_tok, qry_tok)
}

async fn handle_web_index(
    State(state): State<WebSurfaceState>,
    Query(query): Query<WebPageQuery>,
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

    let envelope = match state.backend.discover(&auth, "web", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };

    let causal_token = resolve_web_after_token(&headers, &query);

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
    after_token: Option<CausalToken>,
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
                    causal_token: after_token,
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
    Query(query): Query<WebPageQuery>,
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

    let after_token = resolve_web_after_token(&headers, &query);
    render_app_page(state.backend.as_ref(), &auth, &schema, after_token, None).await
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
            None,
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

    let accepts_json = is_json
        || headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|a| a.to_ascii_lowercase().contains("application/json"));

    let mut submitted_form: Option<HashMap<String, String>> = None;
    let mut idempotency_key: Option<String> = None;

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
        let mut form = match Form::<HashMap<String, String>>::from_request(req, &state).await {
            Ok(Form(f)) => f,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid form command payload: {rej}"),
                    "web-cmd",
                );
                return problem_response(&err.problem);
            }
        };
        idempotency_key = form
            .remove("idempotency_key")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        submitted_form = Some(form.clone());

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
        contract_id: contract_id.clone(),
        idempotency_key: IdempotencyKey(
            idempotency_key.unwrap_or_else(|| Uuid::now_v7().to_string()),
        ),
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
        Err(err)
            if !accepts_json
                && err.problem.status == StatusCode::CONFLICT.as_u16()
                && err.problem.r#type == PRECONDITION_CONFLICT_TYPE =>
        {
            render_conflict_page_response(
                state.backend.as_ref(),
                &auth,
                &contract_id,
                &redirect_target,
                &err.problem,
                submitted_form.as_ref(),
            )
            .await
        }
        Err(err) => problem_response(&err.problem),
    }
}

fn command_takes_expected_ledger_seq(
    contract_id: &str,
    discovered_op: Option<&DiscoveredOperation>,
) -> bool {
    if contract_id == "desk.assign_work_item" {
        return true;
    }
    if contract_id == "desk.create_work_item" {
        return false;
    }
    discovered_op.is_some_and(|op| {
        op.arg_specs
            .iter()
            .any(|spec| spec.name == "expected_ledger_seq")
            || op.args.contains("expected_ledger_seq")
    })
}

async fn render_conflict_page_response(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    contract_id: &str,
    reload_href: &str,
    problem: &ProblemDetails,
    submitted_form: Option<&HashMap<String, String>>,
) -> Response {
    let envelope = match backend.discover(auth, "web", 3, "all").await {
        Ok(env) => env,
        Err(_) => return problem_response(problem),
    };

    let schema = contract_id
        .split_once('.')
        .map(|(s, _)| s)
        .filter(|s| !s.is_empty())
        .unwrap_or("desk");

    let discovered_op = envelope
        .operations
        .iter()
        .find(|op| op.contract_id == contract_id);

    let conflict = problem.conflict.as_ref();
    let can_reapply = conflict.and_then(|c| c.server_head.as_ref()).is_some()
        && command_takes_expected_ledger_seq(contract_id, discovered_op);

    let mut reapply_fields: Vec<(String, String)> = Vec::new();
    if can_reapply
        && let Some(c) = conflict
    {
        if let Some(form) = submitted_form {
            let mut entries: Vec<(&String, &String)> = form
                .iter()
                .filter(|(k, _)| k.as_str() != "idempotency_key" && k.as_str() != "expected_ledger_seq")
                .collect();
            entries.sort_by_key(|(a, _)| *a);
            for (k, v) in entries {
                reapply_fields.push((k.clone(), v.clone()));
            }
        }
        reapply_fields.push((
            "expected_ledger_seq".to_string(),
            c.actual_ledger_seq.to_string(),
        ));
    }

    let fresh_idempotency_key = Uuid::now_v7().to_string();
    let dialog = render_conflict_dialog(&ConflictDialogProps {
        contract_id,
        reload_href,
        detail: &problem.detail,
        conflict,
        can_reapply,
        reapply_fields: &reapply_fields,
        fresh_idempotency_key: &fresh_idempotency_key,
    });

    if schema == "desk" {
        let query_res = match backend
            .execute_query(
                auth,
                QueryRequest {
                    contract_id: LIST_WORK_ITEMS_CONTRACT.to_string(),
                    params: json!({}),
                    causal_token: None,
                    resource_key: None,
                },
            )
            .await
        {
            Ok(res) => res,
            Err(_) => return problem_response(problem),
        };
        let items = WorkItemRow::from_json_list(&query_res.payload);
        return (
            StatusCode::CONFLICT,
            render_variant_a_page_with_conflict(&envelope, &items, query_res.causal_token, Some(dialog)),
        )
            .into_response();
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
            Err(_) => return problem_response(problem),
        }
    } else {
        (None, json!([]), None, None)
    };

    (
        StatusCode::CONFLICT,
        render_generic_app_page_with_conflict(
            &envelope,
            schema,
            list_contract_id,
            &payload,
            causal_token,
            query_error.as_deref(),
            None,
            Some(dialog),
        ),
    )
        .into_response()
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

fn batch_max_event_id(events: &[EventNotification]) -> Option<String> {
    events
        .iter()
        .filter_map(|ev| Some((ev.outbox_seq?, ev.causal_token?)))
        .max_by_key(|(seq, _)| *seq)
        .map(|(seq, tok)| format!("{}:{}:{}", tok.timeline_id, tok.lsn, seq))
}

struct WebSseState {
    backend: Arc<dyn SurfaceBackend>,
    auth: AuthContext,
    schema: String,
    coalesced: Pin<Box<dyn futures_util::Stream<Item = CoalescedEvent> + Send + 'static>>,
    evict_watch: tokio::sync::broadcast::Receiver<(pgaaf_foundation::PrincipalId, i64)>,
    seen_seqs: HashSet<i64>,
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
            Ok((pid, _)) if pid.0.is_nil() => return Some(auth_epoch + 1),
            Ok((pid, epoch)) if pid == principal_id && epoch > auth_epoch => return Some(epoch),
            Ok(_) => continue,
            Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {
                return Some(auth_epoch + 1);
            }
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
            Ok((pid, _)) if pid.0.is_nil() => return auth_epoch + 1,
            Ok((pid, epoch)) if pid == principal_id && epoch > auth_epoch => return epoch,
            Ok(_) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => return auth_epoch + 1,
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
        409 if err.problem.r#type == POLICY_EPOCH_STALE_TYPE => {
            st.terminated = true;
            let html = render_revoked_fragment(st.auth.policy_epoch).into_string();
            Some(Event::default().event("revoked").data(html))
        }
        _ => None,
    }
}

async fn render_web_sse_refresh(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    schema: &str,
    after_token: Option<pgaaf_foundation::CausalToken>,
    summary: &str,
    event_id: Option<&str>,
) -> Result<Option<(Event, Event)>, Box<SurfaceError>> {
    let envelope = backend
        .discover(auth, "web", 3, "all")
        .await
        .map_err(Box::new)?;
    let (mut primary_ev, mut state_ev) = if schema == "desk" {
        let query_res = backend
            .execute_query(
                auth,
                QueryRequest {
                    contract_id: LIST_WORK_ITEMS_CONTRACT.to_string(),
                    params: json!({}),
                    causal_token: after_token,
                    resource_key: None,
                },
            )
            .await
            .map_err(Box::new)?;
        let items = WorkItemRow::from_json_list(&query_res.payload);
        let board_html = render_board(&items).into_string();
        let strip_html = render_state_strip(
            &envelope,
            items.len(),
            query_res.causal_token.or(after_token),
            summary,
        )
        .into_string();
        (
            Event::default().event("board").data(board_html),
            Event::default().event("state").data(strip_html),
        )
    } else {
        let Some(list_op) = envelope.default_list_query(schema) else {
            return Ok(None);
        };
        let query_res = backend
            .execute_query(
                auth,
                QueryRequest {
                    contract_id: list_op.contract_id.clone(),
                    params: json!({}),
                    causal_token: after_token,
                    resource_key: None,
                },
            )
            .await
            .map_err(Box::new)?;
        let (_, rows) = json_to_generic_table(&query_res.payload);
        let app_html =
            render_app_region(&envelope, schema, &list_op.contract_id, &query_res.payload)
                .into_string();
        let strip_html = render_state_strip(
            &envelope,
            rows.len(),
            query_res.causal_token.or(after_token),
            summary,
        )
        .into_string();
        (
            Event::default().event("app").data(app_html),
            Event::default().event("state").data(strip_html),
        )
    };

    if let Some(id) = event_id {
        primary_ev = primary_ev.id(id);
        state_ev = state_ev.id(id);
    }
    Ok(Some((primary_ev, state_ev)))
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

    let cursor = match headers.get(LAST_EVENT_ID_HEADER) {
        Some(raw_hdr) => {
            let raw = raw_hdr.to_str().unwrap_or("");
            match SseBackfillCursor::parse(raw) {
                Ok(c) => Some(c),
                Err(msg) => {
                    let err = SurfaceError::bad_request(msg, "web-events");
                    return problem_response(&err.problem);
                }
            }
        }
        None => None,
    };

    let schema = params
        .schema
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("desk")
        .to_string();

    // Eviction-first, subscribe-before-query handoff (`ADR-069`).
    let evictions_rx = state.backend.subscribe_policy_evictions();
    let evict_watch = state.backend.subscribe_policy_evictions();
    let events_rx = match state
        .backend
        .subscribe_events(&auth, DEFAULT_EVENTS_CONTRACT)
        .await
    {
        Ok(rx) => rx,
        Err(err) => return problem_response(&err.problem),
    };

    let backfill = if let Some(ref cur) = cursor {
        match state
            .backend
            .read_sse_backfill(&auth, DEFAULT_EVENTS_CONTRACT, cur, MAX_SSE_BACKFILL_EVENTS)
            .await
        {
            Ok(res) => Some(res),
            Err(err) => return problem_response(&err.problem),
        }
    } else {
        if let Err(err) = state.backend.verify_policy_epoch(&auth).await {
            return problem_response(&err.problem);
        }
        None
    };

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

    let mut pending = VecDeque::new();
    let mut seen_seqs = HashSet::new();
    let schema_prefix = format!("{schema}.");

    if let Some(bf) = backfill {
        if bf.resync_required {
            let data = json!({
                "reason": bf.resync_reason.as_deref().unwrap_or("resync_required"),
                "server_tli": bf.server_tli,
                "latest_cursor": bf.latest_cursor,
            });
            pending.push_back(Event::default().event("resync").data(data.to_string()));
        } else {
            for ev in &bf.events {
                if let Some(seq) = ev.outbox_seq {
                    seen_seqs.insert(seq);
                }
            }
            let matched: Vec<EventNotification> = bf
                .events
                .into_iter()
                .filter(|ev| {
                    ev.tenant_id == auth.tenant_id
                        && ev.app_instance_id == auth.app_instance_id
                        && ev.contract_id.starts_with(&schema_prefix)
                })
                .collect();
            if !matched.is_empty() {
                let after_token = matched.iter().rev().find_map(|e| e.causal_token);
                let event_id = batch_max_event_id(&matched).or_else(|| {
                    (!bf.latest_cursor.is_empty()).then(|| bf.latest_cursor.clone())
                });
                let summary = format!(
                    "Backfilled {} event(s): {}",
                    matched.len(),
                    matched
                        .last()
                        .map(|e| e.contract_id.as_str())
                        .unwrap_or("update")
                );
                match render_web_sse_refresh(
                    state.backend.as_ref(),
                    &auth,
                    &schema,
                    after_token,
                    &summary,
                    event_id.as_deref(),
                )
                .await
                {
                    Ok(Some((primary_ev, state_ev))) => {
                        pending.push_back(primary_ev);
                        pending.push_back(state_ev);
                    }
                    Ok(None) => {}
                    Err(err) => return problem_response(&err.problem),
                }
            }
        }
    }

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
        seen_seqs,
        pending,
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
            let next_item = tokio::select! {
                biased;
                policy_epoch = next_matching_eviction(&mut st.evict_watch, st.auth.principal_id, st.auth.policy_epoch) => {
                    st.pending.clear();
                    st.terminated = true;
                    let html = render_revoked_fragment(policy_epoch).into_string();
                    return Some((Ok(Event::default().event("revoked").data(html)), st));
                }
                item = st.coalesced.next() => item,
            };
            match next_item {
                Some(CoalescedEvent::Revoked { policy_epoch }) => {
                    st.terminated = true;
                    let html = render_revoked_fragment(policy_epoch).into_string();
                    let ev = Event::default().event("revoked").data(html);
                    return Some((Ok(ev), st));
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
                Some(CoalescedEvent::Delta(batch)) => {
                    let matched: Vec<_> = batch
                        .into_iter()
                        .filter(|ev| {
                            ev.tenant_id == st.auth.tenant_id
                                && ev.app_instance_id == st.auth.app_instance_id
                                && ev.contract_id.starts_with(&schema_prefix)
                                && ev.outbox_seq.is_none_or(|seq| !st.seen_seqs.contains(&seq))
                        })
                        .collect();
                    if matched.is_empty() {
                        continue;
                    }

                    let event_id = batch_max_event_id(&matched);
                    let after_token = matched.iter().rev().find_map(|e| e.causal_token);
                    let summary = format!(
                        "Coalesced {} event(s): {}",
                        matched.len(),
                        matched
                            .last()
                            .map(|e| e.contract_id.as_str())
                            .unwrap_or("update")
                    );

                    let refresh_fut = render_web_sse_refresh(
                        st.backend.as_ref(),
                        &st.auth,
                        &st.schema,
                        after_token,
                        &summary,
                        event_id.as_deref(),
                    );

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

    #[tokio::test]
    async fn evict_watch_treats_wildcard_and_lagged_as_fail_closed_revocation() {
        let principal = pgaaf_foundation::PrincipalId(Uuid::now_v7());
        let other = pgaaf_foundation::PrincipalId(Uuid::now_v7());

        // 1. poll_pending_eviction: wildcard nil UUID -> auth_epoch + 1
        let (tx, mut rx) = tokio::sync::broadcast::channel(4);
        let _ = tx.send((pgaaf_foundation::PrincipalId(Uuid::nil()), i64::MAX));
        assert_eq!(poll_pending_eviction(&mut rx, principal, 5), Some(6));

        // 2. poll_pending_eviction: Lagged -> auth_epoch + 1
        let (tx_lag, mut rx_lag) = tokio::sync::broadcast::channel(1);
        let _ = tx_lag.send((other, 1));
        let _ = tx_lag.send((other, 2));
        assert_eq!(poll_pending_eviction(&mut rx_lag, principal, 5), Some(6));

        // 3. next_matching_eviction: wildcard nil UUID -> auth_epoch + 1
        let (tx2, mut rx2) = tokio::sync::broadcast::channel(4);
        let _ = tx2.send((pgaaf_foundation::PrincipalId(Uuid::nil()), i64::MAX));
        assert_eq!(next_matching_eviction(&mut rx2, principal, 7).await, 8);

        // 4. next_matching_eviction: Lagged -> auth_epoch + 1
        let (tx_lag2, mut rx_lag2) = tokio::sync::broadcast::channel(1);
        let _ = tx_lag2.send((other, 1));
        let _ = tx_lag2.send((other, 2));
        assert_eq!(next_matching_eviction(&mut rx_lag2, principal, 9).await, 10);
    }
}
