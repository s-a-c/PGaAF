use crate::ui::{
    ConflictAction, GenericAppView, PromptAction, SseStatus, TuiState, WorkItemRow, render,
    render_generic_app,
};
use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use pgaaf_foundation::{
    CausalToken, DiscoveryEnvelope, GatewayHttpClient, format_causal_token_header,
    sse_payload_matches_schema, sse_reconnect_backoff,
};
pub use pgaaf_foundation::{
    CommandCallResult, ConflictContext, DEFAULT_SSE_CONTRACT_ID, HttpError, RawQueryResult,
    SseLineParser, SseMessage,
};
use ratatui::{Terminal, backend::CrosstermBackend};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// Configuration for running `pgaaf tui` (interactive or `--smoke`).
#[derive(Debug, Clone)]
pub struct TuiConfig {
    pub gateway_url: String,
    pub bearer_token: Option<String>,
    pub initial_causal_token: Option<CausalToken>,
    pub smoke_title: Option<String>,
    pub sse_contract_id: String,
    pub schema: Option<String>,
}

impl TuiConfig {
    pub fn new(gateway_url: impl Into<String>, bearer_token: Option<String>) -> Self {
        Self {
            gateway_url: gateway_url.into(),
            bearer_token,
            initial_causal_token: None,
            smoke_title: None,
            sse_contract_id: DEFAULT_SSE_CONTRACT_ID.to_string(),
            schema: None,
        }
    }
}

/// Decision for whether an incoming SSE delta should refresh the active schema view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseRefreshDecision {
    Refresh,
    Skip,
}

/// Pure wrapper over `sse_payload_matches_schema` deciding whether an SSE delta refreshes the active view.
pub fn sse_refresh_decision(payload: &Value, active_schema: &str) -> SseRefreshDecision {
    if sse_payload_matches_schema(payload, active_schema) {
        SseRefreshDecision::Refresh
    } else {
        SseRefreshDecision::Skip
    }
}

/// Cycles to the next (or previous when `reverse` is true) discovered schema, wrapping around.
/// Returns `None` when `schemas.len() < 2` or `active` is absent.
pub fn next_schema(schemas: &[String], active: &str, reverse: bool) -> Option<String> {
    if schemas.len() < 2 {
        return None;
    }
    let pos = schemas.iter().position(|s| s == active)?;
    let next_idx = if reverse {
        if pos == 0 { schemas.len() - 1 } else { pos - 1 }
    } else {
        (pos + 1) % schemas.len()
    };
    schemas.get(next_idx).cloned()
}

fn resolve_initial_schema(discovered: &[String], requested: Option<&str>) -> Result<String, String> {
    if discovered.is_empty() {
        return Err("no visible schemas for this principal".to_string());
    }
    if let Some(s) = requested {
        if discovered.iter().any(|d| d == s) {
            return Ok(s.to_string());
        }
        return Err(format!("unknown schema '{s}'"));
    }
    if discovered.iter().any(|d| d == "desk") {
        Ok("desk".to_string())
    } else {
        Ok(discovered[0].clone())
    }
}

/// Result of `GET /v3/queries/desk.list_work_items`.
#[derive(Debug, Clone)]
pub struct WorkItemListResult {
    pub items: Vec<WorkItemRow>,
    pub observed_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Structured output from `run_smoke`, printed as JSON containing `PGAAF_TUI_SMOKE_OK`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmokeReport {
    pub marker: String,
    pub active_schema: String,
    pub schema_version: String,
    pub policy_epoch: i64,
    pub operations_count: usize,
    pub created_work_item_id: Option<String>,
    pub commit_token: Option<String>,
    pub observed_token: Option<String>,
    pub work_items_count: usize,
    pub sse_event_received: bool,
    pub sse_event_type: Option<String>,
}

/// Alias matching the multi-app gateway client naming convention.
pub type GatewayClient = TuiClient;

/// Async HTTP/SSE client speaking the Wave 1 wire contract over OAuth 2.1 Bearer auth.
#[derive(Debug, Clone)]
pub struct TuiClient {
    inner: GatewayHttpClient,
}

#[allow(clippy::result_large_err)]
impl TuiClient {
    pub fn new(base_url: impl Into<String>, bearer_token: Option<String>) -> Self {
        Self {
            inner: GatewayHttpClient::new("tui", base_url, bearer_token),
        }
    }

    /// Calls `GET /v3/surface?surface=tui&tier=all`.
    pub async fn discover(&self) -> Result<DiscoveryEnvelope, HttpError> {
        self.inner.discover().await
    }

