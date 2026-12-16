# Goldfish Annotated Review Report

Status: resolved — round 1 (operator decision: "auto accept", 2026-12-15).
**Resolution:** The Elephant applied all 27 `PROPOSE FIX` issues to the target. A read-only Linear lookup closed `A-27`: it confirmed `S-1037`, and the plan now links it. The 4 `CONTEST` issues and the 1 `DECLINE` stand with no edit.
**Next:** The loop did not review the target again after these fixes. Round 2 waits for the operator's confirmation.

**Target:** `docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (`full file`, lines 1–434, checksum `1be991004a9f526e…`)
**Loop:** `egm-review-loop`, round 1 of max 5 · 7-persona panel · full derived context + tickets `S-1031`…`S-1036`
**Source:** 7/7 reviewers `completed` — 🔴 1 · 🟡 48 · 🟢 145 (194 raw findings, all mapped in the traceability matrix)
**Round verdict:** **not clean** (1 Blocker + 48 Major, none settled)
**Prior report:** the resolved Pass-3 report of the earlier 10-reviewer audit is archived at `build/egm_artefacts/goldfish_review_report.resolved-pass3.md`
**Settled (carried from the prior loop, not re-opened):** `design-1-10` re-proposed a preview `Semaphore`. That is the previously contested limiter and stays closed.
**Triage Summary:** 27 `PROPOSE FIX` · 4 `CONTEST` · 1 `DECLINE` (bundle) · 1 `ESCALATE`

Line numbers refer to the target as reviewed, before the round-1 fixes (434 lines, checksum `1be991004a9f526e…`). The target now has 726 lines (checksum `ac16f04d7024b503…`) after the fixes and the closeout prose pass. The resolution notes at the end of this report give the details. Code citations were read by the Elephant. Runtime claims marked *(reviewer-reported)* were not independently executed.

---

## Escalation (needs your knowledge, not only approval)

### [Issue A-27] [`egm-codebase-details` + `egm-structural`] - Severity: Nit
*   **Affected Scope:** [Line 23](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L23) (`Non-Goals`)
*   **Discrepancy Description:** `S-1037` (`Atelier` self-upgrade, `M8.1`) appears in no document a reviewer can read.
*   **Rationale:** The ticket exists only in Linear; the reference is probably correct, merely unverifiable from the workspace.
*   ***AI Suggestion:*** ESCALATE
*   ***Justification:*** Nothing to fix in the text unless you want a link.
*   ***Proposed Edit:***
    *   Location: `Non-Goals`, line 23
    *   Change: Optional — link `S-1037` to its Linear URL the way line 9 links `S-1038`.
*   **Resolution (2026-12-15):** closed without operator input. A read-only Linear lookup confirmed `S-1037`: "Wayfinder Map: M8.1 Atelier Self-Upgrade and Compatibility Reports (ADR-022)", status `Backlog`, milestone `M8.1`. The plan's `Non-Goals` now link the ticket. `build/egm_context/wave5-tickets-S-1031-S-1036.md` records its metadata.

---

## 🔴 Blocker

### [Issue A-1] [`egm-structural` + `egm-design`] - Severity: Blocker
*   **Affected Scope:** [Lines 76–84](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L76-L84) (`Risks & Limits`), [Line 92](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L92) (`Review Focus #5`), [Lines 365–378](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L365-L378) (`Task 5 Step 3`), [Line 26](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L26) (`Non-Goals`)
*   **Discrepancy Description:** `migrate apply-atelier` is the first path that executes DDL an operator did not author. `atelier_author` can both register a revision and publish its release window (`sql/kernel/04_atelier_app.sql:913,925`), so author and approver are the same role, and the SHA-256 check proves integrity against a digest computed from the author's own TOML. The plan's fail-closed claims stop at integrity and naming; there is no Risks row and no Review Focus item for content safety.
*   **Rationale (demonstrated, not inferred):** Three author-controlled fields reach generated DDL unguarded.
    1. `query.sql_body` — spliced verbatim into `BEGIN ATOMIC … END` (`crates/forma/src/codegen_sql.rs:477-482`). `lint_sql` (`crates/forma/src/linter.rs:76-117`) walks parsed statements but has no statement-count rule; anything that is not `Query`/`Execute`/`Insert`/`Update`/`Delete`/`CreateTable`/`CreateView` falls through `_ => {}`.
    2. `check` / `generated_virtual` / `set_columns` expressions — linted as `SELECT {expr}`, so a multi-statement expression also passes.
    3. `pg_type` and `default` strings — only checked non-empty (`crates/forma/src/ir.rs:416`, `:433`) and never linted; spliced raw at `codegen_sql.rs:171,182,251,464,982,1680,1732,1755`.

    Reproduced with the real compiler in `/tmp/pgaaf-egm-r1-fixture/` (outside the repo). `cargo run -p pgaaf-forma --bin forma -- build` returned `forma build ok` for two hostile `inventory` packages:
    *   `hostile` — `sql_body` ending `END;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1` → `sha256=009d41c0…`. The emitted `03_routines_metadata.sql` opens with `SET LOCAL ROLE pgaaf_migration_owner;` and then carries that `ALTER TABLE` as a top-level statement.
    *   `hostile-type` — column `type = "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --"` → `sha256=99a25b67…`.

    Units are applied through `batch_execute` (simple query protocol, multi-statement — `crates/bin/dba-ops/src/main.rs:109-114`), so the breakout runs as `pgaaf_migration_owner` and breaks `A2` tenant isolation. `structural` rated this Blocker and `design` Major; the severity is unchanged and the wider surface is `design`'s finding.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** A query-body-only guard would close vectors 1–2 and leave vector 3 working — false assurance. The complete fix is three small validation rules in the compiler that already owns SQL safety, with no new API and no digest change (`ir_sha256` hashes canonical IR + `COMPILER_VERSION`, not lint results). The alternative — document the risk and defer to `M8.1` — leaves an `atelier_author` able to disable RLS on a kernel table at the next channel deploy.
*   ***Proposed Edit:***
    *   Location: `Non-Goals`, line 26
    *   Change: "**No new `crates/forma` APIs:** `FormaIR::load_from_toml_strings` and `FormaPackage::compile_ir` already exist; Wave 5 adds zero new public APIs to `crates/forma`. Task 5 only tightens the existing linter and IR validation (no signature or digest change)."
    *   Location: `File Structure` table, Task 5 row (line 44)
    *   Change: Owned Paths → `crates/bin/dba-ops/Cargo.toml`, `crates/bin/dba-ops/src/main.rs`, `crates/forma/src/{linter.rs,package.rs,ir.rs}`, `Cargo.lock`; Responsibility → "Dual-DSN `migrate apply-atelier`, shared idempotent transactional apply helper, guardrails & SHA-256 fail-closed check, Forma author-SQL hardening"
    *   Location: `Global Constraints`, new bullet after the `dba-ops` isolation bullet (after line 60)
    *   Change: "- **Author-controlled SQL hardening (`A2`):** `apply-atelier` is the first path that executes DDL an operator did not author; `atelier_author` can register and publish, and SHA-256 proves integrity, not approval. `crates/forma` must reject every raw-field breakout before compile: each `query.sql_body` parses to exactly one `Statement::Query`; every linted expression (`check`, `generated_virtual`, `set_columns`, `default`) parses to exactly one statement; every `pg_type` matches `^[a-z_][a-z0-9_]*(\s+[a-z_][a-z0-9_]*)*\s*(\(\s*\d+(\s*,\s*\d+)?\s*\))?(\s*\[\])?$`."
    *   Location: `Risks & Limits`, new row after line 84
    *   Change: "| **Author-controlled DDL in `apply-atelier`** | First path that executes DDL an operator did not author; author and approver are the same `atelier_author` role; SHA-256 is integrity, not approval. | Forma rejects multi-statement bodies and expressions and non-type `pg_type` strings at compile (Task 5); the operator still selects `--project` and `--channel` explicitly; signed revisions or a separate approver role are deferred to `M8.1`. |"
    *   Location: `Review Focus #5`, line 92 — insert before "*(Pinned in Tasks 5 and 6.)*"
    *   Change: " A revision whose query `sql_body`, `check`, or `default` carries more than one statement, or whose `pg_type` is not a bare type name, must fail closed at compile."
    *   Location: `Task 5` Files (lines 333–336)
    *   Change: add `Modify: crates/forma/src/linter.rs`, `Modify: crates/forma/src/package.rs`, `Modify: crates/forma/src/ir.rs`, `Modify: Cargo.lock`
    *   Location: `Task 5` Interfaces, Produces
    *   Change: add `pub(crate) fn is_bare_pg_type(s: &str) -> bool` in `crates/forma/src/ir.rs` (the regex above).
    *   Location: `Task 5 Step 1`, new test 3 in the `crates/forma` test modules
    *   Change: "`forma_rejects_author_sql_breakouts`: (a) `lint_sql("query.x", "SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1")` yields a `ParseError` violation containing `exactly one SQL statement`; (b) `lint_check_expr("domain.x.check", "true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` yields the same; (c) `FormaPackage::compile_ir` rejects a `query.sql_body` of `INSERT INTO t VALUES (1)` with `must be a single SELECT`; (d) `FormaIR::validate` rejects `type = "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --"` with `invalid pg_type`; (e) a column `default = "0; DROP TABLE t"` fails `compile_ir` with `exactly one SQL statement`; (f) `is_bare_pg_type` accepts `text`, `uuid`, `numeric(12,2)`, `character varying (160)`, `timestamp with time zone`, `text[]`, `tstzrange` and rejects any string containing `;`, `-`, `'`, `"`, or `.`."
    *   Location: `Task 5 Step 3`, new sub-step before the `compile_and_verify_atelier_revision` bullet
    *   Change: "Harden `crates/forma` (no API change): in `linter.rs::lint_sql`, after `Ok(stmts)`, push `LintViolation { kind: LintViolationKind::ParseError, context, detail: format!("expected exactly one SQL statement, found {}", stmts.len()) }` when `stmts.len() != 1`; in `package.rs::compile_ir`, require each `query.sql_body` to parse to one `Statement::Query` (else `ParseError` with ``query `{name}` sql_body must be a single SELECT``) and extend the `lint_check_expr` loop to every column, sidecar and command-param `default`; in `ir.rs::validate`, reject any domain, column, sidecar or param `pg_type` failing `is_bare_pg_type`."
    *   Location: `Task 5 Step 4`, Run
    *   Change: "`cargo test -p pgaaf-bin-dba-ops -p pgaaf-forma` plus the three `cargo run -p pgaaf-forma --bin forma -- check --drift …` commands already in `.github/workflows/ci.yml:31-33`" — Expected: `test result: ok.` and zero drift for `ledgerdesk`, `atelier`, `b3zl` (satisfies Gate `G5`).
    *   Location: `Task 6 Step 1`, test 1 — add
    *   Change: "`POST /v3/commands/atelier.register_revision` with the `hostile` `sql_body` → `400 Bad Request` and zero new `atelier.model_revision` rows; `POST /web/apps/atelier/preview` with the same TOML → `valid == false` and a diagnostic containing `exactly one SQL statement`."

---

## 🟡 Major

