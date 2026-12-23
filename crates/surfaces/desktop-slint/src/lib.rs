// Hand-written code in this crate contains zero `unsafe` blocks.
// `slint::include_modules!()` expands `ItemTreeVTable_static!` which emits `#[allow(unsafe_code)]`,
// so crate-level `#![deny(unsafe_code)]` is paired with `#[forbid(unsafe_code)]` on `client`
// and an isolated `#[allow(unsafe_code)]` module solely for Slint's generated bindings.
#![deny(unsafe_code)]

#[forbid(unsafe_code)]
pub mod client;

#[allow(unsafe_code)]
mod slint_generated {
    slint::include_modules!();
}

pub use client::{
    CommandCallResult, ConflictContext, DEFAULT_SSE_CONTRACT_ID, DesktopClient, DesktopWorkItem,
    HttpError, RawQueryResult, SseLineParser, SseMessage, WorkItemListResult,
    parse_work_item_rows, sse_reconnect_backoff,
};
pub use slint_generated::{ConflictDialogState, GenericRowView, LedgerDeskWindow, WorkItemView};

use pgaaf_foundation::{
    CausalToken, DiscoveryEnvelope, SurfaceEnvelope, TypeCatalog, format_causal_token_header,
    json_to_generic_table, sse_payload_matches_schema,
};
use serde_json::{Value, json};
use slint::{Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use uuid::Uuid;

/// Pending `P0009` conflict state held by [`DesktopState`] for interactive resolution (`ADR-068`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingConflict {
    pub contract_id: String,
    pub original_payload: Value,
    pub conflict: ConflictContext,
    pub detail: String,
}

impl PendingConflict {
    /// Reapply is enabled only when `server_head` is present and the submitted payload
    /// carries `expected_ledger_seq`.
    pub fn can_reapply(&self) -> bool {
        self.conflict.server_head.is_some()
            && self
                .original_payload
                .as_object()
                .is_some_and(|obj| obj.contains_key("expected_ledger_seq"))
    }

    /// Formats a compact human-readable summary of `server_head` (empty when absent).
    pub fn server_head_summary(&self) -> String {
        let Some(head) = self.conflict.server_head.as_ref() else {
            return String::new();
        };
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
        const MAX_CHARS: usize = 200;
        if rendered.chars().count() > MAX_CHARS {
            let truncated: String = rendered.chars().take(MAX_CHARS - 3).collect();
            format!("{truncated}...")
        } else {
            rendered
        }
    }

    /// Builds `(contract_id, updated_payload, fresh_uuidv7_idempotency_key)` for Reapply.
    pub fn build_reapply_request(&self) -> Option<(String, Value, String)> {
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
        Some((self.contract_id.clone(), updated, Uuid::now_v7().to_string()))
    }

    /// Projects this pending conflict into the Slint [`ConflictDialogState`] struct.
    pub fn to_slint_state(&self) -> ConflictDialogState {
        ConflictDialogState {
            visible: true,
            entity_key: SharedString::from(self.conflict.entity_key.as_str()),
            expected_seq: self.conflict.expected_ledger_seq as i32,
            actual_seq: self.conflict.actual_ledger_seq as i32,
            server_head_summary: SharedString::from(self.server_head_summary()),
            can_reapply: self.can_reapply(),
            detail: SharedString::from(self.detail.as_str()),
        }
    }
}

/// Outcome of refreshing the currently active schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshOutcome {
    WorkItems(WorkItemListResult),
    Rows(RawQueryResult),
    NoList,
}

pub fn surface_id() -> &'static str {
    "desktop-slint"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}

/// Pure application state synchronized into [`LedgerDeskWindow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopState {
    pub schema_version: String,
    pub policy_epoch: i64,
    pub causal_token: Option<CausalToken>,
    pub last_event_id: Option<String>,
    pub status_message: String,
    pub revoked: bool,
    pub revoked_reason: Option<String>,
    pub pending_conflict: Option<PendingConflict>,
    pub work_items: Vec<DesktopWorkItem>,
    pub operations_count: usize,
    pub active_schema: String,
    pub discovered_schemas: Vec<String>,
    pub envelope: DiscoveryEnvelope,
    pub discovered_commands: Vec<String>,
    pub selected_command: String,
    pub show_command_bar: bool,
    pub generic_headers: Vec<String>,
    pub generic_rows: Vec<Vec<String>>,
}

