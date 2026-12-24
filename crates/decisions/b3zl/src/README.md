# B3ZL Decision Core (`pgaaf-decision-b3zl/src`)

## Overview
Pure decision library for B3ZL beads, lattice links, warp windows, and warp links. Implements `pgaaf_core_axioms::PureDecide` against Forma-generated `b3zl` types.

## Interface
- `generated`: [./generated/README.md](./generated/README.md) - Re-exported Forma-generated `b3zl` schema module (`[lib.rs:generated]`).
- `[lib.rs:B3zlError]` - Domain error enum with `PreconditionMismatch`, `SelfLink`, `DuplicateLink`, and `CycleDetected`. Implements `Display` and `std::error::Error`.
- `[lib.rs:CreateBead]` and `[lib.rs:CreateBeadSlice]` - Implements `PureDecide`. Emits `BeadFact` (`ledger_seq = 1`, `event_type = "bead.created"`, `state = "open"`) and intent `b3zl.bead.created`.
- `[lib.rs:TransitionBead]` - Implements `PureDecide` over `BeadSlice`. Emits `BeadFact` (`event_type = "bead.transitioned"`), `PreconditionProof`, and intent `b3zl.bead.transitioned`.
- `[lib.rs:ClearBeadOwner]` - Implements `PureDecide` over `BeadSlice`. Emits `BeadFact` (`event_type = "bead.clear_bead_owner"`), `PreconditionProof`, and intent `b3zl.bead.owner_cleared`.
- `[lib.rs:LinkBeads]`, `[lib.rs:LinkBeadsSlice]`, and `[lib.rs:LatticeLinkFact]` - Implements `PureDecide`. Validates graph constraints and emits intent `b3zl.beads.linked`.
- `[lib.rs:ScheduleWarp]`, `[lib.rs:ScheduleWarpSlice]`, and `[lib.rs:WarpWindowFact]` - Implements `PureDecide`. Emits `WarpWindowFact` and intent `b3zl.warp.scheduled`.
- `[lib.rs:ScheduleWarpLink]`, `[lib.rs:ScheduleWarpLinkSlice]`, and `[lib.rs:WarpLinkFact]` - Implements `PureDecide`. Rejects self-links and emits intent `b3zl.warp_link.scheduled`.

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` forbids unsafe Rust crate-wide.
- Axiom A4 purity: `[../clippy.toml:disallowed-types]` bans `std::fs::File`, `std::net::{TcpStream, UdpSocket}`, `std::process::Command`, and `std::time::SystemTime`.
- `[../clippy.toml:disallowed-methods]` bans `std::env::{var, vars}` and `std::fs::{read, write}`. All timestamps come from `DecisionContext::logical_clock_ms`.
- `[lib.rs:TransitionBead::decide]` and `[lib.rs:ClearBeadOwner::decide]` require `slice.ledger_seq == cmd.expected_ledger_seq`, increment `ledger_seq` by 1, and emit a `PreconditionProof`.
- `[lib.rs:TransitionBead::decide]` accepts any target `BeadState` without transition-matrix filtering.
- `[lib.rs:LinkBeads::decide]` rejects self-links (`SelfLink`) and duplicate `(source, target, relation)` edges (`DuplicateLink`).
- `[lib.rs:LinkBeads::decide]` runs BFS cycle detection across `[lib.rs:is_acyclic_relation]` (`DependsOn`, `Blocks`, `Refines`) and returns `CycleDetected`. `RelatesTo` skips cycle checks.
- `[lib.rs:ScheduleWarpLink::decide]` rejects self-links (`SelfLink`). It does not check duplicates or cycles.
- `[lib.rs:CreateBead::decide]`, `[lib.rs:LinkBeads::decide]`, `[lib.rs:ScheduleWarp::decide]`, and `[lib.rs:ScheduleWarpLink::decide]` forward `slice.proofs` without checking them.
- All emitted `OutboxIntent` values use `OutboxOrdering::StrictFifo`.
- Aggregate keys use `b3zl.bead:<id>`, `b3zl.lattice_link:<id>`, `b3zl.warp_window:<bead_id>`, and `b3zl.warp_link:<src>:<dst>:<rel>`.

## Side Effects
- None

## Verification
- Run: `cargo test -p pgaaf-decision-b3zl`
- Workspace tests: `cargo test`
- Fast static checks: `./scripts/local-ci.sh --fast`
