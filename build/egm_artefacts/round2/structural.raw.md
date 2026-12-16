Reviewer: structural

| Severity | Count | Findings |
| --- | --- | --- |
| 🔴 Blocker | 1 | 1 |
| 🟡 Major | 6 | 2–7 |
| 🟢 Nit | 11 | 8–18 |

Finding 1 is outside my structural lane. I hit it while checking the plan's assertions against the code, and it blocks Tasks 5 and 6 as written. Findings 2–4 were confirmed by rendering the file with pandoc 3.1.12.2 (`-f gfm`); everything else was verified by reading the cited lines.

### 🔴 Blocker

**1.**
- **Severity:** 🔴 Blocker
- **Affected Scope:** Target lines 532 (Task 5 Step 1, test 4, bullet 1), 547 (Task 5 Step 3), 609-612 (Task 6 Step 1, test 1, last bullet). Also line 107 of Global Constraints.
- **Discrepancy:** The plan's own hostile fixture passes the hardening it specifies, so the Task 5 and Task 6 assertions that use it cannot pass. `lint_sql` is given the raw `sql_body` `SELECT 1\nEND;\nALTER TABLE …;\nCREATE FUNCTION … BEGIN ATOMIC SELECT 1`. sqlparser stops at the top-level `END` word and returns `Ok([SELECT 1])`. `stmts.len() == 1`, so the new "exactly one SQL statement" violation never fires and `lint_sql` returns no violations. The planned `compile_ir` check also passes, because the one statement is a `Statement::Query`.
  - Line 532 expects a violation containing `exactly one SQL statement`; it gets none.
  - Line 611 expects `400 Bad Request` and zero rows from `atelier.register_revision`; the revision would register.
  - Line 612 expects `valid == false`; it would be `valid == true`.
  - The generated unit then carries the breakout text into the apply step.
- **Rationale:** This is the security control for author-controlled DDL, and its canonical payload is not blocked. The requirement "parses to exactly one `Statement::Query`" (line 107) is literally met by an unsafe body. It needs a "parser consumed the whole input" condition or an explicit `END` rejection.
- **Evidence:** `crates/forma/src/linter.rs:98-115` (parse branch, no consumption check); `crates/forma/src/codegen_sql.rs:479` (`BEGIN ATOMIC\n    {};\nEND;\n` wrapper); `Cargo.lock:6170-6171` (sqlparser 0.53.0); sqlparser 0.53.0 `src/parser/mod.rs:410-440` (`break` on `END` at 423-426 when a delimiter is expected), `:11832` (select-item alias uses `RESERVED_FOR_COLUMN_ALIAS`), `src/keywords.rs:939` (that list contains `Keyword::END`, so `END` is not consumed as an alias). Derived from reading source; not executed, because this review is read-only.

### 🟡 Major

**2.**
- **Severity:** 🟡 Major
- **Affected Scope:** Lines 267-268 (Task 2 Step 1).
- **Discrepancy:** Line 267 is an unindented paragraph and line 268 is `6. \`cli_parses_tui_schema_flag\`…`. Only an ordered list starting with 1 may interrupt a paragraph, so item 6 renders inside the paragraph. The only CLI test in the step loses its list membership.
- **Evidence:** awk shows both lines at column 0. The pandoc AST renders `In crates/bin/cli/src/main.rs mod tests: 6. cli_parses_tui_schema_flag…` as one paragraph.

**3.**
- **Severity:** 🟡 Major
- **Affected Scope:** Lines 360-361 (Task 3 Step 1).
- **Discrepancy:** Same defect. `3. Extend mock gateway test…` follows the paragraph `In \`crates/surfaces/desktop-slint/src/client.rs\` \`mod tests\`:` at column 0 and merges into it.
- **Evidence:** Both lines at column 0; pandoc renders one paragraph.

**4.**
- **Severity:** 🟡 Major
- **Affected Scope:** Lines 530-537 (Task 5 Step 1).
- **Discrepancy:** Same defect, with a larger effect. `4. \`forma_rejects_author_sql_breakouts\`:` (line 531, column 0) merges into the intro paragraph. Its six assertions (lines 532-537, 3-space indent) detach into a separate top-level bullet list. This is the test specification for the `crates/forma` hardening.
- **Evidence:** Pandoc output: `In crates/forma/src/{linter.rs,package.rs,ir.rs} mod tests: 4. forma_rejects_author_sql_breakouts:` followed by a top-level `UL`.

