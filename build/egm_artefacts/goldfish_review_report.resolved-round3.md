# Goldfish Annotated Review Report

Status: resolved — round 3 (operator decision: "auto accept, with verification gates", 2026-12-16).
**Resolution:** The Elephant applied all 31 `PROPOSE FIX` issues (`B-1`, `B-2`, `M-1`…`M-7`, `N-1`…`N-22`) to the target as 95 scripted edits. The 2 `CONTEST` issues (`N-23`, `N-24`) stand with no edit. 0 `ESCALATE`, 0 `DECLINE`.
**Next:** The loop has not reviewed the target again after these fixes. Round 4 waits for the operator's confirmation. Convergence needs two consecutive clean rounds.

**Round verdict: NOT CLEAN.**

The round-2 resolved report is archived as `goldfish_review_report.resolved-round2.md`. Line numbers below refer to the target as reviewed in this round.

The target now has 889 lines (sha256 `6969bb8fcb07bcbf…`) after the fixes. The resolution notes at the end of this report give the details.

| Field | Value |
| --- | --- |
| Target | `docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` |
| Line range | full file, 842 lines, sha256 `26616990d36a8696…` |
| Round | 3 of 5 |
| Status | **resolved.** Round-3 fixes applied and gated; see the resolution notes at the end. |
| Panel | 7 of 7 reviewers completed |
| Suggestions | 31 `PROPOSE FIX`, 2 `CONTEST`, 0 `ESCALATE`, 0 `DECLINE` |

Raw findings: 86. Issues: 33 (2 Blockers, 7 Majors, 24 Nit bundles). 95 scripted edits for 30 issues.

## Loop decision (recorded before any fix)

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


## Prioritized Findings & AI Suggestions

## 🔴 Blockers

### [Issue B-1] [`codebase-details + comprehension + implementation-readiness + zoom-out`] - Severity: Blocker
*   **Title:** The apply role cannot create the schema: no `CREATE` on the database, and `INHERIT` is unstated
*   **Affected Scope:** L121 (Global Constraints), L660 (Task 5 Step 3, step 7), L770 and L778 (Task 6 test 3). Line numbers are as reviewed.
*   **Loop status:** New in round 3. It sits at the scope of the round-2 fix M-19, which introduced the non-superuser `--dsn` profile.
*   **Discrepancy Description:** The plan defines the `--dsn` role as non-superuser, non-bypassrls, and a member of both `pgaaf_migration_owner` and `pgaaf_kernel_exec`. Test 3 creates exactly that role. The first statement of generated unit 01 runs as the session role, before any `SET LOCAL ROLE`: `CREATE SCHEMA IF NOT EXISTS {schema} AUTHORIZATION pgaaf_migration_owner;` (`crates/forma/src/codegen_sql.rs:81-84`). PostgreSQL needs the `CREATE` privilege on the current database for it. The kernel grants no database privilege anywhere. The first positive `apply-atelier` fails on unit 01, so `G6` cannot pass as written. The same profile leaves `INHERIT` implicit, although three more statements run as the session role: `GRANT USAGE ON SCHEMA`, `GRANT CREATE` / `REVOKE CREATE ON SCHEMA`, and the ledger insert after `RESET ROLE`. Apply Gate 2 runs `plpgsql_check_function` as this non-superuser, and no test had ever run a non-superuser apply.
*   **Rationale:** The plan cannot be executed as written. The live proof of the feature's main path cannot go green, and the operator prerequisite is incomplete for real deployments.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Measured on the harness (PG 19.0, the three kernel bundles that the same generator emits, scratch database and scratch role, dropped afterwards). Evidence: `.unlazy/wave5-plan-r3/evidence/pg-probe.txt`, script `.unlazy/wave5-plan-r3/scripts/pgprobe.sh`.

| Apply-role profile | Result as the session role |
| --- | --- |
| Plan profile, no `CREATE` on the database | fails at bundle line 8: `permission denied for database` |
| Plan profile with `NOINHERIT` | fails at bundle line 12 (`GRANT USAGE`): `permission denied for schema`. The ledger insert fails with `permission denied for schema runtime` |
| Member of `pgaaf_migration_owner` only | fails at `SET LOCAL ROLE pgaaf_kernel_exec`: `permission denied to set role` |
| Member of `pgaaf_kernel_exec` only | fails at bundle line 8: `must be able to SET ROLE "pgaaf_migration_owner"`. The ledger insert fails with `permission denied for table schema_migrations` |
| Plan profile plus `GRANT CREATE ON DATABASE` | all three bundles commit. Gate 1 counts agree (7, 18, 28). Gate 2 reports zero errors. The ledger row is written |

Gate 2 as the non-superuser returns the same six rows as the superuser for a deliberately broken `SECURITY DEFINER` routine owned by `pgaaf_kernel_exec`. So the gate is not weaker on this path. The fix is the one grant the reviewers name, plus an explicit `INHERIT`, plus the statement-to-privilege list that the plan lacked. Operator callout: `GRANT CREATE ON DATABASE` is a new administrator prerequisite outside the repository. Not measured: the generated `inventory` units themselves. They come from the same generator as the measured bundles.
*   ***Proposed Edit:*** 4 edits.
    *   Location 1: Terms, line 31 — add the Gate 2 measurement (as-reviewed L31–31, `sub`).
            Change: replace:
                        Apply Gate 2 asserts `plpgsql_check_function` reports zero errors for `plpgsql` functions in `runtime` and the target schema.
            with:
                        Apply Gate 2 asserts `plpgsql_check_function` reports zero errors for `plpgsql` functions in `runtime` and the target schema. The non-superuser apply role gets the same rows as a superuser (measured on PG 19.0).
    *   Location 2: Global Constraints, line 121 — replace the apply-role bullet and add the privilege list (as-reviewed L121–121, `replace`).
            Change: replace with:
                          - Apply DDL only via `--dsn`. For `apply-atelier`, that is a non-superuser, non-bypassrls login role that is a member of both `pgaaf_migration_owner` and `pgaaf_kernel_exec`, with `INHERIT`. An injected `RESET ROLE;` would otherwise run as a superuser session. Generated units `SET LOCAL ROLE` themselves, and `pgaaf_migration_owner` is `NOLOGIN` (`sql/kernel/01_roles_and_extensions.sql:18`).
                            - The role also needs `CREATE` on the target database. An administrator grants it once: `GRANT CREATE ON DATABASE <db> TO <apply login>`. The kernel grants no database privilege.
                            - Each statement that runs as the session role needs one privilege. PG 19.0 measurements back each line:
                              1. `CREATE SCHEMA IF NOT EXISTS … AUTHORIZATION pgaaf_migration_owner` needs `CREATE` on the database and membership in `pgaaf_migration_owner` (unit 01, `crates/forma/src/codegen_sql.rs:81-89`). Without the grant it fails with `permission denied for database`.
                              2. `GRANT USAGE ON SCHEMA …` and `GRANT CREATE` / `REVOKE CREATE ON SCHEMA …` need the owner privileges of `pgaaf_migration_owner` through `INHERIT` (`crates/forma/src/codegen_sql.rs:90-95, 387, 400-403`). With `NOINHERIT` they fail with `permission denied for schema`.
                              3. `SET LOCAL ROLE pgaaf_kernel_exec` needs membership in `pgaaf_kernel_exec` (`crates/forma/src/codegen_sql.rs:388`). Without it the apply fails with `permission denied to set role`.
                              4. `INSERT INTO runtime.schema_migrations` needs the owner privileges of `pgaaf_migration_owner` through `INHERIT`. With `NOINHERIT` it fails with `permission denied for schema runtime`.
                              Membership in `pgaaf_kernel_exec` alone fails on the first statement with `must be able to SET ROLE`.
    *   Location 3: Task 5 Step 3, line 660 — replace the `--dsn` assertions (as-reviewed L660–660, `replace`).
            Change: replace with:
                          7. Connect to `--dsn` via `connect_checked`. Before `BEGIN;`, assert on `--dsn`: `NOT rolsuper AND NOT rolbypassrls` on `pg_catalog.pg_roles WHERE rolname = current_user`. Assert `rolinherit` on the same row. Assert `has_database_privilege(current_user, current_database(), 'CREATE')`. Assert that `pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')` and `pg_has_role(current_user, 'pgaaf_kernel_exec', 'MEMBER')` are both `true`. Error string: `--dsn must be a non-superuser, non-bypassrls role with INHERIT, the CREATE privilege on its database, and membership in both pgaaf_migration_owner and pgaaf_kernel_exec`. An injected `RESET ROLE;` runs as the session user, so a superuser session would turn any breakout into cluster-wide DDL. Global Constraints lists the privilege that each session-role statement needs.
    *   Location 4: Task 6 Step 1, line 770 — replace the role bootstrap (as-reviewed L770–770, `replace`).
            Change: replace with:
                           - Create the apply login role on the admin client. Run `DROP ROLE IF EXISTS pgaaf_apply_operator;` first, so a role left by an aborted earlier run cannot mask a failure. Then run `CREATE ROLE pgaaf_apply_operator LOGIN PASSWORD '<operator password>' NOSUPERUSER NOBYPASSRLS INHERIT;` and `GRANT pgaaf_migration_owner, pgaaf_kernel_exec TO pgaaf_apply_operator;`. Then run `GRANT CREATE ON DATABASE {db_name} TO pgaaf_apply_operator;` with the database name of the harness (`db_name`, `crates/conformance/tests/wave4_consumer_apps.rs:170-175`). Take the password from `operator_password()` of `pgaaf-conformance`, which `PGAAF_OPERATOR_PASSWORD` overrides (`crates/conformance/src/lib.rs:37-39`). Drop the role at the end of the test. Generated units create each object under `SET LOCAL ROLE` or with an explicit `AUTHORIZATION` (`sql/kernel/05_b3zl_app.sql:8, 14, 250`), so the apply role owns nothing. The three statements are the least privilege that the units need (Global Constraints). Every positive apply passes the bound `pgaaf_direct_operator` DSN as `--atelier-dsn` and this role's DSN as `--dsn`.
*   **Resolution (2026-12-16):** applied.

### [Issue B-2] [`codebase-details + implementation-readiness + structural + style`] - Severity: Blocker
*   **Title:** "One `deny`" is false: two crate roots use `#![deny(unsafe_code)]`
*   **Affected Scope:** L841 (follow-up ticket text), L129 (Global Constraints). Line numbers are as reviewed.
*   **Loop status:** Reopens the round-2 fix that wrote L841. The round-2 citation gate pinned the `README.md` lines and never measured the deny count.
*   **Discrepancy Description:** The plan says the workspace has 19 crates, 18 headless members, and "one `deny`". `crates/surfaces/rex/src/lib.rs:1` and `crates/surfaces/desktop-slint/src/lib.rs:5` are `#![deny(unsafe_code)]`. The other 17 crate roots are `#![forbid(unsafe_code)]`. `README.md:15` is wrong for both crates. The sentence directs a README correction, so a follow-up ticket written from it repeats the error.
*   **Rationale:** A false statement about the current code, inherited by a follow-up ticket.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Measured: `Cargo.toml` lists 19 members and 18 `default-members`. A scan of the crate roots returns 17 `forbid` and 2 `deny` (`rex` isolates `scrub_process_env` at `crates/surfaces/rex/src/hygiene.rs:96-97`). `README.md:5, 15, 32` say 17 crates, `forbid` in all, and 16 headless members. The round-3 citation gate measures both counts, so a later edit cannot reintroduce the error.
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Global Constraints, line 129 — replace (as-reviewed L129–129, `replace`).
            Change: replace with:
                        - **Code hygiene & CI gates:** `#![forbid(unsafe_code)]` at 17 crate roots. `crates/surfaces/rex` and `crates/surfaces/desktop-slint` use `#![deny(unsafe_code)]` around isolated `#[allow(unsafe_code)]` items (`crates/surfaces/rex/src/lib.rs:1`, `crates/surfaces/rex/src/hygiene.rs:96`, `crates/surfaces/desktop-slint/src/lib.rs:5`). Wave 5 adds no `unsafe` code. Gates: `cargo clippy --all-targets -- -D warnings`, and `cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check`.
*   **Resolution (2026-12-16):** applied.

## 🟡 Majors

