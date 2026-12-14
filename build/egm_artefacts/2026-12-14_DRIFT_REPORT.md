# EGM Drift Report — 2026-12-14

- **Target Root**: `/Users/s-a-c/Projects/s-a-c/PGaAF/main`
- **Contracts Audited**: 43
- **Clean (`No drift detected.`)**: 38
- **With Drift (for triage)**: 5

## README.md

No drift detected.

## crates/README.md

No drift detected.

## crates/bin/README.md

No drift detected.

## crates/bin/cli/README.md

No drift detected.

## crates/bin/cli/src/README.md

No drift detected.

## crates/bin/dba-ops/README.md

- Line 7 documents the function call with a hyphenated crate name (`pgaaf-strata::clean_recycling_method()`), whereas `crates/bin/dba-ops/src/main.rs:5` invokes `pgaaf_strata::clean_recycling_method()`.

## crates/bin/dba-ops/src/README.md

No drift detected.

## crates/bin/gateway/README.md

No drift detected.

## crates/bin/gateway/src/README.md

No drift detected.

## crates/conformance/README.md

No drift detected.

## crates/conformance/src/README.md

No drift detected.

## crates/core-axioms/README.md

No drift detected.

## crates/core-axioms/src/README.md

No drift detected.

## crates/decisions/README.md

No drift detected.

## crates/decisions/ledgerdesk/README.md

No drift detected.

## crates/decisions/ledgerdesk/src/README.md

No drift detected.

## crates/forma/README.md

No drift detected.

## crates/forma/src/README.md

No drift detected.

## crates/foundation/README.md

No drift detected.

## crates/foundation/src/README.md

No drift detected.

## crates/strata/README.md

- Line 7 describes `clean_pool_config` as one of the "Pool-recycling helpers (`clean_recycling_method`, `clean_pool_config`)", whereas `crates/strata/src/lib.rs:11-13` only constructs `deadpool_postgres::PoolConfig::new(max_size)` and does not configure a recycling method.

## crates/strata/src/README.md

- Missing crate dependencies from `crates/strata/Cargo.toml`: `tokio` (`crates/strata/Cargo.toml:10`, features `rt-multi-thread`, `macros`, `time`) and `tokio-postgres` (`crates/strata/Cargo.toml:11`, features `with-uuid-1`, `with-serde_json-1`) are declared in `[dependencies]` (though unused in `crates/strata/src/lib.rs`) and omitted from `crates/strata/src/README.md`.

## crates/surfaces/README.md

No drift detected.

## crates/surfaces/a2ui/README.md

No drift detected.

## crates/surfaces/a2ui/src/README.md

No drift detected.

## crates/surfaces/cli/README.md

No drift detected.

## crates/surfaces/cli/src/README.md

No drift detected.

## crates/surfaces/desktop-slint/README.md

No drift detected.

## crates/surfaces/desktop-slint/src/README.md

No drift detected.

## crates/surfaces/http/README.md

No drift detected.

## crates/surfaces/http/src/README.md

No drift detected.

## crates/surfaces/mcp/README.md

No drift detected.

## crates/surfaces/mcp/src/README.md

No drift detected.

## crates/surfaces/rex/README.md

No drift detected.

## crates/surfaces/rex/src/README.md

No drift detected.

## crates/surfaces/tui/README.md

No drift detected.

## crates/surfaces/tui/src/README.md

No drift detected.

## crates/surfaces/web/README.md

No drift detected.

## crates/surfaces/web/src/README.md

No drift detected.

## infra/README.md

No drift detected.

## infra/pg19-harness/README.md

- Line 14 (`[docker-compose.yml:services.pg19-standby.environment]`) lists `POSTGRES_DB=postgres`, but `infra/pg19-harness/docker-compose.yml` lines 27–30 only set `POSTGRES_USER`, `POSTGRES_PASSWORD`, and `PGAAF_REPL_PASSWORD` on `pg19-standby` (`POSTGRES_DB` is not set on `pg19-standby`).

## sql/README.md

No drift detected.

## sql/kernel/README.md

- Line 56 (`[02_runtime_schema.sql:runtime.contract_metadata]`) describes `contract_metadata_read` as matching "global zero-UUID or caller tenant rows", omitting the `current_user = 'pgaaf_kernel_exec'` branch present in `sql/kernel/02_runtime_schema.sql` lines 121–127.
