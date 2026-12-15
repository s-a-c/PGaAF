use crate::codec::{
    RendererToAgentEnvelope, decode_and_validate_action, project_components,
    project_components_for_schema, project_create_surface, project_create_surface_for_schema,
    project_delete_surface, project_delete_surface_for_schema, project_records_data_model,
    project_work_items_data_model, surface_id_for_schema, to_canonical_json,
};
use axum::Router;
use axum::extract::{Json, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use futures_util::{StreamExt, stream};
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, AuthContext, BearerTokenVerifier, COMMIT_TOKEN_HEADER, CoalescedEvent,
    CommandRequest, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER, POLICY_EPOCH_HEADER, ProblemDetails,
    QueryRequest, SurfaceBackend, SurfaceError, coalesce_event_stream, format_causal_token_header,
    parse_causal_token_header,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::VecDeque;
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

const COALESCE_WINDOW: Duration = Duration::from_millis(50);
const DEFAULT_EVENTS_CONTRACT: &str = "all";
const LIST_WORK_ITEMS_CONTRACT: &str = "desk.list_work_items";

/// Deep-module state for `crates/surfaces/a2ui` (`0519` q2).
#[derive(Clone)]
pub struct A2uiSurfaceState {
    pub backend: Arc<dyn SurfaceBackend>,
    pub verifier: Arc<dyn BearerTokenVerifier>,
}

/// Builds the Wave 3 Google A2UI v1.0 Axum router mounted under `/v3/a2ui/*` (`0519` q2).
pub fn build_a2ui_router(state: A2uiSurfaceState) -> Router {
    Router::new()
        .route("/v3/a2ui/stream", get(handle_a2ui_stream))
        .route("/v3/a2ui/action", post(handle_a2ui_action))
        .with_state(state)
}

fn problem_response(problem: &ProblemDetails) -> Response {
    let status = StatusCode::from_u16(problem.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = serde_json::to_string(problem).unwrap_or_else(|_| {
        r#"{"type":"urn:pgaaf:error:internal","title":"Internal Error","status":500}"#.to_string()
    });
    (
        status,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        )],
        body,
    )
        .into_response()
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))?
        .trim();
    if token.is_empty() { None } else { Some(token) }
}

async fn authenticate_bearer(
    state: &A2uiSurfaceState,
    headers: &HeaderMap,
) -> Result<AuthContext, Box<SurfaceError>> {
    let Some(token) = extract_bearer_token(headers) else {
        return Err(Box::new(SurfaceError::unauthorized(
            "Missing Authorization Bearer token",
            "a2ui-auth",
        )));
    };
    state
        .verifier
        .verify_bearer_token(token)
        .await
        .map_err(Box::new)
}

#[derive(Debug, Default, Deserialize)]
struct A2uiStreamQuery {
    schema: Option<String>,
}

fn has_no_required_args(args: &str) -> bool {
    let inner = args
        .trim()
        .strip_prefix('(')
        .unwrap_or(args.trim());
    let inner = inner.strip_suffix(')').unwrap_or(inner).trim();
    inner.is_empty()
}

fn find_default_list_query(discovery: &DiscoveryEnvelope, schema: &str) -> Option<String> {
    if schema == "desk" {
        return Some(LIST_WORK_ITEMS_CONTRACT.to_string());
    }
    discovery
        .operations
        .iter()
        .find(|op| {
            op.schema == schema
                && op.primitive == "query"
                && (!op.is_resource || op.resource_key_columns.is_empty())
                && has_no_required_args(&op.args)
        })
        .or_else(|| {
            discovery.operations.iter().find(|op| {
                op.schema == schema
                    && op.primitive == "query"
                    && has_no_required_args(&op.args)
            })
        })
        .or_else(|| {
            discovery.operations.iter().find(|op| {
                op.schema == schema
                    && op.primitive == "query"
                    && (!op.is_resource || op.resource_key_columns.is_empty())
            })
        })
        .map(|op| op.contract_id.clone())
}

struct A2uiSseState {
    backend: Arc<dyn SurfaceBackend>,
    auth: AuthContext,
    schema: String,
    list_contract_id: Option<String>,
    coalesced: Pin<Box<dyn futures_util::Stream<Item = CoalescedEvent> + Send + 'static>>,
    pending: VecDeque<Event>,
    terminated: bool,
}

