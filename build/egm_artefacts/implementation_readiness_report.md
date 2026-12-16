# Stage 9 — Detailed Implementation Readiness, Codebase Details & Style Report (Re-Audit Pass 3)

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (DetailedRange: lines 94–426)
Standard: `implementation-readiness-standard.md`

---

## Implementation Readiness (`egm-implementation-readiness`)

**Verdict:** 0 Blockers, 4 Majors, 3 Nits.

- **`S9-IR-1` [Major] (L112, L135, L271, L294–315):** `coerce_sql_arg_value` omits floating-point SQL types (`numeric`/`real`/`double precision`/`float4`/`float8` -> finite `f64`) and HTML boolean spellings (`true|1|on|yes` / `false|0|off|no`) currently supported by `web/src/router.rs::coerce_form_value`, and Task 4 omits instructions to delete the duplicate helpers in `web/{views,router}.rs`.
- **`S9-IR-2` [Major] (L163, L182, L184, L192):** `CommandPromptState` needs explicit `error: Option<String>` support on both `SelectCommand` (for zero-arg submit errors) and `InputArgs`, explicit `Backspace`/`Char`/`Enter` transitions, and `#[serde(skip)]` on `GenericAppView::command_prompt`.
- **`S9-IR-3` [Major] (L219, L238, L244, L253):** Specify Slint cell elision attributes (`overflow: elide; horizontal-stretch: 1; min-width: 0px;`), `ComboBox` binding (`model`/`current-value`/`enabled`), and empty/whitespace `payload_json` defaulting to `json!({})` (since clearing `command-payload-json` to `""` would fail `serde_json::from_str("")`).
- **`S9-IR-4` [Major] (L296, L304–308, L313, L315):** Specify `#atelier-preview-form` input names (`manifest_toml`, `models_toml`, `expected_sha256`), `INLINE_JS` `URLSearchParams(new FormData(f))` encoding (avoiding `multipart/form-data` `415`), non-`2xx` `textContent` error rendering, and `SurfaceError::bad_request` on `Json`/`Form` extraction failure.
- **`S9-IR-5` [Nit] (L361):** Specify that `runtime.schema_migrations` idempotency probe runs before `BEGIN;` (or rolls back before returning).
- **`S9-IR-6` [Nit] (L125, L139):** Clarify `compiled_sql_units` is `0` on parse/3VL error and `pkg.sql_units.len()` on digest mismatch.
- **`S9-IR-7` [Nit] (L219, L225, L253):** Note the intentional rename from `0523` §4.2's `invoke-generic-command` to `run-generic-command` (avoids Slint `invoke_invoke_generic_command`).

---

## Codebase Details (`egm-codebase-details`)

**Verdict:** 0 Blockers, 3 Majors, 4 Nits. All existing file paths, SQL grants, crate dependencies, and conformance test names verified clean.

- **`S9-CD-1` [Major] (L112, L121, L135, L271):** Same as `S5-ZO-01` / `S9-IR-1`: preserve `web/src/router.rs:332-375` float/numeric coercion and HTML boolean aliases in `pgaaf_foundation::coerce_sql_arg_value`, and explicitly delete duplicates in `web/{views,router}.rs`.
- **`S9-CD-2` [Major] (L80, L140; `crates/bin/gateway/src/backend.rs:333-355`):** In `PgGatewayBackend::preview_forma_revision`, `tx.commit().await?` consumes `tx`, but the pooled `deadpool_postgres::Object` (`client`) remains checked out until explicitly dropped (`drop(client);`) before `tokio::task::spawn_blocking`.
- **`S9-CD-3` [Major] (L401; `sql/kernel/02_runtime_schema.sql:35,57,84`):** In PostgreSQL 19, `SYSTEM_USER` returns `<auth_method>:<identity>` (never bare `'pgaaf_direct_operator'`). Task 6 must connect as `pgaaf_direct_operator`, query `SELECT SYSTEM_USER`, and seed that exact string into `runtime.principal_bindings.system_user_dn`.
- **`S9-CD-4` [Nit] (L163, L182):** `GenericAppView` derives `Serialize, Deserialize`, so `CommandPromptState` needs `Debug, Clone, PartialEq, Eq` + `#[serde(skip)]` on `command_prompt`, and `from_json_array` must initialize new fields.
- **`S9-CD-5` [Nit] (L219–220, L242–243):** Re-export `RawQueryResult` from `crates/surfaces/desktop-slint/src/lib.rs`, and note the `run-generic-command` vs `0523` §4.2 `invoke-generic-command` naming difference.
- **`S9-CD-6` [Nit] (L302):** Specify `st.auth.policy_epoch` when calling `render_revoked_fragment(policy_epoch: i64)` on `401`/`403`/`409` stream errors.
- **`S9-CD-7` [Nit] (L361):** Place the `runtime.schema_migrations` idempotency probe before `BEGIN;` (or `ROLLBACK;` on early return).

---

## Detail Style Critic (`egm-style`)

**Verdict:** 0 Blockers, 0 Majors, 7 Nits.

- **`S9-STY-01` [Nit] (L102):** Calibrate `already exposes preview_atelier_revision_forma` -> `already exposes the registry module, so adding pub fn preview_atelier_revision_forma requires no lib.rs edit`.
- **`S9-STY-02` [Nit] (L193):** Split 73-word semicolon-chained keybinding sentence into sub-bullets.
- **`S9-STY-03` [Nit] (L238):** Remove `elision`/`elide` tautology.
- **`S9-STY-04` [Nit] (L275):** Relabel `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES` as an internal constraint rather than a Task 6 interface.
- **`S9-STY-05` [Nit] (L313):** Drop `"progressively"` in `"progressively intercept"`.
- **`S9-STY-06` [Nit] (L370):** Replace `"Filter non-04_migrations/ units"` with `"Exclude 04_migrations/ units (...), sort the remaining units by order"`.
- **`S9-STY-07` [Nit] (L405–406):** Replace `"short-circuiting cleanly"` with `"exiting 0 with (already applied) without re-executing DDL"` and `"immediately exposes"` with `"exposes"`.