    /// Calls `GET /v3/queries/desk.list_work_items` with optional `X-Pg-After-Token`.
    pub async fn list_work_items(
        &self,
        after_token: Option<CausalToken>,
    ) -> Result<WorkItemListResult, HttpError> {
        let res = self
            .execute_query_http("desk.list_work_items", after_token)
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
        Ok(WorkItemListResult {
            items,
            observed_token: res.observed_token,
            policy_epoch: res.policy_epoch,
        })
    }

    /// Calls `GET /v3/queries/{contract_id}` with optional `X-Pg-After-Token` and returns raw JSON.
    pub async fn execute_query_raw(
        &self,
        contract_id: &str,
        after_token: Option<CausalToken>,
    ) -> Result<RawQueryResult, String> {
        self.execute_query_http(contract_id, after_token)
            .await
            .map_err(|e| e.format_status_prefixed())
    }

    /// Calls `GET /v3/queries/{contract_id}` preserving structured [`HttpError`].
    pub async fn execute_query_http(
        &self,
        contract_id: &str,
        after_token: Option<CausalToken>,
    ) -> Result<RawQueryResult, HttpError> {
        self.inner.execute_query_raw(contract_id, after_token).await
    }

    /// Calls `POST /v3/commands/{contract_id}` with UUIDv7 `Idempotency-Key` and an arbitrary JSON payload.
    pub async fn execute_command_raw(
        &self,
        contract_id: &str,
        payload: &Value,
    ) -> Result<CommandCallResult, HttpError> {
        self.inner.execute_command_raw(contract_id, payload).await
    }

    /// Calls `POST /v3/commands/{contract_id}` with an explicit or auto-generated UUIDv7 `Idempotency-Key`.
    pub async fn execute_command_raw_with_idempotency_key(
        &self,
        contract_id: &str,
        payload: &Value,
        idempotency_key: Option<&str>,
    ) -> Result<CommandCallResult, HttpError> {
        self.inner
            .execute_command_raw_with_idempotency_key(contract_id, payload, idempotency_key)
            .await
    }

    /// Calls `POST /v3/commands/desk.create_work_item` with UUIDv7 `Idempotency-Key`.
    pub async fn create_work_item(
        &self,
        title: &str,
        priority: i16,
    ) -> Result<CommandCallResult, HttpError> {
        self.execute_command_raw(
            "desk.create_work_item",
            &json!({
                "title": title,
                "priority": priority,
            }),
        )
        .await
    }

    /// Calls `POST /v3/commands/desk.assign_work_item` with UUIDv7 `Idempotency-Key`.
    pub async fn assign_work_item(
        &self,
        work_item_id: &str,
        assignee: &str,
        expected_ledger_seq: i64,
    ) -> Result<CommandCallResult, HttpError> {
        self.execute_command_raw(
            "desk.assign_work_item",
            &json!({
                "work_item_id": work_item_id,
                "assignee": assignee,
                "expected_ledger_seq": expected_ledger_seq,
            }),
        )
        .await
    }

    /// Opens `GET /v3/events/{contract_id}`, awaits the HTTP response headers so
    /// the subscription is active before returning, and spawns a background task
    /// forwarding parsed `SseMessage` frames into `tx`.
    pub async fn subscribe_events(
        &self,
        contract_id: &str,
        tx: mpsc::UnboundedSender<SseMessage>,
    ) -> Result<JoinHandle<()>, HttpError> {
        self.subscribe_events_with_cursor(contract_id, None, tx)
            .await
    }

    /// Opens `GET /v3/events/{contract_id}` with an optional `Last-Event-ID` cursor (`ADR-069`),
    /// awaits HTTP response headers, and spawns a background task forwarding `SseMessage` frames.
    pub async fn subscribe_events_with_cursor(
        &self,
        contract_id: &str,
        last_event_id: Option<&str>,
        tx: mpsc::UnboundedSender<SseMessage>,
    ) -> Result<JoinHandle<()>, HttpError> {
        self.inner
            .subscribe_events_with_cursor(contract_id, last_event_id, tx, "delta")
            .await
    }
}

fn parse_work_item_rows(value: &Value) -> Result<Vec<WorkItemRow>, String> {
    let arr = match value {
        Value::Array(items) => items,
        Value::Object(map) => {
            if let Some(Value::Array(items)) = map.get("items").or_else(|| map.get("rows")) {
                items
            } else {
                return Err("expected JSON array or {items|rows: [...]} for work items".to_string());
            }
        }
        _ => return Err("unexpected JSON type for work item list".to_string()),
    };

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let row: WorkItemRow = serde_json::from_value(item.clone())
            .map_err(|e| format!("invalid work item row: {e}"))?;
        out.push(row);
    }
    Ok(out)
}

