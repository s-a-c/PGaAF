# `pgaaf-decision-atelier` (`crates/decisions/atelier`)

## Overview
Crate root for `pgaaf-decision-atelier`. Holds pure Atelier decision logic for projects, revisions, and release windows.
`[Cargo.toml:dependencies]` lists `pgaaf-core-axioms`, `regex`, `serde`, and `serde_json`. `[clippy.toml:disallowed-types]` and `[clippy.toml:disallowed-methods]` enforce Axiom A4 purity.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Pure `PureDecide` commands (`CreateProject`, `UpdateProjectStatus`, `RegisterRevision`, `PublishRelease`), Forma-generated `atelier` types, precondition checks, and outbox intents.
