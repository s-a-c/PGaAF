# Goldfish Annotated Review Report

Status: resolved — round 4 (operator directive: "for each loop: auto accept fixes and use /unlazy to verify the fixes are applied", 2026-12-16).
**Resolution:** Applied all 17 `PROPOSE FIX` issues (`B-1`–`B-3`, `M-1`–`M-8`, `N-1`–`N-6`) as 27 surgical edits. Declined 3 low-impact architectural Nits (`N-7`–`N-9`: `zoom-out-4-1`, `zoom-out-4-2`, `zoom-out-4-3`) to prevent churn. 0 `CONTEST`, 0 `ESCALATE`.
**Next:** Verify Round 4 fixes via `.unlazy/wave5-plan-r4/GATES.md` (`gate-lint.mjs` + `gate-check.mjs --reverify`), then launch Round 5 (cap: 5 rounds; convergence requires two consecutive clean rounds).

**Round verdict: NOT CLEAN.**

The round-3 resolved report is archived as `goldfish_review_report.resolved-round3.md`. Line numbers below refer to the target as reviewed in Round 4 (`6969bb8fcb07bcbf…`, 889 lines). After fixes, the target is 889 lines, sha256 `c4192b7e322637ca…`, STE lint 0 violations.

| Field | Value |
| --- | --- |
| Target | `docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` |
| Line range | full file, 889 lines, sha256 `6969bb8fcb07bcbf…` (post-fix: 889 lines, `c4192b7e322637ca…`) |
| Round | 4 of 5 |
| Status | **resolved.** Round-4 fixes applied; verified via `.unlazy/wave5-plan-r4/GATES.md`. |
| Panel | 7 of 7 reviewers completed (`comprehension`, `implementation-readiness`, `codebase-details`, `style`, `zoom-out`, `structural`, `design`) |
| Suggestions | 17 `PROPOSE FIX`, 0 `CONTEST`, 0 `ESCALATE`, 3 `DECLINE` |

## Loop Decision (Recorded Before Any Fix)

| Item | Result |
| --- | --- |
| Reviewers | 7 of 7 `completed`. None `not run`. |
| Raw findings | 42 (`style` 8, `structural` 4, `comprehension` 9, `zoom-out` 4, `implementation-readiness` 6, `design` 6, `codebase-details` 5). |
| Consolidated issues | 20: 3 Blockers, 8 Majors, 9 Nits. |
| **Round verdict** | **NOT CLEAN.** 3 Blockers and 8 Majors are unsettled. |
| **Churn check** | **Not churn.** No finding is resolved by reverting a Round 3 fix without reopening the Round 3 defect. |

## Prioritized Findings & AI Suggestions

### [B-1] [`egm-implementation-readiness`, `egm-design`, `egm-codebase-details`] — Severity: 🔴 Blocker
- **Affected Scope:** Task 3 Step 4 (lines 454, 462)
- **Discrepancy Description:** `DesktopState::sync_to_window(&self, window)` takes `&self` (`crates/surfaces/desktop-slint/src/lib.rs:125`) and `sync_state_async` clones `DesktopState` into a temporary snapshot (`crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs:147-156`), so mutating `self.synced_commands` fails to compile and would be discarded on every sync.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Verified against codebase. Comparing `self.discovered_commands` directly against `window.get_discovered_commands().iter()` keeps `&self`, removes `synced_commands`, and works across cloned snapshots.

### [B-2] [`egm-design`] — Severity: 🔴 Blocker
- **Affected Scope:** Global Constraints (line 144), Task 5 Step 1 (line 641), Task 5 Step 3 (line 665)
- **Discrepancy Description:** `lint_check_expr` wrapping `SELECT {expr_sql}` via `lint_single_statement` admits comma-separated projections such as `'ok', tenant_id = '00000000-0000-0000-0000-000000000000'::uuid`, enabling column-assignment injection in `CommandDef.set_columns` inside `SECURITY DEFINER` `UPDATE ... SET` routines.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Verified against `sqlparser 0.53.0` (`Query`/`Select` AST) and `codegen_sql.rs:1309-1313`. Enforced single-expression AST check (no trailing semicolon, no `WITH`/`FROM`/`WHERE`/`GROUP BY`/`HAVING`/`ORDER BY`/`LIMIT`/`OFFSET`/`FETCH`/`INTO`/`DISTINCT`/`WINDOW`/locks, exactly one `SelectItem::UnnamedExpr`) and added the negative test case.