/// Headless `--smoke` mode exercising discover, create_work_item, list_work_items
/// with `X-Pg-After-Token`, and SSE wakeup delivery, then printing `PGAAF_TUI_SMOKE_OK` JSON.
pub async fn run_smoke(config: TuiConfig) -> Result<SmokeReport, String> {
    let client = TuiClient::new(&config.gateway_url, config.bearer_token.clone());

    let envelope = client
        .discover()
        .await
        .map_err(|e| e.format_status_prefixed())?;
    if envelope.operations.is_empty() {
        return Err("discover returned zero operations".to_string());
    }

    let discovered = envelope.discovered_schemas();
    let active_schema = resolve_initial_schema(&discovered, config.schema.as_deref())?;

    if active_schema != "desk" {
        let (work_items_count, observed_token, policy_epoch) =
            if let Some(list_op) = envelope.default_list_query(&active_schema) {
                let raw = client
                    .execute_query_raw(&list_op.contract_id, config.initial_causal_token)
                    .await?;
                let view =
                    GenericAppView::from_json_array(&active_schema, &list_op.contract_id, &raw.payload);
                (
                    view.rows.len(),
                    raw.observed_token.map(format_causal_token_header),
                    raw.policy_epoch.unwrap_or(envelope.policy_epoch),
                )
            } else {
                (0, None, envelope.policy_epoch)
            };

        let (tx, _rx) = mpsc::unbounded_channel();
        let sse_handle = client
            .subscribe_events(&config.sse_contract_id, tx)
            .await
            .map_err(|e| e.format_status_prefixed())?;
        sse_handle.abort();

        let report = SmokeReport {
            marker: "PGAAF_TUI_SMOKE_OK".to_string(),
            active_schema,
            schema_version: envelope.schema_version,
            policy_epoch,
            operations_count: envelope.operations.len(),
            created_work_item_id: None,
            commit_token: None,
            observed_token,
            work_items_count,
            sse_event_received: false,
            sse_event_type: None,
        };

        let json_out = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("failed to serialize smoke report: {e}"))?;
        println!("{json_out}");

        return Ok(report);
    }

    let (tx, mut rx) = mpsc::unbounded_channel();
    let sse_handle = client
        .subscribe_events(&config.sse_contract_id, tx)
        .await
        .map_err(|e| e.format_status_prefixed())?;

    let title = config
        .smoke_title
        .unwrap_or_else(|| "PGaAF TUI smoke work item".to_string());
    let created = client
        .create_work_item(&title, 2)
        .await
        .map_err(|e| e.format_status_prefixed())?;
    let created_id = created
        .payload
        .get("work_item_id")
        .and_then(Value::as_str)
        .map(String::from);

    let after_token = created.commit_token.or(config.initial_causal_token);
    let listed = client
        .list_work_items(after_token)
        .await
        .map_err(|e| e.format_status_prefixed())?;

    let deadline = Instant::now() + Duration::from_secs(3);
    let sse_event_type = loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            sse_handle.abort();
            return Err("timed out waiting for SSE delta event".to_string());
        }
        let sse_msg = tokio::time::timeout(remaining, rx.recv())
            .await
            .map_err(|_| "timed out waiting for SSE delta event".to_string())?
            .ok_or_else(|| "SSE channel closed before receiving delta".to_string())?;
        match sse_msg {
            SseMessage::Delta { event_type, .. } => break event_type,
            SseMessage::Resync { .. } => continue,
            SseMessage::Revoked { reason, .. } => {
                sse_handle.abort();
                return Err(format!("SSE stream revoked during smoke run: {reason}"));
            }
            SseMessage::Disconnected(reason) => {
                sse_handle.abort();
                return Err(format!("SSE stream disconnected during smoke run: {reason}"));
            }
        }
    };

    sse_handle.abort();

    let report = SmokeReport {
        marker: "PGAAF_TUI_SMOKE_OK".to_string(),
        active_schema,
        schema_version: envelope.schema_version,
        policy_epoch: listed
            .policy_epoch
            .or(created.policy_epoch)
            .unwrap_or(envelope.policy_epoch),
        operations_count: envelope.operations.len(),
        created_work_item_id: created_id,
        commit_token: created.commit_token.map(format_causal_token_header),
        observed_token: listed.observed_token.map(format_causal_token_header),
        work_items_count: listed.items.len(),
        sse_event_received: true,
        sse_event_type: Some(sse_event_type),
    };

    let json_out = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("failed to serialize smoke report: {e}"))?;
    println!("{json_out}");

    Ok(report)
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(stdout, LeaveAlternateScreen);
    }
}