### [Issue A-2] [`egm-comprehension` + `egm-design` + `egm-implementation-readiness` + `egm-structural`] - Severity: Major
*   **Affected Scope:** [Lines 5–60](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L5-L60) (`Goal` through `Global Constraints`), [Line 368](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L368) (`Task 5`), [Lines 394–403](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L394-L403) (`Task 6`)
*   **Discrepancy Description:** Project-specific vocabulary is used with no definition or link: "Leaf Consumer App" (versus *Leaf Surface Crate*), three digest names with no statement of what is hashed, four ADR numbers with no title, `SurfaceBackend`, how authorized commands derive from `DiscoveryEnvelope`, three names for one causal token, Apply Gate 1/2, and the Task 6 harness prerequisites. Separately, Task 5 assumes an operator prerequisite that appears only as a test-seeding step: the `--atelier-dsn` session's `SYSTEM_USER` must already be bound in `runtime.principal_bindings`.
*   **Rationale:** `GLOSSARY.md` defines *Causal Token*, *Surface Discovery Envelope*, *FormaPackage* and *Leaf Surface Crate* but none of the rest. `runtime.principal_bindings.system_user_dn` is `UNIQUE` (`sql/kernel/02_runtime_schema.sql:35`), so one operator login maps to one `(tenant_id, app_instance_id)` — an operational ceiling. Tier 1 defaults to `127.0.0.1:55432`, not the `5432` in `AGENTS.md` (`crates/conformance/src/lib.rs:16-23`). The digest is computed, never declared: `FormaPackage::compile_ir` calls `ir.ir_sha256(COMPILER_VERSION)` (`crates/forma/src/package.rs:102`, `ir.rs:594-601`).
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Comprehension gaps are not contested. Each gloss is one clause and helps the human operator, not only a zero-context reviewer.
*   ***Proposed Edit:**
    *   Location: after the `**Spec & References:**` line (line 9) — insert a Terms block
    *   Change:
        "> **Terms:** *Leaf Surface Crate* = a zero-DB-driver surface crate under `crates/surfaces/*` that depends only on `pgaaf-foundation` (`A7`). *Consumer app* = a first-party schema compiled as a `DomainModule` (`desk`, `atelier`, `b3zl`). `SurfaceBackend` = the `#[async_trait]` in `pgaaf-foundation` that every surface calls; `Web` holds `PgGatewayBackend` in-process, TUI and Desktop go through their `TuiClient`/`DesktopClient` HTTP wrappers (the "raw" methods). `DiscoveryEnvelope` (`A5`) = the versioned result of `discover_surface()` listing only contracts the caller's `FORCE RLS` roles can see; `operations[]` carry `contract_id`, `schema`, `primitive` (`command` or `query`) and `args`. Digests: `forma_ir_sha256` == `FormaPackage.manifest.package_sha256`, computed by `FormaPackage::compile_ir` over the canonical IR plus `COMPILER_VERSION` and never declared in TOML; `expected_sha256` on a preview request is the author's optional expectation (empty skips the comparison). Causal token = the `(TLI, LSN)` watermark (`GLOSSARY.md`); `RawQueryResult.observed_token` carries it and `X-Pg-After-Token` is its wire header. Apply Gate 1 asserts `count(runtime.contract_metadata) == count(runtime.v_contract_realization)` (zero orphan contracts); Apply Gate 2 asserts `plpgsql_check_function` reports zero errors for `plpgsql` functions in `runtime` and the target schema. `Atelier` model: a project (with `target_schema`) owns revisions (TOML plus digest) and release windows (`active_during`, `channel`). Roles: `desk_viewer`/`desk_operator`, `atelier_viewer`/`atelier_author`, `b3zl_viewer`/`b3zl_operator`. ADRs are recorded in `docs/03-research/0304-v2-adr-survival-and-elimination-matrix.md`: `ADR-022` side-by-side `Atelier` self-upgrade, `ADR-032` machine-readable compatibility reports, `ADR-033` independent migration and rollback compatibility, `ADR-044` no `Forma` runtime service in `Strata` deployments."
    *   Location: `Goal`, line 5
    *   Change: "`B3ZL` (first-party Leaf Consumer App)" → "`B3ZL` (first-party consumer app)".
    *   Location: `Global Constraints`, `dba-ops` isolation bullet (line 56) — append sub-bullet
    *   Change: "Operator prerequisite: the `--atelier-dsn` session's `SYSTEM_USER` value must already be bound in `runtime.principal_bindings.system_user_dn` to the deploying `(tenant_id, app_instance_id, principal_id)`; without that binding every Atelier read returns zero rows under `FORCE RLS`."
    *   Location: `Risks & Limits`, new row
    *   Change: "| **Direct-operator binding ceiling** | `runtime.principal_bindings.system_user_dn` is `UNIQUE`, so one operator login maps to one tenant and app instance. | Cross-tenant deploys require a rebinding write by an administrator before `apply-atelier`. |"
    *   Location: `Task 6` Interfaces (line 394) — append
    *   Change: " Harness prerequisite: Tier 1 defaults to `127.0.0.1:55432` and the standby to `55433` (`PGAAF_PRIMARY_DSN`/`PGAAF_STANDBY_DSN` override — `crates/conformance/src/lib.rs:16-23`); start it with `docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait`."
    *   Location: one-line axiom gloss — move the parenthetical axiom list now at line 49 up so it precedes `Non-Goals` (it currently defines `A4`/`A5` after their first use at lines 22–23).

### [Issue A-3] [`egm-codebase-details` + `egm-design` + `egm-structural` + `egm-style` + `egm-implementation-readiness`] - Severity: Major
*   **Affected Scope:** [Line 59](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L59), [Line 82](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L82) (`Risks & Limits`), [Lines 367–377](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L367-L377) (`Task 5`)
*   **Discrepancy Description:** The reserved-schema list omits `b3zl` and any other compiled `DomainModule` schema, and the Risks claim "deploying a v2 revision to an already-deployed schema rolls back cleanly" is not enforced. Forma emits `CREATE SCHEMA IF NOT EXISTS`, `CREATE OR REPLACE FUNCTION` and `contract_metadata … ON CONFLICT DO NOTHING`; only `CREATE DOMAIN` and `CREATE TABLE` collide. A different-SHA package with disjoint object names commits, appends a second `runtime.schema_migrations` row, and the next gateway start fails closed.
*   **Rationale:** `runtime.schema_migrations` is `UNIQUE (package_sha256)` only (`sql/kernel/02_runtime_schema.sql:707-714`) and `verify_schema_hash` reads the newest row per schema (`crates/strata/src/lib.rs:290-296`; `crates/bin/gateway/src/lib.rs:98-106`). The parenthetical "without `IF NOT EXISTS`" is true only for entity tables (`crates/forma/src/codegen_sql.rs:1676`).
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** One probe closes the hole for every schema, compiled or not, on both apply paths — so `b3zl` does not need reserving and the idempotent re-apply test stays possible.
*   ***Proposed Edit:**
    *   Location: `Task 5 Step 3`, `apply_compiled_sql_units` bullet (line 368) — replace the single "already applied" probe with
    *   Change: "Before `BEGIN;` (outside the DDL transaction) run the occupancy probe `SELECT btrim(package_sha256) FROM runtime.schema_migrations WHERE schema_name = $1 ORDER BY migration_seq DESC LIMIT 1`: a row equal to `package_sha256` short-circuits to `Ok(format!("dba-ops migrate apply ok: schema={schema} sha256={package_sha256} (already applied)"))` without executing any unit; a row with a different digest fails closed with `Err(format!("schema '{schema}' is already deployed with package_sha256 {other}; in-place upgrades are deferred to M8.1"))`; no row proceeds. The probe serves both `migrate apply --package DIR` and `apply-atelier`."
    *   Location: `Risks & Limits`, row 3 (line 82) — replace the Mitigation cell with
    *   Change: "Wave 5 supports greenfield creation and exact-SHA idempotent re-apply only; the occupancy probe refuses a different-SHA revision for an occupied schema before `BEGIN;`. Collision-based rollback alone is insufficient: only `CREATE DOMAIN` and entity `CREATE TABLE` collide, so a package with disjoint object names would commit and append a newer `runtime.schema_migrations` row that `verify_schema_hash` reads first, failing the next gateway start."
    *   Location: `Global Constraints`, `dba-ops` bullet (line 59) — append
    *   Change: " Refuse an occupied `target_schema` (any `runtime.schema_migrations` row with a different `package_sha256`) before `BEGIN;`."
    *   Location: `Review Focus #5` (line 92) — add "occupied target schema with a different SHA" to the enumerated failures.

### [Issue A-4] [`egm-style` + `egm-zoom-out`] - Severity: Major
*   **Affected Scope:** [Line 83](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L83) (`Risks & Limits`), [Lines 171–172](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L171-L172) (`Task 2 Step 1`)
*   **Discrepancy Description:** The "Wide-schema rendering" row asserts a TUI mitigation ("renders compact columns") and a verification ("to be verified at `60x20` in Task 2") that no task implements. `render_generic_app` gives every column `Constraint::Fill(1)` and renders cells verbatim (`crates/surfaces/tui/src/ui.rs:551-558`); Task 2 adds no width logic and its only `60x20` test checks footer hints.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Calibrating is cheaper and more honest than inventing a compaction algorithm. ratatui already clips cells to their column, which is the property that matters.
*   ***Proposed Edit:**
    *   Location: `Risks & Limits`, row 5 (line 83) — Mitigation cell
    *   Change: "ratatui `Table` clips each cell to its `Constraint::Fill(1)` column width, so wide schemas truncate cell text at the terminal edge without overflowing adjacent cells; Wave 5 adds no column compaction. Task 2 Step 1 pins a `60x20` render of an 8-column `catalog` view. Slint applies cell text elision (`overflow: elide`) to the same end."
    *   Location: `Task 2 Step 1` — add test 3
    *   Change: "`generic_app_view_renders_wide_schema_without_overflow_at_60x20`: with `TestBackend::new(60, 20)` and a `GenericAppView` of 8 headers and 2 rows, `render_generic_app` returns without panic and no footer token (`[Tab] switch`, `[c] command`) is clipped."

### [Issue A-5] [`egm-structural` + `egm-codebase-details` + `egm-design` + `egm-style` + `egm-implementation-readiness`] - Severity: Major
*   **Affected Scope:** [Line 88](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L88) (`Review Focus #1`), [Lines 100–147](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L100-L147) (`Task 1`), [Lines 288–292](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L288-L292) (`Task 4 Step 1`)
*   **Discrepancy Description:** Review Focus #1 says the RBAC failure is "Pinned in Tasks 1, 4, and 6", but Task 1 specifies no unauthorized-role test and line 142 defers RBAC to Task 6 without recording the deviation. Ticket `S-1031` and spec Seam 1 require a gateway-module `403 Forbidden` unit test, and `GATES.md` titles `G1` "Gateway Atelier RBAC unit tests pass". A mismatched `Origin` is also untested (line 291 covers only a missing one).
*   **Rationale:** `verify_contract_roles` is DB-bound (`crates/bin/gateway/src/backend.rs:192-231`), so the 403 path cannot be unit-tested as written — but its decision is the inline predicate at `backend.rs:221`.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Lifting the one-line predicate into `registry.rs` gives a true unit test without a database, keeps the live check identical, and makes the `G1` title honest.
*   ***Proposed Edit:**
    *   Location: `Task 1` Files (line 103) — parenthetical becomes "(`PgGatewayBackend::preview_forma_revision`; `verify_contract_roles` delegates its role predicate)"
    *   Location: `Task 1` Interfaces, Produces — add
    *   Change: "`pgaaf_bin_gateway::registry::roles_allow(required_roles: &[String], caller_roles: &[String]) -> bool` (`required_roles.is_empty() || required_roles.iter().any(|r| caller_roles.contains(r))`, lifted verbatim from `backend.rs:221`; `verify_contract_roles` calls it)."
    *   Location: `Task 1 Step 1`, item 2 — add test `roles_allow_enforces_atelier_viewer_or_author` in `crates/bin/gateway/src/registry.rs`
    *   Change: "(`["atelier_viewer","atelier_author"]`, `["desk_viewer"]`) → `false`; (…, `["atelier_author"]`) → `true`; (…, `["atelier_viewer"]`) → `true`; (`[]`, `["desk_viewer"]`) → `true`."
    *   Location: `Task 1 Step 5`, Expected — "(satisfies Gate `G1`: preview unit tests plus the RBAC role predicate)"
    *   Location: `Review Focus #1` (line 88) — replace "*(Pinned in Tasks 1, 4, and 6.)*" with "*(Pinned in Tasks 1, 4, and 6: role-predicate unit test, route-level CSRF and RBAC tests, live PG 19 RBAC.)*"
    *   Location: `Task 4 Step 1`, test 4 — add
    *   Change: " Cookie-authenticated `POST /web/apps/atelier/preview` with a mismatched `Origin` → `403 Forbidden`."
    *   Location: `Task 6 Step 1`, test 1 — add
    *   Change: " `POST /web/apps/atelier/preview` as `atelier_viewer` → `200 OK` (pins the `atelier.list_projects` RBAC coupling the risk row names)."

