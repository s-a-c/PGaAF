# `pgaaf-decision-b3zl` (`crates/decisions/b3zl`)

## Overview
Crate root for `pgaaf-decision-b3zl`, housing the pure B3ZL bead, lattice-link, warp-window, and warp-link decision logic, its Cargo manifest (`Cargo.toml`, depending only on `pgaaf-core-axioms`, `serde`, and `serde_json`), and Axiom A4 purity lint rules (`clippy.toml`).

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Pure `PureDecide` implementations (`CreateBead`, `TransitionBead`, `ClearBeadOwner`, `LinkBeads`, `ScheduleWarp`, `ScheduleWarpLink`), Forma-generated `b3zl` schema types, DAG cycle/duplicate/self-link validation, and outbox intent generation.
