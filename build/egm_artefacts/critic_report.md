# Stage 7 — Feature Section Critic Report (Re-Audit Pass 3)

Target: `/Users/s-a-c/Projects/s-a-c/PGaAF/main/docs/superpowers/plans/2026-12-15-wave5-interactive-surfaces-and-atelier-loop.md` (FeatureRange: lines 1–93)
Standard: `feature-spec-standard.md`

---

## Design Critic (`egm-design`)

**Verdict:** 0 Blockers, 4 Majors, 1 Nit.

- **`S7-DES-01` [Major] (L29, L52, L80):** `POST /web/apps/atelier/preview` defers concurrency bounding and rate-limiting on Tokio's blocking pool (default 512 threads) for authenticated `atelier_viewer`/`atelier_author` principals. Recommend a bounded `Semaphore` or explicit per-instance concurrency ceiling/timeout in `Risks & Limits`.
- **`S7-DES-02` [Major] (L23, L31, L55–59, L75–82):** `Non-Goals` and `Risks & Limits` do not explicitly state that `dba-ops migrate apply-atelier` only supports **greenfield initial schema creation** and **exact-SHA idempotent re-apply** (`crates/forma` emits `CREATE DOMAIN`/`CREATE TABLE` without `IF NOT EXISTS`; deploying a `v2` revision to an already-deployed schema fails mid-transaction until `M8.1` expand/contract migrations).
- **`S7-DES-03` [Major] (L31, L52, L75–82):** Lines 1–93 never require `#atelier-preview-form` and `#atelier-preview-result` to be rendered **outside** `#app-region`. Placing them inside `#app-region` would let concurrent `event: app` SSE `innerHTML` swaps overwrite an author's unsaved TOML draft mid-edit (matching `0513` §6).
- **`S7-DES-04` [Major] (L31, L52, L86):** Lines 1–93 do not constrain `INLINE_JS` to branch on `r.ok` and write non-2xx `application/problem+json` preview responses via `textContent` (never `innerHTML`) to avoid raw JSON rendering and XSS sinks.
- **`S7-DES-05` [Nit] (L49, L84–90):** Clarify that invoking a discovered command on an uncompiled `A5` schema surfaces the gateway `404` without panicking or tearing down the session (and note idle SSE connections on uncompiled schemas as an accepted `A4`/`A5` trade-off).

---

## Structural Critic (`egm-structural`)

**Verdict:** PASS — 0 Blockers, 0 Majors, 2 Nits. All mandatory sections, heading hierarchy, GFM tables, lists, and relative/anchor links verified compliant.

- **`S7-STR-1` [Nit] (L5, L20–25):** `**Goal:**` (preamble metadata) and `## Non-Goals` (H2) sit on different structural tiers separated by `## Problem Statement`.
- **`S7-STR-2` [Nit] (L79):** Replace inline LaTeX `$2N$` with `` `2N` `` or `2N` for plain-Markdown consistency.

---

## Style Critic (`egm-style`)

**Verdict:** 0 Blockers, 1 Major, 5 Nits.

- **`S7-STY-1` [Major] (L81):** Uncalibrated past-tense `"verified at 60x20"` in a pre-implementation plan + redundant `"elision ... elide"`. Change to `"to be verified at 60x20 in Task 2"` and `"cell-level text elision so long values truncate instead of overflowing adjacent cells"`.
- **`S7-STY-2` [Nit] (L35):** Relocate passive Wave 2 `TuiClient`/`DesktopClient` wrapper duplication caveat to `## Non-Goals`.
- **`S7-STY-3` [Nit] (L79–80):** State Wave 5 concurrency/subscriber boundaries plainly without undefined future triggers; replace `$2N$` with `` `2N` ``.
- **`S7-STY-4` [Nit] (L25, L29):** Split dense 42–47-word sentences in L29; replace `"API churn"`/`"churning"` with `"API changes"`/`"changing"`.
- **`S7-STY-5` [Nit] (L70):** Replace subjective `"clutters the UI for viewer roles"` with `"exposes unused mutation inputs to viewer roles"`.
- **`S7-STY-6` [Nit] (L5, L44):** Remove adjacent word repetition (`authoring`/`authoring` in L5, `Live`/`live` in L44).
