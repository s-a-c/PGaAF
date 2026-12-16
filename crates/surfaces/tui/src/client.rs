use crate::ui::{
    GenericAppView, PromptAction, SseStatus, TuiState, WorkItemRow, render, render_generic_app,
};
use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use futures_util::StreamExt;
use pgaaf_foundation::CausalToken;
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, COMMIT_TOKEN_HEADER, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER,
    OBSERVED_TOKEN_HEADER, POLICY_EPOCH_HEADER, ProblemDetails, format_causal_token_header,
    parse_causal_token_header, sse_payload_matches_schema,
};
use ratatui::{Terminal, backend::CrosstermBackend};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use uuid::Uuid;

pub const DEFAULT_SSE_CONTRACT_ID: &str = "all";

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

/// Result of `GET /v3/queries/{contract_id}` returning raw JSON payload.
#[derive(Debug, Clone)]
pub struct RawQueryResult {
    pub payload: Value,
    pub observed_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Result of `GET /v3/queries/desk.list_work_items`.
#[derive(Debug, Clone)]
pub struct WorkItemListResult {
    pub items: Vec<WorkItemRow>,
    pub observed_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Result of `POST /v3/commands/*`.
#[derive(Debug, Clone)]
pub struct CommandCallResult {
    pub payload: Value,
    pub commit_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Parsed SSE message delivered from `/v3/events/{contract_id}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseMessage {
    Delta {
        event_type: String,
        payload: Value,
        causal_token: Option<CausalToken>,
    },
    Revoked {
        policy_epoch: Option<i64>,
        reason: String,
    },
    Disconnected(String),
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
    http: Client,
    base_url: String,
    bearer_token: Option<String>,
}

impl TuiClient {
    pub fn new(base_url: impl Into<String>, bearer_token: Option<String>) -> Self {
        Self {
            http: Client::new(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            bearer_token,
        }
    }

    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.bearer_token {
            Some(tok) => req.bearer_auth(tok),
            None => req,
        }
    }

    /// Calls `GET /v3/surface?surface=tui&tier=all`.
    pub async fn discover(&self) -> Result<DiscoveryEnvelope, String> {
        let url = format!("{}/v3/surface?surface=tui&tier=all", self.base_url);
        let resp = self
            .apply_auth(self.http.get(&url))
            .send()
            .await
            .map_err(|e| format!("discover request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format_http_error(resp).await);
        }
        resp.json::<DiscoveryEnvelope>()
            .await
            .map_err(|e| format!("invalid discovery envelope: {e}"))
    }

    /// Calls `GET /v3/queries/desk.list_work_items` with optional `X-Pg-After-Token`.
    pub async fn list_work_items(
        &self,
        after_token: Option<CausalToken>,
    ) -> Result<WorkItemListResult, String> {
        let url = format!("{}/v3/queries/desk.list_work_items", self.base_url);
        let mut req = self.apply_auth(self.http.get(&url));
        if let Some(tok) = after_token {
            req = req.header(AFTER_TOKEN_HEADER, format_causal_token_header(tok));
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("list_work_items request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format_http_error(resp).await);
        }
        let observed_token = resp
            .headers()
            .get(OBSERVED_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| parse_causal_token_header(raw).ok());
        let policy_epoch = resp
            .headers()
            .get(POLICY_EPOCH_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.parse::<i64>().ok());

        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("invalid list_work_items JSON: {e}"))?;
        let items = parse_work_item_rows(&body)?;
        Ok(WorkItemListResult {
            items,
            observed_token,
            policy_epoch,
        })
    }

    /// Calls `GET /v3/queries/{contract_id}` with optional `X-Pg-After-Token` and returns raw JSON.
    pub async fn execute_query_raw(
        &self,
        contract_id: &str,
        after_token: Option<CausalToken>,
    ) -> Result<RawQueryResult, String> {
        let url = format!("{}/v3/queries/{contract_id}", self.base_url);
        let mut req = self.apply_auth(self.http.get(&url));
        if let Some(tok) = after_token {
            req = req.header(AFTER_TOKEN_HEADER, format_causal_token_header(tok));
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("query {contract_id} request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format_http_error(resp).await);
        }
        let observed_token = resp
            .headers()
            .get(OBSERVED_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| parse_causal_token_header(raw).ok());
        let policy_epoch = resp
            .headers()
            .get(POLICY_EPOCH_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.parse::<i64>().ok());
        let payload: Value = resp
            .json()
            .await
            .map_err(|e| format!("invalid query {contract_id} JSON: {e}"))?;
        Ok(RawQueryResult {
            payload,
            observed_token,
            policy_epoch,
        })
    }

    /// Calls `POST /v3/commands/{contract_id}` with UUIDv7 `Idempotency-Key` and an arbitrary JSON payload.
    pub async fn execute_command_raw(
        &self,
        contract_id: &str,
        payload: &Value,
    ) -> Result<CommandCallResult, String> {
        let url = format!("{}/v3/commands/{contract_id}", self.base_url);
        let idem = Uuid::now_v7().to_string();
        let resp = self
            .apply_auth(
                self.http
                    .post(&url)
                    .header(IDEMPOTENCY_KEY_HEADER, idem)
                    .json(payload),
            )
            .send()
            .await
            .map_err(|e| format!("command {contract_id} request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format_http_error(resp).await);
        }
        let commit_token = resp
            .headers()
            .get(COMMIT_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| parse_causal_token_header(raw).ok());
        let policy_epoch = resp
            .headers()
            .get(POLICY_EPOCH_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.parse::<i64>().ok());
        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("invalid command {contract_id} JSON: {e}"))?;
        Ok(CommandCallResult {
            payload: body,
            commit_token,
            policy_epoch,
        })
    }

    /// Calls `POST /v3/commands/desk.create_work_item` with UUIDv7 `Idempotency-Key`.
    pub async fn create_work_item(
        &self,
        title: &str,
        priority: i16,
    ) -> Result<CommandCallResult, String> {
        let url = format!("{}/v3/commands/desk.create_work_item", self.base_url);
        let idem = Uuid::now_v7().to_string();
        let resp = self
            .apply_auth(
                self.http
                    .post(&url)
                    .header(IDEMPOTENCY_KEY_HEADER, idem)
                    .json(&json!({
                        "title": title,
                        "priority": priority,
                    })),
            )
            .send()
            .await
            .map_err(|e| format!("create_work_item request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format_http_error(resp).await);
        }
        let commit_token = resp
            .headers()
            .get(COMMIT_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| parse_causal_token_header(raw).ok());
        let policy_epoch = resp
            .headers()
            .get(POLICY_EPOCH_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.parse::<i64>().ok());
        let payload: Value = resp
            .json()
            .await
            .map_err(|e| format!("invalid create_work_item JSON: {e}"))?;
        Ok(CommandCallResult {
            payload,
            commit_token,
            policy_epoch,
        })
    }

    /// Calls `POST /v3/commands/desk.assign_work_item` with UUIDv7 `Idempotency-Key`.
    pub async fn assign_work_item(
        &self,
        work_item_id: &str,
        assignee: &str,
        expected_ledger_seq: i64,
    ) -> Result<CommandCallResult, String> {
        let url = format!("{}/v3/commands/desk.assign_work_item", self.base_url);
        let idem = Uuid::now_v7().to_string();
        let resp = self
            .apply_auth(
                self.http
                    .post(&url)
                    .header(IDEMPOTENCY_KEY_HEADER, idem)
                    .json(&json!({
                        "work_item_id": work_item_id,
                        "assignee": assignee,
                        "expected_ledger_seq": expected_ledger_seq,
                    })),
            )
            .send()
            .await
            .map_err(|e| format!("assign_work_item request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format_http_error(resp).await);
        }
        let commit_token = resp
            .headers()
            .get(COMMIT_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| parse_causal_token_header(raw).ok());
        let policy_epoch = resp
            .headers()
            .get(POLICY_EPOCH_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.parse::<i64>().ok());
        let payload: Value = resp
            .json()
            .await
            .map_err(|e| format!("invalid assign_work_item JSON: {e}"))?;
        Ok(CommandCallResult {
            payload,
            commit_token,
            policy_epoch,
        })
    }

    /// Opens `GET /v3/events/{contract_id}`, awaits the HTTP response headers so
    /// the subscription is active before returning, and spawns a background task
    /// forwarding parsed `SseMessage` frames into `tx`.
    pub async fn subscribe_events(
        &self,
        contract_id: &str,
        tx: mpsc::UnboundedSender<SseMessage>,
    ) -> Result<JoinHandle<()>, String> {
        let url = format!("{}/v3/events/{contract_id}", self.base_url);
        let resp = self
            .apply_auth(self.http.get(&url).header("accept", "text/event-stream"))
            .send()
            .await
            .map_err(|e| format!("SSE connect failed: {e}"))?;

        let status = resp.status();
        if status.as_u16() == 409 {
            let reason = format_http_error(resp).await;
            let _ = tx.send(SseMessage::Revoked {
                policy_epoch: None,
                reason: reason.clone(),
            });
            return Err(reason);
        }
        if !status.is_success() {
            return Err(format_http_error(resp).await);
        }

        let handle = tokio::spawn(async move {
            let mut stream = resp.bytes_stream();
            let mut parser = SseLineParser::default();

            while let Some(chunk) = stream.next().await {
                let bytes = match chunk {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = tx.send(SseMessage::Disconnected(format!("SSE stream error: {e}")));
                        return;
                    }
                };
                for msg in parser.push_chunk(&String::from_utf8_lossy(&bytes)) {
                    let is_revoked = matches!(msg, SseMessage::Revoked { .. });
                    let _ = tx.send(msg);
                    if is_revoked {
                        return;
                    }
                }
            }
            for msg in parser.finish() {
                let is_revoked = matches!(msg, SseMessage::Revoked { .. });
                let _ = tx.send(msg);
                if is_revoked {
                    return;
                }
            }
            let _ = tx.send(SseMessage::Disconnected(
                "SSE stream closed by gateway".to_string(),
            ));
        });

        Ok(handle)
    }
}

/// Incremental SSE frame parser handling arbitrary TCP chunk boundaries.
#[derive(Default)]
pub(crate) struct SseLineParser {
    buf: String,
    current_event: String,
    data_lines: Vec<String>,
}

impl SseLineParser {
    pub(crate) fn push_chunk(&mut self, chunk: &str) -> Vec<SseMessage> {
        self.buf.push_str(chunk);
        let mut out = Vec::new();
        while let Some(idx) = self.buf.find('\n') {
            let line = self.buf[..idx].trim_end_matches('\r').to_string();
            self.buf.drain(..=idx);
            if let Some(msg) = self.process_line(&line) {
                out.push(msg);
            }
        }
        out
    }

    pub(crate) fn finish(&mut self) -> Vec<SseMessage> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let rem = std::mem::take(&mut self.buf);
            if let Some(msg) = self.process_line(rem.trim_end_matches('\r')) {
                out.push(msg);
            }
        }
        if let Some(msg) = self.flush_event() {
            out.push(msg);
        }
        out
    }

    fn process_line(&mut self, line: &str) -> Option<SseMessage> {
        if line.is_empty() {
            return self.flush_event();
        }
        if line.starts_with(':') {
            return None;
        }
        if let Some(ev) = line.strip_prefix("event:") {
            self.current_event = ev.trim().to_string();
        } else if let Some(data) = line.strip_prefix("data:") {
            self.data_lines.push(data.trim().to_string());
        }
        None
    }

    fn flush_event(&mut self) -> Option<SseMessage> {
        if self.data_lines.is_empty() && self.current_event.is_empty() {
            return None;
        }
        let event_type = std::mem::take(&mut self.current_event);
        let data = std::mem::take(&mut self.data_lines).join("\n");
        let parsed: Value = match serde_json::from_str(&data) {
            Ok(v) => v,
            Err(_) => Value::String(data),
        };

        let is_revoked = event_type == "revoked"
            || parsed
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|k| k == "policy_epoch_revoked");
        if is_revoked {
            let policy_epoch = parsed.get("policy_epoch").and_then(Value::as_i64);
            let reason = parsed
                .get("summary")
                .or_else(|| parsed.get("detail"))
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(|| match policy_epoch {
                    Some(ep) => format!("policy_epoch advanced to {ep}"),
                    None => "policy_epoch revoked by gateway".to_string(),
                });
            return Some(SseMessage::Revoked {
                policy_epoch,
                reason,
            });
        }

        let causal_token = parsed
            .get("causal_token")
            .and_then(Value::as_str)
            .and_then(|raw| parse_causal_token_header(raw).ok())
            .or_else(|| {
                parsed
                    .get("events")
                    .and_then(Value::as_array)
                    .and_then(|events| {
                        events.iter().rev().find_map(|ev| {
                            ev.get("causal_token")
                                .and_then(Value::as_str)
                                .and_then(|raw| parse_causal_token_header(raw).ok())
                        })
                    })
            });

        Some(SseMessage::Delta {
            event_type: if event_type.is_empty() {
                "delta".to_string()
            } else {
                event_type
            },
            payload: parsed,
            causal_token,
        })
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

async fn format_http_error(resp: reqwest::Response) -> String {
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    if let Ok(problem) = serde_json::from_str::<ProblemDetails>(&text) {
        return format!("HTTP {status} {}: {}", problem.title, problem.detail);
    }
    format!("HTTP {status}: {text}")
}

/// Headless `--smoke` mode exercising discover, create_work_item, list_work_items
/// with `X-Pg-After-Token`, and SSE wakeup delivery, then printing `PGAAF_TUI_SMOKE_OK` JSON.
pub async fn run_smoke(config: TuiConfig) -> Result<SmokeReport, String> {
    let client = TuiClient::new(&config.gateway_url, config.bearer_token.clone());

    let envelope = client.discover().await?;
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
            .await?;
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
        .await?;

    let title = config
        .smoke_title
        .unwrap_or_else(|| "PGaAF TUI smoke work item".to_string());
    let created = client.create_work_item(&title, 2).await?;
    let created_id = created
        .payload
        .get("work_item_id")
        .and_then(Value::as_str)
        .map(String::from);

    let after_token = created.commit_token.or(config.initial_causal_token);
    let listed = client.list_work_items(after_token).await?;

    let sse_msg = tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await
        .map_err(|_| "timed out waiting for SSE delta event".to_string())?
        .ok_or_else(|| "SSE channel closed before receiving delta".to_string())?;

    sse_handle.abort();

    let sse_event_type = match sse_msg {
        SseMessage::Delta { event_type, .. } => event_type,
        SseMessage::Revoked { reason, .. } => {
            return Err(format!("SSE stream revoked during smoke run: {reason}"));
        }
        SseMessage::Disconnected(reason) => {
            return Err(format!("SSE stream disconnected during smoke run: {reason}"));
        }
    };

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

async fn load_active_schema(
    client: &TuiClient,
    state: &mut TuiState,
    generic_view: &mut Option<GenericAppView>,
    success_status: Option<String>,
) {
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
            }
            Err(err) => {
                if err.starts_with("HTTP 409") {
                    state.apply_revocation(err);
                } else {
                    state.status_message = err;
                }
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
            }
            Some(contract_id) => {
                match client.execute_query_raw(&contract_id, state.causal_token).await {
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
                    }
                    Err(err) => {
                        if err.starts_with("HTTP 409") {
                            state.apply_revocation(err);
                        } else {
                            let mut view = GenericAppView::from_json_array(
                                state.active_schema.clone(),
                                &contract_id,
                                &Value::Array(Vec::new()),
                            );
                            view.apply_envelope(&state.envelope);
                            *generic_view = Some(view);
                            state.status_message = err;
                        }
                    }
                }
            }
        }
    }
}

/// Full crossterm alternate-screen interactive TUI event loop (`0513` §3).
pub async fn run_interactive(config: TuiConfig) -> Result<(), String> {
    let client = TuiClient::new(&config.gateway_url, config.bearer_token.clone());

    let envelope = client.discover().await?;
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
    let mut sse_handle: Option<JoinHandle<()>> =
        match client.subscribe_events(&config.sse_contract_id, tx.clone()).await {
            Ok(h) => {
                state.sse_status = SseStatus::Connected;
                Some(h)
            }
            Err(err) => {
                if err.contains("409") || err.to_lowercase().contains("epoch") {
                    state.apply_revocation(err);
                } else {
                    state.sse_status = SseStatus::Reconnecting;
                    state.status_message = err;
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
            match msg {
                SseMessage::Delta {
                    event_type,
                    payload,
                    causal_token,
                } => {
                    state.sse_status = SseStatus::Connected;
                    if let Some(tok) = causal_token {
                        state.causal_token = Some(tok);
                    }
                    if state.command_prompt.is_some() {
                        continue;
                    }
                    if sse_refresh_decision(&payload, &state.active_schema)
                        == SseRefreshDecision::Skip
                    {
                        continue;
                    }
                    if state.active_schema == "desk" {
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
                            }
                            Err(err) => {
                                if err.contains("409") {
                                    state.apply_revocation(err);
                                } else {
                                    state.status_message = err;
                                }
                            }
                        }
                    } else {
                        load_active_schema(
                            &client,
                            &mut state,
                            &mut generic_view,
                            Some(format!("SSE {event_type} synced")),
                        )
                        .await;
                    }
                }
                SseMessage::Revoked {
                    policy_epoch,
                    reason,
                } => {
                    if let Some(ep) = policy_epoch {
                        state.policy_epoch = ep;
                    }
                    state.apply_revocation(reason);
                }
                SseMessage::Disconnected(reason) => {
                    // Check whether the disconnect was triggered by a policy_epoch bump.
                    match client.discover().await {
                        Ok(env) if env.policy_epoch > state.policy_epoch => {
                            state.policy_epoch = env.policy_epoch;
                            state.apply_revocation(format!(
                                "policy_epoch advanced to {}",
                                env.policy_epoch
                            ));
                        }
                        Err(err) if err.contains("409") => {
                            state.apply_revocation(err);
                        }
                        _ => {
                            state.sse_status = SseStatus::Reconnecting;
                            state.status_message = reason;
                        }
                    }
                }
            }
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

        let polled_event = tokio::task::spawn_blocking(|| {
            if event::poll(Duration::from_millis(80))? {
                Ok::<Option<Event>, io::Error>(Some(event::read()?))
            } else {
                Ok(None)
            }
        })
        .await
        .map_err(|e| format!("event poll task failed: {e}"))?
        .map_err(|e| format!("event poll failed: {e}"))?;

        if let Some(Event::Key(key)) = polled_event {
            if let Some(prompt) = state.command_prompt.as_mut() {
                match prompt.handle_key(key.code) {
                    PromptAction::Continue => {}
                    PromptAction::Cancel => {
                        state.command_prompt = None;
                    }
                    PromptAction::Submit {
                        contract_id,
                        payload,
                    } => match client.execute_command_raw(&contract_id, &payload).await {
                        Ok(res) => {
                            state.command_prompt = None;
                            if let Some(tok) = res.commit_token {
                                state.causal_token = Some(tok);
                            }
                            if let Some(ep) = res.policy_epoch {
                                state.policy_epoch = ep;
                            }
                            load_active_schema(
                                &client,
                                &mut state,
                                &mut generic_view,
                                Some(format!("Executed {contract_id}")),
                            )
                            .await;
                        }
                        Err(err) => {
                            if err.starts_with("HTTP 409") {
                                state.command_prompt = None;
                                state.apply_revocation(err);
                            } else if let Some(active_prompt) = state.command_prompt.as_mut() {
                                active_prompt.set_error(err);
                            }
                        }
                    },
                }
                continue;
            }

            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => break,
                KeyCode::Tab | KeyCode::BackTab => {
                    let reverse = matches!(key.code, KeyCode::BackTab);
                    let schemas = state.envelope.discovered_schemas();
                    if let Some(next) = next_schema(&schemas, &state.active_schema, reverse) {
                        state.active_schema = next;
                        state.status_message.clear();
                        load_active_schema(&client, &mut state, &mut generic_view, None).await;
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
                    let title = format!("TUI work item #{created_counter}");
                    created_counter += 1;
                    match client.create_work_item(&title, 2).await {
                        Ok(res) => {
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
                            state.status_message = format!("Created '{title}'");
                        }
                        Err(err) => {
                            if err.contains("409") {
                                state.apply_revocation(err);
                            } else {
                                state.status_message = err;
                            }
                        }
                    }
                }
                KeyCode::Char('a') if state.active_schema == "desk" => {
                    if let Some(item) = state.selected_item().cloned() {
                        match client
                            .assign_work_item(&item.work_item_id, "tui-operator", item.ledger_seq)
                            .await
                        {
                            Ok(res) => {
                                if let Some(tok) = res.commit_token {
                                    state.causal_token = Some(tok);
                                }
                                if let Some(ep) = res.policy_epoch {
                                    state.policy_epoch = ep;
                                }
                                if let Ok(listed) = client.list_work_items(state.causal_token).await
                                {
                                    state.work_items = listed.items;
                                    if let Some(tok) = listed.observed_token {
                                        state.causal_token = Some(tok);
                                    }
                                }
                                state.status_message =
                                    format!("Assigned '{}' -> tui-operator", item.title);
                            }
                            Err(err) => {
                                if err.contains("409") {
                                    state.apply_revocation(err);
                                } else {
                                    state.status_message = err;
                                }
                            }
                        }
                    }
                }
                KeyCode::Char('r') => {
                    if let Some(h) = sse_handle.take() {
                        h.abort();
                    }
                    state.revoked_notice = None;
                    let mut fallback_notice: Option<String> = None;
                    match client.discover().await {
                        Ok(env) => {
                            state.schema_version = env.schema_version.clone();
                            state.policy_epoch = env.policy_epoch;
                            let discovered = env.discovered_schemas();
                            state.envelope = env;
                            if !discovered.iter().any(|s| s == &state.active_schema) {
                                if discovered.is_empty() {
                                    return Err("no visible schemas for this principal".to_string());
                                }
                                let next = if discovered.iter().any(|s| s == "desk") {
                                    "desk".to_string()
                                } else {
                                    discovered[0].clone()
                                };
                                let old = std::mem::replace(&mut state.active_schema, next);
                                fallback_notice =
                                    Some(format!("schema '{old}' is no longer visible"));
                            }
                        }
                        Err(err) => {
                            state.status_message = err;
                        }
                    }
                    load_active_schema(&client, &mut state, &mut generic_view, None).await;
                    match client
                        .subscribe_events(&config.sse_contract_id, tx.clone())
                        .await
                    {
                        Ok(h) => {
                            state.sse_status = SseStatus::Connected;
                            state.status_message = fallback_notice.unwrap_or_else(|| {
                                format!("Re-discovered at epoch {}", state.policy_epoch)
                            });
                            sse_handle = Some(h);
                        }
                        Err(err) => {
                            state.sse_status = SseStatus::Reconnecting;
                            state.status_message = err;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(h) = sse_handle.take() {
        h.abort();
    }
    let _ = terminal.show_cursor();
    Ok(())
}
