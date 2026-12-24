# LedgerDesk Decision Core (`pgaaf-decision-ledgerdesk/src`)

## Overview
Pure decision library for LedgerDesk work items and resource reservations. Implements `pgaaf_core_axioms::PureDecide` against Forma-generated `desk` types.

## Interface
- `generated`: [./generated/README.md](./generated/README.md) - Re-exported Forma-generated `desk` schema module (`[lib.rs:generated]`).
- `[lib.rs:LedgerDeskError]` - Domain error enum with `EmptyHolder` and `PreconditionMismatch { expected, actual }`. Implements `Display` and `std::error::Error`.
- `[lib.rs:CreateWorkItem]` and `[lib.rs:CreateWorkItemSlice]` - Implements `PureDecide`. Emits `WorkItemFact` (`ledger_seq = 1`, `event_type = "work_item.created"`) and intent `ledgerdesk.work_item.created`.
- `[lib.rs:AssignWorkItem]` - Implements `PureDecide` over `WorkItemSlice`. Emits `WorkItemFact` (`event_type = "work_item.assigned"`), `PreconditionProof`, and intent `ledgerdesk.work_item.assigned`.
- `[lib.rs:UnassignWorkItem]` - Implements `PureDecide` over `WorkItemSlice`. Emits `WorkItemFact` (`event_type = "work_item.unassign_work_item"`), `PreconditionProof`, and intent `ledgerdesk.work_item.unassigned`.
- `[lib.rs:ReserveSlot]`, `[lib.rs:ReserveSlotSlice]`, and `[lib.rs:ReservationFact]` - Implements `PureDecide`. Emits `ReservationFact` and intent `ledgerdesk.resource_reservation.reserved`.

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` forbids unsafe Rust crate-wide.
- Axiom A4 purity: `[../clippy.toml:disallowed-types]` bans `std::fs::File`, `std::net::{TcpStream, UdpSocket}`, `std::process::Command`, and `std::time::SystemTime`.
- `[../clippy.toml:disallowed-methods]` bans `std::env::{var, vars}` and `std::fs::{read, write}`. All timestamps come from `DecisionContext::logical_clock_ms`.
- `[lib.rs:AssignWorkItem::decide]` and `[lib.rs:UnassignWorkItem::decide]` require `slice.ledger_seq == cmd.expected_ledger_seq`, increment `ledger_seq` by 1, and emit a `PreconditionProof`.
- `[lib.rs:ReserveSlot::decide]` trims `cmd.holder` and rejects empty strings with `LedgerDeskError::EmptyHolder`.
- `[lib.rs:CreateWorkItem::decide]` and `[lib.rs:ReserveSlot::decide]` forward `slice.proofs` without checking them.
- All emitted `OutboxIntent` values use `OutboxOrdering::StrictFifo`.
- Aggregate keys use `desk.work_item:<id>` and `desk.resource_reservation:<resource_id>`.

## Side Effects
- None

## Verification
- Run: `cargo test -p pgaaf-decision-ledgerdesk`
- Workspace tests: `cargo test`
- Fast static checks: `./scripts/local-ci.sh --fast`
