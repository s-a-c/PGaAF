# Style Goldfish — REVIEW

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (842 lines on disk).

Verification mode for every finding: checked by reading source. Nothing was built or executed.

Tone, hyperbole, filler and subjective judgment are clean. The filler scan found four adverbs (L78 "explicitly", L169 "explicitly", L388 "intentionally", L652 "deliberately") and no marketing language. The findings are claim-calibration and precision defects.

## Blocker

**B1. L841 — "The workspace has 19 crates, 18 headless members, and one `deny`."**
- Rationale: false about the current code, and it sits in a directive that rewrites `README.md`, so README readers inherit it. Two crate roots carry `#![deny(unsafe_code)]`: Desktop-Slint and Rex. `README.md:15` ("All 17 workspace crates enforce `#![forbid(unsafe_code)]`") is wrong for both, not one.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/lib.rs:5`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/rex/src/lib.rs:1`; the other 17 crate roots carry `#![forbid(unsafe_code)]`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/README.md:5,15,32`; member lists in `/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.toml` (19 members, 18 `default-members`).
- Fix: "two `deny` crate roots (`desktop-slint`, `rex`)".

## Major

**M1. L326–L330 — `CommandPromptState::handle_key`, `InputArgs` rules contradict each other.**
- Rationale: L330 says "`Tab`, `r`, `Up`, and `Down` change nothing", then "Every key except `Esc`, `Backspace`, and `Enter` appends its `Char`". `r` is a `Char` key, and L340 routes every `KeyCode` to `handle_key`. The implementer must decide whether `r` can be typed into an argument.
- Evidence: plan text only (L326, L330, L340).
- Fix: delete `r` from the no-op list and scope the second sentence to `Char` keys.

**M2. L432 — Task 3 `refresh_active_schema` error rule names status codes with no detection mechanism.**
- Rationale: the rule branches on `404`, `401`, `403` and `409`, but the specified interface is `Result&lt;RawQueryResult, String&gt;` (L389). The Desktop error text is `"{title} ({status}): {detail}"`, not the TUI's `"HTTP {status} {title}: {detail}"` that Task 2 keys on with `starts_with("HTTP 404")` (L351). The Task 2 recipe does not transfer, so the implementer chooses between string parsing and a structured error.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/client.rs:435-446`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/client.rs:557-564`.

## Nit

**N1. L165, L430 — "not verified" hedges on claims that are true. Action: CALIBRATE.**
- Axum default body limit is 2 MB, and `/v3/commands/{contract_id}` extracts `Json&lt;Value&gt;`, which is built on `Bytes`. 262,144 is below 2,097,152. Evidence: `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/axum-core-0.5.6/src/extract/default_body_limit.rs:127-128`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/http/src/router.rs:132`.
- Slint `ComboBoxBase` resets `current-index` to 0 on `changed model`. Evidence: `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:56-58,68-70`.

**N2. L645 — "(inferred from `crates/bin/dba-ops/src/main.rs:26, 73`: no conformance test runs `migrate apply` today)". Action: CALIBRATE.**
- The claim is true, but the cited lines are only the dispatch arm and the function head. The support is the absence of any `migrate`, `apply-atelier` or `dba-ops` reference in `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/conformance/tests/*.rs`. Cite that and drop "inferred from".
- Same defect, citation form: bare `router.rs` at L164 and L489, where every other citation is a full path.

**N3. L166 — "Only the plain `CREATE DOMAIN` and `CREATE TABLE` statements of the core units collide (`…codegen_sql.rs:101, 160, 245, 292, 1807`)". Action: CALIBRATE.**
- False in detail, though the row's conclusion stands.
- `02_tables_rls.sql` also emits a bare `ALTER TABLE … ADD CONSTRAINT … FOREIGN KEY` for each temporal foreign key (line 141), which collides too.
- Line 1807 is inside `emit_sidecar_phases`, a `04_migrations/` script, which the plan itself excludes from "core" (L563, L661).
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:15-51,133-153,1655,1807`.

**N4. L63 — "A `desk` delta still injects the `desk` state strip into those pages today". Action: CALIBRATE to "any matched delta".**
- Any delta for the same tenant and app instance, including a non-`desk` one, re-queries `desk.list_work_items` and emits `board` and `state`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:525-579`.

