#![forbid(unsafe_code)]

use pgaaf_foundation::{CausalToken, DiscoveredOperation};
use pgaaf_surface_desktop_slint::{
    DEFAULT_SSE_CONTRACT_ID, DesktopClient, DesktopState, HttpError, LedgerDeskWindow,
    RefreshOutcome, SseMessage, WorkItemListResult, parse_work_item_rows, sse_reconnect_backoff,
};
use serde_json::{Value, json};
use slint::{ComponentHandle, SharedString};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gateway_url = std::env::var("PGAAF_GATEWAY_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8080".to_string());
    let bearer_token = std::env::var("PGAAF_OAUTH_BEARER")
        .ok()
        .filter(|s| !s.trim().is_empty());

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let client = DesktopClient::new(gateway_url, bearer_token);
    let state = Arc::new(Mutex::new(DesktopState::default()));
    let window = LedgerDeskWindow::new()?;

    // Initial bootstrap: discover surface, load active schema, and open SSE event stream.
    {
        let client = client.clone();
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        rt.spawn(run_sse_loop(client, state, weak));
    }

    // Wire refresh callback.
    {
        let client = client.clone();
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        let handle = rt.handle().clone();
        window.on_refresh_requested(move || {
            let client = client.clone();
            let state = Arc::clone(&state);
            let weak = weak.clone();
            handle.spawn(async move {
                refresh_active_schema(&client, &state, None).await;
                sync_state_async(&state, &weak);
            });
        });
    }

    // Wire schema switcher callback.
    {
        let client = client.clone();
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        let handle = rt.handle().clone();
        window.on_select_schema(move |schema| {
            if let Ok(mut guard) = state.lock() {
                guard.select_schema(schema.as_str());
                if let Some(w) = weak.upgrade() {
                    guard.sync_to_window(&w);
                }
            }
            let client = client.clone();
            let state = Arc::clone(&state);
            let weak = weak.clone();
            handle.spawn(async move {
                refresh_active_schema(&client, &state, None).await;
                sync_state_async(&state, &weak);
            });
        });
    }

    // Wire collapsible command bar toggle callback.
    {
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        window.on_toggle_command_bar(move || {
            if let Ok(mut guard) = state.lock() {
                guard.toggle_command_bar();
                if let Some(w) = weak.upgrade() {
                    guard.sync_to_window(&w);
                }
            }
        });
    }

    // Wire generic command invocation callback.
    {
        let client = client.clone();
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        let handle = rt.handle().clone();
        window.on_run_generic_command(move |contract_id, payload_json| {
            let contract = contract_id.trim().to_string();
            if contract.is_empty() {
                return;
            }
            let raw_payload = payload_json.trim();
            let payload: Value = if raw_payload.is_empty() {
                json!({})
            } else {
                match serde_json::from_str(raw_payload) {
                    Ok(v) => v,
                    Err(err) => {
                        if let Ok(mut guard) = state.lock() {
                            guard.status_message = format!("Invalid JSON payload: {err}");
                            if let Some(w) = weak.upgrade() {
                                guard.sync_to_window(&w);
                            }
                        }
                        return;
                    }
                }
            };

            let submitted_contract = contract.clone();
            let submitted_payload = payload_json.to_string();
            let client = client.clone();
            let state = Arc::clone(&state);
            let weak = weak.clone();
            handle.spawn(async move {
                match client.execute_command_raw(&contract, &payload).await {
                    Ok(cmd) => {
                        let tok = cmd.commit_token;
                        if let Ok(mut guard) = state.lock() {
                            guard.apply_command_result(&cmd);
                        }
                        let _ = weak.upgrade_in_event_loop(move |w| {
                            if w.get_selected_command().as_str() == submitted_contract
                                && w.get_command_payload_json().as_str() == submitted_payload
                            {
                                w.set_command_payload_json(SharedString::default());
                            }
                        });
                        refresh_active_schema(&client, &state, tok).await;
                    }
                    Err(err) => {
                        if let Ok(mut guard) = state.lock() {
                            guard.apply_http_error(&err, Some((&contract, &payload)));
                        }
                    }
                }
                sync_state_async(&state, &weak);
            });
        });
    }

    // Wire create-item callback (desk quick-create).
    {
        let client = client.clone();
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        let handle = rt.handle().clone();
        window.on_create_item(move |title, priority| {
            let title_str = title.trim().to_string();
            if title_str.is_empty() {
                return;
            }
            let client = client.clone();
            let state = Arc::clone(&state);
            let weak = weak.clone();
            handle.spawn(async move {
                let payload = json!({
                    "title": title_str,
                    "priority": priority as i16,
                });
                match client
                    .execute_command_raw("desk.create_work_item", &payload)
                    .await
                {
                    Ok(cmd) => {
                        let tok = cmd.commit_token;
                        if let Ok(mut guard) = state.lock() {
                            guard.apply_command_result(&cmd);
                        }
                        let _ = weak.upgrade_in_event_loop(|w| {
                            w.set_draft_title(SharedString::default());
                        });
                        refresh_active_schema(&client, &state, tok).await;
                    }
                    Err(err) => {
                        if let Ok(mut guard) = state.lock() {
                            guard.apply_http_error(&err, Some(("desk.create_work_item", &payload)));
                        }
                    }
                }
                sync_state_async(&state, &weak);
            });
        });
    }

    // Wire conflict dialog callbacks (ADR-068).
    {
        let client = client.clone();
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        let handle = rt.handle().clone();
        window.on_reload_after_conflict(move || {
            if let Ok(mut guard) = state.lock() {
                guard.dismiss_conflict();
            }
            let client = client.clone();
            let state = Arc::clone(&state);
            let weak = weak.clone();
            handle.spawn(async move {
                refresh_active_schema(&client, &state, None).await;
                sync_state_async(&state, &weak);
            });
        });
    }

    {
        let client = client.clone();
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        let handle = rt.handle().clone();
        window.on_reapply_conflict(move || {
            let req = state
                .lock()
                .ok()
                .and_then(|mut guard| {
                    let built = guard
                        .pending_conflict
                        .as_ref()
                        .and_then(|p| p.build_reapply_request());
                    guard.dismiss_conflict();
                    built
                });
            let Some((contract_id, payload, idempotency_key)) = req else {
                sync_state_async(&state, &weak);
                return;
            };
            let client = client.clone();
            let state = Arc::clone(&state);
            let weak = weak.clone();
            handle.spawn(async move {
                match client
                    .execute_command_raw_with_idempotency_key(
                        &contract_id,
                        &payload,
                        Some(&idempotency_key),
                    )
                    .await
                {
                    Ok(cmd) => {
                        let tok = cmd.commit_token;
                        if let Ok(mut guard) = state.lock() {
                            guard.apply_command_result(&cmd);
                        }
                        refresh_active_schema(&client, &state, tok).await;
                    }
                    Err(err) => {
                        if let Ok(mut guard) = state.lock() {
                            guard.apply_http_error(&err, Some((&contract_id, &payload)));
                        }
                    }
                }
                sync_state_async(&state, &weak);
            });
        });
    }

    {
        let state = Arc::clone(&state);
        let weak = window.as_weak();
        window.on_dismiss_conflict(move || {
            if let Ok(mut guard) = state.lock() {
                guard.dismiss_conflict();
                if let Some(w) = weak.upgrade() {
                    guard.sync_to_window(&w);
                }
            }
        });
    }

    window.run()?;
    Ok(())
}

