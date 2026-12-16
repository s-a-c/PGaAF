## What this proposes

This plan implements Wave 5 to complete interactive multi-app schema switching across TUI and Desktop-Slint, schema-scoped Server-Sent Events (SSE) and in-browser `Atelier` TOML validation on Web, and a live PostgreSQL-backed deployment pull in `pgaaf-bin-dba-ops`. In `pgaaf-foundation` and the gateway (Task 1), it adds a typed Forma Preview Seam (`SurfaceBackend::preview_forma_revision`) backed by `Atelier` RBAC verification and off-thread `pgaaf-forma` compilation, plus four shared pure discovery/projection helpers consumed by all Leaf Surface Crates. TUI (Task 2) and Desktop-Slint (Task 3) add capability-gated Schema Switchers that default non-`desk` schemas to read-only live views and reveal command invocation controls only when `DiscoveryEnvelope` authorizes commands. Web (Task 4) parameterizes `GET /web/events?schema=<schema>`, renders `<textarea>` inputs for `*_toml` fields, and adds CSRF-protected `POST /web/apps/atelier/preview` with a zero-JS fallback while staying within a 2,048-byte `INLINE_JS` cap. Finally, `pgaaf-bin-dba-ops` (Task 5) adds dual-DSN `migrate apply-atelier` to pull, compile, verify, and idempotently apply `Atelier` revisions without a runtime daemon, verified end-to-end by live PostgreSQL 19 Tier 1 conformance tests and workspace gates (Task 6).

## How the existing system works, per this document

The workspace is a Rust 2024 Cargo monorepo (18 headless `default-members` plus an excluded `pgaaf-surface-desktop-slint` GUI crate) backed by PostgreSQL 19 and governed by Axioms `A1`–`A8`, including non-superuser `FORCE RLS` with `SYSTEM_USER` separation, compiled pure-Rust `Decide` `DomainModule`s (`desk`, `atelier`, `b3zl`), live `pg_catalog` `discover_surface()`, and strict dependency boundaries where Leaf Surface Crates depend directly only on `pgaaf-foundation` with zero PostgreSQL drivers or JS build toolchains. `crates/forma` already provides in-memory TOML-to-SQL compilation (`FormaIR::load_from_toml_strings` and `FormaPackage::compile_ir`), and Wave 4 delivered first-party `Atelier` (schema/revision authoring app) and `B3ZL` (a first-party Leaf Consumer App whose vocabulary must not leak into core crates) schemas on the gateway. Currently, however, TUI and Desktop-Slint are hardcoded to `desk` (`LedgerDesk`, the default work-item app) without multi-schema discovery or switching, Web's `GET /web/events` only updates `#board-region` for `desk`, Web has no pre-commit `Atelier` TOML preview or 3VL linting, and `pgaaf-bin-dba-ops` can only apply local package directories rather than pulling verified revisions from `Atelier` in PostgreSQL 19.

---

## Findings

### S6-01
- **Severity**: Major
- **Affected Scope**: Non-Goals (line 23), Proposed Architecture (line 31), Global Constraints (line 55), Task 5 Step 3 (line 362) — `ADR-044`, `ADR-022`, `ADR-032`/`033`
- **Discrepancy Description & Rationale**: `ADR-044` is cited three times as a binding architectural constraint for `dba-ops` isolation and in-memory compilation (lines 31, 55, 362), and `ADR-022`, `ADR-032`, and `ADR-033` are cited in Non-Goals (line 23), but none of these ADRs are linked in `Spec & References` (line 9) or inline. A fresh reader cannot verify what `ADR-044` requires beyond the brief parenthetical "no runtime daemon".

### S6-02
- **Severity**: Major
- **Affected Scope**: Proposed Architecture (line 29), Risks & Limits (line 82) — `atelier`'s `FORMA_IR_SHA256`
- **Discrepancy Description & Rationale**: The plan justifies proxying preview RBAC through `atelier.list_projects` "to avoid churning `atelier`'s `FORMA_IR_SHA256`" (line 29) and "to preserve `atelier`'s `FORMA_IR_SHA256`" (line 82), without explaining what `atelier`'s `FORMA_IR_SHA256` is pinned to or why changing it would be harmful. A naive reader can infer from line 109 that `forma_ir_sha256` is a compiled package hash, but the operational consequence of churning it is unstated assumed knowledge.