**N5. L121 (last sentence), L37 — "Add no background runtime daemon in `crates/strata`." Action: DROP at L121; restate L37.**
- This is a directory-scoped restatement of ADR-044 ("Do not require Forma runtime services in Strata deployments"), appended to a bullet about DDL roles where no reader decides anything about daemons. No task proposes one.
- At L37, state the rule as the plan already satisfies it: `apply-atelier` compiles in memory and starts no service.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/03-research/0304-v2-adr-survival-and-elimination-matrix.md:181`.

**N6. L99 — "Every task preserves all eight." Action: DROP, or replace with the G7 `static_dag_and_purity` test names.**
- The sentence is a blanket promise with no measurable content.

**N7. L46 — "It is not among the installed skills on the authoring workstation." Action: DROP.**
- It is a workstation observation with no reader decision. L84 already names the `superpowers` fallback.

**N8. Rationale repeated across sections. Action: state each once and cross-reference.**
- "first path that executes DDL an operator did not author": L80, L123, L169.
- "integrity, not approval": L123, L169.
- "defense in depth … unreachable": L580, L651.
- M8.1 deferral of signed revisions, approver role and catalog fence: L145, L169, L171.
- `#atelier-preview-form` outside `#app-region`: L80, L108, L115, L470, L514.

**N9. L535 — "Handoff to commit". Action: DROP the fetch-path sentence; add the hint to L534 or drop it.**
- "On the `fetch` path, the server renders the dialog's textareas from the same submitted values on the next page load" names a behaviour with no mechanism. L505-506 pre-fills only on the zero-JS re-render.
- The "Register this revision" hint appears in no render spec (L514, L534).

**N10. L44, L556 — `--atelier-dsn &lt;OPERATOR_DSN&gt;` is an undeclared deviation.**
- `0523` §4.4 and `S-1035` name the placeholder `&lt;OPERATOR_MTLS_DSN&gt;`. The plan also adds "Client certificates are not required", which is true today.
- The "Declared deviations" list (L148-156) and the operator action at L158 omit it.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:153`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:80`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/strata/src/lib.rs:149-150,233-235`.

**N11. L833–L835 — GLOSSARY `_Avoid_` lists differ from `0523` §2.**
- `0523` lists `hardcoded tab`, `app router`, `browser compiler`, `direct forma dep`, `auto-DDL daemon`, `RLS bypass migration`. The plan substitutes new terms and the doc-sync leaves `0523` §2 untouched, so two lists compete.
- Evidence: `0523` lines 95-97.

**N12. L122 — "That role needs `EXECUTE` on … The Atelier reads need no role grant."**
- The adjacent sentences read as a contradiction: one is a function privilege, the other role membership.
- The bullet runs about 230 words with an inline SQL statement. Split it into prerequisite, statement and privileges, and write "no `atelier_*` role membership".
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/sql/kernel/04_atelier_app.sql:169,223,251`.

**N13. Word-level precision.**
- L168: "`Task 6`" is a code span around prose.
- L301: `generic_app_view_renders_wide_schema_without_overflow_at_60x20` asserts only "returns without panic" and footer tokens. The name claims no overflow.
- L209-210: "Only `backend.rs` calls it" — the `registry.rs` unit tests at L222-226 call both functions.
- L102: "is accepted" is passive with no owner.
- L167: "truncate cell text at the terminal edge" — cells clip at each `Fill(1)` column edge, 7 columns wide for 8 columns at 60 columns. Evidence: `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/ratatui-widgets-0.3.2/src/table.rs:916-934`.

## Claim verification ledger

