# `pgaaf-decision-ledgerdesk` (`crates/decisions/ledgerdesk`)

## Overview
Crate root for `pgaaf-decision-ledgerdesk`, housing the pure LedgerDesk work-item and resource-slot decision logic, its Cargo manifest (`Cargo.toml`, depending only on `pgaaf-core-axioms`, `serde`, and `serde_json`), and Axiom A4 purity lint rules (`clippy.toml` banning filesystem, network, process, environment, and wall-clock APIs).

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Pure `PureDecide` implementations (`CreateWorkItem`, `AssignWorkItem`, `UnassignWorkItem`, `ReserveSlot`), Forma-generated `desk` schema types, precondition proofs, and outbox intent generation.
