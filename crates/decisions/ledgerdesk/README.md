# `pgaaf-decision-ledgerdesk` (`crates/decisions/ledgerdesk`)

## Overview
Crate root for `pgaaf-decision-ledgerdesk`. Holds pure LedgerDesk decision logic for work items and resource slots.
`[Cargo.toml:dependencies]` lists only `pgaaf-core-axioms`, `serde`, and `serde_json`. `[clippy.toml:disallowed-types]` and `[clippy.toml:disallowed-methods]` enforce Axiom A4 purity.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Pure `PureDecide` commands (`CreateWorkItem`, `AssignWorkItem`, `UnassignWorkItem`, `ReserveSlot`), Forma-generated `desk` types, precondition proofs, and outbox intents.
