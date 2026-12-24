# scripts

## Overview

Local developer automation scripts mirroring `.github/workflows/ci.yml` (A1–A8, GUI Slint, Archify, and optional adapter seams). Provides a single sequential entrypoint (`local-ci.sh`) that runs static analysis, Forma drift checks, Archify boundary gates, Slint desktop tests, two-node PostgreSQL 19 conformance suites, and opt-in S-1014 optional adapter seams without `target/` lock or Archify `extract/source-changed` contention.

## Interface

- `[local-ci.sh:CLI]` Executable bash script (`./scripts/local-ci.sh [OPTIONS]`) supporting:
  - `--fast`: selects `static` and `archify` lanes only (no Slint, no Docker/PG 19).
  - `--lane <name>`: repeatable selector for `static`, `archify`, `gui-slint`, `pg19`, `seams`, `chaos`, or `pitr`.
  - `--with-seams`: appends the opt-in `seams` lane to the selected (or default) lanes.
  - `--manage-docker`: forces `docker compose up -d --wait` and `down -v` teardown for PG 19 lanes even if local ports are already open.
  - `--fresh-docker`: resets PG 19 and seams Docker Compose volumes (`down -v`) before starting and enables `--manage-docker`.
  - `-h`, `--help`: prints usage and exits `0`.
- `[local-ci.sh:default lanes]` When no `--lane` or `--fast` is passed, executes `static`, `archify`, `gui-slint`, and `pg19` in sequence.
- `[local-ci.sh:env]` Exports defaults for `PGAAF_PG19_IMAGE`, `PGAAF_PG19_SEAMS_IMAGE`, `PGAAF_PRIMARY_DSN`, `PGAAF_STANDBY_DSN`, `PGAAF_SEAMS_DSN`, `PGAAF_CHAOS_PRIMARY_DSN`, `PGAAF_CHAOS_STANDBY1_DSN`, `PGAAF_CHAOS_STANDBY2_DSN`, `PGAAF_CHAOS_PRIMARY_CONTAINER`, `PGAAF_PITR_PRIMARY_DSN`, `PGAAF_GATEWAY_PASSWORD`, `PGAAF_WORKER_PASSWORD`, `PGAAF_OPERATOR_PASSWORD`, and optional `ARCHIFY_BIN`.
- `[local-ci.sh:env inputs]` Also reads optional `PGAAF_PRIMARY_PORT`, `PGAAF_STANDBY_PORT`, `PGAAF_PG_PASSWORD`, `PGAAF_PITR_ARCHIVE_DIR`, and `CI`.
- `[local-ci.sh:run_static_lane]` Runs `cargo clippy --all-targets -- -D warnings`, workspace unit tests excluding `pgaaf-conformance` and `pgaaf-surface-desktop-slint`, `forma check --drift` for three apps, `static_dag_and_purity`, and headless `cargo deny check`.
- `[local-ci.sh:run_static_lane]` Runs `pgaaf-surface-desktop-slint` tests on local GUI or foundation diffs, `shellcheck -S warning scripts/*.sh infra/pg19-harness/*.sh`, optional `actionlint`, and a Python workflow guardrail.
- `[local-ci.sh:run_archify_lane]` Resolves `archify.mjs` via `ARCHIFY_BIN` or standard skill paths (`~/.gemini/config/skills/archify/bin/archify.mjs`, `~/.config/agents/skills/archify/bin/archify.mjs`) and runs `node <archify_bin> code-analysis check . --language rust --config archify.config.json --baseline analysis-baseline.json --fail-on warning`.
- `[local-ci.sh:run_gui_slint_lane]` Runs `cargo clippy -p pgaaf-surface-desktop-slint --all-targets -- -D warnings`, `cargo test --package pgaaf-surface-desktop-slint`, and full-workspace `cargo deny check`.
- `[local-ci.sh:run_pg19_lane]` Builds `pgaaf-bin-cli` and `pgaaf-bin-dba-ops`, then runs 14 `pgaaf-conformance` suites with `-- --test-threads=1`: `tier1_axioms`, `tier2_distributed`, `wave1_surfaces`, `wave2_surfaces`, `wave3_surfaces`, `wave4_consumer_apps`, `wave5_interactive_atelier`, `wave6_b3zl_and_atelier_ast`, `m8_1_self_upgrade_compat`, `wave7_telemetry`, `wave7_dba_ops_inspect`, `wave7_dba_ops_partition`, `wave7_pool_and_breaker`, and `m10_wave8_ux_sse_rex_kek`.
- `[local-ci.sh:run_seams_lane]` Runs `cargo test --package pgaaf-conformance --test optional_seams -- --ignored --test-threads=1`.
- `[local-ci.sh:run_pitr_lane]` Builds `pgaaf-bin-dba-ops` and runs `m9_1_pitr_repack_quota_offboard` with `-- --test-threads=1 --nocapture`.
- `[local-ci.sh:run_chaos_lane]` Builds `pgaaf-bin-dba-ops`, runs `wave7_ops_failover_telemetry`, and then invokes `run_pitr_lane`.
- `[local-ci.sh:pg19_credentials_match]` Verifies `postgres` and `pgaaf_gateway_role` connectivity via `psql` or `docker exec` on `pgaaf-pg19-primary`.
- `[ci-job-log.sh:CLI]` Executable bash script (`./scripts/ci-job-log.sh <job_id> [owner/repo]`) that fetches GitHub Actions job logs via `gh api` and strips ANSI escapes.

