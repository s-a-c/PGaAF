#![forbid(unsafe_code)]

use pgaaf_foundation::{CausalToken, DiscoveredOperation};
use pgaaf_surface_desktop_slint::{
    DEFAULT_SSE_CONTRACT_ID, DesktopClient, DesktopState, HttpError, LedgerDeskWindow,
    RefreshOutcome, SseMessage, WorkItemListResult, parse_work_item_rows,
};
use serde_json::{Value, json};
use slint::{ComponentHandle, SharedString};
use std::sync::{Arc, Mutex};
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
        rt.spawn(async move {
            if let Ok(env) = client.discover().await
                && let Ok(mut guard) = state.lock()
            {
                guard.apply_discovery(&env);
            }
            refresh_active_schema(&client, &state, None).await;
            sync_state_async(&state, &weak);

            let (tx, mut rx) = mpsc::unbounded_channel::<SseMessage>();
            if client
                .subscribe_events(DEFAULT_SSE_CONTRACT_ID, tx)
                .await
                .is_ok()
            {
                while let Some(msg) = rx.recv().await {
                    let is_revoked = matches!(msg, SseMessage::Revoked { .. });
                    let should_refresh = match &msg {
                        SseMessage::Delta { payload, .. } => state
                            .lock()
                            .ok()
                            .is_some_and(|g| g.sse_matches_active_schema(payload)),
                        _ => false,
                    };
                    if let Ok(mut guard) = state.lock() {
                        guard.apply_sse_message(&msg);
                    }
                    if should_refresh {
                        refresh_active_schema(&client, &state, None).await;
                    }
                    sync_state_async(&state, &weak);
                    if is_revoked {
                        break;
                    }
                }
            }
        });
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
                            apply_http_error(&mut guard, &err);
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
                match client.create_work_item(&title_str, priority as i16).await {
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
                            guard.status_message = err;
                        }
                    }
                }
                sync_state_async(&state, &weak);
            });
        });
    }

    window.run()?;
    Ok(())
}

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
) {
    let (target_schema, default_list, after_token) = {
        let Ok(guard) = state.lock() else {
            return;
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
                apply_http_error(&mut guard, &err);
            }
            _ if guard.active_schema != target_schema => {}
            Ok(outcome) => guard.apply_refresh(outcome),
            Err(err) => apply_http_error(&mut guard, &err),
        }
    }
}

fn apply_http_error(state: &mut DesktopState, err: &HttpError) {
    if err.is_policy_epoch_stale() {
        state.revoked = true;
        state.revoked_reason = Some(err.to_string());
        state.status_message = err.to_string();
        return;
    }
    match err.status {
        404 => {
            state.status_message = err.detail.clone();
        }
        401 | 403 => {
            state.status_message = err.to_string();
            state.revoked = true;
        }
        _ => {
            state.status_message = err.to_string();
        }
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
