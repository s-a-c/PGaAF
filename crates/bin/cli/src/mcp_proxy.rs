#![forbid(unsafe_code)]

use crate::CliRuntime;
use pgaaf_foundation::{MCP_SESSION_ID_HEADER, SseLineParser, SseMessage};
use serde_json::{Value, json};
use std::process::ExitCode;
use std::sync::Arc;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{Mutex, RwLock, watch};

pub(crate) async fn handle_mcp_serve(rt: &CliRuntime) -> ExitCode {
    let stdin = BufReader::new(tokio::io::stdin());
    let stdout = Arc::new(Mutex::new(tokio::io::stdout()));
    let url = format!("{}/v3/mcp", rt.base);
    run_mcp_proxy(rt.client.clone(), url, rt.bearer.clone(), stdin, stdout).await
}

struct SseRelayChannels {
    shutdown_rx: watch::Receiver<bool>,
    revoked_tx: watch::Sender<bool>,
    ready_tx: tokio::sync::oneshot::Sender<()>,
}

pub(crate) async fn run_mcp_proxy<R, W>(
    client: reqwest::Client,
    url: String,
    bearer: Option<String>,
    reader: R,
    writer: Arc<Mutex<W>>,
) -> ExitCode
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let mut lines = reader.lines();
    let session_id = Arc::new(RwLock::new(None::<String>));
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let (revoked_tx, mut revoked_rx) = watch::channel(false);
    let (sse_ready_tx, sse_ready_rx) = tokio::sync::oneshot::channel::<()>();
    let mut in_flight = tokio::task::JoinSet::new();

    let sse_handle = tokio::spawn(subscribe_mcp_sse_notifications(
        client.clone(),
        url.clone(),
        bearer.clone(),
        Arc::clone(&writer),
        Arc::clone(&session_id),
        SseRelayChannels {
            shutdown_rx,
            revoked_tx,
            ready_tx: sse_ready_tx,
        },
    ));

    // Wait briefly for GET /v3/mcp to establish its subscription before dispatching POSTs
    // so fast tasks cannot publish notifications before subscribe_task_notifications() runs.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), sse_ready_rx).await;

    let mut sse_watch_active = true;
    loop {
        tokio::select! {
            biased;
            revoked = revoked_rx.changed(), if sse_watch_active => {
                match revoked {
                    Ok(()) if *revoked_rx.borrow() => break,
                    Ok(()) => {}
                    Err(_) => sse_watch_active = false,
                }
            }
            next = lines.next_line() => {
                match next {
                    Ok(Some(line)) => {
                        let trimmed = line.trim().to_string();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let client = client.clone();
                        let url = url.clone();
                        let bearer = bearer.clone();
                        let writer = Arc::clone(&writer);
                        let session_id = Arc::clone(&session_id);
                        // Dispatch concurrently so `tasks/cancel` never stalls behind `tasks/result`.
                        in_flight.spawn(async move {
                            proxy_mcp_line(client, url, bearer, writer, session_id, trimmed).await;
                        });
                    }
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }

    let _ = shutdown_tx.send_replace(true);
    while in_flight.join_next().await.is_some() {}
    let _ = sse_handle.await;
    ExitCode::SUCCESS
}

fn is_relayed_mcp_notification(payload: &Value) -> bool {
    matches!(
        payload.get("method").and_then(Value::as_str),
        Some("notifications/tasks/status" | "notifications/progress")
    )
}

fn decode_utf8_streaming(pending: &mut Vec<u8>, chunk: &[u8]) -> String {
    pending.extend_from_slice(chunk);
    match std::str::from_utf8(pending) {
        Ok(valid) => {
            let out = valid.to_string();
            pending.clear();
            out
        }
        Err(err) => {
            let valid_up_to = err.valid_up_to();
            let prefix = std::str::from_utf8(&pending[..valid_up_to])
                .unwrap_or("")
                .to_string();
            if err.error_len().is_some() {
                let bad_len = valid_up_to + err.error_len().unwrap_or(1);
                pending.drain(..bad_len);
            } else {
                pending.drain(..valid_up_to);
            }
            prefix
        }
    }
}

async fn relay_sse_messages<W: AsyncWrite + Unpin>(
    messages: Vec<SseMessage>,
    writer: &Arc<Mutex<W>>,
    revoked_tx: &watch::Sender<bool>,
) -> bool {
    for msg in messages {
        match msg {
            SseMessage::Revoked { .. } => {
                let _ = revoked_tx.send_replace(true);
                return true;
            }
            SseMessage::Delta { payload, .. } if is_relayed_mcp_notification(&payload) => {
                write_line(writer, &payload.to_string()).await;
            }
            SseMessage::Delta { .. }
            | SseMessage::Resync { .. }
            | SseMessage::Disconnected(_) => {}
        }
    }
    false
}

async fn subscribe_mcp_sse_notifications<W: AsyncWrite + Unpin>(
    client: reqwest::Client,
    url: String,
    bearer: Option<String>,
    writer: Arc<Mutex<W>>,
    session_id: Arc<RwLock<Option<String>>>,
    channels: SseRelayChannels,
) {
    let SseRelayChannels {
        mut shutdown_rx,
        revoked_tx,
        ready_tx: sse_ready_tx,
    } = channels;
    let mut req = client.get(&url).header("accept", "text/event-stream");
    if let Some(tok) = &bearer {
        req = req.bearer_auth(tok);
    }
    if let Some(sid) = session_id.read().await.as_deref() {
        req = req.header(MCP_SESSION_ID_HEADER, sid);
    }

    let mut resp = tokio::select! {
        biased;
        _ = shutdown_rx.changed() => {
            let _ = sse_ready_tx.send(());
            return;
        }
        sent = req.send() => {
            let _ = sse_ready_tx.send(());
            match sent {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    if r.status() == reqwest::StatusCode::CONFLICT
                        || r.status() == reqwest::StatusCode::UNAUTHORIZED
                    {
                        let _ = revoked_tx.send_replace(true);
                    }
                    eprintln!("mcp sse relay closed: gateway returned HTTP {}", r.status());
                    return;
                }
                Err(err) => {
                    eprintln!("mcp sse relay connect error: {err}");
                    return;
                }
            }
        }
    };

    let mut parser = SseLineParser::with_default_event_type("message");
    let mut utf8_pending = Vec::new();
    loop {
        tokio::select! {
            biased;
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    return;
                }
            }
            chunk = resp.chunk() => {
                match chunk {
                    Ok(Some(bytes)) => {
                        let text = decode_utf8_streaming(&mut utf8_pending, &bytes);
                        if !text.is_empty() {
                            let msgs = parser.push_chunk(&text);
                            if relay_sse_messages(msgs, &writer, &revoked_tx).await {
                                return;
                            }
                        }
                    }
                    Ok(None) => {
                        if !utf8_pending.is_empty() {
                            let tail = String::from_utf8_lossy(&utf8_pending);
                            let msgs = parser.push_chunk(&tail);
                            if relay_sse_messages(msgs, &writer, &revoked_tx).await {
                                return;
                            }
                        }
                        let tail_msgs = parser.finish();
                        let _ = relay_sse_messages(tail_msgs, &writer, &revoked_tx).await;
                        return;
                    }
                    Err(_) => return,
                }
            }
        }
    }
}