impl Default for DesktopState {
    fn default() -> Self {
        Self {
            schema_version: "3.2".to_string(),
            policy_epoch: 0,
            causal_token: None,
            last_event_id: None,
            status_message: "Ready".to_string(),
            revoked: false,
            revoked_reason: None,
            pending_conflict: None,
            work_items: Vec::new(),
            operations_count: 0,
            active_schema: "desk".to_string(),
            discovered_schemas: Vec::new(),
            envelope: DiscoveryEnvelope {
                schema_version: "3.2".into(),
                surface: "desktop-slint".into(),
                policy_epoch: 0,
                operations: Vec::new(),
                type_catalog: TypeCatalog::default(),
                error_catalog: Vec::new(),
            },
            discovered_commands: Vec::new(),
            selected_command: String::new(),
            show_command_bar: false,
            generic_headers: Vec::new(),
            generic_rows: Vec::new(),
        }
    }
}

impl DesktopState {
    fn recompute_commands(&mut self) {
        let mut cmds: Vec<String> = self
            .envelope
            .operations
            .iter()
            .filter(|op| op.schema == self.active_schema && op.primitive == "command")
            .map(|op| op.contract_id.clone())
            .collect();
        cmds.sort();
        cmds.dedup();
        self.discovered_commands = cmds;
        if !self.discovered_commands.contains(&self.selected_command) {
            self.selected_command = self
                .discovered_commands
                .first()
                .cloned()
                .unwrap_or_default();
        }
        if self.discovered_commands.is_empty() {
            self.show_command_bar = false;
        }
    }

    pub fn apply_discovery(&mut self, env: &DiscoveryEnvelope) {
        self.envelope = env.clone();
        self.schema_version = env.schema_version.clone();
        self.policy_epoch = env.policy_epoch;
        self.operations_count = env.operations.len();
        self.discovered_schemas = env.discovered_schemas();
        if self.discovered_schemas.is_empty() {
            self.status_message = "No visible schemas".to_string();
        } else {
            if !self
                .discovered_schemas
                .iter()
                .any(|s| s == &self.active_schema)
            {
                self.active_schema = self.discovered_schemas[0].clone();
            }
            self.status_message = format!(
                "Discovered {} operations (v{})",
                env.operations.len(),
                env.schema_version
            );
        }
        self.recompute_commands();
    }

    pub fn select_schema(&mut self, schema: &str) {
        if self.active_schema != schema {
            self.active_schema = schema.to_string();
            self.generic_headers.clear();
            self.generic_rows.clear();
        }
        self.show_command_bar = false;
        self.recompute_commands();
    }

    pub fn toggle_command_bar(&mut self) {
        if !self.discovered_commands.is_empty() {
            self.show_command_bar = !self.show_command_bar;
        }
    }

    pub fn apply_work_items(&mut self, res: &WorkItemListResult) {
        self.work_items = res.items.clone();
        if let Some(tok) = res.observed_token {
            self.causal_token = Some(tok);
        }
        if let Some(epoch) = res.policy_epoch {
            self.policy_epoch = epoch;
        }
        self.status_message = format!("Loaded {} work items", self.work_items.len());
    }

    pub fn apply_generic_query(&mut self, res: &RawQueryResult) {
        let (headers, rows) = json_to_generic_table(&res.payload);
        self.generic_headers = headers;
        self.generic_rows = rows;
        if let Some(tok) = res.observed_token {
            self.causal_token = Some(tok);
        }
        if let Some(epoch) = res.policy_epoch {
            self.policy_epoch = epoch;
        }
        self.status_message = format!(
            "Loaded {} rows ({})",
            self.generic_rows.len(),
            self.active_schema
        );
    }

    pub fn apply_refresh(&mut self, outcome: RefreshOutcome) {
        match outcome {
            RefreshOutcome::WorkItems(res) => self.apply_work_items(&res),
            RefreshOutcome::Rows(res) => self.apply_generic_query(&res),
            RefreshOutcome::NoList => {
                self.generic_headers.clear();
                self.generic_rows.clear();
                self.status_message = format!("{} exposes no list query", self.active_schema);
            }
        }
    }

