Reviewer: zoom-out

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (lines 1–727 read in full).

Context sufficiency passes: goal, problem statement, non-goals, constraints, alternatives and risks are present. No premature-optimization findings: the plan adds no cache, queue or semaphore and says so.

## Blocker

**1. 🔴 Blocker — Author-SQL hardening does not catch the plan's own breakout fixture**
- Affected scope: lines 106–109, 137, 146, 531–537, 546–549, 609–612 (Task 5 and Task 6).
- Rationale: the design counts parsed statements, but the pinned parser silently stops at a top-level `END`.
- Evidence:
  - `Cargo.lock:6170-6171` pins `sqlparser 0.53.0`.
  - `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sqlparser-0.53.0/src/parser/mod.rs:419-433`: `parse_statements` does `break` when the next token is `END` after a complete statement. Trailing text is discarded, with no error.
  - Same file, `:457-459`: `parse_sql` is only `parse_statements()`, so nothing checks for leftover tokens.
  - Same file, `:11831-11836`, and `src/keywords.rs:962-966`: `END` is reserved as a column alias, so `SELECT 1 END` is one complete `SELECT 1`.
  - Consequence: the fixture at line 532 (`SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() … BEGIN ATOMIC SELECT 1`) parses to exactly one `Statement::Query`. It passes the new count check and the new "single SELECT" check.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/linter.rs:98-115`: the existing code already accepts it today.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:475-482`: the body is spliced raw into `BEGIN ATOMIC … END;`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/sql/kernel/04_atelier_app.sql:14-22`: units run under `SET LOCAL ROLE pgaaf_migration_owner`, so the `ALTER TABLE … DISABLE ROW LEVEL SECURITY` would succeed.
- What breaks:
  - The Task 5 test bullet at line 532 expects a `ParseError` containing "exactly one SQL statement"; there will be no violation.
  - Task 6 lines 611–612 expect `400 Bad Request` and `valid == false`; the revision will register with `202`.
  - The second fixture (line 533, `true); ALTER TABLE …`) is rejected only by the pre-existing parse-failure branch (`linter.rs:105-114`). Its text is "sqlparser failed to parse SQL: …", not the asserted substring.
- Root cause: statement counting is a symptom-level fix. The check must prove the parser consumed the whole input, or reject stray `;` and `END` tokens outside literals.
- `(unverified by execution)`: I am read-only, so this is derived from reading the pinned source.

## Major

**2. 🟡 Major — Occupancy probe reinvents `pgaaf_strata::verify_schema_hash`**
- Affected scope: lines 103, 125, 495, 552–556.
- Rationale: the plan writes a new query with three outcomes when strata already has the same query with the same three outcomes, and `dba-ops` already depends on strata.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/strata/src/lib.rs:270-299`: `SELECT pg_catalog.btrim(package_sha256) FROM runtime.schema_migrations WHERE schema_name = $1 ORDER BY migration_seq DESC LIMIT 1`, returning `Ok`, `Err(MissingMigration)` or `Err(HashMismatch)`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/dba-ops/Cargo.toml:7`: dependency on `pgaaf-strata`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/lib.rs:20-21,102-106`: existing caller.
- Fix: map `Ok` to "(already applied)", `HashMismatch` to fail-closed, `MissingMigration` to proceed.

**3. 🟡 Major — Statement-count rule is placed in the shared `lint_sql`**
- Affected scope: lines 56, 106–107, 547.
- Rationale: `lint_sql` is a public function that also lints whole SQL files. The rule belongs at the per-field call sites in `compile_ir`, because "exactly one statement" is a property of raw IR fields.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/lib.rs:13`: `pub use … lint_sql`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/bin/forma.rs:98-114`: `cmd_lint_sql` passes an entire file, so every multi-statement file would fail with "expected exactly one SQL statement, found N".
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0516-m2-forma-implementation-decisions.md:93`: `lint-sql` is a ratified subcommand.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/package.rs:57-97`: the call sites where the rule fits.
- This contradicts line 56 ("no public API change") and is undeclared. Existing single-statement callers are unaffected (`crates/forma/src/lib.rs:320-335`, `crates/conformance/tests/static_dag_and_purity.rs:433-436`).

