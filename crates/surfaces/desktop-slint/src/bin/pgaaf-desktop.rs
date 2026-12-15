#![forbid(unsafe_code)]

use pgaaf_surface_desktop_slint::{
    DEFAULT_SSE_CONTRACT_ID, DesktopClient, DesktopState, LedgerDeskWindow, SseMessage,
};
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

    // Initial bootstrap: discover surface, load work items, and open SSE event stream.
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
            let after_token = state.lock().ok().and_then(|g| g.causal_token);
            if let Ok(list) = client.list_work_items(after_token).await
                && let Ok(mut guard) = state.lock()
            {
                guard.apply_work_items(&list);
            }
            sync_state_async(&state, &weak);

            let (tx, mut rx) = mpsc::unbounded_channel::<SseMessage>();
            if client
                .subscribe_events(DEFAULT_SSE_CONTRACT_ID, tx)
                .await
                .is_ok()
            {
                while let Some(msg) = rx.recv().await {
                    let is_delta = matches!(msg, SseMessage::Delta { .. });
                    let is_revoked = matches!(msg, SseMessage::Revoked { .. });
                    if let Ok(mut guard) = state.lock() {
                        guard.apply_sse_message(&msg);
                    }
                    if is_delta {
                        let tok = state.lock().ok().and_then(|g| g.causal_token);
                        if let Ok(list) = client.list_work_items(tok).await
                            && let Ok(mut guard) = state.lock()
                        {
                            guard.apply_work_items(&list);
                        }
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
                let tok = state.lock().ok().and_then(|g| g.causal_token);
                match client.list_work_items(tok).await {
                    Ok(list) => {
                        if let Ok(mut guard) = state.lock() {
                            guard.apply_work_items(&list);
                        }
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

    // Wire create-item callback.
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
                        if let Ok(list) = client.list_work_items(tok).await
                            && let Ok(mut guard) = state.lock()
                        {
                            guard.apply_work_items(&list);
                        }
                        let _ = weak.upgrade_in_event_loop(|w| {
                            w.set_draft_title(SharedString::default());
                        });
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