    pub fn sse_matches_active_schema(&self, payload: &Value) -> bool {
        sse_payload_matches_schema(payload, &self.active_schema)
    }

    pub fn apply_command_result(&mut self, res: &CommandCallResult) {
        if let Some(tok) = res.commit_token {
            self.causal_token = Some(tok);
        }
        if let Some(epoch) = res.policy_epoch {
            self.policy_epoch = epoch;
        }
        self.status_message = "Command committed".to_string();
    }

    /// Applies an [`HttpError`] with strict `409` disambiguation (`ADR-068`):
    /// - `urn:pgaaf:error:policy-epoch-stale` -> revoked banner (clears any pending conflict)
    /// - `urn:pgaaf:error:precondition-conflict` -> opens conflict dialog (when context & command payload exist), NEVER sets `revoked`
    /// - `401 | 403` -> revoked
    /// - `404` -> detail status message
    pub fn apply_http_error(
        &mut self,
        err: &HttpError,
        command_ctx: Option<(&str, &Value)>,
    ) {
        if err.is_policy_epoch_stale() {
            self.revoked = true;
            self.revoked_reason = Some(err.to_string());
            self.pending_conflict = None;
            self.status_message = err.to_string();
            return;
        }
        if err.is_precondition_conflict() {
            if let (Some((contract_id, payload)), Some(conflict)) =
                (command_ctx, err.conflict.clone())
            {
                self.status_message = format!(
                    "Conflict on {} (expected {}, actual {})",
                    conflict.entity_key, conflict.expected_ledger_seq, conflict.actual_ledger_seq
                );
                self.pending_conflict = Some(PendingConflict {
                    contract_id: contract_id.to_string(),
                    original_payload: payload.clone(),
                    conflict,
                    detail: err.detail.clone(),
                });
            } else {
                self.status_message = err.to_string();
            }
            return;
        }
        match err.status {
            404 => {
                self.status_message = err.detail.clone();
            }
            401 | 403 => {
                self.status_message = err.to_string();
                self.revoked = true;
                self.pending_conflict = None;
            }
            _ => {
                self.status_message = err.to_string();
            }
        }
    }

    pub fn dismiss_conflict(&mut self) {
        self.pending_conflict = None;
    }

    pub fn commit_resync_cursor(&mut self, latest_cursor: Option<String>) {
        if let Some(cursor) = latest_cursor {
            self.last_event_id = Some(cursor);
        }
    }

    pub fn commit_delta_cursor(&mut self, event_id: Option<String>) {
        if let Some(id) = event_id {
            self.last_event_id = Some(id);
        }
    }

