Reviewer: style

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (L1–726 read in full; L727 is blank). "L" below means a line of this file. No cargo command was run; every code statement comes from reading source.

## Blocker

1. 🔴 Blocker — **Scope:** L532, L533 (Task 5 Step 1, test 4) and L612 (Task 6 test 1).
   **Rationale:** The plan asserts a `ParseError` containing "exactly one SQL statement" for three inputs. Two of them cannot reach the `Ok(stmts)` branch that Step 3 (L547) changes, so the assertion fails under the plan's own implementation. Derived by reading, not executed.
   **Evidence:** `lint_check_expr` wraps the input as `SELECT {expr_sql}` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/linter.rs:70-73`). On a parse error the linter emits only "sqlparser failed to parse SQL: {err}" (`linter.rs:99-115`).
   - L533 becomes `SELECT true); ALTER TABLE …`, which fails at `)`.
   - L532 ends in `CREATE FUNCTION … LANGUAGE sql BEGIN ATOMIC SELECT 1`. sqlparser 0.53.0 (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.lock:6170-6171`) has the `ATOMIC` keyword only (`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sqlparser-0.53.0/src/keywords.rs:109`) and no `BEGIN ATOMIC` grammar in `parse_create_function` (`sqlparser-0.53.0/src/parser/mod.rs:4168`).
   **Note:** The hostile body is still rejected, because any violation fails `compile_ir` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/package.rs:98-100`). Only the asserted text is wrong.
   **Action:** Use parseable multi-statement inputs (`true; ALTER TABLE …; --`, and a body without the unterminated `BEGIN ATOMIC` tail) or assert the parse-failure text.

## Major

2. 🟡 Major — **Scope:** L445 (Task 4 Step 3). **Action: CALIBRATE.**
   **Rationale:** The plan says to keep the key-prefixed error text `format!("invalid value for '{key}': {msg}")` "as `router.rs:335-339` does today". That text exists nowhere; the plan presents a new error string as preserved behavior.
   **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:335-339` has `Invalid integer for '{key}'`; see also L347, L352, L362, L368. A grep for "invalid value for" across `crates/surfaces` and `crates/foundation` returns nothing. No test pins the current strings.