| Claim (line) | Result | Evidence |
| --- | --- | --- |
| sqlparser 0.53.0 stops at bare `END` (L623) | True, read source | `sqlparser-0.53.0/src/parser/mod.rs:423-426` |
| crossterm 0.28 Shift+Tab is `BackTab` (L344) | True, read source | `crossterm-0.28.1/src/event/sys/unix/parse.rs:553-558` |
| ratatui `Table` clips each cell to its column (L167) | True, read source | `table.rs:916-934`, `table/cell.rs:179-182` |
| axum default body limit 2 MB (L165) | True, read source | `axum-core-0.5.6/src/extract/default_body_limit.rs:127-128` |
| Slint resets `current-index` on model change (L430) | True, read source | `combobox-base.slint:56-58,68-70` |
| tokio-postgres cannot decode `tstzrange` here (L657) | True, read source and lockfile | `postgres-types-0.2.15/src` has no `Range` type; no range crate in `Cargo.lock` |
| `serde_json` key order is not `preserve_order` (L205) | True, read lockfile | `serde_json` deps lack `indexmap`, so L205's "changes today's first-seen order for heterogeneous rows" holds |
| Slint generates `invoke_run_generic_command` (L388) | **Not verified** | Generator source not extracted, no built bindings on disk. Consistent with the existing `invoke_create_item` (`desktop-slint/src/lib.rs:318`) |
| `FORMA_IR_SHA256` pinned in `04_atelier_app.sql` (L78) | True | `04_atelier_app.sql:2` |
| `EventNotification` has no `policy_epoch`; eviction guard (L111) | True | `crates/foundation/src/lib.rs:242-250,469-472`; `crates/bin/gateway/src/backend.rs:298` |
| `schema_migrations` unique on `package_sha256` only (L166) | True | `sql/kernel/02_runtime_schema.sql:707-714` |
| `system_user_dn` is `UNIQUE` (L170) | True | `sql/kernel/02_runtime_schema.sql:35` |
| `verify_atelier_revision_forma` is a free function (L151) | True | `crates/bin/gateway/src/registry.rs:407` |
| No `From&lt;tokio_postgres::Error&gt; for SurfaceError` (L253) | True | grep over `crates/` |
| No test pins old coercion strings or schema-nav order (L489, L510) | True | `crates/surfaces/web/src/lib.rs:737-739` and no string asserts |
| Required `INLINE_JS` is "about 1,000 bytes" (L516) | True, measured | 998 bytes, lines 519-528 |
| Workspace 19 crates, 18 headless (L18) | True | `Cargo.toml` |
| Line citations to foundation, gateway, TUI, Web, Forma, dba-ops, strata, SQL kernel, conformance, CI, compose | All match | Sampled each cited range; no off-by-N found |
| `README.md:5,15,32` text (L841) | True | `README.md` |
| "one `deny`" (L841) | **False** | B1 |
| Collision set (L166) | **False in detail** | N3 |

## Read coverage

- Read in full: the plan; A; B; C; J; `crates/foundation/src/lib.rs`; Desktop-Slint `lib.rs`, `ui/app.slint`, `bin/pgaaf-desktop.rs`; `crates/bin/dba-ops/src/main.rs` and its `Cargo.toml`; `crates/forma/src/linter.rs`, `package.rs`, `bin/forma.rs`, `Cargo.toml`; root `Cargo.toml`; `.github/workflows/ci.yml`; `infra/pg19-harness/docker-compose.yml`; Slint `combobox-base.slint` lines 1-80.
- Sampled by cited range or grep: everything else in the ledger and findings, including gateway `registry.rs`, `backend.rs`, `lib.rs`; TUI `ui.rs`, `client.rs`, `lib.rs`; `crates/bin/cli/src/main.rs`; Desktop-Slint `client.rs`; Web `router.rs`, `views.rs`, `lib.rs`; `crates/forma/src/ir.rs`, `codegen_sql.rs`; `crates/strata/src/lib.rs`; `crates/conformance/src/lib.rs` and `tier1_axioms.rs`, `wave4_consumer_apps.rs`, `static_dag_and_purity.rs`; `sql/kernel/01`–`05`; `Cargo.lock`; `README.md`; `CODING_STANDARDS.md`; `GLOSSARY.md`; `docs/agents/issue-tracker.md`; `0502`, `0508`, `0513`, `0304`; Forma fixtures; `crates/decisions/b3zl/src/generated/mod.rs`; registry sources for sqlparser, crossterm, ratatui-widgets, axum-core, postgres-types.

STATUS: completed — 1 Blocker, 2 Major, 13 Nit — read in full: plan, A, B, C, J, K(foundation lib.rs), M(lib.rs, app.slint, pgaaf-desktop.rs), O(main.rs, Cargo.toml), P(linter.rs, package.rs, bin/forma.rs, Cargo.toml), V(root Cargo.toml, ci.yml, docker-compose.yml), W(Slint combobox-base.slint 1-80); sampled only: K(gateway registry.rs, backend.rs, lib.rs), L, M(client.rs), N, P(ir.rs, codegen_sql.rs), Q, R, S, V(Cargo.lock), W(sqlparser, crossterm, ratatui-widgets, axum-core, postgres-types), I, D, E, F, H, T, U
