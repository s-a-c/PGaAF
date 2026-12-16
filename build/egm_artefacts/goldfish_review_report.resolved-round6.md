# Goldfish Annotated Review Report

Status: resolved — round 6 (continued past 5-round cap by operator; directive: "auto accept fixes and use /unlazy to verify the fixes are applied", 2026-12-16).
**Resolution:** Applied all 8 `PROPOSE FIX` issues (`M-1`–`M-3`, `N-1`–`N-5`) as 15 surgical edits. Declined 5 low-impact Nits (`N-6`–`N-10`: `zoom-out-6-1`–`zoom-out-6-3`, `style-6-3`, `comprehension-6-6`) to avoid churn. 0 Blockers, 0 `CONTEST`, 0 `ESCALATE`.
**Loop status:** Round 6 had **0 Blockers** and **3 Majors** (2 from the Round 5 `BEGIN;` summary drift, 1 cross-schema `404` stale-row guard — all now fixed and verified via `.unlazy/wave5-plan-r6/GATES.md`). Awaiting operator decision: accept and proceed to implementation, or run Round 7.

**Round verdict (pre-fix): NOT CLEAN (0 Blockers, 3 Majors).**

The round-5 resolved report is archived as `goldfish_review_report.resolved-round5.md`. Line numbers below refer to the target as reviewed in Round 6 (`bbaa2aa788f45ab3…`, 889 lines). After fixes, the target is 889 lines, sha256 `0029120eded484ee…`, STE lint 0 violations.

| Field | Value |
| --- | --- |
| Target | `docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` |
| Line range | full file, 889 lines, sha256 `bbaa2aa788f45ab3…` (post-fix: 889 lines, `0029120eded484ee…`) |
| Round | 6 (past 5-round cap) |
| Status | **resolved.** Round-6 fixes applied; verified via `.unlazy/wave5-plan-r6/GATES.md`. |
| Panel | 7 of 7 reviewers completed (`comprehension`, `implementation-readiness`, `codebase-details`, `style`, `zoom-out`, `structural`, `design`) |
| Suggestions | 8 `PROPOSE FIX`, 0 `CONTEST`, 0 `ESCALATE`, 5 `DECLINE` |

## Loop Decision (Recorded Before Any Fix)

| Item | Result |
| --- | --- |
| Reviewers | 7 of 7 `completed`. None `not run`. |
| Raw findings | 27 (`style` 5, `comprehension` 7, `zoom-out` 3, `structural` 4, `implementation-readiness` 4, `design` 4, `codebase-details` 2). |
| Consolidated issues | 13: **0 Blockers**, 3 Majors, 10 Nits. |
| **Round verdict** | **NOT CLEAN** (0 Blockers, 3 Majors). `egm-codebase-details` found 0 Blockers and 0 Nits; `egm-zoom-out` found 0 Blockers and 0 Majors. |
| **Churn check** | **Not churn.** `M-1` and `M-2` complete the Round 5 `pg_advisory_xact_lock` transaction contract; `M-3` closes a genuine cross-schema `404` stale-row bug. |

## Prioritized Findings & AI Suggestions

### [M-1] [`egm-style`, `egm-comprehension`, `egm-structural`, `egm-implementation-readiness`, `egm-design`, `egm-codebase-details`] — Severity: 🟡 Major
- **Affected Scope:** Risks & Mitigations (line 189) and Review Focus #5 (line 204) vs. lines 125, 161, 679, 700
- **Discrepancy Description:** Lines 189 and 204 still stated the occupancy probe fails closed "before `BEGIN;`" / "before opening the migration transaction", contradicting the Round 5 `pg_advisory_xact_lock` inside `BEGIN;` contract.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Updated lines 189 and 204 to distinguish pre-transaction cases from the locked occupancy probe inside `BEGIN;` (rolling back cleanly before executing any DDL unit).

### [M-2] [`egm-style`, `egm-comprehension`, `egm-structural`, `egm-implementation-readiness`, `egm-design`, `egm-codebase-details`] — Severity: 🟡 Major
- **Affected Scope:** Task 5 Interfaces (line 596) and Step 3 (lines 678, 700–701)
- **Discrepancy Description:** `apply_compiled_sql_units` had a 5-argument signature described as running `BEGIN;` on line 596 while line 701 said it runs inside an open transaction or opens one, without a flag.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Standardized callers (`cmd_migrate_apply` and `cmd_migrate_apply_atelier`) to open `BEGIN;` before calling `apply_compiled_sql_units`, which always runs inside the caller's open transaction and issues `ROLLBACK;` on every failure path before returning `Err`.

### [M-3] [`egm-design`, `egm-comprehension`] — Severity: 🟡 Major
- **Affected Scope:** Task 2 Step 4 (line 372), Task 3 Step 4 (line 456)
- **Discrepancy Description:** Switching from a compiled schema to an uncompiled (`404`) schema left previous schema rows visible in Desktop-Slint (`select_schema` did not clear `generic_headers`/`generic_rows`) and left TUI's `generic_view` unspecified on `404` during startup or switching.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Cleared `generic_headers` and `generic_rows` in `DesktopState::select_schema` when `active_schema` changes, and specified replacing `generic_view` with an empty `GenericAppView` (with `apply_envelope`) on non-`desk` `404`/non-`409` query errors during TUI startup or schema switching.

### [N-1]–[N-5] — Severity: 🟢 Nit (`PROPOSE FIX`)
- `N-1` (`comprehension-6-3`, `implementation-readiness-6-3`): Specified `{schema}` in `SelectCommand` title comes from `commands.first().map(|c| c.schema.as_str()).unwrap_or("")`.
- `N-2` (`implementation-readiness-6-4`): Specified `Refresh` + conditional `Commands` toggle placement on all schemas and explicit `LineEdit`/`Invoke` bindings in `app.slint`.
- `N-3` (`comprehension-6-4`): Simplified `atelier_core_units` wording to "rejects any package that contains a `04_migrations/` path".
- `N-4` (`comprehension-6-5`): Assigned `validate_rejects_breakout_payload_in_every_string_field` explicitly to `crates/forma/src/package.rs` `mod tests`.
- `N-5` (`structural-6-3`, `structural-6-4`, `style-6-4`, `style-6-5`): Harmonized `crates/forma/src/{linter.rs,package.rs,ir.rs}`, backticked `0523`, dropped unused `router.rs` sentence, fixed `neighbors` / `custom` / `COMPILER_VERSION` wording.

### [N-6]–[N-10] — Severity: 🟢 Nit (`DECLINE`)
- Declined low-impact Nits (`zoom-out-6-1`–`zoom-out-6-3`, `style-6-3`, `comprehension-6-6`) to avoid churn.

## Revert Path

Baseline before Round 6 fixes: `.unlazy/wave5-plan-r6/baseline/plan.as-reviewed.md` (889 lines, sha256 `bbaa2aa788f45ab3…`). No git write was performed.