### [Issue A-6] [`egm-structural` + `egm-zoom-out` + `egm-codebase-details` + `egm-design` + `egm-implementation-readiness`] - Severity: Major
*   **Affected Scope:** [Line 92](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L92) (`Review Focus #5`), [Lines 347–378](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L347-L378) (`Task 5`), [Lines 407–413](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L407-L413) (`Task 6 test 3`)
*   **Discrepancy Description:** Review Focus #5 says its failures are "Pinned in Tasks 5 and 6", but four have no test anywhere: a privileged `--atelier-dsn` (the only runtime `A2` assertion in the feature), `target_schema` mismatch, the whole `--revision` selector path, and an RLS-scoped read of a foreign-tenant project. The selection logic sits in the async, database-bound `cmd_migrate_apply_atelier`, which Task 5 never unit-tests; `G5` and ticket `S-1035` require "revision selection" unit tests.
*   **Rationale:** Without these, the assertions at line 372 could be deleted without any gate failing.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Two tiny pure functions make selection and the target-schema check unit-testable; the rest are one negative spawn each in Task 6 with DSNs the harness already holds. The ambiguous-channel case cannot be produced through `atelier.publish_release` (it rejects overlapping windows per channel — `wave4_consumer_apps.rs:504-532`), so it is covered at unit level only.
*   ***Proposed Edit:**
    *   Location: `Task 5` Interfaces, Produces — add
    *   Change: "`pick_release_revision(windows: &[(Uuid, String)], channel: &str) -> Result<Uuid, String>` (exactly one `(revision_id, channel)` row for `channel`, else `Err("no active release window on channel '{channel}'")` or `Err("ambiguous active release windows on channel '{channel}': {n} match")`) and `ensure_target_schema(project_target: Option<&str>, package_schema: &str) -> Result<(), String>` (`None` → `Err("project has no target_schema")`; mismatch → `Err("project target_schema '{t}' does not match package schema '{s}'")`)."
    *   Location: `Task 5 Step 1` — add test 3
    *   Change: "`pick_release_revision_and_ensure_target_schema_fail_closed`: zero rows → `Err` containing `no active release window`; two rows on the channel → `Err` containing `ambiguous`; one row → `Ok(revision_id)`; `ensure_target_schema(Some("b3zl"), "inventory")` → `Err` containing `does not match`; `(None, "inventory")` → `Err` containing `no target_schema`; `(Some("inventory"), "inventory")` → `Ok(())`."
    *   Location: `Task 5 Step 3` — wire both functions into `cmd_migrate_apply_atelier` steps 4 and 6; specify the privilege error string
    *   Change: `Err("--atelier-dsn must be a non-superuser, non-bypassrls role that is not a member of pgaaf_migration_owner")`
    *   Location: `Task 6 Step 1`, test 3 — add negative spawns, each asserting non-zero exit and an unchanged `runtime.schema_migrations` row count
    *   Change: "(i) `--atelier-dsn` = superuser DSN → stderr contains `non-superuser`; (ii) a second project whose `target_schema` is `catalog`, pointed at the `inventory` revision → stderr contains `does not match`, before any `--dsn` connect; (iii) `--project` = a project created in another tenant and app instance (a second `atelier_author` JWT) → non-zero exit before any `--dsn` connect (RLS-scoped read fails closed)."

### [Issue A-7] [`egm-implementation-readiness` + `egm-design` + `egm-style` + `egm-zoom-out` + `egm-structural` + `egm-codebase-details`] - Severity: Major
*   **Affected Scope:** [Line 116](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L116), [Line 123](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L123) (`Task 1`), [Line 318](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L318) (`Task 4`)
*   **Discrepancy Description:** `json_to_generic_table` is specified as "preserving first-row object key order". `serde_json` is locked without `preserve_order`, so keys iterate lexicographically — and both implementations it replaces take the union of keys across all rows (`crates/surfaces/tui/src/ui.rs:83-92`; `crates/surfaces/web/src/views.rs:335-344`). A literal reading would silently drop columns or tempt an implementer to enable `preserve_order` workspace-wide.
*   **Rationale:** The existing test pins alphabetical order for a payload written in a different order (`crates/surfaces/tui/src/lib.rs:212`).
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** A few words fix it; the heterogeneous-row case is the one that would otherwise regress.
*   ***Proposed Edit:**
    *   Location: `Task 1` Interfaces, line 116 — replace the parenthetical with
    *   Change: "(projects a JSON array or `{"items"|"rows": [...]}`: headers are the union of keys across all object rows in `serde_json::Map` iteration order — lexicographic, because `preserve_order` is not enabled in this workspace and must not be; missing or `Null` values render as `"-"`; non-object items are skipped; empty or non-array payloads return empty vectors)"
    *   Location: `Task 1 Step 1`, item 1 — add to the helper test
    *   Change: " a heterogeneous payload `[{"b":1},{"a":2}]` → headers `["a","b"]`, rows `[["-","1"],["2","-"]]`"

### [Issue A-8] [`egm-zoom-out` + `egm-codebase-details`] - Severity: Major
*   **Affected Scope:** [Lines 20–26](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L20-L26) (`Non-Goals`), [Lines 113–137](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L113-L137) (`Task 1`)
*   **Discrepancy Description:** Task 1 makes `pgaaf-foundation` the canonical home for argument parsing, coercion and table projection, but only the Web copies migrate. `cli::operation_arg_specs` and `cli::coerce_arg_value` (`crates/surfaces/cli/src/lib.rs:329,420`), `mcp::operation_to_mcp_tool` (`crates/surfaces/mcp/src/lib.rs:1119`) and `http::openapi` (`crates/surfaces/http/src/openapi.rs:6,38`) keep private parsers — the CLI one lenient (`serde_json::from_str(...).unwrap_or(String)`), against `CODING_STANDARDS.md` §2.
*   **Rationale:** After Wave 5 the workspace has five parsers of `DiscoveredOperation::args`. The likely reason to defer is ticket ownership — which is exactly why it should be declared.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Pulling three more crates into Task 1 breaks the disjoint-ownership design of this plan. Declaring the limit and filing a follow-up is the honest minimum.
*   ***Proposed Edit:**
    *   Location: `Non-Goals` — add
    *   Change: "- **No Wave 5 deduplication of sibling arg parsers:** `crates/surfaces/{cli,mcp,http}` keep their own `DiscoveredOperation::args` parsers and coercers (`cli::operation_arg_specs`, `cli::coerce_arg_value`, `mcp::operation_to_mcp_tool`, `http::openapi::parse_pg_args_to_json_schema`). They sit outside every Wave 5 ticket's owned paths; delegating them to the `pgaaf-foundation` helpers is a follow-up ticket."
    *   Location: `Task 6 Step 4` (Handoff) — add
    *   Change: " File the follow-up ticket to delegate `cli`, `mcp` and `http` arg parsing to `pgaaf-foundation`."

### [Issue A-9] [`egm-codebase-details` + `egm-implementation-readiness` + `egm-comprehension` + `egm-style` + `egm-zoom-out` + `egm-structural` + `egm-design`] - Severity: Major
*   **Affected Scope:** [Lines 161–199](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L161-L199) (`Task 2` Interfaces, Steps 1, 3–4)
*   **Discrepancy Description:** `GenericAppView` gains `authorized_commands` and `discovered_schemas` with no element types, no derivation rule, and no statement that they survive the rebuilds every SSE refresh, `Tab` and `r` trigger (`from_json_array` builds a fresh view each time, so `[c] command` would vanish after the first refresh). It is unstated whether `Tab`/`c`/`r` re-discover or read a retained envelope (`run_interactive` keeps `envelope` as a local — `crates/surfaces/tui/src/client.rs:648`), whether `[c]` does anything on `desk`, what a non-matching delta updates, and Task 2 has no test for the SSE skip.
*   **Rationale:** `parse_operation_args` needs `DiscoveredOperation.args`, so `Vec<String>` and `Vec<DiscoveredOperation>` lead to different code — a Zero-Decision Rule violation.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 2` Interfaces, Produces (line 165) — add
    *   Change: "`pub fn sse_refresh_decision(payload: &Value, active_schema: &str) -> SseRefreshDecision` (`Refresh` or `Skip`), a pure wrapper over `sse_payload_matches_schema` that `run_interactive` calls."
    *   Location: `Task 2 Step 3` (line 184) — replace the first bullet with
    *   Change: "Extend `GenericAppView` with `#[serde(default)] pub authorized_commands: Vec<DiscoveredOperation>` (the retained envelope's operations with `op.schema == view.schema && op.primitive == "command"`, sorted by `contract_id`), `#[serde(default)] pub discovered_schemas: Vec<String>` (copied from `envelope.discovered_schemas()`), and `#[serde(skip)] pub command_prompt: Option<CommandPromptState>`; `GenericAppView::from_json_array(schema, list_contract_id, payload, envelope: &DiscoveryEnvelope)` takes the envelope so every rebuild re-derives both lists and carries over an open `command_prompt`, projecting JSON responses via `pgaaf_foundation::json_to_generic_table`."
    *   Location: `Task 2 Step 4` — add bullets
    *   Change: "`TuiState` gains `pub envelope: DiscoveryEnvelope`; `Tab`, `BackTab` and `c` read it and only `r` re-discovers and replaces it. `c` is a no-op on `desk` (the `LedgerDesk` view exposes no `authorized_commands`; `S-1032` scopes the picker to non-`desk`). A non-matching delta still sets `sse_status = Connected` and stores its `causal_token`; only the list re-query and view rebuild are skipped."
    *   Location: `Task 2 Step 1` — add test 4
    *   Change: "`tui_skips_cross_schema_sse_delta`: `sse_refresh_decision(desk_delta, "catalog") == Skip` and `(catalog_delta, "catalog") == Refresh`; the `60x20` fixture envelope carries two schemas because `[Tab] switch` renders only when `discovered_schemas.len() > 1`."

### [Issue A-10] [`egm-implementation-readiness` + `egm-codebase-details`] - Severity: Major
*   **Affected Scope:** [Line 165](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L165), [Lines 172–188](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L172-L188) (`Task 2`)
*   **Discrepancy Description:** The payloads of `CommandPromptState::{SelectCommand, InputArgs}` are undefined and the plan offers an either/or ("each retaining `error: Option<String>` or exposing `set_error`"). The test-first step must already construct `InputArgs` with fields named `input` and `error`.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 2` Interfaces, line 165 — replace with
    *   Change: "`CommandPromptState` (`#[derive(Debug, Clone, PartialEq, Eq)]`): `SelectCommand { commands: Vec<DiscoveredOperation>, selected: usize, error: Option<String> }` and `InputArgs { contract_id: String, args: Vec<CommandArgSpec>, arg_index: usize, input: String, collected: Vec<(String, Value)>, error: Option<String> }`; `PromptAction` (`#[derive(Debug, Clone, PartialEq, Eq)]`): `Continue | Cancel | Submit { contract_id: String, payload: Value }`; `CommandPromptState::set_error(&mut self, msg: String)` and `handle_key(&mut self, code: KeyCode) -> PromptAction`. A zero-argument command submits `json!({})`."

