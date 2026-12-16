use crossterm::event::KeyCode;
use pgaaf_foundation::{
    CausalToken, CommandArgSpec, DiscoveredOperation, DiscoveryEnvelope, coerce_sql_arg_value,
    format_causal_token_header, json_to_generic_table, parse_operation_args,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, Borders, Cell, List, ListItem, ListState, Paragraph, Row, Table, TableState, Wrap,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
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

fn authorized_commands_for_schema(
    envelope: &DiscoveryEnvelope,
    schema: &str,
) -> Vec<DiscoveredOperation> {
    let mut cmds: Vec<DiscoveredOperation> = envelope
        .operations
        .iter()
        .filter(|op| op.schema == schema && op.primitive == "command")
        .cloned()
        .collect();
    cmds.sort_by(|a, b| a.contract_id.cmp(&b.contract_id));
    cmds
}

/// Action returned by `CommandPromptState::handle_key`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptAction {
    Continue,
    Cancel,
    Submit { contract_id: String, payload: Value },
}

/// Interactive capability-gated command prompt state (`0523` q1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandPromptState {
    SelectCommand {
        commands: Vec<DiscoveredOperation>,
        selected: usize,
        error: Option<String>,
    },
    InputArgs {
        contract_id: String,
        args: Vec<CommandArgSpec>,
        arg_index: usize,
        input: String,
        collected: Vec<(String, Value)>,
        error: Option<String>,
    },
}

impl CommandPromptState {
    pub fn set_error(&mut self, msg: String) {
        match self {
            Self::SelectCommand { error, .. } | Self::InputArgs { error, .. } => {
                *error = Some(msg);
            }
        }
    }

    pub fn handle_key(&mut self, code: KeyCode) -> PromptAction {
        match self {
            Self::SelectCommand {
                commands,
                selected,
                error,
            } => match code {
                KeyCode::Esc => PromptAction::Cancel,
                KeyCode::Down | KeyCode::Char('j') => {
                    if !commands.is_empty() {
                        *selected = (*selected + 1) % commands.len();
                    }
                    *error = None;
                    PromptAction::Continue
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    if !commands.is_empty() {
                        *selected = if *selected == 0 {
                            commands.len() - 1
                        } else {
                            *selected - 1
                        };
                    }
                    *error = None;
                    PromptAction::Continue
                }
                KeyCode::Enter => {
                    let Some(op) = commands.get(*selected) else {
                        return PromptAction::Cancel;
                    };
                    let parsed = parse_operation_args(&op.args);
                    if parsed.is_empty() {
                        PromptAction::Submit {
                            contract_id: op.contract_id.clone(),
                            payload: json!({}),
                        }
                    } else {
                        let contract_id = op.contract_id.clone();
                        *self = Self::InputArgs {
                            contract_id,
                            args: parsed,
                            arg_index: 0,
                            input: String::new(),
                            collected: Vec::new(),
                            error: None,
                        };
                        PromptAction::Continue
                    }
                }
                _ => PromptAction::Continue,
            },
            Self::InputArgs {
                contract_id,
                args,
                arg_index,
                input,
                collected,
                error,
            } => match code {
                KeyCode::Esc => PromptAction::Cancel,
                KeyCode::Char(c) => {
                    input.push(c);
                    *error = None;
                    PromptAction::Continue
                }
                KeyCode::Backspace => {
                    input.pop();
                    PromptAction::Continue
                }
                KeyCode::Enter => {
                    let Some(spec) = args.get(*arg_index) else {
                        let map: Map<String, Value> = collected.iter().cloned().collect();
                        return PromptAction::Submit {
                            contract_id: contract_id.clone(),
                            payload: Value::Object(map),
                        };
                    };
                    let is_final = *arg_index + 1 >= args.len();
                    if input.trim().is_empty() {
                        *error = None;
                        if is_final {
                            let map: Map<String, Value> = collected.iter().cloned().collect();
                            PromptAction::Submit {
                                contract_id: contract_id.clone(),
                                payload: Value::Object(map),
                            }
                        } else {
                            input.clear();
                            *arg_index += 1;
                            PromptAction::Continue
                        }
                    } else {
                        match coerce_sql_arg_value(input, &spec.sql_type) {
                            Err(msg) => {
                                *error = Some(msg);
                                PromptAction::Continue
                            }
                            Ok(val) => {
                                *error = None;
                                if is_final {
                                    let mut map: Map<String, Value> =
                                        collected.iter().cloned().collect();
                                    map.insert(spec.name.clone(), val);
                                    PromptAction::Submit {
                                        contract_id: contract_id.clone(),
                                        payload: Value::Object(map),
                                    }
                                } else {
                                    collected.push((spec.name.clone(), val));
                                    input.clear();
                                    *arg_index += 1;
                                    PromptAction::Continue
                                }
                            }
                        }
                    }
                }
                _ => PromptAction::Continue,
            },
        }
    }
}

