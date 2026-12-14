# LedgerDesk Decision Core (`pgaaf-decision-ledgerdesk/src`)

## Overview
Pure decision library for LedgerDesk work-item commands. Implements `PureDecide` for creating (`desk.create_work_item`) and assigning (`desk.assign_work_item`) work items, validating trimmed string inputs, sorting precondition proofs, and returning deterministic `DecisionOutput` payloads with outbox intents under Axiom A4 purity lints.

## Interface
- `[lib.rs:LedgerDeskError]` `pub enum LedgerDeskError { EmptyTitle, TitleTooLong, EmptyAssignee }` (derives `Debug`, `Clone`, `PartialEq`, `Eq`).
- `[lib.rs:CreateWorkItemInput]` `pub struct CreateWorkItemInput { pub title: String, pub priority: i16, pub proofs: Vec<PreconditionProof> }` (derives `Debug`, `Clone`, `PartialEq`, `Eq`).
- `[lib.rs:CreateWorkItem]` `pub struct CreateWorkItem`.
- `[lib.rs:CreateWorkItem::decide]` `impl PureDecide<CreateWorkItemInput, LedgerDeskError> for CreateWorkItem { fn decide(ctx: &DecisionContext, input: &CreateWorkItemInput) -> Result<DecisionOutput, LedgerDeskError> }`.
- `[lib.rs:AssignWorkItemInput]` `pub struct AssignWorkItemInput { pub work_item_id: String, pub assignee: String, pub expected_version: i64 }` (derives `Debug`, `Clone`, `PartialEq`, `Eq`).
- `[lib.rs:AssignWorkItem]` `pub struct AssignWorkItem`.
- `[lib.rs:AssignWorkItem::decide]` `impl PureDecide<AssignWorkItemInput, LedgerDeskError> for AssignWorkItem { fn decide(ctx: &DecisionContext, input: &AssignWorkItemInput) -> Result<DecisionOutput, LedgerDeskError> }`.

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` Unsafe Rust code is forbidden crate-wide.
- `[lib.rs:CreateWorkItem::decide]` `input.title.trim()` must be non-empty (`LedgerDeskError::EmptyTitle`) and have byte length `<= 200` (`LedgerDeskError::TitleTooLong`).
- `[lib.rs:CreateWorkItem::decide]` Clones and sorts `input.proofs` via `proofs.sort()`, and emits command `"desk.create_work_item"` with trimmed `title`, `ctx.tenant_id.0`, `input.priority`, and outbox intent topic `"ledgerdesk.work_item.created"` including `actor: ctx.principal_id.0`.
- `[lib.rs:AssignWorkItem::decide]` `input.assignee.trim()` must be non-empty (`LedgerDeskError::EmptyAssignee`).
- `[lib.rs:AssignWorkItem::decide]` Emits a sorted `PreconditionProof` for entity `"desk.work_item"`, key `input.work_item_id`, and `expected_version: input.expected_version`, with command `"desk.assign_work_item"` and outbox intent topic `"ledgerdesk.work_item.assigned"`.
- `[clippy.toml:disallowed-types]` Axiom A4 static ban forbids `std::fs::File`, `std::net::TcpStream`, `std::net::UdpSocket`, `std::process::Command`, and `std::time::SystemTime`.
- `[clippy.toml:disallowed-methods]` Axiom A4 static ban forbids `std::env::var`, `std::env::vars`, `std::fs::read`, and `std::fs::write`.
- `[Cargo.toml:dependencies]` Depends only on `pgaaf-core-axioms` (`path = "../../core-axioms"`) and `serde_json` (`"1"`), inheriting workspace `version`, `edition`, and `license`.

## Side Effects
- None

## Verification
- Run: `cargo test -p pgaaf-decision-ledgerdesk`
