# Goldfish Annotated Review Report

Status: resolved

**Target:** `docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (`full file`, lines 1–426)
**Source Audit:** `build/egm_artefacts/consolidated_review_report.md` (Pass 3: 0 Blocker, 7 Major, 3 Nit — 10 actions from 53 raw findings)
**Triage Summary:** 9 `PROPOSE FIX` | 1 `CONTEST` | 0 `ESCALATE` | 0 `DECLINE`

## Prioritized Findings & AI Suggestions

### [Issue A-1] [`egm-zoom-out` / `egm-implementation-readiness` / `egm-codebase-details` / `egm-comprehension` (`S5-ZO-01`, `S6-03`, `S8-04`, `S9-IR-1`, `S9-CD-1`)] - Severity: Major
*   **Affected Scope:** [Lines 111–114, 121, 135, 170, 184, 271, 294–316](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L111-L135) (`Task 1`, `Task 2`, `Task 4`)
*   **Discrepancy Description:** `pgaaf_foundation::coerce_sql_arg_value` omits floating-point SQL types and HTML boolean aliases already supported in `crates/surfaces/web/src/router.rs:332-375`; Task 4 omits removing local duplicate helpers in `web/{views,router}.rs`; Task 2's phrase `"omits the optional key"` conflicts with `CommandArgSpec` having no `has_default` field.
*   **Rationale:** Wiring `web` to a narrower `coerce_sql_arg_value` silently regresses existing float/boolean form coercion, and leaving local duplicates causes drift (`web/views.rs::discovered_schemas` sorts purely alphabetically whereas Task 1 puts `"desk"` first).
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified directly in `crates/surfaces/web/src/router.rs:332-375` and `views.rs:236-369`. Per Stage 8 (`S8-04`), making `coerce_sql_arg_value` a superset, deleting the `web` duplicates, and clarifying empty-input omission in Task 2 without adding `has_default: bool` to `CommandArgSpec` resolves all five findings cleanly.
*   ***Proposed Edit:***
    *   Location: `Task 1 Step 3`, `Task 2 Steps 1 & 3`, `Task 4 Interfaces & Steps 3–4`
    *   Change: Specify `coerce_sql_arg_value` (lowercase/trim `sql_type`) to include `numeric`/`real`/`double precision`/`float4`/`float8` -> finite `f64` and `"true"|"1"|"on"|"yes"` / `"false"|"0"|"off"|"no"` for booleans. Add `json_to_generic_table` to Task 4 Consumes; instruct Task 4 Steps 3–4 to delete local `CommandArgSpec`, `parse_operation_args`, `discovered_schemas`, `extract_dynamic_rows`, and `coerce_form_value` in `web/{views,router}.rs` (noting `"desk"`-first ordering shift and mapping `Err(msg)` to `SurfaceError::bad_request`). Clarify in Task 2 that `Enter` on empty input omits *that* key from the payload map.

### [Issue A-2] [`egm-codebase-details` (`S9-CD-2`)] - Severity: Major
*   **Affected Scope:** [Lines 80, 140](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L140) (`Risks & Limits`, `Task 1 Step 4`)
*   **Discrepancy Description:** `PgGatewayBackend::preview_forma_revision` says "commit and drop the read-only tx, then run `preview_atelier_revision_forma` inside `tokio::task::spawn_blocking`", omitting `drop(client);`.
*   **Rationale:** In `crates/bin/gateway/src/backend.rs:333-355`, `tx.commit().await?` consumes `tx`, but the pooled `deadpool_postgres::Object` (`client`) stays checked out from the primary pool until explicitly dropped (`drop(client);`) or function exit.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** One-line fix that ensures primary DB pool slots are never held during CPU-bound `pgaaf-forma` compilation.
*   ***Proposed Edit:***
    *   Location: `Risks & Limits` (line 80) and `Task 1 Step 4` (line 140)
    *   Change: Require `tx.commit().await?; drop(client);` before `tokio::task::spawn_blocking` so the pooled primary connection is returned prior to compilation.

### [Issue A-3] [`egm-design` / `egm-implementation-readiness` / `egm-zoom-out` (`S7-DES-03`, `S7-DES-04`, `S8-05`, `S9-IR-4`)] - Severity: Major
*   **Affected Scope:** [Lines 31, 52, 296, 304–315](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L304-L315) (`Proposed Architecture`, `Global Constraints`, `Task 4 Steps 3–4`)
*   **Discrepancy Description:** Plan does not require `#atelier-preview-form` / `#atelier-preview-result` to sit outside `#app-region`, does not specify `new URLSearchParams(new FormData(f))` or `#atelier-preview-form` input names, does not require `!r.ok` responses in `INLINE_JS` to use `textContent` (never `innerHTML`), and omits mapping `Json`/`Form` extraction rejections to `400`.
*   **Rationale:** Placing `#atelier-preview-form` inside `#app-region` lets concurrent `event: app` SSE swaps wipe unsaved TOML drafts (`0513` §6); sending `new FormData(f)` triggers `415 Unsupported Media Type` on `axum::extract::Form`; assigning `!r.ok` via `innerHTML` creates a raw-JSON/XSS sink.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Prevents real data-loss, `415`, and XSS bugs with ~15 bytes of JS and zero architectural complexity.
*   ***Proposed Edit:***
    *   Location: `Proposed Architecture`, `Global Constraints`, `Task 4 Steps 3–4`
    *   Change: Mandate `#atelier-preview-form` (inputs `manifest_toml`, `models_toml`, `expected_sha256`) and `#atelier-preview-result` render as siblings **outside** `#app-region`; require `INLINE_JS` to send `new URLSearchParams(new FormData(f))` with `X-Requested-With: fetch`, branch on `r.ok`, and write non-`2xx` bodies via `textContent` (never `innerHTML`); map `Json`/`Form` extraction failures to `SurfaceError::bad_request` (`400`).

