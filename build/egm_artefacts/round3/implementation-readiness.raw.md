# Implementation Readiness Review — Wave 5 plan (842 lines)

Mode: REVIEW. Standard: Implementation Readiness (Zero-Decision Rule, Phasing, Target Scope, Actionable Steps, Test Plan).
No builds or tests were run. Every claim below comes from reading source, except one `wc -c` byte count of the plan's inline JS text (998 bytes).

## Findings

### 🔴 B1 — The mandated non-superuser `--dsn` role cannot create the target schema

- **Scope:** lines 121, 660, 770 (consequence: 778, 794); related 643.
- **Finding:** The plan defines the `--dsn` role as a non-superuser, non-bypassrls login role that is a member of `pgaaf_migration_owner` and `pgaaf_kernel_exec` (121, 660). Test 3 creates exactly that role (770). The first statement of generated unit 01 runs as the session role, before any `SET LOCAL ROLE`:
  `CREATE SCHEMA IF NOT EXISTS {schema} AUTHORIZATION pgaaf_migration_owner;`
  PostgreSQL requires `CREATE` on the current database for `CREATE SCHEMA`. The kernel grants no database-level privilege anywhere. The first positive `apply-atelier` in test 3 (778) therefore fails on unit 01 for `inventory`, and `G6` cannot pass.
- **Related gaps in the same role definition:**
  - Line 770 justifies the role only for object creation. Three more owner-level statements also run as the session role: `GRANT USAGE ON SCHEMA … TO …` (unit 01), `GRANT CREATE ON SCHEMA … TO pgaaf_kernel_exec` and `REVOKE CREATE ON SCHEMA …` (unit 03, after `RESET ROLE`). Membership in the owning role should satisfy them, but that is not verified.
  - Apply Gate 2 runs `plpgsql_check_function` as this non-superuser. plpgsql_check may use a reduced checking mode for non-superusers, which would make the gate weaker than the superuser path without failing. Not verified.
  - No conformance test has ever run `migrate apply` (grep of `crates/conformance/tests`), so the non-superuser path is unproven.
- **Guidance:**
  1. Add `CREATE` on the target database to the `--dsn` prerequisite (121) and to the step 7 assertions (660).
  2. In test 3, run `GRANT CREATE ON DATABASE {db_name} TO pgaaf_apply_operator;` on the admin client after `CREATE ROLE`.
  3. Replace the sentence at 770 with the full list of session-role statements and the privilege each needs.
  4. Before Task 6, run one manual check on the harness as the apply role (`CREATE SCHEMA probe AUTHORIZATION pgaaf_migration_owner`) and check what Gate 2 returns for a non-superuser.
- **Rationale:** The plan cannot be executed as written: the live proof of the feature's main path cannot go green.
- **Evidence:** `crates/forma/src/codegen_sql.rs:81-96, 387, 398-403`; `sql/kernel/03_ledgerdesk_reference.sql:8-14`; `sql/kernel/04_atelier_app.sql:8-14, 291, 837`; `sql/kernel/01_roles_and_extensions.sql` (whole file); grep for `ON DATABASE` under `sql/` and `crates/` returns only a comment in `optional_seams.rs`; `crates/bin/dba-ops/src/main.rs:149-161`.
- **Verification:** Reading only. The PostgreSQL privilege rule is from documentation knowledge and was not run on the harness.

### 🟡 M1 — Task 3's `refresh_active_schema` does not fit the existing sharing model

- **Scope:** lines 420-437 (mainly 432, 423).
- **Finding:** Line 432 specifies `async fn refresh_active_schema(client: &amp;DesktopClient, state: &amp;mut DesktopState)`.
  - **Lock across await:** `pgaaf-desktop.rs` shares state as `Arc&lt;std::sync::Mutex&lt;DesktopState&gt;&gt;` inside `tokio::spawn`ed tasks on a multi-thread runtime. Passing `&amp;mut DesktopState` forces the caller to hold the guard across the helper's HTTP awaits. That future is not `Send` on macOS, so it fails to compile on this darwin workstation. On Linux it blocks the UI thread's `state.lock()` for each request. The existing code awaits first and locks afterwards.
  - **Default list contract:** For non-`desk` schemas the helper needs the default list contract. `DesktopState` stores `operations: Vec&lt;DiscoveredOperation&gt;` (423), but the only selector is `DiscoveryEnvelope::default_list_query`. The plan does not say how the contract id is derived.
  - **Error detection:** The error rule keys on 404/401/403/409, but the desktop client formats errors as `"{title} ({status}): {detail}"`. The `starts_with("HTTP 404")` rule (351) is given only for the TUI, whose format differs. No detection rule and no extraction rule for "the problem detail" is given for Desktop.