pub(crate) async fn proxy_mcp_line<W: AsyncWrite + Unpin>(
    client: reqwest::Client,
    url: String,
    bearer: Option<String>,
    writer: Arc<Mutex<W>>,
    session_id: Arc<RwLock<Option<String>>>,
    trimmed: String,
) {
    let body: Value = match serde_json::from_str(&trimmed) {
        Ok(v) => v,
        Err(err) => {
            let err_json = json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32700, "message": format!("Parse error: {err}") }
            });
            write_line(&writer, &err_json.to_string()).await;
            return;
        }
    };
    let mut req = client.post(&url).json(&body);
    if let Some(tok) = &bearer {
        req = req.bearer_auth(tok);
    }
    if let Some(sid) = session_id.read().await.as_deref() {
        req = req.header(MCP_SESSION_ID_HEADER, sid);
    }
    match req.send().await {
        Ok(resp) => {
            if let Some(new_sid) = resp
                .headers()
                .get(MCP_SESSION_ID_HEADER)
                .and_then(|v| v.to_str().ok())
            {
                *session_id.write().await = Some(new_sid.to_string());
            }
            let text = resp.text().await.unwrap_or_default();
            write_line(&writer, &text).await;
        }
        Err(err) => {
            let err_json = json!({
                "jsonrpc": "2.0",
                "id": body.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32000, "message": format!("Gateway MCP proxy error: {err}") }
            });
            write_line(&writer, &err_json.to_string()).await;
        }
    }
}

