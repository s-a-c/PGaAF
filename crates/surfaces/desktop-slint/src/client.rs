use futures_util::StreamExt;
use pgaaf_foundation::CausalToken;
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, COMMIT_TOKEN_HEADER, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER,
    OBSERVED_TOKEN_HEADER, POLICY_EPOCH_HEADER, ProblemDetails, format_causal_token_header,
    parse_causal_token_header,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use uuid::Uuid;

pub const DEFAULT_SSE_CONTRACT_ID: &str = "all";

/// Work item row rendered by the Slint desktop LedgerDesk view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopWorkItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: i32,
    pub assignee: String,
    pub ledger_seq: i64,
}

/// Result of `GET /v3/queries/desk.list_work_items`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemListResult {
    pub items: Vec<DesktopWorkItem>,
    pub observed_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Result of `GET /v3/queries/{contract_id}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawQueryResult {
    pub payload: Value,
    pub observed_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Structured HTTP/transport error returned by raw `DesktopClient` methods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpError {
    pub status: u16,
    pub title: String,
    pub detail: String,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.status == 0 {
            return f.write_str(&self.detail);
        }
        if !self.title.is_empty() {
            write!(f, "{} ({}): {}", self.title, self.status, self.detail)
        } else if self.detail.is_empty() {
            write!(f, "HTTP {}", self.status)
        } else {
            write!(f, "HTTP {}: {}", self.status, self.detail)
        }
    }
}

impl std::error::Error for HttpError {}

/// Result of `POST /v3/commands/*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCallResult {
    pub payload: Value,
    pub commit_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Parsed SSE frame delivered from `GET /v3/events/{contract_id}`.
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

/// Async HTTP/SSE gateway client for `crates/surfaces/desktop-slint`.
///
/// Consumes the Wave 1/3 gateway HTTP/SSE wire contract over OAuth 2.1 Bearer tokens
/// with zero PostgreSQL drivers (`A7`).
#[derive(Debug, Clone)]
pub struct DesktopClient {
    http: Client,
    base_url: String,
    bearer_token: Option<String>,
}

impl DesktopClient {
    pub fn new(base_url: impl Into<String>, bearer_token: Option<String>) -> Self {
        Self {
            http: Client::new(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            bearer_token,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.bearer_token {
            Some(tok) if !tok.trim().is_empty() => req.bearer_auth(tok.trim()),
            _ => req,
        }
    }

    /// Calls `GET /v3/surface?surface=desktop-slint&tier=all`.
    pub async fn discover(&self) -> Result<DiscoveryEnvelope, String> {
        let url = format!("{}/v3/surface?surface=desktop-slint&tier=all", self.base_url);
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

    /// Calls `GET /v3/queries/{contract_id}` with optional `X-Pg-After-Token`.
    pub async fn execute_query_raw(
        &self,
        contract_id: &str,
        after_token: Option<CausalToken>,
    ) -> Result<RawQueryResult, HttpError> {
        let url = format!("{}/v3/queries/{contract_id}", self.base_url);
        let mut req = self.apply_auth(self.http.get(&url));
        if let Some(tok) = after_token {
            req = req.header(AFTER_TOKEN_HEADER, format_causal_token_header(tok));
        }
        let resp = req.send().await.map_err(|e| HttpError {
            status: 0,
            title: String::new(),
            detail: e.to_string(),
        })?;
        if !resp.status().is_success() {
            return Err(parse_http_error(resp).await);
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
        let payload: Value = resp.json().await.map_err(|e| HttpError {
            status: 0,
            title: String::new(),
            detail: e.to_string(),
        })?;
        Ok(RawQueryResult {
            payload,
            observed_token,
            policy_epoch,
        })
    }

    /// Calls `POST /v3/commands/{contract_id}` with UUIDv7 `Idempotency-Key`.
    pub async fn execute_command_raw(
        &self,
        contract_id: &str,
        payload: &Value,
    ) -> Result<CommandCallResult, HttpError> {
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
            .map_err(|e| HttpError {
                status: 0,
                title: String::new(),
                detail: e.to_string(),
            })?;
        if !resp.status().is_success() {
            return Err(parse_http_error(resp).await);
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
        let body: Value = resp.json().await.map_err(|e| HttpError {
            status: 0,
            title: String::new(),
            detail: e.to_string(),
        })?;
        Ok(CommandCallResult {
            payload: body,
            commit_token,
            policy_epoch,
        })
    }

    /// Opens `GET /v3/events/{contract_id}`, awaits the HTTP response headers, and spawns
    /// a background task forwarding parsed `SseMessage` frames into `tx`.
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
pub struct SseLineParser {
    buf: String,
    current_event: String,
    data_lines: Vec<String>,
}

impl SseLineParser {
    pub fn push_chunk(&mut self, chunk: &str) -> Vec<SseMessage> {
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

    pub fn finish(&mut self) -> Vec<SseMessage> {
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
                    .and_then(|arr| {
                        arr.iter()
                            .filter_map(|ev| {
                                ev.get("causal_token")
                                    .and_then(Value::as_str)
                                    .and_then(|raw| parse_causal_token_header(raw).ok())
                            })
                            .next_back()
                    })
            });

        Some(SseMessage::Delta {
            event_type: if event_type.is_empty() {
                "message".to_string()
            } else {
                event_type
            },
            payload: parsed,
            causal_token,
        })
    }
}

/// Parses `desk.list_work_items` JSON payloads into `DesktopWorkItem` rows.
pub fn parse_work_item_rows(body: &Value) -> Result<Vec<DesktopWorkItem>, String> {
    let list = match body {
        Value::Array(arr) => arr.as_slice(),
        Value::Object(map) => {
            if let Some(Value::Array(arr)) = map
                .get("items")
                .or_else(|| map.get("work_items"))
                .or_else(|| map.get("rows"))
            {
                arr.as_slice()
            } else {
                return Ok(Vec::new());
            }
        }
        Value::Null => return Ok(Vec::new()),
        _ => return Err("unexpected list_work_items payload shape".to_string()),
    };

    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let id = obj
            .get("public_id")
            .or_else(|| obj.get("work_item_id"))
            .or_else(|| obj.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("(untitled)")
            .to_string();
        let status = obj
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("open")
            .to_string();
        let priority = obj
            .get("priority")
            .and_then(Value::as_i64)
            .unwrap_or(2) as i32;
        let assignee = obj
            .get("assignee")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let ledger_seq = obj
            .get("ledger_seq")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        out.push(DesktopWorkItem {
            id,
            title,
            status,
            priority,
            assignee,
            ledger_seq,
        });
    }
    Ok(out)
}

async fn parse_http_error(resp: reqwest::Response) -> HttpError {
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    if let Ok(problem) = serde_json::from_str::<ProblemDetails>(&body) {
        return HttpError {
            status,
            title: problem.title,
            detail: problem.detail,
        };
    }
    HttpError {
        status,
        title: String::new(),
        detail: body.trim().to_string(),
    }
}

async fn format_http_error(resp: reqwest::Response) -> String {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if let Ok(problem) = serde_json::from_str::<ProblemDetails>(&body) {
        return format!("{} ({}): {}", problem.title, problem.status, problem.detail);
    }
    if body.trim().is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {}", body.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_foundation::PgLsn;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_gateway() -> String {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock gateway");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or_default();
                    let lower = req.to_ascii_lowercase();

                    assert!(
                        lower.contains("authorization: bearer test-bearer"),
                        "missing bearer auth header in request: {req}"
                    );

                    if first_line.starts_with("GET /v3/surface?surface=desktop-slint&tier=all ") {
                        let body = json!({
                            "schema_version": "3.2",
                            "surface": "desktop-slint",
                            "policy_epoch": 7,
                            "operations": [],
                            "error_catalog": []
                        })
                        .to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if first_line.starts_with("GET /v3/queries/desk.list_work_items ") {
                        assert!(
                            lower.contains("x-pg-after-token: 1:0/1000"),
                            "missing X-Pg-After-Token header: {req}"
                        );
                        let body = json!([
                            {
                                "public_id": "wi-100",
                                "title": "Inspect desktop-slint",
                                "status": "open",
                                "priority": 1,
                                "assignee": "bob",
                                "ledger_seq": 42
                            }
                        ])
                        .to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Pg-Observed-Token: 1:0/1020\r\nX-Pg-Policy-Epoch: 7\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if first_line.starts_with("POST /v3/commands/desk.create_work_item ") {
                        let idem_line = req
                            .lines()
                            .find(|l| l.to_ascii_lowercase().starts_with("idempotency-key:"))
                            .expect("Idempotency-Key header required");
                        let idem_val = idem_line.split_once(':').expect("colon").1.trim();
                        let parsed = Uuid::parse_str(idem_val).expect("UUID idempotency key");
                        assert_eq!(parsed.get_version_num(), 7, "Idempotency-Key must be UUIDv7");

                        let body = json!({ "public_id": "wi-101" }).to_string();
                        let resp = format!(
                            "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nX-Pg-Commit-Token: 1:0/2000\r\nX-Pg-Policy-Epoch: 7\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if first_line.starts_with("GET /v3/queries/catalog.list_items ") {
                        assert!(
                            lower.contains("x-pg-after-token: 1:0/1000"),
                            "missing X-Pg-After-Token header: {req}"
                        );
                        let body = json!([
                            {
                                "sku": "CAT-1",
                                "name": "Sprocket"
                            }
                        ])
                        .to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Pg-Observed-Token: 1:0/1030\r\nX-Pg-Policy-Epoch: 7\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if first_line.starts_with("POST /v3/commands/catalog.create_item ") {
                        let idem_line = req
                            .lines()
                            .find(|l| l.to_ascii_lowercase().starts_with("idempotency-key:"))
                            .expect("Idempotency-Key header required");
                        let idem_val = idem_line.split_once(':').expect("colon").1.trim();
                        let parsed = Uuid::parse_str(idem_val).expect("UUID idempotency key");
                        assert_eq!(parsed.get_version_num(), 7, "Idempotency-Key must be UUIDv7");

                        let body = json!({ "sku": "CAT-1" }).to_string();
                        let resp = format!(
                            "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nX-Pg-Commit-Token: 1:0/2005\r\nX-Pg-Policy-Epoch: 7\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if first_line.starts_with("GET /v3/queries/inventory.list_items ") {
                        let problem = json!({
                            "type": "urn:pgaaf:error:not_found",
                            "title": "Not Found",
                            "status": 404,
                            "instance": "req-404",
                            "cli_exit_code": 65,
                            "mcp_is_error": true,
                            "retryable": false,
                            "detail": "uncompiled schema inventory",
                            "correlation_id": "req-404"
                        })
                        .to_string();
                        let resp = format!(
                            "HTTP/1.1 404 Not Found\r\nContent-Type: application/problem+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            problem.len(),
                            problem
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else if first_line.starts_with("GET /v3/events/all ") {
                        let sse_body = concat!(
                            "event: delta\n",
                            "data: {\"causal_token\":\"1:0/2010\",\"events\":[]}\n\n",
                            "event: revoked\n",
                            "data: {\"policy_epoch\":8}\n\n"
                        );
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n{}",
                            sse_body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else {
                        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                });
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn desktop_client_speaks_wave3_http_and_sse_wire_contract() {
        let base_url = spawn_mock_gateway().await;
        let client = DesktopClient::new(base_url, Some("test-bearer".to_string()));

        let env = client.discover().await.expect("discover");
        assert_eq!(env.schema_version, "3.2");
        assert_eq!(env.surface, "desktop-slint");
        assert_eq!(env.policy_epoch, 7);

        let after = CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/1000").expect("lsn"),
        };
        let list = client
            .list_work_items(Some(after))
            .await
            .expect("list_work_items");
        assert_eq!(list.items.len(), 1);
        assert_eq!(list.items[0].id, "wi-100");
        assert_eq!(list.items[0].title, "Inspect desktop-slint");
        assert_eq!(
            list.observed_token.map(format_causal_token_header).as_deref(),
            Some("1:0/1020")
        );

        let cmd = client
            .create_work_item("Ship Wave 3", 1)
            .await
            .expect("create_work_item");
        assert_eq!(
            cmd.commit_token.map(format_causal_token_header).as_deref(),
            Some("1:0/2000")
        );

        let raw_query = client
            .execute_query_raw("catalog.list_items", Some(after))
            .await
            .expect("execute_query_raw");
        assert_eq!(
            raw_query.payload,
            json!([{ "sku": "CAT-1", "name": "Sprocket" }])
        );
        assert_eq!(
            raw_query
                .observed_token
                .map(format_causal_token_header)
                .as_deref(),
            Some("1:0/1030")
        );
        assert_eq!(raw_query.policy_epoch, Some(7));

        let raw_cmd = client
            .execute_command_raw("catalog.create_item", &json!({"sku": "CAT-1"}))
            .await
            .expect("execute_command_raw");
        assert_eq!(raw_cmd.payload, json!({ "sku": "CAT-1" }));
        assert_eq!(
            raw_cmd
                .commit_token
                .map(format_causal_token_header)
                .as_deref(),
            Some("1:0/2005")
        );

        let missing_err = client
            .execute_query_raw("inventory.list_items", None)
            .await
            .expect_err("404 problem must return HttpError");
        assert_eq!(missing_err.status, 404);
        assert_eq!(missing_err.title, "Not Found");
        assert_eq!(missing_err.detail, "uncompiled schema inventory");
        assert_eq!(
            missing_err.to_string(),
            "Not Found (404): uncompiled schema inventory"
        );

        let (tx, mut rx) = mpsc::unbounded_channel();
        let handle = client
            .subscribe_events(DEFAULT_SSE_CONTRACT_ID, tx)
            .await
            .expect("subscribe_events");

        let first = rx.recv().await.expect("delta message");
        match first {
            SseMessage::Delta {
                event_type,
                causal_token,
                ..
            } => {
                assert_eq!(event_type, "delta");
                assert_eq!(
                    causal_token.map(format_causal_token_header).as_deref(),
                    Some("1:0/2010")
                );
            }
            other => panic!("expected Delta, got {other:?}"),
        }

        let second = rx.recv().await.expect("revoked message");
        match second {
            SseMessage::Revoked { policy_epoch, .. } => {
                assert_eq!(policy_epoch, Some(8));
            }
            other => panic!("expected Revoked, got {other:?}"),
        }

        let _ = handle.await;
    }
}
