use pgaaf_foundation::CausalToken;
use pgaaf_foundation::format_causal_token_header;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState, Wrap},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Connection state of the TUI's Wave 1 SSE wakeup stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SseStatus {
    Connected,
    Reconnecting,
    Revoked,
}

impl SseStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "SSE:connected",
            Self::Reconnecting => "SSE:reconnecting",
            Self::Revoked => "SSE:REVOKED",
        }
    }
}

impl fmt::Display for SseStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One row in the LedgerDesk operational table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkItemRow {
    #[serde(default)]
    pub work_item_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub assignee: String,
    #[serde(default)]
    pub ledger_seq: i64,
    #[serde(default)]
    pub priority: i16,
}

/// Generic schema-driven table view for any discovered application schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericAppView {
    pub schema: String,
    pub list_contract_id: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub selected: usize,
}

impl GenericAppView {
    /// Builds a `GenericAppView` from a JSON array (or `{"items"|"rows": [...]}`) returned by a query.
    pub fn from_json_array(
        schema: impl Into<String>,
        list_contract_id: impl Into<String>,
        payload: &Value,
    ) -> Self {
        let items = match payload {
            Value::Array(arr) => arr.as_slice(),
            Value::Object(map) => map
                .get("items")
                .or_else(|| map.get("rows"))
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
            _ => &[],
        };

        let mut headers: Vec<String> = Vec::new();
        for item in items {
            if let Some(obj) = item.as_object() {
                for key in obj.keys() {
                    if !headers.iter().any(|h| h == key) {
                        headers.push(key.clone());
                    }
                }
            }
        }

        let rows = items
            .iter()
            .filter_map(|item| {
                let obj = item.as_object()?;
                let cells = headers
                    .iter()
                    .map(|col| match obj.get(col) {
                        None | Some(Value::Null) => "-".to_string(),
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Bool(b)) => b.to_string(),
                        Some(Value::Number(n)) => n.to_string(),
                        Some(other) => other.to_string(),
                    })
                    .collect();
                Some(cells)
            })
            .collect();

        Self {
            schema: schema.into(),
            list_contract_id: list_contract_id.into(),
            headers,
            rows,
            selected: 0,
        }
    }

    pub fn select_next(&mut self) {
        if !self.rows.is_empty() {
            self.selected = (self.selected + 1) % self.rows.len();
        }
    }

    pub fn select_prev(&mut self) {
        if !self.rows.is_empty() {
            self.selected = if self.selected == 0 {
                self.rows.len() - 1
            } else {
                self.selected - 1
            };
        }
    }

    pub fn clamp_selection(&mut self) {
        if self.rows.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.rows.len() {
            self.selected = self.rows.len() - 1;
        }
    }
}

/// Pure, backend-independent render state for the Ratatui TUI (`0513` §3, `0518` q5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiState {
    pub schema_version: String,
    pub policy_epoch: i64,
    pub causal_token: Option<CausalToken>,
    pub sse_status: SseStatus,
    pub revoked_notice: Option<String>,
    pub work_items: Vec<WorkItemRow>,
    pub selected: usize,
    pub status_message: String,
}

impl TuiState {
    pub fn new(schema_version: impl Into<String>, policy_epoch: i64) -> Self {
        Self {
            schema_version: schema_version.into(),
            policy_epoch,
            causal_token: None,
            sse_status: SseStatus::Reconnecting,
            revoked_notice: None,
            work_items: Vec::new(),
            selected: 0,
            status_message: String::new(),
        }
    }

    pub fn select_next(&mut self) {
        if !self.work_items.is_empty() {
            self.selected = (self.selected + 1) % self.work_items.len();
        }
    }

    pub fn select_prev(&mut self) {
        if !self.work_items.is_empty() {
            self.selected = if self.selected == 0 {
                self.work_items.len() - 1
            } else {
                self.selected - 1
            };
        }
    }

    pub fn clamp_selection(&mut self) {
        if self.work_items.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.work_items.len() {
            self.selected = self.work_items.len() - 1;
        }
    }

    pub fn selected_item(&self) -> Option<&WorkItemRow> {
        self.work_items.get(self.selected)
    }

    pub fn apply_revocation(&mut self, notice: impl Into<String>) {
        self.sse_status = SseStatus::Revoked;
        self.revoked_notice = Some(notice.into());
    }
}

