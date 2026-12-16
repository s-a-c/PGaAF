Reviewer: codebase-details

Scope: target lines 1–726 read in full (two pages), plus the persona, the standard, and context items A, B, and C. Some context files were checked by targeted reads or greps rather than end to end; they are listed before the status line.

## Blockers

**1. 🔴 Blocker — The author-SQL hardening misses its own canonical breakout payload**
- Affected scope: plan L106–108, L137, L532, L547–548, L609–612.
- Discrepancy: The plan rejects multi-statement SQL when `Parser::parse_sql` returns `stmts.len() != 1`. sqlparser 0.53.0, the pinned version, stops parsing at a bare `END` that follows a complete statement. It returns `Ok` with only the statements parsed so far.
- Consequence: `SELECT 1\nEND;\nALTER TABLE …\nCREATE FUNCTION …` parses to one `Statement::Query`. The new check never fires, test `forma_rejects_author_sql_breakouts` (L532) fails, and the `BEGIN ATOMIC … END` breakout (Task 6, L609–612, expects `400`) is accepted.
- The same bypass applies to every raw field (`check`, `generated_virtual`, `set_columns`, `default`), for example `true END; ALTER TABLE …`.
- The plan needs a rule that the parser consumed the whole input, for example rejecting any stray `;` or top-level `END` token with the tokenizer, or requiring the trailing token to be EOF.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/Cargo.lock:6170-6172` (`sqlparser 0.53.0`).
  - `/Users/s-a-c/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/sqlparser-0.53.0/src/parser/mod.rs:410-438`. Line 424 is `if expecting_statement_delimiter && word.keyword == Keyword::END { break; }`. The only "end of statement" check is at 431–433.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/linter.rs:98-115` (uses `Parser::parse_sql`).
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/codegen_sql.rs:479` (splices `sql_body` into `BEGIN ATOMIC … END;`).
- The runtime result is (unverified): this persona cannot compile. The conclusion comes from reading the pinned dependency source.

**2. 🔴 Blocker — L445 states that the existing coercion error text is preserved; the text it quotes does not exist**
- Affected scope: plan L445, citing `router.rs:335-339`.
- Discrepancy: The plan says to keep `format!("invalid value for '{key}': {msg}")` "as `router.rs:335-339` does today". The code has per-type messages: `Invalid integer for '{key}'` (337), `Invalid number for '{key}'` (346), `Invalid finite number for '{key}'` (352), `Invalid boolean for '{key}'` (362), `Invalid JSON for '{key}'` (368).
- The plan introduces a new problem `detail` text and presents it as the current one, so a user-facing behavior change goes undeclared.
- No test pins the old strings, so the fix is to either correct the sentence and declare the change, or keep the per-type messages.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:332-375`.

**3. 🔴 Blocker — L94 describes a per-event `policy_epoch` equality check that the code does not have**
- Affected scope: plan L94 ("The stream accepts events only at `event.policy_epoch == auth.policy_epoch`").
- Discrepancy: `EventNotification` has no `policy_epoch` field. `spawn_scoped_event_receiver` filters on `(tenant_id, app_instance_id)` and allowed contracts, and closes only on eviction `epoch > auth_epoch`. The HTTP delta payload carries no `policy_epoch` either.
- The sentence restates the review rule of `CODING_STANDARDS.md` §1 as current behavior. An implementer told to "keep" it would look for a field that does not exist.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:242-250`, `469-472`, `505-507`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/backend.rs:271-316` (298 is the eviction guard).
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/http/src/router.rs:308-324`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/CODING_STANDARDS.md:8`.

**4. 🔴 Blocker — L467 calls `is_integer_sql_type` and `is_boolean_sql_type` "now-unused"; both are load-bearing for rendering**
- Affected scope: plan L467.
- Discrepancy: The two functions choose the form control in each command dialog: a `&lt;select&gt;` for booleans and `type="number"` for integers. Deleting them as instructed breaks compilation. The plan does not say how control selection is done afterwards, so it leaves a design choice open.
- Evidence: definitions at `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/views.rs:371`, `378`; uses at `511`, `516`.

## Majors

