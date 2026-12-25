use crossterm::event::KeyCode;
use pgaaf_foundation::{
    CausalToken, ConflictContext, DiscoveredOperation, DiscoveryEnvelope, OperationArgSpec,
    TypeCatalog, format_causal_token_header, json_to_generic_table,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, Borders, Cell, Clear, List, ListItem, ListState, Paragraph, Row, Table, TableState,
        Wrap,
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

/// Action returned by `ConflictModalState::handle_key`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictAction {
    Continue,
    Reload,
    Reapply { contract_id: String, payload: Value },
    Cancel,
}

/// Interactive `P0009` optimistic-concurrency conflict modal state (`ADR-068`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictModalState {
    pub contract_id: String,
    pub original_payload: Value,
    pub conflict: ConflictContext,
    pub detail: String,
}

impl ConflictModalState {
    pub fn new(
        contract_id: impl Into<String>,
        original_payload: Value,
        conflict: ConflictContext,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            contract_id: contract_id.into(),
            original_payload,
            conflict,
            detail: detail.into(),
        }
    }

    /// Reapply is enabled only when `server_head` is present and the submitted payload
    /// carries `expected_ledger_seq`.
    pub fn can_reapply(&self) -> bool {
        self.conflict.server_head.is_some()
            && self
                .original_payload
                .as_object()
                .is_some_and(|obj| obj.contains_key("expected_ledger_seq"))
    }

    /// Builds the updated command payload with `expected_ledger_seq` set to `actual_ledger_seq`.
    pub fn reapply_payload(&self) -> Option<Value> {
        if !self.can_reapply() {
            return None;
        }
        let mut updated = self.original_payload.clone();
        if let Some(obj) = updated.as_object_mut() {
            obj.insert(
                "expected_ledger_seq".to_string(),
                json!(self.conflict.actual_ledger_seq),
            );
        }
        Some(updated)
    }

    /// Formats a compact human-readable summary of `server_head`, if present.
    pub fn server_head_summary(&self) -> Option<String> {
        let head = self.conflict.server_head.as_ref()?;
        let rendered = match head {
            Value::Object(map) => {
                let mut pairs: Vec<(&String, &Value)> = map.iter().collect();
                pairs.sort_by_key(|(a, _)| *a);
                pairs
                    .into_iter()
                    .map(|(k, v)| match v {
                        Value::String(s) => format!("{k}={s}"),
                        other => format!("{k}={other}"),
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            }
            other => other.to_string(),
        };
        const MAX_CHARS: usize = 160;
        if rendered.chars().count() > MAX_CHARS {
            let truncated: String = rendered.chars().take(MAX_CHARS - 3).collect();
            Some(format!("{truncated}..."))
        } else {
            Some(rendered)
        }
    }

    pub fn handle_key(&self, code: KeyCode) -> ConflictAction {
        match code {
            KeyCode::Char('r') | KeyCode::Char('R') => ConflictAction::Reload,
            KeyCode::Char('a') | KeyCode::Char('A') => {
                if let Some(payload) = self.reapply_payload() {
                    ConflictAction::Reapply {
                        contract_id: self.contract_id.clone(),
                        payload,
                    }
                } else {
                    ConflictAction::Continue
                }
            }
            KeyCode::Esc => ConflictAction::Cancel,
            _ => ConflictAction::Continue,
        }
    }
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
        args: Vec<OperationArgSpec>,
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

    pub fn handle_key(&mut self, code: KeyCode, catalog: &TypeCatalog) -> PromptAction {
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
                    let parsed: Vec<OperationArgSpec> = op
                        .arg_specs
                        .iter()
                        .filter(|s| s.name != "idempotency_key")
                        .cloned()
                        .collect();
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
                        match catalog.coerce_arg(&spec.type_ref, input) {
                            Err(err) => {
                                *error = Some(err.problem.detail);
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

/// Pure, backend-independent render state for the Ratatui TUI (`0513` §3, `0541` q5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiState {
    pub schema_version: String,
    pub policy_epoch: i64,
    pub causal_token: Option<CausalToken>,
    pub last_event_id: Option<String>,
    pub sse_status: SseStatus,
    pub revoked_notice: Option<String>,
    pub work_items: Vec<WorkItemRow>,
    pub selected: usize,
    pub status_message: String,
    pub active_schema: String,
    pub envelope: DiscoveryEnvelope,
    pub command_prompt: Option<CommandPromptState>,
    pub conflict_modal: Option<ConflictModalState>,
}

impl TuiState {
    pub fn new(schema_version: impl Into<String>, policy_epoch: i64) -> Self {
        let schema_version = schema_version.into();
        let envelope = DiscoveryEnvelope {
            schema_version: schema_version.clone(),
            surface: "tui".to_string(),
            policy_epoch,
            operations: Vec::new(),
            type_catalog: TypeCatalog::default(),
            error_catalog: Vec::new(),
        };
        Self {
            schema_version,
            policy_epoch,
            causal_token: None,
            last_event_id: None,
            sse_status: SseStatus::Reconnecting,
            revoked_notice: None,
            work_items: Vec::new(),
            selected: 0,
            status_message: String::new(),
            active_schema: "desk".to_string(),
            envelope,
            command_prompt: None,
            conflict_modal: None,
        }
    }

    pub fn open_conflict_modal(
        &mut self,
        contract_id: impl Into<String>,
        original_payload: Value,
        conflict: ConflictContext,
        detail: impl Into<String>,
    ) {
        self.command_prompt = None;
        self.status_message = format!(
            "Conflict on {} (expected {}, actual {})",
            conflict.entity_key, conflict.expected_ledger_seq, conflict.actual_ledger_seq
        );
        self.conflict_modal = Some(ConflictModalState::new(
            contract_id,
            original_payload,
            conflict,
            detail,
        ));
    }

    pub fn close_conflict_modal(&mut self) {
        self.conflict_modal = None;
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
        self.conflict_modal = None;
        self.revoked_notice = Some(notice.into());
    }
}

/// Renders the centered `P0009` conflict resolution modal overlay (`ADR-068`).
pub fn render_conflict_modal(frame: &mut Frame, modal: &ConflictModalState, area: Rect) {
    if area.width < 4 || area.height < 4 {
        return;
    }
    let modal_w = area.width.saturating_sub(4).clamp(16, 56).min(area.width);
    let modal_h = area.height.saturating_sub(4).clamp(8, 14).min(area.height);
    let modal_area = Rect {
        x: area.x + area.width.saturating_sub(modal_w) / 2,
        y: area.y + area.height.saturating_sub(modal_h) / 2,
        width: modal_w,
        height: modal_h,
    };

    frame.render_widget(Clear, modal_area);

    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                "Entity: ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(modal.conflict.entity_key.as_str()),
        ]),
        Line::from(format!(
            "Seq: expected {} vs actual {}",
            modal.conflict.expected_ledger_seq, modal.conflict.actual_ledger_seq
        )),
    ];

    if let Some(summary) = modal.server_head_summary() {
        lines.push(Line::from(format!("Server head: {summary}")));
    }

    if !modal.can_reapply() {
        lines.push(Line::from(Span::styled(
            "Reload-only: server head unavailable or command lacks expected_ledger_seq",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
    }

    if !modal.detail.is_empty() {
        lines.push(Line::from(modal.detail.as_str()));
    }

    let action_hints = if modal.can_reapply() {
        "[r] Reload  [a] Reapply  [Esc] Cancel"
    } else {
        "[r] Reload  [Esc] Cancel"
    };
    lines.push(Line::from(Span::styled(
        action_hints,
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )));

    let widget = Paragraph::new(lines)
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Yellow))
                .title("Precondition Conflict (409)"),
        );
    frame.render_widget(widget, modal_area);
}

fn place_word_on_fresh_line(word_len: usize, max_w: usize, total_lines: &mut usize) -> (usize, bool) {
    if word_len <= max_w {
        return (word_len, true);
    }
    *total_lines += word_len / max_w;
    let rem = word_len % max_w;
    if rem > 0 {
        (rem, true)
    } else {
        (0, false)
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
                (current_w, line_has_words) =
                    place_word_on_fresh_line(word_len, max_w, &mut total_lines);
            } else if current_w + 1 + word_len <= max_w {
                current_w += 1 + word_len;
            } else {
                total_lines += 1;
                (current_w, line_has_words) =
                    place_word_on_fresh_line(word_len, max_w, &mut total_lines);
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
                Some(spec) => format!("[{contract_id}] {} ({}): {input}", spec.name, spec.type_ref),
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

    if let Some(modal) = state.conflict_modal.as_ref() {
        render_conflict_modal(frame, modal, area);
    }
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

    if let Some(modal) = state.conflict_modal.as_ref() {
        render_conflict_modal(frame, modal, area);
    }
}
