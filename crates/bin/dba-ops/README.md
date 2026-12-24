# `pgaaf-bin-dba-ops` (`crates/bin/dba-ops`)

## Overview
Crate root for `pgaaf-bin-dba-ops`, the PostgreSQL 19 operator Composition Binary built on `pgaaf-core-axioms`, `pgaaf-forma`, and `pgaaf-strata` [`Cargo.toml`].
Defines two identical binary targets: `dba-ops` (`default-run`) and `pgaaf-bin-dba-ops`.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Library and CLI for migrations, Atelier deployments, expand-contract upgrades, Direct Operator Introspection, partition rollover, PITR Verification Drills, `REPACK (CONCURRENTLY)`, tenant offboarding, and KekRing rotation.
