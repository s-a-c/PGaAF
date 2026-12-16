# Goldfish Annotated Review Report

Status: resolved — round 2 (operator decision: "auto accept", 2026-12-15; fixes applied 2026-12-16).
**Resolution:** The Elephant applied all 33 `PROPOSE FIX` issues (`B-1`…`B-5`, `M-1`…`M-24`, `N-1`…`N-4`) to the target. The 1 `DECLINE` (`N-5`) stands with no edit. 0 `CONTEST`, 0 `ESCALATE`.
**Next:** The loop has not reviewed the target again after these fixes. Round 3 waits for the operator's confirmation.

**Round verdict: NOT CLEAN.**

The round-1 resolved report is archived as `goldfish_review_report.resolved-round1.md`. Line numbers below refer to the target as reviewed in this round.

The target now has 842 lines (sha256 `26616990d36a8696…`) after the fixes. The resolution notes at the end of this report give the details.

| Field | Value |
| --- | --- |
| Target | `docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` |
| Line range | full file, 726 lines, sha256 `ac16f04d7024b503…` |
| Round | 2 of 5 |
| Status | **resolved.** Round-2 fixes applied; see the resolution notes at the end. |
| Panel | 7 of 7 reviewers completed |
| Suggestions | 33 `PROPOSE FIX`, 1 `DECLINE`, 0 `CONTEST`, 0 `ESCALATE` |

Raw findings: 161. Issues: 34 (5 Blockers, 24 Majors, 5 Nit bundles).

## Loop decision (recorded before any fix)

| Item | Result |
| --- | --- |
| Reviewers | 7 of 7 `completed`. None `not run`. |
| Raw findings | 161 (comprehension 22, implementation-readiness 23, codebase-details 23, style 37, zoom-out 21, structural 18, design 17). |
| Issues | 34: 5 Blockers, 24 Majors, 5 Nit bundles. |
| **Round verdict** | **NOT CLEAN.** Five Blockers and twenty-four Majors are unsettled. |

**Re-raised settled findings, dropped per the loop rule**

| Raw | Settled as | Reason |
| --- | --- | --- |
| zoom-out-2-8 (part) | A-24 | `FormaPreviewResult` versus `VerifiedFormaRevision`. Contested in round 1, same scope. |
| zoom-out-2-18 (part) | A-26 | Choreography altitude. Declined in round 1, same scope. |
| zoom-out-2-20 (part) | A-25 | Fifth copy of the test harness. Contested in round 1, same scope. |
| design-2-16 (part) | design-1-10 (prior loop) | A `Semaphore` around preview compilation. Settled, same scope. |

A-23 and A-28 were not re-raised.

**Re-raised fixed findings, reopened per the loop rule**

| Round-1 fix | Reopened as | Why the fix failed |
| --- | --- | --- |
| A-1 (author-SQL hardening) | B-1, B-2, M-1 | The count rule misses the `END` breakout. Five splice points are outside the checks. The rule sits in public `lint_sql`. |
| N-1 (calibration) | B-5, N-3 | L94 describes an epoch check the code lacks. L45 over-generalises the raw helpers. |
| N-2 (Task 1–2 Nits) | M-15 | L319 claims Task 6 pins delta delivery. |
| N-3 (Task 3–4 Nits) | B-3 | L467 deletes two live helpers. |
| N-4 (Task 5 Nits) | B-4, N-2 | L445 calls a new error text preserved. The SSE-loop termination is undeclared. |
| N-5 (Task 6 Nits) | M-11, M-17 | The doc-sync list writes outside every boundary. The tracker step sits in the last task. |
| A-20 (Task 6 fixtures) | M-12, M-13 | The constructor rule is missing. `c` on `desk` is misattributed. |

**Churn check: not churn**

Thirteen round-2 findings sit at the scope of an applied round-1 fix: B-1, B-2, B-3, B-4, B-5, M-1, M-11, M-12, M-13, M-15, M-17, M-20, N-2. The loop defines churn as a new finding that reverting the fix would resolve. None qualifies. Each round-1 fix answered a real finding, and a corrected fix satisfies the original finding and the new one. Reverting would reopen the round-1 finding and leave the plan worse. No reviewer disagreement forces a revert.

**Pattern**

The same thirteen issues sit at the scope of a round-1 fix. In eleven of them, the round-1 text stated a code fact that was never checked against the source: a quoted error string, a ticket scope, a mechanism description, a deletion instruction, or a parser that was hoisted unread. In the other three (B-1, B-2, M-1), the round-1 design of the hardening was incomplete. Round 2 verified every proposed replacement against the cited lines, and executed the sqlparser behaviour.


## Prioritized Findings & AI Suggestions

## 🔴 Blockers

