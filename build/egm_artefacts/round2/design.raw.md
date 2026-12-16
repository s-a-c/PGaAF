Reviewer: design

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (lines 1–727; the caller said 726, the file has one trailing line). I read the whole target, the standard, the persona, all context files, and the cited code. I executed nothing; every behaviour claim about `sqlparser` comes from reading the vendored source of the locked version.

**Standard check.** Problem Statement, Goals/Non-Goals, and Architecture are present and accurate against the code. The Alternatives table (lines 113–126) has no row for the author-DDL safety design (finding 3). The Risks table (lines 128–138) misses findings 1–3 and 15.

## Blockers

**1. 🔴 Blocker — Task 5 hardening passes the plan's own hostile `sql_body`.**
- **Scope:** lines 106–109, 146, 532–533, 546–549, 609–612.
- **Finding:** The two new checks are "exactly one `Statement::Query`" for `sql_body` and "exactly one statement" for expressions. sqlparser 0.53.0 stops parsing silently when it sees `END` after a statement and discards the rest. The plan's hostile body `SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() … BEGIN ATOMIC SELECT 1` therefore parses as `Ok([Query])` and passes both checks.
- **Impact:** The generator wraps the body as `BEGIN ATOMIC … END;`, so the emitted text is a valid script. It closes `BEGIN ATOMIC` early and runs the injected `ALTER TABLE … DISABLE ROW LEVEL SECURITY` as `pgaaf_migration_owner`. Gates 1 and 2 count contracts and run `plpgsql_check` only, so the transaction commits.
- **Test consequences:** Lines 532 and 612 cannot produce "exactly one SQL statement". Line 533 produces a parse-error message instead (`Expected: end of statement, found: )`). Task 6 lines 611–612 get `202` and `valid == true`.
- **Recommendation:** Replace the statement count with tokenizer-level rejection in every raw SQL field: any `;`, `END` keyword token, `$$`, `--`, `/*`, or unbalanced parenthesis outside string literals. Assert full consumption with `Parser::try_with_sql`, `parse_statements`, then `peek_token()` == EOF.
- **Evidence:** `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sqlparser-0.53.0/src/parser/mod.rs:423-426` (the `END` break) and `:431-433` (the error for other trailing tokens); `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:477-481`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/dba-ops/src/main.rs:116-174`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.lock:6170-6171`.

**2. 🔴 Blocker — "reject every raw-field breakout" (line 106) is false: five splice points are outside the three checks.**
- **Scope:** lines 106–109, 546–549.
- **Finding:** Author-controlled fields reach generated DDL unvalidated:
  - **Column `domain` reference:** used verbatim as the type. `validate()` checks only that one of `type`/`domain` is present. The regex cannot be applied to it because the fixtures legitimately use `desk.work_title` and `atelier.project_slug`.
  - **Ledger `partitions[].suffix/from/to`:** spliced inside single-quoted literals with no escaping. `validate()` checks only `table_name` and non-emptiness.
  - **Query `params[].name` and `returns[].name`:** never passed to `validate_ident`. They land in `CREATE FUNCTION … (p_&lt;name&gt; &lt;type&gt; DEFAULT …) RETURNS TABLE (&lt;name&gt; &lt;type&gt;)` under `pgaaf_migration_owner`.
  - **`CommandDef.outbox_intent_type`:** never validated. It is raw in three command kinds and only `'`-doubled in the other three, which does not neutralize `$$`.
  - **`set_columns` expressions:** they sit inside `$$`-quoted bodies. A `$$` literal is one statement to sqlparser, so it passes the single-statement lint and terminates the function body.
