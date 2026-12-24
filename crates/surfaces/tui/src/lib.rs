#![forbid(unsafe_code)]

pub mod client;
pub mod ui;

pub use client::{
    CommandCallResult, ConflictContext, DEFAULT_SSE_CONTRACT_ID, GatewayClient, HttpError,
    RawQueryResult, SmokeReport, SseMessage, SseRefreshDecision, TuiClient, TuiConfig,
    WorkItemListResult, apply_sse_state_update, apply_tui_http_error, next_schema,
    run_interactive, run_smoke, sse_refresh_decision,
};
pub use ui::{
    CommandPromptState, ConflictAction, ConflictModalState, GenericAppView, PromptAction,
    SseStatus, TuiState, WorkItemRow, render, render_command_prompt, render_conflict_modal,
    render_generic_app,
};

use pgaaf_foundation::SurfaceEnvelope;

pub fn surface_id() -> &'static str {
    "tui"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::SseLineParser;
    use pgaaf_foundation::{CausalToken, PgLsn};
    use ratatui::{Terminal, backend::TestBackend};

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let area = buf.area;
        let mut lines = Vec::with_capacity(area.height as usize);
        for y in 0..area.height {
            let mut line = String::with_capacity(area.width as usize);
            for x in 0..area.width {
                line.push_str(buf[(x, y)].symbol());
            }
            lines.push(line);
        }
        lines.join("\n")
    }

    #[test]
    fn narrow_terminal_wraps_top_and_bottom_bars_with_zero_clipping() {
        let backend = TestBackend::new(60, 20);
        let mut terminal = Terminal::new(backend).expect("test terminal");

        let mut state = TuiState::new("3.1", 42);
        state.causal_token = Some(CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/1A2B3C40").expect("valid lsn"),
        });
        state.sse_status = SseStatus::Connected;
        state.work_items = vec![WorkItemRow {
            work_item_id: "0193f000-0000-7000-8000-000000000001".to_string(),
            title: "Ship Wave 2 TUI".to_string(),
            status: "open".to_string(),
            assignee: "alice".to_string(),
            ledger_seq: 3,
            priority: 1,
        }];

        terminal
            .draw(|frame| render(frame, &mut state))
            .expect("draw narrow terminal");

        let rendered = buffer_text(&terminal);

        // Top wire-state bar tokens MUST all appear with zero clipping at 60x20.
        for token in [
            "schema=3.1",
            "epoch=42",
            "token=1:0/1A2B3C40",
            "SSE:connected",
        ] {
            assert!(
                rendered.contains(token),
                "expected top bar token `{token}` in 60x20 buffer:\n{rendered}"
            );
        }

        // Operational table content appears.
        assert!(
            rendered.contains("Ship Wave 2 TUI"),
            "expected work item title in 60x20 buffer:\n{rendered}"
        );

        // Bottom key-hint bar tokens MUST all appear with zero clipping at 60x20.
        for hint in ["[n] new", "[a] assign", "[r] refresh", "[q] quit"] {
            assert!(
                rendered.contains(hint),
                "expected bottom key-hint `{hint}` in 60x20 buffer:\n{rendered}"
            );
        }
    }

    #[test]
    fn revoked_state_renders_prominent_revocation_banner() {
        let backend = TestBackend::new(60, 20);
        let mut terminal = Terminal::new(backend).expect("test terminal");

        let mut state = TuiState::new("3.1", 9);
        state.causal_token = Some(CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/DEADBEEF").expect("valid lsn"),
        });
        state.apply_revocation("role desk_operator revoked at epoch 9");

        terminal
            .draw(|frame| render(frame, &mut state))
            .expect("draw revoked terminal");

        let rendered = buffer_text(&terminal);
        // Normalize line wraps to spaces so wrapped phrases can be checked cleanly.
        let normalized: String = rendered
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        assert!(
            rendered.contains("SSE:REVOKED"),
            "expected SSE:REVOKED in header:\n{rendered}"
        );
        assert!(
            normalized.contains("REVOKED: role desk_operator revoked at epoch 9"),
            "expected revocation notice text in banner:\n{rendered}"
        );
        assert!(
            normalized.contains("re-discover /v3/surface"),
            "expected re-discovery prompt in banner:\n{rendered}"
        );
    }

    #[test]
    fn sse_line_parser_handles_split_chunks_delta_and_revoked() {
        let mut parser = SseLineParser::default();
        assert!(parser.push_chunk("event: delta\ndata: {\"causal_token\":\"1:0/10\"").is_empty());
        let msgs = parser.push_chunk(",\"count\":2}\n\n");
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            SseMessage::Delta {
                event_type,
                causal_token,
                ..
            } => {
                assert_eq!(event_type, "delta");
                assert_eq!(
                    causal_token.map(pgaaf_foundation::format_causal_token_header).as_deref(),
                    Some("1:0/10")
                );
            }
            other => panic!("expected Delta, got {other:?}"),
        }

        let nested = parser.push_chunk(
            "event: delta\ndata: {\"contract_id\":\"all\",\"count\":1,\"events\":[{\"causal_token\":\"1:0/20\"}]}\n\n",
        );
        assert_eq!(nested.len(), 1);
        match &nested[0] {
            SseMessage::Delta { causal_token, .. } => {
                assert_eq!(
                    causal_token
                        .map(pgaaf_foundation::format_causal_token_header)
                        .as_deref(),
                    Some("1:0/20")
                );
            }
            other => panic!("expected nested Delta, got {other:?}"),
        }

        let rev = parser.push_chunk("event: revoked\ndata: {\"policy_epoch\":12}\n\n");
        assert_eq!(rev.len(), 1);
        match &rev[0] {
            SseMessage::Revoked {
                policy_epoch,
                reason,
            } => {
                assert_eq!(*policy_epoch, Some(12));
                assert!(reason.contains("12"));
            }
            other => panic!("expected Revoked, got {other:?}"),
        }
    }

    #[test]
    fn generic_app_view_renders_dynamic_headers_and_rows_for_neutral_schema() {
        let backend = TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).expect("test terminal");

        let mut state = TuiState::new("3.2", 7);
        state.causal_token = Some(CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/00001234").expect("valid lsn"),
        });
        state.sse_status = SseStatus::Connected;

        let payload = serde_json::json!([
            {
                "sku": "CAT-101",
                "stock": 25,
                "active": true
            },
            {
                "sku": "CAT-202",
                "stock": 0,
                "active": false
            }
        ]);
        let mut view = GenericAppView::from_json_array("catalog", "catalog.list_items", &payload);
        assert_eq!(view.schema, "catalog");
        assert_eq!(view.list_contract_id, "catalog.list_items");
        assert_eq!(view.headers, vec!["active", "sku", "stock"]);
        assert_eq!(view.rows.len(), 2);

        view.select_next();
        assert_eq!(view.selected, 1);
        view.select_prev();
        assert_eq!(view.selected, 0);

        terminal
            .draw(|frame| render_generic_app(frame, &state, &mut view))
            .expect("draw generic app view");

        let rendered = buffer_text(&terminal);
        for expected in [
            "PGaAF TUI · catalog",
            "catalog.list_items",
            "sku",
            "stock",
            "CAT-101",
            "CAT-202",
            "25",
        ] {
            assert!(
                rendered.contains(expected),
                "expected `{expected}` in generic TUI buffer:\n{rendered}"
            );
        }
    }

    fn sample_op(schema: &str, proc: &str, primitive: &str, args: &str) -> pgaaf_foundation::DiscoveredOperation {
        let arg_specs = if args.trim().is_empty() {
            vec![]
        } else {
            args.trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .split(',')
                .filter_map(|part| {
                    let mut it = part.trim().splitn(2, char::is_whitespace);
                    let name = it.next()?.trim().strip_prefix("p_").unwrap_or_default().to_string();
                    let type_ref = it.next().unwrap_or("text").trim().to_string();
                    if name.is_empty() {
                        None
                    } else {
                        Some(pgaaf_foundation::OperationArgSpec {
                            name,
                            type_ref,
                            required: true,
                        })
                    }
                })
                .collect()
        };
        pgaaf_foundation::DiscoveredOperation {
            contract_id: format!("{schema}.{proc}"),
            schema: schema.to_string(),
            proc: proc.to_string(),
            primitive: primitive.to_string(),
            summary: format!("{schema} {proc}"),
            args: args.to_string(),
            arg_specs,
            returns: "jsonb".to_string(),
            idempotent: primitive == "command",
            read_only: primitive == "query",
            is_resource: false,
            resource_key_columns: vec![],
            is_task: false,
            mcp_tier: "core".to_string(),
        }
    }

    fn sample_envelope(ops: Vec<pgaaf_foundation::DiscoveredOperation>) -> pgaaf_foundation::DiscoveryEnvelope {
        pgaaf_foundation::DiscoveryEnvelope {
            schema_version: "3.3".to_string(),
            surface: "tui".to_string(),
            policy_epoch: 7,
            operations: ops,
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
            error_catalog: vec![],
        }
    }

    #[test]
    fn generic_app_view_capability_gates_command_hint_at_60x20() {
        let viewer_env = sample_envelope(vec![
            sample_op("desk", "list_work_items", "query", ""),
            sample_op("catalog", "list_items", "query", ""),
        ]);
        let payload = serde_json::json!([{"sku": "CAT-1", "stock": 5}]);
        let mut view = GenericAppView::from_json_array("catalog", "catalog.list_items", &payload);
        view.apply_envelope(&viewer_env);

        let mut state = TuiState::new("3.2", 7);
        state.active_schema = "catalog".to_string();
        state.envelope = viewer_env.clone();

        let mut terminal = Terminal::new(TestBackend::new(60, 20)).expect("test terminal");
        terminal
            .draw(|frame| render_generic_app(frame, &state, &mut view))
            .expect("draw viewer generic view");
        let rendered_viewer = buffer_text(&terminal);
        assert!(
            !rendered_viewer.contains("[c] command"),
            "viewer view must omit `[c] command`:\n{rendered_viewer}"
        );
        assert!(
            rendered_viewer.contains("[Tab] switch"),
            "multi-schema viewer view must show `[Tab] switch`:\n{rendered_viewer}"
        );

        // Operator envelope authorizes catalog.create_item
        let operator_env = sample_envelope(vec![
            sample_op("desk", "list_work_items", "query", ""),
            sample_op("catalog", "list_items", "query", ""),
            sample_op("catalog", "create_item", "command", "p_sku text, p_stock integer"),
        ]);
        view.apply_envelope(&operator_env);
        state.envelope = operator_env;

        let mut terminal = Terminal::new(TestBackend::new(60, 20)).expect("test terminal");
        terminal
            .draw(|frame| render_generic_app(frame, &state, &mut view))
            .expect("draw operator generic view");
        let rendered_op = buffer_text(&terminal);
        for token in ["[Tab] switch", "[c] command", "[r] refresh", "[q] quit"] {
            assert!(
                rendered_op.contains(token),
                "expected `{token}` in 60x20 operator buffer:\n{rendered_op}"
            );
        }

        // Desk operator vs desk viewer
        let mut desk_op_state = TuiState::new("3.2", 7);
        desk_op_state.active_schema = "desk".to_string();
        desk_op_state.envelope = sample_envelope(vec![
            sample_op("desk", "list_work_items", "query", ""),
            sample_op("desk", "create_work_item", "command", "p_title text"),
        ]);
        let mut terminal = Terminal::new(TestBackend::new(60, 20)).expect("test terminal");
        terminal
            .draw(|frame| render(frame, &mut desk_op_state))
            .expect("draw desk operator");
        let rendered_desk_op = buffer_text(&terminal);
        assert!(
            rendered_desk_op.contains("[c] command"),
            "desk operator must show `[c] command`:\n{rendered_desk_op}"
        );

        let mut desk_viewer_state = TuiState::new("3.2", 7);
        desk_viewer_state.active_schema = "desk".to_string();
        desk_viewer_state.envelope = viewer_env;
        let mut terminal = Terminal::new(TestBackend::new(60, 20)).expect("test terminal");
        terminal
            .draw(|frame| render(frame, &mut desk_viewer_state))
            .expect("draw desk viewer");
        let rendered_desk_viewer = buffer_text(&terminal);
        assert!(
            !rendered_desk_viewer.contains("[c] command"),
            "desk viewer must omit `[c] command`:\n{rendered_desk_viewer}"
        );
    }

    #[test]
    fn tui_command_prompt_captures_keys_cancels_on_esc_and_validates_coercion() {
        use crossterm::event::KeyCode;

        let cmd = sample_op(
            "catalog",
            "create_item",
            "command",
            "p_idempotency_key text, p_sku text, p_note text, p_qty integer",
        );
        let mut prompt = CommandPromptState::SelectCommand {
            commands: vec![cmd],
            selected: 0,
            error: None,
        };

        let catalog = pgaaf_foundation::TypeCatalog::default();
        // Enter transitions SelectCommand -> InputArgs for p_sku
        assert_eq!(prompt.handle_key(KeyCode::Enter, &catalog), PromptAction::Continue);
        // 'q' and 'r' append to input instead of quitting or refreshing
        assert_eq!(prompt.handle_key(KeyCode::Char('q'), &catalog), PromptAction::Continue);
        assert_eq!(prompt.handle_key(KeyCode::Char('r'), &catalog), PromptAction::Continue);
        match &prompt {
            CommandPromptState::InputArgs { input, .. } => assert_eq!(input, "qr"),
            other => panic!("expected InputArgs, got {other:?}"),
        }

        // Advance to p_note
        assert_eq!(prompt.handle_key(KeyCode::Enter, &catalog), PromptAction::Continue);
        // Empty Enter omits `note` from the payload map and advances to p_qty
        assert_eq!(prompt.handle_key(KeyCode::Enter, &catalog), PromptAction::Continue);

        // Invalid integer "abc" sets error and stays in InputArgs
        for ch in ['a', 'b', 'c'] {
            assert_eq!(prompt.handle_key(KeyCode::Char(ch), &catalog), PromptAction::Continue);
        }
        assert_eq!(prompt.handle_key(KeyCode::Enter, &catalog), PromptAction::Continue);
        match &prompt {
            CommandPromptState::InputArgs {
                arg_index, error, ..
            } => {
                assert_eq!(*arg_index, 2);
                assert!(error.is_some(), "expected coercion error for non-integer");
            }
            other => panic!("expected InputArgs, got {other:?}"),
        }

        // Clear "abc" via Backspace, type "42", and submit
        for _ in 0..3 {
            assert_eq!(prompt.handle_key(KeyCode::Backspace, &catalog), PromptAction::Continue);
        }
        for ch in ['4', '2'] {
            assert_eq!(prompt.handle_key(KeyCode::Char(ch), &catalog), PromptAction::Continue);
        }
        assert_eq!(
            prompt.handle_key(KeyCode::Enter, &catalog),
            PromptAction::Submit {
                contract_id: "catalog.create_item".to_string(),
                payload: serde_json::json!({
                    "sku": "qr",
                    "qty": 42
                }),
            }
        );

        // Esc cancels without quitting
        assert_eq!(prompt.handle_key(KeyCode::Esc, &catalog), PromptAction::Cancel);
    }

    #[test]
    fn generic_app_view_renders_wide_schema_and_keeps_footer_tokens_at_60x20() {
        let env = sample_envelope(vec![
            sample_op("desk", "list_work_items", "query", ""),
            sample_op("catalog", "list_items", "query", ""),
            sample_op("catalog", "create_item", "command", "p_sku text"),
        ]);
        let payload = serde_json::json!([
            {
                "col_a": "alpha-long-value",
                "col_b": "bravo-long-value",
                "col_c": "charlie",
                "col_d": 1001,
                "col_e": true,
                "col_f": "foxtrot",
                "col_g": "golf",
                "col_h": "hotel"
            },
            {
                "col_a": "a2",
                "col_b": "b2",
                "col_c": "c2",
                "col_d": 2002,
                "col_e": false,
                "col_f": "f2",
                "col_g": "g2",
                "col_h": "h2"
            }
        ]);
        let mut view = GenericAppView::from_json_array("catalog", "catalog.list_items", &payload);
        assert_eq!(view.headers.len(), 8);
        assert_eq!(view.rows.len(), 2);
        view.apply_envelope(&env);

        let mut state = TuiState::new("3.2", 7);
        state.active_schema = "catalog".to_string();
        state.envelope = env;

        let mut terminal = Terminal::new(TestBackend::new(60, 20)).expect("test terminal");
        terminal
            .draw(|frame| render_generic_app(frame, &state, &mut view))
            .expect("draw wide 8-column generic view");
        let rendered = buffer_text(&terminal);
        for token in ["[Tab] switch", "[c] command"] {
            assert!(
                rendered.contains(token),
                "expected footer token `{token}` in 60x20 wide buffer:\n{rendered}"
            );
        }
    }

    #[test]
    fn tui_skips_cross_schema_sse_delta() {
        let desk_delta = serde_json::json!({
            "events": [{"contract_id": "desk.work_item_created"}]
        });
        let catalog_delta = serde_json::json!({
            "events": [{"contract_id": "catalog.item_created"}]
        });
        assert_eq!(
            sse_refresh_decision(&desk_delta, "catalog"),
            SseRefreshDecision::Skip
        );
        assert_eq!(
            sse_refresh_decision(&catalog_delta, "catalog"),
            SseRefreshDecision::Refresh
        );
    }

    #[test]
    fn next_schema_cycles_forward_and_reverse() {
        let pair = vec!["a".to_string(), "b".to_string()];
        assert_eq!(next_schema(&pair, "a", false).as_deref(), Some("b"));
        assert_eq!(next_schema(&pair, "b", true).as_deref(), Some("a"));
        assert_eq!(next_schema(&pair, "b", false).as_deref(), Some("a"));
        assert_eq!(next_schema(&pair, "a", true).as_deref(), Some("b"));

        let single = vec!["a".to_string()];
        assert_eq!(next_schema(&single, "a", false), None);
        assert_eq!(next_schema(&single, "a", true), None);
        assert_eq!(next_schema(&pair, "missing", false), None);
    }

    #[test]
    fn tui_open_command_prompt_is_a_no_op_without_authorized_commands() {
        let mut state = TuiState::new("3.2", 7);
        state.active_schema = "catalog".to_string();
        state.envelope = sample_envelope(vec![sample_op("catalog", "list_items", "query", "")]);

        assert!(!state.open_command_prompt());
        assert_eq!(state.command_prompt, None);

        state.envelope = sample_envelope(vec![
            sample_op("catalog", "list_items", "query", ""),
            sample_op("catalog", "create_item", "command", "p_sku text"),
        ]);
        assert!(state.open_command_prompt());
        assert!(matches!(
            state.command_prompt,
            Some(CommandPromptState::SelectCommand { selected: 0, .. })
        ));
    }

    #[test]
    fn generic_app_view_renders_open_prompt_at_60x20() {
        let env = sample_envelope(vec![
            sample_op("desk", "list_work_items", "query", ""),
            sample_op("catalog", "list_items", "query", ""),
            sample_op("catalog", "cmd_alpha", "command", ""),
            sample_op("catalog", "cmd_bravo", "command", ""),
            sample_op("catalog", "cmd_charlie", "command", ""),
            sample_op("catalog", "cmd_delta", "command", ""),
        ]);
        let payload = serde_json::json!([{"sku": "CAT-1", "stock": 10}]);
        let mut view = GenericAppView::from_json_array("catalog", "catalog.list_items", &payload);
        view.apply_envelope(&env);

        let mut state = TuiState::new("3.2", 7);
        state.active_schema = "catalog".to_string();
        state.envelope = env;
        let commands = state.authorized_commands("catalog");
        assert_eq!(commands.len(), 4);
        state.command_prompt = Some(CommandPromptState::SelectCommand {
            commands,
            selected: 3,
            error: None,
        });

        let mut terminal = Terminal::new(TestBackend::new(60, 20)).expect("test terminal");
        terminal
            .draw(|frame| render_generic_app(frame, &state, &mut view))
            .expect("draw open command prompt at 60x20");
        let rendered = buffer_text(&terminal);

        for cid in [
            "catalog.cmd_alpha",
            "catalog.cmd_bravo",
            "catalog.cmd_charlie",
            "catalog.cmd_delta",
        ] {
            assert!(
                rendered.contains(cid),
                "expected `{cid}` in open prompt buffer:\n{rendered}"
            );
        }
        assert!(
            rendered.contains("> catalog.cmd_delta"),
            "expected `> ` selection marker on fourth row:\n{rendered}"
        );
        for token in ["[Tab] switch", "[c] command", "[r] refresh", "[q] quit"] {
            assert!(
                rendered.contains(token),
                "expected footer token `{token}` with open prompt:\n{rendered}"
            );
        }
    }

    #[test]
    fn conflict_modal_renders_at_60x20_and_supports_reapply_reload_and_fallback() {
        use crossterm::event::KeyCode;

        let conflict = ConflictContext {
            entity_key: "desk.work_item:0193f000-0000-7000-8000-000000000001".to_string(),
            expected_ledger_seq: 2,
            actual_ledger_seq: 4,
            server_head: Some(serde_json::json!({
                "status": "assigned",
                "assignee": "bob",
                "ledger_seq": 4
            })),
        };
        let payload = serde_json::json!({
            "work_item_id": "0193f000-0000-7000-8000-000000000001",
            "assignee": "alice",
            "expected_ledger_seq": 2
        });

        let mut state = TuiState::new("3.3", 7);
        state.sse_status = SseStatus::Connected;
        state.open_conflict_modal(
            "desk.assign_work_item",
            payload.clone(),
            conflict.clone(),
            "Precondition conflict: expected ledger_seq 2, found 4",
        );

        let modal = state.conflict_modal.as_ref().expect("modal open");
        assert!(modal.can_reapply());
        assert_eq!(
            modal.handle_key(KeyCode::Char('a')),
            ConflictAction::Reapply {
                contract_id: "desk.assign_work_item".to_string(),
                payload: serde_json::json!({
                    "work_item_id": "0193f000-0000-7000-8000-000000000001",
                    "assignee": "alice",
                    "expected_ledger_seq": 4
                }),
            }
        );
        assert_eq!(modal.handle_key(KeyCode::Char('r')), ConflictAction::Reload);
        assert_eq!(modal.handle_key(KeyCode::Esc), ConflictAction::Cancel);

        let mut terminal = Terminal::new(TestBackend::new(60, 20)).expect("test terminal");
        terminal
            .draw(|frame| render(frame, &mut state))
            .expect("draw conflict modal at 60x20");
        let rendered = buffer_text(&terminal);
        let normalized: String = rendered.split_whitespace().collect::<Vec<_>>().join(" ");
        for expected in [
            "Precondition Conflict (409)",
            "expected 2 vs actual 4",
            "[r] Reload",
            "[a] Reapply",
            "[Esc] Cancel",
        ] {
            assert!(
                normalized.contains(expected),
                "expected `{expected}` in 60x20 conflict modal:\n{rendered}"
            );
        }

        // Reload-only fallback when server_head is None
        let fallback_conflict = ConflictContext {
            entity_key: "desk.work_item:0193f000-0000-7000-8000-000000000002".to_string(),
            expected_ledger_seq: 1,
            actual_ledger_seq: 3,
            server_head: None,
        };
        state.open_conflict_modal(
            "desk.assign_work_item",
            payload,
            fallback_conflict,
            "Head lookup unavailable",
        );
        let modal = state.conflict_modal.as_ref().expect("fallback modal");
        assert!(!modal.can_reapply());
        assert_eq!(modal.reapply_payload(), None);
        assert_eq!(
            modal.handle_key(KeyCode::Char('a')),
            ConflictAction::Continue
        );
        assert_eq!(modal.handle_key(KeyCode::Char('r')), ConflictAction::Reload);

        terminal
            .draw(|frame| render(frame, &mut state))
            .expect("draw reload-only conflict modal at 60x20");
        let fallback_rendered = buffer_text(&terminal);
        let fallback_norm: String = fallback_rendered
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            fallback_norm.contains("Reload-only"),
            "expected Reload-only banner:\n{fallback_rendered}"
        );
        assert!(
            !fallback_norm.contains("[a] Reapply"),
            "Reload-only modal must hide `[a] Reapply`:\n{fallback_rendered}"
        );
    }

    #[test]
    fn tui_409_disambiguation_never_revokes_on_precondition_conflict() {
        let mut state = TuiState::new("3.3", 5);
        state.sse_status = SseStatus::Connected;

        let conflict_err = HttpError {
            status: 409,
            problem_type: "urn:pgaaf:error:precondition-conflict".to_string(),
            title: "Precondition Conflict".to_string(),
            detail: "expected 1, found 2".to_string(),
            retryable: true,
            retry_after_secs: None,
            conflict: Some(ConflictContext {
                entity_key: "desk.work_item:wi-1".to_string(),
                expected_ledger_seq: 1,
                actual_ledger_seq: 2,
                server_head: None,
            }),
        };
        let payload = serde_json::json!({ "expected_ledger_seq": 1 });
        apply_tui_http_error(
            &mut state,
            &conflict_err,
            Some(("desk.assign_work_item", &payload)),
        );
        assert_ne!(state.sse_status, SseStatus::Revoked);
        assert!(state.revoked_notice.is_none());
        assert!(state.conflict_modal.is_some());

        let stale_err = HttpError {
            status: 409,
            problem_type: "urn:pgaaf:error:policy-epoch-stale".to_string(),
            title: "Policy Epoch Stale".to_string(),
            detail: "re-discover".to_string(),
            retryable: false,
            retry_after_secs: None,
            conflict: None,
        };
        apply_tui_http_error(&mut state, &stale_err, None);
        assert_eq!(state.sse_status, SseStatus::Revoked);
        assert!(state.revoked_notice.is_some());
        assert!(state.conflict_modal.is_none());
    }

    #[test]
    fn tui_persists_last_event_id_across_delta_and_resync() {
        let mut state = TuiState::new("3.3", 5);
        let delta = SseMessage::Delta {
            event_type: "delta".to_string(),
            payload: serde_json::json!({}),
            causal_token: Some(pgaaf_foundation::CausalToken {
                timeline_id: 1,
                lsn: pgaaf_foundation::PgLsn::parse("0/1000").unwrap(),
            }),
            event_id: Some("1:0/1000:42".to_string()),
        };
        assert!(!apply_sse_state_update(&mut state, &delta));
        // Delta cursor is committed only after sync_after_sse_delta succeeds; causal_token advances immediately.
        assert_eq!(state.last_event_id, None);
        assert_eq!(state.causal_token.map(|t| t.timeline_id), Some(1));
        assert_eq!(state.sse_status, SseStatus::Connected);
        state.last_event_id = Some("1:0/1000:42".to_string());

        let resync = SseMessage::Resync {
            reason: "tli_mismatch".to_string(),
            server_tli: Some(2),
            latest_cursor: Some("2:0/2000:45".to_string()),
        };
        assert!(apply_sse_state_update(&mut state, &resync));
        // Cursor is committed only after refresh succeeds, but causal_token advances immediately.
        assert_eq!(state.last_event_id.as_deref(), Some("1:0/1000:42"));
        assert_eq!(state.causal_token.map(|t| t.timeline_id), Some(2));
        assert_eq!(state.sse_status, SseStatus::Reconnecting);

        // Cursorless broadcast_lag resync does not tear down the live stream.
        let clear_resync = SseMessage::Resync {
            reason: "broadcast_lag".to_string(),
            server_tli: None,
            latest_cursor: None,
        };
        assert!(!apply_sse_state_update(&mut state, &clear_resync));
        assert_eq!(state.last_event_id.as_deref(), Some("1:0/1000:42"));
    }
}