**5.**
- **Severity:** 🟡 Major
- **Affected Scope:** Line 533 (Task 5 Step 1, test 4, bullet 2).
- **Discrepancy:** `lint_check_expr("domain.x.check", "true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` becomes `SELECT true); …`. That is a parse error, so `lint_sql` takes the `Err` branch. The detail is `sqlparser failed to parse SQL: …`, and the assertion "yields the same" (`exactly one SQL statement`) fails. The input is still rejected, so this is a wrong expectation, not a security gap.
- **Evidence:** `crates/forma/src/linter.rs:70-73` (wrapping), `:105-114` (error detail); sqlparser 0.53.0 `src/parser/mod.rs:431-433` (`Expected: end of statement`). Derived from source reading.

**6.**
- **Severity:** 🟡 Major
- **Affected Scope:** Lines 75-76 (File Structure table, Owned Paths), 490-492 (Task 5 Files), 592 (Task 6 Files), 721-722 (OWNS update).
- **Discrepancy:** Owned Paths exceed the ticket-owned files, and the plan does not declare it.
  - S-1035 owns `crates/bin/dba-ops/**` only. Task 5 also owns `crates/forma/src/{linter.rs,package.rs,ir.rs}` and `Cargo.lock`.
  - S-1036 owns `crates/conformance/tests/wave5_interactive_atelier.rs` only. Task 6 also owns `.github/workflows/ci.yml`.
  - The plan's own line 57 argues against a dedupe because those files "sit outside every Wave 5 ticket's owned paths".
  - Line 722 extends the GATES.md `OWNS` list but not the tickets.
- **Rationale:** Tickets fix task scope. A per-ticket executor with a scope guard will conflict on Task 5.
- **Evidence:** `build/egm_context/wave5-tickets-S-1031-S-1036.md:79` and `:94`; `.unlazy/wave5-interactive-atelier/GATES.md:3`. The S-1031 difference (ticket owns `crates/bin/gateway/src/lib.rs`, the table does not) is explained at line 158 and is harmless.

**7.**
- **Severity:** 🟡 Major
- **Affected Scope:** Line 445 (Task 4 Step 3).
- **Discrepancy:** The plan says to keep `coerce_form_value`'s error text `format!("invalid value for '{key}': {msg}")`, "as `router.rs:335-339` does today". That text does not exist. Today's strings are `Invalid integer for '{key}'`, `Invalid number for '{key}'`, `Invalid finite number for '{key}'`, `Invalid boolean for '{key}'` and `Invalid JSON for '{key}'`. The step therefore changes the 400 wording while presenting it as a preservation. No test pins the old strings, so runtime impact is low.
- **Evidence:** `crates/surfaces/web/src/router.rs:337`, `:346`, `:352`, `:362`, `:368`; no assertion on these strings in `crates/surfaces/web/src/lib.rs`.

### 🟢 Nit

**8.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Lines 694-697 (Task 6), with line 78.
- **Discrepancy:** "Step 2b" breaks the integer step sequence (1, 2, 2b, 3, 4). It is the only step in the plan with no gate in the line 78 mapping.

**9.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Lines 689-692 (Task 6).
- **Discrepancy:** Task 6 has no "run tests to verify failure" step. Tasks 1–5 all have one (lines 194, 270, 363, 437, 539). This breaks the red/green symmetry across the six tasks.

**10.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Line 716 (Task 6 Step 4).
- **Discrepancy:** "Move `S-1031`–`S-1036` to `In Progress` before work starts" sits in the last step of the last task, after all work. A task-scoped reader never sees it in time.
- **Evidence:** `docs/agents/issue-tracker.md:34`.

**11.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Lines 346 and 719-725.
- **Discrepancy:** The `0523` §4.2 and S-1033 doc-sync is assigned twice, to Task 3 (line 346) and to Task 6 (line 719). The doc-sync also edits `0513` and `GLOSSARY.md`, which are in no task's Owned Paths. Line 722 omits both from the `OWNS` update.
- **Evidence:** `.unlazy/wave5-interactive-atelier/GATES.md:3` (neither file is in `OWNS`).

