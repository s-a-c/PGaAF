use pgaaf_foundation::{CausalToken, DiscoveryEnvelope, GatewayHttpClient};
pub use pgaaf_foundation::{
    CommandCallResult, DEFAULT_SSE_CONTRACT_ID, HttpError, RawQueryResult, SseLineParser,
    SseMessage,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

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

/// Async HTTP/SSE gateway client for `crates/surfaces/desktop-slint`.
///
/// Consumes the Wave 1/3 gateway HTTP/SSE wire contract over OAuth 2.1 Bearer tokens
/// with zero PostgreSQL drivers (`A7`).
#[derive(Debug, Clone)]
pub struct DesktopClient {
    inner: GatewayHttpClient,
}

impl DesktopClient {
    pub fn new(base_url: impl Into<String>, bearer_token: Option<String>) -> Self {
        Self {
            inner: GatewayHttpClient::new("desktop-slint", base_url, bearer_token),
        }
    }

    pub fn base_url(&self) -> &str {
        self.inner.base_url()
    }

    /// Calls `GET /v3/surface?surface=desktop-slint&tier=all`.
    pub async fn discover(&self) -> Result<DiscoveryEnvelope, String> {
        self.inner.discover().await.map_err(|e| e.to_string())
    }

    /// Calls `GET /v3/queries/desk.list_work_items` with optional `X-Pg-After-Token`.
    pub async fn list_work_items(
        &self,
        after_token: Option<CausalToken>,
    ) -> Result<WorkItemListResult, String> {
        let res = self
            .execute_query_raw("desk.list_work_items", after_token)
            .await
            .map_err(|e| e.to_string())?;
        let items = parse_work_item_rows(&res.payload)?;
        Ok(WorkItemListResult {
            items,
            observed_token: res.observed_token,
            policy_epoch: res.policy_epoch,
        })
    }

    /// Calls `POST /v3/commands/desk.create_work_item` with UUIDv7 `Idempotency-Key`.
    pub async fn create_work_item(
        &self,
        title: &str,
        priority: i16,
    ) -> Result<CommandCallResult, String> {
        self.execute_command_raw(
            "desk.create_work_item",
            &json!({
                "title": title,
                "priority": priority,
            }),
        )
        .await
        .map_err(|e| e.to_string())
    }

    /// Calls `GET /v3/queries/{contract_id}` with optional `X-Pg-After-Token`.
    pub async fn execute_query_raw(
        &self,
        contract_id: &str,
        after_token: Option<CausalToken>,
    ) -> Result<RawQueryResult, HttpError> {
        self.inner.execute_query_raw(contract_id, after_token).await
    }

    /// Calls `POST /v3/commands/{contract_id}` with UUIDv7 `Idempotency-Key`.
    pub async fn execute_command_raw(
        &self,
        contract_id: &str,
        payload: &Value,
    ) -> Result<CommandCallResult, HttpError> {
        self.inner.execute_command_raw(contract_id, payload).await
    }

    /// Opens `GET /v3/events/{contract_id}`, awaits the HTTP response headers, and spawns
    /// a background task forwarding parsed `SseMessage` frames into `tx`.
    pub async fn subscribe_events(
        &self,
        contract_id: &str,
        tx: mpsc::UnboundedSender<SseMessage>,
    ) -> Result<JoinHandle<()>, String> {
        self.inner
            .subscribe_events(contract_id, tx, "message")
            .await
            .map_err(|e| e.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_foundation::{PgLsn, format_causal_token_header};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use uuid::Uuid;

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
