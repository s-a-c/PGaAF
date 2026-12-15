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
    CommandCallResult, DEFAULT_SSE_CONTRACT_ID, DesktopClient, DesktopWorkItem, SseLineParser,
    SseMessage, WorkItemListResult, parse_work_item_rows,
};
pub use slint_generated::{LedgerDeskWindow, WorkItemView};

use pgaaf_core_axioms::CausalToken;
use pgaaf_foundation::{DiscoveryEnvelope, SurfaceEnvelope, format_causal_token_header};
use slint::{ModelRc, SharedString, VecModel};
use std::rc::Rc;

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
    pub status_message: String,
    pub revoked: bool,
    pub revoked_reason: Option<String>,
    pub work_items: Vec<DesktopWorkItem>,
    pub operations_count: usize,
}

impl Default for DesktopState {
    fn default() -> Self {
        Self {
            schema_version: "3.2".to_string(),
            policy_epoch: 0,
            causal_token: None,
            status_message: "Ready".to_string(),
            revoked: false,
            revoked_reason: None,
            work_items: Vec::new(),
            operations_count: 0,
        }
    }
}

impl DesktopState {
    pub fn apply_discovery(&mut self, env: &DiscoveryEnvelope) {
        self.schema_version = env.schema_version.clone();
        self.policy_epoch = env.policy_epoch;
        self.operations_count = env.operations.len();
        self.status_message = format!(
            "Discovered {} operations (v{})",
            env.operations.len(),
            env.schema_version
        );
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

    pub fn apply_command_result(&mut self, res: &CommandCallResult) {
        if let Some(tok) = res.commit_token {
            self.causal_token = Some(tok);
        }
        if let Some(epoch) = res.policy_epoch {
            self.policy_epoch = epoch;
        }
        self.status_message = "Command committed".to_string();
    }

    pub fn apply_sse_message(&mut self, msg: &SseMessage) {
        match msg {
            SseMessage::Delta {
                event_type,
                causal_token,
                ..
            } => {
                if let Some(tok) = causal_token {
                    self.causal_token = Some(*tok);
                }
                self.status_message = format!("SSE {event_type} received");
            }
            SseMessage::Revoked {
                policy_epoch,
                reason,
            } => {
                self.revoked = true;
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use i_slint_backend_testing::ElementHandle;
    use pgaaf_core_axioms::PgLsn;
    use pgaaf_foundation::{DiscoveredOperation, parse_causal_token_header};
    use serde_json::json;
    use slint::Model;
    use std::cell::RefCell;
    use std::sync::Once;

    static SLINT_TEST_BACKEND: Once = Once::new();

    fn init_testing_backend() {
        SLINT_TEST_BACKEND.call_once(|| {
            i_slint_backend_testing::init_integration_test_with_mock_time();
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
                returns: "jsonb".to_string(),
                idempotent: false,
                read_only: true,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: false,
                mcp_tier: "core".to_string(),
            }],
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
}