async fn write_line<W: AsyncWrite + Unpin>(writer: &Arc<Mutex<W>>, line: &str) {
    let mut out = writer.lock().await;
    let _ = out.write_all(format!("{line}\n").as_bytes()).await;
    let _ = out.flush().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    async fn read_http_head<S: AsyncBufRead + Unpin>(reader: &mut S) -> (String, usize) {
        let mut req_line = String::new();
        let _ = reader.read_line(&mut req_line).await;
        let mut content_len = 0usize;
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).await.unwrap_or(0);
            if n == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
        (req_line, content_len)
    }

    #[tokio::test]
    async fn concurrent_post_and_sse_relay_with_revoked_shutdown() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (sse_frame_tx, sse_frame_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let (sse_connected_tx, sse_connected_rx) = oneshot::channel::<()>();

        let server = tokio::spawn(async move {
            let mut sse_rx_opt = Some(sse_frame_rx);
            let mut connected_opt = Some(sse_connected_tx);
            loop {
                let Ok((sock, _)) = listener.accept().await else {
                    break;
                };
                let (r, mut w) = tokio::io::split(sock);
                let mut br = BufReader::new(r);
                let (req_line, content_len) = read_http_head(&mut br).await;
                if req_line.starts_with("GET ") {
                    let ready = connected_opt.take();
                    if w.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n")
                        .await
                        .is_err()
                    {
                        break;
                    }
                    let _ = w.flush().await;
                    if let Some(tx) = ready {
                        let _ = tx.send(());
                    }
                    if let Some(mut rx) = sse_rx_opt.take() {
                        tokio::spawn(async move {
                            while let Some(frame) = rx.recv().await {
                                if w.write_all(frame.as_bytes()).await.is_err() {
                                    break;
                                }
                                if w.flush().await.is_err() {
                                    break;
                                }
                            }
                        });
                    }
                } else {
                    let mut buf = vec![0u8; content_len];
                    if content_len > 0 {
                        let _ = tokio::io::AsyncReadExt::read_exact(&mut br, &mut buf).await;
                    }
                    let req: Value = serde_json::from_slice(&buf).unwrap_or(Value::Null);
                    let id = req.get("id").cloned().unwrap_or(Value::Null);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "ok": true }
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nmcp-session-id: sess-test\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    );
                    let _ = w.write_all(resp.as_bytes()).await;
                    let _ = w.flush().await;
                }
            }
        });

        let (stdin_server, mut stdin_client) = tokio::io::duplex(4096);
        let (stdout_server, stdout_client) = tokio::io::duplex(8192);
        let url = format!("http://{addr}/v3/mcp");

        let proxy_task = tokio::spawn(run_mcp_proxy(
            reqwest::Client::new(),
            url,
            Some("tok".into()),
            BufReader::new(stdin_server),
            Arc::new(Mutex::new(stdout_server)),
        ));

        sse_connected_rx.await.unwrap();

        let status_notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/tasks/status",
            "params": { "taskId": "t1", "status": "working", "_meta": { "pgaaf.stage": "validating_ir" } }
        });
        let progress_notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/progress",
            "params": { "progressToken": "p1", "progress": 1, "total": 4, "message": "Validating Forma IR" }
        });
        let ignored_notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/other",
            "params": {}
        });
        sse_frame_tx
            .send(format!("event: message\ndata: {status_notif}\n\n"))
            .unwrap();
        sse_frame_tx
            .send(format!("event: message\ndata: {progress_notif}\n\n"))
            .unwrap();
        sse_frame_tx
            .send(format!("event: message\ndata: {ignored_notif}\n\n"))
            .unwrap();

        stdin_client
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":42,\"method\":\"ping\"}\n")
            .await
            .unwrap();
        stdin_client.flush().await.unwrap();

        let mut out_reader = BufReader::new(stdout_client).lines();
        let mut saw_status = false;
        let mut saw_progress = false;
        let mut saw_ping = false;
        let read_res = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !(saw_status && saw_progress && saw_ping) {
                let line = out_reader.next_line().await.unwrap().unwrap();
                let v: Value = serde_json::from_str(&line).unwrap();
                if v["method"] == "notifications/tasks/status" {
                    saw_status = true;
                } else if v["method"] == "notifications/progress" {
                    saw_progress = true;
                } else if v["id"] == 42 {
                    saw_ping = true;
                } else {
                    panic!("unexpected output line: {v}");
                }
            }
        })
        .await;
        assert!(read_res.is_ok(), "timed out waiting for relayed frames");

        sse_frame_tx
            .send("event: revoked\ndata: {\"revoked\":true,\"min_policy_epoch\":9}\n\n".into())
            .unwrap();
        let exit = tokio::time::timeout(std::time::Duration::from_secs(5), proxy_task)
            .await
            .expect("proxy must exit cleanly on event: revoked")
            .unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
        drop(sse_frame_tx);
        drop(stdin_client);
        server.abort();
    }

    #[tokio::test]
    async fn stdin_eof_shuts_down_sse_subscriber_cleanly() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (connected_tx, connected_rx) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let Ok((sock, _)) = listener.accept().await else {
                return;
            };
            let (r, mut w) = tokio::io::split(sock);
            let mut br = BufReader::new(r);
            let _ = read_http_head(&mut br).await;
            let _ = w
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n")
                .await;
            let _ = w.flush().await;
            let _ = connected_tx.send(());
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        });

        let (stdin_server, stdin_client) = tokio::io::duplex(1024);
        let (stdout_server, _stdout_client) = tokio::io::duplex(1024);
        let url = format!("http://{addr}/v3/mcp");

        let proxy_task = tokio::spawn(run_mcp_proxy(
            reqwest::Client::new(),
            url,
            None,
            BufReader::new(stdin_server),
            Arc::new(Mutex::new(stdout_server)),
        ));
        connected_rx.await.unwrap();
        drop(stdin_client);

        let exit = tokio::time::timeout(std::time::Duration::from_secs(5), proxy_task)
            .await
            .expect("proxy must exit cleanly on stdin EOF")
            .unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
        server.abort();
    }

    #[tokio::test]
    async fn sse_non_revocation_failure_disables_watch_and_keeps_stdin_responsive() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else {
                    break;
                };
                let (r, mut w) = tokio::io::split(sock);
                let mut br = BufReader::new(r);
                let (req_line, content_len) = read_http_head(&mut br).await;
                if req_line.starts_with("GET ") {
                    let _ = w
                        .write_all(b"HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                        .await;
                    let _ = w.flush().await;
                } else {
                    let mut buf = vec![0u8; content_len];
                    if content_len > 0 {
                        let _ = tokio::io::AsyncReadExt::read_exact(&mut br, &mut buf).await;
                    }
                    let req: Value = serde_json::from_slice(&buf).unwrap_or(Value::Null);
                    let id = req.get("id").cloned().unwrap_or(Value::Null);
                    let body = json!({ "jsonrpc": "2.0", "id": id, "result": { "alive": true } }).to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = w.write_all(resp.as_bytes()).await;
                    let _ = w.flush().await;
                }
            }
        });

        let (stdin_server, mut stdin_client) = tokio::io::duplex(2048);
        let (stdout_server, stdout_client) = tokio::io::duplex(2048);
        let proxy_task = tokio::spawn(run_mcp_proxy(
            reqwest::Client::new(),
            format!("http://{addr}/v3/mcp"),
            None,
            BufReader::new(stdin_server),
            Arc::new(Mutex::new(stdout_server)),
        ));

        stdin_client
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n")
            .await
            .unwrap();
        stdin_client.flush().await.unwrap();
        drop(stdin_client);

        let mut out_lines = BufReader::new(stdout_client).lines();
        let line = tokio::time::timeout(std::time::Duration::from_secs(5), out_lines.next_line())
            .await
            .expect("stdin POST must not starve after SSE channel closes")
            .unwrap()
            .unwrap();
        let parsed: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed["id"], 7);
        assert_eq!(parsed["result"]["alive"], true);

        let exit = tokio::time::timeout(std::time::Duration::from_secs(5), proxy_task)
            .await
            .expect("proxy must exit cleanly on stdin EOF after SSE error")
            .unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
        server.abort();
    }
}