**4. 🟡 Major — Task 6 release-window fixture expires on 2027-01-01**
- Affected scope: lines 568, 620, 675.
- Rationale: `--channel` selects with `rw.active_during @> pg_catalog.clock_timestamp()` (line 568), and the fixture hardcodes `[2026-01-01 00:00:00+00,2027-01-01 00:00:00+00)`. Today is 2026-12-15, so `wave5_dba_ops_apply_atelier_…` fails in CI in 17 days with "no active release window".
- Fix: use an open-ended or computed window. `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/decisions/atelier/src/lib.rs:356-357` only requires a non-empty range.

**5. 🟡 Major — Ticket scope expansion is not declared as a deviation**
- Affected scope: lines 75, 76, 490, 718–726.
- Rationale: the plan declares two deviations (line 346, line 687) but not these.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:79`: S-1035 owns only `crates/bin/dba-ops/**`. The plan edits `crates/forma/src/{linter,package,ir}.rs` and `Cargo.lock`, which is security hardening of the compiler.
  - Same file, `:94`: S-1036 owns only `wave5_interactive_atelier.rs`. The plan edits `.github/workflows/ci.yml`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/s-1038-spec.md:50-69`: the spec never mentions Forma hardening.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/.unlazy/wave5-interactive-atelier/GATES.md:3`: `OWNS` lacks `crates/forma/**`, `Cargo.lock`, `ci.yml`, `GLOSSARY.md` and `0513`. Line 722 adds only the first three.
- Fix: declare the deviation in the plan, update the two Linear tickets, and add all five paths to `OWNS`.

## Nit

**6. 🟢 Nit — Unpinned scope creep in the Web SSE loop**
- Affected scope: lines 451–454 (also 92, 133).
- Rationale: terminating on `401`/`403`/`409` and the new `render_session_lost_fragment` are in neither S-1034 nor 0523 q3, and no Step 1 test pins them. Today every error does `continue` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:547-564`). The `coalesce_event_stream` already yields `Revoked` on eviction (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:435-440`). Drop it or pin it with a test.

**7. 🟢 Nit — Unreachable identifier branch**
- Affected scope: lines 102, 520, 562.
- Rationale: the plan calls the `is_safe_ident` check unreachable. `validate_ident` already enforces the charset (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/ir.rs:407,619-634`), and the rule is duplicated at `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/dba-ops/src/main.rs:62-71`. Remove the dead branch or state that it has no test.

**8. 🟢 Nit — Task 1 interface inconsistencies and leftover predicate copy**
- Affected scope: lines 156–157, 162, 176, 192, 213.
- Evidence:
  - Line 162 says Task 1 consumes `verify_atelier_revision_forma`; line 213 says both functions call a new internal helper instead.
  - The existing `VerifiedFormaRevision` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/registry.rs:399-402`) overlaps the new `FormaPreviewResult`.
  - A third inline copy of the role predicate stays at `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/backend.rs:496-497`.
  - `roles_allow` and `preview_atelier_revision_forma` are `pub` only to host a test; `pub(crate)` suffices.

**9. 🟢 Nit — `router.rs:335-339` is mis-cited**
- Affected scope: lines 168, 204–209, 445.
- Evidence: today's text is `Invalid integer for '{key}'` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:335-339`), with "number", "boolean" and "JSON" variants. `invalid value for '{key}': {msg}` appears nowhere. The foundation `Err(String)` text is unspecified. No test asserts these strings, so a change is safe if stated.

**10. 🟢 Nit — Task 6 negative case (ii) contradicts Task 5's read path**
- Affected scope: lines 569, 680.
- Rationale: revisions are read via `atelier.list_revisions(project_id)` (line 569). A release that points project 2 at project 1's revision therefore fails as "absent", not "does not match". State that project 2 registers its own copy of the TOML, or read the revision through the release.

**11. 🟢 Nit — Redundant parameter in `pick_release_revision`**
- Affected scope: lines 501, 568.
- Rationale: the SQL already filters by channel, so passing `channel` and `(Uuid, String)` pairs re-filters the same thing. Take the id list only.

**12. 🟢 Nit — Copied digest constant will drift**
- Affected scope: line 513.
- Rationale: `B3ZL_IR_SHA256` is copied from `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/decisions/b3zl/src/generated/mod.rs:6`. M8 (S-1027) will change the B3ZL model and break the `dba-ops` test with a confusing message. Derive the digest in-test by compiling the fixture, as the reserved-schema test already does (line 518).

**13. 🟢 Nit — Header order depends on an implicit Cargo feature**
- Affected scope: line 171.
- Rationale: "lexicographic because `preserve_order` is off" is true today (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.lock:5735-5745`: `serde_json` has no `indexmap`). It is fragile for a shared helper. The repo already defends against this at `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/a2ui/src/codec.rs:418-425`. Collect headers into an explicitly ordered set.

**14. 🟢 Nit — Duplicated and wrapped types across TUI and Desktop**
- Affected scope: lines 54, 250, 264, 347, 358, 380, 386, 726.
- Evidence:
  - `SseRefreshDecision` wraps a bool in the TUI, while Desktop uses a plain bool.
  - A new Desktop `RawQueryResult` duplicates `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/client.rs:49-54` and nearly duplicates `QueryResponse` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:234-240`).
  - Line 54 defers wrapper dedup, but line 726 files a ticket only for arg parsing.
- Fix: use the bool-returning function in both surfaces, reuse `QueryResponse`, and file tickets for both deferrals.

**15. 🟢 Nit — `TuiState::new` and `from_json_array` migrations are unspecified**
- Affected scope: lines 256, 281–282.
- Evidence: `DiscoveryEnvelope` has no `Default` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:97-104`). Existing tests call `TuiState::new("3.1", 42)` at `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/lib.rs:48,102,190` and the 3-argument `from_json_array` at `:209`. The plan says the existing tests pass unchanged without saying how the constructor gets the envelope.

**16. 🟢 Nit — Status detection on string errors is unspecified**
- Affected scope: lines 301–302, 390.
- Evidence: `TuiClient` returns `format!("HTTP {status} {title}: {detail}")` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/client.rs:557-564`), and the existing code uses `err.contains("409")` (`:720`). Specify a prefix match on `HTTP 404` and `HTTP 409` to avoid substring false positives.

**17. 🟢 Nit — Zero-JS preview path re-implements `handle_web_app`**
- Affected scope: lines 459–463, versus `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:137-191`.
- Rationale: discover, schema check, list query and render are repeated. Share one page-assembly helper, as the plan already does for the panel and state-strip fragments (line 471).

**18. 🟢 Nit — Altitude drops and no data-flow diagram**
- Affected scope: lines 170–174, 215–219, 547–549.
- Evidence: these lines cover projection internals, `cid` generation, the `map_err` rationale and `drop(client)`, and lint struct internals. "Proposed Architecture" (lines 59–63) is two paragraphs with no diagram, while `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:72-89` has one to reference.

**19. 🟢 Nit — `uuid` dependency may be avoidable**
- Affected scope: lines 488, 491, 550.
- Rationale: strata enables `with-uuid-1` and re-exports the driver (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/strata/Cargo.toml:16`, `crates/strata/src/lib.rs:3-4`). Using that re-export avoids the `Cargo.toml` and `Cargo.lock` edits and keeps `dba-ops` "pure forma plus strata" (0523 §4.4). `(unverified)`: I could not read the tokio-postgres source locally to confirm the re-export path.

**20. 🟢 Nit — Fifth copy of the test harness**
- Affected scope: line 596.
- Evidence: `MockIdp` already exists in `wave1`, `wave2`, `wave3` and `wave4` test files; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/conformance/src/lib.rs` is 39 lines. The duplication is declared. File a consolidation ticket, as done at line 726.

**21. 🟢 Nit — Root README is stale relative to the plan's own facts**
- Affected scope: lines 18, 110, 718–726.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/README.md:5,15,32` says 17 crates, `#![forbid(unsafe_code)]` in all, and 16 headless members. `/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.toml:22-41` has 19 and 18, and `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/lib.rs:5` uses `deny`. The plan is right. Add the README to the doc-sync list.

## Verified without finding

- Lines 20, 26–39, 83–104, 119–126, 132–138: file paths, citations, axioms, gates, roles and SQL objects match the code.
- The inline JS budget is feasible: the current script is about 505 bytes and the planned additions about 550.
- The `/v3/events` delta shape carries `events[*].contract_id` (`/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/http/src/router.rs:309-323`), so `sse_payload_matches_schema` is sound.

## Isolation disclosure

One repository-wide grep for `lint_sql` callers returned lines from `build/egm_artefacts/goldfish_review_report*.md`, which the isolation rules forbid. I did not open or use those files. Every finding above comes from the target, the GoldfishContext list, the repository source, and the pinned sqlparser source.

Reviewer status: completed
