# Consolidated EGM Goldfish Review Report (Re-Audit Pass 3)

- **Target Document:** [2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md](file:///Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md) (426 lines; `FeatureRange: 1..93`, `DetailedRange: 94..426`)
- **Review Mode:** Preset 1 — Full 5-Stage Consolidated Audit (`Stage 5` Zoom Out + Inventive Catalyst, `Stage 6` Naive Reader, `Stage 7` Design + Structural + Style, `Stage 8` Intermediate Zoom Out, `Stage 9` Implementation Readiness + Codebase Details + Detail Style)
- **Status:** `resolved`
- **Summary Counts:** **0 Blocker**, **7 Major** (6 actionable + 1 Stage 8 rejection bundle), **3 Nit** (10 consolidated actions deduplicated from 53 raw findings across 10 Goldfish reviewers)
- **Convergence Trajectory:**
  - **Pass 1:** 5 Blocker, 10 Major, 5 Nit (20 actions / 47 raw findings)
  - **Pass 2:** 2 Blocker, 9 Major, 3 Nit (14 actions / 56 raw findings)
  - **Pass 3:** **0 Blocker**, **7 Major**, **3 Nit** (10 actions / 53 raw findings) — **Blocker-free across all 10 Goldfish reviewers.**

---

## 🔴 Blocker Actions (0)

None. Every Pass 1 and Pass 2 Blocker is verified resolved, and all 10 Pass 3 Goldfish reviewers reported `0 Blockers`.

---

## 🟡 Major Actions (7)

### `A-1` — Make `pgaaf_foundation::coerce_sql_arg_value` a superset of `web::coerce_form_value` and delete `web` duplicates
- **Sources:** `S5-ZO-01`, `S6-03`, `S8-04`, `S9-IR-1`, `S9-CD-1`
- **Affected Scope:** Task 1 (lines 111–114, 121, 135), Task 2 (lines 170, 184), Task 4 (lines 271, 294–316)
- **Problem:** Existing `crates/surfaces/web/src/router.rs:332-375` (`coerce_form_value`) supports floating-point SQL types (`numeric`/`real`/`double precision`/`float4`/`float8` -> finite `f64`) and HTML boolean synonyms (`true|1|on|yes` / `false|0|off|no`), which Task 1's narrower `coerce_sql_arg_value` spec omits. Task 4 also omits deleting the duplicate `CommandArgSpec`, `parse_operation_args`, `discovered_schemas`, `extract_dynamic_rows`, and `coerce_form_value` in `web/{views,router}.rs`. Separately, Task 2's phrase `"omits the optional key"` conflicts with `CommandArgSpec` having no `has_default` field.
- **Action:** Specify `pgaaf_foundation::coerce_sql_arg_value` as a superset of `coerce_form_value` (including floats and HTML boolean synonyms); add `json_to_generic_table` to Task 4 Consumes; instruct Task 4 to delete the local duplicates in `web/{views,router}.rs` (noting the intentional `"desk"`-first ordering shift); clarify in Task 2 that `Enter` on empty input omits *that* key from the payload map (no `has_default: bool` added to `CommandArgSpec`).

### `A-2` — Explicitly `drop(client)` before `tokio::task::spawn_blocking` in `PgGatewayBackend::preview_forma_revision`
- **Sources:** `S9-CD-2`
- **Affected Scope:** Risks & Limits (line 80), Task 1 Step 4 (line 140)
- **Problem:** In `crates/bin/gateway/src/backend.rs`, `tx.commit().await?` consumes `tx`, but the pooled `deadpool_postgres::Object` (`client`) remains checked out from the primary pool until explicitly dropped (`drop(client);`) or function exit.
- **Action:** Specify `tx.commit().await?; drop(client);` before `tokio::task::spawn_blocking` so the primary DB pool slot is returned before CPU-bound `pgaaf-forma` compilation begins.

### `A-3` — Keep `#atelier-preview-form` outside `#app-region`, use `URLSearchParams`, and render `!r.ok` via `textContent`
- **Sources:** `S7-DES-03`, `S7-DES-04`, `S8-05`, `S9-IR-4`
- **Affected Scope:** Proposed Architecture (line 31), Global Constraints (line 52), Task 4 Steps 3–4 (lines 296, 304–315)
- **Problem:** Placing `#atelier-preview-form` inside `#app-region` would let concurrent `event: app` SSE `innerHTML` swaps wipe unsaved TOML drafts (`0513` §6). Using `new FormData(f)` directly in `fetch` sends `multipart/form-data` (`415` from `axum::extract::Form`), and assigning non-`2xx` `application/problem+json` bodies via `innerHTML` creates an XSS/raw-JSON sink.
- **Action:** Mandate that `#atelier-preview-form` (input names `manifest_toml`, `models_toml`, `expected_sha256`) and `#atelier-preview-result` render as siblings **outside** `#app-region`; require `INLINE_JS` to send `new URLSearchParams(new FormData(f))`, branch on `r.ok`, and write non-`2xx` responses via `textContent` (never `innerHTML`); map `Json`/`Form` extraction errors to `SurfaceError::bad_request` (`400`).

### `A-4` — Seed Task 6 `runtime.principal_bindings` with runtime `SELECT SYSTEM_USER` string
- **Sources:** `S9-CD-3`
- **Affected Scope:** Task 6 Step 1 item 3 (line 401)
- **Problem:** In PostgreSQL 19, `SYSTEM_USER` returns `<auth_method>:<identity>` (e.g., `scram-sha-256:pgaaf_direct_operator` or `trust:pgaaf_direct_operator`), never bare `'pgaaf_direct_operator'`. Seeding a bare string causes `FORCE RLS` to fail closed with 0 rows.
- **Action:** Instruct Task 6 to connect as `pgaaf_direct_operator` first, query `SELECT SYSTEM_USER`, and seed that exact returned string into `runtime.principal_bindings.system_user_dn`.

### `A-5` — Pin concrete Task 2 (`CommandPromptState`) and Task 3 (Slint elision, `ComboBox`, empty `payload_json`) contracts
- **Sources:** `S9-IR-2`, `S9-IR-3`, `S9-IR-7`, `S9-CD-4`, `S9-CD-5`
- **Affected Scope:** Task 2 (lines 163, 182, 184, 192), Task 3 (lines 219–220, 225, 238, 242–244, 253)
- **Problem:** (1) In Task 2, zero-arg command submission from `SelectCommand` needs an `error: Option<String>` slot (or `set_error`) to retain gateway errors, and `GenericAppView` derives `Serialize, Deserialize` (`#[serde(skip)]` needed on `command_prompt`). (2) In Task 3, clearing `command-payload-json` to `""` on success would fail `serde_json::from_str("")` on follow-up zero-arg invocations unless empty/whitespace defaults to `json!({})`; Slint elision requires `overflow: elide; horizontal-stretch: 1; min-width: 0px;`, `ComboBox` needs explicit binding, and `RawQueryResult` should be re-exported from `lib.rs`.
- **Action:** Add those concrete 1-line contracts to Tasks 2 and 3 (and note the intentional rename from `0523` §4.2's `invoke-generic-command` to `run-generic-command`).

### `A-6` — Document `apply-atelier` greenfield/exact-SHA ceiling, calibrate `Risks & Limits`, and gloss `ADR-*` / `FORMA_IR_SHA256` / `ste-lint.py`
- **Sources:** `S6-01`, `S6-02`, `S6-04`, `S7-DES-01` (prose ceiling), `S7-DES-02`, `S7-STR-2`, `S7-STY-1`, `S7-STY-3`, `S8-05`
- **Affected Scope:** Non-Goals (line 23), Proposed Architecture (line 29), Risks & Limits (lines 75–82), Task 6 Step 3 (lines 419–420)
- **Problem:** `apply-atelier` only supports greenfield initial schema creation and exact-SHA idempotent re-apply until `M8.1` (`crates/forma` emits `CREATE DOMAIN`/`CREATE TABLE` without `IF NOT EXISTS`); line 81 says `"verified at 60x20"` in past tense pre-implementation; lines 79–80 use LaTeX `$2N$` and hedged future triggers; `ADR-044`/`022`/`032`/`033`, `atelier`'s pinned `FORMA_IR_SHA256`, and workstation-local `ste-lint.py` lack brief context.
- **Action:** State the greenfield/exact-SHA ceiling in `Non-Goals` and `Risks & Limits`, calibrate line 81 (`"to be verified at 60x20 in Task 2"`), replace `$2N$` with `` `2N` `` and state Wave 5 concurrency/SSE boundaries plainly, add 1-clause glosses for `ADR-044` and `atelier`'s pinned `FORMA_IR_SHA256` (`sql/kernel/04_atelier_app.sql`), and note `ste-lint.py` (`G8`) is skipped in bare CI when absent.

### `A-7` — Reject speculative over-engineering (`DiscoveryEnvelope::forma_preview_enabled`, `Semaphore`, and stateful SSE caching)
- **Sources:** `S5-IC-1`, `S5-IC-2`, `S5-IC-3`, `S7-DES-01` (semaphore half), `S8-01`, `S8-02`, `S8-03`
- **Affected Scope:** Proposed Architecture (line 29), Global Constraints (line 52), Risks & Limits (lines 79–82), Task 1 (line 140), Task 4 (lines 298–303, 315)
- **Problem:** Stage 5 (`S5-IC-1`..`3`) and Stage 7 (`S7-DES-01`) proposed adding an `Atelier`-specific `forma_preview_enabled` boolean to schema-agnostic `DiscoveryEnvelope`, a bespoke `Semaphore`/`429`/`503` preview limiter, and stateful `WebSseState` `default_list_query` caching + `404` re-discovery.
- **Action:** Reject all three per Stage 8 (`S8-01`–`S8-03`) to keep `DiscoveryEnvelope` schema-agnostic, avoid premature optimization, and prevent stale `#state-strip` versions.

---

## 🟢 Nit Actions (3)

### `A-8` — Clarify minor Task 1, 2, 4, 5, and 6 implementation details
- **Sources:** `S5-ZO-02`, `S5-ZO-03`, `S6-06`, `S6-07`, `S6-08`, `S7-DES-05`, `S9-IR-5`, `S9-IR-6`, `S9-CD-6`, `S9-CD-7`
- **Action:** Place the `runtime.schema_migrations` idempotency probe before `BEGIN;` (or `ROLLBACK;` on early return); clarify `compiled_sql_units` (`0` on parse/3VL error, `pkg.sql_units.len()` on digest mismatch); pass `st.auth.policy_epoch` to `render_revoked_fragment`; state `work_items_count = view.rows.len()` when `default_list_query` is `Some`; name `$1 = project_id` in Task 5; specify `sse_payload_matches_schema` checks `payload["events"][*]` and `json_to_generic_table` preserves first-row key order (empty on non-array/empty); note uncompiled `A5` command dispatch surfaces `404` without session teardown; note `MockIdp` and `SseLineParser` duplication as accepted Wave 5 scope.

### `A-9` — Polish Feature Section structure and prose
- **Sources:** `S6-05`, `S7-STR-1`, `S7-STY-2`, `S7-STY-4`, `S7-STY-5`, `S7-STY-6`
- **Action:** Relocate Wave 2 `TuiClient`/`DesktopClient` wrapper caveat to `## Non-Goals`; split dense line 29 sentences and replace `"churn"`/`"churning"` with `"changes"`/`"changing"`; replace `"clutters"` with `"exposes unused mutation inputs"`; remove adjacent word repeats (`authoring`, `Live`/`live`); add brief early glosses for `B3ZL`, `3VL`, and `policy_epoch`; optionally pair `Goal` and `Non-Goals`.

### `A-10` — Polish Detailed Tasks wording
- **Sources:** `S9-STY-01`, `S9-STY-02`, `S9-STY-03`, `S9-STY-04`, `S9-STY-05`, `S9-STY-06`, `S9-STY-07`
- **Action:** Calibrate `lib.rs` note (L102), split L193 keybinding sentence into sub-bullets, remove `elision`/`elide` tautology (L238), relabel `INLINE_JS` cap as an internal constraint rather than a Task 6 interface (L275), drop `"progressively"` (L313), write `"Exclude 04_migrations/ units"` (L370), and replace `"short-circuiting cleanly"`/`"immediately exposes"` with measurable criteria (L405–406).

---

## Traceability Matrix (53 / 53 Raw Findings Mapped)

| Raw Finding ID | Stage | Raw Severity | Consolidated Action |
| :--- | :---: | :---: | :--- |
| `S5-ZO-01` | 5 | Major | `A-1` |
| `S5-ZO-02` | 5 | Nit | `A-8` |
| `S5-ZO-03` | 5 | Nit | `A-8` |
| `S5-IC-1` | 5 | Major | `A-7` (rejected per `S8-01`) |
| `S5-IC-2` | 5 | Major | `A-7` (rejected per `S8-03`) |
| `S5-IC-3` | 5 | Nit | `A-7` (rejected per `S8-02`) |
| `S6-01` | 6 | Major | `A-6` |
| `S6-02` | 6 | Major | `A-6` |
| `S6-03` | 6 | Major | `A-1` (resolved per `S8-04`) |
| `S6-04` | 6 | Major | `A-6` (scoped per `S8-05`) |
| `S6-05` | 6 | Nit | `A-9` |
| `S6-06` | 6 | Nit | `A-8` |
| `S6-07` | 6 | Nit | `A-8` |
| `S6-08` | 6 | Nit | `A-8` |
| `S7-DES-01` | 7 | Major | `A-6` (prose ceiling) / `A-7` (semaphore rejected per `S8-02`) |
| `S7-DES-02` | 7 | Major | `A-6` |
| `S7-DES-03` | 7 | Major | `A-3` |
| `S7-DES-04` | 7 | Major | `A-3` |
| `S7-DES-05` | 7 | Nit | `A-8` |
| `S7-STR-1` | 7 | Nit | `A-9` |
| `S7-STR-2` | 7 | Nit | `A-6` |
| `S7-STY-1` | 7 | Major | `A-6` |
| `S7-STY-2` | 7 | Nit | `A-9` |
| `S7-STY-3` | 7 | Nit | `A-6` |
| `S7-STY-4` | 7 | Nit | `A-9` |
| `S7-STY-5` | 7 | Nit | `A-9` |
| `S7-STY-6` | 7 | Nit | `A-9` |
| `S8-01` | 8 | Major | `A-7` |
| `S8-02` | 8 | Major | `A-7` |
| `S8-03` | 8 | Major | `A-7` |
| `S8-04` | 8 | Major | `A-1` |
| `S8-05` | 8 | Nit | `A-3`, `A-6` |
| `S9-IR-1` | 9 | Major | `A-1` |
| `S9-IR-2` | 9 | Major | `A-5` |
| `S9-IR-3` | 9 | Major | `A-5` |
| `S9-IR-4` | 9 | Major | `A-3` |
| `S9-IR-5` | 9 | Nit | `A-8` |
| `S9-IR-6` | 9 | Nit | `A-8` |
| `S9-IR-7` | 9 | Nit | `A-5` |
| `S9-CD-1` | 9 | Major | `A-1` |
| `S9-CD-2` | 9 | Major | `A-2` |
| `S9-CD-3` | 9 | Major | `A-4` |
| `S9-CD-4` | 9 | Nit | `A-5` |
| `S9-CD-5` | 9 | Nit | `A-5` |
| `S9-CD-6` | 9 | Nit | `A-8` |
| `S9-CD-7` | 9 | Nit | `A-8` |
| `S9-STY-01` | 9 | Nit | `A-10` |
| `S9-STY-02` | 9 | Nit | `A-10` |
| `S9-STY-03` | 9 | Nit | `A-10` |
| `S9-STY-04` | 9 | Nit | `A-10` |
| `S9-STY-05` | 9 | Nit | `A-10` |
| `S9-STY-06` | 9 | Nit | `A-10` |
| `S9-STY-07` | 9 | Nit | `A-10` |
