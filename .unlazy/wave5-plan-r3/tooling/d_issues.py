"""Round-3 issue data for the Goldfish report. Edits are not repeated here: gen.py takes them from the
patch modules, grouped by the issue id on each edit tuple, so the report's proposals are the applied text.

Each issue: id, title, severity, reviewers, scope (as-reviewed line numbers), status, discrepancy,
rationale, suggestion, justification. Optional: folded (issues whose edit lives inside another issue's edit).
"""

ISSUES = []


def issue(**kw):
    ISSUES.append(kw)


# ---------------------------------------------------------------------------------------------- Blockers
issue(
    id="B-1",
    title="The apply role cannot create the schema: no `CREATE` on the database, and `INHERIT` is unstated",
    severity="Blocker",
    reviewers=["comprehension", "implementation-readiness", "codebase-details", "zoom-out"],
    scope="L121 (Global Constraints), L660 (Task 5 Step 3, step 7), L770 and L778 (Task 6 test 3)",
    status="New in round 3. It sits at the scope of the round-2 fix M-19, which introduced the non-superuser `--dsn` profile.",
    discrepancy=r"""The plan defines the `--dsn` role as non-superuser, non-bypassrls, and a member of both `pgaaf_migration_owner` and `pgaaf_kernel_exec`. Test 3 creates exactly that role. The first statement of generated unit 01 runs as the session role, before any `SET LOCAL ROLE`: `CREATE SCHEMA IF NOT EXISTS {schema} AUTHORIZATION pgaaf_migration_owner;` (`crates/forma/src/codegen_sql.rs:81-84`). PostgreSQL needs the `CREATE` privilege on the current database for it. The kernel grants no database privilege anywhere. The first positive `apply-atelier` fails on unit 01, so `G6` cannot pass as written. The same profile leaves `INHERIT` implicit, although three more statements run as the session role: `GRANT USAGE ON SCHEMA`, `GRANT CREATE` / `REVOKE CREATE ON SCHEMA`, and the ledger insert after `RESET ROLE`. Apply Gate 2 runs `plpgsql_check_function` as this non-superuser, and no test had ever run a non-superuser apply.""",
    rationale="The plan cannot be executed as written. The live proof of the feature's main path cannot go green, and the operator prerequisite is incomplete for real deployments.",
    suggestion="PROPOSE FIX",
    justification=r"""Measured on the harness (PG 19.0, the three kernel bundles that the same generator emits, scratch database and scratch role, dropped afterwards). Evidence: `.unlazy/wave5-plan-r3/evidence/pg-probe.txt`, script `.unlazy/wave5-plan-r3/scripts/pgprobe.sh`.

| Apply-role profile | Result as the session role |
| --- | --- |
| Plan profile, no `CREATE` on the database | fails at bundle line 8: `permission denied for database` |
| Plan profile with `NOINHERIT` | fails at bundle line 12 (`GRANT USAGE`): `permission denied for schema`. The ledger insert fails with `permission denied for schema runtime` |
| Member of `pgaaf_migration_owner` only | fails at `SET LOCAL ROLE pgaaf_kernel_exec`: `permission denied to set role` |
| Member of `pgaaf_kernel_exec` only | fails at bundle line 8: `must be able to SET ROLE "pgaaf_migration_owner"`. The ledger insert fails with `permission denied for table schema_migrations` |
| Plan profile plus `GRANT CREATE ON DATABASE` | all three bundles commit. Gate 1 counts agree (7, 18, 28). Gate 2 reports zero errors. The ledger row is written |

Gate 2 as the non-superuser returns the same six rows as the superuser for a deliberately broken `SECURITY DEFINER` routine owned by `pgaaf_kernel_exec`. So the gate is not weaker on this path. The fix is the one grant the reviewers name, plus an explicit `INHERIT`, plus the statement-to-privilege list that the plan lacked. Operator callout: `GRANT CREATE ON DATABASE` is a new administrator prerequisite outside the repository. Not measured: the generated `inventory` units themselves. They come from the same generator as the measured bundles.""",
)

issue(
    id="B-2",
    title="\"One `deny`\" is false: two crate roots use `#![deny(unsafe_code)]`",
    severity="Blocker",
    reviewers=["structural", "style", "implementation-readiness", "codebase-details"],
    scope="L841 (follow-up ticket text), L129 (Global Constraints)",
    status="Reopens the round-2 fix that wrote L841. The round-2 citation gate pinned the `README.md` lines and never measured the deny count.",
    discrepancy=r"""The plan says the workspace has 19 crates, 18 headless members, and "one `deny`". `crates/surfaces/rex/src/lib.rs:1` and `crates/surfaces/desktop-slint/src/lib.rs:5` are `#![deny(unsafe_code)]`. The other 17 crate roots are `#![forbid(unsafe_code)]`. `README.md:15` is wrong for both crates. The sentence directs a README correction, so a follow-up ticket written from it repeats the error.""",
    rationale="A false statement about the current code, inherited by a follow-up ticket.",
    suggestion="PROPOSE FIX",
    justification=r"""Measured: `Cargo.toml` lists 19 members and 18 `default-members`. A scan of the crate roots returns 17 `forbid` and 2 `deny` (`rex` isolates `scrub_process_env` at `crates/surfaces/rex/src/hygiene.rs:96-97`). `README.md:5, 15, 32` say 17 crates, `forbid` in all, and 16 headless members. The round-3 citation gate measures both counts, so a later edit cannot reintroduce the error.""",
)

