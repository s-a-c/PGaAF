# Stage 8 — Intermediate Zoom Out Report (Pass 3)

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (lines 1–426)
Standard: `zoom-out-standard.md` + cross-stage audit of Stages 5–7 (`zoom_out_report.md`, `comprehension_report.md`, `critic_report.md`).

**Verdict:** 0 Blockers, 4 Majors, 1 Nit.
The plan is well-scoped, stays at the right altitude, and directly addresses the root problem. The primary risk at this stage is over-engineering triggered by earlier stage suggestions (`S5-IC-1`, `S5-IC-2`, `S5-IC-3`, code-level `S7-DES-01`), plus reconciling `S5-ZO-01` and `S6-03`.

---

### Findings

#### `S8-01` [Major] — Reject `S5-IC-1` (`DiscoveryEnvelope::forma_preview_enabled`): Pollutes core `A5` wire schema without removing the underlying proxy
- **Affected Scope:** `Proposed Architecture` (L29), `Risks & Limits` (L82), `Task 1` (L140), `Task 4` (L315).
- **Cross-Stage Interaction:** Rejects `S5-IC-1`; interacts with `S6-02`.
- **Simplicity Rationale:** `DiscoveryEnvelope` is the schema-agnostic `A5` projection shared by `TUI`, `Desktop-Slint`, `CLI`, `MCP`, and `Web`. Adding an `Atelier`-specific boolean leaks a consumer-app capability bit into `crates/foundation` and `/v3/surface` without eliminating the `atelier.list_projects` proxy. Keep `DiscoveryEnvelope` schema-agnostic and resolve `S6-02` with a one-clause gloss explaining that `atelier`'s `FORMA_IR_SHA256` is pinned in `sql/kernel/04_atelier_app.sql`.

#### `S8-02` [Major] — Reject `S5-IC-3` and code-level `S7-DES-01` (`Semaphore` on `preview_forma_revision`): Premature optimization
- **Affected Scope:** `Global Constraints` (L52), `Risks & Limits` (L80), `Task 1` (L140).
- **Cross-Stage Interaction:** Rejects `S5-IC-3` and the semaphore half of `S7-DES-01`; aligns with `S7-STY-3`.
- **Simplicity Rationale:** `PgGatewayBackend` has no per-endpoint `Semaphore` on any other path, and `preview_forma_revision` is already RBAC-gated and capped at `256 KiB`. Resolve `S7-DES-01` and `S7-STY-3` strictly in prose in `Risks & Limits` (L80) by stating the current operational ceiling (`256 KiB` body cap on Tokio's default blocking pool).

#### `S8-03` [Major] — Reject `S5-IC-2` (caching `default_list_query` + `404` re-discovery in `WebSseState`): Premature optimization with stale `#state-strip` risk
- **Affected Scope:** `Risks & Limits` (L79), `Task 4` (L298–303).
- **Cross-Stage Interaction:** Rejects `S5-IC-2`; aligns with `S7-STR-2` and `S7-STY-3`.
- **Simplicity Rationale:** `render_state_strip` reads `envelope.schema_version` and `envelope.policy_epoch` from `&DiscoveryEnvelope`. Caching `DiscoveryEnvelope` inside `WebSseState` adds state-machine complexity and stale `#state-strip` risk for an inherited Wave 2 `2N` transaction cost with no proven bottleneck. Keep stateless per-tick `discover` + `execute_query` in Wave 5.

#### `S8-04` [Major] — Reconcile `S5-ZO-01` + `S6-03` on promoted `crates/foundation` helpers without inflating `CommandArgSpec` or silently shifting `web` tab order
- **Affected Scope:** `Task 1` (L111–114, L121, L135), `Task 2` (L170, L184), `Task 4` (L271, L294–316).
- **Cross-Stage Interaction:** Confirms `S5-ZO-01`; constrains `S6-03` and `S6-06`.
- **Simplicity Rationale:** Adopt `S5-ZO-01` (make `pgaaf_foundation::coerce_sql_arg_value` a superset of `web::coerce_form_value` and delete `web` duplicates), with two guardrails: (1) do not add `has_default: bool` to `CommandArgSpec` — clarify in Task 2 that pressing `Enter` on empty input omits *that* key from the JSON payload map; (2) explicitly note the intentional `"desk"`-first ordering shift when Task 4 replaces `web`'s alphabetical `discovered_schemas`.

#### `S8-05` [Nit] — Confirm zero-over-engineering Stage 6/7 fixes to adopt (`S7-DES-02`, `S7-DES-03`, `S7-DES-04`) and scope `S6-04` (`ste-lint.py`)
- **Affected Scope:** `Non-Goals` (L20–25), `Risks & Limits` (L75–82), `Task 4` (L313, L315), `Task 6` (L419–420).
- **Cross-Stage Interaction:** Confirms `S7-DES-02`, `S7-DES-03`, `S7-DES-04` and scopes `S6-04`.
- **Simplicity Rationale:** Adopt `S7-DES-03` (`#atelier-preview-form` outside `#app-region`), `S7-DES-04` (`!r.ok` uses `textContent`, never `innerHTML`), and `S7-DES-02` (greenfield + exact-SHA ceiling until `M8.1`). Keep `ste-lint.py` in Task 6 (`G8`) with a note that it is a workstation-local prose-lint gate skipped when absent in bare CI.
