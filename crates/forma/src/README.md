# pgaaf-forma (`crates/forma/src`)

## Overview
Core library implementation of `pgaaf-forma`, the pure-Rust Forma compiler crate. Parses canonical TOML manifests (`forma.toml` + `models/*.toml`) into a validated `FormaIR`, enforces static SQL 3VL / dynamic `EXECUTE` / reverted PostgreSQL 19 Beta 4 linting via `sqlparser` (`PostgreSqlDialect`), extracts flat derived AST projection snapshots (`AstProjectionBundle`), generates synchronized PostgreSQL 19.0 SQL units and Rust domain/slice/command/fact modules, and builds content-addressed `FormaPackage` bundles with byte-level drift checking.

## Interface
- `lib.rs` — Public crate root (`SchemaArtifact`, `SchemaArtifact::pg19_tenant_schema`) and re-exports from `ast_projection`, `compat`, `ir`, `linter`, `package`, and `upgrade`, plus `pub mod` exports for `ast_projection`, `codegen_rust`, `codegen_sql`, `compat`, `ir`, `linter`, `package`, and `upgrade`.
- `ir.rs` — `COMPILER_VERSION`, `FormaError`, `FormaIR` (`load_from_manifest`, `load_from_toml_strings`, `validate`, `canonical_json`, `ir_sha256`), `PackageMeta`, `FormaTypeRef`, `EnumDef`, `DomainDef` (`is_structured`, `resolved_base_type`, `synthesized_check_sql`, `facets_json`), `ColumnDef`, `TemporalKeyDef`, `TemporalForeignKeyDef`, `PartitionWindowDef`, `LedgerDef`, `SidecarConvergence`, `SidecarDef`, `OptionalExtensionDef`, `ExtensionMutationMode`, `ExtensionMutationDef`, `ForeignKeyDef`, `UniqueConstraintDef`, `CheckConstraintDef`, `IndexDef`, `DagGuardDef`, `ViewDef`, `ProjectionColumnDef`, `ProjectionTargetDef`, `ProjectionWriterDef`, `EntityDef`, `ParamDef`, `QueryDef`, `PreconditionDef`, `CommandKind`, `CommandDef`, `EventDef`, `PolicyDef`. Re-exports `forma_ir_json_schema` and `validate_ascii_pattern`.
- `ir_schema.rs` — `forma_ir_json_schema() -> serde_json::Value` (Draft 2020-12 JSON Schema for `forma.toml` / `models/*.toml`), plus internal SQL identifier, bare PG type (`is_bare_pg_type`), and PG/Rust-parity ASCII regex (`validate_ascii_pattern_msg`) validators.
- `ir_validate.rs` — `validate_ascii_pattern(pat, field)` and internal `FormaIR` semantic validators for structured domains, enums, columns (Axiom A3 `NOT NULL`), temporal keys, FKs, unique constraints, indexes, sidecars, extensions, ledgers, DAG guards, and generic commands.
- `linter.rs` — `LintViolationKind`, `LintViolation`, `lint_sql`, `lint_check_expr`, `lint_single_statement_with_extensions` — Pure-Rust `sqlparser` AST linter enforcing Axiom A3 3VL bans (`NOT IN`, outer/semi/anti joins except bare-projected declared `OptionalExtensionDef` `LEFT JOIN`s, `CASE` without `ELSE`, explicit `NULL` columns), dynamic `EXECUTE` ban, single-statement/dollar-quote breakout protection, and reverted PG 19 Beta 4 constructs (`GRAPH_TABLE`, `CREATE PROPERTY GRAPH`, `FOR PORTION OF`, `MERGE PARTITIONS`, `SPLIT PARTITION`, `pg_get_*_ddl`, `pg_enable/disable_data_checksums`).
- `codegen_rust.rs` — `generate_rust_module(ir, package_sha256) -> String` — Emits deterministic Rust `FORMA_IR_SHA256`, `FORMA_SCHEMA_NAME`, `PgEnumLabel` enum ADTs, `PgDomainValue` structured domain newtypes, `<Entity>Slice`, `<Entity>Fact`, and `<Command>Command` structs.
- `ast_projection.rs` — `AstEntityRow`, `AstColumnRow`, `AstTypeRow`, `AstOperationRow`, `AstProjectionBundle`, `extract_ast_projection(ir) -> AstProjectionBundle` — Extracts flat, zero-null derived AST projection rows from a validated `FormaIR`.
- `compat.rs` — `COMPAT_REPORT_SCHEMA_VERSION`, `CompatibilityVerdict`, `RollbackCompatibility`, `ChangeSeverity`, `ChangeCategory`, `CompatibilityChange`, `CompatibilityReport`, `diff_ir(from, to)` — Pure-Rust directional schema compatibility diff engine (`ADR-029`, `ADR-032`).
- `upgrade.rs` — `UpgradeSqlUnit`, `UpgradePlan`, `plan_upgrade(from_ir, to_ir)` — Diff-driven expand/contract upgrade planner emitting Tx 1 enum-only `55P04` units, Tx 2 `ShadowSwap` cutover with `MAINTAIN` grants, temporal quota trigger re-attachment, full incoming-FK/view/index/constraint/metadata/facet rebinding, optional Contract SQL, and paired Rollback SQL (`ADR-022`, `ADR-033`).
- `upgrade_rollback.rs` (private `mod upgrade_rollback`) — Helper emitters for topological view/query sorting, removed inline-check reconciliation, vertical-extension view refresh, and rollback Units 01–03.
- `package.rs` — `ManifestSqlUnit`, `ManifestRustUnit`, `FormaManifest`, `FormaPackage` (`compile_from_manifest`, `compile_ir`, `write_outputs`, `check_drift`), `sha256_hex`.
- Subdirectories:
  - `bin`: [./bin/README.md](./bin/README.md) — `forma` CLI binary (`build`, `check --drift`, `compat`, `schema-export`, `lint-sql`).
  - `codegen_sql`: [./codegen_sql/README.md](./codegen_sql/README.md) — PostgreSQL 19.0 SQL codegen for types, tables/RLS, routines/metadata, commands, and four-phase sidecar migrations.

