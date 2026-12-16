# Codebase Details Goldfish — REVIEW

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (whole file). Line numbers are as on disk.

## Findings

### B1 — [Blocker] The `--dsn` apply role cannot create a new schema: nothing grants `CREATE` on the database

- **Affected scope:** lines 121, 660, 770, 778 (Task 6 test 3 positive path), 93 (Gate `G6`).
- **Discrepancy:** The plan defines the `--dsn` prerequisite as "a non-superuser, non-bypassrls login role that is a member of both `pgaaf_migration_owner` and `pgaaf_kernel_exec`". Task 6 bootstraps it with `CREATE ROLE pgaaf_apply_operator LOGIN PASSWORD … NOSUPERUSER NOBYPASSRLS; GRANT pgaaf_migration_owner, pgaaf_kernel_exec TO pgaaf_apply_operator;`.
  - Unit `01_domains.sql` runs `CREATE SCHEMA IF NOT EXISTS {schema} AUTHORIZATION pgaaf_migration_owner;` as the session user, before the first `SET LOCAL ROLE`. Greenfield `inventory` therefore fails there with `42501 permission denied for database`.
  - The assertion "exit `0` + `dba-ops migrate apply ok: schema=inventory`" cannot pass, and the operator prerequisite is incomplete for real deployments.
  - This was never exposed because `migrate apply` only ever ran as superuser: no conformance test invokes it, and `Wave4Env::start` applies the bundles as `postgres`.
- **Underspecified in the same place:** `INHERIT`.
  - `CREATE SCHEMA`, `GRANT USAGE ON SCHEMA` (`codegen_sql.rs:83-94`), `GRANT/REVOKE CREATE ON SCHEMA` (`:387`, `:401`) and the `schema_migrations` insert (`dba-ops/src/main.rs:177-188`, after `RESET ROLE`) all run as the session user. They need inherited owner privileges.
  - The plan leaves `INHERIT` at its default, while all five kernel roles are `NOINHERIT` (`01_roles_and_extensions.sql:18, 22, 30, 42, 54`).
- **Evidence:**
  - `crates/forma/src/codegen_sql.rs:81-96` (statement order), `:387`, `:401`.
  - `crates/bin/dba-ops/src/main.rs:109-129`, `:177-188`.
  - `sql/kernel/*.sql`: grep for `ON DATABASE` returns nothing.
  - `crates/conformance/tests/wave4_consumer_apps.rs:184-214`.
  - PostgreSQL 19 docs, `sql-createschema.html`: "To create a schema, the invoking user must have the `CREATE` privilege for the current database. (Of course, superusers bypass this check.)"
  - PostgreSQL 19 docs, `ddl-priv.html`: PUBLIC gets "CONNECT and TEMPORARY (create temporary tables) privileges for databases".
- **Verification:** source read; PostgreSQL docs fetched; nothing executed.
- **Needed:** add `GRANT CREATE ON DATABASE &lt;db&gt; TO pgaaf_apply_operator` (or to `pgaaf_migration_owner`) to the Task 6 bootstrap and to the documented prerequisite; state `INHERIT` explicitly.

### M1 — [Major] Desktop `refresh_active_schema` error rule needs a status code and problem detail that `DesktopClient` does not expose

- **Affected scope:** line 432 (contrast with line 351).
- **Discrepancy:** The rule keys on `404`, `401`/`403` and `409`, and says "`404` sets `status_message` to the problem detail". `DesktopClient::execute_query_raw` will return `Result&lt;_, String&gt;`.
  - Desktop formats errors as `"{title} ({status}): {detail}"`, so a 404 arrives as `Not Found (404): Unknown query contract '…'`.
  - The TUI's prescribed `starts_with("HTTP 404")` does not match that string, and the detail is not separable.
  - The plan names no detection mechanism for Desktop, so the implementer must choose how to parse the string or change the error format.
