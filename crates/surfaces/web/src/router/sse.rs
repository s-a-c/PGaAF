use super::{LIST_WORK_ITEMS_CONTRACT, WebSurfaceState, authenticate_request, problem_response};
use crate::views::{
    WorkItemRow, render_app_region, render_board, render_revoked_fragment,
    render_session_lost_fragment, render_state_strip,
};
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::{StreamExt, stream};
use pgaaf_foundation::sse_router::{
    COALESCE_WINDOW, MAX_SSE_BACKFILL_EVENTS, batch_max_event_id, next_matching_eviction,
    poll_pending_eviction,
};
use pgaaf_foundation::{
    AuthContext, CoalescedEvent, DEFAULT_SSE_CONTRACT_ID, EventNotification, LAST_EVENT_ID_HEADER,
    QueryRequest, SseBackfillCursor, SurfaceBackend, SurfaceError, coalesce_event_stream,
    json_to_generic_table,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;

const POLICY_EPOCH_STALE_TYPE: &str = "urn:pgaaf:error:policy-epoch-stale";

#[derive(Debug, Deserialize)]
pub(super) struct EventsQuery {
    schema: Option<String>,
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

pub(super) async fn handle_web_events(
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
        .subscribe_events(&auth, DEFAULT_SSE_CONTRACT_ID)
        .await
    {
        Ok(rx) => rx,
        Err(err) => return problem_response(&err.problem),
    };

    let backfill = if let Some(ref cur) = cursor {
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
            return Some((
                Ok::<Event, Infallible>(Event::default().event("revoked").data(html)),
                st,
            ));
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
                                return Some((
                                    Ok(Event::default().event("revoked").data(html)),
                                    st,
                                ));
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
mod tests {
    use super::*;
    use uuid::Uuid;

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