/// Strict `409` disambiguation for TUI HTTP errors (`ADR-068`):
/// - `urn:pgaaf:error:policy-epoch-stale` -> revocation
/// - `urn:pgaaf:error:precondition-conflict` -> conflict modal (when context + command payload present) or status message, NEVER revocation
/// - all other errors -> status message
pub fn apply_tui_http_error(
    state: &mut TuiState,
    err: &HttpError,
    command_ctx: Option<(&str, &Value)>,
) {
    if err.is_policy_epoch_stale() {
        state.command_prompt = None;
        state.apply_revocation(err.format_status_prefixed());
        return;
    }
    if err.is_precondition_conflict() {
        if let (Some((contract_id, payload)), Some(conflict)) = (command_ctx, err.conflict.clone()) {
            state.open_conflict_modal(contract_id, payload.clone(), conflict, err.detail.clone());
        } else {
            state.status_message = err.format_status_prefixed();
        }
        return;
    }
    state.status_message = err.format_status_prefixed();
}

/// Applies cursor/status transitions from an incoming [`SseMessage`] onto [`TuiState`] (`ADR-069`).
/// Returns `true` when the caller should schedule an SSE reconnect with jittered backoff.
pub fn apply_sse_state_update(state: &mut TuiState, msg: &SseMessage) -> bool {
    match msg {
        SseMessage::Delta { causal_token, .. } => {
            state.sse_status = SseStatus::Connected;
            state.causal_token =
                pgaaf_foundation::advance_causal_token(state.causal_token, *causal_token);
            false
        }
        SseMessage::Resync {
            reason,
            latest_cursor,
            ..
        } => {
            if let Some(tok) = latest_cursor
                .as_deref()
                .and_then(|c| pgaaf_foundation::SseBackfillCursor::parse(c).ok())
                .and_then(|c| {
                    u32::try_from(c.timeline_id)
                        .ok()
                        .map(|timeline_id| pgaaf_foundation::CausalToken {
                            timeline_id,
                            lsn: c.lsn,
                        })
                })
            {
                state.causal_token =
                    pgaaf_foundation::advance_causal_token(state.causal_token, Some(tok));
            }
            state.status_message = format!("SSE resync ({reason}): refreshing");
            if latest_cursor.is_some() {
                state.sse_status = SseStatus::Reconnecting;
                true
            } else {
                false
            }
        }
        SseMessage::Revoked {
            policy_epoch,
            reason,
        } => {
            if let Some(ep) = policy_epoch {
                state.policy_epoch = *ep;
            }
            state.apply_revocation(reason.clone());
            false
        }
        SseMessage::Disconnected(reason) => {
            state.sse_status = SseStatus::Reconnecting;
            state.status_message = reason.clone();
            true
        }
    }
}

fn next_reconnect_instant(attempt: &mut u32) -> Instant {
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ u64::from(*attempt);
    let delay = sse_reconnect_backoff(*attempt, seed);
    *attempt = attempt.saturating_add(1);
    Instant::now() + delay
}