### [Issue A-11] [`egm-codebase-details` + `egm-implementation-readiness` + `egm-design`] - Severity: Major
*   **Affected Scope:** [Lines 165–197](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L165-L197) (`Task 2`)
*   **Discrepancy Description:** "`Tab`/`Shift-Tab`" leaves Shift+Tab detection to the implementer. crossterm 0.28 reports Shift+Tab as `KeyCode::BackTab`; the loop matches on `key.code` only (`crates/surfaces/tui/src/client.rs:774-776`) and never reads `KeyModifiers`, so a `Tab` + `SHIFT` match would never fire. No test covers cycling.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 2` Interfaces, Produces — add
    *   Change: "`pgaaf_surface_tui::next_schema(schemas: &[String], active: &str, reverse: bool) -> Option<String>` (wraps around; `None` when `schemas.len() < 2` or `active` is absent)."
    *   Location: `Task 2 Step 1` — add test
    *   Change: "`next_schema_cycles_forward_and_reverse`: for `["a", "b"]`, forward from `a` gives `b` and reverse from `b` gives `a`; for `["a"]` the result is `None`."
    *   Location: `Task 2 Step 4`, "Schema switching" bullet (line 197) — replace the key names with
    *   Change: "cycle on `KeyCode::Tab` and reverse on `KeyCode::BackTab` (crossterm 0.28 reports Shift-Tab as `BackTab`, never as `Tab` + `SHIFT`); both call `next_schema(&state.envelope.discovered_schemas(), &active_schema, reverse)`"

### [Issue A-12] [`egm-codebase-details`] - Severity: Major
*   **Affected Scope:** [Lines 184–256](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L184-L256) (`Task 2 Steps 3–4`, `Task 3 Step 4`)
*   **Discrepancy Description:** Nothing says that an active-schema refresh preserves in-progress command input. In the TUI a matching SSE delta rebuilds the view and discards the open prompt and typed arguments; on Desktop, `apply_discovery` "recomputes `discovered_commands`/`selected_command`" and the shared refresh helper serves SSE deltas, resetting the ComboBox mid-edit. The plan gives exactly this protection to Web and none to the other two surfaces.
*   **Rationale:** `crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs:50-68` calls `sync_state_async` after every SSE message, including cross-schema ones.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Global Constraints`, new bullet after line 55
    *   Change: "- **Draft preservation across live refreshes:** TUI — while `command_prompt.is_some()`, a delta updates `causal_token` and `sse_status` only and skips the view rebuild; after any rebuild an open `command_prompt` is re-attached (Task 2). Desktop — while `show_command_bar` is true, the refresh helper never syncs `command-payload-json`, `selected-command` or `discovered-commands` (Task 3). Web — `#atelier-preview-form` and `#atelier-preview-result` sit outside `#app-region` (Task 4)."
    *   Location: `Task 2 Step 4` and `Task 3 Step 4` — one-line references to that bullet.

### [Issue A-13] [`egm-codebase-details` + `egm-design`] - Severity: Major
*   **Affected Scope:** [Line 195](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L195) (`Task 2`), [Line 249](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L249) (`Task 3`)
*   **Discrepancy Description:** "else the first discovered schema" and "falls back to `discovered_schemas[0]`" index an empty `Vec` when discovery returns zero visible operations — which `discover_surface` does return under `FORCE RLS` — contradicting the plan's own line 50 ("without panicking").
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 2 Step 4`, Initial schema resolution (line 195) — prepend
    *   Change: "If `envelope.discovered_schemas()` is empty, return `Err("no visible schemas for this principal")` from both `run_interactive` and `run_smoke`. "
    *   Location: `Task 3 Step 4`, `apply_discovery` (line 249) — append
    *   Change: " When `discovered_schemas` is empty, leave `active_schema` unchanged and set `status_message = "No visible schemas"`."

### [Issue A-14] [`egm-implementation-readiness` + `egm-style`] - Severity: Major
*   **Affected Scope:** [Lines 224–254](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L224-L254) (`Task 3` Interfaces, Step 4)
*   **Discrepancy Description:** `DesktopState` gains no declared fields, and "`sync_to_window` projects all new properties" includes `selected-command` and `command-payload-json`, which are user-edited window state: executed literally, each frame resets the ComboBox and wipes the typed payload. `DesktopState` has no `operations` field today (`crates/surfaces/desktop-slint/src/lib.rs:36-45`), so "retains `operations`" is also wrong.
*   **Rationale:** Slint 1.14.1 resets `current-index` to 0 on every model change *(reviewer-reported)*.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 3 Step 4` (line 248) — replace the `DesktopState` intro with
    *   Change: "`DesktopState` gains `pub active_schema: String` (default `"desk"`), `pub discovered_schemas: Vec<String>`, `pub operations: Vec<DiscoveredOperation>`, `pub discovered_commands: Vec<String>`, `pub selected_command: String`, `pub show_command_bar: bool`, `pub generic_headers: Vec<String>`, `pub generic_rows: Vec<Vec<String>>`. `sync_to_window` never writes `command-payload-json` or `selected-command`, and rebuilds the `discovered-commands` model only when the list differs from the one last synced (Slint resets `current-index` to 0 on every model change); `selected-command` is written only by `select_schema` and `toggle_command_bar`. In `DesktopState`:"
    *   Location: line 249 — "retains `operations`" → "stores `operations`"

### [Issue A-15] [`egm-zoom-out` + `egm-implementation-readiness`] - Severity: Major
*   **Affected Scope:** [Line 17](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L17), [Lines 279–322](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L279-L322) (`Task 4`)
*   **Discrepancy Description:** Task 4 gives `atelier.register_revision` its own `manifest_toml`/`models_toml` textareas and then adds a separate `#atelier-preview-form` with the same two textareas. The plan never says how a previewed draft reaches `atelier.register_revision`; as written the author re-pastes both TOML blobs.
*   **Rationale:** Line 17 frames the gap as "preview before committing"; ticket `S-1036` item 1 requires the preview loop to "commit via `atelier.register_revision`".
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Two defensible designs exist and the choice is yours. **Recommended:** keep two forms — an `atelier_viewer` can preview without holding `atelier_author`, which a single form inside the register dialog cannot offer — and make the handoff explicit. **Alternative:** one form in the register dialog with a second submit button (`formaction="/web/apps/atelier/preview"`, JS intercepts only when `submitter.value == "preview"`); simpler for authors, but viewers lose the preview.
*   ***Proposed Edit (recommended):**
    *   Location: `Task 4 Step 4` (line 322) — append
    *   Change: " Handoff to commit: on the zero-JS path the re-rendered `/web/apps/atelier` page pre-fills the `atelier.register_revision` dialog's `manifest_toml` and `models_toml` textareas with the submitted draft and shows the computed `forma_ir_sha256` in `#atelier-preview-result` next to a 'Register this revision' hint; on the `fetch` path the dialog's textareas are server-rendered from the same submitted values on the next page load. `#atelier-preview-form` is rendered whenever `atelier.list_projects` is discovered, including for `atelier_viewer`."
    *   Location: `Task 6 Step 1`, test 1 — add
    *   Change: " `POST /web/commands/atelier.register_revision` (form-encoded author session) with the previewed TOML, then `GET /v3/queries/atelier.list_revisions` returns a revision whose `forma_ir_sha256` equals the preview digest."
    *   If you prefer the single-form design, say so and Task 4 Step 1 test 3 and Step 4 will be re-specified around `formaction` before anything is applied.

### [Issue A-16] [`egm-implementation-readiness`] - Severity: Major
*   **Affected Scope:** [Lines 303–322](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L303-L322) (`Task 4` Steps 3–4)
*   **Discrepancy Description:** The view refactor is a high-level summary. `render_state_strip` is typed `items: &[WorkItemRow]` (`crates/surfaces/web/src/views.rs:72-77`) and cannot serve generic schemas; the `event: app` fragment function is unnamed; the content and wrapper of `render_atelier_preview_fragment` are unspecified.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 4 Step 4` — add
    *   Change: " Signatures: `pub fn render_state_strip(envelope: &DiscoveryEnvelope, row_count: usize, causal_token: Option<CausalToken>, last_event: &str) -> Markup` (callers pass `items.len()` on `desk`); `pub fn render_app_region(envelope: &DiscoveryEnvelope, schema: &str, list_contract_id: &str, payload: &Value) -> Markup`, returning only the inner `<section class="table-panel">` that `event: app` swaps into `#app-region`; `pub fn render_atelier_preview_fragment(req: &FormaPreviewRequest, res: &FormaPreviewResult) -> Markup`, the inner content of `#atelier-preview-result` (no wrapper): a `valid` badge, `forma_ir_sha256` (or `-` when `None`), `compiled_sql_units`, and a `<ul>` of `diagnostics` — all through maud escaping, never `PreEscaped`."