# ---------------------------------------------------------------------------------------------- Majors
issue(
    id="M-1",
    title="Undeclared deviation: `--atelier-dsn` drops the client-certificate requirement of `0523` §4.4 and `S-1035`",
    severity="Major",
    reviewers=["structural", "style", "implementation-readiness", "codebase-details", "zoom-out", "design"],
    scope="L44, L556, L148–158, L824–829",
    status="New in round 3. Six of seven reviewers raised it.",
    discrepancy=r"""`0523` §4.4 and ticket `S-1035` name the second DSN `<OPERATOR_MTLS_DSN>`. The plan uses `<OPERATOR_DSN>` and states that client certificates are not required. "Declared deviations" lists seven items and omits this one. The doc-sync never touches `0523` §4.4. After Wave 5 the ratified decision and the binary disagree. The same list omits `S-1036` item 3, which names `pgaaf tui --smoke --schema <schema>` while the test calls `run_smoke`.""",
    rationale="A security parameter of a ratified decision is relaxed without a record.",
    suggestion="PROPOSE FIX",
    justification=r"""Read: `crates/strata/src/lib.rs:148-150, 233-235` make client certificates optional, so the plan's statement about `connect_checked` is accurate. Only the declaration is missing. **Operator decision:** accept the relaxation, or require client certificates before Task 5 starts. The `S-1036` item 3 part is the settled A-28. This fix records it as a declared deviation and leaves the test path as contested in round 1.""",
)

issue(
    id="M-2",
    title="Operator binding: unbound inputs, unnamed writer and login role, wrong `SYSTEM_USER` formats",
    severity="Major",
    reviewers=["comprehension", "codebase-details", "style"],
    scope="L122, L710–713, L770",
    status="New in round 3. The `SYSTEM_USER` sentence was written by a round-2 fix (M-21, hedged by N-4).",
    discrepancy=r"""The binding statement binds `SYSTEM_USER` to "the deploying `(tenant_id, app_instance_id, principal_id)`" but gives a value only for `$4`. The writer is "a session that can write the table". `pgaaf_direct_operator` appears as a grantee and is never named as the `--atelier-dsn` login. The test text says `SYSTEM_USER` returns "the bare identity under `trust` or `peer`". The bullet mixes four topics in about 230 words with an inline SQL statement. This is the one manual production step the plan depends on: without the binding every Atelier read returns zero rows, and a wrong guess surfaces later as "not found or not visible under FORCE RLS".""",
    rationale="An administrator working from the document must guess three of four parameters and two roles.",
    suggestion="PROPOSE FIX",
    justification=r"""Measured: password auth over TCP gives `scram-sha-256:<role>`. The harness `pg_hba.conf` matches non-loopback TCP with `scram-sha-256` and the local socket with `trust`, where `SYSTEM_USER` is `NULL`. So the plan's sentence was false for `trust`, and the insert would fail on `NOT NULL`. The Tier 1 precedent reads the value as `String` (`crates/conformance/tests/tier1_axioms.rs:386-392`), which would panic on `NULL`. Read: the only write policy of the table is `FOR ALL TO pgaaf_migration_owner` (`sql/kernel/02_runtime_schema.sql:61-66`). `runtime.caller_roles()` is used only by the contract visibility policy (`sql/kernel/02_runtime_schema.sql:288`), and the three Atelier reads filter rows by tenant and app instance. So `'{}'` role grants suffice for a direct session. `mint_jwt` encodes the three claims (`crates/conformance/tests/wave4_consumer_apps.rs:132-151`). Comprehension gaps are not contested. The bullet is split into role, writer, statement, inputs, and context (style-3-15).""",
)

issue(
    id="M-3",
    title="Expression-class gate names no call site for `generated_virtual` and `set_columns`",
    severity="Major",
    reviewers=["comprehension"],
    scope="L126, L626–628 against L633–636",
    status="New in round 3.",
    discrepancy=r"""The constraint puts `generated_virtual` and `set_columns` values in the SQL expression class, and the test table injects breakouts into them. The implementation steps route `query.sql_body` and every `default` through the gate. Nothing says where or how the other two are linted, or that the existing loop already covers them.""",
    rationale="The constraint, the test table, and the steps do not connect. The implementer must guess the mechanism for two of five expression-class fields.",
    suggestion="PROPOSE FIX",
    justification=r"""Read: `crates/forma/src/package.rs:57-95`. The existing `lint_check_expr` loop lints each domain `check`, column `check`, `generated_virtual`, sidecar `check`, and `set_columns` value, and `lint_check_expr` now calls `lint_single_statement`. The mechanism exists. The plan only had to name it and its five context strings. Comprehension gaps are not contested.""",
)