## Invariants

- `[local-ci.sh:set]` Runs under `set -euo pipefail`. Each lane executes in an isolated strict subshell. Any failing command aborts that lane, records `FAIL(<rc>)`, and continues remaining lanes to print a summary table.
- `[local-ci.sh:REPO_ROOT]` Resolves and `cd`s into the repository root before executing any cargo, node, or docker commands.
- `[local-ci.sh:sequential execution]` Lanes run strictly sequentially to prevent `target/` lock contention and Archify `extract/source-changed` races.
- `[local-ci.sh:forma/dist]` `run_static_lane` fails if `forma/dist` does not contain exactly 3 top-level hash directories.
- `[local-ci.sh:test-threads=1]` All live PostgreSQL 19 conformance suites (`pg19` and `seams`) execute with `--test-threads=1` to avoid concurrent schema/database interference.
- `[local-ci.sh:cleanup_docker]` `EXIT` trap stops only Docker Compose stacks started by the current run and removes any owned `PITR_ARCHIVE_OWNED_DIR`.
- `[local-ci.sh:ensure_pg19_harness]` Uses caller-supplied `PGAAF_PRIMARY_DSN` without Docker when it does not match the managed local port.
- `[local-ci.sh:ensure_chaos_harness / ensure_pitr_harness]` Always recreate fresh `chaos` and `pitr` compose volumes before running those lanes.
- `[local-ci.sh:run_static_lane]` Requires `shellcheck` when `CI=true` and rejects `runner.*` references in job-level `env:` blocks of `.github/workflows/*.y(a)ml`.
- `[ci-job-log.sh:args]` Exits with status `2` when invoked with fewer than 1 or more than 2 arguments.

## Side Effects

- `[local-ci.sh:OUT_DIR]` Creates `target/local-ci/` and writes Archify artifacts (`target/local-ci/archify-out/` and `target/local-ci/archify-result.json`).
- `[local-ci.sh:PATH]` Prepends `$HOME/.cargo/bin` to `PATH` when present and not already included.
- `[local-ci.sh:docker compose]` Starts and removes (`down -v`) compose stacks for `pg19` (`55432`/`55433`), `seams` (`55434`), `chaos` (`55442`–`55444`), and `pitr` (`55452`/`55453`).
- `[local-ci.sh:PITR_ARCHIVE_OWNED_DIR]` Creates a temporary `0777` WAL archive directory under `target/local-ci/` or `PGAAF_PITR_ARCHIVE_DIR` and deletes it on exit.
- `[local-ci.sh:last-fast-pass.sha]` Writes `HEAD` SHA to `target/local-ci/last-fast-pass.sha` when `static` and `archify` pass on a clean working tree.
- `[local-ci.sh:cargo]` Compiles workspace crates, runs unit/integration tests, and executes `cargo clippy`, `cargo deny`, and `forma` binary checks.
- `[ci-job-log.sh:gh api]` Queries GitHub Actions job logs over the network via `gh` and writes stripped plain text to stdout.

## Verification

- Run: `./scripts/local-ci.sh --fast`
- Run: `./scripts/local-ci.sh --lane pg19`
- Run: `./scripts/local-ci.sh --lane seams`
- Run: `./scripts/local-ci.sh --lane chaos`
- Run: `./scripts/local-ci.sh --lane pitr`