/// Generic schema-driven table view for any discovered application schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericAppView {
    pub schema: String,
    pub list_contract_id: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub selected: usize,
    #[serde(default)]
    pub authorized_commands: Vec<DiscoveredOperation>,
    #[serde(default)]
    pub discovered_schemas: Vec<String>,
}

impl GenericAppView {
    /// Builds a `GenericAppView` from a JSON array (or `{"items"|"rows": [...]}`) returned by a query.
    pub fn from_json_array(
        schema: impl Into<String>,
        list_contract_id: impl Into<String>,
        payload: &Value,
    ) -> Self {
        let (headers, rows) = json_to_generic_table(payload);

        Self {
            schema: schema.into(),
            list_contract_id: list_contract_id.into(),
            headers,
            rows,
            selected: 0,
            authorized_commands: Vec::new(),
            discovered_schemas: Vec::new(),
        }
    }

    pub fn apply_envelope(&mut self, envelope: &DiscoveryEnvelope) {
        self.authorized_commands = authorized_commands_for_schema(envelope, &self.schema);
        self.discovered_schemas = envelope.discovered_schemas();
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
    pub active_schema: String,
    pub envelope: DiscoveryEnvelope,
    pub command_prompt: Option<CommandPromptState>,
}

impl TuiState {
    pub fn new(schema_version: impl Into<String>, policy_epoch: i64) -> Self {
        let schema_version = schema_version.into();
        let envelope = DiscoveryEnvelope {
            schema_version: schema_version.clone(),
            surface: "tui".to_string(),
            policy_epoch,
            operations: Vec::new(),
            error_catalog: Vec::new(),
        };
        Self {
            schema_version,
            policy_epoch,
            causal_token: None,
            sse_status: SseStatus::Reconnecting,
            revoked_notice: None,
            work_items: Vec::new(),
            selected: 0,
            status_message: String::new(),
            active_schema: "desk".to_string(),
            envelope,
            command_prompt: None,
        }
    }

    pub fn authorized_commands(&self, schema: &str) -> Vec<DiscoveredOperation> {
        authorized_commands_for_schema(&self.envelope, schema)
    }

    pub fn open_command_prompt(&mut self) -> bool {
        let commands = self.authorized_commands(&self.active_schema);
        if commands.is_empty() {
            return false;
        }
        self.command_prompt = Some(CommandPromptState::SelectCommand {
            commands,
            selected: 0,
            error: None,
        });
        true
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

/// Renders the borderless 5-row command prompt panel shared by both TUI views.
pub fn render_command_prompt(frame: &mut Frame, prompt: &CommandPromptState, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(0)])
        .split(area);