- **Evidence:** `crates/surfaces/desktop-slint/src/client.rs:435-446` versus `crates/surfaces/tui/src/client.rs:557-564`.
- **Verification:** source read.

### M2 — [Major] Line 711 misstates `SYSTEM_USER`

- **Affected scope:** line 711 (also the operator prerequisite at line 122).
- **Discrepancy:** The plan says it "returns `&lt;auth_method&gt;:&lt;identity&gt;` for password auth and the bare identity under `trust` or `peer`". PostgreSQL 19 documents the value as `auth_method:identity`, or NULL when the user was not authenticated, "for example if Trust authentication has been used".
  - Under `trust` the value is NULL, not a bare identity, so the `principal_bindings` insert fails on `system_user_dn NOT NULL`.
  - Under `peer` the value carries the `peer:` prefix.
- **Evidence:** PostgreSQL 19 docs, `functions-info.html`; `sql/kernel/02_runtime_schema.sql:35`.
- **Verification:** docs fetched; the exact value under the harness's password auth was not executed.

### M3 — [Major] Line 841: "one `deny`" is false; there are two

- **Affected scope:** line 841 (follow-up ticket "Correct the crate counts in `README.md`").
- **Discrepancy:** Two crate roots carry `#![deny(unsafe_code)]`: `crates/surfaces/rex/src/lib.rs:1` and `crates/surfaces/desktop-slint/src/lib.rs:5`. Seventeen carry `#![forbid(unsafe_code)]`. A follow-up ticket written from this line would repeat a wrong count. Materiality is low, but the statement is false as written.
- **Evidence:** grep of `lib.rs`/`main.rs` in all 19 members; `README.md:5, 15, 32`.
- **Verification:** source read.

### Nits

- **N1 — line 166.** `codegen_sql.rs:1807` is `CREATE TABLE {schema}.{next_tbl}` inside a `04_migrations/…_03_converge.sql` unit, not a core unit. Both apply paths exclude it (`dba-ops/src/main.rs:86-89`). `ALTER TABLE … ADD CONSTRAINT` (`codegen_sql.rs:139-144`) also collides for packages with temporal foreign keys. The conclusion stands. Source read.
- **N2 — line 623.** `Parser&lt;'a&gt;` holds `dialect: &amp;'a dyn Dialect` (`sqlparser-0.53.0/src/parser/mod.rs:267, 274, 299`). Binding the parser from `Parser::new(&amp;PostgreSqlDialect {})…` with an inline temporary fails E0716. It needs a bound `dialect` local, as `lint_sql` does (`linter.rs:98-99`). Source read.
- **N3 — line 781.** "`POST /v3/queries/inventory.list_items` -&gt; `404 Not Found`": the route is GET-only (`crates/surfaces/http/src/router.rs:73`), so a POST yields 405. It should say GET. Source read.
- **N4 — line 248.** Two things are unspecified:
  - The `diagnostics` text for the TOML-parse / `FormaIR::validate` failure, which must still yield `Forma IR validation failed: {e}` (`crates/bin/gateway/src/registry.rs:414`).
  - How the existing mismatch text "caller supplied '{supplied}'…" is rebuilt from the structured result, which has no field for the supplied digest (`registry.rs:422-425`).

  Source read.
- **N5 — line 44.** `&lt;OPERATOR_DSN&gt;` and "Client certificates are not required" depart from `0523` §4.4 and S-1035 (`&lt;OPERATOR_MTLS_DSN&gt;`) and from `0502` §4.2 ("mTLS `cert` auth"). "Declared deviations" (lines 148-157) omits it. It matches the current `connect_checked` behaviour (`crates/strata/src/lib.rs:192-217`). Source read.
- **N6 — line 423.** `refresh_active_schema(client, &amp;mut DesktopState)` needs `DiscoveryEnvelope::default_list_query`, but `DesktopState` stores only `operations`. The implementer must rebuild an envelope or add a free helper. Source read.
- **N7 — lines 237, 328.** `parse_operation_args` strips `DEFAULT 2` and blank input omits the key. For `desk.create_work_item`, `CreateWorkItemCommand.priority: i16` has no serde default (`crates/decisions/ledgerdesk/src/generated/mod.rs:53-56`), so a blank priority returns 400 "Invalid payload". Decide whether the prompt pre-fills defaults. Source read.
- **N8 — line 305.** Test 7 is named `generic_app_view_renders_open_prompt_at_60x20` but says "render a `TuiState`… Verify that `render` returns". It is ambiguous between `render` and `render_generic_app`.
- **N9 — lines 492, 500.** Unspecified responses:
  - The reply when the upfront `discover` in `handle_web_events` fails.
  - The reply when `authenticate_request` returns 401 in `handle_atelier_preview` (login page or `problem_response`).

