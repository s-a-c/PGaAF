# Rex Surface (`crates/surfaces/rex`)

## Overview
Library crate (`pgaaf-surface-rex`) providing Rex terminal surface integration for PGaAF: OSC 7501 status frames, SHA-256 MAC-authenticated OSC 7577 resume frames, deterministic `init.lua` generation, and startup secret environment hygiene.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) — Core Rust modules (`hygiene`, `lua`, `osc`) and `RexError` / surface identity helpers.
- `tests`: Child-process environment hygiene integration test (`hygiene_child_env.rs`).