async fn load_active_schema(
    client: &TuiClient,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    success_status: Option<String>,
) -> bool {
    if state.active_schema == "desk" {
        *generic_view = None;
        match client.list_work_items(state.causal_token).await {
            Ok(listed) => {
                state.work_items = listed.items;
                if let Some(tok) = listed.observed_token {
                    state.causal_token = Some(tok);
                }
                if let Some(ep) = listed.policy_epoch {
                    state.policy_epoch = ep;
                }
                if let Some(msg) = success_status {
                    state.status_message = msg;
                }
                true
            }
            Err(err) => {
                apply_tui_http_error(state, &err, None);
                false
            }
        }
    } else {
        let list_contract = state
            .envelope
            .default_list_query(&state.active_schema)
            .map(|op| op.contract_id.clone());
        match list_contract {
            None => {
                let mut view = GenericAppView::from_json_array(
                    state.active_schema.clone(),
                    "",
                    &Value::Array(Vec::new()),
                );
                view.apply_envelope(&state.envelope);
                *generic_view = Some(view);
                if let Some(msg) = success_status {
                    state.status_message = msg;
                }
                true
            }
            Some(contract_id) => {
                match client
                    .execute_query_http(&contract_id, state.causal_token)
                    .await
                {
                    Ok(raw) => {
                        let mut view = GenericAppView::from_json_array(
                            state.active_schema.clone(),
                            &contract_id,
                            &raw.payload,
                        );
                        view.apply_envelope(&state.envelope);
                        *generic_view = Some(view);
                        if let Some(tok) = raw.observed_token {
                            state.causal_token = Some(tok);
                        }
                        if let Some(ep) = raw.policy_epoch {
                            state.policy_epoch = ep;
                        }
                        if let Some(msg) = success_status {
                            state.status_message = msg;
                        }
                        true
                    }
                    Err(err) => {
                        if !err.is_policy_epoch_stale() {
                            let mut view = GenericAppView::from_json_array(
                                state.active_schema.clone(),
                                &contract_id,
                                &Value::Array(Vec::new()),
                            );
                            view.apply_envelope(&state.envelope);
                            *generic_view = Some(view);
                        }
                        apply_tui_http_error(state, &err, None);
                        false
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_sse_message(
    client: &TuiClient,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    sse_handle: &mut Option<JoinHandle<()>>,
    reconnect_attempt: &mut u32,
    next_reconnect_at: &mut Option<Instant>,
    msg: SseMessage,
) {
    if sse_handle.is_none() {
        return;
    }
    let needs_reconnect = apply_sse_state_update(state, &msg);
    match msg {
        SseMessage::Delta {
            event_type,
            payload,
            event_id,
            ..
        } => {
            *reconnect_attempt = 0;
            *next_reconnect_at = None;
            if state.command_prompt.is_some() || state.conflict_modal.is_some() {
                return;
            }
            if sse_refresh_decision(&payload, &state.active_schema) == SseRefreshDecision::Skip {
                if let Some(id) = event_id {
                    state.last_event_id = Some(id);
                }
                return;
            }
            if sync_after_sse_delta(client, state, generic_view, &event_type).await
                && let Some(id) = event_id
            {
                state.last_event_id = Some(id);
            }
        }
        SseMessage::Resync {
            reason,
            latest_cursor,
            ..
        } => {
            if needs_reconnect
                && let Some(h) = sse_handle.take()
            {
                h.abort();
            }
            let refreshed = load_active_schema(
                client,
                state,
                generic_view,
                Some(format!("SSE resync ({reason}): refreshed")),
            )
            .await;
            if refreshed
                && let Some(cursor) = latest_cursor
            {
                state.last_event_id = Some(cursor);
            }
            if needs_reconnect && state.revoked_notice.is_none() {
                *next_reconnect_at = Some(next_reconnect_instant(reconnect_attempt));
            }
        }
        SseMessage::Revoked { .. } => {
            if let Some(h) = sse_handle.take() {
                h.abort();
            }
            *next_reconnect_at = None;
        }
        SseMessage::Disconnected(reason) => {
            if let Some(h) = sse_handle.take() {
                h.abort();
            }
            handle_sse_disconnect(client, state, reason).await;
            if needs_reconnect && state.revoked_notice.is_none() {
                *next_reconnect_at = Some(next_reconnect_instant(reconnect_attempt));
            }
        }
    }
}

async fn sync_after_sse_delta(
    client: &TuiClient,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    event_type: &str,
) -> bool {
    if state.active_schema != "desk" {
        return load_active_schema(
            client,
            state,
            generic_view,
            Some(format!("SSE {event_type} synced")),
        )
        .await;
    }
    match client.list_work_items(state.causal_token).await {
        Ok(listed) => {
            state.work_items = listed.items;
            if let Some(tok) = listed.observed_token {
                state.causal_token = Some(tok);
            }
            if let Some(ep) = listed.policy_epoch {
                state.policy_epoch = ep;
            }
            state.status_message = format!("SSE {event_type} synced");
            true
        }
        Err(err) => {
            apply_tui_http_error(state, &err, None);
            false
        }
    }
}

async fn handle_sse_disconnect(client: &TuiClient, state: &mut TuiState, reason: String) {
    match client.discover().await {
        Ok(env) if env.policy_epoch > state.policy_epoch => {
            state.policy_epoch = env.policy_epoch;
            state.apply_revocation(format!("policy_epoch advanced to {}", env.policy_epoch));
        }
        Err(err) if err.is_policy_epoch_stale() => {
            state.apply_revocation(err.format_status_prefixed());
        }
        _ => {
            state.sse_status = SseStatus::Reconnecting;
            state.status_message = reason;
        }
    }
}

async fn handle_conflict_key_event(
    client: &TuiClient,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    code: KeyCode,
) -> bool {
    let Some(action) = state.conflict_modal.as_ref().map(|m| m.handle_key(code)) else {
        return false;
    };
    match action {
        ConflictAction::Continue => {}
        ConflictAction::Cancel => {
            state.close_conflict_modal();
            load_active_schema(
                client,
                state,
                generic_view,
                Some("Conflict dismissed".to_string()),
            )
            .await;
        }
        ConflictAction::Reload => {
            state.close_conflict_modal();
            load_active_schema(
                client,
                state,
                generic_view,
                Some("Reloaded after conflict".to_string()),
            )
            .await;
        }
        ConflictAction::Reapply {
            contract_id,
            payload,
        } => {
            state.close_conflict_modal();
            // `execute_command_raw` mints a fresh UUIDv7 `Idempotency-Key` header.
            match client.execute_command_raw(&contract_id, &payload).await {
                Ok(res) => {
                    if let Some(tok) = res.commit_token {
                        state.causal_token = Some(tok);
                    }
                    if let Some(ep) = res.policy_epoch {
                        state.policy_epoch = ep;
                    }
                    load_active_schema(
                        client,
                        state,
                        generic_view,
                        Some(format!("Reapplied {contract_id}")),
                    )
                    .await;
                }
                Err(err) => {
                    apply_tui_http_error(state, &err, Some((&contract_id, &payload)));
                }
            }
        }
    }
    true
}

async fn handle_prompt_key_event(
    client: &TuiClient,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    code: KeyCode,
) -> bool {
    let Some(prompt) = state.command_prompt.as_mut() else {
        return false;
    };
    match prompt.handle_key(code, &state.envelope.type_catalog) {
        PromptAction::Continue => {}
        PromptAction::Cancel => {
            state.command_prompt = None;
        }
        PromptAction::Submit {
            contract_id,
            payload,
        } => {
            submit_prompt_command(client, state, generic_view, &contract_id, &payload).await;
        }
    }
    true
}

async fn submit_prompt_command(
    client: &TuiClient,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    contract_id: &str,
    payload: &Value,
) {
    match client.execute_command_raw(contract_id, payload).await {
        Ok(res) => {
            state.command_prompt = None;
            if let Some(tok) = res.commit_token {
                state.causal_token = Some(tok);
            }
            if let Some(ep) = res.policy_epoch {
                state.policy_epoch = ep;
            }
            load_active_schema(
                client,
                state,
                generic_view,
                Some(format!("Executed {contract_id}")),
            )
            .await;
        }
        Err(err) => {
            if err.is_policy_epoch_stale() {
                state.command_prompt = None;
                state.apply_revocation(err.format_status_prefixed());
            } else if err.is_precondition_conflict() {
                if let Some(conflict) = err.conflict.clone() {
                    state.open_conflict_modal(contract_id, payload.clone(), conflict, err.detail);
                } else if let Some(active_prompt) = state.command_prompt.as_mut() {
                    active_prompt.set_error(err.format_status_prefixed());
                }
            } else if let Some(active_prompt) = state.command_prompt.as_mut() {
                active_prompt.set_error(err.format_status_prefixed());
            }
        }
    }
}

async fn create_tui_work_item(
    client: &TuiClient,
    state: &mut TuiState,
    created_counter: &mut u64,
) {
    let title = format!("TUI work item #{created_counter}");
    *created_counter += 1;
    let payload = json!({
        "title": title,
        "priority": 2,
    });
    match client
        .execute_command_raw("desk.create_work_item", &payload)
        .await
    {
        Ok(res) => {
            apply_desk_command_result(client, state, res, format!("Created '{title}'")).await;
        }
        Err(err) => apply_tui_http_error(state, &err, Some(("desk.create_work_item", &payload))),
    }
}

async fn assign_tui_work_item(client: &TuiClient, state: &mut TuiState) {
    let Some(item) = state.selected_item().cloned() else {
        return;
    };
    let payload = json!({
        "work_item_id": item.work_item_id,
        "assignee": "tui-operator",
        "expected_ledger_seq": item.ledger_seq,
    });
    match client
        .execute_command_raw("desk.assign_work_item", &payload)
        .await
    {
        Ok(res) => {
            let msg = format!("Assigned '{}' -> tui-operator", item.title);
            apply_desk_command_result(client, state, res, msg).await;
        }
        Err(err) => apply_tui_http_error(state, &err, Some(("desk.assign_work_item", &payload))),
    }
}

async fn apply_desk_command_result(
    client: &TuiClient,
    state: &mut TuiState,
    res: CommandCallResult,
    status_message: String,
) {
    if let Some(tok) = res.commit_token {
        state.causal_token = Some(tok);
    }
    if let Some(ep) = res.policy_epoch {
        state.policy_epoch = ep;
    }
    if let Ok(listed) = client.list_work_items(state.causal_token).await {
        state.work_items = listed.items;
        if let Some(tok) = listed.observed_token {
            state.causal_token = Some(tok);
        }
    }
    state.status_message = status_message;
}

async fn reconnect_and_rediscover(
    client: &TuiClient,
    config: &TuiConfig,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    tx: &mpsc::UnboundedSender<SseMessage>,
    sse_handle: &mut Option<JoinHandle<()>>,
) -> Result<(), String> {
    if let Some(h) = sse_handle.take() {
        h.abort();
    }
    state.revoked_notice = None;
    let fallback_notice = refresh_discovered_schemas(client, state).await?;
    load_active_schema(client, state, generic_view, None).await;
    match client
        .subscribe_events_with_cursor(
            &config.sse_contract_id,
            state.last_event_id.as_deref(),
            tx.clone(),
        )
        .await
    {
        Ok(h) => {
            state.sse_status = SseStatus::Connected;
            state.status_message = fallback_notice
                .unwrap_or_else(|| format!("Re-discovered at epoch {}", state.policy_epoch));
            *sse_handle = Some(h);
        }
        Err(err) => {
            if err.is_policy_epoch_stale() {
                state.apply_revocation(err.format_status_prefixed());
            } else {
                state.sse_status = SseStatus::Reconnecting;
                state.status_message = err.format_status_prefixed();
            }
        }
    }
    Ok(())
}

async fn refresh_discovered_schemas(
    client: &TuiClient,
    state: &mut TuiState,
) -> Result<Option<String>, String> {
    let env = match client.discover().await {
        Ok(env) => env,
        Err(err) => {
            apply_tui_http_error(state, &err, None);
            return Ok(None);
        }
    };
    state.schema_version = env.schema_version.clone();
    state.policy_epoch = env.policy_epoch;
    let discovered = env.discovered_schemas();
    state.envelope = env;
    if discovered.iter().any(|s| s == &state.active_schema) {
        return Ok(None);
    }
    if discovered.is_empty() {
        return Err("no visible schemas for this principal".to_string());
    }
    let next = if discovered.iter().any(|s| s == "desk") {
        "desk".to_string()
    } else {
        discovered[0].clone()
    };
    let old = std::mem::replace(&mut state.active_schema, next);
    Ok(Some(format!("schema '{old}' is no longer visible")))
}

#[allow(clippy::too_many_arguments)]
async fn handle_main_key_event(
    client: &TuiClient,
    config: &TuiConfig,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    tx: &mpsc::UnboundedSender<SseMessage>,
    sse_handle: &mut Option<JoinHandle<()>>,
    created_counter: &mut u64,
    code: KeyCode,
) -> Result<bool, String> {
    match code {
        KeyCode::Char('q') | KeyCode::Esc => return Ok(true),
        KeyCode::Tab | KeyCode::BackTab => {
            let reverse = matches!(code, KeyCode::BackTab);
            let schemas = state.envelope.discovered_schemas();
            if let Some(next) = next_schema(&schemas, &state.active_schema, reverse) {
                state.active_schema = next;
                state.status_message.clear();
                load_active_schema(client, state, generic_view, None).await;
            }
        }
        KeyCode::Char('c') => {
            state.open_command_prompt();
        }
        KeyCode::Char('j') | KeyCode::Down => {
            if state.active_schema == "desk" {
                state.select_next();
            } else if let Some(view) = generic_view.as_mut() {
                view.select_next();
            }
        }
        KeyCode::Char('k') | KeyCode::Up => {
            if state.active_schema == "desk" {
                state.select_prev();
            } else if let Some(view) = generic_view.as_mut() {
                view.select_prev();
            }
        }
        KeyCode::Char('n') if state.active_schema == "desk" => {
            create_tui_work_item(client, state, created_counter).await;
        }
        KeyCode::Char('a') if state.active_schema == "desk" => {
            assign_tui_work_item(client, state).await;
        }
        KeyCode::Char('r') => {
            reconnect_and_rediscover(client, config, state, generic_view, tx, sse_handle).await?;
        }
        _ => {}
    }
    Ok(false)
}

async fn poll_terminal_event() -> Result<Option<Event>, String> {
    tokio::task::spawn_blocking(|| {
        if event::poll(Duration::from_millis(80))? {
            Ok::<Option<Event>, io::Error>(Some(event::read()?))
        } else {
            Ok(None)
        }
    })
    .await
    .map_err(|e| format!("event poll task failed: {e}"))?
    .map_err(|e| format!("event poll failed: {e}"))
}

/// Full crossterm alternate-screen interactive TUI event loop (`0513` §3).
pub async fn run_interactive(config: TuiConfig) -> Result<(), String> {
    let client = TuiClient::new(&config.gateway_url, config.bearer_token.clone());

    let envelope = client
        .discover()
        .await
        .map_err(|e| e.format_status_prefixed())?;
    let active_schema =
        resolve_initial_schema(&envelope.discovered_schemas(), config.schema.as_deref())?;
    let ops_count = envelope.operations.len();

    let mut state = TuiState::new(envelope.schema_version.clone(), envelope.policy_epoch);
    state.causal_token = config.initial_causal_token;
    state.active_schema = active_schema;
    state.envelope = envelope;

    let mut generic_view: Option<GenericAppView> = None;
    load_active_schema(
        &client,
        &mut state,
        &mut generic_view,
        Some(format!("Discovered {ops_count} ops")),
    )
    .await;

    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut reconnect_attempt: u32 = 0;
    let mut next_reconnect_at: Option<Instant> = None;
    let mut sse_handle: Option<JoinHandle<()>> = match client
        .subscribe_events_with_cursor(
            &config.sse_contract_id,
            state.last_event_id.as_deref(),
            tx.clone(),
        )
        .await
    {
        Ok(h) => {
            state.sse_status = SseStatus::Connected;
            Some(h)
        }
        Err(err) => {
            if err.is_policy_epoch_stale() {
                state.apply_revocation(err.format_status_prefixed());
            } else {
                state.sse_status = SseStatus::Reconnecting;
                state.status_message = err.format_status_prefixed();
                next_reconnect_at = Some(next_reconnect_instant(&mut reconnect_attempt));
            }
            None
        }
    };

    enable_raw_mode().map_err(|e| format!("failed to enable raw mode: {e}"))?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)
        .map_err(|e| format!("failed to enter alternate screen: {e}"))?;
    let _guard = TerminalGuard;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| format!("terminal init failed: {e}"))?;
    let mut created_counter: u64 = 1;

    loop {
        while let Ok(msg) = rx.try_recv() {
            handle_sse_message(
                &client,
                &mut state,
                &mut generic_view,
                &mut sse_handle,
                &mut reconnect_attempt,
                &mut next_reconnect_at,
                msg,
            )
            .await;
        }

        if let Some(due) = next_reconnect_at
            && state.revoked_notice.is_none()
            && Instant::now() >= due
        {
            next_reconnect_at = None;
            while rx.try_recv().is_ok() {}
            try_reconnect_sse(
                &client,
                &config.sse_contract_id,
                &tx,
                &mut state,
                &mut generic_view,
                &mut sse_handle,
                &mut reconnect_attempt,
                &mut next_reconnect_at,
            )
            .await;
        }

        terminal
            .draw(|f| {
                if state.active_schema == "desk" {
                    render(f, &mut state);
                } else if let Some(view) = generic_view.as_mut() {
                    render_generic_app(f, &state, view);
                } else {
                    render(f, &mut state);
                }
            })
            .map_err(|e| format!("terminal draw failed: {e}"))?;

        if let Some(Event::Key(key)) = poll_terminal_event().await? {
            if handle_conflict_key_event(&client, &mut state, &mut generic_view, key.code).await {
                continue;
            }
            if handle_prompt_key_event(&client, &mut state, &mut generic_view, key.code).await {
                continue;
            }
            let should_quit = handle_main_key_event(
                &client,
                &config,
                &mut state,
                &mut generic_view,
                &tx,
                &mut sse_handle,
                &mut created_counter,
                key.code,
            )
            .await?;
            if should_quit {
                break;
            }
        }
    }

    if let Some(h) = sse_handle.take() {
        h.abort();
    }
    let _ = terminal.show_cursor();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn try_reconnect_sse(
    client: &TuiClient,
    sse_contract_id: &str,
    tx: &mpsc::UnboundedSender<SseMessage>,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    sse_handle: &mut Option<JoinHandle<()>>,
    reconnect_attempt: &mut u32,
    next_reconnect_at: &mut Option<Instant>,
) {
    match client
        .subscribe_events_with_cursor(sse_contract_id, state.last_event_id.as_deref(), tx.clone())
        .await
    {
        Ok(h) => {
            state.sse_status = SseStatus::Connected;
            *sse_handle = Some(h);
            if state.last_event_id.is_none()
                && !load_active_schema(
                    client,
                    state,
                    generic_view,
                    Some("SSE reconnected: refreshed".to_string()),
                )
                .await
            {
                if let Some(old) = sse_handle.take() {
                    old.abort();
                }
                if state.revoked_notice.is_none() {
                    state.sse_status = SseStatus::Reconnecting;
                    *next_reconnect_at = Some(next_reconnect_instant(reconnect_attempt));
                }
            }
        }
        Err(err) => {
            if err.is_policy_epoch_stale() {
                state.apply_revocation(err.format_status_prefixed());
            } else {
                state.sse_status = SseStatus::Reconnecting;
                state.status_message = err.format_status_prefixed();
                *next_reconnect_at = Some(next_reconnect_instant(reconnect_attempt));
            }
        }
    }
}