3. 🟡 Major — **Scope:** L94 (Global Constraints, Stream RBAC). **Action: CALIBRATE.**
   **Rationale:** "The stream accepts events only at `event.policy_epoch == auth.policy_epoch`" is stated as existing behavior. No such comparison exists; the sentence restates the coding standard.
   **Evidence:** `EventNotification` has no `policy_epoch` field (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:242-250`). The only stream enforcement is the eviction close `epoch > auth_epoch` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/backend.rs:298`, `crates/foundation/src/lib.rs:469-471`). The rule text is `/Users/s-a-c/Projects/s-a-c/PGaAF/main/CODING_STANDARDS.md:8`. The only `policy_epoch ==` comparison in the workspace is `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/mcp/src/lib.rs:90`.
   **Action:** State the implemented mechanism and cite the standard as a requirement. Use the glossary term *Principal Policy Epoch* (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/GLOSSARY.md:75-77`) in place of the paraphrase "RBAC revocation generation".

4. 🟡 Major — **Scope:** L467 (Task 4 Step 4). **Action: CALIBRATE.**
   **Rationale:** "Delete the now-unused … `is_integer_sql_type`, `is_boolean_sql_type`" is false. Both are live call sites that render the boolean `&lt;select&gt;` and the integer `type="number"` inputs in every generic command dialog. Deleting them is an undeclared UI behavior change; the plan gives no replacement.
   **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/views.rs:511` and `views.rs:516`. Only `format_json_cell` is genuinely unused after the deletion (single call at `views.rs:352`).

5. 🟡 Major — **Scope:** L143 (Review Focus #2), L144 (#3), L146 (#5), L319. **Action: CALIBRATE.**
   **Rationale:** Each "Pinned in Tasks …" claim names coverage the listed tests do not provide.
   - **#2:** The TUI `[c]` keypress ignore and the Desktop toggle ignore are untested. Task 2 tests L256–265 are render and pure-helper tests; Task 3 test L352–357 never invokes `toggle_command_bar` in the read-only state.
   - **#3:** "Must not … trigger a list re-query" is untested for TUI and Desktop. L264 and L358 test the predicate only; `run_interactive` (L298–309) and the `pgaaf-desktop.rs` wiring (L389–395) have no test.
   - **#5:** "Occupied target schema with a different SHA" is in no test. Task 5 tests L509–528 are in-memory; Task 6 negatives L677–681 omit a different-SHA re-apply.
   - **L319:** "Task 6 pins delta delivery" is uncalibrated. Task 6 test 2 (L613–614) asserts the smoke marker and `active_schema` only.
   **Action:** Narrow the claims to the coverage listed, or add the tests.

6. 🟡 Major — **Scope:** L135 (Risks, Wide-schema rendering); also L143 "(with Slint cell elision)". **Action: CALIBRATE.**
   **Rationale:** "Slint applies cell text elision (`overflow: elide`), so cell text never overflows into adjacent cells" is written in present tense as a tested property. It is an unimplemented, untested Wave 5 addition with an absolute claim.
   **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/ui/app.slint:1-182` contains no `overflow` property. The elision is introduced at L373, and no Task 3 test asserts it. The ratatui half of the same cell is accurate (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/ui.rs:552-554`).

7. 🟡 Major — **Scope:** L620 and L675 (Task 6 test 3). **Action: CALIBRATE.**
   **Rationale:** "An active `release_window` on channel `"stable"` covering `clock_timestamp()`" is true only until 2027-01-01. The plan is dated 2026-12-15, so gate `G6` turns red after 17 days.
   **Evidence:** Hard-coded window `[2026-01-01 00:00:00+00,2027-01-01 00:00:00+00)` at L675. The selector uses `rw.active_during @> pg_catalog.clock_timestamp()` (L568) against `active_during tstzrange` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/sql/kernel/04_atelier_app.sql:123`).
   **Action:** Derive the window from the current timestamp.

8. 🟡 Major — **Scope:** L346 (Task 3) and L719–L725 (Task 6 Step 4); contradicts L67, L73, L76, L333–338, L590–593. **Action: RELOCATE.**
   **Rationale:** Two tasks are told to update `0523` §4.2 and ticket `S-1033` (L346 and L719), so ownership is ambiguous. Task 6 Step 4 also edits `0513`, `GLOSSARY.md` and `GATES.md`, but none of these files appear in either task's **Files** list or in the ownership table. That contradicts "Disjoint file ownership for parallel subagent execution" (L67).
   **Action:** Assign the doc-sync to one owner and add the four documents to that task's Files list and table row.

9. 🟡 Major — **Scope:** L75 and L488–491 (Task 5); L220 (Task 1); L722 versus L720 and L725. **Action: CALIBRATE (declare the deviations).**
   **Rationale:** Three ticket-scope deviations are implemented but never declared, and fresh agents will meet a mismatch against the tickets.
   - **Task 5** edits `crates/forma/src/{linter,package,ir}.rs` and `Cargo.lock`, beyond S-1035 "Owned files: `crates/bin/dba-ops/**`".
   - **Task 1** replaces S-1031's "unauthorized role `403 Forbidden`" unit test and the spec's "via the gateway module tests" with a predicate test plus a live test.
   - **OWNS update** at L722 omits `GLOSSARY.md` and `0513`, which L725 and L720 edit.
   **Evidence:** `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:21` and `:79`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/s-1038-spec.md:64`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/.unlazy/wave5-interactive-atelier/GATES.md:3`.

10. 🟡 Major — **Scope:** L716 (Task 6 Step 4). **Action: RELOCATE.**
    **Rationale:** "Move `S-1031`–`S-1036` to `In Progress` before work starts" sits in the last step of the last task. An agent executing task by task reads it after the work is done.
    **Evidence:** The rule is `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/agents/issue-tracker.md:34`.
    **Action:** Move it to the plan preamble and to Step 1 of each task.

## Nit

11. 🟢 Nit — **Scope:** L25. **Action: CALIBRATE.** "`primitive` (`command` or `query`)" omits two of four kinds. Evidence: `CREATE TYPE runtime.primitive_kind AS ENUM ('command', 'query', 'event', 'policy')` at `/Users/s-a-c/Projects/s-a-c/PGaAF/main/sql/kernel/02_runtime_schema.sql:259`, emitted at `:472`. This matters because `discovered_schemas()` (L167) derives from `operations[]`, events included.

12. 🟢 Nit — **Scope:** L24 and L341. **Action: CALIBRATE.** "`SurfaceBackend` … that every surface calls" is false and contradicts its own next sentence. Evidence: the trait is referenced only in `a2ui`, `http`, `mcp` and `web` (grep of `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/*/src`). "Consumes … `SurfaceBackend` HTTP/SSE wire contract" at L341 names a trait the Desktop crate never touches.

13. 🟢 Nit — **Scope:** L45. **Action: CALIBRATE.** "Although `GenericAppView` and the raw client helpers already exist" covers TUI only. Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/client.rs:186` and `:225`; `DesktopClient` has only discover, list, create and subscribe (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/client.rs:91-198`). Task 3 adds the Desktop helpers at L380.

14. 🟢 Nit — **Scope:** L176. **Action: CALIBRATE.** "Repeats the predicate at `backend.rs:221` verbatim" cites the negated form. Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/backend.rs:221` is `!required_roles.is_empty() && !…any(…)`; the positive form is at `backend.rs:496-497`, a second duplicate the plan does not mention.

15. 🟢 Nit — **Scope:** L134. **Action: CALIBRATE.** "Only `CREATE DOMAIN` and entity `CREATE TABLE` collide" is incomplete. Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:101`, `:160`, `:245`, `:292`, `:1807` all emit plain `CREATE TABLE` or `CREATE DOMAIN` in core units. The conclusion (disjoint names would commit) still holds.

16. 🟢 Nit — **Scope:** L54. **Action: CALIBRATE.** "Wave 2 `TuiClient`/`DesktopClient`": `desktop-slint` is a Wave 3 surface. Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md:58`.

17. 🟢 Nit — **Scope:** L355. The `AboutSlint` assertion cites "(Review Focus #2)", which (L143) does not cover attribution.

18. 🟢 Nit — **Scope:** L467. **Action: CALIBRATE.** "The `BTreeSet` import in `views.rs` and `router.rs`": `router.rs` has none. Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:21` imports `HashMap, VecDeque`; the only `BTreeSet` is `views.rs:5`.

19. 🟢 Nit — **Scope:** L347. "`DesktopClient::{execute_query_raw, execute_command_raw}` returning `RawQueryResult`" gives one return type for two methods. The Desktop crate already has `CommandCallResult { payload, commit_token, policy_epoch }` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/client.rs:38-42`), and the TUI command helper returns that type (`tui/src/client.rs:225-229`). State each method's return type.

20. 🟢 Nit — **Scope:** L387–388. Two rule pairs need explicit precedence. `sync_to_window` "never writes … `selected-command`" sits beside "Only `select_schema` and `toggle_command_bar` write `selected-command`". "Rebuilds the `discovered-commands` model only when the list differs" sits beside "while `show_command_bar` is true … never syncs … `discovered-commands`".

21. 🟢 Nit — **Scope:** L449. "When `schema` is non-empty" is dead logic after the normalization at L448.

22. 🟢 Nit — **Scope:** L78 versus L701 and L724. **Action: RELOCATE.** The gate-ownership line says `G6` is covered by "Task 6 Steps 1–2", while `G6`'s vocabulary clause is satisfied in Step 3 (L701). The five-sentence explanation at L701 belongs on L78.

23. 🟢 Nit — **Scope:** L694. "Step 2b" breaks the sequence between Steps 2 and 3; renumber.

24. 🟢 Nit — **Scope:** L556. **Action: CALIBRATE.** "Instead of failing on duplicate DDL" describes current behavior with no test behind it. Evidence: no conformance test invokes `migrate apply`; the only references are `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/dba-ops/src/main.rs:26` and `:200`. Mark it as inferred.

25. 🟢 Nit — **Scope:** L571. **Action: CALIBRATE.** "Applied separately" has no agent and no Wave 5 path. Say what happens to a package that declares sidecars, and which command applies `04_migrations/` units.

26. 🟢 Nit — **Scope:** L27. **Action: CALIBRATE.** "`X-Pg-After-Token` is its wire header" is imprecise for `RawQueryResult.observed_token`, which arrives on `X-Pg-Observed-Token`. Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:17-18` and `crates/surfaces/tui/src/client.rs:203-207`.

27. 🟢 Nit — **Scope:** L23. "Consumer app … (`desk`, `atelier`, `b3zl`)" conflicts with the glossary, which defines LedgerDesk as the *Reference Domain* "without consumer app coupling" (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/GLOSSARY.md:79-81`). `0523` §3 names only `Atelier` and `B3ZL` as consumer apps (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:101`).

28. 🟢 Nit — **Scope:** L105 versus L567. **Action: RELOCATE.** The binding prerequisite sits in Global Constraints, while Task 5 step 3 only "fails closed if absent" with no message text. An unbound `--atelier-dsn` would read as "project not found". Move the prerequisite beside `--atelier-dsn` and name the diagnostic.

29. 🟢 Nit — **Scope:** repeated rationale across sections. Trim each to one home and cross-reference.
    - Preview form outside `#app-region`: L63, L91, L98, L428, L471.
    - "First path that executes DDL an operator did not author": L63, L106, L137.
    - Occupancy-probe rationale: L103, L125, L134, L552–563.
    - "Exact-SHA …": L53, L103, L134, L556, L563, L682, L687, under three different names.
    - Digest identity: L26, L165, L560.
    - The `--atelier-dsn` error string, verbatim twice: L101, L566.
    - Draft preservation: L95–98 versus L309, L388, L471.

30. 🟢 Nit — **Scope:** L61, L302, L387, L607, L687. Each is a single sentence or bullet of roughly 100–170 words carrying several distinct claims. Split them.

31. 🟢 Nit — **Scope:** L132. **Action: CALIBRATE.** "Wave 5 adds no subscriber cap or shared-cache fan-out" names neither an operator action nor the bound. The actual bound is the configurable `pool_size` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/lib.rs:42`).

32. 🟢 Nit — **Scope:** dependency-behavior claims with no evidence pointer (unverified):
    - L387: Slint resets `current-index` on model change.
    - L458: axum `DefaultBodyLimit` yields 413. The axum 0.8.9 source is not in the local registry.
    - L617: `SYSTEM_USER` format per authentication method.
    - L67: "the operator's `/swarm` command", absent from `~/.config/agents/skills` and `~/.zcode/skills`. `0523` §5 does mention `/swarm`.
    Cite a source or mark each as an assumption.

33. 🟢 Nit — **Scope:** L171 and L187. An undeclared behavior delta: for heterogeneous rows the header order changes from first-seen (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/ui.rs:83-92`, `crates/surfaces/web/src/views.rs:335-344`) to lexicographic. The plan presents `json_to_generic_table` as a drop-in for the code it deletes. No existing test pins the old order (`crates/surfaces/tui/src/lib.rs:196-213` is homogeneous only).

