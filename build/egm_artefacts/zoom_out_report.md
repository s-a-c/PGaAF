# Stage 5 — Zoom Out & Inventive Catalyst Report (Re-Audit Pass 3)

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (lines 1–426)
Standard: `zoom-out-standard.md`

---

## Zoom Out Audit (`egm-zoom-out`)

**Verdict:** 0 Blockers, 1 Major, 2 Nits.
**Zero-Issue Categories:** Context Sufficiency, Root Problem Focus, Simplicity & Extensibility (YAGNI / Premature Optimization / Minimalist Data Flow / Architectural Dead-Ends), Anti-Weeds (Altitude Control & Right Placement).

### Findings

- **`S5-ZO-01` [Major] — Promoting existing `web` helpers to `crates/foundation` without deleting local duplicates, plus a coercion regression**
  - **Affected Scope:** `Proposed Architecture` (L29), `Task 1` (L111–114, L135), `Task 4` (L271, L294–316).
  - **Simplicity / Reuse Rationale:** `crates/surfaces/web/src/views.rs` already implements `CommandArgSpec`, `parse_operation_args`, `discovered_schemas`, and `extract_dynamic_rows` + `format_json_cell`, and `crates/surfaces/web/src/router.rs` implements `coerce_form_value` (which handles floating-point SQL types `numeric`/`real`/`double precision`/`float4`/`float8` and HTML boolean synonyms `1`/`on`/`yes`, `0`/`off`/`no`). Task 1's `coerce_sql_arg_value` spec omits those types/synonyms, and Task 4's steps omit deleting the local duplicates and delegating `extract_dynamic_rows` to `json_to_generic_table`.
  - **Suggested Fix:** Make `pgaaf_foundation::coerce_sql_arg_value` a superset of `coerce_form_value`, add `json_to_generic_table` to Task 4's consumed interfaces, and instruct Task 4 to remove the local duplicates in `web/{views,router}.rs`.

- **`S5-ZO-02` [Nit] — `MockIdp` + ephemeral PG 19 conformance harness will be copy-pasted in Task 6**
  - **Affected Scope:** `Task 6` (L382–392).
  - **Simplicity / Reuse Rationale:** `Wave4Env`/`MockIdp` live privately in `wave4_consumer_apps.rs`; consider extracting to `crates/conformance/src/lib.rs` (or `tests/common/mod.rs`) if ownership permits, or note as accepted test-harness duplication.

- **`S5-ZO-03` [Nit] — Pure `SseLineParser`/`SseMessage` framing remains duplicated across `tui` and `desktop-slint`**
  - **Affected Scope:** `File Structure` (L35), `Task 3` (L211, L242).
  - **Simplicity / Reuse Rationale:** Deferring `TuiClient`/`DesktopClient` HTTP wrapper deduplication is justified by `A7`, though pure `SseLineParser`/`SseMessage` framing has zero `reqwest` dependency for future cleanup. No Wave 5 change required.

---

## Inventive Catalyst Audit (`egm-inventive-catalyst`)

**Verdict:** 0 Blockers, 2 Majors, 1 Nit.

### `S5-IC-1` [Major] — Cross-Crate Implicit Coupling on `atelier.list_projects` as Preview RBAC Proxy
- **Affected Scope:** Proposed Architecture (L29), Risks & Limits (L82), Task 1 (L140), Task 4 (L315).
- **False Compromise:** Proxying preview RBAC through `atelier.list_projects` in `gateway/src/backend.rs` and duplicating that heuristic (`atelier.list_projects` discovered) in `web/src/views.rs` creates cross-crate drift if grants change.
- **Proposed Resolution:** Add `#[serde(default)] pub forma_preview_enabled: bool` to `DiscoveryEnvelope` in `crates/foundation/src/lib.rs`, computed solely by `PgGatewayBackend::discover`, and gate `#atelier-preview-form` on `envelope.forma_preview_enabled`.

### `S5-IC-2` [Major] — Unnecessary $2N$ DB Transaction Amplification in Schema-Scoped Web SSE
- **Affected Scope:** Risks & Limits (L79), Global Constraints (L54), Task 4 (L298–303).
- **False Compromise:** Re-running `discover_surface()` on every 50 ms delta tick per Web SSE subscriber doubles DB load ($2N$ txs) when `handle_web_events` already discovers upfront and `execute_query()` enforces `FORCE RLS`.
- **Proposed Resolution:** Resolve `default_list_query(&schema)` once at SSE connection establishment and run only `execute_query()` on matching deltas (re-discovering only if `execute_query()` returns `404`), cutting DB txs from $2N$ to $N$.

### `S5-IC-3` [Nit] — Unbounded `spawn_blocking` Fan-In for Viewer-Accessible `Forma` Compilation
- **Affected Scope:** Global Constraints (L52), Risks & Limits (L80), Task 1 (L140).
- **False Compromise:** Deferring any concurrency cap on `spawn_blocking` for viewer-accessible preview leaves Tokio's blocking pool unbounded under bursts.
- **Proposed Resolution:** Guard `spawn_blocking` with a lightweight process-local `tokio::sync::Semaphore` using `try_acquire_owned()`, returning `503`/`429` when saturated.