issue(
    id="M-4",
    title="The fetch-path handoff to registration cannot happen as described",
    severity="Major",
    reviewers=["comprehension", "style", "zoom-out"],
    scope="L535 with L505–506, L512, L534",
    status="New in round 3.",
    discrepancy=r"""On the `fetch` path the page never reloads and nothing copies the draft into the `atelier.register_revision` dialog. L535 still says the server renders the dialog's textareas "from the same submitted values on the next page load". The "Register this revision" hint it mentions appears in no render spec. The label "Handoff to commit" reads as a git action in a plan that gates every git write.""",
    rationale="This is the authoring half of the loop in the title. A reader cannot tell whether the `fetch` path has a requirement.",
    suggestion="PROPOSE FIX",
    justification=r"""Adopted in the minimal form: the false sentence goes, the hint joins the fragment spec, and the label names registration. Zoom-out's larger restructure (one form with two submit buttons) is not adopted. The two-form layout follows the decision that `0513` §6 records for `#board-region` (`docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md:136`: the creation form stays outside the swapped region), and the plan states it in the Goals, the Global Constraints, and Task 4. Open after the fix: on the `fetch` path the author pastes the draft into the registration dialog by hand. Round 4 should judge whether that is acceptable.""",
)

issue(
    id="M-5",
    title="Desktop refresh: no status detection, a lock across `await`, no default-list contract, no `None` case",
    severity="Major",
    reviewers=["implementation-readiness", "style", "codebase-details", "zoom-out", "design"],
    scope="L389, L423, L428–432",
    status="New in round 3. Five reviewers raised it.",
    discrepancy=r"""`refresh_active_schema(client, &mut DesktopState)` forces the caller to hold a `std::sync::MutexGuard` across the helper's HTTP awaits inside a `tokio::spawn`ed task on a multi-thread runtime. `DesktopState` stores `operations`, so `DiscoveryEnvelope::default_list_query` is out of reach. The error rule keys on `404`, `401`/`403`, and `409`, but the raw methods return `Result<_, String>` in the format `{title} ({status}): {detail}`. The TUI's `starts_with("HTTP 404")` rule does not transfer, so the implementer chooses between string parsing and a structured error. `default_list_query == None` has no Desktop behaviour.""",
    rationale="Each point is a design decision the plan leaves open. The literal signature does not compile.",
    suggestion="PROPOSE FIX",
    justification=r"""Read: `crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs:17-22, 30` (multi-thread runtime, `Arc<Mutex<DesktopState>>`, `rt.spawn`). `crates/surfaces/desktop-slint/src/client.rs:435-446` against `crates/surfaces/tui/src/client.rs:557-564` (two error formats). `std::sync::MutexGuard` is `!Send`, and `tokio::spawn` on a multi-thread runtime needs a `Send` future. Not compiled here. Not adopted: rewriting the four other existing `contains("409")` sites of the TUI client (zoom-out-3-2). They sit outside the Wave 5 tickets, and the plan now says that the rule covers the new branches only.""",
)

issue(
    id="M-6",
    title="TUI prompt: contradictory `r` rule, no rendering path on generic schemas, a three-row panel for four commands, open runtime details",
    severity="Major",
    reviewers=["implementation-readiness", "style", "zoom-out", "design", "codebase-details"],
    scope="L278, L305, L322–332, L338–351",
    status="New in round 3. The altitude part of zoom-out-3-9 is the settled A-26 and is dropped.",
    discrepancy=r"""L330 lists `r` as a no-op and then says every key except `Esc`, `Backspace`, and `Enter` appends its `Char`. `render(frame, &mut TuiState)` draws `LedgerDesk`. `render_generic_app(frame, &TuiState, &mut GenericAppView)` draws a generic schema from a different state value. "`render` draws the panel for both views" has no mechanism on a generic schema. `Constraint::Length(3)` shows at most three rows, and `atelier` and `b3zl` expose four commands. Test 7 is named for the generic view but says "`render`". Where the view lives, the initial load, the behaviour after `r` when the active schema disappears, and the footer separators are unstated.""",
    rationale="On a generic schema the user either types into an invisible prompt or sees the wrong table under it.",
    suggestion="PROPOSE FIX",
    justification=r"""Read: `crates/surfaces/tui/src/ui.rs:270` and `:433` take different state types. `run_interactive` (`crates/surfaces/tui/src/client.rs:645`) never constructs a `GenericAppView`. Today its only construction and the only call of `render_generic_app` sit in one unit test (`crates/surfaces/tui/src/lib.rs:209, 221`), so Wave 5 adds the generic view to the event loop. Command counts are 3 for `desk` and 4 each for `atelier` and `b3zl` (`crates/bin/gateway/src/registry.rs:154-158, 440-445, 817-822`). Footers are at `ui.rs:291, 454`. Both render functions now call one `render_command_prompt` on a five-row chunk, and test 7 renders through `render_generic_app`.""",
)