**5. 🟡 Major — `c` is a no-op on `desk` (L306): an undeclared deviation from q1, misattributed to S-1032**
- Affected scope: plan L306 ("`c` is a no-op on `desk`… `S-1032` scopes the picker to non-`desk`").
- Discrepancy: 0523 §4.1 gates `[c]` only on "when `DiscoveryEnvelope` authorizes at least one command for the active schema". S-1032 says the same and never limits the picker to non-`desk`. With `desk_operator`, `desk` has three authorized commands, so the locked decision makes `[c]` available there.
- The plan narrows the decision without declaring it and cites the ticket for a scope the ticket does not contain.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:107`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:35-37`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/registry.rs:154-158` (desk commands).

**6. 🟡 Major — Files modified in Task 6 Step 4 (and L346) appear in no `Files:` block and not all in `OWNS`**
- Affected scope: plan L346, L716–726, against the Task 6 `Files:` block at L590–593 and the table at L69–76.
- Discrepancy: The doc-sync step modifies these without a `Modify:` marker under any task:
  - `docs/05-architecture/0523-…-decisions.md`
  - `docs/05-architecture/0513-…-ratatui-tui.md`
  - `.unlazy/wave5-interactive-atelier/GATES.md`
  - `GLOSSARY.md`
  - ticket S-1033
`GATES.md` `OWNS` contains neither `0513` nor `GLOSSARY.md`, and the `OWNS` update at L722 omits them.
- This also breaches the write-allowlist requirement of the standard.
- Related staleness: 0508 says packages are applied "exclusively through `crates/bin/dba-ops migrate apply`". The new command invalidates that sentence, and the doc-sync does not list 0508.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/.unlazy/wave5-interactive-atelier/GATES.md:3`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md:135`.

**7. 🟡 Major — Task 5 and Task 6 write outside the paths their tickets own, and the plan does not declare it**
- Affected scope: plan L75, L487–491 (Task 5) and L592, L694–697 (Task 6).
- Discrepancy: S-1035 owns `crates/bin/dba-ops/**` only, and S-1036 owns only the new conformance test. Task 5 adds `crates/forma/src/{linter,package,ir}.rs` and `Cargo.lock`. Task 6 adds `.github/workflows/ci.yml`.
- L722 adds them to `OWNS` but never names the ticket-scope deviation, unlike the declared deviations at L346 and L687.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:79`, `94`.

**8. 🟡 Major — Gate G6 breaks on 2027-01-01: the release window in the test fixture is hard-coded to expire**
- Affected scope: plan L675 against L501 and L568.
- Discrepancy: `pick_release_revision` requires a row with `active_during @> pg_catalog.clock_timestamp()`, and fails otherwise with "no active release window on channel 'stable'". The fixture publishes `[2026-01-01 00:00:00+00,2027-01-01 00:00:00+00)`. From 2027-01-01, `--channel stable` finds zero rows and test 3 fails.
- The window should be derived from `clock_timestamp()`, for example `[now - interval '1 day', now + interval '365 days')`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/conformance/tests/wave4_consumer_apps.rs:504-518` is the precedent. It checks only acceptance of a past window, not that it is active now.

**9. 🟡 Major — `TuiState.envelope` (L282) needs constructor and call-site changes that the plan does not specify**
- Affected scope: plan L281–282.
- Discrepancy: `TuiState::new(schema_version, policy_epoch)` has no envelope parameter, and `DiscoveryEnvelope` has no `Default`. The plan does not give a new constructor signature.
- Existing tests call `TuiState::new("3.1", 42)` at three sites and the 3-argument `GenericAppView::from_json_array` at one. They will not compile, yet L282 says "existing `60x20` `LedgerDesk` tests pass".
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/ui.rs:148-171`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/foundation/src/lib.rs:97-104`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/lib.rs:48`, `102`, `190`, `209`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/client.rs:649`.

**10. 🟡 Major — S-1031 and the spec require a unit test for "unauthorized role `403 Forbidden`"; the plan substitutes a predicate test without declaring a deviation**
- Affected scope: plan L192, L220.
- Discrepancy: The plan tests `registry::roles_allow` and defers the real `403` to the live Task 6 test. That is defensible, because `verify_contract_roles` is a PostgreSQL query. But it changes what the ticket requires and is not flagged as a deviation.
- Evidence:
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/wave5-tickets-S-1031-S-1036.md:21`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/build/egm_context/s-1038-spec.md:64`.
  - `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/backend.rs:191-231`.

## Nits

**11. 🟢 Nit — L335 lists `RawQueryResult` under "Modify" for the desktop client; it does not exist there**
- There are zero matches in `crates/surfaces/desktop-slint/src/**`, and L380 says "Add".
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/client.rs` and `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/lib.rs:15-19`.

**12. 🟢 Nit — L492 and L530 refer to `mod tests` in `crates/forma/src/{linter,package,ir}.rs` as if it existed**
- None of the three files has a `#[cfg(test)]` module today. L530 also does not say which file hosts each of the four cases.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/linter.rs`, `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/package.rs`, `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/ir.rs`.

**13. 🟢 Nit — L548 "return `ParseError`" in `compile_ir` names a type that is not a `FormaError` variant**
- `FormaError` has only `Io`, `ParseToml`, `Validation`, `SqlLint`, and `Drift`. The implementer must choose between `SqlLint(vec![LintViolation { kind: ParseError, … }])` and `Validation`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/ir.rs:11-18`.

**14. 🟢 Nit — L533 "yields the same" is wrong if the detail text is asserted**
- `SELECT true); …` fails in the parser's existing error path. The detail is `sqlparser failed to parse SQL: Expected: end of statement, found: )`, not "exactly one SQL statement".
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/forma/src/linter.rs:105-113`.

**15. 🟢 Nit — L453 "`st` is the router `State`"**
- `st` is the stream-unfold state `WebSseState`, not the axum `State<WebSurfaceState>`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:469-475`, `509`.

**16. 🟢 Nit — L25 limits `primitive` to `command` or `query`**
- The enum also has `event` and `policy`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/sql/kernel/02_runtime_schema.sql:260`.

**17. 🟢 Nit — The second citation at L94 (`foundation/src/lib.rs:469-471`) stops one line short**
- The epoch comparison `new_epoch > state.initial_policy_epoch` is on line 472.

**18. 🟢 Nit — L103 says "any `runtime.schema_migrations` row … with a different `package_sha256`"; L552 probes the latest row only**
- The probe is `ORDER BY migration_seq DESC LIMIT 1`. The constraint and the implementation disagree for a schema with mixed history.

**19. 🟢 Nit — L103 and L563 say "`b3zl` and the other compiled `DomainModule` schemas are deliberately not reserved"**
- `desk` and `atelier` are compiled `DomainModule` schemas and are reserved by L102 and L561.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/registry.rs:86-93`.

**20. 🟢 Nit — L347 and L361 leave the return type of `DesktopClient::execute_command_raw` ambiguous**
- L347 says both raw methods return `RawQueryResult`. The crate already has `CommandCallResult`, and the TUI precedent returns that for commands.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/desktop-slint/src/client.rs:38`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/tui/src/client.rs:225-229`.

**21. 🟢 Nit — Task 6 test 2 (L613–614) does not specify the JWT roles for `run_smoke`**
- The `desk` smoke needs `desk_operator`. The `atelier` smoke needs `atelier_viewer` or `atelier_author`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/forma/atelier/models/atelier.toml:45`; `/Users/s-a-c/Projects/s-a-c/PGaAF/main/forma/ledgerdesk/models/work_item.toml:126`.

**22. 🟢 Nit — The seam implementation (L213) differs from 0523 §4.3 and is not declared**
- 0523 §4.3 says "via `verify_atelier_revision_forma`". The plan adds `preview_atelier_revision_forma` over an extracted helper.
- S-1031's `AtelierDomainModule::verify_atelier_revision_forma` does not exist. It is a free function. The plan is correct here; the ticket text is not.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/bin/gateway/src/registry.rs:407`; `0523…md:139`.

**23. 🟢 Nit — L451–454 changes stream-loop error handling without flagging it as a behavior change**
- Today any `discover` or `execute_query` error in the loop is skipped. The plan terminates on `401`, `403`, and `409`.
- Evidence: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/crates/surfaces/web/src/router.rs:547-564`.

## Claims verified as accurate (sample)

- **Citations that resolve exactly:** L86, L94 (`backend.rs:298`), L104, L110, L158, L176, L203, L218, L224, L301, L413, L427, L468–474, L480, L495, L513, L562, L568–569, L580–582, L596–598, L602, L607–608, L618, L620, L675, L687, L696, L703–708, L716, L725.
- **Axioms and gates:** A1–A8 wording against 0502 §6.1; G1–G8 ownership; the vocabulary-test terms and scan roots; the four test names in `static_dag_and_purity.rs`.
- **Versions and structure:** `axum 0.8`, `maud 0.27`, `crossterm 0.28`, `slint ~1.14.1`; 18 `default-members`; `serde_json` without `preserve_order`.
- **Forma fixtures:** all existing `pg_type` values pass the L109 regex.
- **Live-test compatibility:** Wave 2 and Wave 4 live tests assert only content that survives Tasks 2 and 4.

## Not verifiable from the repository (unverified)

- crossterm `BackTab` behavior (L302).
- Slint `overflow: elide` and `current-index` reset semantics (L373, L387).
- The PostgreSQL `SYSTEM_USER` format (L617).
- `pg_has_role(…, 'MEMBER')` semantics (L566).

Reviewer status: completed
