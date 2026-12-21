# forma CLI (`crates/forma/src/bin`)

## Overview
Command-line binary (`forma`) for the `pgaaf-forma` compiler crate. Exposes five subcommands (`build`, `check`, `compat`, `schema-export`, `lint-sql`) that compile canonical TOML manifests into content-addressed `FormaPackage` bundles, verify zero drift against checked-in outputs, compute directional `FormaIR` compatibility reports with breaking-change gates, export the `FormaIR` JSON Schema, and run static SQL linting.

## Interface
- `forma.rs`: `main() -> ExitCode` — CLI entrypoint dispatching subcommands:
  - `forma build --manifest <forma.toml> --out <dist_dir> --rust-out <mod.rs> [--sql-bundle-out <file.sql>]` — Compiles manifest via `FormaPackage::compile_from_manifest` and writes package outputs via `FormaPackage::write_outputs`.
  - `forma check --drift --manifest <forma.toml> --out <dist_dir> --rust-out <mod.rs> [--sql-bundle-out <file.sql>]` — Compiles manifest and verifies byte-for-byte parity against existing outputs via `FormaPackage::check_drift`.
  - `forma compat --from <v1/forma.toml> --to <v2/forma.toml> [--json] [--out <report.json>] [--fail-on-breaking]` — Diffs two `FormaIR` manifests via `pgaaf_forma::compat::diff_ir`, prints a human summary or deterministic JSON `CompatibilityReport`, optionally writes `--out`, and exits non-zero on `Breaking` when `--fail-on-breaking` is set (`cmd_compat`).
  - `forma schema-export [--out <schema.json>]` — Serializes `forma_ir_json_schema()` to pretty-printed JSON on stdout or to `--out`.
  - `forma lint-sql <file.sql>` — Reads a SQL file and runs `lint_sql`, printing violations to stderr and exiting non-zero if any are found.

## Invariants
- `#![forbid(unsafe_code)]` forbids `unsafe` Rust code.
- Returns `ExitCode::from(64)` when invoked with no arguments, `ExitCode::SUCCESS` on success, and `ExitCode::FAILURE` on unknown subcommands, missing required flags, drift mismatches, lint violations, or I/O errors.
- `check` requires `--drift`; invoking `check` without `--drift` fails immediately.

## Side Effects
- Reads manifest and model TOML files, existing generated artifacts (during `check --drift`), or SQL input files (during `lint-sql`) from the filesystem.
- Writes generated SQL units, Rust modules, optional SQL bundles (`build`), compatibility report JSON files (`compat --out`), or JSON Schema files (`schema-export --out`) to the filesystem.
- Writes status messages to stdout and usage/error diagnostics to stderr.

## Verification
- Run: `cargo test -p pgaaf-forma`
