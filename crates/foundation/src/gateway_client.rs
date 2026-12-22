use crate::{CausalToken, parse_causal_token_header};
use serde_json::Value;
use std::fmt;

pub const DEFAULT_SSE_CONTRACT_ID: &str = "all";

/// Result of `GET /v3/queries/{contract_id}` returning raw JSON payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawQueryResult {
    pub payload: Value,
    pub observed_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Result of `POST /v3/commands/*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCallResult {
    pub payload: Value,
    pub commit_token: Option<CausalToken>,
    pub policy_epoch: Option<i64>,
}

/// Structured HTTP/transport error returned by gateway HTTP client wrappers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpError {
    pub status: u16,
    pub problem_type: String,
    pub title: String,
    pub detail: String,
    pub retryable: bool,
    pub retry_after_secs: Option<u64>,
}

impl HttpError {
    /// Returns `true` iff this error is a `409 Policy Epoch Stale` revocation response
    /// (distinct from normal retryable `409` domain conflicts like precondition mismatches).
    pub fn is_policy_epoch_stale(&self) -> bool {
        self.status == 409
            && (self.problem_type == "urn:pgaaf:error:policy-epoch-stale"
                || self.title.eq_ignore_ascii_case("Policy Epoch Stale"))
    }

    /// Returns `true` iff this error is a `503 Service Unavailable` backpressure response.
    pub fn is_service_unavailable(&self) -> bool {
        self.status == 503
    }

    /// Formats the error with an `HTTP {status}` prefix when `status != 0`
    /// (e.g., `HTTP 409 Policy Epoch Stale: ...`), preserving status-prefix checks.
    pub fn format_status_prefixed(&self) -> String {
        if self.status == 0 {
            return self.detail.clone();
        }
        if !self.title.is_empty() {
            format!("HTTP {} {}: {}", self.status, self.title, self.detail)
        } else if self.detail.is_empty() {
            format!("HTTP {}", self.status)
        } else {
            format!("HTTP {}: {}", self.status, self.detail)
        }
    }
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

/// Incremental SSE frame parser handling arbitrary TCP chunk boundaries.
#[derive(Debug, Clone)]
pub struct SseLineParser {
    buf: String,
    current_event: String,
    data_lines: Vec<String>,
    default_event_type: String,
}

impl Default for SseLineParser {
    fn default() -> Self {
        Self::with_default_event_type("delta")
    }
}

impl SseLineParser {
    pub fn with_default_event_type(default_event_type: impl Into<String>) -> Self {
        Self {
            buf: String::new(),
            current_event: String::new(),
            data_lines: Vec::new(),
            default_event_type: default_event_type.into(),
        }
    }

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
                self.default_event_type.clone()
            } else {
                event_type
            },
            payload: parsed,
            causal_token,
        })
    }
}

#[cfg(feature = "http-client")]
mod http_impl {
    use super::{CommandCallResult, HttpError, RawQueryResult, SseLineParser, SseMessage};
    use crate::{
        AFTER_TOKEN_HEADER, COMMIT_TOKEN_HEADER, CausalToken, DiscoveryEnvelope,
        IDEMPOTENCY_KEY_HEADER, OBSERVED_TOKEN_HEADER, POLICY_EPOCH_HEADER, ProblemDetails,
        format_causal_token_header, parse_causal_token_header,
    };
    use futures_util::StreamExt;
    use reqwest::Client;
    use serde_json::Value;
    use tokio::sync::mpsc;
    use tokio::task::JoinHandle;
    use uuid::Uuid;

    /// Shared async HTTP/SSE gateway client for out-of-process surfaces (`tui`, `desktop-slint`).
    #[derive(Debug, Clone)]
    pub struct GatewayHttpClient {
        http: Client,
        surface: String,
        base_url: String,
        bearer_token: Option<String>,
    }

    impl GatewayHttpClient {
        pub fn new(
            surface: impl Into<String>,
            base_url: impl Into<String>,
            bearer_token: Option<String>,
        ) -> Self {
            Self {
                http: Client::new(),
                surface: surface.into(),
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

        /// Calls `GET /v3/surface?surface={surface}&tier=all`.
        pub async fn discover(&self) -> Result<DiscoveryEnvelope, HttpError> {
            let url = format!("{}/v3/surface?surface={}&tier=all", self.base_url, self.surface);
            let resp = self
                .apply_auth(self.http.get(&url))
                .send()
                .await
                .map_err(|e| transport_error(format!("discover request failed: {e}")))?;
            if !resp.status().is_success() {
                return Err(parse_http_error(resp).await);
            }
            resp.json::<DiscoveryEnvelope>()
                .await
                .map_err(|e| transport_error(format!("invalid discovery envelope: {e}")))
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
            let resp = req
                .send()
                .await
                .map_err(|e| transport_error(format!("query {contract_id} request failed: {e}")))?;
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
            let payload: Value = resp
                .json()
                .await
                .map_err(|e| transport_error(format!("invalid query {contract_id} JSON: {e}")))?;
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
                .map_err(|e| {
                    transport_error(format!("command {contract_id} request failed: {e}"))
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
            let body: Value = resp
                .json()
                .await
                .map_err(|e| transport_error(format!("invalid command {contract_id} JSON: {e}")))?;
            Ok(CommandCallResult {
                payload: body,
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
            default_event_type: &str,
        ) -> Result<JoinHandle<()>, HttpError> {
            let url = format!("{}/v3/events/{contract_id}", self.base_url);
            let resp = self
                .apply_auth(self.http.get(&url).header("accept", "text/event-stream"))
                .send()
                .await
                .map_err(|e| transport_error(format!("SSE connect failed: {e}")))?;

            let status = resp.status();
            if status.as_u16() == 409 {
                let err = parse_http_error(resp).await;
                let _ = tx.send(SseMessage::Revoked {
                    policy_epoch: None,
                    reason: err.to_string(),
                });
                return Err(err);
            }
            if !status.is_success() {
                return Err(parse_http_error(resp).await);
            }

            let default_event_type = default_event_type.to_string();
            let handle = tokio::spawn(async move {
                let mut stream = resp.bytes_stream();
                let mut parser = SseLineParser::with_default_event_type(default_event_type);

                while let Some(chunk) = stream.next().await {
                    let bytes = match chunk {
                        Ok(b) => b,
                        Err(e) => {
                            let _ = tx.send(SseMessage::Disconnected(format!(
                                "SSE stream error: {e}"
                            )));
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

    fn transport_error(detail: String) -> HttpError {
        HttpError {
            status: 0,
            problem_type: String::new(),
            title: String::new(),
            detail,
            retryable: true,
            retry_after_secs: None,
        }
    }

    async fn parse_http_error(resp: reqwest::Response) -> HttpError {
        let status = resp.status().as_u16();
        let retry_after_secs = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok());
        let body = resp.text().await.unwrap_or_default();
        if let Ok(problem) = serde_json::from_str::<ProblemDetails>(&body) {
            return HttpError {
                status,
                problem_type: problem.r#type,
                title: problem.title,
                detail: problem.detail,
                retryable: problem.retryable || status == 503,
                retry_after_secs,
            };
        }
        HttpError {
            status,
            problem_type: String::new(),
            title: String::new(),
            detail: body.trim().to_string(),
            retryable: status == 503,
            retry_after_secs,
        }
    }
}

#[cfg(feature = "http-client")]
pub use http_impl::GatewayHttpClient;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PgLsn;

    #[test]
    fn http_error_formats_display_and_status_prefixed() {
        let err = HttpError {
            status: 409,
            problem_type: "urn:pgaaf:error:policy-epoch-stale".to_string(),
            title: "Policy Epoch Stale".to_string(),
            detail: "re-discover".to_string(),
            retryable: false,
            retry_after_secs: None,
        };
        assert!(err.is_policy_epoch_stale());
        assert!(!err.is_service_unavailable());
        assert_eq!(err.to_string(), "Policy Epoch Stale (409): re-discover");
        assert_eq!(
            err.format_status_prefixed(),
            "HTTP 409 Policy Epoch Stale: re-discover"
        );

        let domain_conflict = HttpError {
            status: 409,
            problem_type: "urn:pgaaf:error:precondition-conflict".to_string(),
            title: "Precondition Conflict".to_string(),
            detail: "expected seq 1".to_string(),
            retryable: false,
            retry_after_secs: None,
        };
        assert!(!domain_conflict.is_policy_epoch_stale());

        let unavailable = HttpError {
            status: 503,
            problem_type: "urn:pgaaf:error:service_unavailable".to_string(),
            title: "Service Unavailable".to_string(),
            detail: "Database connection budget is exhausted.".to_string(),
            retryable: true,
            retry_after_secs: Some(1),
        };
        assert!(unavailable.is_service_unavailable());
        assert!(unavailable.retryable);
        assert_eq!(unavailable.retry_after_secs, Some(1));

        let transport = HttpError {
            status: 0,
            problem_type: String::new(),
            title: String::new(),
            detail: "connection refused".to_string(),
            retryable: true,
            retry_after_secs: None,
        };
        assert!(!transport.is_policy_epoch_stale());
        assert_eq!(transport.to_string(), "connection refused");
        assert_eq!(transport.format_status_prefixed(), "connection refused");
    }

    #[test]
    fn sse_line_parser_handles_split_chunks_delta_and_revoked() {
        let mut parser = SseLineParser::default();
        assert!(parser.push_chunk(": heartbeat\n\n").is_empty());
        assert!(
            parser
                .push_chunk("data: {\"events\":[{\"causal_token\":\"1:0/16B3748\"}]}\n")
                .is_empty()
        );
        let msgs = parser.push_chunk("\n");
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            SseMessage::Delta {
                event_type,
                causal_token,
                ..
            } => {
                assert_eq!(event_type, "delta");
                assert_eq!(
                    *causal_token,
                    Some(CausalToken {
                        timeline_id: 1,
                        lsn: PgLsn::parse("0/16B3748").unwrap(),
                    })
                );
            }
            other => panic!("expected Delta, got {other:?}"),
        }

        let revoked = parser.push_chunk(
            "event: revoked\ndata: {\"policy_epoch\":9,\"detail\":\"revoked\"}\n\n",
        );
        assert_eq!(
            revoked,
            vec![SseMessage::Revoked {
                policy_epoch: Some(9),
                reason: "revoked".to_string(),
            }]
        );
    }
}