### S6-03
- **Severity**: Major
- **Affected Scope**: Task 1 Interfaces & Step 1 (lines 112, 121), Task 2 Step 1 & Step 3 (lines 170, 184) — `CommandArgSpec`, `parse_operation_args`, and "optional key" handling
- **Discrepancy Description & Rationale**: `CommandArgSpec` has only two fields (`pub name: String, pub sql_type: String`, line 112), and `parse_operation_args` strips `DEFAULT ...` (line 121). Task 2 then states that in `InputArgs`, "empty input omits the optional key" (line 170) and "`Enter` on empty input omits the optional key from the payload map" (line 184). Because `CommandArgSpec` does not record whether an argument had a SQL `DEFAULT` clause, it is ambiguous whether *every* argument is omitted when left blank or whether `CommandArgSpec` is missing an optionality flag.

### S6-04
- **Severity**: Major
- **Affected Scope**: Task 6 Step 3 (lines 419–420) — `asd-ste100` linter command in Gates `G7`/`G8`
- **Discrepancy Description & Rationale**: The full verification block executes `python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md` as part of Gate `G7`/`G8` verification. This assumes a workstation-local skill installation at `$HOME/.agents/skills/asd-ste100/` without explaining what `ASD-STE100` is, how a new contributor installs it, or whether it is optional when absent.

### S6-05
- **Severity**: Nit
- **Affected Scope**: Header / Problem Statement / Global Constraints (lines 5, 13, 17, 23, 53–54, 124, 197, 247) — `B3ZL`, `3VL`, `policy_epoch`
- **Discrepancy Description & Rationale**:
  - `B3ZL` is used on lines 5, 13, and 23 before being described on line 53 as "a first-party Leaf Consumer App" (and line 53 explicitly forbids placing `b3zl` in `GLOSSARY.md`, so the linked glossary cannot define it).
  - `3VL-lint` is used on line 17 before `3VL` is defined on line 124 ("SQL three-valued logic `NULL`s").
  - `policy_epoch` is referenced on lines 54, 197, and 247 without a brief inline gloss of what triggers a policy-epoch change/eviction (though `CODING_STANDARDS.md §1` is cited on line 54).

### S6-06
- **Severity**: Nit
- **Affected Scope**: Task 1 Interfaces, Step 1, Step 3 (lines 113–114, 121, 135) — `sse_payload_matches_schema` and `json_to_generic_table`
- **Discrepancy Description & Rationale**:
  - `sse_payload_matches_schema` (line 113) refers to both "at least one event's `contract_id`" and "empty `events: []` or payloads lacking `contract_id`", leaving slightly ambiguous whether `contract_id` is checked only inside `payload["events"][*]` or also at top level.
  - `json_to_generic_table` (line 114) specifies "ordered column headers" without defining the ordering rule (e.g., alphabetical vs. first-row key order) or behavior on empty arrays / non-array JSON objects.

### S6-07
- **Severity**: Nit
- **Affected Scope**: Task 2 Step 4 (line 197) — `run_smoke` `work_items_count`
- **Discrepancy Description & Rationale**: For non-`desk` schemas, line 197 states `run_smoke` succeeds "with `work_items_count: 0` when `None`" (referring to `default_list_query`), but does not state what value `work_items_count` should hold when `default_list_query` is `Some(...)`.

### S6-08
- **Severity**: Nit
- **Affected Scope**: Task 5 Step 3 (lines 366, 368) — `atelier.get_project($1)` and `atelier.list_revisions($1)`
- **Discrepancy Description & Rationale**: Lines 366 and 368 reference `$1` in `atelier.get_project($1)` and `atelier.list_revisions($1)` without explicitly stating that `$1` is `project_id` or how `revision_id` filters the result of `atelier.list_revisions($1)`.
