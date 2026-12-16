Reviewer: implementation-readiness

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (727 lines on disk; the caller said 726). I read the whole file, the standard, and all the context needed. The plan is mostly executable. It fails the zero-decision rule on one security control, on about ten points where a signature, location, dependency or fixture is left open, and on one test that expires 17 days after the plan date.

Severity counts: 1 Blocker, 11 Major, 11 Nit.

## Blocker

**1. 🔴 Blocker — the Forma author-SQL hardening does not catch its own reference payload**
- Affected scope: Global Constraints lines 106-108; Task 5 Step 1 line 532; Task 5 Step 3 line 547; Task 6 Step 1 lines 609-612.
- Finding: the plan's only control is "push a violation when `stmts.len() != 1`" in the `Ok(stmts)` branch of `lint_sql`. The reference hostile body `SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() ... BEGIN ATOMIC SELECT 1` parses to exactly one statement. sqlparser 0.53.0 stops the statement list at the `END` keyword, so the count check never fires and `walk_statement` on `SELECT 1` yields nothing. The body compiles into the `BEGIN ATOMIC {body}; END;` wrapper.
- Consequences:
  - The unit test at line 532 cannot pass.
  - The live assertions at 611-612 cannot pass: `atelier.register_revision` returns `202` and stores the hostile revision, and preview returns `valid == true`.
  - `apply-atelier` would execute DDL that disables RLS on `atelier.model_revision`.
- Guidance: specify a full-input-consumption check. One option is to tokenize `sql_body` and every linted expression with `sqlparser::tokenizer::Tokenizer` and reject any `SemiColon` token or `END` keyword. Another is to call `try_with_sql` + `parse_statements` and require the next token to be `EOF`. State its order relative to the count check. A design that parses the trailing statements cannot work: sqlparser 0.53.0 has no `BEGIN ATOMIC` support and expects `AS`.
- Evidence (read from source, not executed):
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/linter.rs:99-104` (`Ok(stmts)` loop) and `105-114` (`Err` branch).
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:479` (wrapper template).
  - `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sqlparser-0.53.0/src/parser/mod.rs:410-440` (`parse_statements`; the `Keyword::END` break is at 423-426) and `4323`.
  - `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sqlparser-0.53.0/src/keywords.rs:282`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.lock:6170-6171`.

## Major

**2. 🟡 Major — test input at line 533 cannot yield the expected diagnostic**
- Affected scope: Task 5 Step 1 line 533.
- Finding: `lint_check_expr("domain.x.check", "true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` wraps the input as `SELECT true); ...`. The stray `)` makes sqlparser return `Err("Expected: end of statement, found: )")`, so `lint_sql` takes the `Err` branch. The detail is `"sqlparser failed to parse SQL: ..."`, not `"exactly one SQL statement"`.
- Guidance: drop the `)` from the input, or change the expected substring.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/linter.rs:70-73` and `105-114`; sqlparser `src/parser/mod.rs:431-433`.

**3. 🟡 Major — `mod tests` is cited in three files that have none, and the host file is outside the write boundary**
- Affected scope: Task 5 Files line 492 and Step 1 line 530.
- Finding: `linter.rs`, `package.rs` and `ir.rs` have no test module. The crate's only one is in `crates/forma/src/lib.rs`, which is not in Task 5's owned paths. One test name is given across three candidate files.
- Guidance: name the host file and state that a `#[cfg(test)] mod tests` is added there, or add `crates/forma/src/lib.rs` to the owned paths at line 75.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/lib.rs:38-39`; `linter.rs`, `package.rs` and `ir.rs` end at lines 380, 250 and 878 with no `#[cfg(test)]`.

**4. 🟡 Major — `is_bare_pg_type` needs a regex that `pgaaf-forma` cannot compile as planned**
- Affected scope: Global Constraints line 109; Task 5 lines 504 and 549.
- Finding: the plan specifies a regex, but `pgaaf-forma` declares no `regex` dependency, and `crates/forma/Cargo.toml` is not in the owned paths. The implementer must choose between adding a dependency and hand-writing the matcher.
- Guidance: state one. I recommend a hand-written scanner with no new dependency. Otherwise list `crates/forma/Cargo.toml` and `Cargo.lock` as owned.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/Cargo.toml:10-17`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.lock:5354-5355` (`regex 1.13.2` is present only transitively).