### [Issue B-1] [`codebase-details + design + implementation-readiness + structural + style + zoom-out`] - Severity: Blocker
*   **Title:** Statement counting does not stop the plan's own `END` breakout
*   **Affected Scope:** L106–109 (Global Constraints), L146 (Review Focus #5), L531–537 (Task 5 Step 1), L547–549 (Task 5 Step 3), L609–612 (Task 6 Step 1)
*   **Loop status:** Reopens A-1. The round-1 fix does not block the payload it was written for.
*   **Discrepancy Description:** The hardening rejects SQL only when `Parser::parse_sql` returns `stmts.len() != 1`. sqlparser 0.53.0 (`Cargo.lock:6170-6171`) stops the statement list at a bare `END` that follows a complete statement (`sqlparser-0.53.0/src/parser/mod.rs:423-426`) and returns `Ok` with the statements parsed so far. `parse_sql` is only `parse_statements()` (`:457-459`). The plan's own hostile `sql_body` (`SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() … BEGIN ATOMIC SELECT 1`) therefore parses to one `Statement::Query`. No violation is raised. The Task 5 test cannot pass. Task 6 gets `202` and `valid == true`. `apply-atelier` splices the body into `BEGIN ATOMIC … END;` (`crates/forma/src/codegen_sql.rs:479`) under `SET LOCAL ROLE pgaaf_migration_owner`. The same bypass exists for every linted expression (`true\nEND;\nALTER TABLE …`). The plan also names `ParseError` as the error type of `compile_ir`, which is not a `FormaError` variant (`crates/forma/src/ir.rs:11-18`).
*   **Rationale:** This is the security control for author-controlled DDL (Review Focus #5, Risks row *Author-controlled DDL*). "Exactly one statement" is met by an unsafe body.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The Elephant executed the case in a scratch crate against sqlparser 0.53.0 (outside the repository). The reviewer guidance to \"reject any `;` or `END` token\" is not safe. The probe shows that bodies with a trailing `;` (tolerated today by `emit_query_function` through `trim_end_matches(';')`) and `CASE … END` would both be rejected. The fix requires full input consumption instead: `Parser::new(&dialect).try_with_sql(sql)`, `parse_statements()`, then `peek_token().token == Token::EOF`. All three methods are public in 0.53.0 (`parser/mod.rs:387, 410, 3329`). The `forma lint-sql` placement is M-1. The style report's note that the body \"is still rejected\" is inaccurate: the linter returns no violation at all (probe, first row).
*   ***Proposed Edit:***
    *   Location 1: Global Constraints, lines 106–109 — replace the bullets under **Author-controlled SQL hardening (`A2`)**
        Change: The replacement text is in B-2, because both issues rewrite the same block.
    *   Location 2: Task 5 Step 1, lines 530–537 — replace
        Change: - In `crates/forma/src/{linter.rs,package.rs,ir.rs}`, add one `#[cfg(test)] mod tests` block at the end of each owned file. `crates/forma/src/lib.rs` stays unchanged.
          - In `linter.rs`, `linter_rejects_breakouts_and_keeps_file_lint_tolerant`:
            - `lint_sql("query.x", "SELECT 1; SELECT 2")` yields no `ParseError` violation. The public `lint_sql` stays multi-statement tolerant for `forma lint-sql`.
            - `lint_check_expr("domain.x.check", "true; ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` yields a `ParseError` violation whose detail contains `"must be exactly one SQL statement: expected exactly one SQL statement, found 2"`.
            - `lint_check_expr("domain.x.check", "true\nEND;\nALTER TABLE t DISABLE ROW LEVEL SECURITY")` yields a `ParseError` violation whose detail contains `"must be exactly one SQL statement: trailing SQL after statement 1"`.
            - `lint_check_expr("domain.x.check", "true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` yields a `ParseError` violation whose detail contains `"must be exactly one SQL statement: sql parser error"`.
            - `lint_check_expr("atelier.sha256_hex.check", "VALUE ~ '^[0-9a-f]{64}$'")` yields no `ParseError` violation. A `$` that opens no dollar quote stays legal.
          - In `package.rs`, `compile_ir_rejects_breakout_sql_body_and_defaults`:
            - Define `HOSTILE_SQL_BODY` as `SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1`.
            - A query with `sql_body = HOSTILE_SQL_BODY` fails `compile_ir` with `FormaError::SqlLint`. The violation has context `"query.list_items.sql_body"` and detail `"must be exactly one SQL statement: trailing SQL after statement 1"`.
            - A `query.sql_body` of `INSERT INTO t VALUES (1)` fails with detail ``query `list_items` sql_body must be a single SELECT``.
            - A `query.sql_body` of `SELECT 1;` compiles. The generator strips a trailing semicolon.
            - A column `default = "0; DROP TABLE t"` fails with detail containing `"must be exactly one SQL statement: expected exactly one SQL statement, found 2"`.
            - A column `check = "true $$; ALTER TABLE t DISABLE ROW LEVEL SECURITY; --"` fails with detail containing `"must be exactly one SQL statement: dollar-quote opener is forbidden"`.
            - `FormaIR::validate` rejects `type = "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --"` with `"invalid pg_type"`.
            - Build each fixture with `FormaIR::load_from_toml_strings` on inline TOML.
          - In `ir.rs`, `is_bare_pg_type_accepts_bare_types_only` (M-4) and `validate_rejects_breakout_payload_in_every_string_field` (B-2).
    *   Location 3: Task 5 Step 3, lines 546–549 — first hardening bullet; the remaining bullets are in B-2 and M-4
        Change: - Harden `crates/forma`. Public names and signatures do not change. `lint_sql` keeps its behaviour.
          - In `linter.rs`, add two private functions.
            - `fn parse_single_statement(sql: &str) -> Result<Statement, String>` builds `Parser::new(&PostgreSqlDialect {}).try_with_sql(sql)?` and calls `parse_statements()?`. It returns `Err(format!("trailing SQL after statement {}", stmts.len()))` unless `parser.peek_token().token == Token::EOF`. It then returns `Err(format!("expected exactly one SQL statement, found {}", stmts.len()))` unless exactly one statement is left. sqlparser 0.53.0 stops its statement list at a bare `END` (`sqlparser-0.53.0/src/parser/mod.rs:423-426`), so the `EOF` check is the control.
            - `fn has_dollar_quote_opener(sql: &str) -> bool` returns `true` on `$$`, or on `$` + tag + `$`. A tag is ASCII letters, digits, or `_` and does not start with a digit.
          - `lint_check_expr(context, expr_sql)` wraps `SELECT {expr_sql}`. It pushes `LintViolation { kind: ParseError, context, detail: "must be exactly one SQL statement: dollar-quote opener is forbidden" }` when `has_dollar_quote_opener(expr_sql)`. Otherwise it calls `parse_single_statement`. On `Err(reason)`, it pushes the same violation kind with `detail: format!("must be exactly one SQL statement: {reason}")`. On `Ok(stmt)`, it runs `walk_statement` on `stmt`.
          - `lint_sql` is unchanged. `forma lint-sql <file.sql>` lints whole multi-statement files through it (`crates/forma/src/bin/forma.rs:98-114`).
          - In `package.rs::compile_ir`, lint each `query.sql_body` with the same two-step rule under context `"query.{name}.sql_body"`. When the one statement is not a `Statement::Query`, return `FormaError::SqlLint(vec![LintViolation { kind: ParseError, context, detail: format!("query `{name}` sql_body must be a single SELECT") }])`.
          - In `package.rs::compile_ir`, extend the `lint_check_expr` loop to every `default`. Contexts: `entity.{entity}.{column}.default`, `sidecar.{entity}__{attribute}.default`, `query.{name}.params.{param}.default`, and `command.{name}.params.{param}.default`.
    *   Location 4: Task 6 Step 1, line 612 — replace
        Change: `POST /web/apps/atelier/preview` with the same TOML returns `valid == false` with a diagnostic containing `must be exactly one SQL statement: trailing SQL after statement 1`.
    *   Location 5: Review Focus #5, line 146 — replace the last two sentences
        Change: A revision must also fail closed at compile. One cause is a raw SQL field that is not exactly one fully consumed statement. Another cause is a string outside its validation class.
    *   Location 6: Risks & Limits, row *Author-controlled DDL* — replace the Mitigation cell
        Change: Forma places every IR string field in a validation class and rejects breakouts at compile (Task 5). A table-driven test covers each field of the identifier, token, and expression classes. The operator still selects `--project` and `--channel` explicitly. Wave 5 defers signed revisions, a separate approver role, and a post-DDL catalog fence to `M8.1`.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, items 1 and 2.

### [Issue B-2] [`design`] - Severity: Blocker
*   **Title:** Five author-controlled splice points sit outside the hardening
*   **Affected Scope:** L106–109 (Global Constraints), L546–549 (Task 5 Step 3)
*   **Loop status:** Reopens A-1 at a wider scope. New in round 2.
*   **Discrepancy Description:** L106 promises that `crates/forma` rejects \"every raw-field breakout\". Three checks cover `sql_body`, the linted expressions, and `pg_type`. These author-controlled fields still reach generated DDL unvalidated:
- Column `domain` is used verbatim as the column type (`crates/forma/src/ir.rs:74-83`, `crates/forma/src/codegen_sql.rs:170-183`). `validate()` requires only one of `type`/`domain`.
- Ledger `partitions[].suffix`, `.from`, and `.to` are spliced raw inside single-quoted literals (`codegen_sql.rs:344-351`). `validate()` checks only `table_name` and non-emptiness (`ir.rs:505-513`).
- Query `params[].name` and `returns[].name` never pass `validate_ident` (`ir.rs:516-524`). They land in `CREATE FUNCTION … (p_<name> …) RETURNS TABLE (<name> …)` (`codegen_sql.rs:460-474`).
- `CommandDef.outbox_intent_type` is unvalidated (`ir.rs:216`). It is raw in three command kinds (`codegen_sql.rs:645, 827, 962`) and only `'`-doubled in the other three (`:1142, 1331, 1527`).
- `set_columns` values are spliced inside `$$`-quoted bodies (`:1102, 1309, 1519`). A `$$` literal is one statement to sqlparser, so the B-1 rule alone still lets it terminate the body.
*   **Rationale:** Each splice point gives an `atelier_author` principal DDL as `pgaaf_migration_owner` (owner of every table, including `runtime.principal_bindings`) or as `pgaaf_kernel_exec`. `dba-ops` applies each unit with one `batch_execute` call (`crates/bin/dba-ops/src/main.rs:108-114`), so a balanced payload executes.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The Elephant read every cited line and confirms all five splice points. Two candidates the report did not name are already safe: `summary` passes `escape_sql_literal` and the role, surface, and key-column arrays pass `format_pg_text_array` (`codegen_sql.rs:410-438, 1905-1915`). A per-field denylist cannot support the word \"every\". The fix classifies every IR string field and adds a coverage test that injects breakout payloads into each field of the unsafe classes. An unclassified field fails the test. Shipped fixtures pass the new rules: domain references are `atelier.project_slug`, `b3zl.bead_label`, and `desk.work_title`; partition suffixes are `2025`-style; intent types are dotted lowercase tokens. The atelier domain checks contain `$` as a regex anchor (`forma/atelier/forma.toml:9, 13`), so the rule rejects dollar-quote openers, not every `$`.
*   ***Proposed Edit:***
    *   Location 1: Global Constraints, lines 106–109 — replace the whole bullet and its children
        Change: - **Author-controlled SQL hardening (`A2`):** `apply-atelier` is the first path that executes DDL an operator did not author. `atelier_author` can register and publish, and SHA-256 proves integrity, not approval. Before compile, `crates/forma` must place every IR string field in one validation class and reject every raw-field breakout:
          - *Identifier class.* The field passes `validate_ident`. Wave 5 adds `column.domain` (each `.`-separated part), `query.params[].name`, and `query.returns[].name`.
          - *Token and literal class.* `pg_type` matches `^[a-z_][a-z0-9_]*(\s+[a-z_][a-z0-9_]*)*\s*(\(\s*\d+(\s*,\s*\d+)?\s*\))?(\s*\[\])?$`. `ledger.partitions[].suffix` is a non-empty `[a-z0-9_]+` string. `partitions[].from` and `.to` are 10 to 25 bytes from digits, `-`, `:`, `+`, and space. `outbox_intent_type` is one or more identifier tokens joined by `.`.
          - *SQL expression class.* `query.sql_body`, `check`, `generated_virtual`, `set_columns` values, and `default`. Each parses into exactly one statement that consumes the whole input. Each holds no dollar-quote opener (`$$` or `$tag$`). `query.sql_body` must be a `Statement::Query`.
          - *Escaped literal class.* `summary`, `required_roles[]`, `surface_visibility[]`, and `resource_key_columns[]`. The generator already escapes them (`escape_sql_literal`, `format_pg_text_array`).
          - A table-driven test injects three breakout payloads into every field of the first three classes. `FormaIR::validate` or `FormaPackage::compile_ir` must reject each pair.
    *   Location 2: Task 5 Step 3 — new hardening bullets after the B-1 bullets
        Change:   - In `ir.rs::validate`, add the identifier rules. `column.domain` splits on `.` into one or two parts, and each part passes `validate_ident`. `query.params[].name` and `query.returns[].name` pass `validate_ident`.
          - In `ir.rs::validate`, add the token rules. `ledger.partitions[].suffix` is non-empty and `[a-z0-9_]`. `partitions[].from` and `.to` are 10 to 25 bytes from digits, `-`, `:`, `+`, and space. `outbox_intent_type` splits on `.` into one or more `validate_ident` parts. Reject with `"invalid {field}"`.
          - Add `validate_rejects_breakout_payload_in_every_string_field`. The test table lists every IR string field in one of the first three classes: `package.name` and `package.schema`; domain `name`, `pg_type`, `check`; column `name`, `type`, `domain`, `default`, `check`, `generated_virtual`; temporal key and temporal foreign-key names and column lists; `sidecar.attribute`, `pg_type`, `default`, `check`; `ledger.table_name` and each partition's `suffix`, `from`, `to`; `query.summary`, `sql_body` and each `ParamDef` list; command `entity`, `task_event`, `outbox_intent_type`, each `ParamDef`, and each `set_columns` key and value; event and policy names. For each `(field, payload)` pair, set the field on a minimal inline fixture and assert that `FormaIR::validate` or `FormaPackage::compile_ir` returns `Err`. The payloads are `'); ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --`, `$$; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --`, and `0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --`.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, items 2, 3 and 4.

### [Issue B-3] [`codebase-details + implementation-readiness + structural + style`] - Severity: Blocker
*   **Title:** Line 467 orders deletion of two load-bearing helpers
*   **Affected Scope:** L467 (Task 4 Step 4)
*   **Loop status:** Reopens N-3. The sentence was written by a round-1 fix (A-22 / N-3).
*   **Discrepancy Description:** \"Delete the now-unused … `is_integer_sql_type`, `is_boolean_sql_type`\" is false. `render_generic_app_page`, which Task 4 keeps, calls both at `crates/surfaces/web/src/views.rs:511` and `:516`. They choose the boolean `<select>` and the integer `type=\"number\"` control for each command argument. A literal deletion fails compilation. The same sentence names a `BTreeSet` import in `router.rs`. Only `views.rs:5` has one.
*   **Rationale:** The step does not compile as written, and it gives no replacement for control selection.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by grep: definitions at `views.rs:371, 378`, call sites at `:511, 516`, `BTreeSet` only at `views.rs:5`. Only `format_json_cell` (single call at `views.rs:352`, inside `extract_dynamic_rows`) and the `views.rs` import become dead code.
*   ***Proposed Edit:***
    *   Location 1: Task 4 Step 4, line 467 — replace
        Change: - Delete the local duplicate `CommandArgSpec`, `parse_operation_args`, `discovered_schemas`, and `extract_dynamic_rows` in `views.rs` and delegate to `pgaaf_foundation::{CommandArgSpec, parse_operation_args, DiscoveryEnvelope::discovered_schemas, json_to_generic_table}`. Keep `is_integer_sql_type` and `is_boolean_sql_type`: `render_generic_app_page` still calls them to pick each argument's form control (`views.rs:511, 516`). Delete the now-unused `format_json_cell` and the `BTreeSet` import in `views.rs`. `router.rs` has no such import.
*   **Resolution (2026-12-16):** applied.

### [Issue B-4] [`codebase-details + design + implementation-readiness + structural + style + zoom-out`] - Severity: Blocker
*   **Title:** Line 445 presents a new error text as preserved behaviour
*   **Affected Scope:** L445 (Task 4 Step 3); L204–209 (Task 1 Step 3)
*   **Loop status:** Reopens N-4. The sentence was written by a round-1 fix (N-4).
*   **Discrepancy Description:** The plan says to keep `format!("invalid value for '{key}': {msg}")` \"as `router.rs:335-339` does today\". Today's messages are per type: `Invalid integer for '{key}'` (`:337`), `Invalid number for '{key}'` (`:346`), `Invalid finite number for '{key}'` (`:352`), `Invalid boolean for '{key}'` (`:362`), and `Invalid JSON for '{key}'` (`:368`). The quoted text exists nowhere. The foundation `Err(String)` messages are unspecified. No test pins either version.
*   **Rationale:** The step changes a user-facing `400` detail text and presents the change as a preservation.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by reading `crates/surfaces/web/src/router.rs:332-375`. The delegation itself is sound (round-1 A-9/A-19). The false "as today" clause is the defect.
*   ***Proposed Edit:***
    *   Location 1: Task 4 Step 3, line 445 — replace
        Change: - Delegate `coerce_form_value` to `pgaaf_foundation::coerce_sql_arg_value` and delete the duplicate coercion logic in `router.rs`. This changes the `400` detail text. Today each failure has its own message (`Invalid integer for '{key}'` and four siblings, `router.rs:335-369`). The new detail is `invalid value for '{key}': {msg}`, where `msg` is the foundation error text. No test pins the old strings.
    *   Location 2: Task 1 Step 3, `coerce_sql_arg_value` bullet — append
        Change:  Each failure returns `Err("expected an integer")`, `Err("expected a finite number")`, `Err("expected a boolean")`, or `Err("expected JSON")`.
*   **Resolution (2026-12-16):** applied.

### [Issue B-5] [`codebase-details + design + style`] - Severity: Blocker
*   **Title:** Line 94 describes a per-event epoch check that the code does not have
*   **Affected Scope:** L94 (Global Constraints, Stream RBAC)
*   **Loop status:** Reopens N-1. The sentence was written by a round-1 fix (N-1).
*   **Discrepancy Description:** \"The stream accepts events only at `event.policy_epoch == auth.policy_epoch`\" is stated as existing behaviour. `EventNotification` has no `policy_epoch` field (`crates/foundation/src/lib.rs:242-250`). `spawn_scoped_event_receiver` filters on `(tenant_id, app_instance_id)` and the allowed contracts, and it closes on the eviction signal `epoch > auth_epoch` (`crates/bin/gateway/src/backend.rs:271-316`, guard at `:298`). The sentence restates `CODING_STANDARDS.md` §1 (\"must match `event.policy_epoch == auth.policy_epoch`\") as if the code implemented it. The second citation stops one line short: the comparison is on `foundation/src/lib.rs:472`.
*   **Rationale:** An implementer told to "keep" the rule would look for a field that does not exist, and the plan claims a control the code lacks.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by reading all cited lines and `CODING_STANDARDS.md:8`. The standard and the code disagree. Wave 5 does not change stream RBAC, so the plan records the requirement and the implemented mechanism separately. The gap itself is outside Wave 5's owned paths and goes on the follow-up list (N-2). The glossary term is *Principal Policy Epoch* (`GLOSSARY.md:75-77`).
*   ***Proposed Edit:***
    *   Location 1: Global Constraints, line 94 — replace
        Change: - **Stream RBAC (`CODING_STANDARDS.md` §1):** Keep per-subscriber filtering by `(tenant_id, app_instance_id)` and `FORCE RLS`-visible contracts in `PgGatewayBackend::spawn_scoped_event_receiver`. `CODING_STANDARDS.md` §1 also requires exact *Principal Policy Epoch* matching on long-lived streams. The implemented mechanism is the eviction guard: a higher epoch for the same principal closes the stream immediately (`crates/bin/gateway/src/backend.rs:298`, `crates/foundation/src/lib.rs:469-472`). `EventNotification` carries no `policy_epoch` field. Wave 5 changes none of this.
*   **Resolution (2026-12-16):** applied.

## 🟡 Majors

### [Issue M-1] [`design + zoom-out`] - Severity: Major
*   **Title:** The count rule in public `lint_sql` breaks `forma lint-sql`
*   **Affected Scope:** L56 (Non-Goals), L547 (Task 5 Step 3)
*   **Loop status:** Reopens A-1 for placement. The rule was written by a round-1 fix.
*   **Discrepancy Description:** L547 puts the `stmts.len() != 1` violation into `lint_sql`. `lint_sql` is public and re-exported (`crates/forma/src/lib.rs:13`). `forma lint-sql <file.sql>` lints whole multi-statement files through it (`crates/forma/src/bin/forma.rs:98-114`; `0516` §:93 ratifies the subcommand). Every multi-statement file would fail. L56 promises no behaviour change beyond tighter validation.
*   **Rationale:** The fix trades one defect for a regression in a ratified subcommand.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified: callers are `package.rs:58-92`, `bin/forma.rs:101`, `lib.rs:320-335`, and `crates/conformance/tests/static_dag_and_purity.rs:433`. The strict rule belongs to the single-field paths. `lint_check_expr` is itself single-expression by contract, so tightening it is consistent.
*   ***Proposed Edit:***
    *   Location 1: Task 5 Step 3 — resolved by the B-1 edit
        Change: The single-statement rule lives in the private `parse_single_statement`, called by `lint_check_expr` and by the `sql_body` lint in `compile_ir`. `lint_sql` is unchanged. The regression test is the first bullet of the `linter.rs` test block in B-1.
*   **Resolution (2026-12-16):** applied.

### [Issue M-2] [`codebase-details + implementation-readiness + structural`] - Severity: Major
*   **Title:** The line 533 test input cannot yield the asserted text
*   **Affected Scope:** L533 (Task 5 Step 1, test 4)
*   **Loop status:** Reopens A-1 for the test text.
*   **Discrepancy Description:** `lint_check_expr("domain.x.check", "true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` wraps the input as `SELECT true); …`. The stray `)` makes sqlparser return `Err(Expected: end of statement, found: )` (`sqlparser-0.53.0/src/parser/mod.rs:431-433`). `lint_sql` takes its `Err` branch, and the detail starts with `sqlparser failed to parse SQL`. The asserted substring never appears.
*   **Rationale:** The input is rejected, so this is a wrong expectation, not a security gap.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Executed in the probe: with the stray `)` the result is `Err`; without it the result is `Ok` with 2 statements.
*   ***Proposed Edit:***
    *   Location 1: Task 5 Step 1, line 533 — resolved by the B-1 edit
        Change: The replacement lists both inputs with the detail each one produces: `true; ALTER TABLE …` (2 statements) and `true); ALTER TABLE …` (parser error).
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, item 1.

### [Issue M-3] [`codebase-details + implementation-readiness + structural`] - Severity: Major
*   **Title:** `mod tests` is cited in three files that have none
*   **Affected Scope:** L492 (Task 5 Files), L530 (Task 5 Step 1)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** `crates/forma/src/{linter.rs,package.rs,ir.rs}` have no `#[cfg(test)]` module. The crate's only one is in `crates/forma/src/lib.rs:38-39`, which is outside Task 5's owned paths. The plan gives one test name for three candidate files.
*   **Rationale:** The implementer must choose a host file, and one choice leaves the write boundary.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by grep: the only `cfg(test)` in `crates/forma/src` is at `lib.rs:38`. Private functions such as `parse_single_statement` are reachable only from a test module inside their own file, which settles the host.
*   ***Proposed Edit:***
    *   Location 1: Task 5 Files, line 492 — replace
        Change: - Test: `crates/bin/dba-ops/src/main.rs` (`mod tests`); `crates/forma/src/{linter.rs,package.rs,ir.rs}` (one new `#[cfg(test)] mod tests` block at the end of each owned file: linter cases in `linter.rs`, `compile_ir` cases in `package.rs`, validation cases in `ir.rs`). `crates/forma/src/lib.rs` is not edited.
    *   Location 2: Task 5 Step 1, line 530 — resolved by the B-1 and M-14 edits
        Change: The intro line becomes a bullet with indented children and states that each file gains its own test block.
*   **Resolution (2026-12-16):** applied.

### [Issue M-4] [`implementation-readiness`] - Severity: Major
*   **Title:** `is_bare_pg_type` needs a regex the crate cannot compile as planned
*   **Affected Scope:** L109 (Global Constraints), L504, L549 (Task 5)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** The plan specifies a regex. `pgaaf-forma` declares no `regex` dependency (`crates/forma/Cargo.toml:10-17`), and that file is not in the owned paths. `regex 1.13.2` is in `Cargo.lock` only transitively. The implementer must choose between a new dependency and a hand-written matcher.
*   **Rationale:** An open decision, and a new dependency would touch `Cargo.lock`, `cargo-deny`, and A7's dependency hygiene.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by grep: no `regex` in `crates/forma`, `crates/foundation`, `crates/core-axioms`, `crates/bin/dba-ops`, or the workspace dependencies. The matcher is small enough to write by hand. A reviewer checked that every shipped `pg_type` passes the regex.
*   ***Proposed Edit:***
    *   Location 1: Task 5 Step 3 — new bullet after the `pg_type` bullet
        Change:   - `is_bare_pg_type(s: &str) -> bool` is a hand-written scanner in `ir.rs` with no new dependency. `crates/forma/Cargo.toml` and `Cargo.lock` are not edited for it. It trims `s`, strips one trailing `[]`, and splits the rest on ASCII whitespace. Each part is an identifier (`[a-z_]`, then `[a-z0-9_]*`), optionally followed by one group `(n)` or `(n,m)`. `n` and `m` are digit runs, and at most one space follows the comma. A part may also be that group alone, as in `character varying (160)`. At least one part must remain. Any other byte fails.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, item 5.

### [Issue M-5] [`codebase-details + implementation-readiness + style`] - Severity: Major
*   **Title:** The return type of `DesktopClient::execute_command_raw` is ambiguous
*   **Affected Scope:** L335, L347 (Task 3 Files, Interfaces), L361, L380 (Task 3 Step 4)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** "`DesktopClient::{execute_query_raw, execute_command_raw}` returning `RawQueryResult`" reads as one return type for two methods. The TUI twin returns `CommandCallResult` (`crates/surfaces/tui/src/client.rs:225-229`). The desktop crate already defines `CommandCallResult` with `DesktopState::apply_command_result(&CommandCallResult)` (`crates/surfaces/desktop-slint/src/client.rs:37-42`, `src/lib.rs:85`). `RawQueryResult` is also listed under *Modify* for the desktop client although the crate has no such type (zero matches).
*   **Rationale:** The implementer must pick a type, and the wrong pick loses the existing `apply_command_result` path.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by reading both clients. `RawQueryResult` in the TUI has three fields (`tui/src/client.rs:49-54`). The desktop crate gets an identical one.
*   ***Proposed Edit:***
    *   Location 1: Task 3 Files, line 335 — replace
        Change: - Modify: `crates/surfaces/desktop-slint/src/client.rs` (`DesktopClient`, new `RawQueryResult`)
    *   Location 2: Task 3 Interfaces, line 347 — replace
        Change:   - `DesktopClient::execute_query_raw(&self, contract_id: &str, after_token: Option<CausalToken>) -> Result<RawQueryResult, String>` and `DesktopClient::execute_command_raw(&self, contract_id: &str, payload: &Value) -> Result<CommandCallResult, String>`. `RawQueryResult` is new and mirrors the TUI type (`crates/surfaces/tui/src/client.rs:49-54`): `#[derive(Debug, Clone)] pub struct RawQueryResult { pub payload: Value, pub observed_token: Option<CausalToken>, pub policy_epoch: Option<i64> }`. Both result types are re-exported from `lib.rs`.
*   **Resolution (2026-12-16):** applied.

### [Issue M-6] [`implementation-readiness + style`] - Severity: Major
*   **Title:** The `selected-command` sync rule contradicts itself
*   **Affected Scope:** L382–383, L387–388 (Task 3 Step 4)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** `sync_to_window(&self, window)` "never writes `selected-command`", yet "only `select_schema` and `toggle_command_bar` write `selected-command`". Those are `&mut self` state methods with no window access (`crates/surfaces/desktop-slint/src/lib.rs:125`). `apply_discovery` "recomputes `selected_command`" without a rule. "Rebuilds the `discovered-commands` model only when the list differs from the one last synced" needs a place to store the last-synced list, which is not given.
*   **Rationale:** Three rules cannot all hold, and two needed values have no owner.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The resolution is a precedence rule tied to the one state that matters: whether the bar is open. Closed bar: the selection is not user-edited, so sync may write it. Open bar: draft preservation forbids it.
*   ***Proposed Edit:***
    *   Location 1: Task 3 Step 4, lines 382–383 — replace the two state-method bullets
        Change:   - `recompute_commands(&mut self)` is shared by `apply_discovery` and `select_schema`. It rebuilds `discovered_commands` for the active schema, sorted by `contract_id`. It keeps `selected_command` when that value is still present, else takes the first command, else sets `""`.
          - `apply_discovery` stores `operations`, computes `discovered_schemas` via `envelope.discovered_schemas()`, leaves `active_schema` unchanged, and sets `status_message = "No visible schemas"` when that list is empty. Otherwise it falls back to `discovered_schemas[0]` when `active_schema` (`"desk"` by default) is absent. It then calls `recompute_commands`.
          - `select_schema` updates `active_schema`, resets `show_command_bar = false`, and calls `recompute_commands`.
    *   Location 2: Task 3 Step 4, lines 387–388 — replace
        Change:   - `sync_to_window` projects the new properties to `LedgerDeskWindow`. It always writes `active-schema`, `discovered-schemas`, `generic-headers`, `generic-rows`, and `show-command-bar`. While `show_command_bar` is `false`, it also rebuilds the `discovered-commands` model and writes `selected-command`, but only when the list differs from `self.synced_commands`. It then copies the list into `synced_commands`. Slint resets `current-index` to 0 on every model change (not verified against the Slint source in this workspace). While `show_command_bar` is `true`, it writes none of `command-payload-json`, `selected-command`, or `discovered-commands`. Those are user-edited window state at that moment. `DesktopState` gains `pub synced_commands: Vec<String>` (default empty).
*   **Resolution (2026-12-16):** applied.

### [Issue M-7] [`codebase-details + design + implementation-readiness + style + zoom-out`] - Severity: Major
*   **Title:** The release-window fixture expires on 2027-01-01 and turns gate `G6` red
*   **Affected Scope:** L568, L620, L675 (Task 5 Step 3, Task 6 Step 1)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** `--channel` selects on `rw.active_during @> pg_catalog.clock_timestamp()` (L568; `active_during tstzrange`, `sql/kernel/04_atelier_app.sql:123, 427-433`). The fixture publishes `[2026-01-01 00:00:00+00,2027-01-01 00:00:00+00)` (L675). The plan is dated 2026-12-15. From 2027-01-01 the run fails with "no active release window", 17 days after the plan date. `publish_release` runs no currency check (`04_atelier_app.sql:509-514`).
*   **Rationale:** A time bomb in the gate that proves the deployment loop.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The Wave 4 precedent uses fixed windows only for overlap tests (`wave4_consumer_apps.rs:504-537`). A far-future upper bound needs no clock arithmetic in the test.
*   ***Proposed Edit:***
    *   Location 1: Task 6 Step 1, test 3, release bullet — applied in the consolidated replacement under M-19
        Change: Publish `active_during` as `"[2020-01-01 00:00:00+00, 9999-01-01 00:00:00+00)"`. The window cannot expire.
*   **Resolution (2026-12-16):** applied.

### [Issue M-8] [`implementation-readiness`] - Severity: Major
*   **Title:** The harness prerequisite omits building the PG 19 image
*   **Affected Scope:** L598 (Task 6 Interfaces)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** The plan gives only `docker compose … up -d --wait`. The compose file references `pgaaf/postgres19-plpgsql-check:19.0-2.11.1`, a locally built image (`infra/pg19-harness/docker-compose.yml:3`). On a clean workstation the command fails. CI builds the image first (`.github/workflows/ci.yml:42-46`).
*   **Rationale:** Task 6 cannot start on a clean machine.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified in both files.
*   ***Proposed Edit:***
    *   Location 1: Task 6 Interfaces, line 598 — replace the last sentence
        Change: Build the image first, then start the harness: `docker build -f infra/pg19-harness/Dockerfile.pg19 -t pgaaf/postgres19-plpgsql-check:19.0-2.11.1 infra/pg19-harness`, then `docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait`. The compose file references that locally built image (`docker-compose.yml:3`). CI builds it the same way (`.github/workflows/ci.yml:42-46`).
*   **Resolution (2026-12-16):** applied.

### [Issue M-9] [`codebase-details + implementation-readiness + style`] - Severity: Major
*   **Title:** Task 6 test 1 and test 2 fixtures are left to the implementer
*   **Affected Scope:** L604, L607, L608–609, L613–614, L672 (Task 6 Step 1)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** The plan does not say which TOML is the "valid TOML", what creates "the project created above", which TOML hosts the hostile `sql_body`, what `b3zl.create_bead` takes, or which roles the JWT needs for `run_smoke --schema atelier`. The `INVENTORY_*` constants are declared under test 3 only. `b3zl.create_bead` needs `b3zl_operator` and takes `{"label","owner"}` (`wave4_consumer_apps.rs:671-684`). The `desk` smoke creates a work item and needs `desk_operator`. The `atelier` smoke lists projects and needs `atelier_viewer` or `atelier_author` (`forma/atelier/models/atelier.toml:45`).
*   **Rationale:** Open authoring decisions in the tests that prove the gates.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by reading `run_smoke` (`crates/surfaces/tui/src/client.rs:568-644`: `create_work_item`, then `subscribe_events`) and the Wave 4 precedent.
*   ***Proposed Edit:***
    *   Location 1: Task 6 Step 1, test 1 — after the first bullet add
        Change:    - The valid TOML is `INVENTORY_MANIFEST_TOML` + `INVENTORY_MODELS_TOML` (declared once at the top of the file, shared with test 3). Create the project and revision through `register_inventory_revision`. The hostile TOML is `INVENTORY_MODELS_TOML` with the `list_items.sql_body` replaced by the hostile body.
    *   Location 2: Task 6 Step 1, test 1, SSE bullet — replace `b3zl.create_bead` mentions with
        Change: `b3zl.create_bead` with payload `{"label":"wave5-bead","owner":"alice"}`. The author JWT already carries `b3zl_operator`.
    *   Location 3: Task 6 Step 1, test 2, line 614 — replace
        Change:    - Mint one JWT with roles `["desk_operator", "atelier_viewer"]`. The `desk` smoke creates a work item. The `atelier` smoke lists projects. Run `pgaaf_surface_tui::run_smoke` with `schema: None` (`desk`) and with `schema: Some("atelier".into())` against the live gateway with that bearer token. Assert `PGAAF_TUI_SMOKE_OK` and the matching `active_schema`.
    *   Location 4: Task 6 Step 1, test 3, line 672 — applied in the consolidated replacement under M-19
        Change: The constants move to the top of the file and test 3 names the shared helper.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, item 6.

### [Issue M-10] [`codebase-details + design + implementation-readiness + structural + style + zoom-out`] - Severity: Major
*   **Title:** Six deviations from the tickets and from 0523 are implemented but never declared
*   **Affected Scope:** L75–76 (File Structure), L192, L213, L220 (Task 1), L346 (Task 3), L490, L687 (Task 5, Task 6)
*   **Loop status:** New in round 2, except the scope part, which reopens the round-1 doc-sync fix.
*   **Discrepancy Description:** The plan declares two deviations (L346, L687) and implements six more. (1) `S-1031` and `S-1038` Seam 1 require gateway unit tests of `403 Forbidden`; the plan tests the `roles_allow` predicate and defers the `403` to live Task 6. (2) 0523 §4.3 names `verify_atelier_revision_forma`; the plan adds `preview_atelier_revision_forma` over a new helper. (3) `S-1035` owns `crates/bin/dba-ops/**` only; Task 5 also edits `crates/forma/src/{linter,package,ir}.rs` and `Cargo.lock`. (4) `S-1036` owns only the new test file; Task 6 also edits `.github/workflows/ci.yml`. (5) `S-1034` and 0523 `q3` do not mention stream termination on `401`/`403`/`409`. (6) L57 argues against a dedup because those files "sit outside every Wave 5 ticket's owned paths", while Tasks 5 and 6 write outside theirs. L722 extends `OWNS` but not the tickets.
*   **Rationale:** A per-ticket executor with a scope guard conflicts on Task 5, and fresh agents meet a mismatch against the tickets.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Each deviation is defensible. `verify_contract_roles` is a PostgreSQL query (`crates/bin/gateway/src/backend.rs:191-231`). `verify_atelier_revision_forma` is a free function (`registry.rs:407`), not the method `S-1031` names. The compiler is where author SQL must stop. The fix is one declared list. Linear writes stay operator-gated.
*   ***Proposed Edit:***
    *   Location 1: Alternatives Considered — new subsection after the table (line 126)
        Change: ### Declared deviations from the tickets and `0523`

        - `S-1031` and `S-1038` Seam 1 ask for a gateway unit test of `403 Forbidden`. `verify_contract_roles` is a PostgreSQL query (`crates/bin/gateway/src/backend.rs:191-231`). Task 1 unit-tests the role predicate `registry::roles_allow`. Task 6 test 1 proves the `403` live.
        - `0523` §4.3 names `verify_atelier_revision_forma`. It is a free function (`crates/bin/gateway/src/registry.rs:407`), not a method of `AtelierDomainModule` as `S-1031` says. Task 1 adds `preview_atelier_revision_forma`, and both share one internal helper.
        - `S-1033` names the callback `invoke-generic-command`. The plan uses `run-generic-command` (Task 3).
        - `S-1035` owns `crates/bin/dba-ops/**`. Task 5 also hardens `crates/forma/src/{linter.rs,package.rs,ir.rs}` and `Cargo.lock`, because the compiler is where author SQL must stop.
        - `S-1036` owns `crates/conformance/tests/wave5_interactive_atelier.rs`. Task 6 also wires `.github/workflows/ci.yml` and performs the doc-sync.
        - `S-1034` and `0523` `q3` do not mention stream termination on `401`/`403`/`409`. Task 4 adds it, and a route test pins it (N-2).
        - `0523` §4.5, `b3zl` half: Task 6 test 3 proves the exact-SHA short-circuit only.

        Operator action before execution: add a one-line scope note to `S-1031`, `S-1033`, `S-1035`, and `S-1036` in Linear. Linear writes are operator-gated.
*   **Resolution (2026-12-16):** applied.

### [Issue M-11] [`codebase-details + implementation-readiness + structural + style`] - Severity: Major
*   **Title:** The doc-sync edits files outside every Files block and `OWNS`, and two tasks own it
*   **Affected Scope:** L69–76 (File Structure), L346 (Task 3), L590–593 (Task 6 Files), L718–726 (Task 6 Step 4)
*   **Loop status:** Reopens N-5. The doc-sync list was written by a round-1 fix (N-5).
*   **Discrepancy Description:** Task 6 Step 4 edits `0513`, `GLOSSARY.md`, and `GATES.md`, and Task 3 L346 also edits `0523` and ticket `S-1033`. None of the documents is in a task's Files block or in the Owned Paths table. `GATES.md` `OWNS` holds neither `0513` nor `GLOSSARY.md`, and the `OWNS` additions at L722 omit them. The text of the three glossary entries is not given. `0508:135` says packages are applied "exclusively through `crates/bin/dba-ops migrate apply`", which the new command invalidates.
*   **Rationale:** This contradicts "Disjoint file ownership for parallel subagent execution" (L67) and the write allowlist.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified: `GATES.md:3` lists `0523` but not `0513`, `0508`, or `GLOSSARY.md`. One owner, Task 6, is enough, because the rename lands after Task 3 and the glossary needs the terms the plan defines.
*   ***Proposed Edit:***
    *   Location 1: File Structure table, Task 6 row, Owned Paths — append
        Change: , `docs/05-architecture/{0523-wave5-interactive-surfaces-and-atelier-loop-decisions,0513-wave2-hypermedia-web-ui-and-ratatui-tui,0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations}.md`, `GLOSSARY.md`, `.unlazy/wave5-interactive-atelier/GATES.md`
    *   Location 2: Task 6 Files — insert after line 592
        Change: - Modify (doc-sync, Step 4): `docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md` (§4.2), `docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md` (§2.2), `docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md` (§5), `GLOSSARY.md`, `.unlazy/wave5-interactive-atelier/GATES.md`
    *   Location 3: Task 3 Interfaces, line 346 — replace the last sentence
        Change: Doc-sync: Task 6 Step 4 updates `0523` §4.2 and ticket `S-1033` to `run-generic-command`.
    *   Location 4: Task 6 Step 4, lines 718–726 — replace
        Change: Doc-sync before closing (Task 6 owns all of it):
        - Update `0523` §4.2 and ticket `S-1033` from `invoke-generic-command` to `run-generic-command`.
        - Note in `0513` §2.2 that `EventSource` now takes `?schema=`.
        - In `0508` §5, extend \"Apply packages exclusively through `crates/bin/dba-ops migrate apply`\" with \"or `migrate apply-atelier` for a verified `Atelier` revision\".
        - Update `.unlazy/wave5-interactive-atelier/GATES.md`:
          - Add `crates/forma/src/{linter,package,ir}.rs`, `Cargo.lock`, `.github/workflows/ci.yml`, `GLOSSARY.md`, `docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md`, and `docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md` to the `OWNS` list. `0523` is already listed.
          - Retitle `G1` to \"…preview unit tests and the RBAC role predicate pass\".
          - Note on `G6` that the Step 4 run of `wave4_b3zl_vocabulary_isolation_from_core` satisfies its vocabulary clause.
        - Add three entries to `GLOSSARY.md`. Each must keep `wave4_b3zl_vocabulary_isolation_from_core` green:
          - **Schema Switcher**: The control in the `TUI`, `Desktop-Slint`, and `Web` surfaces that selects which discovered schema the live view shows. _Avoid_: app picker, workspace switcher.
          - **Forma Preview Seam**: The `SurfaceBackend::preview_forma_revision` method that compiles and 3VL-lints an `Atelier` revision in memory before an author registers it. _Avoid_: dry run, validate endpoint.
          - **Atelier Deployment Pull**: `dba-ops migrate apply-atelier`, which reads a verified `Atelier` revision over an RLS-enforced connection and applies its DDL over a separate role. _Avoid_: remote apply, revision sync.
        - File the follow-up tickets listed in N-2.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, item 7.

### [Issue M-12] [`codebase-details + design + implementation-readiness + zoom-out`] - Severity: Major
*   **Title:** `TuiState::new` and `from_json_array` migrations are unspecified, and `command_prompt` has no owner
*   **Affected Scope:** L96 (Global Constraints), L256, L277–282 (Task 2 Step 3), L309 (Task 2 Step 4)
*   **Loop status:** Reopens A-20 for the constructor text.
*   **Discrepancy Description:** `TuiState::new(schema_version, policy_epoch)` has no envelope parameter, and `DiscoveryEnvelope` has no `Default` (`crates/foundation/src/lib.rs:97-104`). The plan gives no constructor rule. Existing tests call `TuiState::new("3.1", 42)` at three sites and the three-argument `GenericAppView::from_json_array` at one (`crates/surfaces/tui/src/lib.rs:48, 102, 190, 209`). They will not compile, yet L282 says the existing tests pass. "The rebuilt view carries over an open `command_prompt`" has no owner: the four-argument constructor has no access to the previous view.
*   **Rationale:** Three open decisions, and a claimed property the design cannot deliver.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Keeping both existing signatures removes the breakage without a `Default`. Moving `command_prompt` from the view to `TuiState` gives the carry-over a trivial owner: state is not rebuilt, views are. It also makes M-13 possible.
*   ***Proposed Edit:***
    *   Location 1: Task 2 Interfaces, Produces — insert before `CommandPromptState`
        Change:   - `TuiState` gains `pub active_schema: String` (default `"desk"` in `TuiState::new`), `pub envelope: DiscoveryEnvelope`, and `pub command_prompt: Option<CommandPromptState>`. `TuiState::new(schema_version, policy_epoch)` keeps its two arguments. It builds `DiscoveryEnvelope { schema_version, surface: "tui".into(), policy_epoch, operations: Vec::new(), error_catalog: Vec::new() }`.
          - `TuiState::authorized_commands(&self, schema: &str) -> Vec<DiscoveredOperation>` returns the envelope's operations with `op.schema == schema && op.primitive == "command"`, sorted by `contract_id`.
          - `TuiState::open_command_prompt(&mut self) -> bool` sets `command_prompt = Some(SelectCommand { commands, selected: 0, error: None })` from `authorized_commands(&active_schema)` and returns `true`. When that list is empty, it leaves `None` and returns `false`.
    *   Location 2: Task 2 Step 3, lines 277–282 — replace
        Change: - Extend `GenericAppView` with two fields and one method:
          - `#[serde(default)] pub authorized_commands: Vec<DiscoveredOperation>` and `#[serde(default)] pub discovered_schemas: Vec<String>`.
          - `GenericAppView::from_json_array(schema, list_contract_id, payload)` keeps its three arguments. It projects JSON through `pgaaf_foundation::json_to_generic_table`.
          - `GenericAppView::apply_envelope(&mut self, envelope: &DiscoveryEnvelope)` fills both lists: operations with `op.schema == self.schema && op.primitive == "command"`, sorted by `contract_id`, and `envelope.discovered_schemas()`. `run_interactive` calls it after every rebuild. The existing three-argument test call (`crates/surfaces/tui/src/lib.rs:209`) compiles unchanged.
        - `TuiState` gains `pub envelope` and `pub command_prompt`. Existing `TuiState::new("3.1", 42)` call sites (`crates/surfaces/tui/src/lib.rs:48, 102, 190`) compile unchanged. `render`'s footer appends `[Tab] switch` only when `state.envelope.discovered_schemas().len() > 1`. It appends `[c] command` only when `!state.authorized_commands(&active_schema).is_empty()`. A test envelope without commands keeps every existing `60x20` `LedgerDesk` test green.
    *   Location 3: Global Constraints, line 96 — replace
        Change:   - TUI: `command_prompt` lives on `TuiState`, so a rebuild never discards it. While it is `Some`, a delta updates `causal_token` and `sse_status` only and skips the view rebuild.
    *   Location 4: Task 2 Step 4, SSE filtering bullet — delete the last sentence ("After any rebuild, the rebuilt view carries over an open `command_prompt`.".)
        Change: The Global Constraints line above now owns that rule.
    *   Location 5: Task 2 Step 1 — new test after test 2
        Change:    - `tui_open_command_prompt_is_a_no_op_without_authorized_commands`: with a viewer-only envelope, `state.open_command_prompt()` returns `false` and leaves `command_prompt == None`. With an operator envelope it returns `true` and sets `SelectCommand` (Review Focus #2).
*   **Resolution (2026-12-16):** applied.

### [Issue M-13] [`codebase-details`] - Severity: Major
*   **Title:** `c` is a no-op on `desk`: an undeclared deviation, misattributed to `S-1032`
*   **Affected Scope:** L306–307 (Task 2 Step 4)
*   **Loop status:** Reopens A-20 for this sentence.
*   **Discrepancy Description:** L306 says "`c` is a no-op on `desk` … `S-1032` scopes the picker to non-`desk`". 0523 §4.1 gates `[c]` only on "when `DiscoveryEnvelope` authorizes at least one command for the active schema" (`0523:107`). `S-1032` says the same and never limits the picker to non-`desk`. A `desk_operator` has three authorized `desk` commands (`crates/bin/gateway/src/registry.rs:154-158`).
*   **Rationale:** The plan narrows a locked decision without declaring it and cites the ticket for a scope the ticket does not contain.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Two resolutions exist. A: implement the locked decision, `[c]` on every schema when authorized. B: keep the no-op and declare it as a deviation from 0523 §4.1. A is recommended. With `command_prompt` on `TuiState` (M-12) it removes a special case instead of adding a declaration. Comment on this item to choose B.
*   ***Proposed Edit:***
    *   Location 1: Task 2 Step 4, lines 306–307 — replace the two bullets
        Change:     - `c` opens the prompt on every schema, `desk` included. It calls `state.open_command_prompt()`, which is a no-op when the active schema has no authorized command. 0523 §4.1 and `S-1032` gate the picker on authorization only. On `desk`, a `desk_operator` gets `desk.create_work_item`, `desk.assign_work_item`, and `desk.reserve_slot` (`crates/bin/gateway/src/registry.rs:154-158`).
    *   Location 2: Task 2 Step 1, test 1 — append
        Change:  Also render a `TuiState` whose envelope holds `desk.create_work_item` with `active_schema = "desk"`: the footer shows `[c] command`. With a viewer-only envelope it does not.
*   **Resolution (2026-12-16):** applied.

### [Issue M-14] [`structural`] - Severity: Major
*   **Title:** Three numbered test items render inside the preceding paragraph
*   **Affected Scope:** L267–268 (Task 2 Step 1), L360–361 (Task 3 Step 1), L530–537 (Task 5 Step 1)
*   **Loop status:** New in round 2. The CLI one predates round 1; the other two came with round-1 fixes.
*   **Discrepancy Description:** Each "In … `mod tests`:" line is an unindented paragraph, and the numbered item that follows does not start with `1`. CommonMark lets only a list that starts with 1 interrupt a paragraph. Item 6 (CLI), item 3 (desktop client), and test 4 with its six assertions lose their list membership. For L530–537 the assertions detach into a separate top-level list.
*   **Rationale:** The test specifications are the part executors follow, and two of them are the only place a test is named.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Confirmed by rendering with pandoc (`-f gfm`) and by checking leading whitespace in the plan, the pre-prose-pass backup, and the as-reviewed backup. The prose pass did not cause it.
*   ***Proposed Edit:***
    *   Location 1: Task 2 Step 1, lines 267–268 — replace with a bullet and an indented child
        Change: - In `crates/bin/cli/src/main.rs` `mod tests`, add:
          - `cli_parses_tui_schema_flag`: `Cli::try_parse_from(["pgaaf", "tui", "--schema", "atelier", "--smoke"])` yields `Commands::Tui { smoke: true, title: None, schema: Some("atelier".into()) }`.
    *   Location 2: Task 3 Step 1, lines 360–361 — replace with one bullet
        Change: - In `crates/surfaces/desktop-slint/src/client.rs` `mod tests`, extend the mock gateway test to exercise `DesktopClient::execute_query_raw("catalog.list_items", Some(after))` and `DesktopClient::execute_command_raw("catalog.create_item", &json!({"sku":"CAT-1"}))`. Verify the `X-Pg-After-Token` and UUIDv7 `Idempotency-Key` headers.
    *   Location 3: Task 5 Step 1, lines 530–537 — resolved by the B-1 edit
        Change: The replacement is a bullet with nested children at 2, 4, and 6 spaces.
*   **Resolution (2026-12-16):** applied.

### [Issue M-15] [`comprehension + style`] - Severity: Major
*   **Title:** Review Focus pins and the line 319 claim overstate test coverage
*   **Affected Scope:** L143–144, L146 (Review Focus #2, #3, #5), L319 (Task 2 Step 4), L613–614 (Task 6 test 2)
*   **Loop status:** Reopens N-2 for the L319 sentence.
*   **Discrepancy Description:** Each "Pinned in Tasks …" claim names coverage the listed tests do not provide. #2: the TUI `[c]` ignore and the Desktop toggle ignore are untested. #3: "must not trigger a list re-query" is untested for TUI and Desktop; L264 and L358 test the predicate only. #5: "occupied target schema with a different SHA" is in no test. L319: "Task 6 pins delta delivery" is false. Test 2 asserts the smoke marker and `active_schema` only, and `run_smoke` aborts the SSE task with `sse_event_received: false` (L316–318). `S-1038` story 8 asks for TUI SSE delivery to be verified automatically.
*   **Rationale:** The document tells the reader that failure modes are proven where they are not.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The cheap pins are added where a pure function can carry them (`open_command_prompt`, `toggle_command_bar`, `occupancy_outcome`, a live TUI SSE delta). The event-loop wiring stays unpinned and is said to be.
*   ***Proposed Edit:***
    *   Location 1: Review Focus #2, parenthetical — replace
        Change: *(Pinned in Tasks 2 and 3: `render_generic_app` and `render` omit the hint, and `TuiState::open_command_prompt` and `DesktopState::toggle_command_bar` leave the controls closed.)*
    *   Location 2: Review Focus #3, parenthetical — replace
        Change: *(Pinned at the predicate and route level in Tasks 2, 3, and 4: `sse_refresh_decision`, `sse_matches_active_schema`, and the `/web/events?schema=` route test. Task 6 test 2 pins live TUI delta delivery for `atelier`. The event-loop wiring in `run_interactive` and `pgaaf-desktop.rs` has no automated test.)*
    *   Location 3: Review Focus #5, parenthetical — replace
        Change: *(Pinned in Tasks 5 and 6: `occupancy_outcome` covers the three ledger outcomes, and Task 6 test 3 runs the different-SHA refusal live.)*
    *   Location 4: Task 2 Step 4, line 319 — replace
        Change:   - Non-`desk` smoke proves discovery, the list query, and SSE subscription acceptance only. Task 6 test 2 pins delta delivery separately through `TuiClient::subscribe_events`.
    *   Location 5: Task 6 Step 1, test 2 — append
        Change:    - Open `TuiClient::subscribe_events("all", tx)` for the same JWT. Run `atelier.create_project` as `atelier_author`. Within 10 s, the first `SseMessage::Delta` payload satisfies `sse_refresh_decision(&payload, "atelier") == Refresh`.
    *   Location 6: Task 3 Step 1, test 1 — append
        Change:  Under the read-only `catalog` envelope, `state.toggle_command_bar()` leaves `show_command_bar == false`.
    *   Location 7: Task 5 Step 1, test 3 — append
        Change:    - `occupancy_outcome(Ok(()), true)` and `occupancy_outcome(Ok(()), false)` return `AlreadyApplied`. `Err(HashMismatch { .. })` returns `Err` containing `"already deployed with package_sha256"`. `Err(MissingMigration { .. })` with `schema_exists == false` returns `Proceed`. `Err(MissingMigration { .. })` with `schema_exists == true` returns `Err` containing `"exists without a runtime.schema_migrations row"`. `Err(QueryFailed(e))` returns `Err(e)`.
    *   Location 8: Task 6 Step 1, test 3, negatives — applied in the consolidated replacement under M-19
        Change: Negative (v) is the different-SHA refusal.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, item 8.

### [Issue M-16] [`style`] - Severity: Major
*   **Title:** Slint cell elision is written as a present, tested property
*   **Affected Scope:** L135 (Risks & Limits), L143 (Review Focus #2)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** "Slint applies cell text elision (`overflow: elide`), so cell text never overflows into adjacent cells" uses the present tense for a tested property. `crates/surfaces/desktop-slint/ui/app.slint:1-182` contains no `overflow` property. The elision is introduced at L373, and no Task 3 test asserts it.
*   **Rationale:** An unimplemented, untested addition is presented as an existing guarantee.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The ratatui half of the same cell is accurate (`crates/surfaces/tui/src/ui.rs:552-554`).
*   ***Proposed Edit:***
    *   Location 1: Risks & Limits, Wide-schema rendering, Mitigation cell — replace the last sentence
        Change: Task 3 Step 3 adds cell text elision (`overflow: elide`) on Slint header and row cells. No automated test asserts the rendered elision. Inspect wide cells in the GUI lane.
    *   Location 2: Review Focus #2 — replace "(with Slint cell elision)" with
        Change: (Desktop: elision is added in Task 3 Step 3)
*   **Resolution (2026-12-16):** applied.

### [Issue M-17] [`design + structural + style`] - Severity: Major
*   **Title:** "In Progress before work starts" and the git gate sit in the last task
*   **Affected Scope:** L14 (preamble), L111, L712–716 (Task 6 Step 4)
*   **Loop status:** Reopens N-5 for placement.
*   **Discrepancy Description:** "Move `S-1031`–`S-1036` to `In Progress` before work starts" sits in the last step of the last task. An agent executing task by task reads it after the work is done. The rule is `docs/agents/issue-tracker.md` §3 item 3. L14 mandates `superpowers:subagent-driven-development`, which commits per task, while the git write gate appears only at L111 and in Task 6.
*   **Rationale:** Two rules that must apply before Task 1 are stated after Task 6.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Both rules are correct where they stand for a reader of the whole plan. A task-scoped reader needs them in the preamble.
*   ***Proposed Edit:***
    *   Location 1: Preamble blockquote, line 14 — append
        Change:  Before Task 1, move `S-1031`–`S-1036` to `In Progress` in Linear (`docs/agents/issue-tracker.md` §3). Do not run `git add`, `git commit`, or `git push` between tasks without explicit operator authorization, even when the sub-skill proposes commits.
    *   Location 2: Task 6 Step 4, line 716 — replace
        Change: Tracker closeout (`docs/agents/issue-tracker.md` §3): post a one-sentence decision comment on each of `S-1031`–`S-1036` and close it. The tickets moved to `In Progress` before Task 1 (preamble).
*   **Resolution (2026-12-16):** applied.

### [Issue M-18] [`codebase-details + design + zoom-out`] - Severity: Major
*   **Title:** The occupancy probe re-implements `pgaaf_strata::verify_schema_hash`
*   **Affected Scope:** L103 (Global Constraints), L501, L552–556, L563, L568 (Task 5)
*   **Loop status:** New in round 2. The probe was written by a round-1 fix.
*   **Discrepancy Description:** The plan writes a new query with three outcomes. `pgaaf_strata::verify_schema_hash` runs the same newest-row query with the same three outcomes (`crates/strata/src/lib.rs:285-317`: `Ok`, `MissingMigration`, `HashMismatch`), and `dba-ops` already depends on `pgaaf-strata` (`crates/bin/dba-ops/Cargo.toml:8`). Two wording defects ride along. L103 says "any `runtime.schema_migrations` row … with a different `package_sha256`", but the probe reads the newest row only. L563 says "`b3zl` and the other compiled `DomainModule` schemas" are not reserved, while `desk` and `atelier` are compiled and reserved. Design adds: a schema that exists without a ledger row passes as greenfield, and `CREATE SCHEMA IF NOT EXISTS` adopts it.
*   **Rationale:** Duplicated logic in the one command that guards production DDL.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by reading `crates/strata/src/lib.rs:262-317` and the dependency. The `pg_namespace` check closes the adoption gap with one query.
*   ***Proposed Edit:***
    *   Location 1: Global Constraints, line 103 — replace
        Change:   - Refuse an occupied `target_schema`: its newest `runtime.schema_migrations` row carries a different `package_sha256`. Decide this before opening the migration transaction. This probe, not the reserved list, covers `b3zl`, which keeps exact-SHA re-apply possible.
    *   Location 2: Task 5 Interfaces, line 501 — replace `pick_release_revision(windows: &[(Uuid, String)], channel: &str)` with
        Change: `pick_release_revision(revision_ids: &[Uuid], channel: &str)`. The SQL already filters by channel (`:568`), so the second tuple element was a re-filter.
    *   Location 3: Task 5 Step 3, lines 552–555 — replace
        Change:   - Before `BEGIN;`, outside the DDL transaction, run the occupancy check through `pgaaf_strata::verify_schema_hash(client, &schema, &package_sha256)` (`crates/strata/src/lib.rs:285-317`). `dba-ops` already depends on `pgaaf-strata`. Map its result with the pure `occupancy_outcome(result, schema_exists)`:
            - `Ok(())` short-circuits to `Ok(format!("dba-ops migrate apply ok: schema={schema} sha256={package_sha256} (already applied)"))` without executing any unit. `crates/forma` emits `CREATE DOMAIN` and entity `CREATE TABLE` without `IF NOT EXISTS`.
            - `Err(SchemaHashError::HashMismatch { actual, .. })` fails closed with `Err(format!("schema '{schema}' is already deployed with package_sha256 {actual}; in-place upgrades are deferred to M8.1"))`.
            - `Err(SchemaHashError::MissingMigration { .. })` proceeds only when `schema_exists` is `false`. `schema_exists` comes from `SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname = $1)`. Otherwise the run fails closed with `Err(format!("schema '{schema}' exists without a runtime.schema_migrations row"))`. `CREATE SCHEMA IF NOT EXISTS` would otherwise adopt it.
            - `Err(SchemaHashError::QueryFailed(e))` fails closed with `e`.
    *   Location 4: Task 5 Step 3, line 563 — replace
        Change: - `b3zl` is a compiled `DomainModule` schema and is deliberately not reserved. `desk` and `atelier` are reserved. The occupancy check refuses a different digest for `b3zl`, which keeps exact-SHA re-apply possible.
    *   Location 5: Task 5 Step 3, numbered step 4 — replace `SELECT rw.revision_id, rw.channel FROM` with `SELECT rw.revision_id FROM` and `pick_release_revision(&rows, &ch)` with `pick_release_revision(&ids, &ch)`
        Change: Consistent with the new signature.
    *   Location 6: Task 6 Step 1, test 3, negative (iii) — applied in the consolidated replacement under M-19
        Change: The second project registers its own copy of the TOML, so the read path finds the revision.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, item 9.

### [Issue M-19] [`design`] - Severity: Major
*   **Title:** The author-DDL trust model has no alternatives row and allows a superuser `--dsn`
*   **Affected Scope:** L104 (Global Constraints), L113–126 (Alternatives), L128–138 (Risks & Limits), L566, L676–682 (Task 5, Task 6)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** The Alternatives table never evaluates the author-DDL safety design. L104 allows a superuser `--dsn`. The generated units interleave `SET LOCAL ROLE` and `RESET ROLE` (`crates/forma/src/codegen_sql.rs:83, 96-107, 377, 388`), so an injected `RESET ROLE;` runs as the session user, and with a superuser DSN the blast radius is the cluster. The "member of both roles" profile is never exercised: Task 6's positive apply uses the harness superuser DSN only (`crates/conformance/src/lib.rs:16-17`).
*   **Rationale:** The one command that runs untrusted DDL has neither a stated alternative nor a tested least-privilege path.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Adopted: the alternatives row, a non-superuser `--dsn` rule for `apply-atelier` only, and a live apply through a least-privilege login role. The profile keeps `INHERIT` (the default), because unit 01 runs `CREATE SCHEMA … AUTHORIZATION` and unit 03 runs `GRANT CREATE ON SCHEMA` as the session user. Declined, recorded in the Risks row: a post-DDL catalog fence over five system catalogs and a `--dry-run` flag. Both are `M8.1` work.
*   ***Proposed Edit:***
    *   Location 1: Global Constraints, line 104 — replace the first sentence
        Change: Apply DDL only via `--dsn`: a non-superuser, non-bypassrls login role that is a member of both `pgaaf_migration_owner` and `pgaaf_kernel_exec`.
    *   Location 2: Task 5 Step 3, `cmd_migrate_apply_atelier` — new numbered step before the `--dsn` connect
        Change: Before `BEGIN;`, assert on `--dsn`: `NOT rolsuper AND NOT rolbypassrls` on `pg_catalog.pg_roles WHERE rolname = current_user`. Assert that `pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')` and `pg_has_role(current_user, 'pgaaf_kernel_exec', 'MEMBER')` are both `true`. Error string: `--dsn must be a non-superuser, non-bypassrls login role that is a member of both pgaaf_migration_owner and pgaaf_kernel_exec`. An injected `RESET ROLE;` runs as the session user, so a superuser session would turn any breakout into cluster-wide DDL. `migrate apply --package DIR` keeps its current behaviour.
    *   Location 3: Alternatives Considered — new row after *Occupied schema*
        Change: | Author-DDL safety (`q4`) | Compile-time validation classes + full-input parse + non-superuser `--dsn` | PostgreSQL-side validation cannot run `pgaaf-forma`. A post-DDL catalog fence needs a snapshot and diff of five system catalogs (deferred to `M8.1`). Deferring `apply-atelier` to `M8.1` leaves the authoring loop without a deployment proof. |
    *   Location 4: Risks & Limits — new rows after *Direct-operator binding ceiling*
        Change: | **Residual author-DDL surface** | The validation classes cover the IR string fields listed in Task 5 Step 3. A splice point added later needs a class and a test row. | The coverage test fails on any unclassified field. Signed revisions, a separate approver role, and a catalog fence stay in `M8.1`. |
        | **Compiler-version skew** | `package_sha256` covers `COMPILER_VERSION` plus the IR, not the emitted SQL (`crates/forma/src/ir.rs:9`, `:594-601`). A gateway and a `dba-ops` from different builds disagree on a stored revision. | The mismatch fails closed as `forma_ir_sha256 mismatch`. Ship both binaries from one workspace build. |
    *   Location 5: Task 6 Step 1, test 3 — consolidated replacement (lines 616–620, the `INVENTORY_*` placement at line 672, and the negatives at lines 678–681)
        Change:    - Bind the direct PG session (the operator prerequisite of Global Constraints):
             1. Connect to PG 19 as `pgaaf_direct_operator` and query `SELECT SYSTEM_USER`. It returns `<auth_method>:<identity>` for password auth and the bare identity under `trust` or `peer`. Seed the queried value.
             2. On the admin client, run the administrator binding statement from Global Constraints with that value as `$4`. `pgaaf_direct_operator` has only `SELECT` on the table (`sql/kernel/02_runtime_schema.sql:67-68`, precedent `crates/conformance/tests/tier1_axioms.rs:386-400`).
             3. The binding maps the direct PG session to `(tenant_id, app_instance_id, principal_id)` under `A2` `FORCE RLS`.
           - Declare `INVENTORY_MANIFEST_TOML` and `INVENTORY_MODELS_TOML` once at the top of the file. Tests 1 and 3 share them. Register the fixture as `atelier_author` through one helper, `register_inventory_revision(&env, &author_jwt) -> (Uuid, Uuid)` (precedent `crates/conformance/tests/wave4_consumer_apps.rs:409-456, 504-518`):
             - `POST /v3/commands/atelier.create_project` with `{"slug":"inventory","title":"Inventory","target_schema":"inventory"}` -> `202`.
             - `POST /v3/commands/atelier.register_revision` with `{"project_id","version_label":"0.1.0","manifest_toml":INVENTORY_MANIFEST_TOML,"models_toml":INVENTORY_MODELS_TOML}` -> `202` with `forma_ir_sha256`.
             - `POST /v3/commands/atelier.publish_release` with `{"project_id","revision_id","active_during":"[2020-01-01 00:00:00+00, 9999-01-01 00:00:00+00)","channel":"stable"}` -> `202`. The gateway casts the text to `tstzrange` (`crates/bin/gateway/src/registry.rs:637`). The window cannot expire.
           - (The two TOML blocks stay as they are.)
           - Create the apply login role on the admin client: `CREATE ROLE pgaaf_apply_operator LOGIN PASSWORD '<operator password>' NOSUPERUSER NOBYPASSRLS;`, then `GRANT pgaaf_migration_owner, pgaaf_kernel_exec TO pgaaf_apply_operator;`. Drop the role at the end of the test. Every positive apply uses this role's DSN for `--dsn`.
           - Invoke `pgaaf-bin-dba-ops` via `Command::new(env!("CARGO")).args(["run", "-q", "-p", "pgaaf-bin-dba-ops", "--", "migrate", "apply-atelier", ...])`.
           - Assert `--channel missing` fails non-zero before mutating the database (Review Focus #5).
           - Assert five negative spawns. Each exits non-zero and leaves the `runtime.schema_migrations` row count unchanged (Review Focus #5):
             - (i) `--atelier-dsn` = superuser DSN -> stderr contains `non-superuser`.
             - (ii) `--dsn` = superuser DSN -> stderr contains `non-superuser`, before any DDL.
             - (iii) A second project whose `target_schema` is `catalog`. It registers its own copy of the `INVENTORY_*` TOML, so the revision is visible to its read path. `apply-atelier` fails with stderr containing `does not match`, before any `--dsn` connect.
             - (iv) `--project` = a project created in another tenant and app instance (a second `atelier_author` JWT) -> non-zero exit with `not found or not visible under FORCE RLS`, before any `--dsn` connect.
             - (v) After the positive apply: register a second `inventory` revision with the `stock` default changed to `"1"` and run `--revision`. It exits non-zero with `already deployed with package_sha256`, before any DDL.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, items 10, 11 and 16.

### [Issue M-20] [`design`] - Severity: Major
*   **Title:** `parse_operation_args` splits on every comma, yet `numeric(12,2)` is a legal type
*   **Affected Scope:** L168, L184, L203 (Task 1), L283–288 (Task 2 Step 3)
*   **Loop status:** New in round 2, at the scope of the round-1 hoisting fix.
*   **Discrepancy Description:** `discover_surface` returns `pg_get_function_identity_arguments`, such as `p_price numeric(12,2)` (`sql/kernel/02_runtime_schema.sql:377`). The parser the plan hoists splits on each comma (`crates/surfaces/web/src/views.rs:255`). It yields the phantom arguments `p_price numeric(12` and `2)`. The result is bogus prompts and coercions and a gateway `400`. This affects the Web surface today. Wave 5 builds the typed TUI prompt on the same function.
*   **Rationale:** The plan declares `numeric(12,2)` legal in M-4's matcher and then mishandles it in the shared parser.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified by reading `views.rs:255-279`. The fix belongs in the foundation helper, where the function now lives.
*   ***Proposed Edit:***
    *   Location 1: Task 1 Step 3, `parse_operation_args` bullet — append
        Change:  It splits the argument list on top-level commas only: parenthesis depth `0` and outside single quotes. `p_price numeric(12,2)` stays one argument. `crates/surfaces/web/src/views.rs:255` splits on every comma today.
    *   Location 2: Task 1 Step 1, test bullet for `parse_operation_args` — append
        Change:  Also `parse_operation_args("(p_price numeric(12,2), p_label character varying (160))")` yields `[{ name: "price", sql_type: "numeric(12,2)" }, { name: "label", sql_type: "character varying (160)" }]`.
*   **Resolution (2026-12-16):** applied.

### [Issue M-21] [`comprehension + implementation-readiness + style`] - Severity: Major
*   **Title:** The operator-binding prerequisite has no procedure and no diagnostic
*   **Affected Scope:** L105 (Global Constraints), L138 (Risks & Limits), L567, L570 (Task 5 Step 3), L616–619 (Task 6 test 3)
*   **Loop status:** New in round 2.
*   **Discrepancy Description:** The prerequisite is stated: the `--atelier-dsn` session's `SYSTEM_USER` must already be bound in `runtime.principal_bindings.system_user_dn`. No procedure, command, or link says how an operator obtains that binding outside the test's one-off superuser insert. Without it every Atelier read returns zero rows, and "failing closed if absent" surfaces as "project has no target_schema" (`ensure_target_schema(None, ..)`), which misleads in the cross-tenant negative case.
*   **Rationale:** The workflow cannot be run from this document alone, and its most likely failure has the wrong error.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified: no command writes the table. The table has six columns and `system_user_dn` is `UNIQUE` (`sql/kernel/02_runtime_schema.sql:31-40`). The only precedent is the admin INSERT at `crates/conformance/tests/tier1_axioms.rs:392-400`. Wave 5 adds no binding command, so the plan states the administrator statement and names the failure.
*   ***Proposed Edit:***
    *   Location 1: Global Constraints, line 105 — replace
        Change:   - Operator prerequisite: the `--atelier-dsn` session's `SYSTEM_USER` value must already be bound in `runtime.principal_bindings` to the deploying `(tenant_id, app_instance_id, principal_id)`. Without that binding, every Atelier read returns zero rows under `FORCE RLS`. Wave 5 adds no binding command. An administrator runs this once, as `pgaaf_migration_owner` (policy `principal_bindings_migration_owner`): `INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) VALUES ($1, $2, $3, $4, ARRAY['atelier_viewer']::text[]) ON CONFLICT (system_user_dn) DO UPDATE SET tenant_id = EXCLUDED.tenant_id, app_instance_id = EXCLUDED.app_instance_id`. `$4` is `SELECT SYSTEM_USER` on the `--atelier-dsn` session. The Tier 1 tests seed the same statement (`crates/conformance/tests/tier1_axioms.rs:392-400`). `role_grants` lists the roles the binding grants.
    *   Location 2: Task 5 Step 3, numbered step 3 — replace "(failing closed if absent)" with
        Change: When the row is absent, fail closed with `project {id} not found or not visible under FORCE RLS; confirm that the --atelier-dsn SYSTEM_USER is bound in runtime.principal_bindings`. The same text applies to an absent revision row.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, items 12 and 16.

### [Issue M-22] [`comprehension`] - Severity: Major
*   **Title:** `DomainModule` is undefined and defined by itself
*   **Affected Scope:** L23, L52, L84, L103, L126, L563, L687
*   **Loop status:** New in round 2. Comprehension gaps are not contested.
*   **Discrepancy Description:** The Terms entry defines *Consumer app* as "a first-party schema compiled as a `DomainModule`", which uses the undefined term as its own definition. The `A4`/`A5` distinction it carries is what the uncompiled-schema constraint (L83–86), the occupancy exemption (L103, L563), and the `inventory` `404` assertions (L684) depend on.
*   **Rationale:** A fresh reader cannot check the stated scope of anything that turns on compiled versus discovered.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The trait exists at `crates/bin/gateway/src/registry.rs:41`; `LedgerDeskDomainModule`, `AtelierDomainModule`, and `B3zlDomainModule` implement it and `DomainRegistry::default_registry` registers them (`:86-93`).
*   ***Proposed Edit:***
    *   Location 1: Terms — new entry after *Consumer app* (full text in N-3)
        Change: > - `DomainModule`: the trait a compiled first-party schema implements for the gateway (`crates/bin/gateway/src/registry.rs:41`). An implementation is generated Rust plus its `Decide` logic, registered in `DomainRegistry`. `desk`, `atelier`, and `b3zl` each have one. `A4` means execution through one. A schema without one is discoverable (`A5`) but not executable.
*   **Resolution (2026-12-16):** applied.

### [Issue M-23] [`comprehension`] - Severity: Major
*   **Title:** `DiscoveryEnvelope::default_list_query` is never defined
*   **Affected Scope:** L239, L302, L314, L341, L455, L462 (Tasks 2, 3, 4)
*   **Loop status:** New in round 2. Comprehension gaps are not contested.
*   **Discrepancy Description:** The method decides which table a read-only schema view shows and what `run_smoke` and `handle_web_events` query. It is not in Task 1's Produces list and is never defined. The reader cannot tell how the default list query is chosen or when it is `None`. L462 uses `default_list_query("atelier")` and L471 uses `atelier.list_projects` without saying they are the same thing.
*   **Rationale:** Every read-only surface depends on a selection rule the document never states.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The method exists at `crates/foundation/src/lib.rs:109`: first zero-argument non-resource query, then first zero-argument query, then first non-resource query, `None` if none. `atelier.list_projects` has `params = []` (`forma/atelier/models/atelier.toml:43-51`).
*   ***Proposed Edit:***
    *   Location 1: Terms — new entry (full text in N-3)
        Change: > - `DiscoveryEnvelope::default_list_query(&self, schema) -> Option<&DiscoveredOperation>`: an existing method of `pgaaf-foundation` (`crates/foundation/src/lib.rs:109`), not a Wave 5 addition. It returns the schema's first zero-argument non-resource query, then its first zero-argument query, then its first non-resource query. It returns `None` when the schema has none. For `atelier` it is `atelier.list_projects`. For `desk` it is `desk.list_work_items`.
    *   Location 2: Task 4 Step 3, line 462 — replace `default_list_query("atelier")` with
        Change: `default_list_query("atelier")` (which is `atelier.list_projects`)
*   **Resolution (2026-12-16):** applied.

### [Issue M-24] [`comprehension + style`] - Severity: Major
*   **Title:** `sidecar` is undefined and "applied separately" is vague
*   **Affected Scope:** L548–549, L571 (Task 5 Step 3), L503 (Task 5 Interfaces)
*   **Loop status:** New in round 2. Comprehension gaps are not contested.
*   **Discrepancy Description:** `sidecar` is undefined. Two hardening checks say they "cover domain, column, sidecar, and each `ParamDef`", and L571 says `04_migrations/` holds "four-phase sidecar scripts". The reader cannot tell whether these are one concept. L571 does not say what applies `01_expand`, `02_backfill`, `03_converge`, and `04_contract`, when, or whether skipping them is safe for a greenfield deploy.
*   **Rationale:** The stated scope of the hardening cannot be checked, and the reader cannot tell whether an `apply-atelier` result is a complete deployment.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified: `SidecarDef { attribute, pg_type, default, check, … }` at `crates/forma/src/ir.rs:127-138`; `cmd_migrate_apply` excludes `04_migrations/` too (`crates/bin/dba-ops/src/main.rs:86-90`); `dba-ops backfill --script` runs one script under `SET LOCAL ROLE pgaaf_migration_owner` (`:205-223`); `0508` §:332 assigns backfill to `dba-ops backfill`.
*   ***Proposed Edit:***
    *   Location 1: Terms — new entry (full text in N-3)
        Change: > - *Sidecar*: an entity attribute that lives in its own `migration_staging.<entity>__<attribute>` table (`SidecarDef`, `crates/forma/src/ir.rs:127-138`). Compiling a package that declares one also emits `04_migrations/<entity>__<attribute>_<phase>.sql` scripts.
    *   Location 2: Task 5 Step 3, numbered step 7 — replace the parenthetical
        Change: (`04_migrations/` holds four-phase sidecar scripts: `01_expand`, `02_backfill`, `03_converge`, `04_contract`. `cmd_migrate_apply` excludes them too, `crates/bin/dba-ops/src/main.rs:86-90`. Wave 5 packages declare no sidecars, so `apply-atelier` generates none, and its result is the complete deployment for such packages. An operator applies a sidecar script by hand with `dba-ops backfill --dsn DSN --script FILE`.)
*   **Resolution (2026-12-16):** applied.

## 🟢 Nit bundles

### [Issue N-1] [`implementation-readiness + style + zoom-out`] - Severity: Nit
*   **Title:** Task 1–4 interface details left open
*   **Affected Scope:** L164–168, L213 (Task 1), L290 (Task 2), L390 (Task 3), L448–469 (Task 4)
*   **Loop status:** Bundle, PROPOSE FIX. Sources: implementation-readiness-2-13, -15, -18, -19, -21; zoom-out-2-13, -16, -17.
*   **Discrepancy Description:** Six small decisions are left to the implementer. DTO derives are unstated. The internal compile-and-check helper has no return shape. The inline command prompt panel has no layout, prompt text, or key rule for `Tab`, `r`, `Up`, and `Down`. The desktop refresh helper names only the `404` case. The zero-JS path and the inline script are only partly specified. `json_to_generic_table` relies on an implicit Cargo feature. Status detection on `Err(String)` is unspecified.
*   **Rationale:** Each is cheap to state now and expensive to guess later, because four tasks consume these helpers.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The script draft below keeps the five behaviours, the 2,048-byte cap, and the exact `EventSource('/web/events?schema='` substring.
*   ***Proposed Edit:***
    *   Location 1: Task 1 Interfaces, lines 164–165 — append
        Change:  `FormaPreviewRequest` derives `Debug, Clone, PartialEq, Eq, Serialize, Deserialize`, with `#[serde(default)]` on `expected_sha256`. `FormaPreviewResult` and `CommandArgSpec` derive the same six, like `DiscoveredOperation` (`crates/foundation/src/lib.rs:80`).
    *   Location 2: Task 1 Interfaces, line 170 (`json_to_generic_table`) — replace the header-order sub-bullet
        Change:     - Headers are the union of keys across all object rows, collected into a `BTreeSet<String>`. The order is lexicographic by construction, not by a Cargo feature. This changes today's first-seen order for heterogeneous rows (`crates/surfaces/tui/src/ui.rs:83-92`). No existing test pins that order.
    *   Location 3: Task 1 Step 4, line 213 — replace the first sentence
        Change: - In `registry.rs`, add the internal helper `fn compile_and_check(manifest_toml: &str, models_toml: &str, expected_sha256: &str) -> Result<(FormaPackage, String), FormaPreviewResult>`. It runs `FormaIR::load_from_toml_strings` and `FormaPackage::compile_ir`. It returns `Ok((pkg, computed_sha))` when `expected_sha256` is empty or equals the computed digest. Otherwise it returns `Err(result)` with the structured result. `verify_atelier_revision_forma` maps `Err(result)` to its existing error. `preview_atelier_revision_forma` returns the `Result`.
    *   Location 4: Task 2 Step 3 — new bullet after the `render_generic_app` bullet
        Change: - The prompt panel is a `Paragraph` with `Constraint::Length(3)` between the table and the footer. The table keeps `Constraint::Min(4)` (`crates/surfaces/tui/src/ui.rs:307`). `SelectCommand` lists one command per row and marks the selected row with `>`. `InputArgs` shows `[{contract_id}] {arg name} ({sql_type}): {input}` and the `error` on the row below in red. Inside `InputArgs`, `Tab`, `r`, `Up`, and `Down` change nothing: every key except `Esc`, `Backspace`, and `Enter` appends its `Char`. Test: `generic_app_view_renders_open_prompt_at_60x20` renders an open `InputArgs` prompt and clips no footer token.
    *   Location 5: Task 3 Step 4, `bin/pgaaf-desktop.rs` — replace the shared-helper bullet
        Change:   - Extract `async fn refresh_active_schema(client: &DesktopClient, state: &mut DesktopState)`, used by bootstrap, SSE delta refresh (only when `sse_matches_active_schema` is `true`), `on_refresh_requested`, `on_select_schema`, and post-command refresh. Error rule: `404` sets `status_message` to the problem detail and keeps the rows (uncompiled module). `401` and `403` set `status_message` to the error text and `revoked = true`. `409` sets `revoked = true` and `revoked_reason`. Any other error sets `status_message` to the error text.
    *   Location 6: Task 4 Step 3, `handle_web_events` second bullet — replace
        Change:   - Read `?schema=` as `Option<String>`. A missing value and a blank value both mean `"desk"`. Call `state.backend.discover(&auth, "web", 3, "all")` upfront for every request. Return `404 Not Found` when `!envelope.discovered_schemas().contains(&schema)`.
    *   Location 7: Task 4 Step 3, `handle_atelier_preview` — replace the last two sub-bullets
        Change:     - Otherwise build the page through `render_atelier_app_page(backend, auth, preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>) -> Result<Response, SurfaceError>`. `handle_web_app` uses the same helper with `preview: None`. The helper runs `discover`, checks the schema, runs `default_list_query(schema)`, and renders `render_generic_app_page`. A discovery error returns `problem_response`. A `404` on the list query passes `query_error`. Any other list-query error returns `problem_response`.
            - The helper preserves the submitted TOML inputs and pre-fills the `atelier.register_revision` dialog's `manifest_toml`/`models_toml` textareas with the same draft.
    *   Location 8: Task 4 Step 4, `INLINE_JS` bullet — append
        Change:  Required text (about 950 bytes):

        ```js
        if(!('commandForElement' in HTMLButtonElement.prototype)){import('https://esm.run/invokers-polyfill');}
        const schema=encodeURIComponent(document.body.dataset.schema||'desk');
        const es=new EventSource('/web/events?schema='+schema);
        const swap=(id,e)=>{const el=document.getElementById(id);if(el)el.innerHTML=e.data;};
        es.addEventListener('board',e=>swap('board-region',e));
        es.addEventListener('app',e=>swap('app-region',e));
        es.addEventListener('state',e=>swap('state-strip',e));
        es.addEventListener('revoked',e=>{const b=document.getElementById('revoked-banner');if(b){b.innerHTML=e.data;b.hidden=false;}es.close();});
        const f=document.getElementById('atelier-preview-form'),r=document.getElementById('atelier-preview-result');
        if(f&&r)f.addEventListener('submit',e=>{e.preventDefault();fetch(f.action,{method:'POST',body:new URLSearchParams(new FormData(f)),headers:{'X-Requested-With':'fetch'}}).then(x=>x.text().then(t=>{if(x.ok)r.innerHTML=t;else r.textContent=t;})).catch(()=>f.submit());});
        ```
    *   Location 9: Task 2 Step 4 and Task 3 Step 4 — status detection rule
        Change: Detect `404` and `409` on the `Err(String)` text with `starts_with("HTTP 404")` and `starts_with("HTTP 409")`. The text is `HTTP {status} {title}: {detail}` (`crates/surfaces/tui/src/client.rs:557-564`). Do not use `contains`, which the existing `:720` does.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, item 13.

### [Issue N-2] [`codebase-details + design + zoom-out`] - Severity: Nit
*   **Title:** Task 1, 4, 5, and 6 precision, and the follow-up list
*   **Affected Scope:** L138 (Risks), L162, L176 (Task 1), L451–454 (Task 4), L562 (Task 5), L607, L680 (Task 6), L726 (Handoff)
*   **Loop status:** Bundle, PROPOSE FIX. Sources: zoom-out-2-6, -7, -8, -10, -11; design-2-15, -16 (residual), -17; codebase-details-2-23.
*   **Discrepancy Description:** L451–454 terminates the Web stream on `401`/`403`/`409`, where every error is skipped today (`crates/surfaces/web/src/router.rs:547-564`). No Step 1 test pins it. L162 says Task 1 consumes `verify_atelier_revision_forma`, while L213 routes it through a new helper. A third inline copy of the role predicate stays at `backend.rs:496-497`. `roles_allow` and `preview_atelier_revision_forma` are `pub` only for tests. L607 asserts that no frame arrives without a bounded wait. The preview cap is below the `/v3/commands` default body limit. L726 files a ticket for arg parsing only.
*   **Rationale:** Small undeclared changes and one follow-up list that forgets four deferrals this round relies on.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** The stream termination is kept: a dead session must not keep a stream open. It is declared (M-10) and pinned. The 256 KiB note and the follow-up tickets record what Wave 5 deliberately leaves open, including the B-5 gap.
*   ***Proposed Edit:***
    *   Location 1: Task 4 Step 1 — new test 5
        Change: 5. `web_events_terminates_with_revoked_on_401_and_409`: a `MultiSchemaBackend` whose `execute_query` returns `401` makes `GET /web/events?schema=catalog` emit one `event: revoked` and then end. The same holds for `409`. An error with any other status skips the tick and keeps the stream open.
    *   Location 2: Task 1 Interfaces, line 162 — replace
        Change: - Consumes: `pgaaf_forma::{FormaIR, FormaPackage}`. Task 1 changes `crate::registry::verify_atelier_revision_forma` to use the new helper and extends `PgGatewayBackend::verify_contract_roles`.
    *   Location 3: Task 1 Interfaces, lines 175–176 — replace `pub fn` with
        Change: `pub(crate) fn` for both `preview_atelier_revision_forma` and `roles_allow`. Only `backend.rs` calls them. The unit tests live in `registry.rs` and reach private items.
    *   Location 4: Task 1 Step 4, line 213 — append
        Change:  The contract filter at `backend.rs:496-497` also calls `roles_allow`, so no inline copy of the predicate remains.
    *   Location 5: Risks & Limits, *Preview CPU concurrency*, Mitigation cell — append
        Change:  The `256 KiB` cap is below the `/v3/commands` default body limit. A larger revision can be registered but not previewed.
    *   Location 6: Task 6 Step 1, test 1, SSE bullet — replace "Assert that no `event: app` and no `event: board` frame arrives before the `atelier` command" with
        Change: Wait 1 s after opening the stream and after each unrelated command. Then assert that no `event: app` and no `event: board` frame has arrived before the `atelier` command.
    *   Location 7: Task 6 Step 4, last bullet (follow-up tickets) — applied in the M-11 replacement; final text
        Change: - File the follow-up tickets: delegate `cli`, `mcp`, and `http` arg parsing to `pgaaf-foundation`; consolidate the `MockIdp`/`Wave4Env` harness copies; deduplicate the `TuiClient`/`DesktopClient` wrappers; align `CODING_STANDARDS.md` §1 with the implemented eviction guard, or implement per-event epoch matching; correct the crate counts in `README.md` (`README.md:5, 15, 32` say 17 crates, `forbid` in all, and 16 headless members; the workspace has 19 crates, 18 headless members, and one `deny`).
*   **Resolution (2026-12-16):** applied.

### [Issue N-3] [`codebase-details + comprehension + design + style`] - Severity: Nit
*   **Title:** Terms a fresh reader needs
*   **Affected Scope:** L2, L23–30, L45 (preamble, Terms, Problem Statement)
*   **Loop status:** Bundle, PROPOSE FIX. Sources: comprehension-2-7…-22; style-2-11, -12, -13, -16, -26, -27, -36; codebase-details-2-16; design-2-9. Reopens N-1 for the line 45 sentence.
*   **Discrepancy Description:** The comprehension reviewer paraphrased the whole plan correctly and still could not place sixteen terms. They are `M7`/`S-1026`, `B3ZL`, the Apply Gate "realization" and "orphan", "`Strata` deployments", `/swarm`, `G7`, the tenant triple, `pgaaf_kernel_exec`, the Forma field names, `verify_schema_hash`, "SQL unit", `tier` versus "Tier 1", the `<OPERATOR_MTLS_DSN>` placeholder, the `/web/commands/…` route, and *Atelier Deployment Pull*. Four statements are also inaccurate. `primitive` has four kinds, not two. `SurfaceBackend` is not called by every surface. `X-Pg-After-Token` is the request header, not the carrier of `observed_token`. "The raw client helpers already exist" holds for the TUI only.
*   **Rationale:** Comprehension gaps are not contested: a fresh reader could not follow the document.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Every definition below is taken from the repository. `B3ZL` has no expansion anywhere in the repository, so none is invented. `/swarm` is not among the installed skills on this workstation (checked `~/.zcode/skills`, `~/.agents/skills`, `~/.config/agents/skills`).
*   ***Proposed Edit:***
    *   Location 1: Problem Statement, line 45 — replace the last clause
        Change: although the `TUI` already has `GenericAppView` and raw client helpers, which `Desktop-Slint` lacks (Task 3 adds them).
    *   Location 2: Problem Statement, line 46 — replace the first clause's ending
        Change: …for `desk`, leaving `/web/apps/{schema}` pages without live `app`-region refreshes. A `desk` delta still injects the `desk` state strip into those pages today (`crates/surfaces/web/src/views.rs:14, 432`).
    *   Location 3: Terms — replace the *Consumer app* entry
        Change: > - *Leaf Surface Crate*: a zero-DB-driver surface crate under `crates/surfaces/*` that depends only on `pgaaf-foundation` (`A7`). *Consumer app*: a first-party schema compiled as a `DomainModule` (`atelier`, `b3zl`). `desk` (`LedgerDesk`) is the *Reference Domain*, the zero-coupling schema that proves the axioms (`GLOSSARY.md`).
    *   Location 4: Terms — replace the `SurfaceBackend` entry
        Change: > - `SurfaceBackend`: the `#[async_trait]` in `pgaaf-foundation` that the in-process surfaces (`web`, `http`, `mcp`, `a2ui`) call. TUI and Desktop go through their `TuiClient`/`DesktopClient` HTTP wrappers (the \"raw\" methods) and never touch the trait.
    *   Location 5: Terms — replace the `DiscoveryEnvelope` entry
        Change: > - `DiscoveryEnvelope` (`A5`): the versioned result of `discover_surface()` listing only contracts the caller's `FORCE RLS` roles can see. Each `operations[]` entry carries `contract_id`, `schema`, `primitive` (`command`, `query`, `event`, or `policy`; `sql/kernel/02_runtime_schema.sql:260`), and `args`.
        > - `DiscoveryEnvelope::default_list_query`: see M-23.
        > - `DomainModule`: see M-22.
        > - *Sidecar*: see M-24.
    *   Location 6: Terms — replace the causal-token entry
        Change: > - Causal token: the `(TLI, LSN)` watermark (`GLOSSARY.md`). `RawQueryResult.observed_token` carries it from the `X-Pg-Observed-Token` response header. `X-Pg-After-Token` is the request header that sends it back (`crates/foundation/src/lib.rs:16-18`).
    *   Location 7: Terms — replace the Apply Gate entry
        Change: > - Apply Gate 1 asserts `count(runtime.contract_metadata) == count(runtime.v_contract_realization)`. The view lists each contract next to its resolved function. An *orphan* is a contract row without one. Apply Gate 2 asserts `plpgsql_check_function` reports zero errors for `plpgsql` functions in `runtime` and the target schema.
    *   Location 8: Terms — new entries at the end of the block
        Change: > - `M7`: the Linear milestone for Wave 5. `S-1026`: its Wayfinder map ticket and the parent of `S-1031`–`S-1036` (initiative `I-2`). `M8` and `M8.1` are the two milestones after it.
        > - `B3ZL`: the first-party consumer app in schema `b3zl` (`0522`). The repository does not expand the name.
        > - *Atelier Deployment Pull*: `dba-ops migrate apply-atelier`. It reads a verified `Atelier` revision over an RLS-enforced connection and applies its DDL over a separate role.
        > - *Strata deployments*: deployments that use `pgaaf-strata` for transport. `ADR-044` forbids requiring a `Forma` runtime service in them (`docs/03-research/0304-v2-adr-survival-and-elimination-matrix.md:181`). The plan keeps that rule as: no `Forma` runtime daemon in `crates/strata`.
        > - `/swarm`: the operator's parallel-dispatch command named in `0523` §5. It is not among the installed skills on the authoring workstation. `superpowers` subagents are the fallback.
        > - `G7`: the full headless workspace test suite, the static `A4`/`A7`/`A8` DAG conformance, `clippy -D warnings`, and `cargo-deny`. `G8`: the STE lint of `0523`.
        > - `(tenant_id, app_instance_id, principal_id)`: the RLS and stream-scoping key. A tenant is the data-isolation boundary. An app instance is one deployment of the product for that tenant. A principal is one authenticated user or operator in it.
        > - `pgaaf_migration_owner`: the `NOLOGIN` role that owns the kernel tables. `pgaaf_kernel_exec`: the `NOLOGIN` role that owns the generated `SECURITY DEFINER` command routines. Generated units switch to each with `SET LOCAL ROLE` (`crates/forma/src/codegen_sql.rs:83, 388`).
        > - Forma fields: `check` is a boolean SQL expression that becomes `CHECK (…)`. `generated_virtual` is a column's `GENERATED ALWAYS AS (…) VIRTUAL` expression. `default` is a column or parameter `DEFAULT`. `set_columns` is the `column -> SQL expression` map a command applies to its target row.
        > - `pgaaf_strata::verify_schema_hash` compares the newest `runtime.schema_migrations` row for a schema with the digest compiled into the gateway. Gateway start fails when they differ (`crates/strata/src/lib.rs:285-317`).
        > - *SQL unit*: one generated `.sql` file of a compiled package: `01_domains.sql`, `02_tables_rls.sql`, `03_routines_metadata.sql`, and any `04_migrations/*.sql` (`0508` §5).
        > - `tier` is the fourth `discover` argument and is `"all"` in Wave 5. `mcp_tier` (`core`, `extended`, `hidden`) is a per-contract visibility flag. Neither is *Tier 1*, the live-database conformance tier.
        > - `--atelier-dsn <OPERATOR_DSN>`: TLS through `connect_checked` (`sslmode=verify-full` off loopback). Client certificates are not required.
        > - `POST /web/commands/{contract_id}`: the Web form route for cookie sessions (`crates/surfaces/web/src/router.rs:46`).
    *   Location 9: Task 3 Interfaces, line 341 — replace "`SurfaceBackend` HTTP/SSE wire contract" with
        Change: the gateway HTTP/SSE wire contract
    *   Location 10: Non-Goals, line 54 — replace "Wave 2 `TuiClient`/`DesktopClient`" with
        Change: `TuiClient`/`DesktopClient` (`desktop-slint` is a Wave 3 surface, `0502:58`)
    *   Location 11: Task 5 Interfaces, line 497 — replace `<OPERATOR_MTLS_DSN>` with
        Change: `<OPERATOR_DSN>`
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, item 16.

### [Issue N-4] [`codebase-details + implementation-readiness + structural + style + zoom-out`] - Severity: Nit
*   **Title:** Calibration and plan hygiene
*   **Affected Scope:** L78, L128, L132, L134, L176, L355, L426, L453, L467, L556, L562, L687, L694–710 (several sections)
*   **Loop status:** Bundle, PROPOSE FIX. Sources: implementation-readiness-2-14; style-2-14, -15, -21, -22, -23, -24, -31, -32, -33, -34, -37; codebase-details-2-15, -18, -19; structural-2-8, -9, -14, -15, -16 (heading rename), -18.
*   **Discrepancy Description:** Thirteen statements are imprecise or misplaced. The heading is *Risks & Limits*, not the standard's *Risks & Mitigations*. Task 6 uses a "Step 2b" and has no verify-failure step. The `G6` mapping on L78 disagrees with L701. The `Run:` label is missing before one fence. The `AboutSlint` assertion cites the wrong Review Focus. L687 cites a line range that covers only the seed. L176 cites the negated predicate as "verbatim". L134 lists two of five statements that lack `IF NOT EXISTS`. L556 states an inferred behaviour as fact. L132 names no bound. Three dependency-behaviour claims carry no evidence pointer. L46 understates today's SSE behaviour. The Web schema-nav order change is undeclared. `st` is `WebSseState`, not the router `State`.
*   **Rationale:** Each is a one-line correction that prevents a wrong lookup or a wrong expectation.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** All were verified against the cited source lines during evidence checking.
*   ***Proposed Edit:***
    *   Location 1: Line 128 — rename the heading to
        Change: ## Risks & Mitigations
    *   Location 2: Task 6 — renumber and insert. Step 2 becomes "Run the suite to verify failure" (`cargo test -p pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1`, Expected: FAIL on the missing Wave 5 seams). The pass run becomes Step 3, CI wiring Step 4, gates Step 5, Handoff Step 6.
        Change: Restores the red/green symmetry of Tasks 1–5.
    *   Location 3: Line 78 — replace the gate-ownership sentence
        Change: Gate ownership: `G1` ← Task 1 · `G2` ← Task 2 · `G3` ← Task 3 · `G4` ← Task 4 · `G5` ← Task 5 · `G6` ← Task 6 Steps 1–3 (live proof) and Step 5 (vocabulary clause) · `G7`–`G8` ← Task 6 Step 5.
    *   Location 4: Task 6 gates step — add a blank line and the label `Run:` before the ```sh fence, and move "Skip it in bare CI where the skill is absent." to the line after the fence
        Change: Valid GFM either way. The label matches every other Run block.
    *   Location 5: Task 3 Step 1, line 355 — replace "(Review Focus #2)" with
        Change: (`0523` §4.2)
    *   Location 6: Task 6 Step 1, line 687 — replace the citation
        Change: (`crates/conformance/tests/wave4_consumer_apps.rs:198, 214` apply the DDL and `:218-232` seed the ledger)
    *   Location 7: Task 1 Interfaces, line 176 — replace "repeats the predicate at `backend.rs:221` verbatim" with
        Change: is the positive form of the predicate at `backend.rs:221`
    *   Location 8: Risks & Mitigations, row 4, replace "Only `CREATE DOMAIN` and entity `CREATE TABLE` collide."
        Change: The `CREATE DOMAIN`, entity `CREATE TABLE`, and the other plain `CREATE` statements in the core units lack `IF NOT EXISTS` (`crates/forma/src/codegen_sql.rs:101, 160, 245, 292, 1807`).
    *   Location 9: Task 5 Step 3, line 556 — replace "Behavior change:" with
        Change: Behavior change (inferred from `crates/bin/dba-ops/src/main.rs:26, 200`; no conformance test runs `migrate apply` today):
    *   Location 10: Task 5 Step 3, line 562 — replace the last two sentences
        Change: This is defense in depth. `validate_ident` in `FormaIR::validate` already enforces that charset, so the branch is unreachable through the CLI and has no dedicated test.
    *   Location 11: Risks & Mitigations, row 1 — replace the last sentence
        Change: Wave 5 adds no subscriber cap or shared-cache fan-out beyond existing Wave 2 behavior. Each subscriber's query holds one connection of the configurable `pool_size` (`crates/bin/gateway/src/lib.rs:42`).
    *   Location 12: Lines 387, 458, 617 — mark three claims as assumptions
        Change: Append \"(not verified against the dependency source in this workspace)\" to the Slint `current-index` claim (L387, covered by M-6), to the axum `413` claim (L458), and to the `SYSTEM_USER` format claim (L617).
    *   Location 13: Task 4 Step 1, test 1 — append
        Change:  Also assert that no `event: state` frame arrives before the `catalog` notification.
    *   Location 14: Task 4 Step 4, line 467 — append
        Change:  The schema nav changes from alphabetical to `desk`-first (`views.rs:286-294` is alphabetical today). No test asserts the order.
    *   Location 15: Task 4 Step 3, line 453 — replace the last sentence
        Change: `st` is the stream state `WebSseState` (`router.rs:469`), which holds `auth`.
*   **Resolution (2026-12-16):** applied. The applied text differs from the proposal: see resolution notes section 3, items 9, 14 and 16.

### [Issue N-5] [`design + structural + style + zoom-out`] - Severity: Nit
*   **Title:** Taste and scope (declined, recorded)
*   **Affected Scope:** L54, L59–63, L170–174, L215–219, L513, L547–549 (several sections)
*   **Loop status:** Bundle, DECLINE. Sources: style-2-29, -30; zoom-out-2-12, -14, -18 (diagram), -19; structural-2-16 (Goals heading), -17.
*   **Discrepancy Description:** Rationale repeats across sections. Five bullets run 100–170 words. `B3ZL_IR_SHA256` is copied into a `dba-ops` test. `SseRefreshDecision` and `RawQueryResult` duplicate types across TUI and Desktop. *Proposed Architecture* has no diagram. The `uuid` dependency could come through a `strata` re-export. *Goals* has no H2 and the header order differs from the house `writing-plans` template.
*   **Rationale:** Each is a taste call or is already recorded in the document.
*   ***AI Suggestion:*** DECLINE
*   ***Justification:*** The repetition is deliberate: Global Constraints and task steps must each be self-contained for task-scoped executors. The long bullets pass the STE gate (each sentence ≤ 25 words). `dba-ops` must not depend on a decision crate, and Task 6 pins the digest live. The wrapper duplication is a recorded Non-Goal (L54); its ticket is added in N-2. `0523` §2 has the data-flow diagram, and the plan links to it. The `strata` re-export is the reviewer's unverified claim. The bold `**Goal:**` line is the house `writing-plans` template, which is the nearer instruction, and the section order follows the named Target Standard.
*   ***Proposed Edit:*** none.
*   **Resolution (2026-12-16):** declined by the Elephant's recommendation and the operator's auto accept; no edit to the declined items. One factual sentence inside the bundle's scope was corrected: see resolution notes section 3, item 15.

---

## Elephant verification log

**Executed**

1. sqlparser probe in a scratch crate outside the repository (`/tmp/pgaaf-egm-r2/sqlparser-probe`, `sqlparser = "=0.53.0"`, offline from the registry cache). `parse_sql` is what `lint_sql` uses today.

| Input | `Parser::parse_sql` | After `parse_statements()`, next token |
| --- | --- | --- |
| Plan's hostile `sql_body` (`SELECT 1 END; ALTER TABLE …; CREATE FUNCTION … BEGIN ATOMIC SELECT 1`) | `Ok`, 1 statement | `Word("END")` |
| Plan L533 input as `lint_check_expr` wraps it (`SELECT true); ALTER TABLE …`) | `Err(Expected: end of statement, found: ))` | same `Err` |
| L533 input without the stray `)` | `Ok`, 2 statements | `EOF` |
| Check expression with the same `END` breakout | `Ok`, 1 statement | `Word("END")` |
| Benign body with a trailing `;` | `Ok`, 1 statement | `EOF` |
| Benign `CASE … END` | `Ok`, 1 statement | `EOF` |
| Two statements | `Ok`, 2 statements | `EOF` |

The probe proves B-1 and M-2, and it rules out the reviewers' tokenizer option (a `;` or `END` token denylist rejects the two benign rows).

2. Plan structure. The three swallowed list items exist in the as-reviewed backup (CLI) and in the post-fix, pre-prose-pass backup (desktop client, Forma tests). The prose pass did not cause them.
3. Fixture values in `forma/**/*.toml`: domain references, partition suffixes (`2025`-style), intent types (dotted lowercase), and the two `$` regex anchors in `forma/atelier/forma.toml:9, 13`.

**Read and confirmed**

4. Forma: `ir.rs:56-112, 405-634` (struct fields, `validate`, `validate_ident`), `codegen_sql.rs:78-108, 165-183, 340-392, 408-474, 636-648, 1136-1146, 1905-1919` (splice points, escaping), `package.rs:50-100`, `linter.rs:69-114`, `bin/forma.rs:98-114`, `Cargo.toml`.
5. `crates/strata/src/lib.rs:262-317` (`verify_schema_hash`, `SchemaHashError`) and `crates/bin/dba-ops/Cargo.toml`, `src/main.rs:72-223`.
6. `lint_sql` and `lint_check_expr` callers across `crates/`.
7. Web surface: `views.rs:5, 255-294, 371-378, 511, 516`; `router.rs:1-30, 332-375, 462-478, 545-566`.
8. Clients: `crates/surfaces/tui/src/client.rs:49-54, 186-229, 355-380, 568-644`; `crates/surfaces/desktop-slint/src/client.rs:30-60`; `src/lib.rs:80-130`.
9. Stream RBAC: `crates/foundation/src/lib.rs:236-262, 462-512`; `crates/bin/gateway/src/backend.rs:189-320, 492-500`; `CODING_STANDARDS.md:1-12`.
10. Harness: `infra/pg19-harness/docker-compose.yml:1-12`, `.github/workflows/ci.yml:36-50`, `crates/conformance/src/lib.rs:14-24`.
11. Atelier SQL: `sql/kernel/04_atelier_app.sql:420-436, 500-516`; Wave 4 precedent `wave4_consumer_apps.rs:405-460, 500-520, 671-684`.
12. Tickets and spec text (`S-1031`, `S-1032`, `S-1035`, `S-1036`, `S-1038` Seam 1 and story 8), `0523:98-146`, `0516:93`, `0508:135, 332`, `GLOSSARY.md:73-82`.
13. `runtime.principal_bindings` (`sql/kernel/02_runtime_schema.sql:31-46`) and the seed statement (`crates/conformance/tests/tier1_axioms.rs:386-400`).
14. `GATES.md:1-12` and `docs/agents/issue-tracker.md:30-38`.
15. Round-1 record: the settled list (A-23, A-24, A-25, A-26, A-28) and the text each reopened fix wrote.

**Not verified**

- The breakout was not executed against a live PG 19. It is proven at the parser level and by reading the generator and `batch_execute`.
- Slint `current-index` reset on model change, and rendered elision. Marked as assumptions (N-4, M-6).
- axum `DefaultBodyLimit` returning `413`. Marked as an assumption (N-4).
- PostgreSQL `SYSTEM_USER` format per authentication method. Marked as an assumption (N-4).
- The `strata` re-export of `uuid` (zoom-out-2-19). Declined on that ground (N-5).


---

## Resolution notes (round 2)

### 1. Result

| Item | Value |
| --- | --- |
| Operator decision | "auto accept", 2026-12-15 (all `PROPOSE FIX`; `DECLINE` bypassed) |
| Applied | 2026-12-16 |
| Applied | 33 issues: 5 Blockers, 24 Majors, 4 Nit bundles |
| Declined, no edit | 1 bundle: `N-5` |
| Contested / escalated | 0 / 0 |
| Target before | 726 lines, sha256 `ac16f04d7024b503…` |
| Target after | 842 lines, sha256 `26616990d36a8696…` |

The Elephant applied the edits as one scripted batch: 97 edits against the as-reviewed text, each asserted on its anchor line before replacement. It applied them to a copy first, and it installed the copy only after the checks in section 2 passed.

### 2. Verification performed before installation

| Check | Result |
| --- | --- |
| Edit application | 97 of 97 edits applied with no anchor error |
| Markdown links | Same set of 21 link targets before and after |
| Code fences | 4 → 5 blocks, all closed (the new block is the required `INLINE_JS` text) |
| Headings | 8 `##` unchanged in count, 7 → 8 `###` (new *Declared deviations*) |
| Task and step structure | 6 tasks. Step sequences stay contiguous: Tasks 1–4 have 5 steps, Task 5 has 4, Task 6 has 6 |
| `INLINE_JS` block | 997 bytes, inside the 2,048-byte cap the plan pins |
| ASD-STE100 lint | `ste-lint.py --disable synonym-rotation`: 0 violations, 10,565 words |
| Source citations | A runnable check resolves each of 63 cited lines, 5 counted texts, 4 corrected lines, and 4 dependency facts against the workspace (79 facts hold) |

The post-installation evidence lives in the unlazy ledger `.unlazy/wave5-plan-r2/GATES.md` (ledger self-lint, plan content, STE lint, report integrity, git write gate).

### 3. Deviations from the proposed edits

The Proposed Edit text in each issue stays as reviewed. The plan carries the corrected text in the following places.

1. **`lint_check_expr` keeps the other lint checks (`B-1`, `M-2`).** The proposal described `lint_check_expr` as "parse one statement, then run `walk_statement`". That would have dropped the reverted-Beta4 and dynamic-`EXECUTE` checks that `lint_sql` runs today. The plan now defines a private `lint_single_statement`: it runs `lint_sql` unchanged and then applies the single-statement gate. On a gate failure it replaces the `ParseError` violation from `lint_sql` with one gate violation.
2. **Error mapping made explicit (`B-1`).** `parse_single_statement` returns `Result<Statement, String>`. The plan now states the `.map_err(|e| e.to_string())` on both `try_with_sql` and `parse_statements`.
3. **Coverage-test field list completed (`B-2`).** A read of every IR struct found more spliced string fields than the proposal listed. The table now has three class rows and names the excluded groups: exact whitelists and reference checks (`mcp_tier`, `outbox_ordering`, `on_delete`, `on_update`, `task_event`, `entity`, `references_columns`, `references_range_column`), the escaped literal class, and fields the SQL generator never reads (`package.rust_crate`, `package.forma_ir_version`, `ledger.partition_interval`, `command.precondition`).
4. **`pg_type` rule stated once (`B-2`).** The proposal carried a regex in Global Constraints and a different hand-written scanner in Task 5. They disagreed on inputs such as `character varying (160)`. Global Constraints now refers to the `is_bare_pg_type` scanner in Task 5 Step 3.
5. **`is_bare_pg_type` is private (`M-4`).** The Task 5 interface list said `pub(crate)`. Only `ir.rs` and its own test module call it.
6. **Task 6 fixtures (`M-9`).** Test 2 mints roles `["desk_operator", "atelier_author"]`, not `atelier_viewer`. The same JWT then runs `atelier.create_project` for the live SSE delta. Task 6 Step 2 verifies that the suite cannot pass without the PG 19 harness (a dead DSN). The proposal's "FAIL on missing seams" would be false, because Tasks 1–5 already exist when Task 6 runs.
7. **Doc-sync and step numbering (`M-11`, `N-4`).** Task 6 has Steps 1–6: the doc-sync belongs to Step 6 (Handoff). The proposal cited Step 4.
8. **Negative placement (`M-15`).** The different-SHA refusal (negative `v`) runs after the positive apply that creates the ledger row it checks.
9. **Citation corrections (`M-18`, `N-4`).** The proposal said the release SQL "already filters by channel (`:568`)". No such line exists: `atelier.list_releases()` returns every release (`crates/bin/gateway/src/registry.rs:765-766`), and the plan now says the caller filters. The behaviour-change note cites `crates/bin/dba-ops/src/main.rs:26, 73` (dispatch and function), not `:26, 200`. The plan keeps the original term "occupancy probe".
10. **Non-superuser `--dsn` scoped to `apply-atelier` (`M-19`).** The proposal applied the assertion to every `--dsn`. The plan applies it to `apply-atelier` only. `migrate apply --package DIR` keeps its current behaviour.
11. **Apply role procedure (`M-19`).** Task 6 test 3 runs `DROP ROLE IF EXISTS pgaaf_apply_operator` before the `CREATE ROLE`, so a role left by an aborted run cannot mask a failure. Generated units create each object under `SET LOCAL ROLE` or with an explicit `AUTHORIZATION` (`sql/kernel/05_b3zl_app.sql:8, 14, 250`), so the role owns nothing and the final drop has no dependency. The test passes the bound `pgaaf_direct_operator` DSN as `--atelier-dsn`.
12. **`EXECUTE` prerequisite added (`M-21`).** The `--atelier-dsn` role needs `EXECUTE` on `atelier.get_project`, `atelier.list_releases`, and `atelier.list_revisions`. The kernel grants it to `pgaaf_gateway_role` and `pgaaf_direct_operator` (`sql/kernel/04_atelier_app.sql:169, 223, 251`). The binding statement uses `'{}'::text[]` for `role_grants`, because Atelier reads need no role.
13. **Interface details (`N-1`).** The required `INLINE_JS` text is about 1,000 bytes (997), not about 950.
14. **Risk wording (`N-4`).** The residual author-DDL row no longer claims that the coverage test "fails on any unclassified field". A hand-written table cannot detect a new field. Code review checks a new IR field against the class list.
15. **Pre-existing sentence corrected (`N-5` scope).** Task 5 Step 1 told the `dba-ops` test to copy `B3ZL_IR_SHA256` from `crates/decisions/b3zl/src/generated/mod.rs:6`. That line declares `FORMA_IR_SHA256`. `B3ZL_IR_SHA256` is the alias that the gateway and Wave 4 import. The plan now says so. This is a factual correction of as-reviewed text, not part of the declined taste bundle.
16. **Line citations moved to the correct line.** A sweep resolved every `file:line` citation that this round added. Four were off. `pool_size` sits at `crates/bin/gateway/src/lib.rs:43` (not `:42`). The `runtime.primitive_kind` enum sits at `sql/kernel/02_runtime_schema.sql:260` (not `:259`). The direct-session functions that read the binding span `:70-109` (not `:60-155`, which starts at a policy). The DSN override functions in `crates/conformance/src/lib.rs` span `:16-27` (not `:16-26`). A runnable citation gate in `.unlazy/wave5-plan-r2/scripts/verify-citations.mjs` now pins each cited line.

### 4. Declined

- `N-5` (taste and scope): no edit. The plan keeps the repeated constraints, the embedded digest constant, the duplicated wrapper types (a recorded Non-Goal), and no diagram.

### 5. Remaining unaddressed or unverified

- The target has not been reviewed again after these fixes. The 8 reopened round-1 fixes and the 33 round-2 fixes count as applied, not as confirmed by a clean round.
- The plan marks two claims as assumptions: the Slint `current-index` reset and the axum default body limit. Neither was verified against the dependency source.
- No conformance test runs `migrate apply` today. Task 6 test 3 is the first live proof of a non-superuser apply. A failure there is a Task 6 finding, not a plan defect that this round can close.
- Operator actions stay open: the Linear scope notes on `S-1031`, `S-1033`, `S-1035`, and `S-1036`, and the move of `S-1031`–`S-1036` to `In Progress` before Task 1.
- The Elephant made no git write and no Linear write.


## Traceability Matrix (161 / 161 raw findings mapped)

| Raw id | Severity | Issue | Note |
| --- | --- | --- | --- |
| comprehension-2-1 | Major | M-22 |  |
| comprehension-2-2 | Major | M-21 |  |
| comprehension-2-3 | Major | M-23 |  |
| comprehension-2-4 | Major | M-15 | reopens N-2 (L319) |
| comprehension-2-5 | Major | M-24 |  |
| comprehension-2-6 | Major | M-24 |  |
| comprehension-2-7 | Nit | N-3 |  |
| comprehension-2-8 | Nit | N-3 |  |
| comprehension-2-9 | Nit | N-3 |  |
| comprehension-2-10 | Nit | N-3 |  |
| comprehension-2-11 | Nit | N-3 | reopens N-1 (L45) |
| comprehension-2-12 | Nit | N-3 |  |
| comprehension-2-13 | Nit | N-3 |  |
| comprehension-2-14 | Nit | N-3 |  |
| comprehension-2-15 | Nit | N-3 |  |
| comprehension-2-16 | Nit | N-3 |  |
| comprehension-2-17 | Nit | N-3 |  |
| comprehension-2-18 | Nit | N-3 |  |
| comprehension-2-19 | Nit | N-3 |  |
| comprehension-2-20 | Nit | N-3 |  |
| comprehension-2-21 | Nit | N-3 |  |
| comprehension-2-22 | Nit | N-3 |  |
| implementation-readiness-2-1 | Blocker | B-1 | reopens A-1 |
| implementation-readiness-2-2 | Major | M-2 |  |
| implementation-readiness-2-3 | Major | M-3 |  |
| implementation-readiness-2-4 | Major | M-4 |  |
| implementation-readiness-2-5 | Blocker | B-3 | reopens N-3 |
| implementation-readiness-2-6 | Major | M-5 |  |
| implementation-readiness-2-7 | Major | M-6 |  |
| implementation-readiness-2-8 | Major | M-7 |  |
| implementation-readiness-2-9 | Major | M-8 |  |
| implementation-readiness-2-10 | Major | M-9 |  |
| implementation-readiness-2-11 | Major | M-10 |  |
| implementation-readiness-2-12 | Major | M-11 | reopens N-5 |
| implementation-readiness-2-13 | Nit | N-1 |  |
| implementation-readiness-2-14 | Nit | N-4 |  |
| implementation-readiness-2-15 | Nit | N-1 |  |
| implementation-readiness-2-16 | Major | M-12 |  |
| implementation-readiness-2-17 | Major | M-12 |  |
| implementation-readiness-2-18 | Nit | N-1 |  |
| implementation-readiness-2-19 | Nit | N-1 |  |
| implementation-readiness-2-20 | Blocker | B-4 | reopens N-4 |
| implementation-readiness-2-21 | Nit | N-1 |  |
| implementation-readiness-2-22 | Blocker | B-1 | context strings and placement |
| implementation-readiness-2-23 | Major | M-21 |  |
| codebase-details-2-1 | Blocker | B-1 | reopens A-1 |
| codebase-details-2-2 | Blocker | B-4 | reopens N-4 |
| codebase-details-2-3 | Blocker | B-5 | reopens N-1 |
| codebase-details-2-4 | Blocker | B-3 | reopens N-3 |
| codebase-details-2-5 | Major | M-13 | reopens A-20 text |
| codebase-details-2-6 | Major | M-11 | reopens N-5; also 0508 staleness |
| codebase-details-2-7 | Major | M-10 |  |
| codebase-details-2-8 | Major | M-7 |  |
| codebase-details-2-9 | Major | M-12 |  |
| codebase-details-2-10 | Major | M-10 |  |
| codebase-details-2-11 | Major | M-5 | `RawQueryResult` listed under Modify |
| codebase-details-2-12 | Major | M-3 |  |
| codebase-details-2-13 | Blocker | B-1 | `ParseError` is not a `FormaError` variant |
| codebase-details-2-14 | Major | M-2 |  |
| codebase-details-2-15 | Nit | N-4 |  |
| codebase-details-2-16 | Nit | N-3 |  |
| codebase-details-2-17 | Blocker | B-5 | citation stops at 471 |
| codebase-details-2-18 | Major | M-18 | newest row wording |
| codebase-details-2-19 | Major | M-18 | reserved-schema wording |
| codebase-details-2-20 | Major | M-5 |  |
| codebase-details-2-21 | Major | M-9 |  |
| codebase-details-2-22 | Major | M-10 |  |
| codebase-details-2-23 | Nit | N-2 |  |
| style-2-1 | Blocker | B-1 |  |
| style-2-2 | Blocker | B-4 |  |
| style-2-3 | Blocker | B-5 |  |
| style-2-4 | Blocker | B-3 |  |
| style-2-5 | Major | M-15 |  |
| style-2-6 | Major | M-16 |  |
| style-2-7 | Major | M-7 |  |
| style-2-8 | Major | M-11 |  |
| style-2-9 | Major | M-10 |  |
| style-2-10 | Major | M-17 | reopens N-5 |
| style-2-11 | Nit | N-3 |  |
| style-2-12 | Nit | N-3 |  |
| style-2-13 | Nit | N-3 | reopens N-1 |
| style-2-14 | Nit | N-4 |  |
| style-2-15 | Nit | N-4 |  |
| style-2-16 | Nit | N-3 |  |
| style-2-17 | Nit | N-4 |  |
| style-2-18 | Blocker | B-3 |  |
| style-2-19 | Major | M-5 |  |
| style-2-20 | Major | M-6 |  |
| style-2-21 | Nit | N-1 | dead `non-empty` branch |
| style-2-22 | Nit | N-4 |  |
| style-2-23 | Nit | N-4 |  |
| style-2-24 | Nit | N-4 |  |
| style-2-25 | Major | M-24 |  |
| style-2-26 | Nit | N-3 |  |
| style-2-27 | Nit | N-3 |  |
| style-2-28 | Major | M-21 | relocate the prerequisite |
| style-2-29 | Nit | N-5 |  |
| style-2-30 | Nit | N-5 |  |
| style-2-31 | Nit | N-4 |  |
| style-2-32 | Nit | N-4 | unverified dependency claims |
| style-2-33 | Nit | N-4 |  |
| style-2-34 | Nit | N-4 |  |
| style-2-35 | Major | M-9 |  |
| style-2-36 | Nit | N-3 |  |
| style-2-37 | Nit | N-4 |  |
| zoom-out-2-1 | Blocker | B-1 |  |
| zoom-out-2-2 | Major | M-18 |  |
| zoom-out-2-3 | Major | M-1 | reopens A-1 placement |
| zoom-out-2-4 | Major | M-7 |  |
| zoom-out-2-5 | Major | M-10 |  |
| zoom-out-2-6 | Nit | N-2 | SSE loop change undeclared |
| zoom-out-2-7 | Nit | N-4 | unreachable identifier branch |
| zoom-out-2-8 | Nit | N-2 | `VerifiedFormaRevision` part dropped (A-24 settled) |
| zoom-out-2-9 | Blocker | B-4 |  |
| zoom-out-2-10 | Major | M-18 | negative (ii) |
| zoom-out-2-11 | Major | M-18 | redundant channel parameter |
| zoom-out-2-12 | Nit | N-5 |  |
| zoom-out-2-13 | Nit | N-1 |  |
| zoom-out-2-14 | Nit | N-5 | residual follow-up ticket in N-2 |
| zoom-out-2-15 | Major | M-12 |  |
| zoom-out-2-16 | Nit | N-1 |  |
| zoom-out-2-17 | Nit | N-1 | shared page helper |
| zoom-out-2-18 | Nit | N-5 | altitude part dropped (A-26 settled); diagram declined |
| zoom-out-2-19 | Nit | N-5 |  |
| zoom-out-2-20 | Nit | N-2 | harness part dropped (A-25 settled); ticket residual |
| zoom-out-2-21 | Nit | N-2 | README stale, follow-up ticket |
| structural-2-1 | Blocker | B-1 |  |
| structural-2-2 | Major | M-14 |  |
| structural-2-3 | Major | M-14 |  |
| structural-2-4 | Major | M-14 |  |
| structural-2-5 | Major | M-2 |  |
| structural-2-6 | Major | M-10 |  |
| structural-2-7 | Blocker | B-4 |  |
| structural-2-8 | Nit | N-4 |  |
| structural-2-9 | Nit | N-4 |  |
| structural-2-10 | Major | M-17 | reopens N-5 |
| structural-2-11 | Major | M-11 |  |
| structural-2-12 | Major | M-3 |  |
| structural-2-13 | Blocker | B-3 |  |
| structural-2-14 | Nit | N-4 |  |
| structural-2-15 | Nit | N-4 |  |
| structural-2-16 | Nit | N-4 | heading rename; Goals H2 declined |
| structural-2-17 | Nit | N-5 |  |
| structural-2-18 | Nit | N-4 |  |
| design-2-1 | Blocker | B-1 |  |
| design-2-2 | Blocker | B-2 | reopens A-1 |
| design-2-3 | Major | M-19 |  |
| design-2-4 | Major | M-1 |  |
| design-2-5 | Major | M-7 |  |
| design-2-6 | Major | M-20 |  |
| design-2-7 | Major | M-18 | adoption by a schema without a ledger row |
| design-2-8 | Blocker | B-5 |  |
| design-2-9 | Nit | N-3 |  |
| design-2-10 | Blocker | B-4 |  |
| design-2-11 | Major | M-12 |  |
| design-2-12 | Major | M-17 |  |
| design-2-13 | Major | M-10 |  |
| design-2-14 | Major | M-10 |  |
| design-2-15 | Major | M-19 | compiler-version skew risk row |
| design-2-16 | Nit | N-2 | Semaphore part dropped (prior-loop design-1-10 settled) |
| design-2-17 | Nit | N-2 |  |

