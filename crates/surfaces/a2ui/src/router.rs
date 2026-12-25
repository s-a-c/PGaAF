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
use pgaaf_foundation::sse_router::{
    COALESCE_WINDOW, MAX_SSE_BACKFILL_EVENTS, batch_max_event_id, next_matching_eviction,
    poll_pending_eviction,
};
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, AuthContext, BearerTokenVerifier, COMMIT_TOKEN_HEADER, CausalToken,
    CoalescedEvent, CommandRequest, DEFAULT_SSE_CONTRACT_ID, DiscoveryEnvelope, EventNotification,
    IDEMPOTENCY_KEY_HEADER, LAST_EVENT_ID_HEADER, POLICY_EPOCH_HEADER, PrincipalId, ProblemDetails,
    QueryRequest, SseBackfillCursor, SseBackfillResult, SurfaceBackend, SurfaceError,
    advance_causal_token, coalesce_event_stream, format_causal_token_header,
    parse_causal_token_header,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;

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

fn find_default_list_query(discovery: &DiscoveryEnvelope, schema: &str) -> Option<String> {
    if schema == "desk" {
        return Some(LIST_WORK_ITEMS_CONTRACT.to_string());
    }
    discovery
        .default_list_query(schema)
        .map(|op| op.contract_id.clone())
}

struct A2uiStreamInputs {
    schema: String,
    initial_after_token: Option<CausalToken>,
    cursor: Option<SseBackfillCursor>,
}

struct A2uiSseState {
    backend: Arc<dyn SurfaceBackend>,
    auth: AuthContext,
    schema: String,
    list_contract_id: Option<String>,
    coalesced: Pin<Box<dyn futures_util::Stream<Item = CoalescedEvent> + Send + 'static>>,
    evict_watch: tokio::sync::broadcast::Receiver<(PrincipalId, i64)>,
    seen_seqs: HashSet<i64>,
    pending: VecDeque<Event>,
    terminated: bool,
}

fn parse_a2ui_stream_inputs(
    query: &A2uiStreamQuery,
    headers: &HeaderMap,
) -> Result<A2uiStreamInputs, Box<SurfaceError>> {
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
        Some(raw) => Some(
            parse_causal_token_header(raw)
                .map_err(|msg| Box::new(SurfaceError::bad_request(msg, "a2ui-stream")))?,
        ),
        None => None,
    };

    let cursor = match headers.get(LAST_EVENT_ID_HEADER) {
        Some(raw_hdr) => {
            let raw = raw_hdr.to_str().unwrap_or("");
            Some(
                SseBackfillCursor::parse(raw)
                    .map_err(|msg| Box::new(SurfaceError::bad_request(msg, "a2ui-stream")))?,
            )
        }
        None => None,
    };

    Ok(A2uiStreamInputs {
        schema,
        initial_after_token,
        cursor,
    })
}