/// Computes the exact number of terminal rows required to display `text` when
/// wrapped at word boundaries with `Wrap { trim: true }` inside `width` columns.
pub(crate) fn wrapped_line_count(text: &str, width: usize) -> u16 {
    let max_w = width.max(1);
    let mut total_lines: usize = 0;

    for raw_line in text.split('\n') {
        let mut current_w: usize = 0;
        let mut line_has_words = false;

        for word in raw_line.split_whitespace() {
            let word_len = word.chars().count();
            if !line_has_words {
                if word_len <= max_w {
                    current_w = word_len;
                    line_has_words = true;
                } else {
                    let full_rows = word_len / max_w;
                    let rem = word_len % max_w;
                    total_lines += full_rows;
                    if rem > 0 {
                        current_w = rem;
                        line_has_words = true;
                    } else {
                        current_w = 0;
                        line_has_words = false;
                    }
                }
            } else if current_w + 1 + word_len <= max_w {
                current_w += 1 + word_len;
            } else {
                total_lines += 1;
                if word_len <= max_w {
                    current_w = word_len;
                    line_has_words = true;
                } else {
                    let full_rows = word_len / max_w;
                    let rem = word_len % max_w;
                    total_lines += full_rows;
                    if rem > 0 {
                        current_w = rem;
                        line_has_words = true;
                    } else {
                        current_w = 0;
                        line_has_words = false;
                    }
                }
            }
        }

        if line_has_words || raw_line.trim().is_empty() {
            total_lines += 1;
        }
    }

    total_lines.max(1).min(u16::MAX as usize) as u16
}

/// Pure render function for the PGaAF v3 Wave 2 Ratatui TUI (`0513` §3).
///
/// Both the top wire-state bar and bottom key-hint bar use
/// `Paragraph::wrap(Wrap { trim: true })` with dynamic row heights computed
/// from `frame.area().width` so narrow terminals never clip status tokens.
pub fn render(frame: &mut Frame, state: &mut TuiState) {
    state.clamp_selection();

    let area = frame.area();
    let full_w = area.width.max(1) as usize;
    let inner_w = area.width.saturating_sub(2).max(1) as usize;

    let token_display = state
        .causal_token
        .map(format_causal_token_header)
        .unwrap_or_else(|| "none".to_string());

    let badge = "PGaAF TUI";
    let header_meta = format!(
        " schema={} | epoch={} | token={} | {}",
        state.schema_version, state.policy_epoch, token_display, state.sse_status
    );
    let header_full_text = format!("{badge}{header_meta}");
    let header_rows = wrapped_line_count(&header_full_text, inner_w);
    let header_h = header_rows.saturating_add(2);

    let footer_text = "[n] new  [a] assign  [r] refresh  [q] quit";
    let footer_h = wrapped_line_count(footer_text, full_w);

    let revocation_text = state.revoked_notice.as_ref().map(|notice| {
        format!("REVOKED: {notice} — press [r] to re-discover /v3/surface and reconnect")
    });
    let revocation_h = revocation_text
        .as_deref()
        .map(|txt| wrapped_line_count(txt, inner_w).saturating_add(2))
        .unwrap_or(0);

    let mut constraints = Vec::with_capacity(4);
    constraints.push(Constraint::Length(header_h));
    if revocation_h > 0 {
        constraints.push(Constraint::Length(revocation_h));
    }
    constraints.push(Constraint::Min(4));
    constraints.push(Constraint::Length(footer_h));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    // 1. Top wire-state bar
    let sse_style = match state.sse_status {
        SseStatus::Connected => Style::default().fg(Color::Green).add_modifier(Modifier::BOLD),
        SseStatus::Reconnecting => Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
        SseStatus::Revoked => Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
    };
    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            badge,
            Style::default()
                .fg(Color::Black)
                .bg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(
            " schema={} | epoch={} | token={} | ",
            state.schema_version, state.policy_epoch, token_display
        )),
        Span::styled(state.sse_status.as_str(), sse_style),
    ]))
    .wrap(Wrap { trim: true })
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title("Wave 1 Wire State"),
    );
    frame.render_widget(header, chunks[0]);

    let mut next_chunk = 1;

    // 2. Prominent revocation banner (when revoked_notice is set)
    if let Some(rev_txt) = revocation_text {
        let banner = Paragraph::new(rev_txt)
            .style(
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            )
            .wrap(Wrap { trim: true })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Red))
                    .title("Policy Epoch Revocation"),
            );
        frame.render_widget(banner, chunks[next_chunk]);
        next_chunk += 1;
    }

    // 3. Center LedgerDesk operational table
    let table_title = if state.status_message.is_empty() {
        format!("LedgerDesk Work Items ({})", state.work_items.len())
    } else {
        format!(
            "LedgerDesk Work Items ({}) — {}",
            state.work_items.len(),
            state.status_message
        )
    };
    let rows: Vec<Row> = state
        .work_items
        .iter()
        .map(|item| {
            let assignee = if item.assignee.is_empty() {
                "-"
            } else {
                item.assignee.as_str()
            };
            Row::new(vec![
                Cell::from(item.status.as_str()),
                Cell::from(item.title.as_str()),
                Cell::from(assignee),
                Cell::from(format!("P{}", item.priority)),
                Cell::from(item.ledger_seq.to_string()),
            ])
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(10),
            Constraint::Min(14),
            Constraint::Length(12),
            Constraint::Length(4),
            Constraint::Length(5),
        ],
    )
    .header(
        Row::new(vec!["Status", "Title", "Assignee", "Prio", "Seq"])
            .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
    )
    .block(Block::default().borders(Borders::ALL).title(table_title))
    .row_highlight_style(
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("▶ ");

    let mut table_state = TableState::default();
    if !state.work_items.is_empty() {
        table_state.select(Some(state.selected));
    }
    frame.render_stateful_widget(table, chunks[next_chunk], &mut table_state);
    next_chunk += 1;

    // 4. Bottom key-hint bar
    let footer = Paragraph::new(footer_text)
        .wrap(Wrap { trim: true })
        .style(Style::default().fg(Color::Cyan));
    frame.render_widget(footer, chunks[next_chunk]);
}