    pub fn apply_sse_message(&mut self, msg: &SseMessage) {
        match msg {
            SseMessage::Delta {
                event_type,
                causal_token,
                ..
            } => {
                self.causal_token =
                    pgaaf_foundation::advance_causal_token(self.causal_token, *causal_token);
                self.status_message = format!("SSE {event_type} received");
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
                            .map(|timeline_id| CausalToken {
                                timeline_id,
                                lsn: c.lsn,
                            })
                    })
                {
                    self.causal_token =
                        pgaaf_foundation::advance_causal_token(self.causal_token, Some(tok));
                }
                self.status_message = format!("SSE resync ({reason}) — refreshing");
            }
            SseMessage::Revoked {
                policy_epoch,
                reason,
            } => {
                self.revoked = true;
                self.pending_conflict = None;
                if let Some(epoch) = policy_epoch {
                    self.policy_epoch = *epoch;
                }
                self.revoked_reason = Some(reason.clone());
                self.status_message = "Session revoked — re-authenticate".to_string();
            }
            SseMessage::Disconnected(reason) => {
                self.status_message = format!("Disconnected: {reason}");
            }
        }
    }

    /// Projects the pure Rust [`DesktopState`] into the Slint [`LedgerDeskWindow`].
    pub fn sync_to_window(&self, window: &LedgerDeskWindow) {
        window.set_schema_version(SharedString::from(self.schema_version.as_str()));
        window.set_policy_epoch(self.policy_epoch as i32);
        let token_text = self
            .causal_token
            .map(format_causal_token_header)
            .unwrap_or_else(|| "none".to_string());
        window.set_causal_token(SharedString::from(token_text));
        window.set_status_message(SharedString::from(self.status_message.as_str()));
        window.set_revoked(self.revoked);
        window.set_revoked_banner_text(SharedString::from(
            self.revoked_reason.as_deref().unwrap_or_default(),
        ));
        let conflict_dialog = self
            .pending_conflict
            .as_ref()
            .map(PendingConflict::to_slint_state)
            .unwrap_or_else(|| ConflictDialogState {
                visible: false,
                entity_key: SharedString::default(),
                expected_seq: 0,
                actual_seq: 0,
                server_head_summary: SharedString::default(),
                can_reapply: false,
                detail: SharedString::default(),
            });
        window.set_conflict_dialog(conflict_dialog);

        let rows: Vec<WorkItemView> = self
            .work_items
            .iter()
            .map(|item| WorkItemView {
                id: SharedString::from(item.id.as_str()),
                title: SharedString::from(item.title.as_str()),
                status: SharedString::from(item.status.as_str()),
                priority: item.priority,
                assignee: SharedString::from(item.assignee.as_str()),
                ledger_seq: item.ledger_seq as i32,
            })
            .collect();
        window.set_work_items(ModelRc::from(Rc::new(VecModel::from(rows))));

        window.set_active_schema(SharedString::from(self.active_schema.as_str()));
        let schema_items: Vec<SharedString> = self
            .discovered_schemas
            .iter()
            .map(|s| SharedString::from(s.as_str()))
            .collect();
        window.set_discovered_schemas(ModelRc::from(Rc::new(VecModel::from(schema_items))));

        let header_items: Vec<SharedString> = self
            .generic_headers
            .iter()
            .map(|h| SharedString::from(h.as_str()))
            .collect();
        window.set_generic_headers(ModelRc::from(Rc::new(VecModel::from(header_items))));

        let generic_rows: Vec<GenericRowView> = self
            .generic_rows
            .iter()
            .map(|row| {
                let cells: Vec<SharedString> =
                    row.iter().map(|c| SharedString::from(c.as_str())).collect();
                GenericRowView {
                    cells: ModelRc::from(Rc::new(VecModel::from(cells))),
                }
            })
            .collect();
        window.set_generic_rows(ModelRc::from(Rc::new(VecModel::from(generic_rows))));
        window.set_show_command_bar(self.show_command_bar);

        if !self.show_command_bar {
            let current_cmds = window.get_discovered_commands();
            let differs = current_cmds.row_count() != self.discovered_commands.len()
                || current_cmds
                    .iter()
                    .zip(self.discovered_commands.iter())
                    .any(|(win_cmd, state_cmd)| win_cmd.as_str() != state_cmd.as_str());
            if differs {
                let cmd_items: Vec<SharedString> = self
                    .discovered_commands
                    .iter()
                    .map(|c| SharedString::from(c.as_str()))
                    .collect();
                window.set_discovered_commands(ModelRc::from(Rc::new(VecModel::from(cmd_items))));
                window.set_selected_command(SharedString::from(self.selected_command.as_str()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use i_slint_backend_testing::ElementHandle;
    use pgaaf_foundation::PgLsn;
    use pgaaf_foundation::{DiscoveredOperation, parse_causal_token_header};
    use serde_json::json;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static SLINT_TEST_BACKEND: Cell<bool> = const { Cell::new(false) };
    }

    fn init_testing_backend() {
        SLINT_TEST_BACKEND.with(|initialized| {
            if !initialized.replace(true) {
                i_slint_backend_testing::init_no_event_loop();
            }
        });
    }

    #[test]
    fn surface_id_and_envelope_target_match() {
        assert_eq!(surface_id(), "desktop-slint");
        let matching = SurfaceEnvelope {
            surface: "desktop-slint".to_string(),
            contract_version: "3.2".to_string(),
            causal_token: None,
            payload: json!({}),
        };
        let other = SurfaceEnvelope {
            surface: "a2ui".to_string(),
            contract_version: "3.2".to_string(),
            causal_token: None,
            payload: json!({}),
        };
        assert!(accepts_envelope(&matching));
        assert!(!accepts_envelope(&other));
    }

    #[test]
    fn sse_parser_handles_chunked_delta_and_revoked_frames() {
        let mut parser = SseLineParser::default();
        let msgs_part1 = parser.push_chunk("event: delta\ndata: {\"causal_token\":\"1:0/1A2B3C40\",");
        assert!(msgs_part1.is_empty());

        let msgs_part2 = parser.push_chunk("\"events\":[]}\n\nevent: revoked\ndata: {\"policy_epoch\":9}\n\n");
        assert_eq!(msgs_part2.len(), 2);

        match &msgs_part2[0] {
            SseMessage::Delta {
                event_type,
                causal_token,
                ..
            } => {
                assert_eq!(event_type, "delta");
                assert_eq!(
                    causal_token.map(format_causal_token_header).as_deref(),
                    Some("1:0/1A2B3C40")
                );
            }
            other => panic!("expected Delta, got {other:?}"),
        }

        match &msgs_part2[1] {
            SseMessage::Revoked {
                policy_epoch,
                reason,
            } => {
                assert_eq!(*policy_epoch, Some(9));
                assert!(reason.contains("9"));
            }
            other => panic!("expected Revoked, got {other:?}"),
        }
    }

    #[test]
    fn slint_ui_renders_about_slint_updates_state_callbacks_and_revocation_without_display() {
        init_testing_backend();

        let window = LedgerDeskWindow::new().expect("create LedgerDeskWindow under testing backend");

        // 1. Verify AboutSlint attribution element is present (0322 §2.1).
        let about_elements: Vec<_> =
            ElementHandle::find_by_element_type_name(&window, "AboutSlint").collect();
        assert!(
            !about_elements.is_empty(),
            "AboutSlint attribution element MUST be present in LedgerDeskWindow"
        );

        // 2. Verify DesktopState -> Slint window synchronization (discovery + work items).
        let mut state = DesktopState::default();
        state.apply_discovery(&DiscoveryEnvelope {
            schema_version: "3.2".to_string(),
            surface: "desktop-slint".to_string(),
            policy_epoch: 4,
            operations: vec![DiscoveredOperation {
                contract_id: "desk.list_work_items".to_string(),
                schema: "desk".to_string(),
                proc: "list_work_items".to_string(),
                primitive: "query".to_string(),
                summary: "List work items".to_string(),
                args: String::new(),
                arg_specs: vec![],
                returns: "jsonb".to_string(),
                idempotent: false,
                read_only: true,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: false,
                mcp_tier: "core".to_string(),
            }],
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        });

        let token = CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/20004000").expect("valid lsn"),
        };
        state.apply_work_items(&WorkItemListResult {
            items: vec![
                DesktopWorkItem {
                    id: "wi-1".to_string(),
                    title: "Verify Slint Skia lane".to_string(),
                    status: "open".to_string(),
                    priority: 1,
                    assignee: "alice".to_string(),
                    ledger_seq: 12,
                },
                DesktopWorkItem {
                    id: "wi-2".to_string(),
                    title: "Audit cargo-deny exceptions".to_string(),
                    status: "in_progress".to_string(),
                    priority: 2,
                    assignee: String::new(),
                    ledger_seq: 13,
                },
            ],
            observed_token: Some(token),
            policy_epoch: Some(5),
        });
        state.sync_to_window(&window);

        assert_eq!(window.get_schema_version().as_str(), "3.2");
        assert_eq!(window.get_policy_epoch(), 5);
        assert_eq!(window.get_causal_token().as_str(), "1:0/20004000");
        assert!(!window.get_revoked());
        let model = window.get_work_items();
        assert_eq!(model.row_count(), 2);
        let first_row = model.row_data(0).expect("row 0");
        assert_eq!(first_row.title.as_str(), "Verify Slint Skia lane");
        assert_eq!(first_row.priority, 1);

        // 3. Verify create-item and refresh-requested callbacks work deterministically.
        let created = Rc::new(RefCell::new(Vec::<(String, i32)>::new()));
        let created_clone = Rc::clone(&created);
        window.on_create_item(move |title, priority| {
            created_clone.borrow_mut().push((title.to_string(), priority));
        });

        let refreshes = Rc::new(RefCell::new(0usize));
        let refreshes_clone = Rc::clone(&refreshes);
        window.on_refresh_requested(move || {
            *refreshes_clone.borrow_mut() += 1;
        });

        window.invoke_create_item(SharedString::from("Ship Wave 3"), 1);
        window.invoke_refresh_requested();

        assert_eq!(created.borrow().as_slice(), &[("Ship Wave 3".to_string(), 1)]);
        assert_eq!(*refreshes.borrow(), 1);

        // 4. Verify command commit updates causal token.
        let commit_token = parse_causal_token_header("1:0/20005000").expect("valid token");
        state.apply_command_result(&CommandCallResult {
            payload: json!({ "public_id": "wi-3" }),
            commit_token: Some(commit_token),
            policy_epoch: Some(5),
        });
        state.sync_to_window(&window);
        assert_eq!(window.get_causal_token().as_str(), "1:0/20005000");

        // 5. Verify revocation banner state transition.
        state.apply_sse_message(&SseMessage::Revoked {
            policy_epoch: Some(6),
            reason: "policy_epoch advanced to 6".to_string(),
        });
        state.sync_to_window(&window);

        assert!(window.get_revoked());
        assert_eq!(window.get_policy_epoch(), 6);
        assert_eq!(
            window.get_revoked_banner_text().as_str(),
            "policy_epoch advanced to 6"
        );
    }

    fn sample_op(schema: &str, proc: &str, primitive: &str) -> DiscoveredOperation {
        DiscoveredOperation {
            contract_id: format!("{schema}.{proc}"),
            schema: schema.to_string(),
            proc: proc.to_string(),
            primitive: primitive.to_string(),
            summary: format!("{primitive} {schema}.{proc}"),
            args: String::new(),
            arg_specs: vec![],
            returns: "jsonb".to_string(),
            idempotent: primitive == "command",
            read_only: primitive == "query",
            is_resource: false,
            resource_key_columns: vec![],
            is_task: false,
            mcp_tier: "core".to_string(),
        }
    }

    #[test]
    fn slint_schema_switcher_capability_gates_command_bar_and_preserves_about_slint() {
        init_testing_backend();

        let window = LedgerDeskWindow::new().expect("create LedgerDeskWindow under testing backend");
        let mut state = DesktopState::default();

        let read_only_env = DiscoveryEnvelope {
            schema_version: "3.2".to_string(),
            surface: "desktop-slint".to_string(),
            policy_epoch: 2,
            operations: vec![
                sample_op("desk", "list_work_items", "query"),
                sample_op("catalog", "list_items", "query"),
            ],
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        };
        state.apply_discovery(&read_only_env);
        state.select_schema("catalog");
        state.sync_to_window(&window);

        assert_eq!(window.get_active_schema().as_str(), "catalog");
        assert_eq!(window.get_discovered_commands().row_count(), 0);
        assert!(!window.get_show_command_bar());
        assert!(
            ElementHandle::find_by_element_type_name(&window, "AboutSlint")
                .next()
                .is_some(),
            "AboutSlint attribution element MUST remain present"
        );

        // Read-only catalog ignores toggle_command_bar.
        state.toggle_command_bar();
        assert!(!state.show_command_bar);

        // Apply envelope with an authorized catalog command.
        let writable_env = DiscoveryEnvelope {
            schema_version: "3.2".to_string(),
            surface: "desktop-slint".to_string(),
            policy_epoch: 3,
            operations: vec![
                sample_op("desk", "list_work_items", "query"),
                sample_op("catalog", "list_items", "query"),
                sample_op("catalog", "create_item", "command"),
            ],
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        };
        state.apply_discovery(&writable_env);
        state.sync_to_window(&window);

        assert_eq!(
            state.discovered_commands,
            vec!["catalog.create_item".to_string()]
        );
        assert!(!state.show_command_bar);
        assert!(!window.get_show_command_bar());
        assert_eq!(window.get_discovered_commands().row_count(), 1);
        assert_eq!(
            window
                .get_discovered_commands()
                .row_data(0)
                .expect("command 0")
                .as_str(),
            "catalog.create_item"
        );

        let toggled = Rc::new(RefCell::new(0usize));
        let toggled_clone = Rc::clone(&toggled);
        window.on_toggle_command_bar(move || {
            *toggled_clone.borrow_mut() += 1;
        });

        let invoked = Rc::new(RefCell::new(Vec::<(String, String)>::new()));
        let invoked_clone = Rc::clone(&invoked);
        window.on_run_generic_command(move |contract_id, payload_json| {
            invoked_clone
                .borrow_mut()
                .push((contract_id.to_string(), payload_json.to_string()));
        });

        window.invoke_toggle_command_bar();
        window.invoke_run_generic_command(
            SharedString::from("catalog.create_item"),
            SharedString::from("{\"sku\":\"CAT-1\"}"),
        );

        assert_eq!(*toggled.borrow(), 1);
        assert_eq!(
            invoked.borrow().as_slice(),
            &[(
                "catalog.create_item".to_string(),
                "{\"sku\":\"CAT-1\"}".to_string()
            )]
        );

        // Opening command bar preserves user-edited window drafts across sync_to_window.
        state.toggle_command_bar();
        assert!(state.show_command_bar);
        state.sync_to_window(&window);
        assert!(window.get_show_command_bar());

        window.set_command_payload_json(SharedString::from("{\"sku\":\"DRAFT\"}"));
        window.set_selected_command(SharedString::from("catalog.create_item"));
        state.apply_refresh(RefreshOutcome::Rows(RawQueryResult {
            payload: json!([{"sku": "CAT-1", "name": "Widget"}]),
            observed_token: None,
            policy_epoch: Some(3),
        }));
        state.sync_to_window(&window);

        assert_eq!(
            window.get_command_payload_json().as_str(),
            "{\"sku\":\"DRAFT\"}"
        );
        assert_eq!(window.get_generic_headers().row_count(), 2);
        assert_eq!(window.get_generic_rows().row_count(), 1);
    }

    #[test]
    fn desktop_state_ignores_cross_schema_sse_deltas() {
        let mut state = DesktopState::default();
        state.select_schema("catalog");

        let desk_delta = json!({
            "events": [
                { "contract_id": "desk.work_item_created" }
            ]
        });
        let catalog_delta = json!({
            "events": [
                { "contract_id": "catalog.item_created" }
            ]
        });

        assert!(!state.sse_matches_active_schema(&desk_delta));
        assert!(state.sse_matches_active_schema(&catalog_delta));
    }

    #[test]
    fn slint_conflict_dialog_supports_reload_reapply_and_reload_only_fallback() {
        init_testing_backend();

        let window = LedgerDeskWindow::new().expect("create LedgerDeskWindow under testing backend");
        let mut state = DesktopState::default();

        let conflict_err = HttpError {
            status: 409,
            problem_type: "urn:pgaaf:error:precondition-conflict".to_string(),
            title: "Precondition Conflict".to_string(),
            detail: "expected ledger_seq 2, found 5".to_string(),
            retryable: true,
            retry_after_secs: None,
            conflict: Some(ConflictContext {
                entity_key: "desk.work_item:wi-42".to_string(),
                expected_ledger_seq: 2,
                actual_ledger_seq: 5,
                server_head: Some(json!({
                    "status": "assigned",
                    "assignee": "bob",
                    "ledger_seq": 5
                })),
            }),
        };
        let payload = json!({
            "work_item_id": "wi-42",
            "assignee": "alice",
            "expected_ledger_seq": 2
        });

        state.apply_http_error(&conflict_err, Some(("desk.assign_work_item", &payload)));
        assert!(
            !state.revoked,
            "P0009 precondition conflict must NEVER set revoked=true"
        );
        state.sync_to_window(&window);

        let dlg = window.get_conflict_dialog();
        assert!(dlg.visible);
        assert_eq!(dlg.entity_key.as_str(), "desk.work_item:wi-42");
        assert_eq!(dlg.expected_seq, 2);
        assert_eq!(dlg.actual_seq, 5);
        assert!(dlg.can_reapply);
        assert!(dlg.server_head_summary.as_str().contains("status=assigned"));

        // Verify build_reapply_request updates expected_ledger_seq and mints fresh UUIDv7 keys.
        let pending = state.pending_conflict.as_ref().expect("pending conflict");
        let (c1, p1, k1) = pending.build_reapply_request().expect("reapply request 1");
        let (_, _, k2) = pending.build_reapply_request().expect("reapply request 2");
        assert_eq!(c1, "desk.assign_work_item");
        assert_eq!(p1["expected_ledger_seq"], json!(5));
        assert_ne!(k1, k2, "each reapply must mint a fresh UUIDv7 idempotency_key");
        let u1 = Uuid::parse_str(&k1).expect("uuid v7");
        assert_eq!(u1.get_version_num(), 7);

        // Verify Slint callbacks fire cleanly.
        let reloads = Rc::new(RefCell::new(0usize));
        let reapplies = Rc::new(RefCell::new(0usize));
        let dismissals = Rc::new(RefCell::new(0usize));
        {
            let r = Rc::clone(&reloads);
            window.on_reload_after_conflict(move || *r.borrow_mut() += 1);
            let a = Rc::clone(&reapplies);
            window.on_reapply_conflict(move || *a.borrow_mut() += 1);
            let d = Rc::clone(&dismissals);
            window.on_dismiss_conflict(move || *d.borrow_mut() += 1);
        }
        window.invoke_reload_after_conflict();
        window.invoke_reapply_conflict();
        window.invoke_dismiss_conflict();
        assert_eq!(*reloads.borrow(), 1);
        assert_eq!(*reapplies.borrow(), 1);
        assert_eq!(*dismissals.borrow(), 1);

        // Reload-only fallback when server_head is None.
        let fallback_err = HttpError {
            status: 409,
            problem_type: "urn:pgaaf:error:precondition-conflict".to_string(),
            title: "Precondition Conflict".to_string(),
            detail: "head lookup unavailable".to_string(),
            retryable: true,
            retry_after_secs: None,
            conflict: Some(ConflictContext {
                entity_key: "desk.work_item:wi-99".to_string(),
                expected_ledger_seq: 1,
                actual_ledger_seq: 4,
                server_head: None,
            }),
        };
        state.apply_http_error(&fallback_err, Some(("desk.assign_work_item", &payload)));
        assert!(!state.revoked);
        assert_eq!(
            state
                .pending_conflict
                .as_ref()
                .and_then(PendingConflict::build_reapply_request),
            None
        );
        state.sync_to_window(&window);
        let fallback_dlg = window.get_conflict_dialog();
        assert!(fallback_dlg.visible);
        assert!(!fallback_dlg.can_reapply);
        assert_eq!(fallback_dlg.server_head_summary.as_str(), "");

        // 409 Policy Epoch Stale MUST set revoked=true and clear pending_conflict.
        let stale_err = HttpError {
            status: 409,
            problem_type: "urn:pgaaf:error:policy-epoch-stale".to_string(),
            title: "Policy Epoch Stale".to_string(),
            detail: "epoch advanced".to_string(),
            retryable: false,
            retry_after_secs: None,
            conflict: None,
        };
        state.apply_http_error(&stale_err, None);
        state.sync_to_window(&window);
        assert!(window.get_revoked());
        assert!(!window.get_conflict_dialog().visible);
    }

    #[test]
    fn desktop_state_persists_last_event_id_across_delta_and_resync() {
        let mut state = DesktopState::default();
        state.apply_sse_message(&SseMessage::Delta {
            event_type: "delta".to_string(),
            payload: json!({}),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/4000").unwrap(),
            }),
            event_id: Some("1:0/4000:12".to_string()),
        });
        // Delta cursor is committed only after refresh succeeds; causal_token advances immediately.
        assert_eq!(state.last_event_id, None);
        assert_eq!(state.causal_token.map(|t| t.timeline_id), Some(1));
        state.commit_delta_cursor(Some("1:0/4000:12".to_string()));
        assert_eq!(state.last_event_id.as_deref(), Some("1:0/4000:12"));

        state.apply_sse_message(&SseMessage::Resync {
            reason: "tli_mismatch".to_string(),
            server_tli: Some(2),
            latest_cursor: Some("2:0/5000:15".to_string()),
        });
        // Cursor is committed only after refresh succeeds, but causal_token advances immediately.
        assert_eq!(state.last_event_id.as_deref(), Some("1:0/4000:12"));
        assert_eq!(state.causal_token.map(|t| t.timeline_id), Some(2));
        state.commit_resync_cursor(Some("2:0/5000:15".to_string()));
        assert_eq!(state.last_event_id.as_deref(), Some("2:0/5000:15"));

        state.apply_sse_message(&SseMessage::Resync {
            reason: "broadcast_lag".to_string(),
            server_tli: None,
            latest_cursor: None,
        });
        assert_eq!(state.last_event_id.as_deref(), Some("2:0/5000:15"));
        state.commit_resync_cursor(None);
        assert_eq!(state.last_event_id.as_deref(), Some("2:0/5000:15"));
    }
}
