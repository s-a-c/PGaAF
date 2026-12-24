# Atelier Decision Core (`pgaaf-decision-atelier/src`)

## Overview
Pure decision library for Atelier model projects, revisions, and release windows. Implements `pgaaf_core_axioms::PureDecide` against Forma-generated `atelier` types.

## Interface
- `generated`: [./generated/README.md](./generated/README.md) - Re-exported Forma-generated `atelier` schema module (`[lib.rs:generated]`).
- `[lib.rs:AtelierError]` - Domain error enum with `EmptyManifestToml`, `EmptyModelsToml`, and `PreconditionMismatch { expected, actual }`. Implements `Display` and `std::error::Error`.
- `[lib.rs:CreateProject]` and `[lib.rs:CreateProjectSlice]` - Implements `PureDecide`. Emits `ModelProjectFact` (`ledger_seq = 1`, `event_type = "model_project.create_project"`) and `StrictFifo` intent `atelier.project.created`.
- `[lib.rs:UpdateProjectStatus]` - Implements `PureDecide` over `ModelProjectSlice` and `UpdateProjectStatusCommand`. Emits `ModelProjectFact` (`event_type = "model_project.update_project_status"`), `PreconditionProof`, and `StrictFifo` intent `atelier.project.updated`.
- `[lib.rs:RegisterRevision]`, `[lib.rs:RegisterRevisionSlice]`, and `[lib.rs:ModelRevisionFact]` - Implements `PureDecide`. Emits `ModelRevisionFact` and `StrictFifo` intent `atelier.revision.registered`.
- `[lib.rs:PublishRelease]`, `[lib.rs:PublishReleaseSlice]`, and `[lib.rs:ReleaseWindowFact]` - Implements `PureDecide`. Emits `ReleaseWindowFact` and `StrictFifo` intent `atelier.release.published`.

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` forbids unsafe Rust crate-wide.
- Axiom A4 purity: `[../clippy.toml:disallowed-types]` bans `std::fs::File`, `std::net::{TcpStream, UdpSocket}`, `std::process::Command`, and `std::time::SystemTime`.
- `[../clippy.toml:disallowed-methods]` bans `std::env::{var, vars}` and `std::fs::{read, write}`. All timestamps come from `DecisionContext::logical_clock_ms`.
- `[lib.rs:UpdateProjectStatus::decide]` requires `slice.ledger_seq == cmd.expected_ledger_seq` or returns `AtelierError::PreconditionMismatch`. It increments `ledger_seq` by 1 and emits a matching `PreconditionProof`.
- `[lib.rs:RegisterRevision::decide]` rejects whitespace-only `manifest_toml` (`EmptyManifestToml`) and `models_toml` (`EmptyModelsToml`).
- `[lib.rs:CreateProject::decide]`, `[lib.rs:RegisterRevision::decide]`, and `[lib.rs:PublishRelease::decide]` forward `slice.proofs` without validating preconditions in memory.
- All emitted `OutboxIntent` values use `OutboxOrdering::StrictFifo`.
- Aggregate keys use `atelier.model_project:<id>`, `atelier.model_revision:<id>`, and `atelier.release_window:<project_id>` (`[lib.rs:CreateProject::decide]`, `[lib.rs:UpdateProjectStatus::decide]`, `[lib.rs:RegisterRevision::decide]`, `[lib.rs:PublishRelease::decide]`).

## Side Effects
- All `PureDecide::decide` methods are pure in-memory transforms with no I/O, network, or clock access.
- Generated domain regexes compile once into process-local `OnceLock` statics in [./generated/README.md](./generated/README.md).

## Verification
- Run: `cargo test -p pgaaf-decision-atelier`
- Workspace tests: `cargo test`
- Fast static checks: `./scripts/local-ci.sh --fast`