- **Impact:** Each one gives an `atelier_author` principal DDL as `pgaaf_migration_owner` (owner of every table, including `runtime.principal_bindings`) or as `pgaaf_kernel_exec`.
- **Recommendation:** Validate `domain` against `ir.domains` or a strict `[schema.]ident` grammar. Run `validate_ident` on every param and return name. Give `outbox_intent_type` a strict token grammar. Escape and validate `suffix`, `from`, `to`. Reject `$tag$` in every field spliced inside `$$`. Add a table-driven negative test per splice point.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/ir.rs:62`, `:74-83`, `:106-110`, `:216`, `:433`, `:505-513`, `:516-524`, `:526-566`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:171-183`, `:344-351`, `:364`, `:388`, `:460-474`, `:620`, `:804`, `:949`, `:1102-1106`, `:1142`, `:1309-1313`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/package.rs:90-97`.

## Major

**3. 🟡 Major — The author-DDL trust model has no alternatives analysis, no defence in depth, and an untested privilege profile.**
- **Scope:** lines 104, 113–126, 137, 566, 676–682.
- **Finding:** The Alternatives table evaluates only transport and the occupancy probe. It never compares denylist validation, PostgreSQL-side validation, a post-DDL catalog fence, or deferring `apply-atelier` to M8.1.
- **Superuser `--dsn`:** Line 104 allows it. The generated units interleave `SET LOCAL ROLE` and `RESET ROLE`, so an injected `RESET ROLE;` runs as the session user. With a superuser DSN the blast radius is the cluster.
- **Untested profile:** The "member of both roles" profile is never exercised; Task 6's positive apply uses the harness superuser DSN only.
- **No fence:** Nothing asserts catalog state after the units run.
- **No dry-run:** The operator's only control is choosing `--project` and `--channel`.
- **Recommendation:** Add the alternatives row. Reject superuser and `rolbypassrls` on `--dsn` for `apply-atelier`, as is done for `--atelier-dsn`. Before `COMMIT`, diff `pg_class` (owner, RLS flags, ACL), `pg_proc`, `pg_policy`, and `pg_auth_members` against a pre-apply snapshot. Allow changes only inside the target schema and the expected `runtime.*` and `migration_staging.*` objects, and roll back on anything else. Run the Task 6 positive apply through a least-privilege login role. Add `--print-sql` or `--dry-run`.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:83`, `:96-107`, `:364-455`.

**4. 🟡 Major — Changing `lint_sql` breaks `forma lint-sql` and a public API, and contradicts the Non-Goal.**
- **Scope:** lines 56, 547.
- **Finding:** Line 547 makes `lint_sql` fail whenever `stmts.len() != 1`. `lint_sql` is public and re-exported, and `forma lint-sql &lt;file.sql&gt;` lints whole multi-statement files, which 0516 ratified. Line 56 claims "zero new public APIs… no signature or digest change", but this is a behaviour change.
- **Recommendation:** Put the single-statement rule in a new private function called from `compile_ir`. Leave `lint_sql` tolerant of multiple statements and add a regression test.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/lib.rs:13`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/bin/forma.rs:19`, `:98-113`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0516-m2-forma-implementation-decisions.md:93`.

**5. 🟡 Major — The hard-coded release window expires on 2027-01-01 and turns gate G6 red.**
- **Scope:** lines 568, 620, 675.
- **Finding:** The fixture publishes `active_during` as `[2026-01-01, 2027-01-01)`, and dba-ops filters on `active_during @> clock_timestamp()`. Today is 2026-12-15. From 2027-01-01 the `--channel stable` run fails with "no active release window", so `wave5_dba_ops_apply_atelier_…`, G6, and the CI step fail. Wave 4 used fixed windows only for overlap tests.
- **Recommendation:** Build the window from the clock at publish time (for example `[now − 1 h, now + 365 d)`), or run the positive apply with `--revision`.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/conformance/tests/wave4_consumer_apps.rs:504-537`.

**6. 🟡 Major — `parse_operation_args` splits on every comma, yet the plan declares `numeric(12,2)` a legal type.**
- **Scope:** lines 168, 184, 203, 283–288, 537, 549.
- **Finding:** `discover_surface` returns `pg_get_function_identity_arguments`, such as `p_price numeric(12,2)`. The parser being hoisted splits on each comma and yields phantom arguments (`p_price numeric(12`, `2)`). The result is bogus TUI prompts and coercions, bogus Web dialog inputs, and a gateway `400`. This already affects the Web surface; Wave 5 builds the typed TUI prompt on it.
- **Recommendation:** Split on top-level commas only (depth-aware for parentheses and quotes) and unit-test `numeric(12,2)` and `character varying (160)`.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/views.rs:255`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/sql/kernel/02_runtime_schema.sql:377`.

## Nits