## Invariants
- `#![forbid(unsafe_code)]` forbids all `unsafe` Rust code crate-wide.
- Zero PostgreSQL driver dependencies (Axiom A7) and zero C FFI dependencies (Axiom A8).
- `FormaIR::load_from_manifest` and `FormaIR::load_from_toml_strings` sort model fragments deterministically, reject duplicate definitions across fragments, and forbid `[package]` redefinition in model fragments.
- Axiom A3 enforcement: `nullable = true` columns fail `FormaIR::validate`, and SQL `CHECK`/default/query/view expressions are linted for 3VL constructs and statement breakouts during `FormaPackage::compile_ir`.
- Structured domains must use `text|smallint|integer|bigint` with valid constraints. `ascii_pattern` must be anchored `^...$` and stay within the portable PG/Rust regex parity subset (no POSIX classes, negated classes, lookarounds, unescaped `.`, or `\w`/`\d`/`\s`/`\b`/`\A`/`\z`/backreferences).
- `FormaPackage::compile_ir` is byte-deterministic: `package_sha256` hashes `COMPILER_VERSION` + canonical `BTreeMap`-ordered IR JSON, and `check_drift` requires exact byte equality on every emitted artifact.

## Side Effects
- `FormaIR::load_from_manifest` reads `forma.toml` and `models/*.toml` from disk.
- `FormaPackage::write_outputs` creates directories and writes SQL units, `rust/generated.rs`, `manifest.json`, the committed Rust module, and an optional SQL bundle to disk.
- `FormaPackage::check_drift` reads generated artifacts from disk to verify byte-for-byte parity.
- All other library functions (`load_from_toml_strings`, `validate`, `lint_*`, `generate_*`, `extract_ast_projection`, `compile_ir`) are pure in-memory operations.

## Verification
- Run: `cargo test -p pgaaf-forma`