#[allow(clippy::result_large_err)]
async fn fetch_active_schema(
    client: &DesktopClient,
    active_schema: &str,
    default_list: Option<&DiscoveredOperation>,
    after_token: Option<CausalToken>,
) -> Result<RefreshOutcome, HttpError> {
    if active_schema == "desk" {
        let res = client
            .execute_query_raw("desk.list_work_items", after_token)
            .await?;
        let items = parse_work_item_rows(&res.payload).map_err(|detail| HttpError {
            status: 0,
            problem_type: String::new(),
            title: String::new(),
            detail,
            retryable: false,
            retry_after_secs: None,
            conflict: None,
        })?;
        return Ok(RefreshOutcome::WorkItems(WorkItemListResult {
            items,
            observed_token: res.observed_token,
            policy_epoch: res.policy_epoch,
        }));
    }

    match default_list {
        Some(op) => {
            let res = client
                .execute_query_raw(&op.contract_id, after_token)
                .await?;
            Ok(RefreshOutcome::Rows(res))
        }
        None => Ok(RefreshOutcome::NoList),
    }
}

async fn refresh_active_schema(
    client: &DesktopClient,
    state: &Arc<Mutex<DesktopState>>,
    after_token_override: Option<CausalToken>,
) -> bool {
    let (target_schema, default_list, after_token) = {
        let Ok(guard) = state.lock() else {
            return false;
        };
        let schema = guard.active_schema.clone();
        let default_list = guard.envelope.default_list_query(&schema).cloned();
        let tok = after_token_override.or(guard.causal_token);
        (schema, default_list, tok)
    };

    let result =
        fetch_active_schema(client, &target_schema, default_list.as_ref(), after_token).await;

    if let Ok(mut guard) = state.lock() {
        match result {
            Err(err) if matches!(err.status, 401 | 403) || err.is_policy_epoch_stale() => {
                guard.apply_http_error(&err, None);
                false
            }
            _ if guard.active_schema != target_schema => true,
            Ok(outcome) => {
                guard.apply_refresh(outcome);
                true
            }
            Err(err) => {
                guard.apply_http_error(&err, None);
                false
            }
        }
    } else {
        false
    }
}

