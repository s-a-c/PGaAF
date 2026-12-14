Status: resolved (2026-12-14 — Issues 1, 2, 3, and 5 resolved in kept contracts; Issue 4 and 28 shallow stub READMEs pruned per `docs/05-architecture/0515-alignment-and-reconciliation-decisions.md` `q1=B` and `.egmignore`)

# Goldfish Annotated Review Report

**Target:** `build/egm_artefacts/2026-12-14_DRIFT_REPORT.md` (5 affected `README.md` contracts, `full file`)

## Prioritized Findings & AI Suggestions

### [Issue 1] [`egm-drift-auditor`] - Severity: Major
*   **Affected Scope:** [Line 14](../../infra/pg19-harness/README.md#L14) (`## Interface`)
*   **Discrepancy Description:** Lists `POSTGRES_DB=postgres` under `[docker-compose.yml:services.pg19-standby.environment]`, whereas `infra/pg19-harness/docker-compose.yml:27-30` only sets `POSTGRES_USER`, `POSTGRES_PASSWORD`, and `PGAAF_REPL_PASSWORD` on `pg19-standby`.
*   **Rationale:** Doc-to-code hallucination on container environment variables.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Verified in `infra/pg19-harness/docker-compose.yml:27-30`; `POSTGRES_DB` is set only on `pg19-primary`, not `pg19-standby`.
*   ***Proposed Edit:***
    *   Location: `infra/pg19-harness/README.md` line 14 (`## Interface`)
    *   Change: Replace `` `POSTGRES_USER=postgres`, `POSTGRES_PASSWORD=${PGAAF_PG_PASSWORD:-pgaaf_test_pw}`, `POSTGRES_DB=postgres`, `PGAAF_REPL_PASSWORD=${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}` `` with `` `POSTGRES_USER=postgres`, `POSTGRES_PASSWORD=${PGAAF_PG_PASSWORD:-pgaaf_test_pw}`, `PGAAF_REPL_PASSWORD=${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}` ``.

### [Issue 2] [`egm-drift-auditor`] - Severity: Major
*   **Affected Scope:** [Line 56](../../sql/kernel/README.md#L56) (`## Invariants`)
*   **Discrepancy Description:** Describes `contract_metadata_read` as matching "global zero-UUID or caller tenant rows", omitting the `current_user = 'pgaaf_kernel_exec'` branch present in `sql/kernel/02_runtime_schema.sql:121-127`.
*   **Rationale:** Incomplete RLS policy invariant omits a permitted execution role.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Verified in `sql/kernel/02_runtime_schema.sql:121-127` (`USING (current_user = 'pgaaf_kernel_exec' OR tenant_id = '00000000-0000-0000-0000-000000000000'::uuid OR tenant_id = runtime.current_tenant_id())`).
*   ***Proposed Edit:***
    *   Location: `sql/kernel/README.md` line 56 (`## Invariants`)
    *   Change: Replace `` (`contract_metadata_read` for global zero-UUID or caller tenant rows; `` with `` (`contract_metadata_read` for `pgaaf_kernel_exec`, global zero-UUID, or caller tenant rows; ``.

### [Issue 3] [`egm-drift-auditor`] - Severity: Major
*   **Affected Scope:** [Line 7](../../crates/strata/README.md#L7) (`## Subdirectories & Boundaries`)
*   **Discrepancy Description:** Describes `clean_pool_config` as one of the "Pool-recycling helpers (`clean_recycling_method`, `clean_pool_config`)", whereas `crates/strata/src/lib.rs:11-13` only constructs `deadpool_postgres::PoolConfig::new(max_size)` and does not configure a recycling method.
*   **Rationale:** Overstates what `clean_pool_config` enforces relative to `clean_recycling_method`.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Verified in `crates/strata/src/lib.rs:11-13`; `clean_pool_config` only sets `max_size` via `PoolConfig::new(max_size)`.
*   ***Proposed Edit:***
    *   Location: `crates/strata/README.md` line 7 (`## Subdirectories & Boundaries`)
    *   Change: Replace `` Pool-recycling helpers (`clean_recycling_method`, `clean_pool_config`) `` with `` Pool recycling and sizing helpers (`clean_recycling_method`, `clean_pool_config`) ``.

### [Issue 4] [`egm-drift-auditor`] - Severity: Nit
*   **Affected Scope:** [Line 7](../../crates/bin/dba-ops/README.md#L7) (`## Subdirectories & Boundaries`)
*   **Discrepancy Description:** Uses hyphenated crate name `pgaaf-strata::clean_recycling_method()`, whereas `crates/bin/dba-ops/src/main.rs:5` invokes `pgaaf_strata::clean_recycling_method()`.
*   **Rationale:** Rust module path uses underscores, not hyphens.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Trivial, unambiguous accuracy fix matching `crates/bin/dba-ops/src/main.rs:5`.
*   ***Proposed Edit:***
    *   Location: `crates/bin/dba-ops/README.md` line 7 (`## Subdirectories & Boundaries`)
    *   Change: Replace `` `pgaaf-strata::clean_recycling_method()` `` with `` `pgaaf_strata::clean_recycling_method()` ``.

### [Issue 5] [`egm-drift-auditor`] - Severity: Nit
*   **Affected Scope:** [Lines 1-11](../../crates/strata/src/README.md#L1-L11) (`## Overview` / `## Interface`)
*   **Discrepancy Description:** Omits `[dependencies]` entries `tokio` (`crates/strata/Cargo.toml:10`, features `rt-multi-thread`, `macros`, `time`) and `tokio-postgres` (`crates/strata/Cargo.toml:11`, features `with-uuid-1`, `with-serde_json-1`), which are declared in `Cargo.toml` though currently unused in `src/lib.rs`.
*   **Rationale:** Completes crate manifest coverage without overclaiming usage in `lib.rs`.
*   ***AI Suggestion:*** `PROPOSE FIX`
*   ***Justification:*** Verified in `crates/strata/Cargo.toml:10-11`; adding a concise manifest note in `## Overview` documents the full dependency boundary accurately.
*   ***Proposed Edit:***
    *   Location: `crates/strata/src/README.md` line 4 (`## Overview`)
    *   Change: Append `` Its manifest also declares `tokio` (`rt-multi-thread`, `macros`, `time`) and `tokio-postgres` (`with-uuid-1`, `with-serde_json-1`) in `[Cargo.toml:dependencies]` (currently unused in `lib.rs`). ``