**12.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Lines 492 and 530 (Task 5).
- **Discrepancy:** Both present `mod tests` as existing in `crates/forma/src/{linter.rs,package.rs,ir.rs}`. None of those files has a test module. Either three new blocks are added, or `lib.rs` gets touched outside Owned Paths and the line 722 `OWNS` addition.
- **Evidence:** `crates/forma/src/lib.rs:38-39` is the crate's only `mod tests`; grep finds none in the three files.

**13.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Line 467 (Task 4 Step 4).
- **Discrepancy:** "the `BTreeSet` import in `views.rs` and `router.rs`". `router.rs` has no such import.
- **Evidence:** `crates/surfaces/web/src/router.rs:21`; `crates/surfaces/web/src/views.rs:5`.

**14.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Line 687 (Task 6 Step 1).
- **Discrepancy:** `wave4_consumer_apps.rs:218-232` is cited for both "pre-applies `05_b3zl_app.sql`" and "seeds `runtime.schema_migrations`". The range covers only the seed.
- **Evidence:** `crates/conformance/tests/wave4_consumer_apps.rs:198` and `:214` (DDL apply), `:218-232` (seed).

**15.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Line 355 (Task 3 Step 1).
- **Discrepancy:** The `AboutSlint` assertion cites "(Review Focus #2)". Item #2 (line 143) covers hidden command controls and says nothing about attribution. The source for that requirement is `0523` §4.2.
- **Evidence:** Target lines 143 and 355.

**16.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Lines 16, 50, 128.
- **Discrepancy:** Two header deviations from the Target Standard.
  - "Risks & Limits" (line 128) is named "Risks & Mitigations" in the standard. Content is present through the mitigation column.
  - "Goals" exists only as the bold `**Goal:**` line in the preamble. The H2 sequence runs Problem Statement → Non-Goals with no Goals heading.
- **Evidence:** `feature-spec-standard.md:23-27` and `:33-39`.

**17.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Lines 16-20.
- **Discrepancy:** This is measured against the house plan template, not the named Target Standard. That template requires the header Goal → `**Architecture:**` → Tech Stack → Spec. The plan has no `**Architecture:**` line (it uses the H2 at line 59) and orders Goal → Tech Stack → Spec & References.
- **Evidence:** `~/.zcode/skills/writing-plans/SKILL.md:52-90`.

**18.**
- **Severity:** 🟢 Nit
- **Affected Scope:** Lines 701-702 (Task 6 Step 3).
- **Discrepancy:** The ` ```sh ` fence follows the paragraph at line 701 with no blank line and no `Run:` label. Every other fenced Run block uses a label and a blank line (lines 576-577). It is valid GFM and renders as a code block.

### Verified without findings
- **Heading hierarchy:** H1 (line 12) → ten H2s → seven H3s, with no skipped levels and sections in standard order. The H1 equals the front matter `title`.
- **YAML front matter (lines 1-10):** Parses with the same eight keys as the sibling documents. `type: plan` and `status: draft` are in house use.
- **Tables:** 7×4, 9×3 and 8×3, with no malformed rows.
- **Code fences:** Four blocks, balanced (577/583, 622/629, 631/670, 702/709).
- **Blockquote (lines 22-39) and Global Constraints:** Nested lists render correctly. Task 6 Step 1 nesting is correct at 3/5/7 spaces.
- **Checkboxes:** 29 steps, all `- [ ]`.
- **Links:** All six relative links resolve. The `#4-locked-decisions` anchor exists. Linear slugs for S-1031…S-1038 match the saved snapshots. Online resolution (unverified).
- **Gates and git rule:** G1–G8 map to task steps as line 78 states. No step performs an unauthorised git write (lines 111, 714).
- **Deviations from `0523` §4:** Both are declared (lines 346 and 687).
- **Other line citations:** `ir.rs:246-248`, `backend.rs:221`, `:298`, `foundation lib.rs:469-471`, `01_roles…sql:18`, `desktop-slint lib.rs:5`, `views.rs:262`, `tui client.rs:719-723`, `conformance lib.rs:16-23`, `02_runtime_schema.sql:67-68`, `registry.rs:637`, `tier1_axioms.rs:386-400`, `wave4…:409-456` and `:504-518`, `generated/mod.rs:6` are accurate.
- **Existing names and test names:** Every existing function, type and test name the plan cites was found in the code.

Only partially read: `0502`, `0513`, `CODING_STANDARDS.md`, `0304` (headings or cited rows). Not opened: `GLOSSARY.md`, `README.md`, `deny.toml`.

Reviewer status: completed
