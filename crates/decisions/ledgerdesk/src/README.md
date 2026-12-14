# LedgerDesk Decision Core (`pgaaf-decision-ledgerdesk/src`)

## Overview
Pure decision library for LedgerDesk work-item commands implementing the `0504` §6.1 associated-type `PureDecide` contract against `Forma`-generated structs in `src/generated/mod.rs` (`FORMA_IR_SHA256`, `WorkItemSlice`, `WorkItemFact`, `CreateWorkItemCommand`, `AssignWorkItemCommand`).

## Interface
- `[generated/mod.rs]` — Committed `Forma`-generated `FORMA_IR_SHA256`, `WorkItemSlice`, `ResourceReservationSlice`, `WorkItemFact`, `CreateWorkItemCommand`, `AssignWorkItemCommand`.
- `[lib.rs:LedgerDeskError]` — `EmptyTitle | TitleTooLong | InvalidPriority | EmptyAssignee | PreconditionMismatch { expected, actual }`.
- `[lib.rs:CreateWorkItem]` — `impl PureDecide` (`Slice = CreateWorkItemSlice`, `Command = CreateWorkItemCommand`, `Fact = WorkItemFact`).
- `[lib.rs:AssignWorkItem]` — `impl PureDecide` (`Slice = WorkItemSlice`, `Command = AssignWorkItemCommand`, `Fact = WorkItemFact`).

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` — Unsafe Rust code is forbidden crate-wide.
- `[clippy.toml]` — Statically bans `std::fs`, `std::net`, `std::process`, `std::env`, and `std::time::SystemTime` (Axiom A4).
- `[Cargo.toml:dependencies]` — Depends only on `pgaaf-core-axioms`, `serde`, and `serde_json` (zero async/I/O/PG/RNG crates).

## Verification
- Run: `cargo clippy -p pgaaf-decision-ledgerdesk --all-targets -- -D warnings`