issue(
    id="M-7",
    title="`apply-atelier` records a sidecar-declaring revision as fully applied after its core units",
    severity="Major",
    reviewers=["design", "comprehension", "implementation-readiness"],
    scope="L661, L563, L640–645, L70 (Risks table has no row)",
    status="New in round 3.",
    discrepancy=r"""Step 8 drops every `04_migrations/*` unit, applies the rest, inserts the `runtime.schema_migrations` row, and prints ok. The only guard is the sentence "Wave 5 packages declare no sidecars". Nothing stops an Atelier revision that declares one. Such a revision deploys partially and passes both gates. It can never complete: the exact-SHA re-run short-circuits to `(already applied)`, and `dba-ops backfill --script FILE` has no file to run, because the units exist only in memory.""",
    rationale="The ledger becomes false for that package, and the path is unrecoverable through the tool.",
    suggestion="PROPOSE FIX",
    justification=r"""Read: `crates/forma/src/codegen_sql.rs:34-46` emits `04_migrations/<entity>__<attribute>_<phase>.sql` for every sidecar, and `:1890-1893` names the four phases. `crates/bin/dba-ops/src/main.rs:86-90` is the exclusion. Adopted the design recommendation (fail closed, with a unit test and a Risks row) over the implementation-readiness suggestion (warn or refuse). Refusing is the only outcome that keeps the ledger true.""",
)

issue(
    id="N-22",
    title="`migrate apply --package DIR` changes without a declaration, and L660 says it does not",
    severity="Nit",
    reviewers=["structural", "zoom-out", "implementation-readiness", "design"],
    scope="L563, L639–645, L660",
    status="New in round 3. It sits at the scope of the round-2 fixes M-18 and M-19.",
    discrepancy=r"""L645 gives `migrate apply --package DIR` a new behaviour: a re-run of a recorded `package_sha256` exits `0` with `(already applied)`, and a different digest is refused. The change is in no table and no deviation list. No test runs that command. L660 then says, unqualified, that the command "keeps its current behaviour". The helper takes `dsn: &str` and connects itself, although step 7 already holds a client, and the probe's connection is unnamed. The helper's success text is unstated. The citation "inferred from `main.rs:26, 73`" does not support "no conformance test runs `migrate apply"`.""",
    rationale="A behaviour change to an untested operator command hides inside a step and contradicts the next step.",
    suggestion="PROPOSE FIX",
    justification=r"""Adopted the narrower scope that three reviewers point at and that round 2 already chose for the role assertions ("for `apply-atelier` only"). The probe and the assertions belong to `apply-atelier`. `--package DIR` keeps its behaviour in full. The Alternatives table gains an *Apply scope* row. The helper takes the connected client, both commands print its success text, and the citation names the real evidence. Verified by grep: `crates/conformance/tests/*.rs` hold no reference to `dba-ops` and no `migrate apply` invocation. They do mention `runtime.schema_migrations` and `04_migrations`, so the first wording of this fix ("no `migrate` reference") was too broad and was corrected before install.""",
)

# ---------------------------------------------------------------------------------------------- Nits
issue(
    id="N-1",
    title="The type check admits column constraints. The parser is already there",
    severity="Nit",
    reviewers=["design", "zoom-out"],
    scope="L125, L564, L611–612, L630",
    status="New in round 3. It sits at the scope of the round-2 fix M-4 (the `is_bare_pg_type` scanner).",
    discrepancy=r"""`is_bare_pg_type` admits any lowercase word sequence. `type = "text default now"` or `"text unique"` adds a column constraint that skips the expression-class lint. sqlparser 0.53 with `PostgreSqlDialect` is already a dependency of `crates/forma`, and the same task builds `parse_single_statement`.""",
    rationale="The hardening claims to place every author-controlled string in a validation class. One class has a hole with a one-mechanism fix.",
    suggestion="PROPOSE FIX",
    justification=r"""Measured in a scratch crate against sqlparser 0.53.0 (`.unlazy/wave5-plan-r3/evidence/spg-types.txt`). `SELECT CAST(NULL AS <type>)` rejects `text default now`, `text unique`, `text not null`, `text primary key`, `text generated always as identity`, `tstzrange null`, and `text[] array`. It accepts `text`, `uuid`, `smallint`, `numeric(12,2)`, `character varying (160)`, `timestamp with time zone`, `text[]`, and `tstzrange`. `forma/**/*.toml` hold only `text`, `uuid`, `bigint`, `tstzrange`, and `smallint`, so the zero-drift expectation holds. A charset whitelist in front of the parse closes the literal-escape route (`foo('a\'); …')`). The shape check is specified because `text) , (SELECT 1` also parses as one query.""",
)

