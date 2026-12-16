"""Resolution data for the round-3 Goldfish report (the `--resolved` rendering)."""

APPLIED = "2026-12-16"
AFTER = (889, "6969bb8fcb07bcbf95d95c54d2fc1e3b6f5647b5c2846e5a9f0fa2f21fad1293")

STATUS_LINE = "Status: resolved"
RESOLUTION_LINE = ("**Resolution:** The Elephant applied all 31 `PROPOSE FIX` issues (`B-1`, `B-2`, `M-1`…`M-7`, "
                   "`N-1`…`N-22`) to the target as 95 scripted edits. The 2 `CONTEST` issues (`N-23`, `N-24`) stand "
                   "with no edit. 0 `ESCALATE`, 0 `DECLINE`.")
NEXT_LINE = ("**Next:** The loop has not reviewed the target again after these fixes. Round 4 waits for the operator's "
             "confirmation. Convergence needs two consecutive clean rounds.")

TABLE_STATUS = "**resolved.** Round-3 fixes applied and gated; see the resolution notes at the end."

# The applied text equals the proposal for every issue: the report renders both from the same patch modules.
DEVIATIONS = {}

NOTES = r"""## Resolution notes

**1. What was applied**

{counts_table}

{folded}

The applied text is the proposal. The report renders every proposed edit from the same patch modules that produce the file, so no issue has a deviation between proposal and application. Before installation the candidate passed: STE lint at 0 violations (12,112 words), the structure check (fences, links, headings, tasks, step sequences, table rows, JavaScript budget), and a citation pass over the 66 distinct citations on the changed lines.

**2. Not adopted, recorded with the issue that absorbed the finding**

| Proposal | Issue | Why |
| --- | --- | --- |
| One form with two submit buttons for preview and registration | M-4 | The two-form layout follows `0513` §6. Only the false sentence was removed. |
| Reusing the `ProblemDetails` type as the error, and a rewrite of the four other existing `contains("409")` sites of the TUI client | M-5 | The plan defines `HttpError {{ status, title, detail }}`, and callers match on `status`. The four older sites sit outside the Wave 5 tickets. |
| `TuiState.generic_view` with a branch inside `render` | M-6 | The plan extracts `render_command_prompt`, and both render functions call it. `run_interactive` keeps the view as a local. |
| A stderr warning for sidecar revisions | M-7 | Adopted the design reviewer's refusal. The ledger would be false otherwise. |
| Moving the "Declared deviations" H3 out of Alternatives | N-9 | Header placement is the settled round-2 N-5. Case only. |
| The `pg_type` scanner replaced by a parser alone | N-1 | A charset whitelist stays in front of the parse. It closes the literal-escape route. |
| The test-harness move, the wrapper deduplication, the rationale merge | settled | Round-2 N-5, A-24, A-25, A-26. See the loop decision. |

**3. Contested on evidence**

| Issue | Claim | Evidence |
| --- | --- | --- |
| N-23 | `docs/05-architecture/0598-index.md` gets no entry for the three new terms | The entries exist at `docs/05-architecture/0598-index.md:65`, `:70`, `:84`, `:99`. `docs/05-architecture/0501-contents.md:49` lists `0523`. |
| N-24 | `Parser::new(&PostgreSqlDialect {{}}).try_with_sql(…)` fails E0716 | The exact form compiles. A control fails E0716. `evidence/spg-e0716-*.txt`. |

**4. Operator decisions**

| Decision | Where | Default taken |
| --- | --- | --- |
| Accept the relaxation of the client-certificate requirement on `--atelier-dsn` (`<OPERATOR_DSN>` against the ratified `<OPERATOR_MTLS_DSN>`), or require certificates before Task 5 | M-1 | Declared as a deviation. No code decision is made by this plan edit. |
| `GRANT CREATE ON DATABASE … TO <apply login>` is a new administrator prerequisite in every real deployment | B-1 | Stated in Global Constraints and in the role bootstrap. |
| Keep the non-superuser `--dsn` (additive fix), or revert the round-2 fix M-19 and allow a superuser on the harness | B-1, loop decision | Additive fix. The revert path is in note 6. |
| Scope notes on `S-1031`, `S-1033`, `S-1035`, `S-1036`, the per-ticket `In Progress` moves, the closeout, and the five follow-up tickets | N-20 | Rewritten as operator actions. Nothing was written to Linear. |
| The `fetch` path of the authoring loop: the author pastes the draft into the registration dialog by hand | M-4 | Left as a limit for round 4 to judge. |

**5. Verification**

The unlazy gates for this round live in `.unlazy/wave5-plan-r3/GATES.md`. They re-measure the countable claims of the applied text, check the plan against the as-reviewed baseline with negative controls, lint the plan, resolve the citations, check this report's integrity, and confirm that no git write happened. The run transcript is `gate-run.txt` in the same directory. This report cannot contain the gate result, because the gates verify this report.

**6. Revert path**

The as-reviewed file is kept byte for byte at `.unlazy/wave5-plan-r3/baseline/plan.as-reviewed.md` (sha256 `26616990d36a8696…`, 842 lines). The open report is kept beside it as `.unlazy/wave5-plan-r3/baseline/report.as-reviewed-open.md`. Nothing was committed.
"""
