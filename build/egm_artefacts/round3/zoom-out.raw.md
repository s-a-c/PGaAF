`ROOT` = `/Users/s-a-c/Projects/s-a-c/PGaAF/main`; `REG` = `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f`. Target citations are line numbers on disk in `$ROOT/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md`.

## Standard checks

- **§0 Context sufficiency:** pass. The goal, the four-gap problem statement, the non-goals and the A/B/C references give a fresh reader the what and the why.
- **§1 Root problem focus:** pass. Tasks map 1:1 to 0523 q1–q5 and S-1038. The two scope additions beyond the tickets (Forma hardening, occupancy probe) are argued at the root.
- **§2 Simplicity and §4 Leverage existing:** one Blocker and one Major below, plus N1–N6. Reuse is otherwise good (`verify_schema_hash`, `connect_checked`, `is_safe_ident`, lifting the web helpers into foundation).
- **§3 Anti-weeds:** N7.

## Blocker

**B1. The non-superuser `--dsn` role model is missing `CREATE` on the database**
- **Scope:** line 44; lines 121–122; Task 5 line 660; Task 6 lines 770 and 778.
- **Finding:** The plan states the `--dsn` prerequisites as non-superuser, non-bypassrls, and member of `pgaaf_migration_owner` and `pgaaf_kernel_exec`. Line 660 asserts exactly that, and line 770 provisions exactly that role.
- Generated unit 01 opens with `CREATE SCHEMA IF NOT EXISTS {schema} AUTHORIZATION pgaaf_migration_owner;`, run as the session role before any `SET LOCAL ROLE` (`$ROOT/crates/forma/src/codegen_sql.rs:81-85`).
- PostgreSQL requires the invoking user to hold `CREATE` on the current database for that statement. `CREATE` is not a default `PUBLIC` privilege on databases (only `CONNECT` and `TEMPORARY`).
- No `GRANT ... ON DATABASE` exists in `$ROOT/sql/`, `$ROOT/infra/` or `$ROOT/crates/conformance/`. The ephemeral database is created by a bare superuser `CREATE DATABASE` (`$ROOT/crates/conformance/tests/wave4_consumer_apps.rs:187-190`).
- Every existing kernel or package apply runs as the superuser (`wave4_consumer_apps.rs:210-214`), so a non-superuser apply has never run (line 645 agrees).
- **Consequence:** the positive `--channel stable` apply at line 778 fails on the first statement, so `G6` cannot pass as written. The operator prerequisite at line 121 is incomplete for real deployments.
- **Verification:** I fetched the PostgreSQL documentation (`sql-createschema.html`; `ddl-priv.html`, default privileges and the row `DATABASE | CTc | Tc`) and read the sources above. Not executed against PG 19.
- **Rationale:** one grant closes it. A prerequisite list presented as complete is worse than a shorter one. Add `GRANT CREATE ON DATABASE &lt;db&gt; TO &lt;apply login&gt;` at lines 121 and 770 and to the 0508 §5 doc-sync. Optionally assert `has_database_privilege(current_user, current_database(), 'CREATE')` in step 7.
- **Checked, not a second gap:** the `GRANT ... TO pgaaf_gateway_role, ...` lines in unit 01 run as a member of the owning role. The documentation allows this (recorded as granted by the owner).

## Major

**M1. Desktop status-code detection is unspecified, and the TUI rule does not transfer**
- **Scope:** lines 389 and 432, against line 351.
- **Finding:** `execute_query_raw` and `execute_command_raw` return `Result&lt;_, String&gt;`. Line 432 prescribes behaviour per status (404 inline and keep rows, 401/403 revoked, 409 revoked plus reason) without saying how to recover the status from the string.
- The TUI rule at line 351 (`starts_with("HTTP 404")`) relies on the TUI text `HTTP {status} {title}: {detail}` (`$ROOT/crates/surfaces/tui/src/client.rs:557-564`).
- Desktop formats problem responses as `{title} ({status}): {detail}` (`$ROOT/crates/surfaces/desktop-slint/src/client.rs:435-446`), so `Not Found (404): ...`. No Desktop test pins detection.
- Line 351 also rewrites one of five existing `contains("409")` sites (`tui/src/client.rs:676, 720, 747, 799, 831`) and leaves four.
- **Rationale:** Wave 5 adds status-dependent branches in two crates on two string formats. The structural fix is cheaper: return the status (a typed error or `ProblemDetails`) from both raw methods and match on it. If strings stay, line 432 needs a detection rule like line 351.
- **Verification:** source read.