### [Issue A-4] [`egm-codebase-details` (`S9-CD-3`)] - Severity: Major
*   **Affected Scope:** [Line 401](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L401) (`Task 6 Step 1 item 3`)
*   **Discrepancy Description:** Line 401 says to seed a `SYSTEM_USER` binding for `pgaaf_direct_operator` without specifying that PostgreSQL 19 `SYSTEM_USER` returns `<auth_method>:<identity>`.
*   **Rationale:** `sql/kernel/02_runtime_schema.sql:35,57,84` matches `pb.system_user_dn = SYSTEM_USER`. Seeding bare `'pgaaf_direct_operator'` fails closed with 0 rows under `FORCE RLS`.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified in `02_runtime_schema.sql`; prevents a guaranteed Task 6 test failure on first run.
*   ***Proposed Edit:***
    *   Location: `Task 6 Step 1 item 3` (line 401)
    *   Change: Connect as `pgaaf_direct_operator` first, query `SELECT SYSTEM_USER`, and seed that exact `<auth_method>:<identity>` string into `runtime.principal_bindings.system_user_dn`.

### [Issue A-5] [`egm-implementation-readiness` / `egm-codebase-details` (`S9-IR-2`, `S9-IR-3`, `S9-IR-7`, `S9-CD-4`, `S9-CD-5`)] - Severity: Major
*   **Affected Scope:** [Lines 163, 182, 184, 192, 219–220, 225, 238, 242–244, 253](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L163) (`Task 2`, `Task 3`)
*   **Discrepancy Description:** Task 2 omits `error: Option<String>` on `SelectCommand` (for zero-arg submit errors) and `#[serde(skip)]` on `GenericAppView::command_prompt`; Task 3 omits Slint `horizontal-stretch: 1; min-width: 0px;`, `ComboBox` binding, empty `payload_json` -> `json!({})` handling, `RawQueryResult` re-export, and the `0523` callback rename note.
*   **Rationale:** Clearing `command-payload-json` to `""` on success would break follow-up zero-arg invocations unless empty/whitespace defaults to `json!({})`; `GenericAppView` derives `Serialize, Deserialize`.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Crisp 1-line contracts eliminate concrete compile/runtime traps in Tasks 2 and 3.
*   ***Proposed Edit:***
    *   Location: `Task 2 Steps 3–4` and `Task 3 Interfaces & Steps 3–4`
    *   Change: (Task 2) Require `CommandPromptState` to derive `Debug, Clone, PartialEq, Eq`, hold `error: Option<String>` on both `SelectCommand` and `InputArgs` (or via `set_error`), handle `Backspace`/`Char` (clearing `error`) and intermediate-vs-final `Enter`, put `#[serde(skip)]` on `GenericAppView::command_prompt` (+ `#[serde(default)]` on new vec fields), and initialize them in `from_json_array`. (Task 3) Specify Slint `overflow: elide; horizontal-stretch: 1; min-width: 0px;`, `ComboBox` binding (`model: root.discovered-commands; current-value <=> root.selected-command; enabled: !root.revoked;`), `payload_json.trim().is_empty()` -> `json!({})`, re-export `RawQueryResult` from `lib.rs`, and note the intentional rename from `0523` §4.2's `invoke-generic-command` to `run-generic-command`.

