# Design Critic review: `2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md`

No Blocker. Two Major, ten Nit. Every "exists today" citation I checked matches the source (about 60 line references). Nothing was built or run; the only executed command was `wc -c` on the planned inline script block.

## Major

**M1 — `apply-atelier` records sidecar-declaring revisions as fully applied after applying only their core units**

- Scope: plan lines 661, 563, 640-645, 70; Risks table 162-172 (no row).
- Finding: Step 8 drops every `04_migrations/*` unit, applies the rest, inserts the `runtime.schema_migrations` row and prints ok. The only guard is the sentence "Wave 5 packages declare no sidecars". Nothing stops an Atelier revision that declares one.
  - A `live_in_base` sidecar deploys and passes both gates, but its backfill, converge and contract phases never run.
  - An exact-SHA re-run then short-circuits to `(already applied)`, so the tool can never complete the package.
  - The stated remedy, `dba-ops backfill --script FILE`, cannot work: the units are compiled in memory and discarded, so no file exists.
- Recommendation: fail closed in `apply-atelier` when `pkg.sql_units` contains a `04_migrations/` path, with a unit-test row and a Risks row. Keep the existing behaviour for `migrate apply --package DIR`.
- Rationale: the ledger becomes false for that package and the path is unrecoverable through the tool. This is a greenfield package, so the M8.1 Non-Goal about upgrades does not cover it.
- Evidence (read): `crates/forma/src/codegen_sql.rs:34-48` and `1655-1895` emit the four phases; `243-283` creates live sidecar tables in the core unit; `crates/bin/dba-ops/src/main.rs:86-90` is the existing exclusion; `crates/strata/src/lib.rs:285-317` is the short-circuit.

**M2 — The TUI command prompt has no defined rendering path on non-`desk` schemas**

- Scope: plan lines 278, 322, 331-332, 305, 340-348.
- Finding: `c` opens the prompt on every schema (line 348) and key events route exclusively to it (line 340). But `TuiState` gains only `active_schema`, `envelope` and `command_prompt` (line 278). `render(frame, &amp;mut TuiState)` cannot reach the live `GenericAppView`, and nothing says `render_generic_app` draws the prompt. "`render` draws the panel for both views" is ambiguous: it means either both prompt states, or the desk and generic views.
  - On a generic schema the user either types into an invisible prompt or sees the `LedgerDesk` table under it.
  - Test 7 covers `render` only.
- Recommendation: pick one design and state it.
  - Add `TuiState.generic_view: Option&lt;GenericAppView&gt;` and branch in `render`, or
  - extract `render_command_prompt(frame, state, area)` and call it from both render functions.
  - Add a `60x20` generic-view-with-open-prompt test, and say whether `SelectCommand` scrolls inside the `Length(3)` panel (`atelier` and `b3zl` have four commands).
- Evidence (read): `crates/surfaces/tui/src/ui.rs:270` and `433` take different state types.

## Nit

**N1 — The hardening stops statement breakout, not in-statement smuggling** (lines 125, 627, 171, 630)

- `is_bare_pg_type` admits any lowercase word sequence. `type = "text default now"` or `"text unique"` adds column-constraint clauses that skip the expression-class lint. Evidence: `codegen_sql.rs:171-183`, `464-465`, `99-104`.
- The `Statement::Query` gate admits a data-modifying CTE (`WITH d AS (DELETE …) SELECT …`). Containment then rests on `SECURITY INVOKER` and gateway grants, which the plan does not say.
- Recommendation: reject reserved keywords in the scanner, or allowlist type words. Add both points to the "Residual author-DDL surface" row.
- Verification: read source, not executed.

**N2 — Line 166 citations** — `codegen_sql.rs:1807` is the phase-3 `CREATE TABLE` inside a `04_migrations` unit, not a core unit. `ALTER TABLE … ADD CONSTRAINT` for temporal foreign keys (`139-151`) also collides on re-apply.

**N3 — Lines 645 and 660 read as a contradiction** — 660 says `migrate apply --package DIR` "keeps its current behaviour"; 645 changes it. The probe also refuses a different-digest local package, a second change 645 does not name. Qualify 660 with "with respect to role assertions".

**N4 — Desktop error-status detection is unspecified** (line 432) — The desktop error string is `{title} ({status}): {detail}` or `HTTP {status}` (`crates/surfaces/desktop-slint/src/client.rs:435-446`). The TUI's `starts_with("HTTP 404")` rule does not transfer. The `default_list_query == None` case is also unhandled on Desktop. Evidence: `crates/surfaces/tui/src/client.rs:557-564`.

**N5 — Preview handler ordering** (lines 499-501) — `Form&lt;FormaPreviewRequest&gt;` as an argument extractor buffers up to 256 KiB and answers 400/413/415 before authentication. The handler should take `req: Request` and call `Form::from_request` after `authenticate_request` and `verify_same_origin`, as `handle_web_command` does (`crates/surfaces/web/src/router.rs:251-267`, `193-225`). The 415-to-400 remap and the kept 413 need explicit status inspection. Verification: `axum-0.8.9/src/extract/rejection.rs:59-60`, `107`.

