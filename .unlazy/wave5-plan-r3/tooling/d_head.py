"""Loop decision and verification log for the round-3 Goldfish report.

Line numbers are as-reviewed (842 lines, sha256 26616990…).
"""

TARGET = "docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md"
SHA = "26616990d36a8696"
LINES = 842

LOOP_DECISION = r"""## Loop decision (recorded before any fix)

| Item | Result |
| --- | --- |
| Reviewers | 7 of 7 `completed`. None `not run`. |
| Raw findings | 86 (comprehension 10, implementation-readiness 15, codebase-details 13, style 16, zoom-out 11, structural 9, design 12). |
| Issues | 33: 2 Blockers, 7 Majors, 24 Nit bundles. |
| **Round verdict** | **NOT CLEAN.** Two Blockers and seven Majors are unsettled. |

Severity discipline: each issue carries the highest severity among its raw findings. The Elephant first rated `N-22` a Major on its own judgement. All four of its raw findings are Nits, so it is a Nit bundle. The traceability matrix shows both columns.

**Re-raised settled findings, dropped per the loop rule**

| Raw | Settled as | Reason |
| --- | --- | --- |
| structural-3-3 | round-2 N-5 | Header split and heading-less preamble blocks. Declined in round 2 at the same scope. |
| style-3-11 | round-2 N-5 | Rationale repeated across sections. Declined in round 2 at the same scope. |
| zoom-out-3-4 | round-2 N-5 | Duplicated client wrappers. Declined in round 2 at the same scope. |
| zoom-out-3-8 | A-25 | Third copy of the test harness. Contested in round 1 at the same scope. |
| zoom-out-3-3 (part) | A-24 | Re-plumbing `verify_atelier_revision_forma`. Contested in round 1 at the same scope. |
| zoom-out-3-9 (part) | A-26 | Prompt panel geometry as code-level detail. Declined in round 1 at the same scope. |
| structural-3-2 (part) | A-28 | The `S-1036` item 3 smoke path. Contested in round 1. Recorded as a declared deviation only. |

A-7, A-23, and the prior-loop `design-1-10` were not re-raised.

**Re-raised fixed findings, reopened per the loop rule**

A later reviewer raised the same issue at the scope of a round-2 fix, so that fix was incomplete or its text was wrong.

| Round-2 fix | Reopened as | Why the fix fell short |
| --- | --- | --- |
| M-19 (non-superuser `--dsn`) | B-1 | The role profile lacks `CREATE` on the database and leaves `INHERIT` implicit. The main path cannot run. |
| M-19, M-21 (operator binding) | M-2 | Three of four inputs are unbound. The `SYSTEM_USER` sentence is false under `trust`. |
| M-18, M-19 (occupancy probe) | N-22 | L645 changed `migrate apply --package DIR`. L660 said it keeps its behaviour. |
| N-2 (follow-up tickets) | B-2 | The ticket text states a count that was never measured. |
| M-10 (declared deviations) | M-1 | Two deviations are still undeclared. |
| N-4, M-11 (gates step and doc-sync) | N-16 | The `G5` check still skips the owned `crates/forma` tests. The lint runs before the doc-sync edits. |
| M-10, M-17 (tracker actions) | N-20 | "Linear writes are operator-gated" contradicts L14, L822, and L836. |
| M-9, M-19 (Task 6 fixtures) | N-10 | The fixtures sit inside test 3, after tests 1 and 2 use them. |
| M-4 (`is_bare_pg_type`) | N-1 | The scanner admits column constraints. |
| M-20 (`parse_operation_args`) | N-14 | The rules are restated in part. A blank required argument is unhandled. |
| N-4 (calibration) | N-3 | Three hedges mark true claims. The collision set and two citations are wrong. |
| M-5 (raw method return type) | M-5 | `String` carries no status, and the status rule has no mechanism. |

**Churn check: not churn**

The test is mechanical. The round-2 patch was replayed on the round-2 as-reviewed file. The replay reproduces this round's as-reviewed file byte for byte and shows that round 2 wrote 243 of its 842 lines. A round-3 issue is at the scope of an applied fix when its edits change those lines. 69 of the 95 round-3 edits do, in 26 of the 33 issues.

The loop defines churn as a new finding that reverting the fix would resolve. Reverting resolves a finding only when the fix and the finding are mutually exclusive: undoing the fix closes the new finding and reopens nothing. That test fails for every row below.

| Issue | Round-2 lines it changes | Would reverting resolve it? | Why not |
| --- | --- | --- | --- |
| B-1 | L31, L121, L660, L770 | No. **Closest call.** | Reverting restores a superuser `--dsn`, the hole M-19 closed. One grant keeps both closed. |
| B-2 | L841 | No | Reverting removes the follow-up list. It does not produce a correct count. |
| M-1 | L44, L156–157 | No | Reverting removes the list of six deviations. It does not declare the seventh. |
| M-2 | L122, L710–713 | No | Reverting restores "no procedure and no diagnostic". |
| M-3 | L126, L628 | No | The constraint stays. Only the call sites are named. |
| M-5 | L389, L403, L425, L432 | No | Reverting restores the ambiguous return type. |
| M-6 | L305, L322, L330, L332, L350–351 | No | The prompt stays. The key rule and the rendering path are completed. |
| M-7 | L166–167, L562–563, L593–594, L661 | No | The ledger row stays. The sidecar case becomes fail-closed. |
| N-1 | L125, L564, L611–612, L630 | No | Before M-4 the field had no validation at all. |
| N-2 | L171 | No | The row stays. It says what passes the gate. |
| N-3 | L26, L164–166, L322, L430, L489, L496, L510, L623 | No | Each line keeps its round-2 content with a corrected citation or hedge. |
| N-4 | L37, L46 | No | The rule is stated once instead of four times. |
| N-5 | L63 | No | One word changes: `desk` becomes any. |
| N-6 | L167, L209–210 | No | Three statements keep their content and gain precision. |
| N-7 | L832–835 | No | The entries stay. Their `_Avoid_` lists take the `0523` terms. |
| N-8 | L34–35, L38, L71, L625, L634–636 | No | The terms stay and gain links and field paths. |
| N-9 | L148 | No | Letter case only. |
| N-10 | L695, L714–769 | No | The fixtures stay. They move above their first use. |
| N-12 | L146–147 | No | Four rows are added. |
| N-13 | L248 | No | The helper stays. Its result shape is stated. |
| N-14 | L237 | No | The comma rule stays. The other rules are restated beside it. |
| N-16 | L95, L388, L683, L688, L801–841 | No | The doc-sync stays. It moves ahead of the lint and covers `crates/forma`. |
| N-17 | L492 | No | One reply is named. |
| N-19 | L708 | No | The test stays. Its assertion loops. |
| N-20 | L14, L158 | No | The gate stays. Three other places now agree with it. |

B-1 is the one row where a revert *would* close the new finding, at the price of the old one. The operator can take that route with the baseline copy (`.unlazy/wave5-plan-r3/baseline/plan.as-reviewed.md`). The loop driver applied the additive fix, because three reviewers recommend it and the probe shows it works.

**Pattern**

Round 2 rewrote 29 percent of the file. Round 3 changes or adds 208 lines by diff, 194 of them with text the as-reviewed file does not hold, and most of the edits land on that new text, for two reasons.

1. Round-2 text asserted facts that nobody measured. "One `deny`", the `SYSTEM_USER` value under `trust`, the `crates/forma/src/codegen_sql.rs:1807` citation, "only backend.rs calls it", and the collision set were all written from inference. Each became a round-3 finding. Round 3 measured what it could count or execute before writing it, and the gates re-measure those numbers.
2. The round-2 role design was never executed. A non-superuser apply path had not run against PG 19. One probe produced the Blocker, the `INHERIT` gap, and the `SYSTEM_USER` format.

Three reviewer claims also failed measurement this round: the E0716 error (N-24), the missing `0598` entries (N-23), and the `WITH … DELETE` example in design-3-3. The loop verified reviewer claims before acting on them, as it did in round 2.
"""