issue(
    id="N-2",
    title="Residual-risk row does not say what passes the gate and what contains it",
    severity="Nit",
    reviewers=["implementation-readiness"],
    scope="L169–171",
    status="New in round 3. The second half of design-3-3 (the data-modifying CTE) is folded into this issue; its first half is N-1.",
    discrepancy=r"""Function calls inside expressions and `sql_body` pass the single-statement gate and run later under other roles. The row does not say so. A data-modifying CTE is one statement to the gate. Containment then rests on the read-only transaction and the gateway grants, which the plan does not name.""",
    rationale="The deferral must be explicit for the residual surface to be honest.",
    suggestion="PROPOSE FIX",
    justification=r"""Measured. sqlparser 0.53.0 parses `WITH d AS (INSERT …) SELECT` and `SELECT 1 INTO t2` as one `Statement::Query`. It rejects `WITH d AS (DELETE …) SELECT` with a parser error, so the design reviewer's example is wrong for `DELETE`. In a `READ ONLY` transaction PG 19.0 rejects the CTE, `SELECT INTO`, and `FOR UPDATE` (`.unlazy/wave5-plan-r3/evidence/pg-readonly.txt`). `execute_query` opens such a transaction (`crates/bin/gateway/src/backend.rs:412-436`).""",
)

issue(
    id="N-3",
    title="Citations and hedges that measurement settles",
    severity="Nit",
    reviewers=["structural", "style", "codebase-details", "implementation-readiness", "design"],
    scope="L26, L164, L165, L166, L322, L430, L489, L496, L510, L623, L645",
    status="New in round 3.",
    discrepancy=r"""L166 says only `CREATE DOMAIN` and `CREATE TABLE` collide and cites `codegen_sql.rs:1807`, which is inside a `04_migrations` unit. The temporal foreign-key `ALTER TABLE … ADD CONSTRAINT` also collides. L165 and L430 hedge the axum body limit and the Slint `current-index` reset as unverified. L322 cites `TuiState::new("3.1", 42)` for three call sites; the literal matches one. L26 puts a citation inside a value list. L623 cites a bare path into the cargo registry. L164, L489, L496, and L510 name only "router.rs", without a path.""",
    rationale="Each is a precision defect that a reader can check.",
    suggestion="PROPOSE FIX",
    justification=r"""All verified by reading the cited source: `crates/forma/src/codegen_sql.rs:101` (`CREATE DOMAIN`), `:139-144` (the temporal foreign-key `ALTER TABLE … ADD CONSTRAINT`), `:160, 245, 292` (`CREATE TABLE`), and `:1807` (a `CREATE TABLE` inside `emit_sidecar_phases`, a `04_migrations` unit). `REG/axum-core-0.5.6/src/extract/default_body_limit.rs:127-128` (2 MB for `Bytes`-based extractors). `REG/i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:56-58, 68-70`. `crates/surfaces/tui/src/lib.rs:48, 102, 190`: the literal `TuiState::new("3.1", 42)` matches line 48 only. The other two are `("3.1", 9)` and `("3.2", 7)`, so the two-argument claim holds, and the plan now cites all three lines. The L645 citation disappears with the sentence (N-22).""",
)

issue(
    id="N-4",
    title="The daemon rule is spelled out four times, and two blanket sentences carry no decision",
    severity="Nit",
    reviewers=["style"],
    scope="L37, L80, L116, L121 (the rule), L46 and L99 (the blanket sentences)",
    status="New in round 3.",
    discrepancy=r"""The `ADR-044` rule ("no `Forma` runtime daemon in `crates/strata`") is spelled out four times (L37, L80, L116, L121). L121 appends it to a bullet about DDL roles, where no reader decides anything about daemons. No task proposes a daemon. "Every task preserves all eight" (L99) has no measurable content. "It is not among the installed skills on the authoring workstation" (L46) is a workstation observation with no reader decision.""",
    rationale="Repetition without a decision.",
    suggestion="PROPOSE FIX",
    justification="The rule is stated once at L37, as the plan already satisfies it: `apply-atelier` compiles in memory and starts no service (style-3-5). L80 and L116 keep the `ADR-044` name without the rule, and the L121 sentence is dropped. The ADR list at L33 and the compile-in-memory citation in Task 5 are unchanged. The two blanket sentences are dropped (style-3-6, style-3-7).",
)

issue(
    id="N-5",
    title="Any matched delta injects the `desk` state strip, not only a `desk` delta",
    severity="Nit",
    reviewers=["style"],
    scope="L63",
    status="New in round 3.",
    discrepancy="L63 says a `desk` delta still injects the `desk` state strip into generic pages. Any delta for the same tenant and app instance re-queries `desk.list_work_items` and emits `board` and `state`.",
    rationale="Calibration.",
    suggestion="PROPOSE FIX",
    justification="Read: `crates/surfaces/web/src/router.rs:525-579`.",
)