### [Issue A-17] [`egm-implementation-readiness` + `egm-style`] - Severity: Major
*   **Affected Scope:** [Lines 353–369](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L353-L369) (`Task 5` Steps 1, 3)
*   **Discrepancy Description:** The reserved-schema unit test passes for the wrong reason: line 369 checks the digest before the reserved-schema branch, so a schema-renamed b3zl manifest with the original digest fails at `checksum mismatch` and never reaches the reserved check. `is_safe_ident` is unreachable (`validate_ident` in `FormaIR::validate` already enforces the same charset — `crates/forma/src/ir.rs:619-634`). Error strings are unspecified, and the digest-mismatch message differs between Task 1 (`forma_ir_sha256 mismatch`) and Task 5 (`checksum mismatch`).
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 5 Step 1`, test 2 — replace the reserved-schema and invalid-identifier bullets with
    *   Change: "For each reserved schema (`runtime`, `atelier`, `desk`, `public`, `migration_staging`, `information_schema`, `pg_temp`): rewrite `schema = "b3zl"` to `schema = "<reserved>"` in the manifest text, compile the mutated manifest directly (`FormaIR::load_from_toml_strings` + `FormaPackage::compile_ir`) to obtain its real digest, call `compile_and_verify_atelier_revision` with that digest, and assert `Err` contains `reserved target schema` (the digest check runs first, so the original b3zl digest would fail at the digest check and never reach the reserved branch). The `is_safe_ident` branch is defense in depth and unreachable through `FormaIR::validate`."
    *   Location: `Task 5 Step 3` — specify the error strings
    *   Change: `"forma_ir_sha256 mismatch: expected {expected}, compiled {computed}"` (package digest), `"reserved target schema '{schema}'"`, `"invalid target schema '{schema}'; use lowercase ASCII snake_case"`
    *   Location: `Task 5 Step 1`, test 2, digest bullet — expectation `"checksum mismatch"` → `"forma_ir_sha256 mismatch"`
*   **Applied with one correction (2026-12-15):** the proposal first used `expected_sha256 = ""` to obtain the digest. That shortcut cannot work. `compile_and_verify_atelier_revision` rejects an empty digest before it compiles. The applied text computes the digest directly with `FormaPackage::compile_ir`.

### [Issue A-18] [`egm-zoom-out` + `egm-codebase-details` + `egm-implementation-readiness` + `egm-design` + `egm-style` + `egm-structural`] - Severity: Major
*   **Affected Scope:** [Line 45](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L45) (`File Structure`), [Lines 387–429](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L387-L429) (`Task 6`)
*   **Discrepancy Description:** `ci.yml` runs each wave's conformance suite by explicit name (lines 60–74) and has no Wave 5 step; the workflow is outside the plan's file boundary and `GATES.md`'s `OWNS`. As planned, `G6` is a one-off local run, and the only executable pins for preview RBAC, schema-scoped SSE isolation and `dba-ops` fail-closed never run again.
*   **Rationale:** Wave 4 wired its CI step in a dedicated commit (`a0f303d`).
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** This touches CI, which is a scope decision; the edit is one step mirroring the Wave 4 one.
*   ***Proposed Edit:**
    *   Location: `File Structure` table, Task 6 row (line 45) — Owned Paths add `.github/workflows/ci.yml`
    *   Location: `Task 6` Files — add `Modify: .github/workflows/ci.yml`
    *   Location: `Task 6`, between Steps 2 and 3 — insert "**Step 2b: Wire the Wave 5 conformance step into CI**"
    *   Change: "In `.github/workflows/ci.yml`, directly after the Wave 4 step (lines 72–74), add a step named `Run Wave 5 Interactive Atelier Conformance Matrix (0523)` running `cargo test --package pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1 --nocapture`. The test's nested `cargo run -p pgaaf-bin-dba-ops` builds inside the CI job." Expected: the step passes in the headless job.

### [Issue A-19] [`egm-style` + `egm-codebase-details` + `egm-design` + `egm-implementation-readiness` + `egm-structural`] - Severity: Major
*   **Affected Scope:** [Lines 400–413](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L400-L413) (`Task 6 Step 1`)
*   **Discrepancy Description:** Task 6 under-covers its own ticket and the design doc. The SSE negative assertion is vacuous with an atelier-only principal (`spawn_scoped_event_receiver` already drops events outside `allowed_contracts` — `crates/bin/gateway/src/backend.rs:279-285`); there is no `?schema=b3zl` stream, no cross-tenant assertion, no preview-to-`register_revision` commit, and the `A4` half of the proof is missing (nothing asserts `inventory.*` calls return `404`, that `/web/apps/inventory` renders the inline banner, or that `inventory` is visible to `tui` and `desktop-slint` per 0523 §4.5).
*   **Rationale:** User story 15 and ticket `S-1036` items 1, 2 and 4 require each of these.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 6 Step 1`, test 1, fourth bullet (`GET /web/events?schema=atelier` …) — replace with
    *   Change: "Mint `author_jwt` with roles `["atelier_author", "desk_operator", "b3zl_operator"]` so the backend contract filter does not pre-drop `desk` and `b3zl` events and the route-level schema filter is what is under test. Open `GET /web/events?schema=atelier`; run `desk.create_work_item`, then `b3zl.create_bead`, then `atelier.create_project`; assert no `event: app` and no `event: board` frame arrives before the `atelier` command and that the first `event: app` arrives after it. Open `GET /web/events?schema=b3zl`, run `b3zl.create_bead`, assert `event: app`. Cross-tenant: a JWT for a different `(tenant_id, app_instance_id)` runs `atelier.create_project`; the first stream emits no frame. Commit: see `A-15`."
    *   Location: `Task 6 Step 1`, test 3 — add
    *   Change: " `A4` negative: `POST /v3/queries/inventory.list_items` → `404 Not Found`; `GET /web/apps/inventory` → `200 OK` with the inline uncompiled-schema banner. Visibility: as the gateway role, `SELECT runtime.discover_surface('<surface>', 3, 'all')` includes `inventory.list_items` for `<surface>` in `http`, `tui` and `desktop-slint`."
    *   Location: `Task 6 Step 1`, test 2 — unchanged. The `--schema` CLI flag is pinned by the parser test `cli_parses_tui_schema_flag` (Task 2) and exercised live through `pgaaf_surface_tui::run_smoke`; see `A-28` for the contested CLI-spawn nit.

### [Issue A-20] [`egm-codebase-details` + `egm-implementation-readiness` + `egm-structural` + `egm-comprehension`] - Severity: Major
*   **Affected Scope:** [Lines 407–413](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L407-L413) (`Task 6 test 3`), [Line 50](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L50)
*   **Discrepancy Description:** The `inventory` package is required but no `forma.toml` or `models/*.toml` is given, no registration path, and no release-window range. It must pass `FormaIR::validate`, the 3VL linter and Gate 2, and it must carry `surface_visibility` for `web`, `tui` and `desktop-slint` because the default is `cli`, `http`, `mcp` (`crates/forma/src/ir.rs:246-248`) and `discover_surface` filters on it.
*   **Rationale:** Under the Zero-Decision Rule this is an open authoring task.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The Elephant compiled the fixture below with the real compiler: `forma build ok: sha256=9b4015483fb72247b2ff2da2c4046a8fe5225e41ec971a19cf46c3b96933c1cc`. It emits `01_domains.sql`, `02_tables_rls.sql`, `03_routines_metadata.sql` (no `04_migrations/`), zero plpgsql functions and one `runtime.contract_metadata` row `inventory.list_items` with `required_roles = '{}'`. Gates 1–2 on live PG 19 remain to be proven by the Task 6 run itself. Inline constants keep Task 6's ownership to one file.
*   ***Proposed Edit:**
    *   Location: `Task 6 Step 1`, test 3, second bullet ("Register a project and verified revision …") — replace with the text below
    *   Change:

        Embed the fixture as two constants in `wave5_interactive_atelier.rs`:

        ```toml
        # INVENTORY_MANIFEST_TOML
        [package]
        name = "inventory"
        schema = "inventory"
        forma_ir_version = "3.0"
        rust_crate = "crates/decisions/inventory"
        ```

        ```toml
        # INVENTORY_MODELS_TOML
        [entities.item]
        aggregate_head = true
        columns = [
          { name = "sku", type = "text" },
          { name = "stock", type = "integer", default = "0" },
        ]

        [entities.item.ledger]
        table_name = "item_fact"
        partition_interval = "yearly"
        partitions = [
          { suffix = "2026", from = "2026-01-01 00:00:00+00", to = "2027-01-01 00:00:00+00" },
          { suffix = "2027", from = "2027-01-01 00:00:00+00", to = "2028-01-01 00:00:00+00" },
        ]

        [queries.list_items]
        summary = "List inventory items in the active tenant and app instance."
        required_roles = []
        surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint"]
        mcp_tier = "core"
        resource_key_columns = []
        params = []
        returns = [
          { name = "item_id", pg_type = "uuid" },
          { name = "sku", pg_type = "text" },
          { name = "stock", pg_type = "integer" },
          { name = "ledger_seq", pg_type = "bigint" },
        ]
        sql_body = """
        SELECT
            i.public_id,
            i.sku,
            i.stock,
            i.ledger_seq
        FROM inventory.item i
        ORDER BY i.created_at DESC
        """
        ```

        Register it as `atelier_author` (precedent `crates/conformance/tests/wave4_consumer_apps.rs:409-456, 504-518`): `POST /v3/commands/atelier.create_project` with `{"slug":"inventory","title":"Inventory","target_schema":"inventory"}` → `202`; `POST /v3/commands/atelier.register_revision` with `{"project_id","version_label":"0.1.0","manifest_toml":INVENTORY_MANIFEST_TOML,"models_toml":INVENTORY_MODELS_TOML}` → `202` with `forma_ir_sha256`; `POST /v3/commands/atelier.publish_release` with `{"project_id","revision_id","active_during":"[2026-01-01 00:00:00+00,2027-01-01 00:00:00+00)","channel":"stable"}` → `202` (the gateway casts the text to `tstzrange` — `crates/bin/gateway/src/registry.rs:637`).

    *   Location: `Global Constraints`, line 50 — append
    *   Change: " A freshly deployed package is invisible to `web`, `tui` and `desktop-slint` unless its TOML lists them in `surface_visibility` (the default is `cli`, `http`, `mcp` — `crates/forma/src/ir.rs:246-248`)."

### [Issue A-21] [`egm-style` + `egm-zoom-out` + `egm-implementation-readiness`] - Severity: Major
*   **Affected Scope:** [Line 413](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L413) (`Task 6 Step 1`, test 3)
*   **Discrepancy Description:** "Also run `apply-atelier` for an `Atelier`-registered `b3zl` revision … and verify idempotent re-apply" describes a first apply that cannot happen under the harness the test copies: `Wave4Env::start` applies `05_b3zl_app.sql` and seeds `runtime.schema_migrations` with `B3ZL_IR_SHA256`, so the first `apply-atelier` for `b3zl` hits the short-circuit and never runs the DDL path. 0523 §4.5's "deploying … both `b3zl` and a freshly authored schema" is proven only for `inventory`, and the deviation is unflagged. "`desk`/`atelier`/`b3zl` compiled `DomainModule` execution (`A4`) passes" names no check.
*   **Rationale:** `crates/conformance/tests/wave4_consumer_apps.rs:218-232`.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 6 Step 1`, test 3, last bullet (line 413) — replace with
    *   Change: "Run `apply-atelier --project <b3zl project> --revision <b3zl revision id>`. Because `Wave4Env::start` pre-applies `05_b3zl_app.sql` and seeds `runtime.schema_migrations` with `B3ZL_IR_SHA256` (`wave4_consumer_apps.rs:218-232`), this run proves the `--revision` selector and the exact-SHA short-circuit only (exit `0`, `(already applied)`, no DDL re-executed). It does not prove a `b3zl` DDL apply — a declared deviation from the `b3zl` half of `0523` §4.5; `inventory` carries that proof. Then assert compiled `DomainModule` execution still passes: `POST /v3/commands/atelier.create_project` → `202` and `GET /v3/queries/desk.list_work_items` → `200`."

### [Issue A-22] [`egm-structural` + `egm-zoom-out` + `egm-implementation-readiness` + `egm-design` + `egm-codebase-details`] - Severity: Major
*   **Affected Scope:** [Lines 144–147](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L144-L147), [Line 318](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L318) (`Task 4`), [Lines 260–263](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L260-L263) (`Task 3 Step 5`)
*   **Discrepancy Description:** Tasks 1–5 never run clippy, so lint failures surface at Task 6 Step 3 or in CI, outside the owning task. The Slint crate is outside `default-members`, so neither line 424 nor line 262 lints it under clippy, while `ci.yml:107` does. Deleting `extract_dynamic_rows` also orphans `format_json_cell` (`views.rs:361-369`) and the `BTreeSet` import (`views.rs:5`), which fails `-D warnings`.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Proposed Edit:**
    *   Location: `Task 3 Step 5`, Run → "`cargo test -p pgaaf-surface-desktop-slint && cargo clippy -p pgaaf-surface-desktop-slint --all-targets -- -D warnings && cargo deny check`"
    *   Location: Task 1, 2, 4, 5 "verify pass" commands — append `&& cargo clippy -p <the task's crates> --all-targets -- -D warnings`
    *   Location: `Task 4 Step 4` — append " Delete the now-unused `format_json_cell`, `is_integer_sql_type`, `is_boolean_sql_type` and the `BTreeSet` import in `views.rs` and `router.rs`."

---

## Contested and declined