## Claims checked and found accurate (selected)

Every `file:line` citation in the plan resolves to the stated content. The exceptions are `codegen_sql.rs:1807` (N1) and `README` counts (M3).

- **sqlparser 0.53.0:** stops its statement list at a bare `END` (`src/parser/mod.rs:423-426`). `ParserError` displays as "sql parser error: …" (`src/parser/mod.rs:169-181`). Tracing the four gate cases through `parse_statements` (`:410-437`) gives exactly the plan's test details.
- **crossterm 0.28.1:** Shift+Tab is `KeyCode::BackTab` (`src/event/sys/unix/parse.rs:555`).
- **Plan-marked "not verified", now verified:**
  - axum default body limit is 2 MiB (`axum-core-0.5.6/src/ext_traits/request.rs:319`).
  - Slint 1.14.1 ComboBox resets `current-index` on model change (`i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:56-70`).
- **`default_list_query("atelier") == atelier.list_projects`:** holds because `discover_surface` orders by `contract_id` (`02_runtime_schema.sql:482`).
- **Forma hardening against existing inputs:** the three packages, `crates/forma/src/lib.rs` test fixtures and the planned `INVENTORY_*` fixture satisfy every new rule. Zero drift and "lib.rs is not edited" are plausible.
- **Splice-point coverage:** the four validation classes cover every IR string that `codegen_sql.rs` splices.
- **Kernel grants:** `04_atelier_app.sql:169, 223, 251`; `01_roles_and_extensions.sql:18`; `schema_migrations` is unique on `package_sha256` only.

## Not verified

- `plpgsql_check_function` behaviour under the non-superuser apply role (Apply Gate 2). The extension source is not local.
- ratatui `Table` cell clipping (line 167).
- `/swarm` absence on the workstation.
- Linear ticket state beyond the snapshot in C.

## Isolation disclosure

One repo-wide grep for `ON DATABASE|dba-ops migrate apply` printed a few matching lines from `.unlazy/wave5-plan-r2/baseline/…`, outside J. I did not open those files, and no finding or evidence above derives from them.

STATUS: completed — 1 Blocker, 3 Major, 9 Nit — read in full: target, persona, standard, A, B, C, J, K, L (tui ui.rs, client.rs, lib.rs), M, N (router.rs, views.rs, lib.rs, auth.rs), O, P (linter.rs, package.rs, ir.rs, lib.rs, codegen_sql.rs, bin/forma.rs), S.01, T (all TOML), V (root Cargo.toml, ci.yml, docker-compose.yml, Dockerfile.pg19), I (AGENTS.md, CODING_STANDARDS.md, GLOSSARY.md, README.md, issue-tracker.md); sampled only: D (lines 1-330), E (lines 38-138), F (§5, §6.3, §6.5), G, H (ADR rows), L (cli main.rs), P (codegen_rust.rs), Q (lines 1-460), R (conformance lib.rs and Cargo.toml in full; wave4_consumer_apps.rs, tier1_axioms.rs, static_dag_and_purity.rs partly), S.02/S.04/S.05 (partly), U (heads), V (Cargo.lock), I (README lines 1-60), W (sqlparser, crossterm, slint, axum-core, relevant sections)