## Nit

**N1. The preview re-plumbs the existing `verify_atelier_revision_forma`** (lines 190–191, 196, 209, 248)
- The plan adds `compile_and_check` with an awkward `Result&lt;(FormaPackage, String), FormaPreviewResult&gt;`, a new `pub(crate) preview_atelier_revision_forma`, and a re-plumbed error path.
- `FormaPreviewResult` also overlaps the existing `VerifiedFormaRevision` (`$ROOT/crates/bin/gateway/src/registry.rs:397-434`).
- Simpler: call the existing function from `preview_forma_revision` and map `Err(SurfaceError)` to `valid: false` with `diagnostics = [problem.detail]`. The computed digest and unit count are already in that string.
- The plan does not say whether a multi-violation `FormaError::SqlLint` yields one `diagnostics` entry or one per violation.

**N2. Wave 5 adds new duplicated wrapper code while lifting other helpers into foundation** (line 71; lines 287–288, 317–321, 331, 389, 401, 423–430)
- Task 3 adds a second `RawQueryResult`, a second `execute_query_raw` and `execute_command_raw`. `SseMessage`, `SseLineParser` and `CommandCallResult` are already duplicated (`tui/src/client.rs:49-85, 423-533`; `desktop-slint/src/client.rs:36-57, 254-367`).
- The stated reason, "disjoint ticket ownership", does not hold. Task 1 is the shared foundation hub both Task 2 and Task 3 consume. The DTOs and the SSE line parser are pure and fit beside `coalesce_event_stream`.
- `sse_refresh_decision` and `sse_matches_active_schema` are one-line wrappers around a one-line foundation function.
- `GenericAppView.authorized_commands` and `.discovered_schemas` plus `apply_envelope` copy state already in `TuiState.envelope`, which `render_generic_app` receives.

**N3. The Web "handoff to commit" is unimplementable on the fetch path** (lines 506, 514, 535)
- "On the `fetch` path, the server renders the dialog's textareas from the same submitted values on the next page load" cannot happen. There is no page load, and a later load has no POST body.
- Simpler structure: one pair of TOML textareas inside the existing `atelier.register_revision` dialog (already outside `#app-region` per 0513 §6) with a second submit button targeting the preview route. That removes the duplicate form, the pre-fill logic and the handoff text.

**N4. `is_bare_pg_type` is a hand-written scanner beside an existing parser** (lines 612, 623, 630)
- `sqlparser` 0.53 with `PostgreSqlDialect` is already a dependency of `crates/forma`, and the plan builds `parse_single_statement` in the same task.
- Parsing `SELECT CAST(NULL AS &lt;pg_type&gt;)` through that gate reuses one mechanism and has no scanner grammar to maintain.

**N5. Task 5 structure and gate drift** (lines 563, 640, 645, 660, 828–831)
- `apply_compiled_sql_units(dsn: &amp;str, ...)` connects itself, so the step-7 assertions need a second `--dsn` connection. Taking `&amp;Client` keeps the pre-checks and the DDL on one session.
- The occupancy probe changes `migrate apply --package DIR` behaviour with no test and outside the deviation list. Scoping it to `apply-atelier` leaves the directory command untouched.
- The GATES.md doc-sync does not add `-p pgaaf-forma` to the `G5` CHECK (`$ROOT/.unlazy/wave5-interactive-atelier/GATES.md:27-30`), although Task 5 owns the hardening tests.

**N6. A third copy of the test harness** (line 687)
- "To keep Task 6 file ownership disjoint" is vacuous. No other Wave 5 task touches `crates/conformance/`.
- `MockIdp` and the `Wave4Env` bootstrap (`$ROOT/crates/conformance/tests/wave4_consumer_apps.rs:74-290`) could move to `crates/conformance/src/lib.rs` in the same task, instead of being copied and then consolidated by a follow-up ticket.

