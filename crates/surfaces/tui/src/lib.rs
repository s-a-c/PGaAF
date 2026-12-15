#![forbid(unsafe_code)]

pub mod client;
pub mod ui;

pub use client::{
    CommandCallResult, DEFAULT_SSE_CONTRACT_ID, GatewayClient, RawQueryResult, SmokeReport,
    SseMessage, TuiClient, TuiConfig, WorkItemListResult, run_interactive, run_smoke,
};
pub use ui::{GenericAppView, SseStatus, TuiState, WorkItemRow, render, render_generic_app};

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
}