34. 🟢 Nit — **Scope:** L46 and L426. **Action: CALIBRATE.** "Leaving `/web/apps/{schema}` pages without live SSE refreshes" understates current behavior. The script swaps `#state-strip` on every `event: state` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/views.rs:14`), and the generic page has that element (`views.rs:432`). Today a `desk` delta injects the desk state strip into other schema pages. Test L426 asserts only "never `event: board`"; add "no `event: state` before the `catalog` delta".

35. 🟢 Nit — **Scope:** L608 and L611. "With the previewed TOML" and "the project created above" leave the fixture constants and the `project_id` source implicit.

36. 🟢 Nit — **Scope:** L63 and L99. **Action: CALIBRATE.** "`ADR-044`: no `Forma` runtime daemon in `crates/strata`" narrows the record to a crate path. Evidence: the only record reads "Do not require Forma runtime services in Strata deployments" (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/03-research/0304-v2-adr-survival-and-elimination-matrix.md:181`). Keep the crate rule as a plan-level constraint.

37. 🟢 Nit — **Scope:** L701. **Action: RELOCATE.** "Skip it in bare CI where the skill is absent" is a paragraph away from the last line of the command block (L708). Put the instruction next to the command.

## Checked and accurate (no finding)

- **Workspace and versions:** 18 `default-members` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.toml:23-44`); axum 0.8.9, maud 0.27.0, slint 1.14.1, crossterm 0.28.1 (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.lock:556`, `:1283`, `:3519`, `:5970`).
- **Line citations in the plan:** `ir.rs:246-248`; `01_roles_and_extensions.sql:18`; `02_runtime_schema.sql:67-68`; `registry.rs:637`; `wave4_consumer_apps.rs:218-232`, `:409-456`, `:504-518`; `tier1_axioms.rs:386-400`; `views.rs:262`; `crates/decisions/b3zl/src/generated/mod.rs:6`; `tui/src/client.rs:719-723`.
- **SQL facts:** `schema_migrations` is unique on `package_sha256` only (`sql/kernel/02_runtime_schema.sql:707-714`); `system_user_dn` is `UNIQUE` (`:35`); `atelier.list_projects` requires `atelier_viewer` or `atelier_author` (`sql/kernel/04_atelier_app.sql:853`).
- **Named tests and functions:** `a7_surfaces_forma_and_cli_have_zero_pg_driver_dependencies` (`crates/conformance/tests/static_dag_and_purity.rs:294`); `a8_web_surface_has_zero_js_toolchain_artifacts` (`:490`); the vocabulary term list (`crates/conformance/tests/wave4_consumer_apps.rs:1027-1045`); the four sibling parsers at L57.
- **Behavior claims that hold:** crossterm `BackTab` (`crossterm-0.28.1/src/event/sys/unix/parse.rs:553-559`); `tstzrange` undecodable (`crates/strata/Cargo.toml:16`, `registry.rs:765`); `preserve_order` off (`Cargo.lock:5739`); zero `pg_type` drift risk under the L109 regex (all types in `forma/**` pass); the GUI lane (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/.github/workflows/ci.yml`).
- **Rules and decisions:** A1–A8 wording matches `0502` §6.1; `0523` §4.5 deviation at L687 is declared; `run-generic-command` at L346 is declared; ADRs match `0304:159-181`; `0513` §2.2 and §6 exist; the git write gate appears only at L111 and L712–714; gates `G1`–`G8` match `GATES.md`.

Reviewer status: completed
