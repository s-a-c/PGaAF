# Decisions (`crates/decisions`)

## Overview
Container directory grouping pure domain decision crates that implement `pgaaf-core-axioms::PureDecide` under Axiom A4 purity lints.

## Subdirectories & Boundaries
- `ledgerdesk`: [./ledgerdesk/README.md](./ledgerdesk/README.md) - `pgaaf-decision-ledgerdesk` crate implementing pure `CreateWorkItem` and `AssignWorkItem` decision logic with Axiom A4 `clippy.toml` static bans.
