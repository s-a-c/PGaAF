# Decisions (`crates/decisions`)

## Overview
Container directory grouping pure domain decision crates that implement `pgaaf-core-axioms::PureDecide` against Forma-generated schema types under Axiom A4 purity lints (`clippy.toml` static bans on filesystem, network, process, environment, and wall-clock APIs).

## Subdirectories & Boundaries
- `atelier`: [./atelier/README.md](./atelier/README.md) - `pgaaf-decision-atelier` crate implementing pure `CreateProject`, `UpdateProjectStatus`, `RegisterRevision`, and `PublishRelease` decision logic for the `atelier` schema.
- `b3zl`: [./b3zl/README.md](./b3zl/README.md) - `pgaaf-decision-b3zl` crate implementing pure `CreateBead`, `TransitionBead`, `ClearBeadOwner`, `LinkBeads`, `ScheduleWarp`, and `ScheduleWarpLink` decision logic for the `b3zl` schema.
- `ledgerdesk`: [./ledgerdesk/README.md](./ledgerdesk/README.md) - `pgaaf-decision-ledgerdesk` crate implementing pure `CreateWorkItem`, `AssignWorkItem`, `UnassignWorkItem`, and `ReserveSlot` decision logic for the `desk` schema.
