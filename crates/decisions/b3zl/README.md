# `pgaaf-decision-b3zl` (`crates/decisions/b3zl`)

## Overview
Crate root for `pgaaf-decision-b3zl`. Holds pure B3ZL decision logic for beads, lattice links, warp windows, and warp links.
`[Cargo.toml:dependencies]` lists only `pgaaf-core-axioms`, `serde`, and `serde_json`. `[clippy.toml:disallowed-types]` and `[clippy.toml:disallowed-methods]` enforce Axiom A4 purity.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Pure `PureDecide` commands (`CreateBead`, `TransitionBead`, `ClearBeadOwner`, `LinkBeads`, `ScheduleWarp`, `ScheduleWarpLink`), Forma-generated `b3zl` types, graph checks, and outbox intents.
