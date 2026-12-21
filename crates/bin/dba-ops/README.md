# `pgaaf-bin-dba-ops` (`crates/bin/dba-ops`)

## Overview
Crate root for `pgaaf-bin-dba-ops`, the PostgreSQL 19 migration, Atelier deployment, diff-driven expand/contract schema upgrade, rollback, and rollback-verification (`migrate upgrade|rollback|verify-upgrade`), schema-type-epoch synchronization, backfill, `REPACK (CONCURRENTLY)`, dead-letter outbox recovery, and idempotency partition provisioning binary.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - DBA operations CLI implementation (`main.rs`, `upgrade.rs`) built on `pgaaf-forma`, `pgaaf-strata`, and `pgaaf-core-axioms`.
