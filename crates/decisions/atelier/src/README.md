# Atelier Decision Core (`pgaaf-decision-atelier/src`)

## Overview
Pure decision library for Atelier model projects, model revisions, and release windows implementing `pgaaf_core_axioms::PureDecide` against the Forma-generated `atelier` schema types.

## Interface
- `generated`: [./generated/README.md](./generated/README.md) — Forma-generated `atelier` enums, domain types, slices, facts, and command structs (`pub mod generated`).
- `AtelierError` (`lib.rs`) — Domain decision error enum: `EmptyManifestToml`, `EmptyModelsToml`, `PreconditionMismatch { expected, actual }` (`Display`, `std::error::Error`).
- `CreateProject` + `CreateProjectSlice` (`lib.rs`) — `impl PureDecide` emitting `ModelProjectFact` (`ledger_seq = 1`, `event_type = "model_project.create_project"`) and `StrictFifo` outbox intent `atelier.project.created`.
- `UpdateProjectStatus` (`lib.rs`) — `impl PureDecide` over `ModelProjectSlice` and `UpdateProjectStatusCommand`, emitting `ModelProjectFact` (`event_type = "model_project.update_project_status"`), `PreconditionProof`, and `StrictFifo` outbox intent `atelier.project.updated`.
- `RegisterRevision` + `RegisterRevisionSlice` + `ModelRevisionFact` (`lib.rs`) — `impl PureDecide` emitting `ModelRevisionFact` and `StrictFifo` outbox intent `atelier.revision.registered`.
- `PublishRelease` + `PublishReleaseSlice` + `ReleaseWindowFact` (`lib.rs`) — `impl PureDecide` emitting `ReleaseWindowFact` and `StrictFifo` outbox intent `atelier.release.published`.

## Invariants
- `#![forbid(unsafe_code)]` is enforced crate-wide (`lib.rs`).
- Axiom A4 purity: `clippy.toml` statically bans `std::fs::File`, `std::net::{TcpStream, UdpSocket}`, `std::process::Command`, `std::time::SystemTime`, `std::env::{var, vars}`, and `std::fs::{read, write}`; all timestamps come deterministically from `DecisionContext::logical_clock_ms`.
- `UpdateProjectStatus::decide` requires `slice.ledger_seq == cmd.expected_ledger_seq`, otherwise returns `AtelierError::PreconditionMismatch`, and increments `ledger_seq` by 1 while emitting a matching `PreconditionProof`.
- `RegisterRevision::decide` rejects whitespace-only `manifest_toml` (`EmptyManifestToml`) and `models_toml` (`EmptyModelsToml`).
- All emitted `OutboxIntent` records use `OutboxOrdering::StrictFifo` keyed by `atelier.model_project:<id>`, `atelier.model_revision:<id>`, or `atelier.release_window:<project_id>`.

## Side Effects
- None; all `PureDecide::decide` functions are deterministic, pure in-memory transformations with no I/O, network, or ambient clock access (generated domain regexes initialize process-local `OnceLock` statics in `./generated`).

## Verification
- Run: `cargo test -p pgaaf-decision-atelier`
