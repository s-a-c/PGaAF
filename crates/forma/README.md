# `pgaaf-forma` (`crates/forma`)

## Overview
Pure-Rust compiler crate (`pgaaf-forma`) and CLI (`forma`) implementing Milestone M2 (`0508`, `0515`, `0516`). Parses canonical TOML models (`forma.toml` + `models/*.toml`) into `FormaIR`, enforces static SQL 3VL / dynamic `EXECUTE` / reverted PG 19 Beta 4 linting via `sqlparser` (`PostgreSqlDialect`, zero C FFI), and emits content-addressed `FormaPackage` bundles projecting synchronized PostgreSQL 19.0 DDL, four-phase `NOT NULL` sidecar migrations, and Rust `DecisionSlice` modules.

## Interface
- `[src/ir.rs:FormaIR]` — `load_from_manifest(&Path)`, `validate()`, `canonical_json()`, `ir_sha256(&str)`, and `forma_ir_json_schema()`.
- `[src/linter.rs:lint_sql]` / `[src/linter.rs:lint_check_expr]` — Pure-Rust `sqlparser` AST linter returning `Vec<LintViolation>`.
- `[src/codegen_sql.rs:generate_sql_units]` / `[src/codegen_sql.rs:bundle_core_sql]` — Generates ordered PG 19 SQL (`01_domains.sql`, `02_tables_rls.sql`, `03_routines_metadata.sql`, `04_migrations/*.sql`).
- `[src/codegen_rust.rs:generate_rust_module]` — Generates deterministic Rust `FORMA_IR_SHA256`, `<Entity>Slice`, `<Entity>Fact`, and `<Command>Command` structs.
- `[src/package.rs:FormaPackage]` — `compile_from_manifest(&Path)`, `compile_ir(&FormaIR)`, `write_outputs(...)`, `check_drift(...)`.
- `[src/bin/forma.rs:main]` — `forma <build|check --drift|schema-export|lint-sql>`.

## Invariants
- `[src/lib.rs:#![forbid(unsafe_code)]]` — Forbids `unsafe` Rust crate-wide.
- `[Cargo.toml:dependencies]` — Zero PostgreSQL driver dependencies (Axiom A7) and zero C FFI dependencies (Axiom A8).
- `[src/package.rs:FormaPackage::compile_ir]` — Byte-deterministic `sha256` content addressing across `BTreeMap`-ordered IR keys.

## Verification
- Run: `cargo test -p pgaaf-forma`
- Drift gate: `cargo run -p pgaaf-forma --bin forma -- check --drift --manifest forma/ledgerdesk/forma.toml --out forma/dist --rust-out crates/decisions/ledgerdesk/src/generated/mod.rs --sql-bundle-out sql/kernel/03_ledgerdesk_reference.sql`
