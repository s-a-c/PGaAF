# strata (`crates/strata`)

## Overview
Rust library crate (`pgaaf-strata`) providing `deadpool-postgres` clean pool-recycling configuration and safe PostgreSQL `WAIT FOR LSN` and `application_name` formatting helpers built on `pgaaf-core-axioms`.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Pool recycling, manager, and sizing helpers (`clean_recycling_method`, `clean_manager_config`, `clean_pool_config`) and PostgreSQL statement/identifier formatters (`format_wait_for_lsn`, `format_application_name`).
