# B3ZL Decision Core (`pgaaf-decision-b3zl/src`)

## Overview
Pure decision library for B3ZL beads, lattice dependency links, warp schedule windows, and temporal warp links implementing `pgaaf_core_axioms::PureDecide` against the Forma-generated `b3zl` schema types.

## Interface
- `generated`: [./generated/README.md](./generated/README.md) — Forma-generated `b3zl` enums, domain types, slices, facts, and command structs (`pub mod generated`).
- `B3zlError` (`lib.rs`) — Domain decision error enum: `PreconditionMismatch { expected, actual }`, `SelfLink { bead_id }`, `DuplicateLink { source_bead_id, target_bead_id, relation }`, `CycleDetected { source_bead_id, target_bead_id, relation }`.
- `CreateBead` + `CreateBeadSlice` (`lib.rs`) — `impl PureDecide` emitting `BeadFact` (`ledger_seq = 1`, `event_type = "bead.created"`, initial state `"open"`) and `StrictFifo` outbox intent `b3zl.bead.created`.
- `TransitionBead` (`lib.rs`) — `impl PureDecide` over `BeadSlice` and `TransitionBeadCommand`, emitting `BeadFact` (`event_type = "bead.transitioned"`), `PreconditionProof`, and `StrictFifo` outbox intent `b3zl.bead.transitioned`.
- `ClearBeadOwner` (`lib.rs`) — `impl PureDecide` over `BeadSlice` and `ClearBeadOwnerCommand`, emitting `BeadFact` (`event_type = "bead.clear_bead_owner"`), `PreconditionProof`, and `StrictFifo` outbox intent `b3zl.bead.owner_cleared`.
- `LinkBeads` + `LinkBeadsSlice` + `LatticeLinkFact` (`lib.rs`) — `impl PureDecide` validating graph constraints and emitting `LatticeLinkFact` and `StrictFifo` outbox intent `b3zl.beads.linked`.
- `ScheduleWarp` + `ScheduleWarpSlice` + `WarpWindowFact` (`lib.rs`) — `impl PureDecide` emitting `WarpWindowFact` and `StrictFifo` outbox intent `b3zl.warp.scheduled`.
- `ScheduleWarpLink` + `ScheduleWarpLinkSlice` + `WarpLinkFact` (`lib.rs`) — `impl PureDecide` rejecting self-links and emitting `WarpLinkFact` and `StrictFifo` outbox intent `b3zl.warp_link.scheduled`.

## Invariants
- `#![forbid(unsafe_code)]` is enforced crate-wide (`lib.rs`).
- Axiom A4 purity: `clippy.toml` statically bans `std::fs::File`, `std::net::{TcpStream, UdpSocket}`, `std::process::Command`, `std::time::SystemTime`, `std::env::{var, vars}`, and `std::fs::{read, write}`; timestamps are sourced strictly from `DecisionContext::logical_clock_ms`.
- `TransitionBead::decide` and `ClearBeadOwner::decide` require `slice.ledger_seq == cmd.expected_ledger_seq` (otherwise `B3zlError::PreconditionMismatch`), advance `ledger_seq` by 1, and emit a matching `PreconditionProof`.
- `LinkBeads::decide` forbids self-links (`SelfLink`), exact duplicate `(source, target, relation)` edges (`DuplicateLink`), and directed cycles across acyclic relations (`DependsOn`, `Blocks`, `Refines`) checked via BFS reachability (`CycleDetected`); `RelatesTo` is exempt from cycle checks.
- `ScheduleWarpLink::decide` forbids self-links (`SelfLink`).
- All emitted `OutboxIntent` records use `OutboxOrdering::StrictFifo`.

## Side Effects
- None; all `PureDecide::decide` implementations are deterministic, pure in-memory computations with no I/O, network, or ambient clock access.

## Verification
- Run: `cargo test -p pgaaf-decision-b3zl`