issue(
    id="N-6",
    title="Five word-level defects",
    severity="Nit",
    reviewers=["style"],
    scope="L102, L168, L209–210, L301, L332",
    status="New in round 3.",
    discrepancy=r"""L168 sets prose in a code span (`Task 6`). The L301 test name claims "without overflow", and the test asserts no panic and footer tokens only. L209–210 say only "backend.rs" calls the two functions; the `registry.rs` unit tests call both. L102 is passive with no owner. L167 says cells clip "at the terminal edge"; they clip at each column edge.""",
    rationale="Precision.",
    suggestion="PROPOSE FIX",
    justification="Read: as-reviewed L222–226. The Task 1 unit tests the plan itself specifies (`atelier_preview_returns_structured_diagnostics_for_valid_3vl_and_mismatch` and `roles_allow_enforces_atelier_viewer_or_author`) call both functions. Neither function exists in the repository today (grep), so the old sentence described a post-task state that Task 1 falsifies. The L301 name becomes `generic_app_view_renders_wide_schema_and_keeps_footer_tokens_at_60x20`. The blank-required-argument behaviour (codebase-details-3-11) is stated with the prompt description.",
)

issue(
    id="N-7",
    title="GLOSSARY `_Avoid_` lists differ from `0523` §2",
    severity="Nit",
    reviewers=["style"],
    scope="L832–835",
    status="New in round 3.",
    discrepancy="`0523` §2 lists `hardcoded tab`, `app router`, `browser compiler`, `direct forma dep`, `auto-DDL daemon`, and `RLS bypass migration`. The plan substitutes new terms, so two lists would compete.",
    rationale="Two vocabularies for one term.",
    suggestion="PROPOSE FIX",
    justification="The entries take the `_Avoid_` terms of `0523` §2 (`docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:95-97`) and the `**Term**:` / `_Avoid_:` form of their neighbours (`GLOSSARY.md:55-57`). The edit is inside the Task 6 tail replacement (N-16).",
    folded="N-16",
)

issue(
    id="N-8",
    title="Undefined or unlinked terms, and IR field names given without paths",
    severity="Nit",
    reviewers=["comprehension"],
    scope="L34–38, L71, L56, L625, L634–636, L770",
    status="New in round 3.",
    discrepancy=r"""`0522` is a bare number. "Wayfinder map ticket", `I-2`, "Seam 1", and "Wave 3 surface" have no link or definition. `0508` gets a path only at L93. "reverted-Beta4" is undefined. `policy_epoch` is a state field, an error class, and a revocation trigger, but the plan never says what counts it. The validation table names fields in prose ("the temporal key and temporal foreign-key column names"). The origin of `PGAAF_OPERATOR_PASSWORD` is unstated.""",
    rationale="A fresh reader must guess paths and terms.",
    suggestion="PROPOSE FIX",
    justification=r"""Read: `sql/kernel/02_runtime_schema.sql:37, 462` (counter and `MAX`), `crates/foundation/src/lib.rs:21` and `crates/surfaces/http/src/router.rs:116` (header), `crates/conformance/tests/tier2_distributed.rs:406` (the only writer). `crates/forma/src/linter.rs:33` names the reverted SQL/PGQ constructs. `crates/forma/src/ir.rs` gives each row its field path. The password origin is stated in the role bootstrap (B-1).""",
)

issue(
    id="N-9",
    title="The only sentence-case H3",
    severity="Nit",
    reviewers=["structural"],
    scope="L148",
    status="New in round 3. Moving the H3 out of Alternatives is not adopted; header placement is the settled N-5 of round 2.",
    discrepancy="\"Declared deviations from the tickets and `0523`\" is the only H3 in sentence case. The other H3s are Title Case.",
    rationale="Consistency.",
    suggestion="PROPOSE FIX",
    justification="Case only.",
)

issue(
    id="N-10",
    title="Task 6 declares the shared fixtures and helper inside test 3, after tests 1 and 2 use them",
    severity="Nit",
    reviewers=["structural"],
    scope="L694–695, L703, L714–769",
    status="New in round 3.",
    discrepancy="Test 1 says 'through `register_inventory_revision` (test 3). The valid TOML is that fixture'. The fixture and the helper appear later, nested inside test 3. The text itself says 'once at the top of the file'.",
    rationale="Top-to-bottom order.",
    suggestion="PROPOSE FIX",
    justification="The fixtures and the helper move ahead of the test list. The fence bodies are unchanged (the structural check compares them).",
)

issue(
    id="N-11",
    title="Task 4 Step 5 title promises an `A7` check that the command does not run",
    severity="Nit",
    reviewers=["structural"],
    scope="L537–539",
    status="New in round 3.",
    discrepancy="The title reads '`A7`/`A8` conformance checks'. The command runs only `a8_web_surface_has_zero_js_toolchain_artifacts`. Task 1 Step 5 runs the `A7` test.",
    rationale="Title and command disagree.",
    suggestion="PROPOSE FIX",
    justification="Read: `crates/conformance/tests/static_dag_and_purity.rs:294, 490`.",
)

issue(
    id="N-12",
    title="Alternatives table: plan-level rows are indistinguishable and four are missing",
    severity="Nit",
    reviewers=["structural"],
    scope="L134, L141–146",
    status="New in round 3.",
    discrepancy="The intro promises 'plus the plan-level choices', but every row carries a `qN` label. Four plan-level choices have no row: lexicographic header order, `[c]` on `desk`, the urlencoded-only preview body, and the scope of the occupancy probe.",
    rationale="The Alternatives Rule is met for every `0523` seam and not for the plan's own choices.",
    suggestion="PROPOSE FIX",
    justification="The new rows carry a `(plan)` label and a technical rejection reason.",
)