### [Issue M-1] [`codebase-details + design + implementation-readiness + structural + style + zoom-out`] - Severity: Major
*   **Title:** Undeclared deviation: `--atelier-dsn` drops the client-certificate requirement of `0523` §4.4 and `S-1035`
*   **Affected Scope:** L44, L556, L148–158, L824–829. Line numbers are as reviewed.
*   **Loop status:** New in round 3. Six of seven reviewers raised it.
*   **Discrepancy Description:** `0523` §4.4 and ticket `S-1035` name the second DSN `<OPERATOR_MTLS_DSN>`. The plan uses `<OPERATOR_DSN>` and states that client certificates are not required. "Declared deviations" lists seven items and omits this one. The doc-sync never touches `0523` §4.4. After Wave 5 the ratified decision and the binary disagree. The same list omits `S-1036` item 3, which names `pgaaf tui --smoke --schema <schema>` while the test calls `run_smoke`.
*   **Rationale:** A security parameter of a ratified decision is relaxed without a record.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/strata/src/lib.rs:148-150, 233-235` make client certificates optional, so the plan's statement about `connect_checked` is accurate. Only the declaration is missing. **Operator decision:** accept the relaxation, or require client certificates before Task 5 starts. The `S-1036` item 3 part is the settled A-28. This fix records it as a declared deviation and leaves the test path as contested in round 1.
*   ***Proposed Edit:*** 2 edits.
    *   Location 1: Terms, line 44 — replace (as-reviewed L44–44, `replace`).
            Change: replace with:
                        > - `--atelier-dsn <OPERATOR_DSN>`: the RLS-enforced read connection. It logs in as `pgaaf_direct_operator` with TLS through `connect_checked` (`sslmode=verify-full` off loopback). Client certificates are not required. `0523` §4.4 and `S-1035` name the value `<OPERATOR_MTLS_DSN>`. That difference is a declared deviation.
    *   Location 2: Declared deviations, after line 156 — add the mTLS and CLI-smoke deviations (as-reviewed L156–156, `append`).
            Change: append after:
                        - `0523` §4.4 and `S-1035` name the second DSN `<OPERATOR_MTLS_DSN>`. The plan uses `<OPERATOR_DSN>`, and `connect_checked` makes client certificates optional (`crates/strata/src/lib.rs:148-150, 233-235`). Doc-sync: Task 6 Step 5 updates `0523` §4.4. Operator decision: accept the relaxation, or require client certificates before Task 5 starts.
                        - `S-1036` item 3 names `pgaaf tui --smoke --schema <schema>`. Task 6 test 2 calls `run_smoke` directly. A CLI parser unit test covers the flag.
*   **Resolution (2026-12-16):** applied.

### [Issue M-2] [`codebase-details + comprehension + style`] - Severity: Major
*   **Title:** Operator binding: unbound inputs, unnamed writer and login role, wrong `SYSTEM_USER` formats
*   **Affected Scope:** L122, L710–713, L770. Line numbers are as reviewed.
*   **Loop status:** New in round 3. The `SYSTEM_USER` sentence was written by a round-2 fix (M-21, hedged by N-4).
*   **Discrepancy Description:** The binding statement binds `SYSTEM_USER` to "the deploying `(tenant_id, app_instance_id, principal_id)`" but gives a value only for `$4`. The writer is "a session that can write the table". `pgaaf_direct_operator` appears as a grantee and is never named as the `--atelier-dsn` login. The test text says `SYSTEM_USER` returns "the bare identity under `trust` or `peer`". The bullet mixes four topics in about 230 words with an inline SQL statement. This is the one manual production step the plan depends on: without the binding every Atelier read returns zero rows, and a wrong guess surfaces later as "not found or not visible under FORCE RLS".
*   **Rationale:** An administrator working from the document must guess three of four parameters and two roles.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Measured: password auth over TCP gives `scram-sha-256:<role>`. The harness `pg_hba.conf` matches non-loopback TCP with `scram-sha-256` and the local socket with `trust`, where `SYSTEM_USER` is `NULL`. So the plan's sentence was false for `trust`, and the insert would fail on `NOT NULL`. The Tier 1 precedent reads the value as `String` (`crates/conformance/tests/tier1_axioms.rs:386-392`), which would panic on `NULL`. Read: the only write policy of the table is `FOR ALL TO pgaaf_migration_owner` (`sql/kernel/02_runtime_schema.sql:61-66`). `runtime.caller_roles()` is used only by the contract visibility policy (`sql/kernel/02_runtime_schema.sql:288`), and the three Atelier reads filter rows by tenant and app instance. So `'{}'` role grants suffice for a direct session. `mint_jwt` encodes the three claims (`crates/conformance/tests/wave4_consumer_apps.rs:132-151`). Comprehension gaps are not contested. The bullet is split into role, writer, statement, inputs, and context (style-3-15).
*   ***Proposed Edit:*** 2 edits.
    *   Location 1: Global Constraints, line 122 — replace the operator-prerequisite bullet (as-reviewed L122–122, `replace`).
            Change: replace with:
                          - Operator prerequisite: the `--atelier-dsn` session must already be bound in `runtime.principal_bindings`. Without that binding, every Atelier read returns zero rows under `FORCE RLS`. Wave 5 adds no binding command.
                            - *Login role.* `--atelier-dsn` logs in as `pgaaf_direct_operator`, the operator login role (`sql/kernel/01_roles_and_extensions.sql:49-58`). It holds `EXECUTE` on `atelier.get_project`, `atelier.list_releases`, and `atelier.list_revisions` (`sql/kernel/04_atelier_app.sql:169, 223, 251`). It needs no `atelier_*` role membership: the three functions filter rows by tenant and app instance only.
                            - *Writer.* The only write policy of the table is for `pgaaf_migration_owner` (`sql/kernel/02_runtime_schema.sql:61-66`). An administrator runs the statement as that role or as a superuser. The harness admin client is a superuser.
                            - *Statement.* `INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) VALUES ($1, $2, $3, $4, '{}'::text[]) ON CONFLICT (system_user_dn) DO UPDATE SET tenant_id = EXCLUDED.tenant_id, app_instance_id = EXCLUDED.app_instance_id`.
                            - *Inputs.* `$1`–`$3` are the deploying `tenant_id`, `app_instance_id`, and `principal_id`. They are the claims that the IdP token of a deploying principal carries. `$4` is `SELECT SYSTEM_USER` on the `--atelier-dsn` session. Under password auth it is `<auth_method>:<role>`, for example `scram-sha-256:pgaaf_direct_operator`. It is `NULL` under `trust`, so that session must use password auth.
                            - *Context.* For direct sessions, `runtime.current_tenant_id()` and `runtime.current_app_instance_id()` read this binding (`sql/kernel/02_runtime_schema.sql:70-109`). The Tier 1 precedent is `crates/conformance/tests/tier1_axioms.rs:386-400`.
    *   Location 2: Task 6 Step 1, lines 710–713 — replace the binding steps (as-reviewed L710–713, `replace`).
            Change: replace with:
                           - Bind the direct PG session (the operator prerequisite of Global Constraints):
                             1. Connect to PG 19 as `pgaaf_direct_operator` and query `SELECT SYSTEM_USER`, as `crates/conformance/tests/tier1_axioms.rs:386-392` does. The harness authenticates TCP sessions with `scram-sha-256`, so the value is `scram-sha-256:pgaaf_direct_operator`. Assert that it is not `NULL`.
                             2. On the admin client, run the binding statement of Global Constraints. `$1`–`$3` are the `tenant_id`, `app_instance_id`, and `principal_id` claims of `author_jwt`. `mint_jwt` encodes them (`crates/conformance/tests/wave4_consumer_apps.rs:132-151`). `$4` is the queried value. `pgaaf_direct_operator` has only `SELECT` on the table (`sql/kernel/02_runtime_schema.sql:67-68`).
                             3. The binding maps the direct PG session to the triple of the `inventory` project under `A2` `FORCE RLS`.
*   **Resolution (2026-12-16):** applied.

### [Issue M-3] [`comprehension`] - Severity: Major
*   **Title:** Expression-class gate names no call site for `generated_virtual` and `set_columns`
*   **Affected Scope:** L126, L626–628 against L633–636. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** The constraint puts `generated_virtual` and `set_columns` values in the SQL expression class, and the test table injects breakouts into them. The implementation steps route `query.sql_body` and every `default` through the gate. Nothing says where or how the other two are linted, or that the existing loop already covers them.
*   **Rationale:** The constraint, the test table, and the steps do not connect. The implementer must guess the mechanism for two of five expression-class fields.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/forma/src/package.rs:57-95`. The existing `lint_check_expr` loop lints each domain `check`, column `check`, `generated_virtual`, sidecar `check`, and `set_columns` value, and `lint_check_expr` now calls `lint_single_statement`. The mechanism exists. The plan only had to name it and its five context strings. Comprehension gaps are not contested.
*   ***Proposed Edit:*** 2 edits.
    *   Location 1: Global Constraints, line 126 — point at the call sites (as-reviewed L126–126, `sub`).
            Change: replace:
                        Each holds no dollar-quote opener (`$$` or `$tag$`). `query.sql_body` must be a `Statement::Query`.
            with:
                        Each holds no dollar-quote opener (`$$` or `$tag$`). `query.sql_body` must be a `Statement::Query`. Task 5 Step 3 names the call site of each field.
    *   Location 2: Task 5 Step 3, line 628 — name the call sites of `generated_virtual` and `set_columns` (as-reviewed L628–628, `replace`).
            Change: replace with:
                          - In `package.rs::compile_ir`, the existing `lint_check_expr` loop (`crates/forma/src/package.rs:57-95`) lints each domain `check`, column `check`, `generated_virtual`, sidecar `check`, and `set_columns` value. This plan leaves those calls unchanged. They now reach the gate through `lint_single_statement`. Their contexts are `domain.{domain}.check`, `entity.{entity}.{column}.check`, `entity.{entity}.{column}.generated_virtual`, `sidecar.{entity}__{attribute}.check`, and `command.{command}.set_columns.{column}`.
                          - Extend the same loop to every `default`. Contexts: `entity.{entity}.{column}.default`, `sidecar.{entity}__{attribute}.default`, `query.{name}.params.{param}.default`, and `command.{name}.params.{param}.default`.
*   **Resolution (2026-12-16):** applied.

### [Issue M-4] [`comprehension + style + zoom-out`] - Severity: Major
*   **Title:** The fetch-path handoff to registration cannot happen as described
*   **Affected Scope:** L535 with L505–506, L512, L534. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** On the `fetch` path the page never reloads and nothing copies the draft into the `atelier.register_revision` dialog. L535 still says the server renders the dialog's textareas "from the same submitted values on the next page load". The "Register this revision" hint it mentions appears in no render spec. The label "Handoff to commit" reads as a git action in a plan that gates every git write.
*   **Rationale:** This is the authoring half of the loop in the title. A reader cannot tell whether the `fetch` path has a requirement.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Adopted in the minimal form: the false sentence goes, the hint joins the fragment spec, and the label names registration. Zoom-out's larger restructure (one form with two submit buttons) is not adopted. The two-form layout follows the decision that `0513` §6 records for `#board-region` (`docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md:136`: the creation form stays outside the swapped region), and the plan states it in the Goals, the Global Constraints, and Task 4. Open after the fix: on the `fetch` path the author pastes the draft into the registration dialog by hand. Round 4 should judge whether that is acceptable.
*   ***Proposed Edit:*** 2 edits.
    *   Location 1: Task 4 Step 4, line 534 — add the hint to the fragment (as-reviewed L534–534, `replace`).
            Change: replace with:
                          - `render_atelier_preview_fragment(req: &FormaPreviewRequest, res: &FormaPreviewResult) -> Markup` returns the inner content of `#atelier-preview-result` (no wrapper). The content is a `valid` badge, `forma_ir_sha256` (or `-` when `None`), `compiled_sql_units`, and a `<ul>` of `diagnostics`. When `valid` is `true`, it adds one line: `Register this revision: copy forma_ir_sha256 into the atelier.register_revision dialog.` Maud escapes all of it.
    *   Location 2: Task 4 Step 4, line 535 — replace the handoff paragraph (as-reviewed L535–535, `replace`).
            Change: replace with:
                        - Registering a previewed revision: the author copies `forma_ir_sha256` from `#atelier-preview-result` into the `atelier.register_revision` dialog and submits that dialog. The preview form registers nothing. On the zero-JS path, the reloaded page pre-fills the dialog with the draft. On the `fetch` path, the page does not reload. The author then pastes the draft into the dialog by hand.
*   **Resolution (2026-12-16):** applied.

### [Issue M-5] [`codebase-details + design + implementation-readiness + style + zoom-out`] - Severity: Major
*   **Title:** Desktop refresh: no status detection, a lock across `await`, no default-list contract, no `None` case
*   **Affected Scope:** L389, L423, L428–432. Line numbers are as reviewed.
*   **Loop status:** New in round 3. Five reviewers raised it.
*   **Discrepancy Description:** `refresh_active_schema(client, &mut DesktopState)` forces the caller to hold a `std::sync::MutexGuard` across the helper's HTTP awaits inside a `tokio::spawn`ed task on a multi-thread runtime. `DesktopState` stores `operations`, so `DiscoveryEnvelope::default_list_query` is out of reach. The error rule keys on `404`, `401`/`403`, and `409`, but the raw methods return `Result<_, String>` in the format `{title} ({status}): {detail}`. The TUI's `starts_with("HTTP 404")` rule does not transfer, so the implementer chooses between string parsing and a structured error. `default_list_query == None` has no Desktop behaviour.
*   **Rationale:** Each point is a design decision the plan leaves open. The literal signature does not compile.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs:17-22, 30` (multi-thread runtime, `Arc<Mutex<DesktopState>>`, `rt.spawn`). `crates/surfaces/desktop-slint/src/client.rs:435-446` against `crates/surfaces/tui/src/client.rs:557-564` (two error formats). `std::sync::MutexGuard` is `!Send`, and `tokio::spawn` on a multi-thread runtime needs a `Send` future. Not compiled here. Not adopted: rewriting the four other existing `contains("409")` sites of the TUI client (zoom-out-3-2). They sit outside the Wave 5 tickets, and the plan now says that the rule covers the new branches only.
*   ***Proposed Edit:*** 6 edits.
    *   Location 1: Task 3 Interfaces, line 389 — replace with typed raw methods (as-reviewed L389–389, `replace`).
            Change: replace with:
                          - `DesktopClient::execute_query_raw(&self, contract_id: &str, after_token: Option<CausalToken>) -> Result<RawQueryResult, HttpError>` and `DesktopClient::execute_command_raw(&self, contract_id: &str, payload: &Value) -> Result<CommandCallResult, HttpError>`.
                          - `HttpError { pub status: u16, pub title: String, pub detail: String }` is new. `status` is the HTTP status code of the response. Its `Display` prints `{title} ({status}): {detail}` when `title` is not empty. Else it prints `HTTP {status}` and appends `: {detail}` when the body is not empty. That is the text of `format_http_error` (`crates/surfaces/desktop-slint/src/client.rs:435-446`). Callers match on `status` and never parse the text.
                          - `RawQueryResult` is new and mirrors the TUI type (`crates/surfaces/tui/src/client.rs:49-54`): `#[derive(Debug, Clone)] pub struct RawQueryResult { pub payload: Value, pub observed_token: Option<CausalToken>, pub policy_epoch: Option<i64> }`. `HttpError`, `RawQueryResult`, and `RefreshOutcome` are re-exported from `lib.rs`.
    *   Location 2: Task 3 Step 1, line 403 — pin the typed error in the mock gateway test (as-reviewed L403–403, `sub`).
            Change: replace:
                        Verify the `X-Pg-After-Token` and UUIDv7 `Idempotency-Key` headers.
            with:
                        Verify the `X-Pg-After-Token` and UUIDv7 `Idempotency-Key` headers. Assert that a `404` problem response yields `HttpError { status: 404, .. }` with `detail` equal to the problem detail.
    *   Location 3: Task 3 Step 4, line 423 — keep the envelope, not a flat operation list (as-reviewed L423–423, `sub`).
            Change: replace:
                        `pub operations: Vec<DiscoveredOperation>`
            with:
                        `pub envelope: DiscoveryEnvelope`
    *   Location 4: Task 3 Step 4, line 425 — store the envelope (as-reviewed L425–425, `sub`).
            Change: replace:
                        `apply_discovery` stores `operations` and computes `discovered_schemas` via `envelope.discovered_schemas()`.
            with:
                        `apply_discovery` stores `envelope` and computes `discovered_schemas` via `envelope.discovered_schemas()`.
    *   Location 5: Task 3 Step 4, after line 428 — add the refresh reducer (as-reviewed L428–428, `append`).
            Change: append after:
                          - `apply_refresh(&mut self, outcome: RefreshOutcome)` calls `apply_generic_query` for `RefreshOutcome::Rows(res)`. For `RefreshOutcome::NoList`, it empties `generic_headers` and `generic_rows`.
    *   Location 6: Task 3 Step 4, line 432 — replace the refresh helper and its error rule (as-reviewed L432–432, `replace`).
            Change: replace with:
                          - Split the refresh into I/O and a state update. `async fn fetch_active_schema(client: &DesktopClient, active_schema: &str, default_list: Option<&DiscoveredOperation>, after_token: Option<CausalToken>) -> Result<RefreshOutcome, HttpError>` awaits and never locks state. `RefreshOutcome` is `Rows(RawQueryResult)` or `NoList`. `DesktopState::apply_refresh` is the reducer. `pgaaf-desktop.rs` shares the state as `Arc<std::sync::Mutex<DesktopState>>` across `tokio::spawn` tasks (`crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs:17-22, 30`). `std::sync::MutexGuard` is `!Send`, so a helper that holds `&mut DesktopState` across an `await` does not compile there. Each caller awaits first and locks state between the two calls. Bootstrap, SSE delta refresh (only when `sse_matches_active_schema` is `true`), `on_refresh_requested`, `on_select_schema`, and post-command refresh all use the pair.
                          - Error rule, by `HttpError::status`: `404` sets `status_message` to `err.detail` and keeps the rows (uncompiled module). `401` and `403` set `status_message` to `err.to_string()` and `revoked = true`. `409` sets `revoked = true` and `revoked_reason`. Any other status sets `status_message` to `err.to_string()`. `NoList` sets `status_message` to `"{schema} exposes no list query"`.