fn build_a2ui_revocation_events(schema: &str, policy_epoch: i64) -> (Event, Event) {
    let reason = format!("policy_epoch advanced to {policy_epoch}");
    let delete_frame = if schema == "desk" {
        project_delete_surface(reason.clone())
    } else {
        project_delete_surface_for_schema(schema, reason.clone())
    };
    let delete_json = to_canonical_json(&delete_frame).unwrap_or_else(|_| {
        let fallback_surface_id = surface_id_for_schema(schema);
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
    (delete_ev, revoked_ev)
}

fn project_a2ui_data_frame(
    schema: &str,
    payload: &Value,
    causal_token: Option<CausalToken>,
    policy_epoch: i64,
) -> Result<crate::codec::AgentToRendererEnvelope, Box<SurfaceError>> {
    if schema == "desk" {
        project_work_items_data_model(payload, causal_token, policy_epoch)
    } else {
        let surface_id = surface_id_for_schema(schema);
        project_records_data_model(&surface_id, payload, causal_token, policy_epoch)
    }
}

fn serialize_a2ui_frame(
    frame: &crate::codec::AgentToRendererEnvelope,
) -> Result<String, Box<SurfaceError>> {
    to_canonical_json(frame).map_err(|_| {
        Box::new(SurfaceError::bad_request(
            "Failed to serialize A2UI frame",
            "a2ui-stream",
        ))
    })
}

fn cursor_causal_token(raw: &str) -> Option<CausalToken> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cur = SseBackfillCursor::parse(trimmed).ok()?;
    let timeline_id = u32::try_from(cur.timeline_id).ok()?;
    Some(CausalToken {
        timeline_id,
        lsn: cur.lsn,
    })
}

async fn prepare_a2ui_backfill_frame(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    schema: &str,
    list_contract_id: Option<&str>,
    initial_after_token: Option<CausalToken>,
    bf: &SseBackfillResult,
    seen_seqs: &mut HashSet<i64>,
) -> Result<Option<Event>, Box<SurfaceError>> {
    for ev in &bf.events {
        if let Some(seq) = ev.outbox_seq {
            seen_seqs.insert(seq);
        }
    }
    let schema_prefix = format!("{schema}.");
    let matched: Vec<EventNotification> = bf
        .events
        .iter()
        .filter(|ev| {
            ev.tenant_id == auth.tenant_id
                && ev.app_instance_id == auth.app_instance_id
                && ev.contract_id.starts_with(&schema_prefix)
        })
        .cloned()
        .collect();
    let Some(cid) = list_contract_id else {
        return Ok(None);
    };
    if matched.is_empty() {
        return Ok(None);
    }

    let batch_event_id = batch_max_event_id(&matched);
    let mut after_token = initial_after_token;
    for ev in &matched {
        after_token = advance_causal_token(after_token, ev.causal_token);
    }
    if batch_event_id.is_none() {
        after_token = advance_causal_token(after_token, cursor_causal_token(&bf.latest_cursor));
    }
    let query_res = backend
        .execute_query(
            auth,
            QueryRequest {
                contract_id: cid.to_string(),
                params: json!({}),
                causal_token: after_token,
                resource_key: None,
            },
        )
        .await
        .map_err(Box::new)?;
    let data_frame = project_a2ui_data_frame(
        schema,
        &query_res.payload,
        query_res.causal_token.or(after_token),
        query_res.policy_epoch,
    )?;
    let data = serialize_a2ui_frame(&data_frame)?;
    let mut ev = Event::default().event("a2ui").data(data);
    let event_id =
        batch_event_id.or_else(|| (!bf.latest_cursor.is_empty()).then(|| bf.latest_cursor.clone()));
    if let Some(id) = event_id {
        ev = ev.id(id);
    }
    Ok(Some(ev))
}

async fn prepare_a2ui_bootstrap_frames(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    discovery: &DiscoveryEnvelope,
    schema: &str,
    list_contract_id: Option<&str>,
    initial_after_token: Option<CausalToken>,
    backfill: Option<&SseBackfillResult>,
) -> Result<VecDeque<Event>, Box<SurfaceError>> {
    let mut initial_events = VecDeque::with_capacity(4);
    if let Some(bf) = backfill
        && bf.resync_required
    {
        let resync_data = json!({
            "reason": bf.resync_reason.as_deref().unwrap_or("resync_required"),
            "server_tli": bf.server_tli,
            "latest_cursor": bf.latest_cursor,
        });
        initial_events.push_back(Event::default().event("resync").data(resync_data.to_string()));
    }

    let resync_fence = backfill.and_then(|bf| cursor_causal_token(&bf.latest_cursor));
    let bootstrap_after_token = advance_causal_token(initial_after_token, resync_fence);

    let (query_payload, query_token, query_policy_epoch) = if let Some(cid) = list_contract_id {
        let res = backend
            .execute_query(
                auth,
                QueryRequest {
                    contract_id: cid.to_string(),
                    params: json!({}),
                    causal_token: bootstrap_after_token,
                    resource_key: None,
                },
            )
            .await
            .map_err(Box::new)?;
        (res.payload, res.causal_token, res.policy_epoch)
    } else {
        (json!([]), None, discovery.policy_epoch)
    };

    let (create_frame, components_frame) = if schema == "desk" {
        (
            project_create_surface(discovery),
            project_components(discovery),
        )
    } else {
        (
            project_create_surface_for_schema(discovery, schema),
            project_components_for_schema(discovery, schema),
        )
    };
    let data_frame = project_a2ui_data_frame(
        schema,
        &query_payload,
        query_token.or(bootstrap_after_token),
        query_policy_epoch,
    )?;

    let latest_cursor = backfill
        .map(|bf| bf.latest_cursor.as_str())
        .filter(|s| !s.is_empty());

    for (idx, frame) in [&create_frame, &components_frame, &data_frame]
        .into_iter()
        .enumerate()
    {
        let data = serialize_a2ui_frame(frame)?;
        let mut ev = Event::default().event("a2ui").data(data);
        if idx == 2
            && let Some(id) = latest_cursor
        {
            ev = ev.id(id);
        }
        initial_events.push_back(ev);
    }
    Ok(initial_events)
}

async fn prepare_a2ui_initial_frames(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    discovery: &DiscoveryEnvelope,
    schema: &str,
    list_contract_id: Option<&str>,
    initial_after_token: Option<CausalToken>,
    backfill: Option<&SseBackfillResult>,
) -> Result<(VecDeque<Event>, HashSet<i64>), Box<SurfaceError>> {
    let mut seen_seqs = HashSet::new();
    if let Some(bf) = backfill
        && !bf.resync_required
    {
        let mut initial_events = VecDeque::with_capacity(1);
        if let Some(ev) = prepare_a2ui_backfill_frame(
            backend,
            auth,
            schema,
            list_contract_id,
            initial_after_token,
            bf,
            &mut seen_seqs,
        )
        .await?
        {
            initial_events.push_back(ev);
        }
        return Ok((initial_events, seen_seqs));
    }

    let initial_events = prepare_a2ui_bootstrap_frames(
        backend,
        auth,
        discovery,
        schema,
        list_contract_id,
        initial_after_token,
        backfill,
    )
    .await?;
    Ok((initial_events, seen_seqs))
}

async fn render_a2ui_delta_event(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    schema: &str,
    list_contract_id: Option<&str>,
    seen_seqs: &HashSet<i64>,
    batch: Vec<EventNotification>,
) -> Option<Event> {
    let schema_prefix = format!("{schema}.");
    let matched: Vec<_> = batch
        .into_iter()
        .filter(|ev| {
            ev.tenant_id == auth.tenant_id
                && ev.app_instance_id == auth.app_instance_id
                && ev.contract_id.starts_with(&schema_prefix)
                && ev.outbox_seq.is_none_or(|seq| !seen_seqs.contains(&seq))
        })
        .collect();
    if matched.is_empty() {
        return None;
    }

    let event_id = batch_max_event_id(&matched);
    let after_token = matched.iter().rev().find_map(|e| e.causal_token);
    let cid = list_contract_id?;
    let query_res = backend
        .execute_query(
            auth,
            QueryRequest {
                contract_id: cid.to_string(),
                params: json!({}),
                causal_token: after_token,
                resource_key: None,
            },
        )
        .await
        .ok()?;
    let frame = project_a2ui_data_frame(
        schema,
        &query_res.payload,
        query_res.causal_token.or(after_token),
        query_res.policy_epoch,
    )
    .ok()?;
    let data = to_canonical_json(&frame).ok()?;
    let mut ev = Event::default().event("a2ui").data(data);
    if let Some(id) = event_id {
        ev = ev.id(id);
    }
    Some(ev)
}

fn trigger_a2ui_revocation(st: &mut A2uiSseState, policy_epoch: i64) -> Event {
    st.pending.clear();
    st.terminated = true;
    let (delete_ev, revoked_ev) = build_a2ui_revocation_events(&st.schema, policy_epoch);
    st.pending.push_back(revoked_ev);
    delete_ev
}

async fn next_a2ui_stream_event(st: &mut A2uiSseState) -> Option<Event> {
    if st.terminated {
        return st.pending.pop_front();
    }
    if let Some(policy_epoch) =
        poll_pending_eviction(&mut st.evict_watch, st.auth.principal_id, st.auth.policy_epoch)
    {
        return Some(trigger_a2ui_revocation(st, policy_epoch));
    }
    if let Some(ev) = st.pending.pop_front() {
        return Some(ev);
    }

    loop {
        let next_item = tokio::select! {
            biased;
            policy_epoch = next_matching_eviction(&mut st.evict_watch, st.auth.principal_id, st.auth.policy_epoch) => {
                return Some(trigger_a2ui_revocation(st, policy_epoch));
            }
            item = st.coalesced.next() => item,
        };
        match next_item? {
            CoalescedEvent::Revoked { policy_epoch } => {
                return Some(trigger_a2ui_revocation(st, policy_epoch));
            }
            CoalescedEvent::Resync { reason } => {
                let data = json!({
                    "reason": reason,
                    "server_tli": Value::Null,
                    "latest_cursor": Value::Null,
                });
                return Some(Event::default().event("resync").data(data.to_string()));
            }
            CoalescedEvent::Delta(batch) => {
                let delta_fut = render_a2ui_delta_event(
                    st.backend.as_ref(),
                    &st.auth,
                    &st.schema,
                    st.list_contract_id.as_deref(),
                    &st.seen_seqs,
                    batch,
                );
                let evict_result = tokio::select! {
                    biased;
                    policy_epoch = next_matching_eviction(&mut st.evict_watch, st.auth.principal_id, st.auth.policy_epoch) => {
                        Err(policy_epoch)
                    }
                    ev = delta_fut => Ok(ev),
                };
                match evict_result {
                    Err(policy_epoch) => {
                        return Some(trigger_a2ui_revocation(st, policy_epoch));
                    }
                    Ok(Some(ev)) => {
                        if let Some(policy_epoch) = poll_pending_eviction(
                            &mut st.evict_watch,
                            st.auth.principal_id,
                            st.auth.policy_epoch,
                        ) {
                            return Some(trigger_a2ui_revocation(st, policy_epoch));
                        }
                        return Some(ev);
                    }
                    Ok(None) => continue,
                }
            }
        }
    }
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
    let inputs = match parse_a2ui_stream_inputs(&query, &headers) {
        Ok(i) => i,
        Err(err) => return problem_response(&err.problem),
    };

    // Eviction-first, subscribe-before-query handoff (`ADR-069`).
    let evictions_rx = state.backend.subscribe_policy_evictions();
    let evict_watch = state.backend.subscribe_policy_evictions();
    let events_rx = match state
        .backend
        .subscribe_events(&auth, DEFAULT_SSE_CONTRACT_ID)
        .await
    {
        Ok(rx) => rx,
        Err(err) => return problem_response(&err.problem),
    };

    let backfill = if let Some(ref cur) = inputs.cursor {
        match state
            .backend
            .read_sse_backfill(&auth, DEFAULT_SSE_CONTRACT_ID, cur, MAX_SSE_BACKFILL_EVENTS)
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

    let discovery = match state.backend.discover(&auth, "a2ui", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };

    if inputs.schema != "desk"
        && !discovery
            .operations
            .iter()
            .any(|op| op.schema == inputs.schema)
    {
        let err = SurfaceError::not_found(
            format!("No discovered A2UI operations for schema '{}'", inputs.schema),
            "a2ui-stream",
        );
        return problem_response(&err.problem);
    }

    let list_contract_id = find_default_list_query(&discovery, &inputs.schema);
    let (initial_events, seen_seqs) = match prepare_a2ui_initial_frames(
        state.backend.as_ref(),
        &auth,
        &discovery,
        &inputs.schema,
        list_contract_id.as_deref(),
        inputs.initial_after_token,
        backfill.as_ref(),
    )
    .await
    {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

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
        schema: inputs.schema,
        list_contract_id,
        coalesced,
        evict_watch,
        seen_seqs,
        pending: initial_events,
        terminated: false,
    };

    let sse_stream = stream::unfold(init, |mut st| async move {
        let ev = next_a2ui_stream_event(&mut st).await?;
        Some((Ok::<Event, Infallible>(ev), st))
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

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use axum::body::{Body, Bytes};
    use axum::http::Request;
    use pgaaf_foundation::{
        AppInstanceId, CommandResponse, DiscoveredOperation, QueryResponse, TenantId,
    };
    use std::future::Future;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::sync::{Notify, broadcast};
    use tower::ServiceExt;
    use uuid::Uuid;

    const TEST_TOKEN: &str = "eyJhbGciOiJFZERTQSJ9.a2ui-router-test.sig";

    struct RouterTestVerifier {
        auth: AuthContext,
    }

    impl BearerTokenVerifier for RouterTestVerifier {
        fn verify_bearer_token<'a>(
            &'a self,
            token: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<AuthContext, SurfaceError>> + Send + 'a>> {
            let ok = token == TEST_TOKEN;
            let auth = self.auth.clone();
            Box::pin(async move {
                if ok {
                    Ok(auth)
                } else {
                    Err(SurfaceError::unauthorized("invalid token", "router-test"))
                }
            })
        }
    }

    struct RouterTestBackend {
        event_tx: broadcast::Sender<EventNotification>,
        eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
        query_count: AtomicUsize,
        gate_second_query: Option<(Arc<Notify>, Arc<Notify>)>,
    }

    impl RouterTestBackend {
        fn new(gate_second_query: Option<(Arc<Notify>, Arc<Notify>)>) -> Self {
            let (event_tx, _) = broadcast::channel(16);
            let (eviction_tx, _) = broadcast::channel(16);
            Self {
                event_tx,
                eviction_tx,
                query_count: AtomicUsize::new(0),
                gate_second_query,
            }
        }
    }

    #[async_trait]
    impl SurfaceBackend for RouterTestBackend {
        async fn discover(
            &self,
            auth: &AuthContext,
            surface: &str,
            _major_version: i32,
            _tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            Ok(DiscoveryEnvelope {
                schema_version: "3.2".to_string(),
                surface: surface.to_string(),
                policy_epoch: auth.policy_epoch,
                operations: vec![
                    DiscoveredOperation {
                        contract_id: "desk.list_work_items".to_string(),
                        schema: "desk".to_string(),
                        proc: "list_work_items".to_string(),
                        primitive: "query".to_string(),
                        summary: "List work items".to_string(),
                        args: "()".to_string(),
                        arg_specs: vec![],
                        returns: "jsonb".to_string(),
                        idempotent: true,
                        read_only: true,
                        is_resource: false,
                        resource_key_columns: vec![],
                        is_task: false,
                        mcp_tier: "core".to_string(),
                    },
                    DiscoveredOperation {
                        contract_id: "catalog.list_items".to_string(),
                        schema: "catalog".to_string(),
                        proc: "list_items".to_string(),
                        primitive: "query".to_string(),
                        summary: "List catalog items".to_string(),
                        args: "()".to_string(),
                        arg_specs: vec![],
                        returns: "jsonb".to_string(),
                        idempotent: true,
                        read_only: true,
                        is_resource: false,
                        resource_key_columns: vec![],
                        is_task: false,
                        mcp_tier: "core".to_string(),
                    },
                ],
                type_catalog: pgaaf_foundation::TypeCatalog::default(),
                error_catalog: vec![],
            })
        }

        async fn execute_command(
            &self,
            auth: &AuthContext,
            _req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            Ok(CommandResponse {
                payload: json!({ "status": "ok" }),
                causal_token: CausalToken {
                    timeline_id: 1,
                    lsn: pgaaf_foundation::PgLsn::parse("0/10").unwrap(),
                },
                replayed: false,
                policy_epoch: auth.policy_epoch,
            })
        }

        async fn execute_query(
            &self,
            auth: &AuthContext,
            req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            let idx = self.query_count.fetch_add(1, Ordering::SeqCst);
            if idx == 1
                && let Some((ref entered, ref release)) = self.gate_second_query
            {
                entered.notify_one();
                release.notified().await;
            }
            let payload = if req.contract_id == "catalog.list_items" {
                json!([{ "sku": "CAT-101", "stock": 5 }])
            } else {
                json!([{
                    "work_item_id": "01950000-0000-7000-8000-000000000001",
                    "title": "Check eviction race",
                    "status": "open",
                    "assignee": "unassigned",
                    "priority": 1,
                    "ledger_seq": 1
                }])
            };
            Ok(QueryResponse {
                payload,
                causal_token: Some(CausalToken {
                    timeline_id: 1,
                    lsn: pgaaf_foundation::PgLsn::parse("0/10").unwrap(),
                }),
                policy_epoch: auth.policy_epoch,
                read_route: "primary".to_string(),
            })
        }

        async fn subscribe_events(
            &self,
            _auth: &AuthContext,
            _contract_id: &str,
        ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
            Ok(self.event_tx.subscribe())
        }

        fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
            self.eviction_tx.subscribe()
        }
    }

    fn router_test_auth() -> AuthContext {
        AuthContext {
            tenant_id: TenantId(Uuid::now_v7()),
            app_instance_id: AppInstanceId(Uuid::now_v7()),
            principal_id: PrincipalId(Uuid::now_v7()),
            roles: vec!["desk_operator".to_string()],
            policy_epoch: 1,
            traceparent: None,
        }
    }

    async fn read_initial_bootstrap(
        body_stream: &mut (impl futures_util::Stream<Item = Result<Bytes, axum::Error>> + Unpin),
    ) -> String {
        let mut buf = String::new();
        tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(Ok(chunk)) = StreamExt::next(body_stream).await {
                buf.push_str(&String::from_utf8_lossy(&chunk));
                if buf.contains("createSurface")
                    && buf.contains("updateComponents")
                    && buf.contains("updateDataModel")
                {
                    break;
                }
            }
        })
        .await
        .expect("timed out waiting for initial A2UI bootstrap frames");
        buf
    }

    #[tokio::test]
    async fn a2ui_stream_live_delta_filters_by_schema_prefix() {
        let auth = router_test_auth();
        let backend = Arc::new(RouterTestBackend::new(None));
        let app = build_a2ui_router(A2uiSurfaceState {
            backend: backend.clone(),
            verifier: Arc::new(RouterTestVerifier { auth: auth.clone() }),
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream?schema=catalog")
                    .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let mut body_stream = resp.into_body().into_data_stream();

        let _ = read_initial_bootstrap(&mut body_stream).await;
        assert_eq!(backend.query_count.load(Ordering::SeqCst), 1);

        // Same-tenant desk event must be filtered out on ?schema=catalog
        let _ = backend.event_tx.send(EventNotification {
            channel: "pgaaf_desk".to_string(),
            contract_id: "desk.event_work_item_created".to_string(),
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            payload: json!({}),
            causal_token: None,
            outbox_seq: None,
        });
        let unexpected =
            tokio::time::timeout(Duration::from_millis(150), StreamExt::next(&mut body_stream))
                .await;
        assert!(
            unexpected.is_err(),
            "unrelated schema event must not wake /v3/a2ui/stream?schema=catalog"
        );
        assert_eq!(backend.query_count.load(Ordering::SeqCst), 1);

        // Same-tenant catalog event must refresh and emit updateDataModel
        let _ = backend.event_tx.send(EventNotification {
            channel: "pgaaf_catalog".to_string(),
            contract_id: "catalog.event_item_created".to_string(),
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            payload: json!({}),
            causal_token: None,
            outbox_seq: None,
        });
        let chunk = tokio::time::timeout(Duration::from_secs(2), StreamExt::next(&mut body_stream))
            .await
            .expect("timed out waiting for catalog delta")
            .expect("stream ended early")
            .expect("chunk ok");
        let text = String::from_utf8_lossy(&chunk);
        assert!(text.contains("updateDataModel"), "got: {text}");
        assert!(text.contains("pgaaf-app-catalog"), "got: {text}");
        assert_eq!(backend.query_count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a2ui_stream_evict_watch_aborts_in_flight_delta_query_and_suppresses_stale_frame() {
        for (label, evicted_principal, evicted_epoch) in [
            ("principal", None, 2_i64),
            ("wildcard", Some(PrincipalId(Uuid::nil())), i64::MAX),
        ] {
            let auth = router_test_auth();
            let target_principal = evicted_principal.unwrap_or(auth.principal_id);
            let query_entered = Arc::new(Notify::new());
            let release_query = Arc::new(Notify::new());
            let backend = Arc::new(RouterTestBackend::new(Some((
                query_entered.clone(),
                release_query.clone(),
            ))));
            let app = build_a2ui_router(A2uiSurfaceState {
                backend: backend.clone(),
                verifier: Arc::new(RouterTestVerifier { auth: auth.clone() }),
            });

            let resp = app
                .oneshot(
                    Request::builder()
                        .uri("/v3/a2ui/stream")
                        .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            let mut body_stream = resp.into_body().into_data_stream();

            let _ = read_initial_bootstrap(&mut body_stream).await;

            // Trigger a live delta query and poll the stream until execute_query is actively in flight
            let _ = backend.event_tx.send(EventNotification {
                channel: "pgaaf_desk".to_string(),
                contract_id: "desk.event_work_item_created".to_string(),
                tenant_id: auth.tenant_id,
                app_instance_id: auth.app_instance_id,
                payload: json!({}),
                causal_token: None,
                outbox_seq: None,
            });
            let mut next_fut = std::pin::pin!(StreamExt::next(&mut body_stream));
            tokio::select! {
                res = tokio::time::timeout(Duration::from_secs(2), query_entered.notified()) => {
                    res.unwrap_or_else(|_| panic!("{label}: delta query never entered"));
                }
                item = &mut next_fut => {
                    panic!("{label}: stream yielded unexpectedly before eviction: {item:?}");
                }
            }

            // Send eviction WITHOUT releasing release_query
            let _ = backend
                .eviction_tx
                .send((target_principal, evicted_epoch));

            let mut buf = String::new();
            let first = tokio::time::timeout(Duration::from_secs(2), next_fut)
                .await
                .unwrap_or_else(|_| {
                    panic!("{label}: stream did not revoke while delta query was blocked")
                });
            if let Some(item) = first {
                let bytes = item.expect("sse chunk ok");
                buf.push_str(&String::from_utf8_lossy(&bytes));
                tokio::time::timeout(Duration::from_secs(2), async {
                    while let Some(item) = StreamExt::next(&mut body_stream).await {
                        let bytes = item.expect("sse chunk ok");
                        buf.push_str(&String::from_utf8_lossy(&bytes));
                    }
                })
                .await
                .unwrap_or_else(|_| panic!("{label}: stream did not close after revocation"));
            }

            assert!(buf.contains("deleteSurface"), "{label}: got: {buf}");
            assert!(buf.contains("event: revoked"), "{label}: got: {buf}");
            assert!(
                buf.contains(r#""policyEpoch":2"#),
                "{label}: expected policyEpoch 2, got: {buf}"
            );
            assert!(
                !buf.contains("updateDataModel"),
                "{label}: stale updateDataModel leaked after eviction: {buf}"
            );
        }
    }
}
