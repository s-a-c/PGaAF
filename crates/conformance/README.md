# `pgaaf-conformance` (`crates/conformance`)

## Overview
Crate root for `pgaaf-conformance`, the PGaAF Axiom Conformance & Falsification Harness package. Declares zero runtime `[dependencies]` in `Cargo.toml` (scoping harness crates to `[dev-dependencies]`) and exposes PostgreSQL primary/standby DSN environment resolution helpers from `src`.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Zero-dependency library target exporting `PRIMARY_DSN_ENV`, `STANDBY_DSN_ENV`, default local primary/standby DSN constants, and `primary_dsn()` / `standby_dsn()` environment lookup helpers.
