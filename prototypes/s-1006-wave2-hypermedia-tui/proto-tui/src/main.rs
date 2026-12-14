// PROTOTYPE — THROWAWAY (Linear S-1006, Milestone M4).
// Pure-Rust ratatui TUI consuming the exact same Wave 1 HTTP/SSE wire contract
// (/v3/surface, /v3/queries/*, /v3/commands/*, /v3/events/*) as the Web UI.
// Zero PostgreSQL drivers (A7 compliant).

use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use futures_util::StreamExt;
use proto_foundation::{
    AssignWorkItemReq, CommandReceipt, CreateWorkItemReq, DeltaWakeup, SurfaceEnvelope, WorkItem,
    WorkItemListResponse,
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
};
use reqwest::Client;
use std::{io, time::Duration};
use tokio::sync::mpsc;
use uuid::Uuid;

enum UiMsg {
    Delta(DeltaWakeup),
    Revoked(String),
    SseDisconnected(String),
}

async fn fetch_surface(client: &Client, base: &str) -> Result<SurfaceEnvelope, String> {
    client
        .get(format!("{base}/v3/surface"))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json::<SurfaceEnvelope>()
        .await
        .map_err(|e| e.to_string())
}

async fn fetch_items(
    client: &Client,
    base: &str,
    after_token: Option<&str>,
) -> Result<WorkItemListResponse, String> {
    let mut req = client.get(format!("{base}/v3/queries/desk.list_work_items"));
    if let Some(tok) = after_token {
        req = req.header("X-Pg-After-Token", tok);
    }
    req.send()
        .await
        .map_err(|e| e.to_string())?
        .json::<WorkItemListResponse>()
        .await
        .map_err(|e| e.to_string())
}

fn spawn_sse_listener(base: String, tx: mpsc::UnboundedSender<UiMsg>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let client = Client::new();
        let resp = match client
            .get(format!("{base}/v3/events/desk.work_item_assigned"))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(UiMsg::SseDisconnected(format!("connect error: {e}")));
                return;
            }
        };

        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        let mut current_event = String::new();

        while let Some(chunk) = stream.next().await {
            let Ok(bytes) = chunk else {
                let _ = tx.send(UiMsg::SseDisconnected("stream error".into()));
                return;
            };
            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(idx) = buf.find('\n') {
                let line = buf[..idx].trim_end_matches('\r').to_string();
                buf.drain(..=idx);
                if let Some(ev) = line.strip_prefix("event:") {
                    current_event = ev.trim().to_string();
                } else if let Some(data) = line.strip_prefix("data:") {
                    let data = data.trim();
                    if let Ok(delta) = serde_json::from_str::<DeltaWakeup>(data) {
                        if current_event == "revoked" || delta.kind == "policy_epoch_revoked" {
                            let _ = tx.send(UiMsg::Revoked(delta.summary));
                            return;
                        }
                        let _ = tx.send(UiMsg::Delta(delta));
                    }
                }
            }
        }
        let _ = tx.send(UiMsg::SseDisconnected("SSE stream closed by gateway".into()));
    })
}