- **Guidance:** Split the helper into I/O and a pure reducer, for example `fetch_active_schema(client, active_schema, default_list, after_token) -&gt; Result&lt;RefreshOutcome, String&gt;` plus `DesktopState::apply_refresh`. State how the default list contract is derived (store the envelope in `DesktopState`, or add a slice-based helper to Task 1). Give the Desktop error-detection rule, or return the HTTP status from `execute_query_raw` instead of parsing strings.
- **Rationale:** Each point is a design decision the plan leaves open; the literal signature does not compile on the plan's own GUI-lane workstation.
- **Evidence:** `crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs:7, 17-22, 30, 36-41, 57-62, 147-156`; `crates/surfaces/desktop-slint/src/client.rs:435-446`; `crates/surfaces/tui/src/client.rs:557-564`; `crates/foundation/src/lib.rs:109`.
- **Verification:** Reading only; the compile behaviour was not executed.

### 🟡 M2 — The TUI prompt panel height cannot show the command list

- **Scope:** line 332 (with 324).
- **Finding:** The panel is fixed at `Constraint::Length(3)` and `SelectCommand` "lists one command per row". `atelier` and `b3zl` each expose four commands; `desk_operator` gets three. A bordered paragraph at height 3 shows one content row, an unbordered one shows three. The picker therefore clips its own list for two of the three shipped schemas. Border, scroll state, and wrapping of long contract ids are unspecified. `InputArgs` needs two rows (input plus error) at the same height.
- **Guidance:** State the frame (borders or none). Make `SelectCommand` a `List` whose `ListState` follows `selected`, with height at least 5. Add a 60x20 render test with four commands asserting the selected row is visible when `selected == 3`.
- **Rationale:** Design decision left open, with a functional effect on the feature's main interaction.
- **Evidence:** `crates/bin/gateway/src/registry.rs:154-158, 440-445, 817-822`; `crates/surfaces/tui/src/ui.rs:302-313` (existing constraint pattern).
- **Verification:** Reading only.

### 🟡 M3 — "One `deny`" is wrong: two crates use `#![deny(unsafe_code)]`

- **Scope:** line 841.
- **Finding:** The follow-up ticket text says the workspace has "one `deny`". `crates/surfaces/rex/src/lib.rs:1` is `#![deny(unsafe_code)]`, as is `crates/surfaces/desktop-slint/src/lib.rs:5`. The correct statement is: 19 crates, 18 headless members, 17 `forbid`, 2 `deny`.
- **Guidance:** Fix the ticket text before filing it.
- **Rationale:** This is a false statement about current code that the follow-up ticket's reader inherits. I kept it at Major only because it affects ticket text, not Wave 5 code.
- **Evidence:** grep of every crate root under `crates/`; `README.md:5, 15, 32`; root `Cargo.toml`.
- **Verification:** Reading (grep) only.

### 🟢 Nits

1. **Lines 563, 640-664 — dba-ops helper and probe placement.** `apply_compiled_sql_units` takes `dsn: &str`, yet step 7 already connects for the role assertions. Line 640 says the occupancy probe runs "before `BEGIN;`" without saying which connection or function holds it. The implementer chooses between a second connection (probe and DDL on different sessions) or a different signature. The helper's success string is also unstated (`cmd_migrate_apply` prints `contracts={meta_cnt}` today). Pass `&amp;Client` into the helper, place the probe inside it, and give the success string for both commands. Evidence: `crates/bin/dba-ops/src/main.rs:199-202`.
2. **Lines 78, 248 — Task 1 diagnostics.** `compile_and_check` returns `Err(FormaPreviewResult)` and `verify_atelier_revision_forma` "maps `Err(result)` to its existing error". Only two diagnostic prefixes are given. The third existing detail, `Forma IR validation failed: {e}`, and the mapping back to `SurfaceError::bad_request(detail, cid)` are not stated. Evidence: `crates/bin/gateway/src/registry.rs:413-428`.
3. **Line 237 — `parse_operation_args` normalisation.** The tests require stripping `p_` and `DEFAULT 2`, but the current Web parser's other rules are not restated: lowercase the type, `text` for a missing type, `DEFAULT` matched with surrounding spaces. Evidence: `crates/surfaces/web/src/views.rs:260-280`.
4. **Lines 314-362 — TUI runtime details left open.** Where the `GenericAppView` lives (local or `TuiState` field), the initial load for `--schema &lt;non-desk&gt;`, and the behaviour after `r` when the active schema is no longer discovered are not specified. Footer token separators (322, 331) are also unstated. At 330, "`r` … change nothing" conflicts with "every key except `Esc`, `Backspace`, and `Enter` appends its `Char`"; reword as "does not trigger its global shortcut".
5. **Lines 413-417 — Slint Schema Switcher bar.** Composition is unspecified (one button per schema or previous/next, and how the active one is marked).
6. **Lines 44, 556 vs 0523 §4.4 and ticket S-1035 — undeclared deviation.** Those name the second DSN `OPERATOR_MTLS_DSN`. The plan renames it `&lt;OPERATOR_DSN&gt;` and drops the client-certificate requirement. Add it to "Declared deviations" (148-157).
7. **Lines 801-835 — gate order.** Step 5 runs the STE lint on `0523` before Step 6 edits `0523` §4.2 (825). Move the doc-sync before the lint, or re-run the lint after it.
8. **Line 166 — citation precision.** `codegen_sql.rs:1807` is the shadow table in a `04_migrations/` script that apply excludes. The temporal foreign-key `ALTER TABLE … ADD CONSTRAINT` (133-153) is a core-unit statement that does collide and is missing from the "only" list. Harmless because of the short-circuit.
9. **Lines 169-171 — residual-risk row incomplete.** Function calls inside expressions and `sql_body` that pass the single-statement gate are not restricted. They run later as `pgaaf_gateway_role` (queries, read-only transaction) or inside the generated `SECURITY DEFINER` command templates as `pgaaf_kernel_exec` (`default`, `set_columns`). Add one sentence so the deferral is explicit.
10. **Line 661 — sidecars.** `apply-atelier` records `runtime.schema_migrations` while skipping `04_migrations/` for a revision that declares sidecars. That is a silent partial deployment; consider a stderr warning or a refusal.
11. **Doc hygiene.** `0598-index.md` is in the `GATES.md` `OWNS` list but gets no entry for the three new terms.