    match prompt {
        CommandPromptState::SelectCommand {
            commands,
            selected,
            error,
        } => {
            let schema = commands
                .first()
                .map(|c| c.schema.as_str())
                .unwrap_or("");
            let title = match error {
                Some(msg) => Paragraph::new(format!("Commands for {schema} — {msg}"))
                    .style(Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                None => Paragraph::new(format!("Commands for {schema} (Esc cancels)"))
                    .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            };
            frame.render_widget(title, chunks[0]);

            let items: Vec<ListItem> = commands
                .iter()
                .map(|cmd| ListItem::new(cmd.contract_id.as_str()))
                .collect();
            let list = List::new(items)
                .highlight_symbol("> ")
                .highlight_style(
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                );
            let mut list_state = ListState::default();
            if !commands.is_empty() {
                list_state.select(Some((*selected).min(commands.len() - 1)));
            }
            frame.render_stateful_widget(list, chunks[1], &mut list_state);
        }
        CommandPromptState::InputArgs {
            contract_id,
            args,
            arg_index,
            input,
            error,
            ..
        } => {
            let title_text = match args.get(*arg_index) {
                Some(spec) => format!("[{contract_id}] {} ({}): {input}", spec.name, spec.sql_type),
                None => format!("[{contract_id}]: {input}"),
            };
            let title = Paragraph::new(title_text)
                .style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD));
            frame.render_widget(title, chunks[0]);

            let body = match error {
                Some(msg) => Paragraph::new(msg.as_str())
                    .style(Style::default().fg(Color::Red))
                    .wrap(Wrap { trim: true }),
                None => Paragraph::new(""),
            };
            frame.render_widget(body, chunks[1]);
        }
    }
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

    let mut footer_parts = vec!["[n] new", "[a] assign", "[r] refresh", "[q] quit"];
    if state.envelope.discovered_schemas().len() > 1 {
        footer_parts.push("[Tab] switch");
    }
    if !state.authorized_commands(&state.active_schema).is_empty() {
        footer_parts.push("[c] command");
    }
    let footer_text = footer_parts.join("  ");
    let footer_h = wrapped_line_count(&footer_text, full_w);

    let revocation_text = state.revoked_notice.as_ref().map(|notice| {
        format!("REVOKED: {notice} — press [r] to re-discover /v3/surface and reconnect")
    });
    let revocation_h = revocation_text
        .as_deref()
        .map(|txt| wrapped_line_count(txt, inner_w).saturating_add(2))
        .unwrap_or(0);

    let mut constraints = Vec::with_capacity(5);
    constraints.push(Constraint::Length(header_h));
    if revocation_h > 0 {
        constraints.push(Constraint::Length(revocation_h));
    }
    constraints.push(Constraint::Min(4));
    if state.command_prompt.is_some() {
        constraints.push(Constraint::Length(5));
    }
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

    if let Some(prompt) = state.command_prompt.as_ref() {
        render_command_prompt(frame, prompt, chunks[next_chunk]);
        next_chunk += 1;
    }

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

    let mut footer_parts = vec!["[j/k] move", "[r] refresh", "[q] quit"];
    if view.discovered_schemas.len() > 1 {
        footer_parts.push("[Tab] switch");
    }
    if !view.authorized_commands.is_empty() {
        footer_parts.push("[c] command");
    }
    let footer_text = footer_parts.join("  ");
    let footer_h = wrapped_line_count(&footer_text, full_w);

    let revocation_text = state.revoked_notice.as_ref().map(|notice| {
        format!("REVOKED: {notice} — press [r] to re-discover /v3/surface and reconnect")
    });
    let revocation_h = revocation_text
        .as_deref()
        .map(|txt| wrapped_line_count(txt, inner_w).saturating_add(2))
        .unwrap_or(0);

    let mut constraints = Vec::with_capacity(5);
    constraints.push(Constraint::Length(header_h));
    if revocation_h > 0 {
        constraints.push(Constraint::Length(revocation_h));
    }
    constraints.push(Constraint::Min(4));
    if state.command_prompt.is_some() {
        constraints.push(Constraint::Length(5));
    }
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

    if let Some(prompt) = state.command_prompt.as_ref() {
        render_command_prompt(frame, prompt, chunks[next_chunk]);
        next_chunk += 1;
    }

    let footer = Paragraph::new(footer_text)
        .wrap(Wrap { trim: true })
        .style(Style::default().fg(Color::Cyan));
    frame.render_widget(footer, chunks[next_chunk]);
}