async fn run_smoke(base: &str) -> Result<(), String> {
    let client = Client::new();
    let surf = fetch_surface(&client, base).await?;
    if surf.schema_version != "3.1" || surf.operations.is_empty() {
        return Err("unexpected discover_surface envelope".into());
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    let _handle = spawn_sse_listener(base.to_string(), tx);
    tokio::time::sleep(Duration::from_millis(120)).await;

    // Trigger command through Wave 1 HTTP contract and verify coalesced SSE delta arrives.
    let receipt = client
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&CreateWorkItemReq {
            title: "TUI smoke item over Wave 1 HTTP".into(),
        })
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json::<CommandReceipt>()
        .await
        .map_err(|e| e.to_string())?;

    let delta = tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await
        .map_err(|_| "timed out waiting for SSE delta".to_string())?
        .ok_or_else(|| "SSE channel closed early".to_string())?;

    match delta {
        UiMsg::Delta(d) if d.causal_token == receipt.commit_token => {}
        other => return Err(format!("expected matching causal delta, got {:?}", std::mem::discriminant(&other))),
    }

    // Trigger policy_epoch revocation and verify SSE stream closes immediately.
    let _ = client
        .post(format!("{base}/v3/ops/revoke-role"))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let revoked = tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await
        .map_err(|_| "timed out waiting for policy_epoch revocation".to_string())?
        .ok_or_else(|| "SSE channel closed without revocation event".to_string())?;

    match revoked {
        UiMsg::Revoked(_) => {
            println!("PROTO_TUI_SMOKE_OK");
            Ok(())
        }
        _ => Err("expected Revoked event after policy_epoch bump".into()),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::env::var("PROTO_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".into());
    if std::env::args().any(|a| a == "--smoke") {
        run_smoke(&base).await.map_err(io::Error::other)?;
        return Ok(());
    }

    let client = Client::new();
    let mut surface = fetch_surface(&client, &base).await.map_err(io::Error::other)?;
    let mut list_resp = fetch_items(&client, &base, None).await.map_err(io::Error::other)?;
    let mut items: Vec<WorkItem> = list_resp.items;
    let mut causal_token = list_resp.observed_token;
    let mut policy_epoch = list_resp.policy_epoch;
    let mut sse_status = "SSE: connected".to_string();
    let mut log: Vec<String> = vec![format!(
        "Discovered {} ops (schema {}, epoch {})",
        surface.operations.len(),
        surface.schema_version,
        surface.policy_epoch
    )];
    let mut list_state = ListState::default();
    if !items.is_empty() {
        list_state.select(Some(0));
    }

    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut sse_handle = spawn_sse_listener(base.clone(), tx.clone());
    let mut created_counter: u64 = 1;

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    loop {
        while let Ok(msg) = rx.try_recv() {
            match msg {
                UiMsg::Delta(d) => {
                    causal_token = d.causal_token.clone();
                    policy_epoch = d.policy_epoch;
                    log.insert(0, format!("SSE #{}: {} [{}]", d.seq, d.summary, d.causal_token));
                    if let Ok(fresh) = fetch_items(&client, &base, Some(&causal_token)).await {
                        items = fresh.items;
                        causal_token = fresh.observed_token;
                        policy_epoch = fresh.policy_epoch;
                        if list_state.selected().is_none() && !items.is_empty() {
                            list_state.select(Some(0));
                        }
                    }
                }
                UiMsg::Revoked(reason) => {
                    sse_status = "SSE: REVOKED (press r to re-discover)".into();
                    log.insert(0, format!("REVOKED: {reason}"));
                }
                UiMsg::SseDisconnected(reason) => {
                    sse_status = format!("SSE: disconnected ({reason})");
                }
            }
            log.truncate(12);
        }

        terminal.draw(|f| {
            let header_badge = " PROTOTYPE proto-tui (S-1006) ";
            let header_meta = format!(
                " schema={} | epoch={} | token={} | {} ",
                surface.schema_version, policy_epoch, causal_token, sse_status
            );
            let footer_text = " Keys: [j/k or ↑/↓] select  [n] create item  [a] assign -> tui-op  [x] revoke policy_epoch  [r] re-discover & reconnect  [q] quit ";

            let full_w = f.area().width.max(1) as usize;
            let inner_w = f.area().width.saturating_sub(2).max(1) as usize;
            let header_chars = header_badge.chars().count() + header_meta.chars().count();
            let header_h = (header_chars.div_ceil(inner_w).clamp(1, 4) as u16) + 2;
            let footer_h = footer_text.chars().count().div_ceil(full_w).clamp(1, 3) as u16;

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(header_h),
                    Constraint::Min(6),
                    Constraint::Length(7),
                    Constraint::Length(footer_h),
                ])
                .split(f.area());

            let header = Paragraph::new(Line::from(vec![
                Span::styled(
                    header_badge,
                    Style::default().fg(Color::Black).bg(Color::Blue).add_modifier(Modifier::BOLD),
                ),
                Span::raw(header_meta),
            ]))
            .wrap(Wrap { trim: true })
            .block(Block::default().borders(Borders::ALL).title("Wave 1 HTTP/SSE Wire State (Zero PG Drivers)"));
            f.render_widget(header, chunks[0]);

            let rows: Vec<ListItem> = items
                .iter()
                .map(|i| {
                    ListItem::new(format!(
                        "[{}] {}  (assignee: {}, ledger_seq: {})",
                        i.status.label(),
                        i.title,
                        i.assignee,
                        i.ledger_seq
                    ))
                })
                .collect();
            let list = List::new(rows)
                .block(Block::default().borders(Borders::ALL).title("LedgerDesk Work Items (syncs live with Web UI)"))
                .highlight_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                .highlight_symbol("▶ ");
            f.render_stateful_widget(list, chunks[1], &mut list_state);

            let log_lines: Vec<Line> = log.iter().map(|s| Line::from(s.as_str())).collect();
            let log_box = Paragraph::new(log_lines)
                .wrap(Wrap { trim: true })
                .block(Block::default().borders(Borders::ALL).title("Coalesced SSE Wakeup Log"));
            f.render_widget(log_box, chunks[2]);

            let footer = Paragraph::new(footer_text)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(Color::Cyan));
            f.render_widget(footer, chunks[3]);
        })?;

        if event::poll(Duration::from_millis(80))? {
            if let Event::Key(k) = event::read()? {
                match k.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Char('j') | KeyCode::Down => {
                        if !items.is_empty() {
                            let next = list_state.selected().map(|i| (i + 1) % items.len()).unwrap_or(0);
                            list_state.select(Some(next));
                        }
                    }
                    KeyCode::Char('k') | KeyCode::Up => {
                        if !items.is_empty() {
                            let prev = list_state
                                .selected()
                                .map(|i| if i == 0 { items.len() - 1 } else { i - 1 })
                                .unwrap_or(0);
                            list_state.select(Some(prev));
                        }
                    }
                    KeyCode::Char('n') => {
                        let title = format!("TUI work item #{created_counter}");
                        created_counter += 1;
                        let _ = client
                            .post(format!("{base}/v3/commands/desk.create_work_item"))
                            .header("Idempotency-Key", Uuid::now_v7().to_string())
                            .json(&CreateWorkItemReq { title })
                            .send()
                            .await;
                    }
                    KeyCode::Char('a') => {
                        if let Some(sel) = list_state.selected().and_then(|i| items.get(i)) {
                            let _ = client
                                .post(format!("{base}/v3/commands/desk.assign_work_item"))
                                .json(&AssignWorkItemReq {
                                    work_item_id: sel.id,
                                    assignee: "tui-op".into(),
                                })
                                .send()
                                .await;
                        }
                    }
                    KeyCode::Char('x') => {
                        let _ = client.post(format!("{base}/v3/ops/revoke-role")).send().await;
                    }
                    KeyCode::Char('r') => {
                        sse_handle.abort();
                        if let Ok(s) = fetch_surface(&client, &base).await {
                            surface = s;
                        }
                        if let Ok(fresh) = fetch_items(&client, &base, None).await {
                            list_resp = fresh;
                            items = list_resp.items;
                            causal_token = list_resp.observed_token;
                            policy_epoch = list_resp.policy_epoch;
                        }
                        sse_status = "SSE: reconnected".into();
                        sse_handle = spawn_sse_listener(base.clone(), tx.clone());
                        log.insert(0, format!("Re-discovered surface at epoch {policy_epoch}"));
                    }
                    _ => {}
                }
            }
        }
    }

    sse_handle.abort();
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(())
}