VERIFICATION_LOG = r"""## Elephant verification log

**Executed** (scripts and transcripts under `.unlazy/wave5-plan-r3/`; scratch databases and roles are dropped, cleanup check `0|0`). Paths below are relative to the repository root unless they start with `REG/`, which means the cargo registry source directory.

1. Apply-role probe on the harness, PG 19.0, image `pgaaf/postgres19-plpgsql-check:19.0-2.11.1` (`.unlazy/wave5-plan-r3/scripts/pgprobe.sh`, `.unlazy/wave5-plan-r3/evidence/pg-probe.txt`). Each row applies the three kernel bundles `03`, `04`, `05` as the session role, the way `Wave4Env::start` does (one `batch_execute` per file).

| Apply-role profile | Result |
| --- | --- |
| Plan profile, no `CREATE` on the database | fails at bundle line 8: `permission denied for database` |
| Plan profile with `NOINHERIT` | fails at line 12: `permission denied for schema`. The ledger insert fails: `permission denied for schema runtime` |
| Member of `pgaaf_migration_owner` only | fails at `SET LOCAL ROLE pgaaf_kernel_exec` (03:222, 04:293, 05:250) |
| Member of `pgaaf_kernel_exec` only | fails at line 8: `must be able to SET ROLE "pgaaf_migration_owner"`. The ledger insert fails: `permission denied for table schema_migrations` |
| Plan profile plus `GRANT CREATE ON DATABASE` | 03, 04, 05 commit. Gate 1 counts 7, 18, 28. Gate 2 zero errors each. One ledger row each |

2. Gate 2 as a non-superuser, on a deliberately broken `SECURITY DEFINER` routine owned by `pgaaf_kernel_exec`: 6 rows as the superuser, 6 rows as the apply role.
3. `SYSTEM_USER`: password auth over TCP gives `scram-sha-256:<role>`. The container's local socket (`trust`) gives `NULL`.
4. Read-only transaction (`.unlazy/wave5-plan-r3/scripts/pg-readonly.sh`, `.unlazy/wave5-plan-r3/evidence/pg-readonly.txt`): PG 19.0 rejects a data-modifying CTE (`cannot execute SELECT in a read-only transaction`), `SELECT INTO`, and `SELECT FOR UPDATE`. `execute_query` opens such a transaction (`crates/bin/gateway/src/backend.rs:412-436`).
5. sqlparser 0.53.0 in a scratch crate outside the repository (`.unlazy/wave5-plan-r3/evidence/spg/`, edition 2024 like `crates/forma`).

| Probe | Result |
| --- | --- |
| Gate detail strings (`.unlazy/wave5-plan-r3/evidence/spg-gate.txt`) | reproduce the plan: `expected exactly one SQL statement, found 2`, `trailing SQL after statement 1`, `sql parser error: Expected: end of statement, found: )` |
| `WITH d AS (INSERT …) SELECT`, `SELECT 1 INTO t2` | parse as one `Statement::Query` |
| `WITH d AS (DELETE …) SELECT` | parser error. The design reviewer's example is wrong for `DELETE` |
| `SELECT CAST(NULL AS <type>)` (`.unlazy/wave5-plan-r3/evidence/spg-types.txt`) | rejects `text default now`, `text unique`, `text not null`, `text primary key`, `text generated always as identity`, `tstzrange null`, `text[] array`. Accepts `text`, `uuid`, `smallint`, `numeric(12,2)`, `character varying (160)`, `timestamp with time zone`, `text[]`, `tstzrange` |
| `Parser::new(&PostgreSqlDialect {}).try_with_sql(sql)` (`.unlazy/wave5-plan-r3/evidence/spg-e0716-v_q-build.txt`) | compiles. The control `String::from("abc").as_str()` fails E0716 (`.unlazy/wave5-plan-r3/evidence/spg-e0716-control-build.txt`) |
6. Round-2 replay for the churn check: byte-identical to the as-reviewed file. 243 lines written by round 2.
7. Report citation gate: every `path:line` reference in this report's own prose resolves to a real line. The gate over the generated report repeats the check (`.unlazy/wave5-plan-r3/scripts/verify-citations.mjs`).

**Read and confirmed**

8. Generated SQL: `crates/forma/src/codegen_sql.rs:34-46` (sidecar units), `:81-96` (schema, grants, `SET LOCAL ROLE`), `:101` (`CREATE DOMAIN`), `:139-144` (temporal foreign key), `:387-403` (`GRANT`/`REVOKE CREATE`), `:1890-1893` (phases).
9. Forma: `crates/forma/src/package.rs:57-95`, `crates/forma/src/linter.rs:33`, `crates/forma/src/ir.rs` (field lines), `crates/bin/gateway/src/registry.rs:154-158, 413-428, 440-445, 817-822`.
10. Surfaces: `crates/surfaces/tui/src/ui.rs:270, 291, 433, 454`; `crates/surfaces/tui/src/client.rs:557-564, 645`; `crates/surfaces/tui/src/lib.rs:48, 102, 190, 209, 221`; `crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs:17-22, 30`; `crates/surfaces/desktop-slint/src/client.rs:435-446`; `crates/surfaces/desktop-slint/ui/app.slint:1`; `crates/surfaces/web/src/router.rs:251-267, 525-579`; `crates/surfaces/web/src/views.rs:262-274, 444`.
11. Slint 1.14.1 and axum 0.8.9 sources in the cargo registry: `REG/i-slint-compiler-1.14.1/widgets/fluent/button.slint:11-17`, `REG/i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:56-58`, `:68-70`, `REG/axum-0.8.9/src/extract/rejection.rs:107-112`, `REG/axum-core-0.5.6/src/extract/default_body_limit.rs:127-128`.
12. Kernel SQL: `sql/kernel/01_roles_and_extensions.sql:18`, `:49-58`; `sql/kernel/02_runtime_schema.sql:37`, `:61-66`, `:130`, `:165`, `:288`, `:462`; `sql/kernel/04_atelier_app.sql:169`, `:223`, `:251`, `:845-869`; `sql/kernel/05_b3zl_app.sql:8`, `:14`, `:250`.
13. Crate roots: 17 `#![forbid(unsafe_code)]`, 2 `#![deny(unsafe_code)]`. `Cargo.toml`: 19 members, 18 `default-members`. `README.md:5, 15, 32`.
14. Documents: `docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:95-97` and `:153`; `docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md:136`; `docs/05-architecture/0501-contents.md:49`; `docs/05-architecture/0598-index.md:65`, `:70`, `:84`, `:99`; `GLOSSARY.md:55-57`; `docs/agents/issue-tracker.md:30-35`; `.unlazy/wave5-interactive-atelier/GATES.md:27-30`.
15. `crates/conformance/tests/*.rs`: no reference to `dba-ops` and no `migrate apply` invocation.
16. Round-2 record: the settled list and the text each reopened fix wrote.

**Not verified**

- The generated `inventory` package was not compiled or applied on the harness. The probe used the three kernel bundles from the same generator.
- The Desktop helper signatures were not compiled. `MutexGuard` is `!Send` by reading the standard library, not by a failed build.
- Rendered Slint and ratatui output: panel height and footer tokens are reasoned from the layout constraints, not rendered.
- CI `pg_hba.conf` equivalence is inferred from the same container image, not read from the CI runner.
- Tickets `S-1031` to `S-1036` were read from the fetched copy in `build/egm_context/`. Nothing was written to Linear.

**Corrections made during verification, before anything was installed**

| Where | What was wrong | How it was caught |
| --- | --- | --- |
| Report, N-6 | Cited an existing test of another function as support | The report citation gate printed the cited lines |
| Plan, N-22 | "No `migrate` reference" in the conformance tests. They mention `schema_migrations` twenty times | A broader grep |
| Report, M-4, N-4 | Two counts stated from memory ("five times") | Re-reading the as-reviewed lines |
| Report, M-6 | A caller statement that held only at function level | A workspace-wide grep |
| Report, all issues | `N-22` rated Major against its four Nit findings | Building the severity column of the matrix |
| Report, churn check | A first replay recorded line positions at application time, not final positions. Its intersection was discarded | One hit contradicted the group list |
"""