issue(
    id="N-13",
    title="Task 1: the shape of `diagnostics` and the third existing error text are unstated",
    severity="Nit",
    reviewers=["implementation-readiness", "codebase-details", "zoom-out"],
    scope="L248",
    status="New in round 3. The re-plumbing part of zoom-out-3-3 is the settled A-24 and is dropped.",
    discrepancy="`compile_and_check` returns `Err(FormaPreviewResult)`. The plan gives two diagnostic prefixes. The third existing detail, `Forma IR validation failed: {e}`, is missing. The mismatch text needs the supplied digest, which the structured result does not carry. The plan does not say whether several lint violations yield one entry or several.",
    rationale="The implementer chooses the error texts.",
    suggestion="PROPOSE FIX",
    justification="Read: `crates/bin/gateway/src/registry.rs:413-428`. `diagnostics` holds exactly one entry, the `detail` of the `SurfaceError` that `verify_atelier_revision_forma` returns for the same input. The three texts stay byte-identical.",
)

issue(
    id="N-14",
    title="Argument parser rules and blank required arguments",
    severity="Nit",
    reviewers=["implementation-readiness", "codebase-details"],
    scope="L237, L328",
    status="New in round 3.",
    discrepancy="The tests require stripping `p_` and `DEFAULT 2`, but the other rules of the Web parser are not restated. The prompt omits a blank key from the payload, and `CreateWorkItemCommand.priority: i16` has no default, so a blank priority returns `400`.",
    rationale="The implementer re-derives rules that exist, and must decide on defaults.",
    suggestion="PROPOSE FIX",
    justification="Read: `crates/surfaces/web/src/views.rs:262-274`. `crates/decisions/ledgerdesk/src/generated/mod.rs:53-56`. The prompt does not pre-fill defaults. It shows the gateway `400` as `error` and stays open.",
)

issue(
    id="N-15",
    title="Slint Schema Switcher bar has no composition",
    severity="Nit",
    reviewers=["implementation-readiness"],
    scope="L413–417",
    status="New in round 3.",
    discrepancy="The step says 'render the Schema Switcher button bar' and does not say whether it holds one button per schema or previous and next, nor how the active schema is marked.",
    rationale="A layout decision left open.",
    suggestion="PROPOSE FIX",
    justification="Read: `REG/i-slint-compiler-1.14.1/widgets/fluent/button.slint:11-17`. `Button` declares `checkable` and `checked`. `Button` and `HorizontalBox` are already imported (`crates/surfaces/desktop-slint/ui/app.slint:1`).",
)

issue(
    id="N-16",
    title="Task 6: `G8` lints `0523` before Step 6 edits it, and the `G5` gate omits the Forma tests",
    severity="Nit",
    reviewers=["implementation-readiness", "zoom-out"],
    scope="L801–841",
    status="New in round 3.",
    discrepancy="Step 5 runs the STE lint on `0523`. Step 6 then edits `0523`. The GATES.md doc-sync adds `crates/forma` to the owned paths but leaves the `G5` `CHECK` at `cargo test -p pgaaf-bin-dba-ops`, although Task 5 owns hardening tests in `crates/forma`.",
    rationale="The gate lints a stale file and skips owned tests.",
    suggestion="PROPOSE FIX",
    justification="Read: `.unlazy/wave5-interactive-atelier/GATES.md:27-30`. Doc-sync becomes Step 5, the gates Step 6, and the handoff Step 7. Every cross-reference is renumbered. The tail replacement also carries the edits of N-7, N-20, B-2, and the `0523` §4.4 bullet of M-1.",
)

issue(
    id="N-17",
    title="Preview handler runs the form extractor before authentication, and two replies are unspecified",
    severity="Nit",
    reviewers=["design", "codebase-details", "comprehension"],
    scope="L457, L492, L499–501",
    status="New in round 3.",
    discrepancy="`Form<FormaPreviewRequest>` as an argument extractor buffers up to 256 KiB and answers `400`, `413`, or `415` before authentication. The existing `handle_web_command` defers extraction until after `authenticate_request` and `verify_same_origin`. The plan does not name the reply for a failed upfront `discover` on `/web/events`, nor for a `401` on the preview route. '`desk` counts as explicit' leaves the omitted-value behaviour open.",
    rationale="An unauthenticated request reaches the body parser, and two error paths are decisions.",
    suggestion="PROPOSE FIX",
    justification="Read: `crates/surfaces/web/src/router.rs:251-267` (the pattern to copy). `REG/axum-0.8.9/src/extract/rejection.rs:107-112` and `REG/axum-core-0.5.6/src/extract/rejection.rs:12` (the `413` variant to keep).",
)

