# Goldfish Annotated Review Report

Status: resolved — round 5 (cap reached; operator directive: "for each loop: auto accept fixes and use /unlazy to verify the fixes are applied", 2026-12-16).
**Resolution:** Applied all 10 `PROPOSE FIX` issues (`M-1`–`M-3`, `N-1`–`N-7`) as 12 surgical edits. Declined 10 low-impact formatting/altitude/micro-wording Nits (`N-8`–`N-17`) to avoid churn. 0 Blockers, 0 `CONTEST`, 0 `ESCALATE`.
**Loop status:** **CAP REACHED (5 of 5 rounds).** Round 5 had **0 Blockers** and **3 Majors** (now fixed and verified via `.unlazy/wave5-plan-r5/GATES.md`). Five of seven reviewers (`codebase-details`, `implementation-readiness`, `structural`, `style`, `zoom-out`) returned 0 Blockers and 0 Majors. Per `egm-review-loop` Step 2.4, awaiting operator decision: accept and proceed to implementation, continue past the 5-round cap, or return to drafting.

**Round verdict (pre-fix): NOT CLEAN (0 Blockers, 3 Majors).**

The round-4 resolved report is archived as `goldfish_review_report.resolved-round4.md`. Line numbers below refer to the target as reviewed in Round 5 (`c4192b7e322637ca…`, 889 lines). After fixes, the target is 889 lines, sha256 `bbaa2aa788f45ab3…`, STE lint 0 violations.

| Field | Value |
| --- | --- |
| Target | `docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` |
| Line range | full file, 889 lines, sha256 `c4192b7e322637ca…` (post-fix: 889 lines, `bbaa2aa788f45ab3…`) |
| Round | 5 of 5 (cap) |
| Status | **resolved.** Round-5 fixes applied; verified via `.unlazy/wave5-plan-r5/GATES.md`. |
| Panel | 7 of 7 reviewers completed (`comprehension`, `implementation-readiness`, `codebase-details`, `style`, `zoom-out`, `structural`, `design`) |
| Suggestions | 10 `PROPOSE FIX`, 0 `CONTEST`, 0 `ESCALATE`, 10 `DECLINE` |

## Loop Decision (Recorded Before Any Fix)

| Item | Result |
| --- | --- |
| Reviewers | 7 of 7 `completed`. None `not run`. |
| Raw findings | 21 (`structural` 3, `style` 5, `comprehension` 3, `zoom-out` 3, `implementation-readiness` 2, `design` 3, `codebase-details` 2). |
| Consolidated issues | 20: **0 Blockers**, 3 Majors, 17 Nits. |
| **Round verdict** | **NOT CLEAN** (0 Blockers, 3 Majors). 5 of 7 reviewers returned 0 Blockers and 0 Majors. |
| **Churn check** | **Not churn.** All 3 Majors are new concurrency/rendering edge cases, not regressions of prior fixes. |

## Prioritized Findings & AI Suggestions

### [M-1] [`egm-design`] — Severity: 🟡 Major
- **Affected Scope:** Global Constraints (line 125), Alternatives Considered (line 161), Task 5 Step 3 (lines 679–683, 699–701)
- **Discrepancy Description:** Running the occupancy probe before `BEGIN;` leaves a TOCTOU window where two concurrent `apply-atelier` runs targeting the same greenfield schema can both pass the probe and commit conflicting packages or fail on duplicate DDL instead of short-circuiting.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Moved the occupancy probe inside `BEGIN;` under `SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('pgaaf:migrate:' || $1, 0))` before executing any DDL unit, rolling back cleanly on `AlreadyApplied` or refusal.

### [M-2] [`egm-design`] — Severity: 🟡 Major
- **Affected Scope:** Task 3 Step 4 (lines 462–464)
- **Discrepancy Description:** Concurrent async `fetch_active_schema` calls in `pgaaf-desktop.rs` had no staleness guard, allowing a slow response from a previous schema to overwrite `DesktopState` after switching schemas.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Added a `target_schema` check after re-locking `DesktopState`: apply `401`/`403`/`409` revocations unconditionally, and discard stale `Ok(outcome)` or non-revocation `Err(err)` responses when `guard.active_schema != target_schema`.

### [M-3] [`egm-comprehension`] — Severity: 🟡 Major
- **Affected Scope:** Task 2 Step 3 (lines 358–360)
- **Discrepancy Description:** `CommandPromptState::SelectCommand` carries `error: Option<String>` for failed zero-arg commands, but `render_command_prompt` only specified where `error` renders for `InputArgs`.
- **AI Suggestion:** `PROPOSE FIX`
- **Justification:** Specified that in `SelectCommand`, when `error` is `Some(msg)`, the one-row title renders `Commands for {schema} — {msg}` in red while keeping all 4 body rows for the command list.

### [N-1]–[N-7] — Severity: 🟢 Nit (`PROPOSE FIX`)
- `N-1` (`implementation-readiness-5-1`, `implementation-readiness-5-2`): Defined `pub enum RefreshOutcome` explicitly under `lib.rs` and specified `DesktopState::default()`'s empty `DiscoveryEnvelope`.
- `N-2` (`comprehension-5-2`): Clarified that clearing `command-payload-json` on command success calls `window.set_command_payload_json("".into())` via `upgrade_in_event_loop`.
- `N-3` (`comprehension-5-3`): Aligned `render_app_page` return type (`-> Response`) with its `problem_response` error mapping prose.
- `N-4` (`codebase-details-5-1`): Clarified `HttpError`'s `Display` mirrors `format_http_error` without the reason phrase because `status` is `u16`.
- `N-5` (`codebase-details-5-2`): Added unconditional `command.params[].name` `validate_ident` across all `CommandKind` variants in `ir.rs::validate`.
- `N-6` (`style-5-2`): Replaced `"the picker"` with `"the command prompt"` (line 376).
- `N-7` (`structural-5-1`): Continued ordered list `4.` and `5.` in `handle_atelier_preview`.

### [N-8]–[N-17] — Severity: 🟢 Nit (`DECLINE`)
- Declined low-impact formatting/altitude/micro-wording Nits (`structural-5-2`, `structural-5-3`, `style-5-1`, `style-5-3`, `style-5-4`, `style-5-5`, `zoom-out-5-1`, `zoom-out-5-2`, `zoom-out-5-3`, `design-5-3`) to prevent churn at the 5-round cap.

## Revert Path

Baseline before Round 5 fixes: `.unlazy/wave5-plan-r5/baseline/plan.as-reviewed.md` (889 lines, sha256 `c4192b7e322637ca…`). No git write was performed.