fn sync_state_async(
    state: &Arc<Mutex<DesktopState>>,
    weak: &slint::Weak<LedgerDeskWindow>,
) {
    if let Ok(snapshot) = state.lock().map(|g| g.clone()) {
        let _ = weak.upgrade_in_event_loop(move |w| {
            snapshot.sync_to_window(&w);
        });
    }
}

enum SseLoopAction {
    Continue,
    Reconnect,
    Stop,
}

async fn handle_desktop_sse_message(
    client: &DesktopClient,
    state: &Arc<Mutex<DesktopState>>,
    weak: &slint::Weak<LedgerDeskWindow>,
    reconnect_attempt: &mut u32,
    msg: SseMessage,
) -> SseLoopAction {
    let msg_is_revoked = matches!(msg, SseMessage::Revoked { .. });
    let msg_is_disconnected = matches!(msg, SseMessage::Disconnected(_));
    let delta_event_id = match &msg {
        SseMessage::Delta { event_id, .. } => Some(event_id.clone()),
        _ => None,
    };
    let resync_cursor = match &msg {
        SseMessage::Resync { latest_cursor, .. } => Some(latest_cursor.clone()),
        _ => None,
    };
    let should_refresh = match &msg {
        SseMessage::Delta { payload, .. } => {
            *reconnect_attempt = 0;
            state
                .lock()
                .ok()
                .is_some_and(|g| g.sse_matches_active_schema(payload))
        }
        SseMessage::Resync { .. } => true,
        _ => false,
    };

    if let Ok(mut guard) = state.lock() {
        guard.apply_sse_message(&msg);
    }
    let refreshed = if should_refresh {
        refresh_active_schema(client, state, None).await
    } else {
        false
    };
    if let Ok(mut guard) = state.lock() {
        if let Some(event_id) = delta_event_id
            && (!should_refresh || refreshed)
        {
            guard.commit_delta_cursor(event_id);
        }
        if let Some(ref latest_cursor) = resync_cursor
            && refreshed
        {
            guard.commit_resync_cursor(latest_cursor.clone());
        }
    }
    sync_state_async(state, weak);

    if msg_is_revoked {
        return SseLoopAction::Stop;
    }
    if resync_cursor.as_ref().is_some_and(Option::is_some) || msg_is_disconnected {
        return SseLoopAction::Reconnect;
    }
    SseLoopAction::Continue
}

fn next_desktop_backoff(attempt: &mut u32) -> std::time::Duration {
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ u64::from(*attempt);
    let delay = sse_reconnect_backoff(*attempt, seed);
    *attempt = attempt.saturating_add(1);
    delay
}

async fn run_sse_loop(
    client: DesktopClient,
    state: Arc<Mutex<DesktopState>>,
    weak: slint::Weak<LedgerDeskWindow>,
) {
    if let Ok(env) = client.discover().await
        && let Ok(mut guard) = state.lock()
    {
        guard.apply_discovery(&env);
    }
    refresh_active_schema(&client, &state, None).await;
    sync_state_async(&state, &weak);

    let mut reconnect_attempt: u32 = 0;
    let mut is_reconnect = false;
    loop {
        if state.lock().ok().is_some_and(|g| g.revoked) {
            break;
        }
        let cursor = state.lock().ok().and_then(|g| g.last_event_id.clone());
        let (tx, mut rx) = mpsc::unbounded_channel::<SseMessage>();
        match client
            .subscribe_events_with_cursor(DEFAULT_SSE_CONTRACT_ID, cursor.as_deref(), tx)
            .await
        {
            Ok(sse_handle) => {
                if is_reconnect && cursor.is_none() {
                    let refreshed = refresh_active_schema(&client, &state, None).await;
                    sync_state_async(&state, &weak);
                    if !refreshed {
                        sse_handle.abort();
                        if state.lock().ok().is_some_and(|g| g.revoked) {
                            break;
                        }
                        tokio::time::sleep(next_desktop_backoff(&mut reconnect_attempt)).await;
                        continue;
                    }
                }
                let mut should_stop = false;
                while let Some(msg) = rx.recv().await {
                    match handle_desktop_sse_message(
                        &client,
                        &state,
                        &weak,
                        &mut reconnect_attempt,
                        msg,
                    )
                    .await
                    {
                        SseLoopAction::Continue => {}
                        SseLoopAction::Reconnect => break,
                        SseLoopAction::Stop => {
                            should_stop = true;
                            break;
                        }
                    }
                }
                sse_handle.abort();
                if should_stop {
                    break;
                }
            }
            Err(err) => {
                let revoked_err = err.is_policy_epoch_stale();
                if let Ok(mut guard) = state.lock() {
                    guard.apply_http_error(&err, None);
                }
                sync_state_async(&state, &weak);
                if revoked_err {
                    break;
                }
            }
        }
        is_reconnect = true;
        tokio::time::sleep(next_desktop_backoff(&mut reconnect_attempt)).await;
    }
}