**5. 🟡 Major — Task 4 orders deletion of helpers that are still used**
- Affected scope: Task 4 Step 4 line 467.
- Finding: `is_integer_sql_type` and `is_boolean_sql_type` are called "now-unused", but `render_generic_app_page` uses them to choose `&lt;select&gt;`, `type="number"` or `type="text"` for each argument. A literal deletion fails to compile. The instruction also names a `BTreeSet` import in `router.rs` that does not exist.
- Guidance: keep both helpers, or specify replacements such as `CommandArgSpec::is_integer()` / `is_boolean()` in foundation.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/views.rs:371-380` and `511-516`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:20`.

**6. 🟡 Major — return type of `DesktopClient::execute_command_raw` is ambiguous**
- Affected scope: Task 3 Interfaces line 347 and Step 4 line 380.
- Finding: "`DesktopClient::{execute_query_raw, execute_command_raw}` returning `RawQueryResult`" reads as applying to both. The TUI twin returns `CommandCallResult`, and the desktop crate already defines `CommandCallResult` with `DesktopState::apply_command_result(&amp;CommandCallResult)`.
- Guidance: state the signature. I recommend `execute_command_raw(&amp;self, contract_id: &amp;str, payload: &amp;Value) -&gt; Result&lt;CommandCallResult, String&gt;`, and list the fields of the desktop `RawQueryResult`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/client.rs:225-229`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/client.rs:38-42`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/lib.rs:85`.

**7. 🟡 Major — the `selected-command` sync rule contradicts itself**
- Affected scope: Task 3 Step 4 lines 382, 383, 387 and 391.
- Finding:
  - `sync_to_window(&amp;self, window)` "never writes `selected-command`", yet "only `select_schema` and `toggle_command_bar` write `selected-command`". Those are `&amp;mut self` state methods with no window access.
  - `apply_discovery` "recomputes `selected_command`" without a rule for the recomputed value.
  - "Rebuilds the `discovered-commands` model only when the list differs from the one last synced" needs a place to store the last-synced list, which is not given.
- Guidance: specify the mechanism, for example a `selection_dirty: bool` flag that `sync_to_window` consumes, plus the recompute rule (keep the current value if still present, else take the first command).
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/lib.rs:125`.

**8. 🟡 Major — Task 6 test 3 fails from 2027-01-01**
- Affected scope: Task 6 Step 1 lines 675 and 568; fixture partitions at lines 643-646.
- Finding: the only release window is `[2026-01-01 00:00:00+00,2027-01-01 00:00:00+00)`. `--channel stable` selects on `active_during @&gt; clock_timestamp()`, so `pick_release_revision` returns "no active release window" 17 days after the plan date. The plan date is 2026-12-15.
- Guidance: use a far-future upper bound such as `9999-01-01`, or compute the range relative to now.
- Evidence: plan line 568; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/sql/kernel/04_atelier_app.sql:427-433` and `509-514` (no currency check on publish).

**9. 🟡 Major — harness prerequisite omits building the PG 19 image**
- Affected scope: Task 6 Interfaces line 598.
- Finding: the plan gives only `docker compose ... up -d --wait`. The compose file references `pgaaf/postgres19-plpgsql-check:19.0-2.11.1`, which is a locally built image. On a clean workstation the command fails.
- Guidance: add `docker build -f infra/pg19-harness/Dockerfile.pg19 -t pgaaf/postgres19-plpgsql-check:19.0-2.11.1 infra/pg19-harness` before `up`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/infra/pg19-harness/docker-compose.yml:3`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/.github/workflows/ci.yml:42-46`.

**10. 🟡 Major — Task 6 test 1 and test 2 fixtures are left to the implementer**
- Affected scope: Task 6 Step 1 lines 604, 607, 608-609 and 614.
- Finding: the plan does not say:
  - which manifest and models TOML is the "valid TOML" previewed at line 604;
  - what payload creates "the project created above" at line 607;
  - which models TOML hosts the hostile `sql_body` at line 609;
  - what payload `b3zl.create_bead` takes at line 607;
  - which roles the JWT needs for `run_smoke --schema atelier` at line 614.
The `INVENTORY_*` constants are defined only under test 3 (line 672).
- Guidance: state that tests 1 and 3 share the `INVENTORY_*` constants, name the project payloads, point at the `b3zl.create_bead` precedent in `wave4_consumer_apps.rs`, and fix the JWT role set for test 2.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/conformance/tests/wave4_consumer_apps.rs:409-456` (the pattern the plan points to, which covers only the atelier commands).