issue(
    id="N-18",
    title="Two limits that are deliberate but unstated: no undeploy path, no multi-line arguments in TUI or Desktop",
    severity="Nit",
    reviewers=["design"],
    scope="L67–74, L283, L332, L417",
    status="New in round 3.",
    discrepancy="No `dba-ops` command drops a schema or retracts a ledger row. The TUI input and the Slint `LineEdit` take one line, so `atelier.register_revision` is impractical on both surfaces. Neither limit is named.",
    rationale="A Non-Goal makes each gap deliberate.",
    suggestion="PROPOSE FIX",
    justification="Read: `forma/atelier/models/atelier.toml:234-235` (`manifest_toml` and `models_toml` are `text` parameters).",
)

issue(
    id="N-19",
    title="The SSE test asserts the first delta",
    severity="Nit",
    reviewers=["design"],
    scope="L708",
    status="New in round 3.",
    discrepancy="The test opens the stream after the `desk` smoke created a work item. It then requires the first `SseMessage::Delta` to match `atelier`. A late `desk` delta from the smoke fails the test for no defect.",
    rationale="A fragile assertion in the live gate.",
    suggestion="PROPOSE FIX",
    justification="The test loops under the 10 s timeout, checks the predicate on every delta, and passes on the first `atelier.*` delta.",
)

issue(
    id="N-20",
    title="The plan contradicts itself on Linear writes",
    severity="Nit",
    reviewers=["zoom-out"],
    scope="L14, L158, L822, L836",
    status="New in round 3.",
    discrepancy="L158 says 'Linear writes are operator-gated'. L14 moves six tickets, L822 posts comments and closes them, and L836 files five tickets. The tracker profile gates git only. Moving all six tickets to `In Progress` before Task 1 also pre-dates work on Tasks 2–6.",
    rationale="The executor cannot tell whether it writes to the tracker.",
    suggestion="PROPOSE FIX",
    justification="Read: `docs/agents/issue-tracker.md:30-35`. The tracker profile gates git only (rule 4). The router makes task state a tracker concern and the operator owns every tracker write. Each Linear action is now an operator action: a per-task move, the closeout after handoff, and the follow-up tickets as proposals.",
)

issue(
    id="N-21",
    title="The `A4` negative uses `POST` on a GET-only route",
    severity="Nit",
    reviewers=["codebase-details"],
    scope="L781",
    status="New in round 3.",
    discrepancy="`POST /v3/queries/inventory.list_items` would yield `405`. The route accepts `GET` only.",
    rationale="The asserted `404` needs the right verb.",
    suggestion="PROPOSE FIX",
    justification="Read: `crates/surfaces/http/src/router.rs:73`.",
)

issue(
    id="N-23",
    title="CONTEST: `docs/05-architecture/0598-index.md` already lists the Wave 5 terms",
    severity="Nit",
    reviewers=["implementation-readiness"],
    scope="Task 6 doc-sync list",
    status="New in round 3. Contested on evidence.",
    discrepancy="The reviewer states that `docs/05-architecture/0598-index.md` gets no entry for the three new terms.",
    rationale="The premise is false on disk.",
    suggestion="CONTEST",
    justification="Read: `docs/05-architecture/0598-index.md:65` (the `0523` topic row), `:70` (Atelier Deployment Pull), `:84` (Forma Preview Seam), `:99` (Schema Switcher). `docs/05-architecture/0501-contents.md:49` lists `0523`. Both files carry uncommitted edits by the document author and are not this plan's to touch. No edit.",
)

issue(
    id="N-24",
    title="CONTEST: an inline dialect temporary compiles",
    severity="Nit",
    reviewers=["codebase-details"],
    scope="L623",
    status="New in round 3. Contested on measurement.",
    discrepancy="The reviewer states that `Parser::new(&PostgreSqlDialect {}).try_with_sql(sql)` with an inline temporary fails E0716 and needs a bound `dialect` local.",
    rationale="The claim was inferred from the type signature and not compiled.",
    suggestion="CONTEST",
    justification=r"""Measured: a scratch crate with `sqlparser = "=0.53.0"`, edition 2024 like `crates/forma`, rustc 1.100.1. The plan's exact form (`Parser::new(&PostgreSqlDialect {}).try_with_sql(sql).map_err(|e| e.to_string())?`) compiles. So do the `.unwrap()` and explicit `match` forms. A control (`let s: &str = String::from("abc").as_str();`) fails E0716. `&PostgreSqlDialect {}` is a promotable constant expression. Evidence: `.unlazy/wave5-plan-r3/evidence/spg-e0716-v_q-build.txt` and `spg-e0716-control-build.txt`. No edit.""",
)


# Render order: Blockers, Majors, then Nits, each by number. N-22 was first rated Major and demoted to a
# Nit bundle before the report was written (all four of its raw findings are Nits; a severity is not
# the Elephant's to change), so its entry still sits in the source between the Majors.
_RANK = {"B": 0, "M": 1, "N": 2}
ISSUES.sort(key=lambda i: (_RANK[i["id"][0]], int(i["id"].split("-")[1])))