### [Issue A-6] [`egm-design` / `egm-comprehension` / `egm-structural` / `egm-style` / `egm-zoom-out` (`S6-01`, `S6-02`, `S6-04`, `S7-DES-01`, `S7-DES-02`, `S7-STR-2`, `S7-STY-1`, `S7-STY-3`, `S8-05`)] - Severity: Major
*   **Affected Scope:** [Lines 23, 29, 75–82, 419–420](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L75-L82) (`Non-Goals`, `Proposed Architecture`, `Risks & Limits`, `Task 6 Step 3`)
*   **Discrepancy Description:** `apply-atelier`'s greenfield + exact-SHA ceiling (no v2 in-place upgrades until `M8.1`) is unstated; line 81 uses past-tense `"verified at 60x20"`; lines 79–80 use LaTeX `$2N$` and hedged future triggers; `ADR-044`, `atelier`'s pinned `FORMA_IR_SHA256`, and workstation-local `ste-lint.py` lack brief context.
*   **Rationale:** Pure scope/prose clarity with zero code cost.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Prevents readers from assuming `--channel` supports in-place v2 upgrades and removes uncalibrated past-tense / LaTeX markup.
*   ***Proposed Edit:***
    *   Location: `Non-Goals`, `Proposed Architecture`, `Risks & Limits`, `Task 6 Step 3`
    *   Change: State `apply-atelier` supports greenfield initial creation + exact-SHA idempotent re-apply only (in-place v2 upgrades deferred to `M8.1`); calibrate L81 (`"to be verified at 60x20 in Task 2"`); replace `$2N$` with `` `2N` `` and state Wave 5 ceilings plainly (`256 KiB` body cap on Tokio's default blocking pool, no Wave 5 subscriber cap or custom semaphore); add 1-clause glosses for `ADR-044` and `atelier`'s pinned `FORMA_IR_SHA256` (`sql/kernel/04_atelier_app.sql`); note `ste-lint.py` (`G8`) is skipped in bare CI when absent.

### [Issue A-7] [`egm-inventive-catalyst` / `egm-design` / `egm-zoom-out` (`S5-IC-1`, `S5-IC-2`, `S5-IC-3`, `S7-DES-01`, `S8-01`, `S8-02`, `S8-03`)] - Severity: Major
*   **Affected Scope:** [Lines 29, 52, 79–82, 140, 298–303, 315](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L79-L82) (`Proposed Architecture`, `Risks & Limits`, `Task 1`, `Task 4`)
*   **Discrepancy Description:** `S5-IC-1`..`3` and `S7-DES-01` propose adding `DiscoveryEnvelope::forma_preview_enabled`, a bespoke `Semaphore`/`429`/`503` preview limiter, and stateful `WebSseState` `default_list_query` caching + `404` re-discovery.
*   **Rationale:** Stage 5/7 argue these decouple preview UI gating, bound blocking-pool fan-in, and halve Web SSE DB transactions.
*   ***AI Suggestion:*** CONTEST
*   ***Justification:*** Contested with verifiable codebase evidence (corroborated by Stage 8 `S8-01`–`S8-03`): (1) `DiscoveryEnvelope` (`crates/foundation/src/lib.rs:98-104`) is the schema-agnostic `A5` projection shared by all surfaces and must not carry an `Atelier`-specific capability bit; (2) `PgGatewayBackend` has no per-endpoint semaphore on any path and drops its pooled DB client before `spawn_blocking` (`A-2`), with the operational ceiling documented in `Risks & Limits` (`A-6`); (3) `render_state_strip` (`crates/surfaces/web/src/views.rs:72-94,432-442`) renders `envelope.schema_version` and `envelope.policy_epoch` from `&DiscoveryEnvelope`, so caching `default_list_query` in `WebSseState` adds state-machine complexity and stale `#state-strip` risk for an inherited Wave 2 cost.
*   ***Proposed Edit:***
    *   Location: N/A (contested; prose ceilings updated via `A-6`)
    *   Change: None.

### [Issue A-8] [`egm-implementation-readiness` / `egm-codebase-details` / `egm-comprehension` / `egm-design` / `egm-zoom-out` (`S5-ZO-02`, `S5-ZO-03`, `S6-06`, `S6-07`, `S6-08`, `S7-DES-05`, `S9-IR-5`, `S9-IR-6`, `S9-CD-6`, `S9-CD-7`)] - Severity: Nit
*   **Affected Scope:** [Lines 49, 113–114, 125, 139, 197, 302, 361, 366–368, 382–392](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L113-L114) (`Global Constraints`, `Tasks 1, 2, 4, 5, 6`)
*   **Discrepancy Description:** Minor task-level details: `runtime.schema_migrations` probe ordering relative to `BEGIN;`, `compiled_sql_units` on parse/3VL vs mismatch, `render_revoked_fragment(st.auth.policy_epoch)`, `run_smoke` `work_items_count` when `Some`, `$1 = project_id` in Task 5, `sse_payload_matches_schema` / `json_to_generic_table` edge details, uncompiled `A5` command `404` behavior, and `MockIdp`/`SseLineParser` scope notes.
*   **Rationale:** 1-clause clarifications eliminate remaining minor implementer ambiguities.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Worth applying cleanly in the same pass.
*   ***Proposed Edit:***
    *   Location: `Global Constraints` (L49) and `Tasks 1, 2, 4, 5, 6`
    *   Change: Specify `runtime.schema_migrations` probe runs before `BEGIN;`; clarify `compiled_sql_units` (`0` on parse/3VL error, `pkg.sql_units.len()` on mismatch); pass `st.auth.policy_epoch` to `render_revoked_fragment`; state `work_items_count = view.rows.len()` when `default_list_query` is `Some`; name `$1 = project_id` in Task 5; specify `sse_payload_matches_schema` checks `payload["events"][*]` and `json_to_generic_table` preserves first-row key order (empty on non-array/empty); clarify uncompiled `A5` command dispatch surfaces `404` without session teardown; note `MockIdp` and `SseLineParser` duplication as accepted Wave 5 scope.

### [Issue A-9] [`egm-comprehension` / `egm-structural` / `egm-style` (`S6-05`, `S7-STR-1`, `S7-STY-2`, `S7-STY-4`, `S7-STY-5`, `S7-STY-6`)] - Severity: Nit
*   **Affected Scope:** [Lines 5, 13, 17, 25, 29, 35, 44, 70](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L5-L70) (`FeatureRange`)
*   **Discrepancy Description:** Minor FeatureRange polish: passive Wave 2 wrapper caveat in `File Structure`, dense L29 sentences + `"churn"`, subjective `"clutters"`, adjacent word repeats (`authoring`, `Live`/`live`), and late glosses for `B3ZL`, `3VL`, and `policy_epoch`.
*   **Rationale:** Tightens prose and front-loads glosses for fresh readers.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Quick, low-risk prose cleanup.
*   ***Proposed Edit:***
    *   Location: `FeatureRange` (lines 5–70)
    *   Change: Move Wave 2 `TuiClient`/`DesktopClient` wrapper caveat to `## Non-Goals`; split dense L29 sentences and replace `"API churn"`/`"churning"` with `"API changes"`/`"modifying"`; replace `"clutters"` with `"exposes unused mutation inputs"`; remove adjacent word repeats (`authoring`, `Live`/`live`); add early 1-clause glosses for `B3ZL`, `3VL`, and `policy_epoch`.

### [Issue A-10] [`egm-style` (`S9-STY-01`..`07`)] - Severity: Nit
*   **Affected Scope:** [Lines 102, 193, 238, 275, 313, 370, 405–406](../../docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md#L102) (`DetailedRange`)
*   **Discrepancy Description:** Minor Task 1–6 wording nits (`lib.rs` note, dense L193 keybinding sentence, `elision`/`elide` tautology, `INLINE_JS` misclassified as Task 6 interface, `"progressively"`, `"Filter non-04_migrations/"`, `"short-circuiting cleanly"`/`"immediately exposes"`).
*   **Rationale:** Keeps task steps dry, measurable, and unambiguous.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Easy to apply in the same batch edit.
*   ***Proposed Edit:***
    *   Location: Lines 102, 193, 238, 275, 313, 370, 405–406
    *   Change: Calibrate `lib.rs` note (`exposes the registry module`), split L193 keybindings into sub-bullets, remove `elision`/`elide` tautology, relabel `INLINE_JS` cap as an internal constraint, drop `"progressively"`, write `"Exclude 04_migrations/ units"`, and replace `"short-circuiting cleanly"`/`"immediately exposes"` with `"exiting 0 with (already applied) without re-executing DDL"` and `"exposes"`.