**11. 🟡 Major — Task 1 deviates from ticket S-1031 and spec Seam 1 without a full declaration**
- Affected scope: Task 1 Step 4 line 220 and Step 1 lines 188-192; doc-sync lines 719-725.
- Finding:
  - S-1031 requires "unit tests covering ... unauthorized role `403 Forbidden`". Seam 1 of S-1038 requires "`403 Forbidden` for unauthorized roles via the gateway module tests".
  - The plan substitutes a `roles_allow` predicate test and moves the `403` proof to Task 6 live. It also reaches `verify_atelier_revision_forma` through a new `preview_atelier_revision_forma` plus a shared helper, where 0523 §4.3 names `verify_atelier_revision_forma` directly.
  - Only the GATES.md `G1` retitle is noted.
- Guidance: add an explicit "Declared deviations from S-1031 and S-1038 Seam 1" entry, and the same for the helper indirection under 0523 §4.3.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:21`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/s-1038-spec.md:64`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:139`.

**12. 🟡 Major — doc-sync edits two files outside every write boundary**
- Affected scope: Task 6 Step 4 lines 720 and 725.
- Finding: the plan edits `docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md` and `GLOSSARY.md`. Neither is in the Owned Paths table or in the GATES.md `OWNS` list, and the OWNS additions at lines 721-722 omit them. The text of the three glossary entries is also not given.
- Guidance: add both paths to the Owned Paths table and to the OWNS additions, and give the entry definitions.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/.unlazy/wave5-interactive-atelier/GATES.md:3`; plan lines 69-76.

## Nit

**13. 🟢 Nit — derives are unstated for the new DTOs**
- Affected scope: Task 1 lines 164-168 and 246-250.
- Finding: `FormaPreviewRequest` needs `Deserialize` with `#[serde(default)]` on `expected_sha256` for `Form&lt;...&gt;` and for the body of the fetch path. The result DTO and `CommandArgSpec` need `Debug, Clone, PartialEq, Eq` for the test doubles. State them.

**14. 🟢 Nit — `discovered_schemas()` changes an existing web behavior silently**
- Affected scope: Task 1 line 167 and Task 4 line 467.
- Finding: the web schema nav is alphabetical today; delegating to the desk-first method changes its order. No test asserts the order, so nothing breaks. Declare the change.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/views.rs:286-294`.

**15. 🟢 Nit — the "internal compile-and-check helper" has no signature**
- Affected scope: Task 1 Step 4 line 213.
- Finding: the helper must feed two failure classes: `Result&lt;_, SurfaceError&gt;` for `verify_atelier_revision_forma`, and a `FormaPreviewResult` that keeps `Some(computed_sha)` on mismatch for the preview. Give a return shape, for example `Result&lt;(FormaPackage, bool), FormaError&gt;`.

**16. 🟢 Nit — `TuiState::new` is not told what `envelope` to build**
- Affected scope: Task 2 Step 3 line 282.
- Finding: `DiscoveryEnvelope` has no `Default`, and `render` now reads `state.envelope`. Specify the empty-envelope values inside `TuiState::new`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/ui.rs:160-171`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:97-104`.

**17. 🟢 Nit — "carries over an open `command_prompt`" has no owner**
- Affected scope: lines 96, 281 and 309.
- Finding: the four-argument `from_json_array` constructor has no access to the previous view. State that `run_interactive` moves `command_prompt` from the old view after each rebuild, and whether `selected` resets.

**18. 🟢 Nit — the inline command prompt panel is unspecified and untested**
- Affected scope: Task 2 Step 3 line 290.
- Finding: the plan gives no layout constraints, row budget against the table's `Constraint::Min(4)`, prompt text for `SelectCommand` or `InputArgs`, or error display. It also does not say what `Tab`, `r`, `Up` and `Down` do inside `InputArgs`. Add a 60x20 render assertion for the open prompt.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/ui.rs:307` and `470`.