### [Issue A-23] [`egm-zoom-out`] - Severity: Nit
*   **Affected Scope:** [Lines 30, 84, 142](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L142)
*   **Discrepancy Description:** Replace the `atelier.list_projects` RBAC proxy (pool client, read-only transaction, `verify_contract_roles`, commit, drop, `spawn_blocking`) with a direct check against `AtelierDomainModule::SCOPES`.
*   ***AI Suggestion:*** CONTEST
*   ***Justification:*** Ticket `S-1031` requires the preview to enforce RBAC "against `runtime.contract_metadata` (under `FORCE RLS`)"; `AtelierDomainModule::SCOPES` (`crates/bin/gateway/src/registry.rs:439`) is a compile-time copy that would drift from the live contract's `required_roles`. The decision is recorded in the ticket; the Alternatives row proposed in `N-1` documents it in the plan.
*   ***Proposed Edit:*** none.

### [Issue A-24] [`egm-zoom-out`] - Severity: Nit
*   **Affected Scope:** [Lines 111, 399–402](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L111)
*   **Discrepancy Description:** `FormaPreviewResult` duplicates `VerifiedFormaRevision` (`crates/bin/gateway/src/registry.rs:399-402`); one DTO could serve both callers.
*   ***AI Suggestion:*** CONTEST
*   ***Justification:*** `VerifiedFormaRevision` lives in the gateway crate; `FormaPreviewResult` must live in `pgaaf-foundation` because `crates/surfaces/web` may depend only on `pgaaf-foundation` (`A7`). The two types cannot be shared without breaking the exact-edge test.
*   ***Proposed Edit:*** none.

### [Issue A-25] [`egm-zoom-out`] - Severity: Nit
*   **Affected Scope:** [Line 394](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L394)
*   **Discrepancy Description:** This is the fifth copy of `MockIdp`, `Wave4Env` and `spawn_sse_reader`; `crates/conformance/src/lib.rs` is already the shared helper home.
*   ***AI Suggestion:*** CONTEST
*   ***Justification:*** The duplication is an explicit, recorded decision in the target ("accepted in Wave 5 to keep Task 6 file ownership disjoint"), made in the prior loop. Refactoring four older suites is outside Wave 5's owned paths.
*   ***Proposed Edit:*** none.

### [Issue A-28] [`egm-structural`] - Severity: Nit
*   **Affected Scope:** [Lines 404, 406](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L404-L406)
*   **Discrepancy Description:** `S-1036` item 3 names the `pgaaf tui --smoke --schema` CLI path; the plan calls `run_smoke` directly and CLI dispatch of `schema` is untested.
*   ***AI Suggestion:*** CONTEST
*   ***Justification:*** `cli_parses_tui_schema_flag` (Task 2 Step 1) pins that `--schema` reaches `Commands::Tui { schema }`, the plan's Step 4 wires it into `TuiConfig::schema`, and no conformance suite spawns `pgaaf` through `cargo` today (`grep` of `crates/conformance/tests` finds no `--smoke` spawn), so a CLI harness would be new infrastructure with unspecified login flags. Library-level `run_smoke` is the honest live pin.
*   ***Proposed Edit:*** none.

### [Issue A-26] [`egm-comprehension` + `egm-zoom-out`] - Severity: Nit
*   **Affected Scope:** [Line 3](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L3), [Lines 66–74](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L66-L74), [Lines 110–113](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L110-L113), [Lines 142, 243, 258, 374](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L142)
*   **Discrepancy Description:** The required superpowers skills carry no link; `q1`–`q5` and `A+B` are 0523 labels; `expected_sha256` on the preview request is speculative; `"desk"`-first ordering hard-codes one app's name in a generic helper; pool/transaction choreography and Slint property flags are altitude drops.
*   ***AI Suggestion:*** DECLINE
*   ***Justification:*** Line 3 is the `writing-plans` boilerplate other plans in this layout share; the `q` labels point at 0523 §4 by section; `expected_sha256` and the `"desk"`-first order were deliberate decisions of the prior loop's fixes `A-1` and `A-3`; and this is an implementation plan, where the choreography is the specification. Each is a taste call, not a defect.
*   ***Proposed Edit:*** none.

---

## 🟢 Nit bundles (`PROPOSE FIX`)

### [Issue N-1] Feature-range calibration and prose — Severity: Nit
Sources: comprehension-1-13, -14, -17, -19, -24; style-1-5…-14; zoom-out-1-5, -6; structural-1-9…-11; codebase-details-1-11…-13, -16…-18, -26; implementation-readiness-1-13; design-1-7, -8.
*   **Discrepancy Description / Proposed Edit (line → change):**
    *   L7: "excluded `pgaaf-surface-desktop-slint` GUI crate" → "GUI crate `pgaaf-surface-desktop-slint`, excluded from `default-members`" (it is a workspace member — `Cargo.toml:18`).
    *   L15: "`TUI` and `Desktop-Slint` lack multi-schema discovery, schema switching, …" → "`TUI` and `Desktop-Slint` bind `run_interactive`, `run_smoke` and the desktop refresh loop to `desk`, with no schema switching or capability-gated command invocation for non-`desk` apps (`GenericAppView` and the raw client helpers already exist)".
    *   L16: "updates only `#board-region` for `desk`" → "updates only `#board-region` and `#state-strip` for `desk`" (`views.rs:14`, `router.rs:577`).
    *   L23, L82: drop "initial" from "greenfield initial schema creation".
    *   L30: "four pure, transport-agnostic discovery and projection helpers" → "five pure, transport-agnostic discovery and projection helpers".
    *   L30: split the two 100+-word sentences, and "This preserves `A7` so every Leaf Surface Crate depends only on `pgaaf-foundation`" → "`A7` requires every Leaf Surface Crate to depend only on `pgaaf-foundation`, so the seam lives in `crates/foundation`".
    *   L32, L60, L73: "`--dsn` (`pgaaf_migration_owner`)" → "`--dsn` (a login role that is superuser or a member of both `pgaaf_migration_owner` and `pgaaf_kernel_exec`; generated units `SET LOCAL ROLE` themselves, and `pgaaf_migration_owner` is `NOLOGIN` — `sql/kernel/01_roles_and_extensions.sql:18`)".
    *   L51: add `crates/core-axioms` to the zero-PG-driver list (`crates/conformance/tests/static_dag_and_purity.rs:188-205`).
    *   L53: split the six-constraint bullet into sub-bullets, as the `dba-ops` bullet at lines 56–60 already is.
    *   L53: "(`0513` §6)" → "(`0513` §6 names `#board-region` and the create `<dialog>`; `#app-region` is a Wave 4 element — `views.rs:444`)".
    *   L55: **DROP** "`Validate explicit `GET /web/events?schema=<schema>` against the caller's `DiscoveryEnvelope` (`404 Not Found` if absent).`" — input validation, already specified at L278 and L306.
    *   L55: "preserving exact `policy_epoch` … matching" → "events are accepted only at `event.policy_epoch == auth.policy_epoch`; a higher epoch closes the stream (`backend.rs:298`; `foundation/src/lib.rs:469-471`)".
    *   L61: "Code hygiene & Gates (`G1`–`G8`)" → "Code hygiene & CI gates".
    *   L68–74: append Alternatives rows: "| `Atelier` preview RBAC (`q3`) | `verify_contract_roles("atelier.list_projects")` under `FORCE RLS` | A hard-coded `auth.roles` check drifts from `runtime.contract_metadata` and bypasses the live contract's `required_roles`. |" and "| Preview lint failure (`q3`) | `200 OK` with `valid: false` | A `422` would force the zero-JS path to render a problem document instead of the diagnostics. |" and "| Occupied schema (`q4`) | Occupancy probe before `BEGIN;` | Collision-based rollback lets a disjoint-name package commit and poison `runtime.schema_migrations`. |".
    *   L17: "`3VL`-lint (`3VL`: SQL three-valued logic `NULL`s rejected by `Forma`)" → "`3VL`-lint (`3VL`: SQL three-valued logic; `Forma` rejects constructs that can yield `NULL`, such as `OUTER JOIN` and `CASE` without `ELSE`)".
    *   L212: heading → "… in the `A8` GUI lane", and append to the first sentence of Task 3: "(`A8`: the Slint crate is built and tested only in the separate GUI CI lane, never in the headless default build)".