/// Pure render function for viewing any discovered application schema via `GenericAppView`.
pub fn render_generic_app(frame: &mut Frame, state: &TuiState, view: &mut GenericAppView) {
    view.clamp_selection();

    let area = frame.area();
    let full_w = area.width.max(1) as usize;
    let inner_w = area.width.saturating_sub(2).max(1) as usize;

    let token_display = state
        .causal_token
        .map(format_causal_token_header)
        .unwrap_or_else(|| "none".to_string());

    let badge = format!("PGaAF TUI · {}", view.schema);
    let header_meta = format!(
        " schema={} | epoch={} | token={} | {}",
        state.schema_version, state.policy_epoch, token_display, state.sse_status
    );
    let header_full_text = format!("{badge}{header_meta}");
    let header_rows = wrapped_line_count(&header_full_text, inner_w);
    let header_h = header_rows.saturating_add(2);

    let footer_text = "[j/k] move  [r] refresh  [q] quit";
    let footer_h = wrapped_line_count(footer_text, full_w);

    let revocation_text = state.revoked_notice.as_ref().map(|notice| {
        format!("REVOKED: {notice} — press [r] to re-discover /v3/surface and reconnect")
    });
    let revocation_h = revocation_text
        .as_deref()
        .map(|txt| wrapped_line_count(txt, inner_w).saturating_add(2))
        .unwrap_or(0);

    let mut constraints = Vec::with_capacity(4);
    constraints.push(Constraint::Length(header_h));
    if revocation_h > 0 {
        constraints.push(Constraint::Length(revocation_h));
    }
    constraints.push(Constraint::Min(4));
    constraints.push(Constraint::Length(footer_h));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    let sse_style = match state.sse_status {
        SseStatus::Connected => Style::default().fg(Color::Green).add_modifier(Modifier::BOLD),
        SseStatus::Reconnecting => Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
        SseStatus::Revoked => Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
    };
    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            badge,
            Style::default()
                .fg(Color::Black)
                .bg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(
            " schema={} | epoch={} | token={} | ",
            state.schema_version, state.policy_epoch, token_display
        )),
        Span::styled(state.sse_status.as_str(), sse_style),
    ]))
    .wrap(Wrap { trim: true })
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title("Wave 1 Wire State"),
    );
    frame.render_widget(header, chunks[0]);

    let mut next_chunk = 1;

    if let Some(rev_txt) = revocation_text {
        let banner = Paragraph::new(rev_txt)
            .style(
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            )
            .wrap(Wrap { trim: true })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Red))
                    .title("Policy Epoch Revocation"),
            );
        frame.render_widget(banner, chunks[next_chunk]);
        next_chunk += 1;
    }

    let table_title = if state.status_message.is_empty() {
        format!(
            "{} · {} ({})",
            view.schema,
            view.list_contract_id,
            view.rows.len()
        )
    } else {
        format!(
            "{} · {} ({}) — {}",
            view.schema,
            view.list_contract_id,
            view.rows.len(),
            state.status_message
        )
    };

    if view.headers.is_empty() {
        let empty = Paragraph::new("No records returned for this schema.")
            .wrap(Wrap { trim: true })
            .block(Block::default().borders(Borders::ALL).title(table_title));
        frame.render_widget(empty, chunks[next_chunk]);
    } else {
        let col_count = view.headers.len();
        let col_constraints: Vec<Constraint> = (0..col_count)
            .map(|_| Constraint::Fill(1))
            .collect();
        let rows: Vec<Row> = view
            .rows
            .iter()
            .map(|r| Row::new(r.iter().map(|c| Cell::from(c.as_str())).collect::<Vec<_>>()))
            .collect();

        let table = Table::new(rows, col_constraints)
            .header(
                Row::new(view.headers.iter().map(|h| Cell::from(h.as_str())))
                    .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            )
            .block(Block::default().borders(Borders::ALL).title(table_title))
            .row_highlight_style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("▶ ");

        let mut table_state = TableState::default();
        if !view.rows.is_empty() {
            table_state.select(Some(view.selected));
        }
        frame.render_stateful_widget(table, chunks[next_chunk], &mut table_state);
    }
    next_chunk += 1;

    let footer = Paragraph::new(footer_text)
        .wrap(Wrap { trim: true })
        .style(Style::default().fg(Color::Cyan));
    frame.render_widget(footer, chunks[next_chunk]);
}