**N7. Altitude drops, one self-contradictory** (lines 326, 330–332, 415–417, 430)
- Line 330 says `r` "changes nothing" and in the same sentence that every key except `Esc`, `Backspace`, `Enter` "appends its `Char`". Line 326 and the `q` test say `Char(c)` appends. The intended reading is that global shortcuts are suppressed while the prompt is open and all printable characters type.
- The prompt panel geometry and the field-by-field Slint sync rules are code-level detail. The listed tests already pin the behaviour.

**N8. The plan contradicts itself on Linear writes** (lines 14, 158, 822, 836)
- Line 158 says "Linear writes are operator-gated". Line 14 moves six tickets, line 822 posts comments and closes, and line 836 files five tickets. `$ROOT/docs/agents/issue-tracker.md:34-35` gates only git.
- Moving all six to `In Progress` before Task 1 also pre-dates work on Tasks 2–6.

**N9. The declared-deviations list is incomplete** (lines 36, 44, 148–158, 645)
- 0523 §4.4 and S-1035 name the flag value `&lt;OPERATOR_MTLS_DSN&gt;`. Line 44 states "Client certificates are not required" and lists no deviation.
- The `migrate apply --package` behaviour change is declared inline only.

## Checked without finding

- Every other cited line number resolved to the stated content. One imprecision: line 322 cites `TuiState::new("3.1", 42)` at `tui/src/lib.rs:102` and `:190`, which are `("3.1", 9)` and `("3.2", 7)`.
- Two items the plan marks unverified hold:
  - axum's default body limit is 2,097,152 bytes (`REG/axum-core-0.5.6/src/ext_traits/request.rs:319`).
  - Slint's ComboBox resets `current-index` to 0 on model change (`REG/i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:56-58, 68-69`).
- sqlparser stops at a bare `END` (`REG/sqlparser-0.53.0/src/parser/mod.rs:423-426`), and `END` is reserved for column aliases (`keywords.rs:939-966`). The hostile-body and `true\nEND;` test expectations follow.
- crossterm 0.28.1 reports Shift+Tab as `BackTab` (`parse.rs:163-166, 553-556`).
- `payload["events"][*]["contract_id"]` matches the `/v3/events/all` frame (`$ROOT/crates/surfaces/http/src/router.rs:308-315`).
- The validation classes accept every current fixture (ledgerdesk, atelier, b3zl, and the inline `catalog` fixture in `$ROOT/crates/forma/src/lib.rs`). By inspection, not executed.
- `default_list_query("atelier")` is `atelier.list_projects`, because `discover_surface` orders by `contract_id`.
- Nothing was built, tested, or run against a database. I also read files outside the context list: `$ROOT/crates/surfaces/cli/src/lib.rs`, `$ROOT/crates/surfaces/http/src/router.rs`, `$ROOT/forma/b3zl/models/b3zl.toml`, and the PostgreSQL documentation.

STATUS: completed — 1 Blocker, 1 Major, 9 Nit — read in full: target plan (843 lines), zoom_out.md, zoom-out-standard.md, A (0523), B (S-1038 spec), C (tickets), J (GATES.md), I (AGENTS.md, CODING_STANDARDS.md, GLOSSARY.md, README.md, issue-tracker.md), E (0513), K-foundation lib.rs, K-gateway registry.rs and backend.rs, L-tui ui.rs/client.rs/lib.rs, M (all four desktop-slint files), N (web router.rs, views.rs, lib.rs), O (dba-ops Cargo.toml, main.rs), P-linter.rs/package.rs/ir.rs/Cargo.toml, Q (strata lib.rs), R-conformance Cargo.toml and src/lib.rs, T-ledgerdesk and atelier fixtures, V-root Cargo.toml; sampled only: D (0502 lines 50-66), F (0508 greps), G (0522 greps), H (0304 lines 170-190), K-gateway lib.rs, L-cli main.rs, P-codegen_sql.rs and forma lib.rs and bin/forma.rs, R-wave4_consumer_apps.rs/tier1_axioms.rs/static_dag_and_purity.rs, S (all five kernel files), T-b3zl fixture, U (b3zl generated/mod.rs lines 1-10; ledgerdesk and atelier generated modules not read), V (Cargo.lock, ci.yml lines 30-152, docker-compose.yml lines 1-12; Dockerfile.pg19 not read), W (sqlparser parser/mod.rs and keywords.rs).
