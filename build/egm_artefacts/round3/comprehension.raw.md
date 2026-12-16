## What this proposes

The plan makes the three interactive surfaces schema-generic instead of hard-wired to the `desk` reference schema. TUI and Desktop-Slint get a capability-gated Schema Switcher (read-only live view by default; command prompt or bar only when the caller's discovery envelope lists authorized commands), and Web gets a server-filtered `GET /web/events?schema=` plus an inline banner for discovered-but-uncompiled schemas. It adds an in-browser Atelier preview: a new `SurfaceBackend::preview_forma_revision` seam (DTOs in `pgaaf-foundation`, PostgreSQL-backed implementation in the gateway, gated through `atelier.list_projects`) compiles and 3VL-lints a TOML revision in memory before the author registers it. It adds `dba-ops migrate apply-atelier`, a two-connection deployment pull that reads a verified revision over an RLS-enforced operator DSN and applies its generated core SQL units over a separate migration-role DSN, refusing everything except greenfield creation and exact-SHA re-apply. Because that is the first path running DDL an operator did not author, Task 5 also sorts every author-controlled IR string field into validation classes and hardens the Forma linter; Task 6 adds live PostgreSQL 19 conformance tests and CI wiring.

## How the existing system works, per this document

PostgreSQL 19 is the sole authority: each first-party schema is written as Forma TOML, compiled by `pgaaf-forma` into SQL units plus a Rust `DomainModule`, and executed by the gateway; `discover_surface()` returns a `DiscoveryEnvelope` holding only the contracts the caller's `FORCE RLS` roles can see. Web (with `http`, `mcp`, `a2ui`) calls the gateway in-process through the `SurfaceBackend` trait, while TUI and Desktop-Slint go over HTTP/SSE through `TuiClient`/`DesktopClient`. Wave 4 already put the `Atelier` and `B3ZL` schemas on the gateway. Today TUI and Desktop bind `run_interactive`, `run_smoke`, and the refresh loop to `desk`; Web's `GET /web/events` refreshes only the `desk` regions; authors cannot validate TOML in the browser; and `dba-ops` applies only local package directories.

## Findings

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (line numbers as on disk).

### 1. 🟡 Major — Operator binding prerequisite has unbound inputs
- **Affected scope:** Global Constraints, `dba-ops` isolation, line 122; Task 6 Step 1 test 3, lines 710-713 and 770.
- **Gap:** The statement binds the `--atelier-dsn` session's `SYSTEM_USER` to "the deploying `(tenant_id, app_instance_id, principal_id)`" but gives a value only for `$4`. The plan does not say where `$1`–`$3` come from (which tenant, app instance, and principal to bind, or how an administrator learns those IDs). It also does not say which role "a session that can write the table" is; line 712 says `pgaaf_direct_operator` has only `SELECT`. `pgaaf_direct_operator` first appears at line 122 as a grantee and is never named as the role for `--atelier-dsn`; line 770 only implies it.
- **Rationale:** This is the one manual production step the plan depends on ("Without that binding, every Atelier read returns zero rows"), and Wave 5 adds no command for it. An administrator working from the document must guess three of four parameters and the writer role. A wrong guess surfaces later as "not found or not visible under FORCE RLS" (line 656).

### 2. 🟡 Major — Expression-class gate has no implementation hook for two of its fields
- **Affected scope:** Global Constraints, "Author-controlled SQL hardening", line 126; Task 5 Step 3, lines 626-628 against 633-636.
- **Gap:** Line 126 puts `query.sql_body`, `check`, `generated_virtual`, `set_columns` values, and `default` in the SQL expression class (exactly one fully consumed statement, no dollar-quote opener). The test table (line 636) must inject breakouts into `generated_virtual` and each `set_columns` value. The implementation steps route only `query.sql_body` (627) and every `default` (628) through the new gate, plus the existing `lint_check_expr` loop for checks. Nothing says where or how `generated_virtual` and `set_columns` values are linted (which function, which context string, whether wrapped as `SELECT {expr}`), or whether the existing loop already covers them.
- **Rationale:** The constraint, the test table, and the steps do not connect. The implementer must guess the mechanism for two of five expression-class fields, and the test contexts for those rows are unspecified while every other context is spelled out.

### 3. 🟡 Major — Fetch-path "Handoff to commit" cannot be reconstructed
- **Affected scope:** Task 4 Step 4, line 535 (with 462, 505-506, 512, 534).
- **Gap:** On the zero-JS path the reloaded page pre-fills the `atelier.register_revision` dialog from the submitted draft (506). On the `fetch` path the page is never reloaded: the fragment is swapped into `#atelier-preview-result` (512) and nothing copies the draft into the dialog. Line 535 still says "the server renders the dialog's textareas from the same submitted values on the next page load". It does not say which load carries those values or where they persist between the `fetch` POST and that load. The "Register this revision" hint it mentions is absent from the listed fragment content (534: badge, digest, unit count, diagnostics).
- **Rationale:** This is the authoring half of the "authoring-to-deployment loop" in the title. A reader cannot tell whether a requirement exists for the fetch path (persist and re-render the draft) or whether the author copies the TOML by hand; the two readings imply different code. The label "Handoff to commit" also reads as a git action in a plan that gates every git write (14, 130), when it means registering the revision (700).

### 4. 🟢 Nit — Unlinked references
- **Affected scope:** Lines 34, 35, 38, 71, 150.
- **Gap:** `0522` is a bare document number and its path never appears in the plan. `Wayfinder map ticket` (34), initiative `I-2` (34), `Seam 1` (150), and "Wave 3 surface" (71) are tracker or process vocabulary with no link or definition. `0508` gets a file name only at lines 93 and 683.
- **Rationale:** These fail the inline, earlier, or linked rule, so a reader must guess paths and terms. Each is background rather than a step, so Nit.

### 5. 🟢 Nit — "reverted-Beta4" undefined
- **Affected scope:** Line 625.
- **Gap:** "The reverted-Beta4, dynamic-`EXECUTE`, and AST checks keep their behaviour." Nothing says what Beta4 is or which check was reverted.
- **Rationale:** Project-specific history. The instruction (keep `lint_sql` unchanged) does not depend on it, so Nit.

### 6. 🟢 Nit — Policy epoch never defined
- **Affected scope:** Lines 111, 278, 343, 357, 389, 428, 496.
- **Gap:** `policy_epoch` appears as a state field, a `RawQueryResult` field, a `409` error class, and a stream-revocation trigger. The plan never says what the epoch counts, who raises it, or where a surface reads the value; line 30 names only the `X-Pg-Observed-Token` header. The eviction-guard sentence (111) lets a reader infer it.
- **Rationale:** Wave 5 changes none of this, so no step is blocked, but a one-clause definition would remove the guess.

### 7. 🟢 Nit — "Wave 5 packages declare no sidecars" is vague
- **Affected scope:** Line 661.
- **Gap:** The phrase does not say whether it means the test fixtures or a rule for all packages. A pulled revision that does declare a sidecar (a supported feature, line 28) has its `04_migrations/` units dropped, and no warning or refusal is stated.
- **Rationale:** A reader cannot tell whether `apply-atelier` is a complete or a partial deployment for such a revision.

### 8. 🟢 Nit — `PGAAF_OPERATOR_PASSWORD` origin unstated
- **Affected scope:** Line 770 (against 689).
- **Gap:** "Take the password from `PGAAF_OPERATOR_PASSWORD`." Line 689 cites `crates/conformance/src/lib.rs:16-23` for the DSN overrides but nothing for this variable. Whether the harness exports it or the operator must is not stated.
- **Rationale:** The step can be written as specified, but the prerequisite is a guess.

### 9. 🟢 Nit — "`desk` counts as explicit" is unexplained
- **Affected scope:** Line 457 against 492.
- **Gap:** Line 457 says an omitted or blank `schema` defaults to `desk`, an explicit unknown schema returns `404`, "and `desk` counts as explicit". Line 492 then applies the `404` check to the resolved value, which makes the trailing clause redundant or hints at a different omitted-value behaviour.
- **Rationale:** A reader cannot tell whether an omitted `?schema=` for a principal without `desk` returns `404` or falls back to the first discovered schema as the TUI does (338).

### 10. 🟢 Nit — IR field names in the validation table are descriptive, not located
- **Affected scope:** Lines 125, 632-634, 637.
- **Gap:** Rows such as "the temporal key and temporal foreign-key column names" (634) carry no IR path, and "temporal key" is defined nowhere in the plan. `outbox_intent_type` (125, 632, 634) is the only identifier-class field given without a parent path, unlike `column.domain` or `package.name`.
- **Rationale:** The test must list "every IR string field", so its author has to map prose categories to struct fields by reading `ir.rs`.

STATUS: completed — 0 Blocker, 3 Major, 7 Nit