### [B-3] [`egm-codebase-details`] — Severity: 🔴 Blocker
- **Affected Scope:** Task 4 Step 3 (line 535)
- **Discrepancy Description:** `FormRejection::BytesRejection(BytesRejection::LengthLimitError(_))` does not compile in `axum-core 0.5.6`; `LengthLimitError` is nested under `BytesRejection::FailedToBufferBody(FailedToBufferBody::LengthLimitError(_))`.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Verified in `REG/axum-core-0.5.6/src/extract/rejection.rs:11-15, 70-72`. Updated pattern and line citation.

### [M-1] [`egm-comprehension`, `egm-implementation-readiness`, `egm-design`, `egm-codebase-details`, `egm-zoom-out`] — Severity: 🟡 Major
- **Affected Scope:** Task 3 Interfaces & Step 4 (lines 419, 460, 464)
- **Discrepancy Description:** `RefreshOutcome` / `fetch_active_schema` / `DesktopState::apply_refresh` omitted the `desk` (`WorkItemListResult`) refresh path, and `HttpError` left non-HTTP transport/decode errors unspecified.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Added `RefreshOutcome::WorkItems(WorkItemListResult)` calling `execute_query_raw("desk.list_work_items", after_token)` + `parse_work_item_rows`, wired `apply_refresh` to `apply_work_items`, and specified `HttpError { status: 0, title: String::new(), detail }` for transport/decode failures.

### [M-2] [`egm-style`, `egm-structural`, `egm-comprehension`, `egm-implementation-readiness`] — Severity: 🟡 Major
- **Affected Scope:** Declared Deviations (line 182), Task 3 Interfaces (line 417), Task 6 Files & Step 5 (lines 723, 845–847)
- **Discrepancy Description:** Task 3 line 417 and Task 6 Step 5 assigned Linear ticket updates (`S-1033`, `S-1035`) to the executor, contradicting the preamble ("Linear is operator-only"). Task 6 `Files:` omitted `0523` `§4.4`.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Narrowed Task 6 Step 5 and line 417 to repository Markdown edits, moved `S-1033`/`S-1035` notes into the operator-only callout (line 182), and updated line 723 to `(§4.2, §4.4)`.

### [M-3] [`egm-comprehension`, `egm-design`] — Severity: 🟡 Major
- **Affected Scope:** Task 1 Steps 1 & 3 (lines 245, 263–268)
- **Discrepancy Description:** `parse_operation_args` preserves parameterized types like `numeric(12,2)`, while `coerce_sql_arg_value` only matched bare `numeric`.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Specified stripping any trailing `(...)` type modifier in `coerce_sql_arg_value` before matching and added a `numeric(12,2)` test assertion.

### [M-4] [`egm-comprehension`, `egm-implementation-readiness`, `egm-design`] — Severity: 🟡 Major
- **Affected Scope:** Task 4 Step 3 (line 539)
- **Discrepancy Description:** `render_atelier_app_page(backend, auth, preview)` omitted `schema: &str` despite being shared with `handle_web_app`.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Renamed to `render_app_page(backend, auth, schema: &str, preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>) -> Result<Response, SurfaceError>`.

### [M-5] [`egm-comprehension`] — Severity: 🟡 Major
- **Affected Scope:** Task 5 Step 3 (lines 699–701)
- **Discrepancy Description:** `atelier_core_units(&pkg)` was placed in Step 8 (after `--dsn` connect), contradicting line 191 ("fails closed before `--dsn`"), and the occupancy probe was missing from the numbered Steps 1–8 list.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Moved `atelier_core_units(&pkg)?` into Step 6 (before `--dsn` connect) and added the occupancy probe explicitly as Step 8 (before `BEGIN;`), with `apply_compiled_sql_units` in Step 9.

