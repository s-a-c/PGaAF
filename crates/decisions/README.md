# Decisions (`crates/decisions`)

## Overview
Groups pure domain decision crates implementing `pgaaf_core_axioms::PureDecide` over Forma-generated schema types.
Each crate configures `clippy.toml` to ban filesystem, network, process, environment, and wall-clock APIs under Axiom A4.

## Subdirectories & Boundaries
- `atelier`: [./atelier/README.md](./atelier/README.md) - `pgaaf-decision-atelier` pure commands for the `atelier` schema (`CreateProject`, `UpdateProjectStatus`, `RegisterRevision`, `PublishRelease`).
- `b3zl`: [./b3zl/README.md](./b3zl/README.md) - `pgaaf-decision-b3zl` pure commands for the `b3zl` schema (`CreateBead`, `TransitionBead`, `ClearBeadOwner`, `LinkBeads`, `ScheduleWarp`, `ScheduleWarpLink`).
- `ledgerdesk`: [./ledgerdesk/README.md](./ledgerdesk/README.md) - `pgaaf-decision-ledgerdesk` pure commands for the `desk` schema (`CreateWorkItem`, `AssignWorkItem`, `UnassignWorkItem`, `ReserveSlot`).
