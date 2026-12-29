# Episode 3: Null-Impossible Types and Forma 3VL Linting

## Step 1: Author declarative TOML models

Authors define entities, enums, domains, and invariants in TOML files under forma/. They avoid boilerplate DDL by hand. Every domain attribute requires a concrete NOT NULL type.

## Step 2: Resolve FormaTypeRef taxonomy

Forma classifies each field as Builtin, Domain, or Enum. It models optional fields through explicit 1:1 extension tables. Domain schemas and migration_staging tables hold zero nullable columns.

## Step 3: Lint SQL AST for three-valued logic traps

The compiler scans SQL AST nodes for three-valued logic traps. It rejects unsafe NOT IN subqueries and unguarded NULL checks. The plpgsql_check extension checks every PL/pgSQL routine before release.

## Step 4: Emit five-file FormaPackage DDL

Forma emits 01_types.sql through 05 SQL package files. The package includes the runtime.strict_command_receipt_v1 composite type. Transaction 1 commits new enum values alone. Transaction 2 binds those enum values in tables and functions.

## Step 5: Project identical shapes to Rust and wire schemas

Foundation projects Option, Result, OpenAPI 3.1, and TypeCatalog JSON Schema definitions from one catalog source. Any catalog drift fails the discover_surface parity check.
