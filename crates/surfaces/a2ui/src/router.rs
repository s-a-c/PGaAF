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
    AFTER_TOKEN_HEADER, AuthContext, BearerTokenVerifier, COMMIT_TOKEN_HEADER, CausalToken,
    CoalescedEvent, CommandRequest, DiscoveryEnvelope, EventNotification, IDEMPOTENCY_KEY_HEADER,
    LAST_EVENT_ID_HEADER, POLICY_EPOCH_HEADER, PrincipalId, ProblemDetails, QueryRequest,
    SseBackfillCursor, SseBackfillResult, SurfaceBackend, SurfaceError, advance_causal_token,
    coalesce_event_stream, format_causal_token_header, parse_causal_token_header,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

const COALESCE_WINDOW: Duration = Duration::from_millis(50);
const DEFAULT_EVENTS_CONTRACT: &str = "all";
const LIST_WORK_ITEMS_CONTRACT: &str = "desk.list_work_items";
const MAX_SSE_BACKFILL_EVENTS: u32 = 256;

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

fn batch_max_event_id(events: &[EventNotification]) -> Option<String> {
    events
        .iter()
        .filter_map(|ev| Some((ev.outbox_seq?, ev.causal_token?)))
        .max_by_key(|(seq, _)| *seq)
        .map(|(seq, tok)| format!("{}:{}:{}", tok.timeline_id, tok.lsn, seq))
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
    evict_watch: Option<tokio::sync::broadcast::Receiver<(PrincipalId, i64)>>,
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

fn poll_a2ui_eviction(
    rx: &mut tokio::sync::broadcast::Receiver<(PrincipalId, i64)>,
    principal_id: PrincipalId,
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
    let matched: Vec<_> = batch
        .into_iter()
        .filter(|ev| {
            ev.tenant_id == auth.tenant_id
                && ev.app_instance_id == auth.app_instance_id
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

async fn next_a2ui_stream_event(st: &mut A2uiSseState) -> Option<Event> {
    if st.terminated {
        return st.pending.pop_front();
    }
    if let Some(ref mut watch) = st.evict_watch
        && let Some(policy_epoch) =
            poll_a2ui_eviction(watch, st.auth.principal_id, st.auth.policy_epoch)
    {
        st.pending.clear();
        st.evict_watch = None;
        st.terminated = true;
        let (delete_ev, revoked_ev) = build_a2ui_revocation_events(&st.schema, policy_epoch);
        st.pending.push_back(revoked_ev);
        return Some(delete_ev);
    }
    if let Some(ev) = st.pending.pop_front() {
        if st.pending.is_empty() {
            st.evict_watch = None;
        }
        return Some(ev);
    }
    st.evict_watch = None;

    loop {
        match st.coalesced.next().await? {
            CoalescedEvent::Revoked { policy_epoch } => {
                st.terminated = true;
                let (delete_ev, revoked_ev) =
                    build_a2ui_revocation_events(&st.schema, policy_epoch);
                st.pending.push_back(revoked_ev);
                return Some(delete_ev);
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
                if let Some(ev) = render_a2ui_delta_event(
                    st.backend.as_ref(),
                    &st.auth,
                    &st.schema,
                    st.list_contract_id.as_deref(),
                    &st.seen_seqs,
                    batch,
                )
                .await
                {
                    return Some(ev);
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
        .subscribe_events(&auth, DEFAULT_EVENTS_CONTRACT)
        .await
    {
        Ok(rx) => rx,
        Err(err) => return problem_response(&err.problem),
    };

    let backfill = if let Some(ref cur) = inputs.cursor {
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
        evict_watch: Some(evict_watch),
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