*   **Resolution (2026-12-16):** applied.

### [Issue M-6] [`codebase-details + design + implementation-readiness + style + zoom-out`] - Severity: Major
*   **Title:** TUI prompt: contradictory `r` rule, no rendering path on generic schemas, a three-row panel for four commands, open runtime details
*   **Affected Scope:** L278, L305, L322–332, L338–351. Line numbers are as reviewed.
*   **Loop status:** New in round 3. The altitude part of zoom-out-3-9 is the settled A-26 and is dropped.
*   **Discrepancy Description:** L330 lists `r` as a no-op and then says every key except `Esc`, `Backspace`, and `Enter` appends its `Char`. `render(frame, &mut TuiState)` draws `LedgerDesk`. `render_generic_app(frame, &TuiState, &mut GenericAppView)` draws a generic schema from a different state value. "`render` draws the panel for both views" has no mechanism on a generic schema. `Constraint::Length(3)` shows at most three rows, and `atelier` and `b3zl` expose four commands. Test 7 is named for the generic view but says "`render`". Where the view lives, the initial load, the behaviour after `r` when the active schema disappears, and the footer separators are unstated.
*   **Rationale:** On a generic schema the user either types into an invisible prompt or sees the wrong table under it.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/surfaces/tui/src/ui.rs:270` and `:433` take different state types. `run_interactive` (`crates/surfaces/tui/src/client.rs:645`) never constructs a `GenericAppView`. Today its only construction and the only call of `render_generic_app` sit in one unit test (`crates/surfaces/tui/src/lib.rs:209, 221`), so Wave 5 adds the generic view to the event loop. Command counts are 3 for `desk` and 4 each for `atelier` and `b3zl` (`crates/bin/gateway/src/registry.rs:154-158, 440-445, 817-822`). Footers are at `ui.rs:291, 454`. Both render functions now call one `render_command_prompt` on a five-row chunk, and test 7 renders through `render_generic_app`.
*   ***Proposed Edit:*** 11 edits.
    *   Location 1: Task 2 Interfaces, after line 288 — add the prompt renderer (as-reviewed L288–288, `append`).
            Change: append after:
                          - `pgaaf_surface_tui::render_command_prompt(frame: &mut Frame, prompt: &CommandPromptState, area: Rect)` in `ui.rs`. Both render functions call it (Step 3).
    *   Location 2: Task 2 Step 1, after line 298 — add the `r` test case (as-reviewed L298–298, `append`).
            Change: append after:
                           - `handle_key(KeyCode::Char('r'))` in `InputArgs` appends `'r'`. It does not start a refresh.
    *   Location 3: Task 2 Step 1, line 305 — replace test 7 (as-reviewed L305–305, `replace`).
            Change: replace with:
                        7. `generic_app_view_renders_open_prompt_at_60x20`: with `TestBackend::new(60, 20)`, build a `TuiState` with `active_schema = "catalog"`. Its envelope authorizes four `catalog` commands, and `command_prompt` is `SelectCommand { selected: 3, .. }`. Render it through `render_generic_app` with a `GenericAppView` for `catalog`. Verify that `render_generic_app` returns without panic. Verify that the buffer holds the four contract ids, with `>` on the fourth row. Verify that it clips no footer token.
    *   Location 4: Task 2 Step 3, line 322 — state the footer separator (as-reviewed L322–322, `sub`).
            Change: replace:
                        A test envelope without commands keeps every existing `60x20` `LedgerDesk` test green.
            with:
                        A test envelope without commands keeps every existing `60x20` `LedgerDesk` test green. Both renderers separate footer tokens with two spaces, as today (`crates/surfaces/tui/src/ui.rs:291, 454`).
    *   Location 5: Task 2 Step 3, line 330 — replace the key rule (as-reviewed L330–330, `replace`).
            Change: replace with:
                            - Every other key appends its `Char`. `Tab`, `Up`, and `Down` do nothing. The global shortcuts (`q`, `r`, `Tab`, `c`, `j`, `k`) do not fire while the prompt is open, because key events route only to `handle_key`.
    *   Location 6: Task 2 Step 3, line 332 — replace the panel description (as-reviewed L332–332, `replace`).
            Change: replace with:
                        - Both render functions draw the prompt the same way. `render(frame, &mut TuiState)` (`crates/surfaces/tui/src/ui.rs:270`) draws `LedgerDesk`. `render_generic_app(frame, &TuiState, &mut GenericAppView)` (`crates/surfaces/tui/src/ui.rs:433`) draws a generic schema. `run_interactive` owns the `GenericAppView` value as a local. Each function keeps its constraint list (`crates/surfaces/tui/src/ui.rs:302-308`, `:465-471`). When `state.command_prompt.is_some()`, each pushes one more constraint, `Constraint::Length(5)`, between the content row and the footer. The content row (`Min(4)`) shrinks. Each then calls `render_command_prompt(frame, prompt, chunk)` on that chunk. The panel has no border.
                        - The panel splits its chunk into a one-row title `Paragraph` and a four-row body. In `SelectCommand` the title reads `Commands for {schema} (Esc cancels)`. The body is a `List` with a `ListState` whose offset follows `selected`. Each row is one `contract_id`, and the selected row starts with `> `. Four rows show four commands, so `desk` (three commands), `atelier`, and `b3zl` (four commands each) fit without scrolling. More commands scroll with `selected`.
                        - In `InputArgs` the title is `[{contract_id}] {arg name} ({sql_type}): {input}`. The body shows the `error` in red. The prompt does not pre-fill defaults. A blank required argument returns the gateway `400`. The prompt shows that text as `error` and stays open.
    *   Location 7: Task 2 Step 4, line 338 — name the initial load (as-reviewed L338–338, `sub`).
            Change: replace:
                        Otherwise default to `"desk"` when present, else to the first discovered schema.
            with:
                        Otherwise default to `"desk"` when present, else to the first discovered schema. The initial load is then the schema-switch load below.
    *   Location 8: Task 2 Step 4, line 344 — the initial load reuses the switch load (as-reviewed L344–344, `sub`).
            Change: replace:
                        It displays an inline `status_message` on `404` uncompiled-module errors.
            with:
                        It displays an inline `status_message` on `404` uncompiled-module errors. The same load runs once at start-up for the initial schema.
    *   Location 9: Task 2 Step 4, line 349 — replace the `r` rule (as-reviewed L349–349, `replace`).
            Change: replace with:
                            - `r` re-discovers, replaces `state.envelope`, and refreshes the active schema. When the active schema is no longer discovered, `r` runs the initial schema resolution again. It sets `status_message` to `schema '{s}' is no longer visible`.
    *   Location 10: Task 2 Step 4, line 350 — state where the generic view lives (as-reviewed L350–350, `sub`).
            Change: replace:
                        Draft preservation: while `command_prompt.is_some()`, a delta updates `causal_token` and `sse_status` only.
            with:
                        Draft preservation: while `command_prompt.is_some()`, a delta updates `causal_token` and `sse_status` only. While `desk` is active, the local `GenericAppView` of `run_interactive` is `None`.
    *   Location 11: Task 2 Step 4, line 351 — scope the rule to the new branches (as-reviewed L351–351, `sub`).
            Change: replace:
                        Do not use `contains`, which the existing `:720` does.
            with:
                        Do not use `contains`, which the existing `:720` does. The rule applies to the new branches only. The five existing `contains("409")` sites (`crates/surfaces/tui/src/client.rs:676, 720, 747, 799, 831`) are not edited.
*   **Resolution (2026-12-16):** applied.

### [Issue M-7] [`comprehension + design + implementation-readiness`] - Severity: Major
*   **Title:** `apply-atelier` records a sidecar-declaring revision as fully applied after its core units
*   **Affected Scope:** L661, L563, L640–645, L70 (Risks table has no row). Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** Step 8 drops every `04_migrations/*` unit, applies the rest, inserts the `runtime.schema_migrations` row, and prints ok. The only guard is the sentence "Wave 5 packages declare no sidecars". Nothing stops an Atelier revision that declares one. Such a revision deploys partially and passes both gates. It can never complete: the exact-SHA re-run short-circuits to `(already applied)`, and `dba-ops backfill --script FILE` has no file to run, because the units exist only in memory.
*   **Rationale:** The ledger becomes false for that package, and the path is unrecoverable through the tool.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/forma/src/codegen_sql.rs:34-46` emits `04_migrations/<entity>__<attribute>_<phase>.sql` for every sidecar, and `:1890-1893` names the four phases. `crates/bin/dba-ops/src/main.rs:86-90` is the exclusion. Adopted the design recommendation (fail closed, with a unit test and a Risks row) over the implementation-readiness suggestion (warn or refuse). Refusing is the only outcome that keeps the ledger true.
*   ***Proposed Edit:*** 4 edits.
    *   Location 1: Risks & Mitigations, after line 166 — add a sidecar row (as-reviewed L166–166, `append`).
            Change: append after:
                        | **Sidecar-declaring revisions** | A revision whose package emits `04_migrations/*` units (`crates/forma/src/codegen_sql.rs:34-46`) would record a `runtime.schema_migrations` row after its core units alone. | `apply-atelier` fails closed before `--dsn` when the package holds one `04_migrations/` path. A unit test pins it. Sidecar packages wait for `M8.1`. |
    *   Location 2: Task 5 Interfaces, after line 562 — add the fail-closed unit filter (as-reviewed L562–562, `append`).
            Change: append after:
                          - `atelier_core_units(pkg: &FormaPackage) -> Result<Vec<(String, String)>, String>` sorts the units by `order` and drops `04_migrations/*` paths. It fails closed when the package holds one such path: `apply-atelier does not deploy sidecar units: {path}; sidecar packages are deferred to M8.1`. Only `cmd_migrate_apply_atelier` calls it.
    *   Location 3: Task 5 Step 1, after line 593 — add the sidecar test (as-reviewed L593–593, `append`).
            Change: append after:
                        4. `atelier_core_units_fails_closed_on_sidecar_units`:
                           - A `forma/b3zl` package has no `04_migrations/` unit, so `atelier_core_units` returns its core units in `order`.
                           - A unit list that holds `04_migrations/item__note_01_expand.sql` returns `Err` containing `does not deploy sidecar units`.
    *   Location 4: Task 5 Step 3, line 661 — replace step 8 with the fail-closed filter (as-reviewed L661–661, `replace`).
            Change: replace with:
                          8. Call `atelier_core_units(&pkg)` and pass the result to `apply_compiled_sql_units`. It excludes `04_migrations/` units and fails closed when the package holds one. `04_migrations/` holds four-phase sidecar scripts: `01_expand`, `02_backfill`, `03_converge`, and `04_contract` (`crates/forma/src/codegen_sql.rs:1890-1893`). `cmd_migrate_apply` excludes them too (`crates/bin/dba-ops/src/main.rs:86-90`). A sidecar package therefore stays undeployed and unrecorded. It is `M8.1` work. The units come from memory, so no file exists for `dba-ops backfill --script FILE`.
*   **Resolution (2026-12-16):** applied.

## 🟢 Nit bundles

### [Issue N-1] [`design + zoom-out`] - Severity: Nit
*   **Title:** The type check admits column constraints. The parser is already there
*   **Affected Scope:** L125, L564, L611–612, L630. Line numbers are as reviewed.
*   **Loop status:** New in round 3. It sits at the scope of the round-2 fix M-4 (the `is_bare_pg_type` scanner).
*   **Discrepancy Description:** `is_bare_pg_type` admits any lowercase word sequence. `type = "text default now"` or `"text unique"` adds a column constraint that skips the expression-class lint. sqlparser 0.53 with `PostgreSqlDialect` is already a dependency of `crates/forma`, and the same task builds `parse_single_statement`.
*   **Rationale:** The hardening claims to place every author-controlled string in a validation class. One class has a hole with a one-mechanism fix.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Measured in a scratch crate against sqlparser 0.53.0 (`.unlazy/wave5-plan-r3/evidence/spg-types.txt`). `SELECT CAST(NULL AS <type>)` rejects `text default now`, `text unique`, `text not null`, `text primary key`, `text generated always as identity`, `tstzrange null`, and `text[] array`. It accepts `text`, `uuid`, `smallint`, `numeric(12,2)`, `character varying (160)`, `timestamp with time zone`, `text[]`, and `tstzrange`. `forma/**/*.toml` hold only `text`, `uuid`, `bigint`, `tstzrange`, and `smallint`, so the zero-drift expectation holds. A charset whitelist in front of the parse closes the literal-escape route (`foo('a\'); …')`). The shape check is specified because `text) , (SELECT 1` also parses as one query.
*   ***Proposed Edit:*** 4 edits.
    *   Location 1: Global Constraints, line 125 — replace the scanner description (as-reviewed L125–125, `sub`).
            Change: replace:
                        `pg_type` passes the `is_bare_pg_type` scanner (Task 5 Step 3). It admits whitespace-separated lowercase ASCII words. Each word takes at most one `(n)` or `(n,m)` group, a group may stand alone, and the type takes at most one trailing `[]`.
            with:
                        `pg_type` passes the `is_bare_pg_type` check (Task 5 Step 3). The string holds only lowercase ASCII letters, digits, `_`, space, comma, parentheses, and brackets. It also parses as exactly one data type: `SELECT CAST(NULL AS <pg_type>)` is one `Statement::Query` with one projection, `CAST(NULL AS …)`. A column constraint inside a type string, such as `text default now`, fails.
    *   Location 2: Task 5 Interfaces, line 564 — name the parser entry point (as-reviewed L564–564, `sub`).
            Change: replace:
                        the private `is_bare_pg_type(s: &str) -> bool` in `ir.rs`, plus the validation classes of Global Constraints.
            with:
                        the private `is_bare_pg_type(s: &str) -> bool` in `ir.rs`, the `pub(crate) fn parse_single_statement(sql: &str) -> Result<Statement, String>` in `linter.rs`, and the validation classes of Global Constraints.
    *   Location 3: Task 5 Step 1, lines 611–612 — replace the type test rows (as-reviewed L611–612, `replace`).
            Change: replace with:
                          - In `ir.rs`, `is_bare_pg_type_accepts_bare_types_only`:
                            - `is_bare_pg_type` accepts `text`, `uuid`, `smallint`, `numeric(12,2)`, `character varying (160)`, `timestamp with time zone`, `text[]`, and `tstzrange`. These are the types of the three fixtures.
                            - It rejects `text default now`, `text unique`, `text generated always as identity`, `tstzrange null`, `text[] default 'x'`, `"text"`, `pg_catalog.text`, and `integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --`.
    *   Location 4: Task 5 Step 3, line 630 — replace the scanner with the parser check (as-reviewed L630–630, `replace`).
            Change: replace with:
                          - `is_bare_pg_type(s: &str) -> bool` in `ir.rs` uses the parser and adds no dependency. `crates/forma/Cargo.toml` and `Cargo.lock` are not edited. It trims `s` and rejects an empty string. It rejects any byte outside lowercase ASCII letters, digits, `_`, space, comma, `(`, `)`, `[`, and `]`. It then calls `crate::linter::parse_single_statement(&format!("SELECT CAST(NULL AS {s})"))`. It returns `true` only when the result is one `Statement::Query` with no `WITH`, `LIMIT`, or `INTO` clause. That query must have no `FROM` and exactly one projection. The projection must be `CAST(NULL AS <type>)` with no alias. sqlparser 0.53.0 rejects each column-constraint keyword after a type. It accepts the bare types of all fixtures (measured with sqlparser 0.53.0).
*   **Resolution (2026-12-16):** applied.

### [Issue N-2] [`implementation-readiness`] - Severity: Nit
*   **Title:** Residual-risk row does not say what passes the gate and what contains it
*   **Affected Scope:** L169–171. Line numbers are as reviewed.
*   **Loop status:** New in round 3. The second half of design-3-3 (the data-modifying CTE) is folded into this issue; its first half is N-1.
*   **Discrepancy Description:** Function calls inside expressions and `sql_body` pass the single-statement gate and run later under other roles. The row does not say so. A data-modifying CTE is one statement to the gate. Containment then rests on the read-only transaction and the gateway grants, which the plan does not name.
*   **Rationale:** The deferral must be explicit for the residual surface to be honest.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Measured. sqlparser 0.53.0 parses `WITH d AS (INSERT …) SELECT` and `SELECT 1 INTO t2` as one `Statement::Query`. It rejects `WITH d AS (DELETE …) SELECT` with a parser error, so the design reviewer's example is wrong for `DELETE`. In a `READ ONLY` transaction PG 19.0 rejects the CTE, `SELECT INTO`, and `FOR UPDATE` (`.unlazy/wave5-plan-r3/evidence/pg-readonly.txt`). `execute_query` opens such a transaction (`crates/bin/gateway/src/backend.rs:412-436`).
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Risks & Mitigations, line 171 — state what passes the gate and what contains it (as-reviewed L171–171, `sub`).
            Change: replace:
                        Code review checks each new IR field against the class list.
            with:
                        Code review checks each new IR field against the class list. Function calls inside expressions and `sql_body` pass the gate. They run later as `pgaaf_gateway_role` inside a read-only transaction (`crates/bin/gateway/src/backend.rs:412-436`). A data-modifying CTE (`WITH … AS (INSERT …)`) and `SELECT … INTO` also parse as one `Statement::Query`. PostgreSQL rejects those writes in the read-only transaction (measured on PG 19.0).
*   **Resolution (2026-12-16):** applied.

### [Issue N-3] [`codebase-details + design + implementation-readiness + structural + style`] - Severity: Nit
*   **Title:** Citations and hedges that measurement settles
*   **Affected Scope:** L26, L164, L165, L166, L322, L430, L489, L496, L510, L623, L645. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** L166 says only `CREATE DOMAIN` and `CREATE TABLE` collide and cites `codegen_sql.rs:1807`, which is inside a `04_migrations` unit. The temporal foreign-key `ALTER TABLE … ADD CONSTRAINT` also collides. L165 and L430 hedge the axum body limit and the Slint `current-index` reset as unverified. L322 cites `TuiState::new("3.1", 42)` for three call sites; the literal matches one. L26 puts a citation inside a value list. L623 cites a bare path into the cargo registry. L164, L489, L496, and L510 name only "router.rs", without a path.
*   **Rationale:** Each is a precision defect that a reader can check.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** All verified by reading the cited source: `crates/forma/src/codegen_sql.rs:101` (`CREATE DOMAIN`), `:139-144` (the temporal foreign-key `ALTER TABLE … ADD CONSTRAINT`), `:160, 245, 292` (`CREATE TABLE`), and `:1807` (a `CREATE TABLE` inside `emit_sidecar_phases`, a `04_migrations` unit). `REG/axum-core-0.5.6/src/extract/default_body_limit.rs:127-128` (2 MB for `Bytes`-based extractors). `REG/i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:56-58, 68-70`. `crates/surfaces/tui/src/lib.rs:48, 102, 190`: the literal `TuiState::new("3.1", 42)` matches line 48 only. The other two are `("3.1", 9)` and `("3.2", 7)`, so the two-argument claim holds, and the plan now cites all three lines. The L645 citation disappears with the sentence (N-22).
*   ***Proposed Edit:*** 11 edits.
    *   Location 1: Terms, line 26 — move the citation out of the value list (as-reviewed L26–26, `sub`).
            Change: replace:
                        `primitive` (`command`, `query`, `event`, or `policy`, `sql/kernel/02_runtime_schema.sql:260`), and `args`.
            with:
                        `primitive` (`command`, `query`, `event`, or `policy`), and `args` (`sql/kernel/02_runtime_schema.sql:260`).
    *   Location 2: Risks & Mitigations, line 164 — full path (as-reviewed L164–164, `sub`).
            Change: replace:
                        Inherited from Wave 2 (`router.rs`)
            with:
                        Inherited from Wave 2 (`crates/surfaces/web/src/router.rs`)
    *   Location 3: Risks & Mitigations, line 165 — calibrate the axum hedge (as-reviewed L165–165, `sub`).
            Change: replace:
                        The `256 KiB` cap is below the default body limit axum applies to `/v3/commands` (not verified against the axum source in this workspace).
            with:
                        The `256 KiB` cap is below the axum default body limit of `2,097,152` bytes that applies to `/v3/commands` (`REG/axum-core-0.5.6/src/extract/default_body_limit.rs:127-128`).
    *   Location 4: Risks & Mitigations, line 166 — correct the collision set (as-reviewed L166–166, `sub`).
            Change: replace:
                        Only the plain `CREATE DOMAIN` and `CREATE TABLE` statements of the core units collide (`crates/forma/src/codegen_sql.rs:101, 160, 245, 292, 1807`).
            with:
                        Three kinds of core-unit statement collide: plain `CREATE DOMAIN` (`crates/forma/src/codegen_sql.rs:101`), `CREATE TABLE` (`:160, 245, 292`), and the temporal foreign-key `ALTER TABLE … ADD CONSTRAINT` (`:139-144`).
    *   Location 5: Task 2 Step 3, line 322 — the literal matches one call site only (as-reviewed L322–322, `sub`).
            Change: replace:
                        Existing `TuiState::new("3.1", 42)` call sites (`crates/surfaces/tui/src/lib.rs:48, 102, 190`) compile unchanged.
            with:
                        The existing `TuiState::new(schema_version, policy_epoch)` call sites (`crates/surfaces/tui/src/lib.rs:48, 102, 190`) compile unchanged.
    *   Location 6: Task 3 Step 4, line 430 — calibrate the Slint hedge (as-reviewed L430–430, `sub`).
            Change: replace:
                        Slint resets `current-index` to 0 on every model change (not verified against the Slint source in this workspace).
            with:
                        Slint resets `current-index` to 0 on every model change (`REG/i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:56-58, 68-70`).
    *   Location 7: Task 4 Step 3, line 489 — full path (as-reviewed L489–489, `sub`).
            Change: replace:
                        (`Invalid integer for '{key}'` and four siblings, `router.rs:335-369`)
            with:
                        (`Invalid integer for '{key}'` and four siblings, `crates/surfaces/web/src/router.rs:335-369`)
    *   Location 8: Task 4 Step 3, line 510 — full path (as-reviewed L510–510, `sub`).
            Change: replace:
                        Delete the now-unused `format_json_cell` and the `BTreeSet` import in `views.rs`. `router.rs` has no such import.
            with:
                        Delete the now-unused `format_json_cell` and the `BTreeSet` import in `views.rs`. `crates/surfaces/web/src/router.rs` has no such import.
    *   Location 9: Task 4 Step 3, line 496 — full path (as-reviewed L496–496, `sub`).
            Change: replace:
                        (`router.rs:469`)
            with:
                        (`crates/surfaces/web/src/router.rs:469`)
    *   Location 10: Task 5 Step 3, line 623 — prefix the registry path (as-reviewed L623–623, `sub`).
            Change: replace:
                        (`sqlparser-0.53.0/src/parser/mod.rs:423-426`)
            with:
                        (`REG/sqlparser-0.53.0/src/parser/mod.rs:423-426`)
    *   Location 11: Task 4 Step 3, line 489 — full path (as-reviewed L489–489, `sub`).
            Change: replace:
                        and delete the duplicate coercion logic in `router.rs`.
            with:
                        and delete the duplicate coercion logic in `crates/surfaces/web/src/router.rs`.
*   **Resolution (2026-12-16):** applied.

### [Issue N-4] [`style`] - Severity: Nit
*   **Title:** The daemon rule is spelled out four times, and two blanket sentences carry no decision
*   **Affected Scope:** L37, L80, L116, L121 (the rule), L46 and L99 (the blanket sentences). Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** The `ADR-044` rule ("no `Forma` runtime daemon in `crates/strata`") is spelled out four times (L37, L80, L116, L121). L121 appends it to a bullet about DDL roles, where no reader decides anything about daemons. No task proposes a daemon. "Every task preserves all eight" (L99) has no measurable content. "It is not among the installed skills on the authoring workstation" (L46) is a workstation observation with no reader decision.
*   **Rationale:** Repetition without a decision.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The rule is stated once at L37, as the plan already satisfies it: `apply-atelier` compiles in memory and starts no service (style-3-5). L80 and L116 keep the `ADR-044` name without the rule, and the L121 sentence is dropped. The ADR list at L33 and the compile-in-memory citation in Task 5 are unchanged. The two blanket sentences are dropped (style-3-6, style-3-7).
*   ***Proposed Edit:*** 5 edits.
    *   Location 1: Terms, line 37 — state how the plan satisfies `ADR-044` (as-reviewed L37–37, `sub`).
            Change: replace:
                        The plan keeps that rule as: no `Forma` runtime daemon in `crates/strata`.
            with:
                        The plan keeps that rule: `apply-atelier` compiles in memory and starts no service.
    *   Location 2: Terms, line 46 — drop the workstation observation (as-reviewed L46–46, `replace`).
            Change: replace with:
                        > - `/swarm`: the operator's parallel-dispatch command named in `0523` §5. `superpowers` subagents are the fallback.
    *   Location 3: Proposed Architecture, line 80 — drop the repeated daemon rule (as-reviewed L80–80, `sub`).
            Change: replace:
                        (`ADR-044`: no `Forma` runtime daemon in `crates/strata`)
            with:
                        (`ADR-044`)
    *   Location 4: Global Constraints, line 99 — drop the blanket promise (as-reviewed L99–99, `sub`).
            Change: replace:
                         see the axiom list under *Terms* above. Every task preserves all eight.
            with:
                         see the axiom list under *Terms* above.
    *   Location 5: Global Constraints, line 116 — drop the repeated daemon rule (as-reviewed L116–116, `sub`).
            Change: replace:
                        **`dba-ops` isolation (`A2`, `ADR-044`: no `Forma` runtime daemon in `crates/strata`):**
            with:
                        **`dba-ops` isolation (`A2`, `ADR-044`):**
*   **Resolution (2026-12-16):** applied.

### [Issue N-5] [`style`] - Severity: Nit
*   **Title:** Any matched delta injects the `desk` state strip, not only a `desk` delta
*   **Affected Scope:** L63. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** L63 says a `desk` delta still injects the `desk` state strip into generic pages. Any delta for the same tenant and app instance re-queries `desk.list_work_items` and emits `board` and `state`.
*   **Rationale:** Calibration.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/surfaces/web/src/router.rs:525-579`.
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Problem Statement, line 63 — calibrate to any matched delta (as-reviewed L63–63, `sub`).
            Change: replace:
                        A `desk` delta still injects the `desk` state strip into those pages today (`crates/surfaces/web/src/views.rs:14, 432`).
            with:
                        Any delta for the same tenant and app instance still injects the `desk` state strip into those pages today (`crates/surfaces/web/src/router.rs:525-579`).
*   **Resolution (2026-12-16):** applied.

### [Issue N-6] [`style`] - Severity: Nit
*   **Title:** Five word-level defects
*   **Affected Scope:** L102, L168, L209–210, L301, L332. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** L168 sets prose in a code span (`Task 6`). The L301 test name claims "without overflow", and the test asserts no panic and footer tokens only. L209–210 say only "backend.rs" calls the two functions; the `registry.rs` unit tests call both. L102 is passive with no owner. L167 says cells clip "at the terminal edge"; they clip at each column edge.
*   **Rationale:** Precision.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: as-reviewed L222–226. The Task 1 unit tests the plan itself specifies (`atelier_preview_returns_structured_diagnostics_for_valid_3vl_and_mismatch` and `roles_allow_enforces_atelier_viewer_or_author`) call both functions. Neither function exists in the repository today (grep), so the old sentence described a post-task state that Task 1 falsifies. The L301 name becomes `generic_app_view_renders_wide_schema_and_keeps_footer_tokens_at_60x20`. The blank-required-argument behaviour (codebase-details-3-11) is stated with the prompt description.
*   ***Proposed Edit:*** 6 edits.
    *   Location 1: Global Constraints, line 102 — name the owner of the acceptance (as-reviewed L102–102, `sub`).
            Change: replace:
                        Maintaining an idle SSE stream on an uncompiled schema is an accepted `A4`/`A5` trade-off.
            with:
                        The plan accepts an idle SSE stream on an uncompiled schema as an `A4`/`A5` trade-off.
    *   Location 2: Risks & Mitigations, line 167 — name the column edge (as-reviewed L167–167, `sub`).
            Change: replace:
                        truncate cell text at the terminal edge
            with:
                        truncate cell text at its column edge
    *   Location 3: Risks & Mitigations, line 168 — prose is not a code span (as-reviewed L168–168, `sub`).
            Change: replace:
                        Pin this invariant in `Task 6` live conformance tests.
            with:
                        Pin this invariant in the Task 6 live conformance tests.
    *   Location 4: Task 1 Interfaces, line 209 — the unit tests call the function (as-reviewed L209–209, `sub`).
            Change: replace:
                        The function is `pub(crate)`. Only `backend.rs` calls it.
            with:
                        The function is `pub(crate)`. Only `backend.rs` and the `registry.rs` unit tests call it.
    *   Location 5: Task 1 Interfaces, line 210 — the unit tests call the function (as-reviewed L210–210, `sub`).
            Change: replace:
                        The function is `pub(crate)`. Only `backend.rs` calls it.
            with:
                        The function is `pub(crate)`. Only `backend.rs` and the `registry.rs` unit tests call it.
    *   Location 6: Task 2 Step 1, line 301 — the test name claims what the test asserts (as-reviewed L301–301, `replace`).
            Change: replace with:
                        3. `generic_app_view_renders_wide_schema_and_keeps_footer_tokens_at_60x20`: With `TestBackend::new(60, 20)`, render a `GenericAppView` of 8 headers and 2 rows through `render_generic_app`. Verify that it returns without panic and clips no footer token (`[Tab] switch`, `[c] command`).
*   **Resolution (2026-12-16):** applied.

### [Issue N-7] [`style`] - Severity: Nit
*   **Title:** GLOSSARY `_Avoid_` lists differ from `0523` §2
*   **Affected Scope:** L832–835. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** `0523` §2 lists `hardcoded tab`, `app router`, `browser compiler`, `direct forma dep`, `auto-DDL daemon`, and `RLS bypass migration`. The plan substitutes new terms, so two lists would compete.
*   **Rationale:** Two vocabularies for one term.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The entries take the `_Avoid_` terms of `0523` §2 (`docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:95-97`) and the `**Term**:` / `_Avoid_:` form of their neighbours (`GLOSSARY.md:55-57`). The edit is inside the Task 6 tail replacement (N-16).
*   ***Proposed Edit:*** none of its own. Applied inside the edit of N-16 (Task 6 tail).
*   **Resolution (2026-12-16):** applied. The text rides inside the applied edit of N-16.

### [Issue N-8] [`comprehension`] - Severity: Nit
*   **Title:** Undefined or unlinked terms, and IR field names given without paths
*   **Affected Scope:** L34–38, L71, L56, L625, L634–636, L770. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** `0522` is a bare number. "Wayfinder map ticket", `I-2`, "Seam 1", and "Wave 3 surface" have no link or definition. `0508` gets a path only at L93. "reverted-Beta4" is undefined. `policy_epoch` is a state field, an error class, and a revocation trigger, but the plan never says what counts it. The validation table names fields in prose ("the temporal key and temporal foreign-key column names"). The origin of `PGAAF_OPERATOR_PASSWORD` is unstated.
*   **Rationale:** A fresh reader must guess paths and terms.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `sql/kernel/02_runtime_schema.sql:37, 462` (counter and `MAX`), `crates/foundation/src/lib.rs:21` and `crates/surfaces/http/src/router.rs:116` (header), `crates/conformance/tests/tier2_distributed.rs:406` (the only writer). `crates/forma/src/linter.rs:33` names the reverted SQL/PGQ constructs. `crates/forma/src/ir.rs` gives each row its field path. The password origin is stated in the role bootstrap (B-1).
*   ***Proposed Edit:*** 7 edits.
    *   Location 1: Terms, line 34 — link `S-1026` and `I-2` (as-reviewed L34–34, `sub`).
            Change: replace:
                        `S-1026`: its Wayfinder map ticket and the parent of `S-1031`–`S-1036` (initiative `I-2`).
            with:
                        [`S-1026`](https://linear.app/s-a-c/issue/S-1026/wayfinder-map-wave-5-interactive-multi-app-surfaces-and-live-atelier): its Wayfinder map ticket and the parent of `S-1031`–`S-1036`. Initiative [`I-2`](https://linear.app/s-a-c/initiative/pgaaf-v3-axiomatically-strict-rust-postgresql-19-269e1b2f0a8f) holds them (`docs/agents/issue-tracker.md` §1).
    *   Location 2: Terms, line 35 — link `0522` (as-reviewed L35–35, `sub`).
            Change: replace:
                        (`0522`). The repository does not expand the name.
            with:
                        ([`0522`](../../05-architecture/0522-wave4-atelier-b3zl-design-decisions.md)). The repository does not expand the name.
    *   Location 3: Terms, line 38 — link `0508` (as-reviewed L38–38, `sub`).
            Change: replace:
                        (`0508` §5).
            with:
                        ([`0508` §5](../../05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md)).
    *   Location 4: Terms, after line 56 — add policy epoch, seam numbering, and the registry path (as-reviewed L56–56, `append`).
            Change: append after:
                        > - *Principal Policy Epoch* (`policy_epoch`): the counter on each `runtime.principal_bindings` row. It starts at `1` (`sql/kernel/02_runtime_schema.sql:37`). `discover_surface()` returns the caller's `MAX(policy_epoch)` (`sql/kernel/02_runtime_schema.sql:462`). Each HTTP response echoes it in the `X-Pg-Policy-Epoch` header (`crates/foundation/src/lib.rs:21`, `crates/surfaces/http/src/router.rs:116`). A higher epoch on a later discovery closes the principal's long-lived streams (the eviction guard). No kernel routine raises it today. The only writer is the test `crates/conformance/tests/tier2_distributed.rs:406`.
                        > - *Seam N*: the six test seams of the `S-1038` spec. `Seam 1` is foundation and gateway. `Seam 6` is the live PG 19 conformance suite.
                        > - `REG`: `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f`, the local cargo registry source root. A citation into `REG` is outside the repository.
    *   Location 5: Non-Goals, line 71 — link the Wave 3 decisions (as-reviewed L71–71, `sub`).
            Change: replace:
                        (`desktop-slint` is a Wave 3 surface, `0502:58`)
            with:
                        (`desktop-slint` is a Wave 3 surface, [`0519`](../../05-architecture/0519-m5-wave3-implementation-decisions.md), `0502:58`)
    *   Location 6: Task 5 Step 3, line 625 — name the existing checks (as-reviewed L625–625, `sub`).
            Change: replace:
                        The reverted-Beta4, dynamic-`EXECUTE`, and AST checks keep their behaviour.
            with:
                        The existing checks keep their behaviour: the `REVERTED_BETA4_PATTERNS` scan for SQL that PG 19 Beta 4 reverted (`crates/forma/src/linter.rs:33`), the dynamic-`EXECUTE` check, and the AST checks.
    *   Location 7: Task 5 Step 3, lines 634–636 — give each row its IR field paths (as-reviewed L634–636, `replace`).
            Change: replace with:
                            - Identifier class (`crates/forma/src/ir.rs`): `PackageMeta.name` and `.schema` (`:44-45`). Each key of `FormaIR.domains`, `.entities`, `.queries`, `.commands`, `.events`, and `.policies` (`:280-285`). `ColumnDef.name` (`:58`). `LedgerDef.table_name` (`:114`). `SidecarDef.attribute` (`:129`). `TemporalKeyDef.key_columns[]` and `.range_column` (`:88-89`). `TemporalForeignKeyDef.columns[]` and `.range_column` (`:94-95`). `ParamDef.name` (`:158`). Each `CommandDef.set_columns` key (`:220`). `ColumnDef.domain` (`:62`). `CommandDef.outbox_intent_type` (`:216`).
                            - Token class: `DomainDef.pg_type` (`:52`), `ColumnDef.pg_type` (`:60`), `SidecarDef.pg_type` (`:130`), and `ParamDef.pg_type` (`:159`). Each `PartitionWindowDef.suffix`, `.from`, and `.to` (`:107-109`).
                            - Expression class: `DomainDef.check` (`:53`), `ColumnDef.check` (`:66`), and `SidecarDef.check` (`:133`). `ColumnDef.generated_virtual` (`:68`). `ColumnDef.default` (`:64`), `SidecarDef.default` (`:131`), and `ParamDef.default` (`:161`). `QueryDef.sql_body` (`:178`). Each `CommandDef.set_columns` value (`:220`).
*   **Resolution (2026-12-16):** applied.

### [Issue N-9] [`structural`] - Severity: Nit
*   **Title:** The only sentence-case H3
*   **Affected Scope:** L148. Line numbers are as reviewed.
*   **Loop status:** New in round 3. Moving the H3 out of Alternatives is not adopted; header placement is the settled N-5 of round 2.
*   **Discrepancy Description:** "Declared deviations from the tickets and `0523`" is the only H3 in sentence case. The other H3s are Title Case.
*   **Rationale:** Consistency.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Case only.
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Alternatives Considered, line 148 — Title Case heading (as-reviewed L148–148, `sub`).
            Change: replace:
                        ### Declared deviations from the tickets and `0523`
            with:
                        ### Declared Deviations from the Tickets and `0523`
*   **Resolution (2026-12-16):** applied.

### [Issue N-10] [`structural`] - Severity: Nit
*   **Title:** Task 6 declares the shared fixtures and helper inside test 3, after tests 1 and 2 use them
*   **Affected Scope:** L694–695, L703, L714–769. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** Test 1 says 'through `register_inventory_revision` (test 3). The valid TOML is that fixture'. The fixture and the helper appear later, nested inside test 3. The text itself says 'once at the top of the file'.
*   **Rationale:** Top-to-bottom order.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The fixtures and the helper move ahead of the test list. The fence bodies are unchanged (the structural check compares them).
*   ***Proposed Edit:*** 3 edits.
    *   Location 1: Task 6 Step 1, line 693 — hoist the fixtures and the helper ahead of test 1 (as-reviewed L693–693, `replace`).
            Change: replace with:
                        Declare the shared fixtures and the helper once at the top of the file. Tests 1 and 3 use them:
                        - `INVENTORY_MANIFEST_TOML` and `INVENTORY_MODELS_TOML`:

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

                        - `register_inventory_revision(&env, &author_jwt) -> (Uuid, Uuid)` registers the fixture as `atelier_author` (precedent `crates/conformance/tests/wave4_consumer_apps.rs:409-456, 504-518`). Tests 1 and 3 call it:
                          - `POST /v3/commands/atelier.create_project` with `{"slug":"inventory","title":"Inventory","target_schema":"inventory"}` -> `202`.
                          - `POST /v3/commands/atelier.register_revision` with `{"project_id","version_label":"0.1.0","manifest_toml":INVENTORY_MANIFEST_TOML,"models_toml":INVENTORY_MODELS_TOML}` -> `202` with `forma_ir_sha256`.
                          - `POST /v3/commands/atelier.publish_release` with `{"project_id","revision_id","active_during":"[2020-01-01 00:00:00+00, 9999-01-01 00:00:00+00)","channel":"stable"}` -> `202`. The gateway casts the text to `tstzrange` (`crates/bin/gateway/src/registry.rs:637`). The window cannot expire.

                        Include three `#[tokio::test(flavor = "multi_thread", worker_threads = 4)]` integration tests following the ephemeral PG 19 + `MockIdp` + `GatewayServer::start_with_required_schemas` harness pattern from `wave4_consumer_apps.rs`:
    *   Location 2: Task 6 Step 1, line 695 — point at the hoisted fixtures (as-reviewed L695–695, `sub`).
            Change: replace:
                        through `register_inventory_revision` (test 3). The valid TOML is that fixture.
            with:
                        through `register_inventory_revision`. The valid TOML is `INVENTORY_MANIFEST_TOML` plus `INVENTORY_MODELS_TOML`.
    *   Location 3: Task 6 Step 1, lines 714–769 — remove the fixtures and the helper from inside test 3 (as-reviewed L714–769, `replace`).
            Change: remove lines 714–769.
*   **Resolution (2026-12-16):** applied.

### [Issue N-11] [`structural`] - Severity: Nit
*   **Title:** Task 4 Step 5 title promises an `A7` check that the command does not run
*   **Affected Scope:** L537–539. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** The title reads '`A7`/`A8` conformance checks'. The command runs only `a8_web_surface_has_zero_js_toolchain_artifacts`. Task 1 Step 5 runs the `A7` test.
*   **Rationale:** Title and command disagree.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/conformance/tests/static_dag_and_purity.rs:294, 490`.
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Task 4 Step 5, line 537 — the title names the command that runs (as-reviewed L537–537, `sub`).
            Change: replace:
                        **Step 5: Run tests, clippy, and `A7`/`A8` conformance checks to verify pass**
            with:
                        **Step 5: Run tests, clippy, and the `A8` conformance check to verify pass**
*   **Resolution (2026-12-16):** applied.

### [Issue N-12] [`structural`] - Severity: Nit
*   **Title:** Alternatives table: plan-level rows are indistinguishable and four are missing
*   **Affected Scope:** L134, L141–146. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** The intro promises 'plus the plan-level choices', but every row carries a `qN` label. Four plan-level choices have no row: lexicographic header order, `[c]` on `desk`, the urlencoded-only preview body, and the scope of the occupancy probe.
*   **Rationale:** The Alternatives Rule is met for every `0523` seam and not for the plan's own choices.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The new rows carry a `(plan)` label and a technical rejection reason.
*   ***Proposed Edit:*** 2 edits.
    *   Location 1: Alternatives Considered, line 134 — label the plan-level rows (as-reviewed L134–134, `sub`).
            Change: replace:
                        plus the plan-level choices:
            with:
                        plus the plan-level choices (rows labelled `(plan)`):
    *   Location 2: Alternatives Considered, after line 146 — add four plan-level rows (as-reviewed L146–146, `append`).
            Change: append after:
                        | Command-list order (plan) | Lexicographic headers and `contract_id`-sorted commands | First-seen order follows row order and differs between surfaces. |
                        | `[c]` on `desk` (plan) | One prompt for every schema | A `desk` exemption needs a second dispatch path in the event loop. |
                        | Preview body (plan) | `application/x-www-form-urlencoded` only | A JSON body needs a second `INLINE_JS` branch and a second extractor path. |
                        | Apply scope (plan) | Occupancy probe and role assertions on `apply-atelier` only | A change to `migrate apply --package DIR` has no ticket and no test. |
*   **Resolution (2026-12-16):** applied.

### [Issue N-13] [`codebase-details + implementation-readiness + zoom-out`] - Severity: Nit
*   **Title:** Task 1: the shape of `diagnostics` and the third existing error text are unstated
*   **Affected Scope:** L248. Line numbers are as reviewed.
*   **Loop status:** New in round 3. The re-plumbing part of zoom-out-3-3 is the settled A-24 and is dropped.
*   **Discrepancy Description:** `compile_and_check` returns `Err(FormaPreviewResult)`. The plan gives two diagnostic prefixes. The third existing detail, `Forma IR validation failed: {e}`, is missing. The mismatch text needs the supplied digest, which the structured result does not carry. The plan does not say whether several lint violations yield one entry or several.
*   **Rationale:** The implementer chooses the error texts.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/bin/gateway/src/registry.rs:413-428`. `diagnostics` holds exactly one entry, the `detail` of the `SurfaceError` that `verify_atelier_revision_forma` returns for the same input. The three texts stay byte-identical.
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Task 1 Step 4, line 248 — state the shape and the texts of `diagnostics` (as-reviewed L248–248, `sub`).
            Change: replace:
                        Otherwise it returns `Err(result)` with the structured result.
            with:
                        Otherwise it returns `Err(result)` with the structured result. `diagnostics` holds exactly one entry: the `detail` of the `SurfaceError` that `verify_atelier_revision_forma` returns for the same input. The three detail texts stay byte-identical (`crates/bin/gateway/src/registry.rs:413-428`): `Forma IR validation failed: {e}`, `Forma compile/3VL lint failed: {e}`, and `forma_ir_sha256 mismatch: caller supplied '{supplied}', compiled FormaIR digest is '{computed_sha}'`. The mismatch text needs the supplied digest, so `compile_and_check` formats it from its own `expected_sha256` argument.
*   **Resolution (2026-12-16):** applied.

### [Issue N-14] [`codebase-details + implementation-readiness`] - Severity: Nit
*   **Title:** Argument parser rules and blank required arguments
*   **Affected Scope:** L237, L328. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** The tests require stripping `p_` and `DEFAULT 2`, but the other rules of the Web parser are not restated. The prompt omits a blank key from the payload, and `CreateWorkItemCommand.priority: i16` has no default, so a blank priority returns `400`.
*   **Rationale:** The implementer re-derives rules that exist, and must decide on defaults.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/surfaces/web/src/views.rs:262-274`. `crates/decisions/ledgerdesk/src/generated/mod.rs:53-56`. The prompt does not pre-fill defaults. It shows the gateway `400` as `error` and stays open.
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Task 1 Step 3, line 237 — restate the parser rules (as-reviewed L237–237, `sub`).
            Change: replace:
                        This matches `crates/surfaces/web/src/views.rs:262`.
            with:
                        This matches `crates/surfaces/web/src/views.rs:262`. The other rules of that parser stay. A missing type is `text`. The parser lowercases the type. It matches a `DEFAULT` clause as `" DEFAULT "` or `" default "` with a space on each side (`crates/surfaces/web/src/views.rs:266-274`).
*   **Resolution (2026-12-16):** applied.

### [Issue N-15] [`implementation-readiness`] - Severity: Nit
*   **Title:** Slint Schema Switcher bar has no composition
*   **Affected Scope:** L413–417. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** The step says 'render the Schema Switcher button bar' and does not say whether it holds one button per schema or previous and next, nor how the active schema is marked.
*   **Rationale:** A layout decision left open.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `REG/i-slint-compiler-1.14.1/widgets/fluent/button.slint:11-17`. `Button` declares `checkable` and `checked`. `Button` and `HorizontalBox` are already imported (`crates/surfaces/desktop-slint/ui/app.slint:1`).
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Task 3 Step 3, line 413 — replace with the bar composition (as-reviewed L413–413, `replace`).
            Change: replace with:
                        - Render the Schema Switcher bar as a `HorizontalBox` above the status row when `root.discovered-schemas.length > 1`. It holds one `Button` per schema: `for schema in root.discovered-schemas: Button { text: schema; checkable: true; checked: schema == root.active-schema; enabled: !root.revoked; clicked => { root.select-schema(schema); } }`. Slint 1.14.1 `Button` declares `checkable` and `checked` (`REG/i-slint-compiler-1.14.1/widgets/fluent/button.slint:11-17`).
*   **Resolution (2026-12-16):** applied.

### [Issue N-16] [`implementation-readiness + zoom-out`] - Severity: Nit
*   **Title:** Task 6: `G8` lints `0523` before Step 6 edits it, and the `G5` gate omits the Forma tests
*   **Affected Scope:** L801–841. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** Step 5 runs the STE lint on `0523`. Step 6 then edits `0523`. The GATES.md doc-sync adds `crates/forma` to the owned paths but leaves the `G5` `CHECK` at `cargo test -p pgaaf-bin-dba-ops`, although Task 5 owns hardening tests in `crates/forma`.
*   **Rationale:** The gate lints a stale file and skips owned tests.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `.unlazy/wave5-interactive-atelier/GATES.md:27-30`. Doc-sync becomes Step 5, the gates Step 6, and the handoff Step 7. Every cross-reference is renumbered. The tail replacement also carries the edits of N-7, N-20, B-2, and the `0523` §4.4 bullet of M-1.
*   ***Proposed Edit:*** 6 edits.
    *   Location 1: File Structure, line 95 — renumber the gate step (as-reviewed L95–95, `sub`).
            Change: replace:
                        `G7`–`G8` ← Task 6 Step 5.
            with:
                        `G7`–`G8` ← Task 6 Step 6.
    *   Location 2: File Structure, line 95 — renumber the vocabulary-clause step (as-reviewed L95–95, `sub`).
            Change: replace:
                        and Step 5 (vocabulary clause)
            with:
                        and Step 6 (vocabulary clause)
    *   Location 3: Task 3 Interfaces, line 388 — renumber the doc-sync step (as-reviewed L388–388, `sub`).
            Change: replace:
                        Doc-sync: Task 6 Step 6 updates `0523` §4.2 and ticket `S-1033` to `run-generic-command`.
            with:
                        Doc-sync: Task 6 Step 5 updates `0523` §4.2 and ticket `S-1033` to `run-generic-command`.
    *   Location 4: Task 6 Interfaces, line 688 — renumber the gate step (as-reviewed L688–688, `sub`).
            Change: replace:
                        The task also produces workspace gate verification for `G7`–`G8` (Step 5).
            with:
                        The task also produces workspace gate verification for `G7`–`G8` (Step 6).
    *   Location 5: Task 6 Files, line 683 — renumber the doc-sync step (as-reviewed L683–683, `sub`).
            Change: replace:
                        Modify (doc-sync, Step 6)
            with:
                        Modify (doc-sync, Step 5)
    *   Location 6: Task 6 Steps 5–7, lines 801–841 — replace the tail: doc-sync first, then the gates, then the handoff (as-reviewed L801–841, `replace`).
            Change: replace with:
                        - [ ] **Step 5: Doc-sync the Wave 5 decision documents**

                        Run this step before the gates, because `G8` lints `0523`. Task 6 owns all of it:
                        - Update `0523` §4.2 and ticket `S-1033` from `invoke-generic-command` to `run-generic-command`.
                        - Update `0523` §4.4 and ticket `S-1035` from `<OPERATOR_MTLS_DSN>` to `<OPERATOR_DSN>`. Note that client certificates are optional (declared deviation).
                        - Note in `0513` §2.2 that `EventSource` now takes `?schema=`.
                        - In `0508` §5, extend "Apply packages exclusively through `crates/bin/dba-ops migrate apply`" with "or `migrate apply-atelier` for a verified `Atelier` revision". Add the `--dsn` login profile and its `GRANT CREATE ON DATABASE` prerequisite.
                        - Update `.unlazy/wave5-interactive-atelier/GATES.md`:
                          - Add `crates/forma/src/{linter,package,ir}.rs`, `Cargo.lock`, `.github/workflows/ci.yml`, `GLOSSARY.md`, `docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md`, and `docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md` to the `OWNS` list. `0523` is already listed.
                          - Add `-p pgaaf-forma` to the `G5` `CHECK`, because Task 5 owns the hardening tests there.
                          - Retitle `G1` to "…preview unit tests and the RBAC role predicate pass".
                          - Note on `G6` that the Step 6 run of `wave4_b3zl_vocabulary_isolation_from_core` satisfies its vocabulary clause.
                        - Add three entries to the `## Language` list of `GLOSSARY.md`, in alphabetical order. Each entry is a `**Term**:` line, a definition line, and an `_Avoid_` line, like its neighbours. Use the `_Avoid_` terms of `0523` §2 (`docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:95-97`). Each entry must keep `wave4_b3zl_vocabulary_isolation_from_core` green:
                          - **Atelier Deployment Pull**: `dba-ops migrate apply-atelier`, which reads a verified `Atelier` revision over an RLS-enforced connection and applies its DDL over a separate role. _Avoid_: auto-DDL daemon, RLS bypass migration.
                          - **Forma Preview Seam**: The `SurfaceBackend::preview_forma_revision` method that compiles and 3VL-lints an `Atelier` revision in memory before an author registers it. _Avoid_: browser compiler, direct forma dep.
                          - **Schema Switcher**: The control in the `TUI`, `Desktop-Slint`, and `Web` surfaces that selects which discovered schema the live view shows. _Avoid_: hardcoded tab, app router.

                        - [ ] **Step 6: Run full Wave 5 verification gates (`G7` and `G8`)**

                        Run from the workspace root (`PGaAF/main`). These gates need the PG 19 harness as well, because the first command runs every conformance suite. The `wave4_consumer_apps` target invocation runs only the `B3ZL` vocabulary-isolation test named after it. That run satisfies the vocabulary clause of `G6`. The last line is the workstation-local ASD-STE100 prose-lint gate (`G8`) for 0523.

                        Run:
                        ```sh
                        cargo test -- --test-threads=1 \
                          && cargo clippy --all-targets -- -D warnings \
                          && cargo deny --exclude pgaaf-surface-desktop-slint check \
                          && cargo deny check \
                          && cargo test -p pgaaf-conformance --test wave4_consumer_apps wave4_b3zl_vocabulary_isolation_from_core \
                          && python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md
                        ```
                        Expected: All suites exit `0`, `licenses ok`, `0 violations`.

                        Skip the last line in bare CI where the skill is absent.

                        - [ ] **Step 7: Handoff (Git Write Gate)**

                        Do **not** commit or push automatically. Present changed files, executed verification results, and proposed `git add`/`git commit` commands for explicit operator approval.

                        Tracker closeout is an operator action (`docs/agents/issue-tracker.md` §3). After the handoff, the operator posts a one-sentence decision comment on each of `S-1031`–`S-1036` and closes it.

                        Propose five follow-up tickets for the operator to file:
                          - Delegate `cli`, `mcp`, and `http` arg parsing to `pgaaf-foundation`.
                          - Consolidate the `MockIdp`/`Wave4Env` harness copies.
                          - Deduplicate the `TuiClient`/`DesktopClient` wrappers.
                          - Align `CODING_STANDARDS.md` §1 with the implemented eviction guard, or implement per-event epoch matching.
                          - Correct the crate counts in `README.md`. `README.md:5, 15, 32` say 17 crates, `forbid` in all, and 16 headless members. The workspace has 19 crates, 18 headless members, and two `deny` crate roots (`crates/surfaces/rex/src/lib.rs:1`, `crates/surfaces/desktop-slint/src/lib.rs:5`). The other 17 roots are `forbid`.
*   **Resolution (2026-12-16):** applied.

### [Issue N-17] [`codebase-details + comprehension + design`] - Severity: Nit
*   **Title:** Preview handler runs the form extractor before authentication, and two replies are unspecified
*   **Affected Scope:** L457, L492, L499–501. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** `Form<FormaPreviewRequest>` as an argument extractor buffers up to 256 KiB and answers `400`, `413`, or `415` before authentication. The existing `handle_web_command` defers extraction until after `authenticate_request` and `verify_same_origin`. The plan does not name the reply for a failed upfront `discover` on `/web/events`, nor for a `401` on the preview route. '`desk` counts as explicit' leaves the omitted-value behaviour open.
*   **Rationale:** An unauthenticated request reaches the body parser, and two error paths are decisions.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/surfaces/web/src/router.rs:251-267` (the pattern to copy). `REG/axum-0.8.9/src/extract/rejection.rs:107-112` and `REG/axum-core-0.5.6/src/extract/rejection.rs:12` (the `413` variant to keep).
*   ***Proposed Edit:*** 3 edits.
    *   Location 1: Task 4 Interfaces, line 457 — replace the schema rule (as-reviewed L457–457, `replace`).
            Change: replace with:
                          - `GET /web/events?schema=<schema>` has these rules. An omitted or blank `schema` means `"desk"`. The route applies one rule to the resolved value: a schema absent from `envelope.discovered_schemas()` returns `404 Not Found`. There is no fallback to another schema. A principal who cannot see `desk` must pass `?schema=` explicitly. When the upfront `discover` fails, the route returns `problem_response(&err.problem)`. The route emits `event: board` for `desk` and `event: app` for non-`desk`. It also emits `event: state` and `event: revoked`.
    *   Location 2: Task 4 Step 3, line 492 — name the reply for a failed discovery (as-reviewed L492–492, `sub`).
            Change: replace:
                        (`(auth, surface, major_version, tier)`) upfront for every request.
            with:
                        (`(auth, surface, major_version, tier)`) upfront for every request. A `discover` error returns `problem_response(&err.problem)`.
    *   Location 3: Task 4 Step 3, lines 499–501 — replace with the ordered handler (as-reviewed L499–501, `replace`).
            Change: replace with:
                        - Implement `handle_atelier_preview` with the signature of `handle_web_command`: `State(state): State<WebSurfaceState>, req: Request` (`crates/surfaces/web/src/router.rs:251-267`). The body runs in this order, so that no unauthenticated request reaches the form extractor:
                          1. `authenticate_request`. An error returns `problem_response(&err.problem)`. That is the `401` reply for a missing or bad token.
                          2. `verify_same_origin(&headers)` when `source == AuthSource::SessionCookie`. A failure returns `problem_response(&err.problem)`, the `403` reply.
                          3. `Form::<FormaPreviewRequest>::from_request(req, &state)`. `FormRejection::BytesRejection(BytesRejection::LengthLimitError(_))` keeps the axum `413` response (`REG/axum-core-0.5.6/src/extract/rejection.rs:12`). Every other `FormRejection` becomes `SurfaceError::bad_request`, a `400` (`REG/axum-0.8.9/src/extract/rejection.rs:107-112`). A wrong content type is one of them: its `415` becomes `400`.
*   **Resolution (2026-12-16):** applied.

### [Issue N-18] [`design`] - Severity: Nit
*   **Title:** Two limits that are deliberate but unstated: no undeploy path, no multi-line arguments in TUI or Desktop
*   **Affected Scope:** L67–74, L283, L332, L417. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** No `dba-ops` command drops a schema or retracts a ledger row. The TUI input and the Slint `LineEdit` take one line, so `atelier.register_revision` is impractical on both surfaces. Neither limit is named.
*   **Rationale:** A Non-Goal makes each gap deliberate.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `forma/atelier/models/atelier.toml:234-235` (`manifest_toml` and `models_toml` are `text` parameters).
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Non-Goals, after line 74 — add undeploy and multi-line limits (as-reviewed L74–74, `append`).
            Change: append after:

                        - **No undeploy path:** Wave 5 adds no `dba-ops` command that drops a schema or retracts a `runtime.schema_migrations` row. Removing a deployed schema is an operator-run SQL task.
                        - **No multi-line command arguments in `TUI` or `Desktop-Slint`:** the prompt input and the Slint `LineEdit` take one line. An argument that holds a TOML document is a Web-only path (`manifest_toml` of `atelier.register_revision`, `forma/atelier/models/atelier.toml:234`).
*   **Resolution (2026-12-16):** applied.

### [Issue N-19] [`design`] - Severity: Nit
*   **Title:** The SSE test asserts the first delta
*   **Affected Scope:** L708. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** The test opens the stream after the `desk` smoke created a work item. It then requires the first `SseMessage::Delta` to match `atelier`. A late `desk` delta from the smoke fails the test for no defect.
*   **Rationale:** A fragile assertion in the live gate.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The test loops under the 10 s timeout, checks the predicate on every delta, and passes on the first `atelier.*` delta.
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Task 6 Step 1, line 708 — replace the first-delta assertion (as-reviewed L708–708, `replace`).
            Change: replace with:
                           - Open `TuiClient::subscribe_events("all", tx)` for the same JWT. Run `atelier.create_project` with that JWT. Read `rx` in a loop under `tokio::time::timeout` of 10 s. For each `SseMessage::Delta`, assert `sse_refresh_decision(&payload, "atelier") == Refresh` when a `contract_id` starts with `atelier.`, and `Skip` for any other payload. The test passes when one `atelier.*` delta arrives within 10 s. An earlier delta from another schema, such as the `desk` work item of the smoke, is legal.
*   **Resolution (2026-12-16):** applied.

### [Issue N-20] [`zoom-out`] - Severity: Nit
*   **Title:** The plan contradicts itself on Linear writes
*   **Affected Scope:** L14, L158, L822, L836. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** L158 says 'Linear writes are operator-gated'. L14 moves six tickets, L822 posts comments and closes them, and L836 files five tickets. The tracker profile gates git only. Moving all six tickets to `In Progress` before Task 1 also pre-dates work on Tasks 2–6.
*   **Rationale:** The executor cannot tell whether it writes to the tracker.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `docs/agents/issue-tracker.md:30-35`. The tracker profile gates git only (rule 4). The router makes task state a tracker concern and the operator owns every tracker write. Each Linear action is now an operator action: a per-task move, the closeout after handoff, and the follow-up tickets as proposals.
*   ***Proposed Edit:*** 2 edits.
    *   Location 1: Preamble, line 14 — replace (as-reviewed L14–14, `replace`).
            Change: replace with:
                        > **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Linear is operator-only. The executor of this plan makes no Linear write. Before each task, the operator moves its ticket to `In Progress` (`docs/agents/issue-tracker.md` §3). Do not run `git add`, `git commit`, or `git push` between tasks without explicit operator authorization, even when the sub-skill proposes commits.
    *   Location 2: Declared deviations, line 158 — align with the preamble (as-reviewed L158–158, `sub`).
            Change: replace:
                        Linear writes are operator-gated.
            with:
                        Linear is operator-only (preamble).
*   **Resolution (2026-12-16):** applied.

### [Issue N-21] [`codebase-details`] - Severity: Nit
*   **Title:** The `A4` negative uses `POST` on a GET-only route
*   **Affected Scope:** L781. Line numbers are as reviewed.
*   **Loop status:** New in round 3.
*   **Discrepancy Description:** `POST /v3/queries/inventory.list_items` would yield `405`. The route accepts `GET` only.
*   **Rationale:** The asserted `404` needs the right verb.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Read: `crates/surfaces/http/src/router.rs:73`.
*   ***Proposed Edit:*** 1 edit.
    *   Location 1: Task 6 Step 1, line 781 — the route is GET-only (as-reviewed L781–781, `sub`).
            Change: replace:
                        `POST /v3/queries/inventory.list_items` -> `404 Not Found`.
            with:
                        `GET /v3/queries/inventory.list_items` -> `404 Not Found`. The route accepts `GET` only (`crates/surfaces/http/src/router.rs:73`).
*   **Resolution (2026-12-16):** applied.

### [Issue N-22] [`design + implementation-readiness + structural + zoom-out`] - Severity: Nit
*   **Title:** `migrate apply --package DIR` changes without a declaration, and L660 says it does not
*   **Affected Scope:** L563, L639–645, L660. Line numbers are as reviewed.
*   **Loop status:** New in round 3. It sits at the scope of the round-2 fixes M-18 and M-19.
*   **Discrepancy Description:** L645 gives `migrate apply --package DIR` a new behaviour: a re-run of a recorded `package_sha256` exits `0` with `(already applied)`, and a different digest is refused. The change is in no table and no deviation list. No test runs that command. L660 then says, unqualified, that the command "keeps its current behaviour". The helper takes `dsn: &str` and connects itself, although step 7 already holds a client, and the probe's connection is unnamed. The helper's success text is unstated. The citation "inferred from `main.rs:26, 73`" does not support "no conformance test runs `migrate apply"`.
*   **Rationale:** A behaviour change to an untested operator command hides inside a step and contradicts the next step.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Adopted the narrower scope that three reviewers point at and that round 2 already chose for the role assertions ("for `apply-atelier` only"). The probe and the assertions belong to `apply-atelier`. `--package DIR` keeps its behaviour in full. The Alternatives table gains an *Apply scope* row. The helper takes the connected client, both commands print its success text, and the citation names the real evidence. Verified by grep: `crates/conformance/tests/*.rs` hold no reference to `dba-ops` and no `migrate apply` invocation. They do mention `runtime.schema_migrations` and `04_migrations`, so the first wording of this fix ("no `migrate` reference") was too broad and was corrected before install.
*   ***Proposed Edit:*** 2 edits.
    *   Location 1: Task 5 Interfaces, line 563 — replace the helper signature and add its success text (as-reviewed L563–563, `replace`).
            Change: replace with:
                          - Shared `async fn apply_compiled_sql_units(client: &Client, schema: &str, package_sha256: &str, forma_ir_version: &str, core_sql_units: &[(String, String)]) -> Result<String, String>`. It runs `BEGIN;`, the units, Apply Gate 1, Apply Gate 2, the insert, and `COMMIT;` on the caller's connected `tokio_postgres::Client`. It returns `dba-ops migrate apply ok: schema={schema} sha256={package_sha256} contracts={meta_cnt}`, the success text of today (`crates/bin/dba-ops/src/main.rs:199-202`). `forma_ir_version` is `FormaManifest.forma_ir_version`. "Core" units are every unit outside `04_migrations/`.
    *   Location 2: Task 5 Step 3, lines 639–645 — replace the helper, the probe placement, and the scope note (as-reviewed L639–645, `replace`).
            Change: replace with:
                        - Factor the transactional PG 19 apply out of `cmd_migrate_apply` into `apply_compiled_sql_units`. The factored code covers Apply Gate 1 (`runtime.v_contract_realization` under `SET LOCAL ROLE pgaaf_migration_owner`), Apply Gate 2 (`plpgsql_check_function`), and the `runtime.schema_migrations` insert. `cmd_migrate_apply` calls the helper with its connected client. Its behaviour does not change: no probe and no role assertions.
                        - `cmd_migrate_apply_atelier` runs the occupancy probe on its `--dsn` client, before `BEGIN;` and outside the DDL transaction. It calls `pgaaf_strata::verify_schema_hash(client, &schema, &package_sha256)` (`crates/strata/src/lib.rs:285-317`). `dba-ops` already depends on `pgaaf-strata`. Map its result with the pure `occupancy_outcome(result, schema_exists)`:
                            - `Ok(())` short-circuits to `Ok(format!("dba-ops migrate apply ok: schema={schema} sha256={package_sha256} (already applied)"))` without executing any unit. `crates/forma` emits `CREATE DOMAIN` and entity `CREATE TABLE` without `IF NOT EXISTS`.
                            - `Err(SchemaHashError::HashMismatch { actual, .. })` fails closed with `Err(format!("schema '{schema}' is already deployed with package_sha256 {actual}; in-place upgrades are deferred to M8.1"))`.
                            - `Err(SchemaHashError::MissingMigration { .. })` proceeds only when `schema_exists` is `false`. `schema_exists` comes from `SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname = $1)` on the same client. Otherwise the run fails closed with `Err(format!("schema '{schema}' exists without a runtime.schema_migrations row"))`. `CREATE SCHEMA IF NOT EXISTS` would otherwise adopt it.
                            - `Err(SchemaHashError::QueryFailed(e))` fails closed with `e`.
                        - `migrate apply --package DIR` keeps its current behaviour in full. A re-run of an already-recorded `package_sha256` fails on duplicate DDL, as today. No conformance test runs that command: `crates/conformance/tests/*.rs` hold no reference to `dba-ops` and no `migrate apply` invocation.
*   **Resolution (2026-12-16):** applied.

### [Issue N-23] [`implementation-readiness`] - Severity: Nit
*   **Title:** CONTEST: `docs/05-architecture/0598-index.md` already lists the Wave 5 terms
*   **Affected Scope:** Task 6 doc-sync list. Line numbers are as reviewed.
*   **Loop status:** New in round 3. Contested on evidence.
*   **Discrepancy Description:** The reviewer states that `docs/05-architecture/0598-index.md` gets no entry for the three new terms.
*   **Rationale:** The premise is false on disk.
*   ***AI Suggestion:*** CONTEST
*   ***Justification:*** Read: `docs/05-architecture/0598-index.md:65` (the `0523` topic row), `:70` (Atelier Deployment Pull), `:84` (Forma Preview Seam), `:99` (Schema Switcher). `docs/05-architecture/0501-contents.md:49` lists `0523`. Both files carry uncommitted edits by the document author and are not this plan's to touch. No edit.
*   ***Proposed Edit:*** none.
*   **Resolution (2026-12-16):** contested on evidence. No edit.

### [Issue N-24] [`codebase-details`] - Severity: Nit
*   **Title:** CONTEST: an inline dialect temporary compiles
*   **Affected Scope:** L623. Line numbers are as reviewed.
*   **Loop status:** New in round 3. Contested on measurement.
*   **Discrepancy Description:** The reviewer states that `Parser::new(&PostgreSqlDialect {}).try_with_sql(sql)` with an inline temporary fails E0716 and needs a bound `dialect` local.
*   **Rationale:** The claim was inferred from the type signature and not compiled.
*   ***AI Suggestion:*** CONTEST
*   ***Justification:*** Measured: a scratch crate with `sqlparser = "=0.53.0"`, edition 2024 like `crates/forma`, rustc 1.100.1. The plan's exact form (`Parser::new(&PostgreSqlDialect {}).try_with_sql(sql).map_err(|e| e.to_string())?`) compiles. So do the `.unwrap()` and explicit `match` forms. A control (`let s: &str = String::from("abc").as_str();`) fails E0716. `&PostgreSqlDialect {}` is a promotable constant expression. Evidence: `.unlazy/wave5-plan-r3/evidence/spg-e0716-v_q-build.txt` and `spg-e0716-control-build.txt`. No edit.
*   ***Proposed Edit:*** none.
*   **Resolution (2026-12-16):** contested on evidence. No edit.

---

## Elephant verification log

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


---

## Resolution notes

**1. What was applied**

| Severity | Issues | `PROPOSE FIX` | `CONTEST` | Edits |
| --- | --- | --- | --- | --- |
| Blocker | 2 | 2 | 0 | 5 |
| Major | 7 | 7 | 0 | 29 |
| Nit | 24 | 22 | 2 | 61 |
| Total | 33 | 31 | 2 | 95 |

`N-7` has no edit of its own. Its text rides inside the Task 6 tail replacement counted under `N-16`.

The applied text is the proposal. The report renders every proposed edit from the same patch modules that produce the file, so no issue has a deviation between proposal and application. Before installation the candidate passed: STE lint at 0 violations (12,112 words), the structure check (fences, links, headings, tasks, step sequences, table rows, JavaScript budget), and a citation pass over the 66 distinct citations on the changed lines.

**2. Not adopted, recorded with the issue that absorbed the finding**

| Proposal | Issue | Why |
| --- | --- | --- |
| One form with two submit buttons for preview and registration | M-4 | The two-form layout follows `0513` §6. Only the false sentence was removed. |
| Reusing the `ProblemDetails` type as the error, and a rewrite of the four other existing `contains("409")` sites of the TUI client | M-5 | The plan defines `HttpError { status, title, detail }`, and callers match on `status`. The four older sites sit outside the Wave 5 tickets. |
| `TuiState.generic_view` with a branch inside `render` | M-6 | The plan extracts `render_command_prompt`, and both render functions call it. `run_interactive` keeps the view as a local. |
| A stderr warning for sidecar revisions | M-7 | Adopted the design reviewer's refusal. The ledger would be false otherwise. |
| Moving the "Declared deviations" H3 out of Alternatives | N-9 | Header placement is the settled round-2 N-5. Case only. |
| The `pg_type` scanner replaced by a parser alone | N-1 | A charset whitelist stays in front of the parse. It closes the literal-escape route. |
| The test-harness move, the wrapper deduplication, the rationale merge | settled | Round-2 N-5, A-24, A-25, A-26. See the loop decision. |

**3. Contested on evidence**

| Issue | Claim | Evidence |
| --- | --- | --- |
| N-23 | `docs/05-architecture/0598-index.md` gets no entry for the three new terms | The entries exist at `docs/05-architecture/0598-index.md:65`, `:70`, `:84`, `:99`. `docs/05-architecture/0501-contents.md:49` lists `0523`. |
| N-24 | `Parser::new(&PostgreSqlDialect {}).try_with_sql(…)` fails E0716 | The exact form compiles. A control fails E0716. `evidence/spg-e0716-*.txt`. |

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


## Traceability Matrix (86 / 86 raw findings mapped)

| Raw id | Raw severity | Issue | Issue severity | Note |
| --- | --- | --- | --- | --- |
| comprehension-3-1 | Major | M-2 | Major | unbound operator-binding inputs |
| comprehension-3-2 | Major | M-3 | Major | no hook for `generated_virtual` and `set_columns` |
| comprehension-3-3 | Major | M-4 | Major | fetch-path handoff |
| comprehension-3-4 | Nit | N-8 | Nit | unlinked references |
| comprehension-3-5 | Nit | N-8 | Nit | `reverted-Beta4` undefined |
| comprehension-3-6 | Nit | N-8 | Nit | policy epoch never defined |
| comprehension-3-7 | Nit | M-7 | Major | "Wave 5 packages declare no sidecars" is vague |
| comprehension-3-8 | Nit | B-1 | Blocker | `PGAAF_OPERATOR_PASSWORD` origin; fixed inside the role bootstrap |
| comprehension-3-9 | Nit | N-17 | Nit | "`desk` counts as explicit" |
| comprehension-3-10 | Nit | N-8 | Nit | IR field names descriptive, not located |
| implementation-readiness-3-1 | Blocker | B-1 | Blocker | the `--dsn` role cannot create the schema |
| implementation-readiness-3-2 | Major | M-5 | Major | `refresh_active_schema` does not fit the sharing model |
| implementation-readiness-3-3 | Major | M-6 | Major | prompt panel height |
| implementation-readiness-3-4 | Major | B-2 | Blocker | "One `deny`" is wrong |
| implementation-readiness-3-5 | Nit | N-22 | Nit | helper and probe placement |
| implementation-readiness-3-6 | Nit | N-13 | Nit | Task 1 diagnostics |
| implementation-readiness-3-7 | Nit | N-14 | Nit | `parse_operation_args` rules |
| implementation-readiness-3-8 | Nit | M-6 | Major | TUI runtime details |
| implementation-readiness-3-9 | Nit | N-15 | Nit | Slint Schema Switcher bar |
| implementation-readiness-3-10 | Nit | M-1 | Major | undeclared deviation |
| implementation-readiness-3-11 | Nit | N-16 | Nit | gate order |
| implementation-readiness-3-12 | Nit | N-3 | Nit | citation precision at L166 |
| implementation-readiness-3-13 | Nit | N-2 | Nit | residual-risk row |
| implementation-readiness-3-14 | Nit | M-7 | Major | sidecars: warn or refuse |
| implementation-readiness-3-15 | Nit | N-23 | Nit | index entry for the new terms; contested |
| codebase-details-3-1 | Blocker | B-1 | Blocker | no `CREATE` on the database |
| codebase-details-3-2 | Major | M-5 | Major | Desktop error rule needs a status |
| codebase-details-3-3 | Major | M-2 | Major | L711 misstates `SYSTEM_USER` |
| codebase-details-3-4 | Major | B-2 | Blocker | L841: one `deny` is false |
| codebase-details-3-5 | Nit | N-3 | Nit | L166: line 1807 is a `04_migrations` unit |
| codebase-details-3-6 | Nit | N-24 | Nit | inline dialect temporary; contested |
| codebase-details-3-7 | Nit | N-21 | Nit | `POST` on a GET-only route |
| codebase-details-3-8 | Nit | N-13 | Nit | L248 diagnostics text |
| codebase-details-3-9 | Nit | M-1 | Major | L44 mTLS deviation undeclared |
| codebase-details-3-10 | Nit | M-5 | Major | L423 `default_list_query` |
| codebase-details-3-11 | Nit | N-14 | Nit | blank priority returns `400` |
| codebase-details-3-12 | Nit | M-6 | Major | test 7 render path |
| codebase-details-3-13 | Nit | N-17 | Nit | two unspecified responses |
| style-3-1 | Blocker | B-2 | Blocker | L841 "one `deny`" |
| style-3-2 | Major | M-6 | Major | key rules contradict each other |
| style-3-3 | Major | M-5 | Major | error rule without a detection mechanism |
| style-3-4 | Nit | N-3 | Nit | hedges on true claims |
| style-3-5 | Nit | N-3 | Nit | L645 "inferred from"; a bare file name |
| style-3-6 | Nit | N-3 | Nit | L166 collide set |
| style-3-7 | Nit | N-5 | Nit | L63 any matched delta |
| style-3-8 | Nit | N-4 | Nit | daemon rule at L121 and L37 |
| style-3-9 | Nit | N-4 | Nit | L99 "every task preserves all eight" |
| style-3-10 | Nit | N-4 | Nit | L46 workstation observation |
| style-3-11 | Nit | — (settled, dropped) | — | rationale repeated; settled as round-2 N-5 |
| style-3-12 | Nit | M-4 | Major | "Handoff to commit" |
| style-3-13 | Nit | M-1 | Major | undeclared deviation |
| style-3-14 | Nit | N-7 | Nit | GLOSSARY `_Avoid_` lists |
| style-3-15 | Nit | M-2 | Major | L122 split the bullet |
| style-3-16 | Nit | N-6 | Nit | word-level precision |
| zoom-out-3-1 | Blocker | B-1 | Blocker | missing `CREATE` on the database |
| zoom-out-3-2 | Major | M-5 | Major | Desktop status detection |
| zoom-out-3-3 | Nit | N-13 | Nit | multi-violation `diagnostics` (part); re-plumbing settled as A-24 |
| zoom-out-3-4 | Nit | — (settled, dropped) | — | duplicated wrappers; settled as round-2 N-5 |
| zoom-out-3-5 | Nit | M-4 | Major | handoff unimplementable on the `fetch` path |
| zoom-out-3-6 | Nit | N-1 | Nit | `is_bare_pg_type` beside an existing parser |
| zoom-out-3-7 | Nit | N-22 | Nit | probe scope and helper shape (part); `G5` check in N-16 |
| zoom-out-3-8 | Nit | — (settled, dropped) | — | third copy of the harness; settled as A-25 |
| zoom-out-3-9 | Nit | M-6 | Major | `r` contradiction (part); altitude settled as A-26 |
| zoom-out-3-10 | Nit | N-20 | Nit | Linear writes |
| zoom-out-3-11 | Nit | M-1 | Major | deviations list incomplete; `--package DIR` in N-22 |
| structural-3-1 | Blocker | B-2 | Blocker | false statement inherited by a ticket |
| structural-3-2 | Major | M-1 | Major | incomplete deviation list |
| structural-3-3 | Nit | — (settled, dropped) | — | header split and heading-less blocks; settled as round-2 N-5 |
| structural-3-4 | Nit | N-9 | Nit | sentence-case H3 (nesting not adopted: round-2 N-5) |
| structural-3-5 | Nit | N-10 | Nit | fixtures declared inside test 3 |
| structural-3-6 | Nit | N-22 | Nit | `--package DIR` behaviour change undeclared |
| structural-3-7 | Nit | N-11 | Nit | Step 5 title promises `A7` |
| structural-3-8 | Nit | N-12 | Nit | plan-level Alternatives rows |
| structural-3-9 | Nit | N-3 | Nit | three loosely worded citations |
| design-3-1 | Major | M-7 | Major | sidecar revisions recorded as applied |
| design-3-2 | Major | M-6 | Major | no rendering path on non-`desk` schemas |
| design-3-3 | Nit | N-1 | Nit | type check admits constraints (CTE part in N-2) |
| design-3-4 | Nit | N-3 | Nit | L166 citations |
| design-3-5 | Nit | N-22 | Nit | L645 and L660 contradict |
| design-3-6 | Nit | M-5 | Major | Desktop status detection |
| design-3-7 | Nit | N-17 | Nit | preview handler ordering |
| design-3-8 | Nit | M-1 | Major | undeclared naming deviation |
| design-3-9 | Nit | M-6 | Major | contradictory key rule |
| design-3-10 | Nit | N-18 | Nit | multi-line TOML |
| design-3-11 | Nit | N-19 | Nit | fragile assertion |
| design-3-12 | Nit | N-18 | Nit | no undeploy path |
| zoom-out-3-7 (part) | Nit | N-16 | Nit | the `G5` check half of the same finding |
| design-3-3 (part) | Nit | N-2 | Nit | the data-modifying CTE half of the same finding |