async fn handle_a2ui_stream(
    State(state): State<A2uiSurfaceState>,
    Query(query): Query<A2uiStreamQuery>,
    headers: HeaderMap,
) -> Response {
    let auth = match authenticate_bearer(&state, &headers).await {
        Ok(ctx) => ctx,
        Err(err) => return problem_response(&err.problem),
    };

    let schema = query
        .schema
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("desk")
        .to_string();

    let initial_after_token = match headers
        .get(AFTER_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        Some(raw) => match parse_causal_token_header(raw) {
            Ok(tok) => Some(tok),
            Err(msg) => {
                let err = SurfaceError::bad_request(msg, "a2ui-stream");
                return problem_response(&err.problem);
            }
        },
        None => None,
    };

    let discovery = match state.backend.discover(&auth, "a2ui", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };

    if schema != "desk" && !discovery.operations.iter().any(|op| op.schema == schema) {
        let err = SurfaceError::not_found(
            format!("No discovered A2UI operations for schema '{schema}'"),
            "a2ui-stream",
        );
        return problem_response(&err.problem);
    }

    let list_contract_id = find_default_list_query(&discovery, &schema);
    let (query_payload, query_token, query_policy_epoch) = if let Some(ref cid) = list_contract_id {
        match state
            .backend
            .execute_query(
                &auth,
                QueryRequest {
                    contract_id: cid.clone(),
                    params: json!({}),
                    causal_token: initial_after_token,
                    resource_key: None,
                },
            )
            .await
        {
            Ok(res) => (res.payload, res.causal_token, res.policy_epoch),
            Err(err) => return problem_response(&err.problem),
        }
    } else {
        (json!([]), None, discovery.policy_epoch)
    };

    let events_rx = match state
        .backend
        .subscribe_events(&auth, DEFAULT_EVENTS_CONTRACT)
        .await
    {
        Ok(rx) => rx,
        Err(err) => return problem_response(&err.problem),
    };
    let evictions_rx = state.backend.subscribe_policy_evictions();

    let (create_frame, components_frame, data_frame) = if schema == "desk" {
        let create = project_create_surface(&discovery);
        let components = project_components(&discovery);
        let data = match project_work_items_data_model(
            &query_payload,
            query_token.or(initial_after_token),
            query_policy_epoch,
        ) {
            Ok(frame) => frame,
            Err(err) => return problem_response(&err.problem),
        };
        (create, components, data)
    } else {
        let surface_id = surface_id_for_schema(&schema);
        let create = project_create_surface_for_schema(&discovery, &schema);
        let components = project_components_for_schema(&discovery, &schema);
        let data = match project_records_data_model(
            &surface_id,
            &query_payload,
            query_token.or(initial_after_token),
            query_policy_epoch,
        ) {
            Ok(frame) => frame,
            Err(err) => return problem_response(&err.problem),
        };
        (create, components, data)
    };

    let mut initial_events = VecDeque::with_capacity(3);
    for frame in [&create_frame, &components_frame, &data_frame] {
        let Ok(data) = to_canonical_json(frame) else {
            let err = SurfaceError::bad_request("Failed to serialize A2UI frame", "a2ui-stream");
            return problem_response(&err.problem);
        };
        initial_events.push_back(Event::default().event("a2ui").data(data));
    }

    let coalesced = Box::pin(coalesce_event_stream(
        auth.principal_id,
        auth.policy_epoch,
        events_rx,
        evictions_rx,
        COALESCE_WINDOW,
    ));

    let init = A2uiSseState {
        backend: state.backend,
        auth,
        schema,
        list_contract_id,
        coalesced,
        pending: initial_events,
        terminated: false,
    };

    let sse_stream = stream::unfold(init, |mut st| async move {
        if let Some(ev) = st.pending.pop_front() {
            return Some((Ok::<Event, Infallible>(ev), st));
        }
        if st.terminated {
            return None;
        }

        loop {
            match st.coalesced.next().await {
                Some(CoalescedEvent::Revoked { policy_epoch }) => {
                    st.terminated = true;
                    let reason = format!("policy_epoch advanced to {policy_epoch}");
                    let delete_frame = if st.schema == "desk" {
                        project_delete_surface(reason.clone())
                    } else {
                        project_delete_surface_for_schema(&st.schema, reason.clone())
                    };
                    let delete_json = to_canonical_json(&delete_frame).unwrap_or_else(|_| {
                        let fallback_surface_id = surface_id_for_schema(&st.schema);
                        format!(
                            r#"{{"agent_to_renderer":{{"deleteSurface":{{"surfaceId":"{fallback_surface_id}"}}}},"version":"1.0"}}"#
                        )
                    });
                    let delete_ev = Event::default().event("a2ui").data(delete_json);
                    let revoked_payload = json!({
                        "reason": reason,
                        "policyEpoch": policy_epoch,
                    });
                    let revoked_ev = Event::default()
                        .event("revoked")
                        .data(revoked_payload.to_string());
                    st.pending.push_back(revoked_ev);
                    return Some((Ok(delete_ev), st));
                }
                Some(CoalescedEvent::Delta(batch)) => {
                    let matched: Vec<_> = batch
                        .into_iter()
                        .filter(|ev| {
                            ev.tenant_id == st.auth.tenant_id
                                && ev.app_instance_id == st.auth.app_instance_id
                        })
                        .collect();
                    if matched.is_empty() {
                        continue;
                    }

                    let after_token = matched.iter().rev().find_map(|e| e.causal_token);
                    let Some(ref cid) = st.list_contract_id else {
                        continue;
                    };
                    let Ok(query_res) = st
                        .backend
                        .execute_query(
                            &st.auth,
                            QueryRequest {
                                contract_id: cid.clone(),
                                params: json!({}),
                                causal_token: after_token,
                                resource_key: None,
                            },
                        )
                        .await
                    else {
                        continue;
                    };

                    let frame_res = if st.schema == "desk" {
                        project_work_items_data_model(
                            &query_res.payload,
                            query_res.causal_token.or(after_token),
                            query_res.policy_epoch,
                        )
                    } else {
                        let surface_id = surface_id_for_schema(&st.schema);
                        project_records_data_model(
                            &surface_id,
                            &query_res.payload,
                            query_res.causal_token.or(after_token),
                            query_res.policy_epoch,
                        )
                    };
                    let Ok(frame) = frame_res else {
                        continue;
                    };
                    let Ok(data) = to_canonical_json(&frame) else {
                        continue;
                    };
                    let ev = Event::default().event("a2ui").data(data);
                    return Some((Ok(ev), st));
                }
                None => return None,
            }
        }
    });

    Sse::new(sse_stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn handle_a2ui_action(
    State(state): State<A2uiSurfaceState>,
    headers: HeaderMap,
    Json(envelope): Json<RendererToAgentEnvelope>,
) -> Response {
    let auth = match authenticate_bearer(&state, &headers).await {
        Ok(ctx) => ctx,
        Err(err) => return problem_response(&err.problem),
    };

    let discovery = match state.backend.discover(&auth, "a2ui", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };

    let header_idem = headers
        .get(IDEMPOTENCY_KEY_HEADER)
        .and_then(|v| v.to_str().ok());
    let header_after = headers
        .get(AFTER_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok());

    let validated =
        match decode_and_validate_action(&envelope, &discovery, header_idem, header_after) {
            Ok(v) => v,
            Err(err) => return problem_response(&err.problem),
        };

    let action_schema = validated
        .contract_id
        .split_once('.')
        .map(|(s, _)| s)
        .unwrap_or("desk")
        .to_string();

    let cmd_res = match state
        .backend
        .execute_command(
            &auth,
            CommandRequest {
                contract_id: validated.contract_id,
                idempotency_key: validated.idempotency_key,
                payload: validated.args,
            },
        )
        .await
    {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    let list_cid = find_default_list_query(&discovery, &action_schema);
    let refreshed_items = if let Some(cid) = list_cid {
        match state
            .backend
            .execute_query(
                &auth,
                QueryRequest {
                    contract_id: cid,
                    params: json!({}),
                    causal_token: Some(cmd_res.causal_token),
                    resource_key: None,
                },
            )
            .await
        {
            Ok(q) => q.payload,
            Err(_) => json!([]),
        }
    } else {
        json!([])
    };

    let frame = if action_schema == "desk" {
        match project_work_items_data_model(
            &refreshed_items,
            Some(cmd_res.causal_token),
            cmd_res.policy_epoch,
        ) {
            Ok(f) => f,
            Err(err) => return problem_response(&err.problem),
        }
    } else {
        match project_records_data_model(
            &validated.surface_id,
            &refreshed_items,
            Some(cmd_res.causal_token),
            cmd_res.policy_epoch,
        ) {
            Ok(f) => f,
            Err(err) => return problem_response(&err.problem),
        }
    };

    let body = match to_canonical_json(&frame) {
        Ok(json_str) => json_str,
        Err(e) => {
            let err = SurfaceError::bad_request(
                format!("Failed to serialize A2UI response frame: {e}"),
                "a2ui-action",
            );
            return problem_response(&err.problem);
        }
    };

    let mut resp = (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )],
        body,
    )
        .into_response();

    let commit_token_str = format_causal_token_header(cmd_res.causal_token);
    if let Ok(val) = HeaderValue::from_str(&commit_token_str) {
        resp.headers_mut()
            .insert(HeaderName::from_static(COMMIT_TOKEN_HEADER), val);
    }
    if let Ok(val) = HeaderValue::from_str(&cmd_res.policy_epoch.to_string()) {
        resp.headers_mut()
            .insert(HeaderName::from_static(POLICY_EPOCH_HEADER), val);
    }

    resp
}
