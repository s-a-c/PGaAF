# `pgaaf-bin-dba-ops` (`crates/bin/dba-ops`)

## Overview
Crate root for `pgaaf-bin-dba-ops`, the PostgreSQL 19 migration, Atelier deployment, schema-type-epoch synchronization, backfill, `REPACK (CONCURRENTLY)`, dead-letter outbox recovery, and idempotency partition provisioning binary.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - DBA operations CLI implementation (`main.rs`) built on `pgaaf-forma`, `pgaaf-strata`, and `pgaaf-core-axioms`.
