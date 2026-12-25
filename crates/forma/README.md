# forma (`crates/forma`)

## Overview
Pure-Rust compiler crate (`pgaaf-forma`) and CLI (`forma`) implementing Milestone M2 (`0508`, `0538`, `0516`, `0526`). Parses canonical TOML models (`forma.toml` + `models/*.toml`) into `FormaIR`, enforces static SQL 3VL / dynamic `EXECUTE` / reverted PG 19 Beta 4 linting via `sqlparser` (`PostgreSqlDialect`, zero C FFI, zero PG driver dependencies), and emits content-addressed `FormaPackage` bundles projecting synchronized PostgreSQL 19.0 DDL, four-phase `NOT NULL` sidecar migrations, and Rust `DecisionSlice` / domain / enum / command modules.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - `pgaaf-forma` library modules (`ir`, `ir_schema`, `ir_validate`, `linter`, `codegen_rust`, `ast_projection`, `compat`, `upgrade`, `package`), SQL codegen (`./src/codegen_sql/README.md`), and the `forma` CLI binary (`./src/bin/README.md`).