**19. 🟢 Nit — the shared desktop refresh helper has no signature or non-404 error rule**
- Affected scope: Task 3 line 390.
- Finding: only the `404` case is described. Say what happens for `401`, `403` and `409` (I recommend `status_message = err`, with `409` setting `revoked`), and give the helper's parameters.

**20. 🟢 Nit — the "as today" claim about the coercion error text is false**
- Affected scope: Task 4 line 445; Task 1 lines 204-209.
- Finding: `router.rs` produces `"Invalid integer for '{key}'"` today, not `"invalid value for '{key}': {msg}"`. The new text is decided, so the implementer is not blocked. The `Err(String)` messages of `coerce_sql_arg_value` are not specified.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:335-340`.

**21. 🟢 Nit — the zero-JS preview path and the inline JS are only partly specified**
- Affected scope: Task 4 lines 458-463 and 469.
- Finding:
  - The re-run of `execute_query(default_list_query)` is implied, not stated.
  - Handling of non-404 query errors on the zero-JS path is unstated.
  - The `?schema=` extraction type and the behavior on a malformed query are unstated.
  - No `INLINE_JS` text is given, although it must satisfy five behaviors, the 2,048-byte cap and the exact `EventSource('/web/events?schema='` substring.
- Guidance: supply the JS text. The current script is about 680 bytes (`views.rs:10-15`), so the budget is reachable.

**22. 🟢 Nit — placement and `context` strings of the new Forma checks are unstated**
- Affected scope: Task 5 line 548.
- Finding: the plan does not say whether the single-SELECT check re-parses in `package.rs` or whether `lint_sql` returns the parsed statements. It gives no `LintViolation.context` for the new `sql_body` and `default` violations.

**23. 🟢 Nit — no error text for a project row that is absent**
- Affected scope: Task 5 lines 567 and 570; Task 6 line 681.
- Finding: "failing closed if absent" maps to `ensure_target_schema(None, ..)`, which prints "project has no target_schema". That is misleading for the cross-tenant negative case. Give a distinct message such as "project {id} not found or not visible under FORCE RLS".

## Claims I checked and found accurate

- **Line citations into code:**
  - `backend.rs:221` and `298`; `foundation/src/lib.rs:469-471`.
  - `ir.rs:246-248`; `views.rs:262`; `tui/src/client.rs:719-723`.
  - `gateway/src/registry.rs:637`; `01_roles_and_extensions.sql:18`.
  - `02_runtime_schema.sql:67-68`; `conformance/src/lib.rs:16-23`.
  - `tier1_axioms.rs:386-400`; `wave4_consumer_apps.rs:218-232`.
  - `decisions/b3zl/src/generated/mod.rs:6`; `desktop-slint/src/lib.rs:5`.
- **Named symbols:**
  - Test names: `a7_surfaces_forma_and_cli_have_zero_pg_driver_dependencies`, `a8_web_surface_has_zero_js_toolchain_artifacts`, `variant_a_html_and_inline_script_cap_hold`, `GatewayServer::start_with_required_schemas`.
  - Backend and data: `verify_contract_roles`, `set_pooled_ctx`, `connect_checked`, `is_safe_ident`, `verify_same_origin`.
  - Atelier SQL functions, their `required_roles`, and the `SET LOCAL ROLE` premise in generated units.
  - `runtime.schema_migrations` columns, including `migration_seq`.
- **Other premises:**
  - tokio-postgres has no time features, so `tstzrange` cannot be decoded.
  - The SSE delta `events[*]` carries `contract_id`, so the prefix filter works.
  - A nested `cargo` call inside a conformance test has precedent.
  - The Wave 4 CI step exists where Step 2b says.
- **Criteria 1, 2, 3 and 6:** A7/A8 test enforcement, the G1-G8 assignment, the vocabulary-isolation scope, and the git-write gate all hold as stated.
- **Criterion 5:** the `b3zl` deviation from 0523 §4.5 and the `run-generic-command` rename are declared. The undeclared items are finding 11.

(Not verified by execution: the sqlparser behavior in findings 1 and 2 comes from reading the 0.53.0 source, and the Slint `ComboBox` property bindings were not checked against Slint docs.)

Reviewer status: completed
