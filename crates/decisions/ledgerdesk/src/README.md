# LedgerDesk Decision Core (`pgaaf-decision-ledgerdesk/src`)

## Overview
Pure decision library for LedgerDesk work-item lifecycle and resource-slot reservation commands implementing the `pgaaf_core_axioms::PureDecide` contract against Forma-generated `desk` schema structs in `src/generated/mod.rs`.

## Interface
- `generated`: [./generated/README.md](./generated/README.md) — Forma-generated `desk` enum, domain types, slices, facts, and command structs (`pub mod generated`).
- `LedgerDeskError` (`lib.rs`) — `EmptyHolder | PreconditionMismatch { expected, actual }`.
- `CreateWorkItem` + `CreateWorkItemSlice` (`lib.rs`) — `impl PureDecide` (`Slice = CreateWorkItemSlice`, `Command = CreateWorkItemCommand`, `Fact = WorkItemFact`), emitting `event_type = "work_item.created"` (`ledger_seq = 1`) and `StrictFifo` outbox intent `ledgerdesk.work_item.created`.
- `AssignWorkItem` (`lib.rs`) — `impl PureDecide` (`Slice = WorkItemSlice`, `Command = AssignWorkItemCommand`, `Fact = WorkItemFact`), emitting `event_type = "work_item.assigned"`, `PreconditionProof`, and `StrictFifo` outbox intent `ledgerdesk.work_item.assigned`.
- `UnassignWorkItem` (`lib.rs`) — `impl PureDecide` (`Slice = WorkItemSlice`, `Command = UnassignWorkItemCommand`, `Fact = WorkItemFact`), emitting `event_type = "work_item.unassign_work_item"`, `PreconditionProof`, and `StrictFifo` outbox intent `ledgerdesk.work_item.unassigned`.
- `ReserveSlot` + `ReserveSlotSlice` + `ReservationFact` (`lib.rs`) — `impl PureDecide` (`Slice = ReserveSlotSlice`, `Command = ReserveSlotCommand`, `Fact = ReservationFact`), emitting `StrictFifo` outbox intent `ledgerdesk.resource_reservation.reserved`.

## Invariants
- `#![forbid(unsafe_code)]` is enforced crate-wide (`lib.rs`).
- Axiom A4 purity: `clippy.toml` statically bans `std::fs::File`, `std::net::{TcpStream, UdpSocket}`, `std::process::Command`, `std::time::SystemTime`, `std::env::{var, vars}`, and `std::fs::{read, write}`; `Cargo.toml` depends only on `pgaaf-core-axioms`, `serde`, and `serde_json`.
- `AssignWorkItem::decide` and `UnassignWorkItem::decide` require `slice.ledger_seq == cmd.expected_ledger_seq` (otherwise `LedgerDeskError::PreconditionMismatch`), increment `ledger_seq` by 1, and emit a matching `PreconditionProof`.
- `ReserveSlot::decide` trims `cmd.holder` and rejects empty/whitespace-only holders with `LedgerDeskError::EmptyHolder`.
- All emitted `OutboxIntent` records use `OutboxOrdering::StrictFifo`.

## Side Effects
- None; all `PureDecide::decide` implementations are deterministic, pure in-memory computations with no I/O, network, or ambient clock access.

## Verification
- Run: `cargo test -p pgaaf-decision-ledgerdesk`
