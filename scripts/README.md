# scripts

## Overview

Local developer automation scripts mirroring `.github/workflows/ci.yml` (A1–A8, GUI Slint, Archify, and optional adapter seams). Provides a single sequential entrypoint (`local-ci.sh`) that runs static analysis, Forma drift checks, Archify boundary gates, Slint desktop tests, two-node PostgreSQL 19 conformance suites, and opt-in S-1014 optional adapter seams without `target/` lock or Archify `extract/source-changed` contention.

## Interface

- `[local-ci.sh:CLI]` Executable bash script (`./scripts/local-ci.sh [OPTIONS]`) supporting:
  - `--fast`: selects `static` and `archify` lanes only (no Slint, no Docker/PG 19).
  - `--lane <name>`: repeatable selector for `static`, `archify`, `gui-slint`, `pg19`, or `seams`.
  - `--with-seams`: appends the opt-in `seams` lane to the selected (or default) lanes.
  - `--manage-docker`: forces `docker compose up -d --wait` and `down -v` teardown for PG 19 lanes even if local ports are already open.
  - `-h`, `--help`: prints usage and exits `0`.
- `[local-ci.sh:default lanes]` When no `--lane` or `--fast` is passed, executes `static`, `archify`, `gui-slint`, and `pg19` in sequence.
- `[local-ci.sh:env]` Reads and exports defaults matching `.github/workflows/ci.yml`: `PGAAF_PG19_IMAGE`, `PGAAF_PG19_SEAMS_IMAGE`, `PGAAF_PRIMARY_DSN`, `PGAAF_STANDBY_DSN`, `PGAAF_SEAMS_DSN`, `PGAAF_GATEWAY_PASSWORD`, `PGAAF_WORKER_PASSWORD`, `PGAAF_OPERATOR_PASSWORD`, and optional `ARCHIFY_BIN`.
- `[local-ci.sh:run_static_lane]` Runs `cargo clippy --all-targets -- -D warnings`, `cargo test --lib --bins`, `forma check --drift` for `ledgerdesk`, `atelier`, and `b3zl` (verifying exactly 3 active `forma/dist` hash directories), `cargo test --package pgaaf-conformance --test static_dag_and_purity`, and `cargo deny --exclude pgaaf-surface-desktop-slint check`.
- `[local-ci.sh:run_archify_lane]` Resolves `archify.mjs` via `ARCHIFY_BIN` or standard skill paths (`~/.gemini/config/skills/archify/bin/archify.mjs`, `~/.config/agents/skills/archify/bin/archify.mjs`) and runs `node <archify_bin> code-analysis check . --language rust --config archify.config.json --baseline analysis-baseline.json --fail-on warning`.
- `[local-ci.sh:run_gui_slint_lane]` Runs `cargo clippy -p pgaaf-surface-desktop-slint --all-targets -- -D warnings`, `cargo test --package pgaaf-surface-desktop-slint`, and full-workspace `cargo deny check`.
- `[local-ci.sh:run_pg19_lane]` Runs 8 `pgaaf-conformance` integration test suites (`tier1_axioms`, `tier2_distributed`, `wave1_surfaces`, `wave2_surfaces`, `wave3_surfaces`, `wave4_consumer_apps`, `wave5_interactive_atelier`, `wave6_b3zl_and_atelier_ast`) with `-- --test-threads=1`.
- `[local-ci.sh:run_seams_lane]` Runs `cargo test --package pgaaf-conformance --test optional_seams -- --ignored --test-threads=1`.

## Invariants

- `[local-ci.sh:set]` Runs under `set -euo pipefail`; each lane executes inside an isolated strict subshell so any failing command immediately aborts that lane and records `FAIL(<rc>)` while allowing remaining lanes to run and producing a final summary table.
- `[local-ci.sh:REPO_ROOT]` Resolves and `cd`s into the repository root before executing any cargo, node, or docker commands.
- `[local-ci.sh:sequential execution]` Lanes run strictly sequentially to prevent `target/` lock contention and Archify `extract/source-changed` races.
- `[local-ci.sh:forma/dist]` `run_static_lane` fails if `forma/dist` does not contain exactly 3 top-level hash directories.
- `[local-ci.sh:test-threads=1]` All live PostgreSQL 19 conformance suites (`pg19` and `seams`) execute with `--test-threads=1` to avoid concurrent schema/database interference.
- `[local-ci.sh:cleanup_docker]` `EXIT` trap only tears down Docker Compose stacks that were started by the current script invocation (`STARTED_PG19_COMPOSE=1` or `STARTED_SEAMS_COMPOSE=1`), leaving pre-existing healthy containers untouched unless `--manage-docker` was specified.

## Side Effects

- `[local-ci.sh:OUT_DIR]` Creates `target/local-ci/` and writes Archify artifacts (`target/local-ci/archify-out/` and `target/local-ci/archify-result.json`).
- `[local-ci.sh:PATH]` Prepends `$HOME/.cargo/bin` to `PATH` when present and not already included.
- `[local-ci.sh:docker compose]` Starts and (on exit) tears down (`down -v`) `infra/pg19-harness/docker-compose.yml` (ports `55432`/`55433`) or `infra/pg19-harness/docker-compose.seams.yml` (port `55434`) when required ports are closed or `--manage-docker` is set.
- `[local-ci.sh:cargo]` Compiles workspace crates, runs unit/integration tests, and executes `cargo clippy`, `cargo deny`, and `forma` binary checks.

## Verification

- Run: `./scripts/local-ci.sh --fast`