### [Issue N-2] Task 1 and Task 2 — Severity: Nit
Sources: comprehension-1-22; zoom-out-1-14, -25; implementation-readiness-1-14, -15, -18; design-1-11, -16; codebase-details-1-19, -21, -23.
*   **Discrepancy Description / Proposed Edit (line → change):**
    *   L109, L117: "Produces (used by Tasks 2, 3, 4, and 6)" → "Produces (used by Task 1's `PgGatewayBackend`; Tasks 2, 3 and 4 consume only the `pgaaf_foundation` items, because leaf surfaces cannot import gateway symbols under `A7`)"; and drop "and `6`" from the `preview_atelier_revision_forma` line.
    *   L123, L137: include one argument with a `DEFAULT` clause in the `parse_operation_args` literal (for example `p_stock integer DEFAULT 2`) and assert it is stripped; note parity with `views.rs:262` (also skips a bare `idempotency_key`) and `views.rs:272` (lowercases `sql_type`).
    *   L142: `tx.commit().await?; drop(client);` → `tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?; drop(client);` (no `From<tokio_postgres::Error> for SurfaceError` exists; `backend.rs:344` is the pattern).
    *   L142: gloss "`cid`" as the per-request correlation id (`Uuid::now_v7()`) and "`client`" as the primary pool connection.
    *   L187–188, L196: a `409` policy-epoch error while the prompt is open closes the prompt and calls `state.apply_revocation(err)` like the existing path (`client.rs:719-723`).
    *   L198: gloss "`n`/`a`" as the `desk`-only new-item and assign shortcuts.
    *   L202: state the non-`desk` `SmokeReport` values — `created_work_item_id: None`, `commit_token: None`, `sse_event_received: false`, `sse_event_type: None` — and that non-`desk` smoke proves discovery, the list query and SSE subscription acceptance only (no command, no delta delivery; user story 8's delivery claim is pinned by Task 6 instead).

### [Issue N-3] Task 3 and Task 4 — Severity: Nit
Sources: comprehension-1-25…-28; style-1-19, -21, -22, -23; zoom-out-1-16, -18, -19; structural-1-15, -16; codebase-details-1-24, -25; implementation-readiness-1-19…-24; design-1-17, -18.
*   **Discrepancy Description / Proposed Edit (line → change):**
    *   L224 vs L247: "re-exported alongside `LedgerDeskWindow`, `WorkItemView`, and `RawQueryResult`" → "to be re-exported alongside `LedgerDeskWindow` and `WorkItemView`" (`RawQueryResult` is not re-exported today — `desktop-slint/src/lib.rs:15-19`).
    *   L224: add "Doc-sync: update `0523` §4.2 and ticket `S-1033` from `invoke-generic-command` to `run-generic-command`" (see `N-5`).
    *   L230: "fires the callback with the selected command name and JSON payload string" → "fires the callback with the arguments passed to `invoke_run_generic_command`" (it verifies Slint callback plumbing, not `selected-command` wiring).
    *   L243: state that the schema-switcher buttons and `Invoke` are `enabled: !root.revoked`.
    *   L278, L306: "absent from `DiscoveryEnvelope`" / "absent from `envelope.operations`" → "`!envelope.discovered_schemas().contains(&schema)`".
    *   L278 vs L306: validate an explicit non-empty `schema` (including `desk`) against `discovered_schemas()` and return `404` when absent, so `?schema=desk` on a principal without `desk` cannot idle silently; only an omitted or blank `schema` defaults to `desk`.
    *   L279, L312: **DROP** the `application/json` branch — both callers send `application/x-www-form-urlencoded`, so `handle_atelier_preview` extracts `Form<FormaPreviewRequest>` only and maps other content types to `400`.
    *   L284–292: name the test double — add `PreviewBackend` in `crates/surfaces/web/src/lib.rs` tests overriding `preview_forma_revision` to return a canned `FormaPreviewResult` or `SurfaceError::forbidden` (the existing `FakeBackend` and `MultiSchemaBackend` fall through to the default `404`).
    *   L288–292: add "a body of `256 KiB + 1` byte → `413 Payload Too Large`"; and L312: "`Form` extraction rejections map to `400`; `DefaultBodyLimit` rejections keep axum's `413`".
    *   L302: `coerce_form_value` keeps its key-prefixed error text — `format!("invalid value for '{key}': {msg}")` wrapping the `pgaaf_foundation::coerce_sql_arg_value` error (`router.rs:335-339` today).
    *   L308: on `401`/`403` emit `event: revoked` with a new pure `render_session_lost_fragment(reason: &str)` ("Session unauthorized or forbidden: {reason}. Reload or re-authenticate."); keep `render_revoked_fragment` for real epoch bumps (`409` and `CoalescedEvent::Revoked`), because it prints "policy_epoch advanced to N".
    *   L313, L320: add "diagnostics echo author TOML; they are rendered through maud escaping and never `PreEscaped`".
    *   L318: **DROP** "(noting the intentional `"desk"`-first ordering shift vs. the prior alphabetical `BTreeSet` in `views.rs` if any existing test asserts nav order)" — no web test asserts nav order (`web/src/lib.rs:737-739` checks presence only).
    *   L318: see `A-22` for the orphaned-symbol deletions.
    *   L320: `encodeURIComponent(s)` → `encodeURIComponent(document.body.dataset.schema)`.
    *   L270–272, L319–321: gloss "`variant A`" once — "`render_variant_a_page` is the existing server-rendered `desk` page (`0513` Variant A)"; and re-label the `INLINE_JS` cap as a Task 4 internal constraint, not a Task 6 interface.
    *   L306, L314: gloss `discover(&auth, "web", 3, "all")` as `(auth, surface, major_version, tier)` and "`st`" as the router `State`.

### [Issue N-4] Task 5 — Severity: Nit
Sources: comprehension-1-21, -29, -30; structural-1-17, -18; codebase-details-1-27, -28; implementation-readiness-1-27…-29, -31, -32; design-1-19…-22.
*   **Discrepancy Description / Proposed Edit (line → change):**
    *   L345: `ApplyAtelierArgs` fields — `pub struct ApplyAtelierArgs { pub dsn: String, pub atelier_dsn: String, pub project: Uuid, pub selector: RevisionSelector }`.
    *   L354: the matching digest in the dba-ops tests — dba-ops has no `pgaaf-decision-b3zl` dependency; embed `B3ZL_IR_SHA256` as a test constant copied from `crates/decisions/b3zl/src/generated/mod.rs:6`, and have Task 6 assert it live.
    *   L356: covered by `A-17` (digest error string).
    *   L368: state the behavior change — `migrate apply --package DIR` re-runs of an already-recorded `package_sha256` now exit `0` with `(already applied)` instead of failing on duplicate DDL.
    *   L369: say why `b3zl` is deliberately not reserved — the occupancy probe (`A-3`) refuses a different digest for it.
    *   L374: project, release and revision reads run in one `REPEATABLE READ READ ONLY` transaction.
    *   L374: `active_during` is `tstzrange`, which tokio-postgres cannot decode in this workspace — filter in SQL and select only the columns needed: `SELECT rw.revision_id, rw.channel FROM atelier.list_releases() rw WHERE rw.project_id = $1 AND rw.channel = $2 AND rw.active_during @> pg_catalog.clock_timestamp()` (the gateway casts `::text` at `registry.rs:765`).
    *   L377: "`04_migrations/` holds sidecar backfill scripts executed separately via `dba-ops backfill`" → "`04_migrations/` holds four-phase sidecar scripts (`01_expand`, `02_backfill`, `03_converge`, `04_contract`), applied separately".
    *   L345, L368, L377: gloss "`forma_ir_version`" as `FormaManifest.forma_ir_version` and "core units" as every unit outside `04_migrations/`.
    *   L408: the binding insert runs on the admin (superuser) client — `pgaaf_direct_operator` has only `SELECT` on `runtime.principal_bindings` (`sql/kernel/02_runtime_schema.sql:67-68`; precedent `crates/conformance/tests/tier1_axioms.rs:386-400`).
    *   L408: "(which returns `<auth_method>:<identity>`)" → "(which returns `<auth_method>:<identity>` for password auth and the bare identity under `trust` or `peer`; seed the queried value)".

### [Issue N-5] Task 6, Step 3, Handoff, doc-sync — Severity: Nit
Sources: comprehension-1-15, -32; structural-1-5, -7, -8, -17, -18, -21; zoom-out-1-23, -24; codebase-details-1-29; implementation-readiness-1-35; design-1-25.
*   **Discrepancy Description / Proposed Edit (line → change):**
    *   L1 (front matter): add YAML front matter matching the sibling docs' keys with `type: plan` (`title`, `description`, `status: draft`, `timestamp: 2026-12-15`, `tags: [plan, wave5, tui, desktop-slint, web, sse, atelier, dba-ops]`, `related: [docs/0502, docs/0513, docs/0523]`). Whether `docs/01-contents.md` must also list `superpowers/` stays with you (`A-27`).
    *   L9, task headings: link `S-1031`–`S-1036` to their Linear URLs (from `build/egm_context/wave5-tickets-S-1031-S-1036.md`), as `S-1038` already is.
    *   L36–45: add one line under the table — "Gates: `G1` ← Task 1 · `G2` ← Task 2 · `G3` ← Task 3 · `G4` ← Task 4 · `G5` ← Task 5 · `G6` ← Task 6 Steps 1–2 · `G7`–`G8` ← Task 6 Step 3."
    *   L334, L367: `Cargo.lock` joins Task 5's owned paths (adding `uuid` edits it) — see `A-1`'s table edit.
    *   L420: Step 3 title → "… (`G7` and `G8`)", and note that `G6` also needs the PG 19 harness because line 424 runs every conformance suite; drop the separate `wave4_consumer_apps` re-run at line 425 as redundant with line 424, keeping only the explicit `wave4_b3zl_vocabulary_isolation_from_core` call that satisfies `G6`'s vocabulary clause.
    *   L423–428: `&&`-chain every line of the block so one failure stops the gate.
    *   L431–433 (Handoff): add tracker closeout — "move `S-1031`–`S-1036` to `In Progress` before work starts and close each with a one-sentence decision comment (`docs/agents/issue-tracker.md` §3)" — and the doc-sync list: `0523` §4.2 callback rename (Task 3), `0513` §2.2 now takes `?schema=` (Task 4), `GATES.md` `OWNS` plus the `G1` and `G6` titles (Task 6), and `GLOSSARY.md` entries for `Schema Switcher`, `Forma Preview Seam` and `Atelier Deployment Pull` (the three 0523 §2 terms).

---

## Elephant verification log

**Verified by reading:** `crates/foundation/src/lib.rs` (whole file); `crates/bin/dba-ops/src/main.rs` (whole file); `crates/forma/src/{linter.rs:1-210, package.rs:1-135, ir.rs:56-90, 236-265, 398-655}`; `crates/bin/gateway/src/{backend.rs:155-362, registry.rs:392-445, 755-770, lib.rs:88-112}`; `crates/strata/src/lib.rs:282-301`; `crates/surfaces/tui/src/{ui.rs:50-111, 535-586, client.rs:40-65, 636-795}`; `crates/surfaces/web/src/views.rs:62-103, 326-380`; `crates/surfaces/desktop-slint/src/{lib.rs:14-63, bin/pgaaf-desktop.rs:28-102}`; `crates/conformance/tests/wave4_consumer_apps.rs:196-255, 396-520`; `.github/workflows/ci.yml:22-116`; `sql/kernel/{02_runtime_schema.sql:31-40, 64-69, 707-717, 04_atelier_app.sql:142-251, 426-440, 902-940}`; `GLOSSARY.md`, `CODING_STANDARDS.md`, 0523, `GATES.md`.

**Verified by execution:** `cargo run -p pgaaf-forma --bin forma -- build` on three scratch fixtures in `/tmp/pgaaf-egm-r1-fixture/` — `clean` (the proposed `inventory` fixture), `hostile`, `hostile-type`; all three exited `0`. The two hostile outputs were inspected to confirm the emitted breakout DDL.

**Not verified:** Gates 1–2 for the `inventory` package on live PG 19; Slint `ComboBox` model-reset behavior *(reviewer-reported)*; crossterm `BackTab` *(reviewer-reported, cited to `crossterm-0.28.1/src/event.rs:1035`)*; axum `DefaultBodyLimit` status mapping *(reviewer-reported)*. None of these affect the direction of a fix; each is pinned by a test the fixes add.

**Workspace state (review phase):** the review did not modify the target. `cargo run` wrote only under `target/` (git-ignored) and the scratch directory. The Elephant created `build/egm_context/wave5-tickets-S-1031-S-1036.md` for this loop. The Elephant archived the prior report before it wrote this file. The resolution changed the workspace again. The last bullet below gives that state.

**Resolution notes (2026-12-15):**

- **Operator decision:** "auto accept". The Elephant applied all 27 `PROPOSE FIX` issues to the target.
- **Applied in the recommended form:** `A-1` (Blocker) with the three compiler checks in `crates/forma`. That form also adds the Risks row, the Review Focus clause, the tests and the Task 6 pins. `A-15` as the two-form handoff to commit. `A-18` with the new CI step.
- **Closed:** `A-27`. A read-only Linear lookup confirmed `S-1037`.
- **Stand with no edit:** `A-23`, `A-24`, `A-25`, `A-28` (`CONTEST`) and `A-26` (`DECLINE`).
- **Deviations from the proposed text at apply time:**
  1. `A-17`. The digest of the mutated manifest comes from `FormaPackage::compile_ir`, not from an empty `expected_sha256`.
  2. `A-1`. Step 3 of Task 5 enumerates every `ParamDef` list, because `codegen_sql.rs` also splices `QueryDef.returns` into `RETURNS TABLE (…)`. The finding named only query bodies, types and defaults.
  3. Task 5 Step 3 lists the digest check before the reserved-schema check. This order matches the original plan and the reserved-schema test.
- **Verified after the fixes, by reading:** `crates/forma/src/package.rs:46-100` (the `lint_check_expr` call sites), `crates/forma/src/ir.rs:112-165, 406, 619-634` (the `ParamDef` lists and `validate_ident` on `package.schema`), `crates/forma/src/linter.rs:70-76`, `crates/forma/src/codegen_sql.rs:469-480`, `crates/bin/gateway/src/registry.rs:637`. The hardening regex accepts all five distinct type strings in `forma/{ledgerdesk,atelier,b3zl}`.
- **Verified after the fixes, by script:** every one of the 120 changed original lines maps to an applied issue. Relative links resolve. Code fences balance. Tables keep their column counts.
- **Closeout prose pass (`ste-lint.py --disable synonym-rotation`):** the target had 200 violations after the fixes and 82 before them. The Wave 5 architecture docs `0523` and `0513` have 0. The Elephant rewrote 108 lines through a line-replacement patch. The target grew from 581 to 726 lines. Result: 0 violations. Seven synonym-rotation findings remain on the full rule set.
- **Preservation checks for that pass:** code spans, links, fenced blocks, headings and checkboxes are identical before and after. The one intended difference is the repair of a broken code span in Task 5. That span contained escaped backticks inside a single-backtick span.
- **Not verified:** Apply Gates 1–2 for the `inventory` package on live PG 19. The tests the fixes add pin each remaining reviewer-reported claim.
- **This report:** `ste-lint.py` reports 259 violations in it, and the Elephant did not rewrite it. The report quotes reviewer findings and pre-fix plan text. The committed predecessor of this artefact class has 42.
- **Workspace state after resolution:** the target changed (untracked file, 726 lines, checksum `ac16f04d7024b503…`). This report also changed (tracked). The ticket snapshot in `build/egm_context/` records the `S-1037` metadata. No `git add`, `git commit` or `git push` ran. The Elephant wrote no Linear ticket.

---

## Traceability Matrix (194 / 194 raw findings mapped)

| Raw finding id | Severity | Consolidated issue |
| --- | :---: | --- |
| `comprehension-1-1` | Major | `A-2` |
| `comprehension-1-2` | Major | `A-2` |
| `comprehension-1-3` | Major | `A-2` |
| `comprehension-1-4` | Major | `A-2` |
| `comprehension-1-5` | Major | `A-9` |
| `comprehension-1-6` | Major | `A-2` |
| `comprehension-1-7` | Major | `A-2` |
| `comprehension-1-8` | Major | `A-2` |
| `comprehension-1-9` | Major | `A-2` |
| `comprehension-1-10` | Major | `A-20` |
| `comprehension-1-11` | Nit | `A-26` |
| `comprehension-1-12` | Nit | `A-2` |
| `comprehension-1-13` | Nit | `N-1` |
| `comprehension-1-14` | Nit | `A-2` |
| `comprehension-1-15` | Nit | `N-5` |
| `comprehension-1-16` | Nit | `N-1` |
| `comprehension-1-17` | Nit | `N-1` |
| `comprehension-1-18` | Nit | `A-2` |
| `comprehension-1-19` | Nit | `N-1` |
| `comprehension-1-20` | Nit | `A-26` |
| `comprehension-1-21` | Nit | `N-4` |
| `comprehension-1-22` | Nit | `N-2` |
| `comprehension-1-23` | Nit | `N-1` |
| `comprehension-1-24` | Nit | `N-1` |
| `comprehension-1-25` | Nit | `N-3` |
| `comprehension-1-26` | Nit | `N-3` |
| `comprehension-1-27` | Nit | `N-3` |
| `comprehension-1-28` | Nit | `N-3` |
| `comprehension-1-29` | Nit | `N-4` |
| `comprehension-1-30` | Nit | `N-4` |
| `comprehension-1-31` | Nit | `A-2` |
| `comprehension-1-32` | Nit | `N-5` |
| `style-1-1` | Major | `A-4` |
| `style-1-2` | Major | `A-5` (also `A-6`, `A-9`) |
| `style-1-3` | Major | `A-19` |
| `style-1-4` | Major | `A-21` |
| `style-1-5` | Nit | `N-1` |
| `style-1-6` | Nit | `N-1` |
| `style-1-7` | Nit | `N-1` |
| `style-1-8` | Nit | `N-1` |
| `style-1-9` | Nit | `N-1` |
| `style-1-10` | Nit | `N-1` |
| `style-1-11` | Nit | `N-1` |
| `style-1-12` | Nit | `N-1` |
| `style-1-13` | Nit | `N-1` |
| `style-1-14` | Nit | `N-1` |
| `style-1-15` | Nit | `A-3` |
| `style-1-16` | Nit | `A-7` |
| `style-1-17` | Nit | `A-17` |
| `style-1-18` | Nit | `A-9` |
| `style-1-19` | Nit | `N-3` |
| `style-1-20` | Nit | `A-14` |
| `style-1-21` | Nit | `N-3` |
| `style-1-22` | Nit | `N-3` |
| `style-1-23` | Nit | `N-3` |
| `style-1-24` | Nit | `A-18` |
| `style-1-25` | Nit | `A-21` |
| `zoom-out-1-1` | Major | `A-8` |
| `zoom-out-1-2` | Major | `A-15` |
| `zoom-out-1-3` | Major | `A-6` |
| `zoom-out-1-4` | Major | `A-18` |
| `zoom-out-1-5` | Nit | `N-1` |
| `zoom-out-1-6` | Nit | `N-1` |
| `zoom-out-1-7` | Nit | `A-23` |
| `zoom-out-1-8` | Nit | `A-4` |
| `zoom-out-1-9` | Nit | `A-9` |
| `zoom-out-1-10` | Nit | `A-26` |
| `zoom-out-1-11` | Nit | `A-24` |
| `zoom-out-1-12` | Nit | `A-26` |
| `zoom-out-1-13` | Nit | `A-7` |
| `zoom-out-1-14` | Nit | `N-2` |
| `zoom-out-1-15` | Nit | `A-26` |
| `zoom-out-1-16` | Nit | `N-3` |
| `zoom-out-1-17` | Nit | `A-22` |
| `zoom-out-1-18` | Nit | `N-3` |
| `zoom-out-1-19` | Nit | `N-3` |
| `zoom-out-1-20` | Nit | `N-4` |
| `zoom-out-1-21` | Nit | `A-25` |
| `zoom-out-1-22` | Nit | `A-21` |
| `zoom-out-1-23` | Nit | `N-5` |
| `zoom-out-1-24` | Nit | `N-5` |
| `zoom-out-1-25` | Nit | `N-2` |
| `structural-1-1` | Blocker | `A-1` |
| `structural-1-2` | Major | `A-5` |
| `structural-1-3` | Major | `A-6` |
| `structural-1-4` | Major | `A-22` |
| `structural-1-5` | Nit | `N-5`, `A-27` |
| `structural-1-6` | Nit | `A-2` |
| `structural-1-7` | Nit | `N-5` |
| `structural-1-8` | Nit | `N-5` |
| `structural-1-9` | Nit | `N-1` |
| `structural-1-10` | Nit | `N-1` |
| `structural-1-11` | Nit | `N-1` |
| `structural-1-12` | Nit | `A-3` |
| `structural-1-13` | Nit | `A-9` |
| `structural-1-14` | Nit | `A-7` |
| `structural-1-15` | Nit | `N-3` |
| `structural-1-16` | Nit | `N-3` |
| `structural-1-17` | Nit | `N-4`, `N-5` |
| `structural-1-18` | Nit | `N-4` |
| `structural-1-19` | Nit | `A-20` |
| `structural-1-20` | Nit | `A-19`, `A-28` |
| `structural-1-21` | Nit | `N-5`, `A-18` |
| `structural-1-22` | Nit | `N-5` |
| `codebase-details-1-1` | Major | `A-18`, `A-22` |
| `codebase-details-1-2` | Major | `A-3` |
| `codebase-details-1-3` | Major | `A-6` |
| `codebase-details-1-4` | Major | `A-5` |
| `codebase-details-1-5` | Major | `A-9` |
| `codebase-details-1-6` | Major | `A-11` |
| `codebase-details-1-7` | Major | `A-13` |
| `codebase-details-1-8` | Major | `A-12` |
| `codebase-details-1-9` | Major | `A-19`, `A-15` |
| `codebase-details-1-10` | Major | `A-20` |
| `codebase-details-1-11` | Nit | `N-1` |
| `codebase-details-1-12` | Nit | `N-1` |
| `codebase-details-1-13` | Nit | `N-1` |
| `codebase-details-1-14` | Nit | `A-27` |
| `codebase-details-1-15` | Nit | `A-8` |
| `codebase-details-1-16` | Nit | `N-1` |
| `codebase-details-1-17` | Nit | `N-1` |
| `codebase-details-1-18` | Nit | `N-1` |
| `codebase-details-1-19` | Nit | `N-2` |
| `codebase-details-1-20` | Nit | `A-7` |
| `codebase-details-1-21` | Nit | `N-2` |
| `codebase-details-1-22` | Nit | `A-10` |
| `codebase-details-1-23` | Nit | `N-2` |
| `codebase-details-1-24` | Nit | `N-3` |
| `codebase-details-1-25` | Nit | `N-3` |
| `codebase-details-1-26` | Nit | `N-1` |
| `codebase-details-1-27` | Nit | `N-4` |
| `codebase-details-1-28` | Nit | `N-4` |
| `codebase-details-1-29` | Nit | `N-5` |
| `implementation-readiness-1-1` | Major | `A-6` |
| `implementation-readiness-1-2` | Major | `A-7` |
| `implementation-readiness-1-3` | Major | `A-11` |
| `implementation-readiness-1-4` | Major | `A-10` |
| `implementation-readiness-1-5` | Major | `A-9` |
| `implementation-readiness-1-6` | Major | `A-14`, `A-12` |
| `implementation-readiness-1-7` | Major | `A-16` |
| `implementation-readiness-1-8` | Major | `A-17` |
| `implementation-readiness-1-9` | Major | `A-18` |
| `implementation-readiness-1-10` | Major | `A-19` |
| `implementation-readiness-1-11` | Major | `A-20` |
| `implementation-readiness-1-12` | Nit | `A-20` |
| `implementation-readiness-1-13` | Nit | `N-1` |
| `implementation-readiness-1-14` | Nit | `N-2` |
| `implementation-readiness-1-15` | Nit | `N-2` |
| `implementation-readiness-1-16` | Nit | `A-9` |
| `implementation-readiness-1-17` | Nit | `A-9` |
| `implementation-readiness-1-18` | Nit | `N-2` |
| `implementation-readiness-1-19` | Nit | `N-3` |
| `implementation-readiness-1-20` | Nit | `N-3` |
| `implementation-readiness-1-21` | Nit | `N-3` |
| `implementation-readiness-1-22` | Nit | `N-3` |
| `implementation-readiness-1-23` | Nit | `N-3` |
| `implementation-readiness-1-24` | Nit | `N-3` |
| `implementation-readiness-1-25` | Nit | `A-22` |
| `implementation-readiness-1-26` | Nit | `A-15` |
| `implementation-readiness-1-27` | Nit | `N-4` |
| `implementation-readiness-1-28` | Nit | `N-4` |
| `implementation-readiness-1-29` | Nit | `N-4` |
| `implementation-readiness-1-30` | Nit | `A-3` |
| `implementation-readiness-1-31` | Nit | `N-4` |
| `implementation-readiness-1-32` | Nit | `N-4` |
| `implementation-readiness-1-33` | Nit | `A-2` |
| `implementation-readiness-1-34` | Nit | `A-5` |
| `implementation-readiness-1-35` | Nit | `N-5` |
| `implementation-readiness-1-36` | Nit | `N-5` |
| `design-1-1` | Major | `A-1` |
| `design-1-2` | Major | `A-5` |
| `design-1-3` | Major | `A-6` |
| `design-1-4` | Major | `A-7` |
| `design-1-5` | Major | `A-19` |
| `design-1-6` | Major | `A-18` |
| `design-1-7` | Nit | `N-1` |
| `design-1-8` | Nit | `N-1` |
| `design-1-9` | Nit | `A-3` |
| `design-1-10` | Nit | settled (`A-7` carry-over) |
| `design-1-11` | Nit | `N-2` |
| `design-1-12` | Nit | `A-22` |
| `design-1-13` | Nit | `A-11` |
| `design-1-14` | Nit | `A-13` |
| `design-1-15` | Nit | `A-9` |
| `design-1-16` | Nit | `N-2` |
| `design-1-17` | Nit | `N-3` |
| `design-1-18` | Nit | `N-3` |
| `design-1-19` | Nit | `N-4` |
| `design-1-20` | Nit | `N-4` |
| `design-1-21` | Nit | `N-4` |
| `design-1-22` | Nit | `N-4` |
| `design-1-23` | Nit | `A-2` |
| `design-1-24` | Nit | `A-2` |
| `design-1-25` | Nit | `N-5` |