### [M-6] [`egm-implementation-readiness`] — Severity: 🟡 Major
- **Affected Scope:** Task 6 Step 1 (line 812)
- **Discrepancy Description:** `DROP ROLE pgaaf_apply_operator` fails in PostgreSQL without first revoking `CREATE ON DATABASE {db_name}`, and a fixed role name can collide with an undropped DB from an aborted run.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Switched to a per-run unique role name (`pgaaf_apply_{suffix}` derived from `db_name`) and added `REVOKE CREATE ON DATABASE {db_name} FROM {apply_role};` before `DROP ROLE IF EXISTS {apply_role};` at teardown.

### [M-7] [`egm-design`] — Severity: 🟡 Major
- **Affected Scope:** Risks & Mitigations (line 196), Task 5 Step 3 (line 663)
- **Discrepancy Description:** Line 196 conflated `query.sql_body` (`pgaaf_gateway_role` read-only) with `CommandDef.set_columns` (`pgaaf_kernel_exec` `SECURITY DEFINER`, read-write) and `default`/`check`/`generated_virtual`; `has_dollar_quote_opener` omitted non-ASCII UTF-8 tag bytes allowed by PostgreSQL `scan.l`.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Clarified privilege context per expression class on line 196 and updated `has_dollar_quote_opener` to include `!b.is_ascii()`.

### [M-8] [`egm-style`, `egm-structural`, `egm-comprehension`, `egm-design`] — Severity: 🟡 Major
- **Affected Scope:** Declared Deviations (line 175), Task 5 Step 3 (line 670)
- **Discrepancy Description:** Line 175 attributed `Cargo.lock` to `crates/forma` hardening and line 670 said `Cargo.lock` is not edited, contradicting Task 5's `dba-ops` `uuid` lockfile update.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Separated `Cargo.lock` (for `dba-ops` `uuid`) from `crates/forma` hardening on line 175 and narrowed line 670 to `is_bare_pg_type`.

### [N-1]–[N-6] — Severity: 🟢 Nit (`PROPOSE FIX`)
- `N-1` (`style-4-3`, `comprehension-4-9`, `codebase-details-4-4`): Task 1 `pub(crate) fn preview_atelier_revision_forma`, `FormaPreviewResult` return wording, and `SurfaceError::from_problem(resolve_sqlstate(...))`.
- `N-2` (`style-4-4`): Task 2 line 357 `Every other KeyCode (including Tab, Up, and Down) does nothing.`
- `N-3` (`style-4-5`): Task 4 line 546 split 78-word em-dash sentence into 3 short active sentences.
- `N-4` (`style-4-6`, `comprehension-4-6`, `implementation-readiness-4-5`, `codebase-details-4-5`): Task 5 line 661 visibility (`pub(crate)` for `parse_single_statement` and `lint_single_statement`, private for `has_dollar_quote_opener`).
- `N-5` (`style-4-8`): Standardized American spelling (`behavior`) across Task 5.
- `N-6` (`structural-4-4`): Cleaned stray blank lines, `Gate ownership` separator, and bullet indentation (lines 78, 100, 511, 681–684, 884–888).

### [N-7]–[N-9] — Severity: 🟢 Nit (`DECLINE`)
- `N-7` (`zoom-out-4-1`): Keeping `roles_allow` in `registry.rs` alongside existing `mod tests` avoids churn; both files are owned by Task 1.
- `N-8` (`zoom-out-4-2`): Keeping `sse_refresh_decision` in `tui` is a minor readability wrapper already wired into Task 2/Task 6 tests.
- `N-9` (`zoom-out-4-3`): Altitude of `Global Constraints` is adjacent to settled Round-2 `N-5` (declined to avoid churn).

## Revert Path

Baseline before Round 4 fixes: `.unlazy/wave5-plan-r4/baseline/plan.as-reviewed.md` (889 lines, sha256 `6969bb8fcb07bcbf…`). No git write was performed.