**N6 — Undeclared naming deviation** (lines 44, 556, 148-158) — S-1035 and 0523 §4.4 name the flag value `OPERATOR_MTLS_DSN`. The plan uses `OPERATOR_DSN` and states that client certificates are not required. Add it to "Declared deviations".

**N7 — Contradictory key rule** (line 330) — "`Tab`, `r`, `Up`, and `Down` change nothing" conflicts with "Every key except `Esc`, `Backspace`, and `Enter` appends its `Char`".

**N8 — Multi-line TOML cannot be typed** (lines 283, 332, 417) — The TUI input and the Slint `LineEdit` are single-line, so `atelier.register_revision` is impractical on both surfaces. List it as a limit.

**N9 — Fragile assertion** (line 708) — "the first `SseMessage::Delta` payload satisfies … Refresh" should loop until a matching delta under the 10 s timeout.

**N10 — No undeploy path** (lines 67-74, 162-172) — No `dba-ops` command drops a schema or retracts a ledger row (`crates/bin/dba-ops/src/main.rs:25-42`). Add a Non-Goal so the gap is deliberate.

## Standard compliance (feature-spec-standard)

| Element | Status |
| --- | --- |
| Problem Statement | Present (58-65), accurate |
| Goals and Non-Goals | Present (16, 67-74); undeploy and sidecar packages not named |
| Proposed Architecture | Present (76-95); TUI prompt compositing gap (M2) |
| Alternatives Considered | Present (132-146) with concrete rejections; none attributed to a maintainer without a link |
| Risks and Mitigations | Present (160-172); sidecar partial apply and TUI prompt untested paths missing |

## Claims the plan marks "not verified"

- **Verified by reading source:**
  - sqlparser 0.53.0 stops at a bare `END` at `parser/mod.rs:423-426`. `Keyword::END` is reserved for column and table aliases (`keywords.rs:878`, `939`), so the "trailing SQL after statement 1" expectations at lines 599, 604 and 705 are right.
  - axum's default body limit is 2 MB.
  - crossterm 0.28 reports Shift+Tab as `BackTab`.
  - ratatui renders each cell into its column-width area.
  - Slint 1.14.1 `ComboBox.current-value` is `in-out`.
- **Still not verified:** the Slint `current-index` reset on model change (line 430).
- **PostgreSQL behaviour:** read from the kernel SQL, not executed. This covers non-superuser `CREATE SCHEMA … AUTHORIZATION`, `plpgsql_check_function` EXECUTE for the apply role, and the `SYSTEM_USER` format.

## Other checks

- **Inline script:** the block at lines 519-528 is 998 bytes, inside the 2,048 cap.
- **Existing packages under the new rules:** all three pass. Types are bare, partition bounds fit the charset, intent types are dotted identifiers, no dollar openers. The digest is IR-only, so the three kernel digests are unchanged.
- **SSE helper:** each `events[]` entry on `/v3/events/all` carries `contract_id` (`crates/surfaces/http/src/router.rs:308-324``), so `sse_payload_matches_schema` works.
- **Fixtures:** `INVENTORY_MODELS_TOML` passes the proposed validation classes.
- **apply role:** inherits what the generated `inventory` units need, by reading the kernel grants.

STATUS: completed — 0 Blocker, 2 Major, 10 Nit — read in full: target plan, persona, standard, 0523, S-1038 spec, S-1031–S-1036 tickets, GATES.md, foundation lib.rs, gateway backend.rs/registry.rs/lib.rs, tui ui.rs/client.rs/lib.rs, web router.rs/views.rs/lib.rs/auth.rs, dba-ops main.rs/Cargo.toml, forma linter.rs/package.rs/ir.rs/lib.rs/codegen_sql.rs, conformance lib.rs, wave4_consumer_apps.rs, ci.yml, docker-compose.yml, Dockerfile.pg19, init-primary.sh, README.md, CODING_STANDARDS.md, AGENTS.md, GLOSSARY.md, issue-tracker.md, root Cargo.toml, 01_roles_and_extensions.sql, 04_atelier_app.sql, app.slint, desktop lib.rs/client.rs/pgaaf-desktop.rs, forma fixtures (ledgerdesk, atelier, b3zl); sampled only: 02_runtime_schema.sql, 05_b3zl_app.sql, 0502, 0304, 0513, 0508, 0522, strata lib.rs, tier1_axioms.rs, static_dag_and_purity.rs, wave2_surfaces.rs, wave3_surfaces.rs, cli main.rs, http router.rs, crate Cargo.toml files, Cargo.lock, decisions/b3zl generated/mod.rs, sqlparser-0.53.0, crossterm-0.28.1, axum-0.8.9, axum-core-0.5.6, ratatui-widgets-0.3.2, i-slint-compiler-1.14.1