**7. 🟢 Nit — Occupancy probe reads only the ledger and is not concurrency-safe (lines 103, 552–556).**
- A pre-existing schema with no ledger row and no reserved name passes as greenfield. `CREATE SCHEMA IF NOT EXISTS` then adopts it.
- Two concurrent applies both see "no row".
- **Recommendation:** Also check `pg_namespace`. Take an advisory transaction lock and re-probe inside the transaction.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:83`.

**8. 🟢 Nit — Line 94's "stream accepts events only at `event.policy_epoch == auth.policy_epoch`" is unbacked.**
- `EventNotification` has no `policy_epoch` field. The cited lines implement eviction on `epoch > auth_epoch`.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:242-250`, `:469-471`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/backend.rs:298`.

**9. 🟢 Nit — Line 25 says `primitive` is "`command` or `query``.**
- `runtime.primitive_kind` also has `event` and `policy`. A schema can appear in `discovered_schemas()` with no query, so the empty view at line 302 is normal, not an error.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/sql/kernel/02_runtime_schema.sql:260`.

**10. 🟢 Nit — Line 445's "as `router.rs:335-339` does today" is wrong.**
- The existing text is `Invalid integer for '{key}'` (type-specific), not `invalid value for '{key}': {msg}`. No current test asserts either text.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:332-375`.

**11. 🟢 Nit — Existing tests the signature changes force are not listed (lines 277–282).**
- `GenericAppView::from_json_array` gains an `envelope` parameter, which breaks an existing test call.
- `TuiState::new` must initialise the new `envelope` field.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/lib.rs:209`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/ui.rs:160`.

**12. 🟢 Nit — Git gate and tracker ordering (lines 14, 111, 712–716).**
- Line 14 mandates `superpowers:subagent-driven-development`. The plan should state at the top that per-task commits are suppressed without operator authorization; today the gate sits at line 111 and in the last task.
- "Move `S-1031`–`S-1036` to `In Progress` before work starts" is placed in Task 6, which runs last.

**13. 🟢 Nit — Ticket scope and `OWNS` drift (lines 75–76, 719–725).**
- Task 5 owns `crates/forma/**` and `Cargo.lock`, beyond S-1035's `crates/bin/dba-ops/**`. Task 6 owns `ci.yml`, beyond S-1036's single test file.
- The `OWNS` additions omit `GLOSSARY.md` and `0513`, both edited by the plan.
- Declare the deviations and update S-1035 and S-1036 as is done for S-1033.

**14. 🟢 Nit — S-1031 asks for gateway unit tests of the `403`.**
- The plan unit-tests only `roles_allow` and defers the `403` to live G6. It is explained at line 220, but belongs in a deviations list.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:21`.

**15. 🟢 Nit — No Risks row for compiler-version skew (lines 26, 137, 560).**
- `package_sha256` hashes `COMPILER_VERSION` plus the IR, not the emitted SQL. The version is the workspace `0.1.0`.
- A gateway/dba-ops skew makes every stored revision undeployable. Two compiler builds with one version can emit different SQL under one digest.
- **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/ir.rs:9`, `:594-601`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.toml:46`.

**16. 🟢 Nit — Preview ceiling (lines 92, 133, 417).**
- The endpoint is reachable by `atelier_viewer` with no per-principal limit. A bounded `Semaphore` around `spawn_blocking` would cap it.
- The 256 KiB cap is below the default body limit on `/v3/commands`, so larger revisions can be registered but not previewed.
- Deep nesting is already bounded by sqlparser (depth 50) and `toml_edit` (`check_recursion`).
- **Evidence:** `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sqlparser-0.53.0/src/parser/mod.rs:187`; `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/toml_edit-0.22.27/src/parser/mod.rs:128`.

**17. 🟢 Nit — Task 6 negative SSE assertions need a stated quiet window (line 607).**
- "No frame arrives before the `atelier` command" needs a bounded wait; otherwise it is flaky or vacuous.
- Line 617's `SYSTEM_USER` format claim is `(unverified)`. The test is safe because it seeds whatever value is queried.

## Checked and consistent with the code
- **Citations:** `backend.rs:221`, `registry.rs:637`, `ir.rs:246-248`, `01_roles_and_extensions.sql:18`, `02_runtime_schema.sql:67-68`, `generated/mod.rs:6`, `tier1_axioms.rs:386-400`, `wave4_consumer_apps.rs:218-232`, and `conformance/src/lib.rs:16-23`.
- **A7/A8 tests:** both test names exist, and the workspace is 18 default members plus `desktop-slint`.
- **Vocabulary test:** it scans exactly the paths and terms that line 93 lists.
- **Gate mapping:** `G1`–`G8` map to task steps as line 78 states.
- **Deviations:** `run-generic-command` (line 346) and the `b3zl` half of 0523 §4.5 (line 687) are declared.
- **RBAC proxy:** `atelier.list_projects` carries `['atelier_viewer','atelier_author']`.
- **Other:** Slint `ComboBox` resets `current-index` to 0; no locked dependency enables `serde_json/preserve_order`; the git write gate is stated (lines 111, 714).

Reviewer status: completed
