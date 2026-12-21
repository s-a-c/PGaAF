# `pgaaf-decision-atelier` (`crates/decisions/atelier`)

## Overview
Crate root for `pgaaf-decision-atelier`, housing the pure Atelier model-project, revision, and release-window decision logic, its Cargo manifest (`Cargo.toml`, depending on `pgaaf-core-axioms`, `regex`, `serde`, and `serde_json`), and Axiom A4 purity lint rules (`clippy.toml`).

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Pure `PureDecide` implementations (`CreateProject`, `UpdateProjectStatus`, `RegisterRevision`, `PublishRelease`), Forma-generated `atelier` schema types, precondition checks, and outbox intent generation.