## Dependency and database claims checked

Verified by reading source:
- **sqlparser 0.53.0:** `parse_statements` stops at a bare `END` (`src/parser/mod.rs:423-426`). `try_with_sql` (387) and `peek_token` (3329) exist. `ParserError` displays as `sql parser error: …`. The plan's expected gate details at 598-605 and 704-705 follow.
- **crossterm 0.28.1:** CSI Z maps to `KeyCode::BackTab` (`src/event/sys/unix/parse.rs:163-164`).
- **axum 0.8.9 / axum-core 0.5.6:** the default body limit is 2,097,152 bytes (`ext_traits/request.rs:319`). `FormRejection` carries `BytesRejection`, and `LengthLimitError` maps to 413. The 256 KiB cap and the kept 413 at 459-501 are implementable.
- **Slint 1.14.1:** `ComboBox` exists with `model: [string]`, `current-index`, `current-value` (`i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:9-14`).
- **Existing fixtures vs the new validation rules:** all `pg_type`, partition, `outbox_intent_type`, `domain`, `default`, and `check` values in the three Forma fixtures satisfy the classes at 123-127, so the zero-drift expectation at 674 holds.
- **Delta payload shape:** `/v3/events/{id}` frames carry `events[*].contract_id` (`crates/surfaces/http/src/router.rs:309-324`), so `sse_payload_matches_schema` works on the TUI and Desktop stream.
- **Line citations:** all checked line citations for the gateway, foundation, TUI, Web, forma, kernel SQL, CI, harness, and Wave 4 test files match the files on disk.
- **Other current-state claims:** the old coercion error strings have no test pinning them (grep). The plan's required `INLINE_JS` is 998 bytes.

Not verified:
- ratatui cell clipping at `Constraint::Fill(1)` (167).
- Slint resetting `current-index` on model change (430; the plan says so itself).
- `tokio-postgres` cannot decode `tstzrange` (657).
- `SYSTEM_USER` format under password auth (711).
- Every PostgreSQL privilege rule in B1.

## Standard audit

- **Target scope and file boundary:** present. The table at 86-93 and the per-task Files lists cover every path the tasks touch; no task needs an edit outside its list. The conformance `Cargo.toml` needs no new dev-dependency.
- **Phasing and checkpoints:** each task ends with a test run, and owned paths are disjoint.
- **Actionable steps and test plan:** detailed, apart from the gaps above.

STATUS: completed — 1 Blocker, 3 Major, 11 Nit — read in full: target plan, persona, standard, A, B, C, E, J, K (foundation lib.rs, gateway registry.rs/backend.rs/lib.rs), L (tui ui.rs/client.rs/lib.rs), M (desktop-slint lib.rs, ui/app.slint, bin/pgaaf-desktop.rs), N (web router.rs, views.rs, auth.rs), O, P (Cargo.toml, lib.rs, linter.rs, package.rs, ir.rs, bin/forma.rs), R (conformance Cargo.toml, src/lib.rs), S (01_roles_and_extensions.sql), T (all six fixture files), V (root Cargo.toml, ci.yml, docker-compose.yml, Dockerfile.pg19), I (AGENTS.md, CODING_STANDARDS.md, README.md, issue-tracker.md); sampled only: D, F, G (0522, not read), H, L (cli main.rs), M (desktop client.rs), N (web lib.rs), P (codegen_sql.rs, lines 1-939, 1180-1330, 1640-1944), Q, R (wave4_consumer_apps.rs, tier1_axioms.rs, static_dag_and_purity.rs), S (02, 03, 04, 05), U (b3zl generated mod.rs only), V (Cargo.lock), W (sqlparser mod.rs, crossterm, axum, axum-core, i-slint-compiler, by grep), I (GLOSSARY.md)
