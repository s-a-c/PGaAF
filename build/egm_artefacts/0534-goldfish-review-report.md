# Goldfish Annotated Review Report

**Status:** resolved (8 accepted `PROPOSE FIX`, 3 resolved `ESCALATE` via `grill-with-ui` `q1=A, q2=A, q3=A, q4=A`, 0 contested, 0 declined)
**Target:** `docs/05-architecture/0534-graphify-modularity-redesign-decisions.md` (`full file`)

## Prioritized Findings & AI Suggestions

### [Issue 1] [`egm-codebase-details`, `egm-design`, `egm-zoom-out`, `egm-implementation-readiness`] - Severity: Blocker
*   **Affected Scope:** [Lines 45-47](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L45-L47) (Q5) and [Lines 77-82](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L77-L82) (Verified Facts)
*   **Discrepancy Description:** `foundation::gateway_client` already defines `pub const DEFAULT_SSE_CONTRACT_ID: &str = "all"` (`crates/foundation/src/gateway_client.rs:6`), re-exported at root (`crates/foundation/src/lib.rs:9-12`) alongside `pub use sse::*;`. Adding `DEFAULT_EVENTS_CONTRACT` duplicates `"all"`. Also, `EventNotification::sse_event_id()` (`crates/foundation/src/sse.rs:44-48`) already formats `<tli>:<lsn>:<outbox_seq>`, and `batch_max_event_id()` orders by `outbox_seq` alone. `crates/surfaces/http/src/router.rs:423` hardcodes `Duration::from_millis(50)` instead of `COALESCE_WINDOW`.
*   **Rationale:** Duplicate public constants and duplicate formatting invite silent drift and timeline-crossing cursor bugs.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Every cited symbol exists in the repo and was verified directly by four reviewers.
*   ***Proposed Edit:***
    *   Location: Q5 and Verified Facts
    *   Change: Reuse `DEFAULT_SSE_CONTRACT_ID` (drop `DEFAULT_EVENTS_CONTRACT`), delegate `batch_max_event_id()` to `ev.sse_event_id()` ordered by `(timeline_id, lsn, outbox_seq)`, and replace `http/src/router.rs:423` literal `50ms` with `COALESCE_WINDOW`.

### [Issue 2] [`egm-design`, `egm-codebase-details`, `egm-implementation-readiness`] - Severity: Blocker
*   **Affected Scope:** [Lines 47-55](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L47-L55) (Q5) and [Line 86](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L86) (Risks)
*   **Discrepancy Description:** `crates/surfaces/web/src/router.rs:791-825` computes unchecked `auth_epoch + 1` in `poll_pending_eviction()` and `next_matching_eviction()`, risking debug panic or release wraparound at `i64::MAX`. `a2ui`, `http`, and `foundation::sse` all use `saturating_add(1)`. The ADR omits `next_matching_eviction()`.
*   **Rationale:** Extracting only `poll_pending_eviction()` leaves `next_matching_eviction()` duplicated with inconsistent overflow semantics.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Overflow inconsistency is verified directly in source; exact module/unification placement is escalated in Issue 6.
*   ***Proposed Edit:***
    *   Location: Q5 and Risks
    *   Change: Require `saturating_add(1)` across all eviction math and add an `i64::MAX` unit test for wildcard and `Lagged` branches.

### [Issue 3] [`egm-structural`, `egm-comprehension`, `egm-implementation-readiness`, `egm-codebase-details`] - Severity: Blocker
*   **Affected Scope:** [Line 16](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L16) (Summary) and [Line 60](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L60) (Q6)
*   **Discrepancy Description:** `0534` names the extracted `PartitionRollover` file `exec.rs`. `GATES.md` (`OWNS`, `G1`) and Linear `S-1099` name `crates/bin/dba-ops/src/partition_exec.rs`, matching `partition_tests.rs` (`partition.rs:1300-1302`). Using `exec.rs` silently skips G1's `partition*.rs` filter. The ADR omits `#[path = "partition_exec.rs"]` wiring and `pub(super)` visibility for `err_connect_failed` and `err_query_failed`, and states `~620`/`~680` lines instead of `581`/`721`.
*   **Rationale:** Filename drift breaks both repo prefix conventions and automated acceptance checks.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** All four reviewers independently flagged this exact mismatch.
*   ***Proposed Edit:***
    *   Location: Summary, Q6, and Verified Facts
    *   Change: Rename `exec.rs` to `crates/bin/dba-ops/src/partition_exec.rs`, declare `#[path = "partition_exec.rs"] mod partition_exec` plus `pub use partition_exec::PartitionRollover`, mark `err_connect_failed` and `err_query_failed` `pub(super)`, and fix line counts (`581` / `721`).

### [Issue 4] [`egm-structural`, `egm-implementation-readiness`, `egm-codebase-details`] - Severity: Blocker
*   **Affected Scope:** [Line 59](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L59) (Q4)
*   **Discrepancy Description:** `0534` Q4 lists files under `crates/surfaces/web/src/tests/` without `tests/mod.rs` (required by `lib.rs:22`), does not warn that `use super::*` breaks when tests move into submodules, and assigns no destination for inline `#[cfg(test)] mod router_tests` (`router.rs:1203-1281`).
*   **Rationale:** An implementer cannot split `web/src/router.rs` or `web/src/tests.rs` without guessing visibility and test relocation rules.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Verified directly against `crates/surfaces/web/src/lib.rs:21-22`, `router.rs:1203-1281`, and `tests.rs:1`.
*   ***Proposed Edit:***
    *   Location: Q4
    *   Change: Specify `tests/mod.rs`, rewrite child imports to `use crate::*` and `use super::common::*`, and place `router_tests` in `router/commands.rs` and `router/sse.rs` (keeping helpers private).

### [Issue 5] [`egm-design`] - Severity: Blocker
*   **Affected Scope:** [Lines 31-43](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L31-L43) (Q1) and [Line 86](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L86) (Risks)
*   **Discrepancy Description:** `a2ui/src/router.rs:480-496` drops `evict_watch` before awaiting `backend.execute_query` in `render_a2ui_delta_event` (`451-462`), risking post-revocation delta frames. `a2ui/src/router.rs:433-443` omits the `schema_prefix` filter enforced by `web` and `http`. Every SSE stream also calls `subscribe_policy_evictions()` twice (`2 * N_connections` broadcast fan-out).
*   **Rationale:** Fixing live behavioral bugs inside a structural refactor expands scope and risk beyond ADR `0534`'s original pure-refactor mandate.
*   ***AI Suggestion:*** ESCALATE
*   ***Justification:*** Scope boundary between refactoring (`S-1097`) and bug fixes requires an owner decision (see UI `q3`).
*   ***Proposed Edit:***
    *   Location: Q3 resolution decision
    *   Change: Pending user decision in `grill-with-ui` (`q3`: separate Linear bug ticket under `S-1096`, fix inside `S-1097`, or defer).

### [Issue 6] [`egm-inventive-catalyst`, `egm-design`, `egm-zoom-out`] - Severity: Major
*   **Affected Scope:** [Lines 45-55](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L45-L55) (Q5)
*   **Discrepancy Description:** `crates/foundation/src/lib.rs:12` glob-re-exports `sse::*` into all eight surface crates. Adding helpers to `foundation::sse` widens the root API of five non-SSE surfaces. Meanwhile `coalesce_event_stream` (`crates/foundation/src/sse.rs:178-265`) duplicates wildcard and `Lagged` eviction handling in two `select!` loops.
*   **Rationale:** A single pure `match_eviction_epoch()` helper removes all duplicated eviction rules while an explicit non-globbed export keeps other surface crates clean.
*   ***AI Suggestion:*** ESCALATE
*   ***Justification:*** Changing public module export structure in `foundation` is a durable architectural trade-off requiring owner approval (see UI `q2`).
*   ***Proposed Edit:***
    *   Location: Q2 resolution decision
    *   Change: Pending user decision in `grill-with-ui` (`q2`).

### [Issue 7] [`egm-zoom-out`, `egm-inventive-catalyst`] - Severity: Major
*   **Affected Scope:** [Lines 59-60](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L59-L60) (Q4, Q6)
*   **Discrepancy Description:** Only `web/src/tests.rs` (`2,225` lines) breaches the `1,500`-line cap. `web/src/router.rs` (`1,202` prod lines) and `dba-ops/src/partition.rs` (`1,302` lines) remain below it. Five `web/tests/` files add fixture boilerplate compared with two cohesive files.
*   **Rationale:** Owner already selected splitting all three files in Round 1, so changing granularity requires revisiting Q4/Q6.
*   ***AI Suggestion:*** ESCALATE
*   ***Justification:*** Explicit trade-off between simplicity and modularity (see UI `q4`).
*   ***Proposed Edit:***
    *   Location: Q4 resolution decision
    *   Change: Pending user decision in `grill-with-ui` (`q4`).

### [Issue 8] [`egm-comprehension`, `egm-implementation-readiness`, `egm-structural`] - Severity: Major
*   **Affected Scope:** `GATES.md` (`Scope`, `OWNS`, `G2`, `G5`)
*   **Discrepancy Description:** `GATES.md` says public exports stay unchanged despite exporting shared SSE items from `foundation::sse`. `OWNS` omits `crates/foundation/src/lib.rs`. `G2` uses substring `includes()` instead of anchored `pub const`/`pub fn` checks, misses `http/src/router.rs` inline `50ms`, and checks `DEFAULT_EVENTS_CONTRACT`. `G5` lacks a concrete Graphify rebuild command and numeric baseline.
*   **Rationale:** Weak checks permit false passes and miss real violations.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** All check defects are mechanical and directly fixable in `GATES.md`.
*   ***Proposed Edit:***
    *   Location: `GATES.md` lines 3-28
    *   Change: Add `crates/foundation/src/lib.rs` to `OWNS`, clarify only `web` exports stay unchanged, harden `G2` with anchored regexes and `DEFAULT_SSE_CONTRACT_ID`, and add the Graphify rebuild command and `4,980`-node baseline to `G5`.

### [Issue 9] [`egm-structural`, `egm-comprehension`] - Severity: Major
*   **Affected Scope:** [Lines 1-97](../../docs/05-architecture/0534-graphify-modularity-redesign-decisions.md#L1-L97) (full document)
*   **Discrepancy Description:** `0534` uses `type: decision` instead of `type: architecture`, omits the `<details>` Table of Contents, numbered H2 headings, `## Navigation`, short `related:` IDs, and `[GLOSSARY.md](../../GLOSSARY.md)` link required in `0502`/`0532`. It mentions seven Graphify questions without listing all seven or naming the `4,980`-node local snapshot as the baseline.
*   **Rationale:** Architecture docs should share one navigable structure and stay self-contained for cold readers.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Matches `0532` and `0502` conventions directly.
*   ***Proposed Edit:***
    *   Location: Full `0534` document
    *   Change: Align frontmatter, TOC, numbered H2s, `## Navigation`, `[GLOSSARY.md](../../GLOSSARY.md)`, all 7 Graphify questions, and baseline snapshot attribution.

### [Issue 10] [`egm-structural`] - Severity: Major
*   **Affected Scope:** `docs/05-architecture/0501-contents.md:6`, `docs/05-architecture/0598-index.md:6`, and `0534` line 58
*   **Discrepancy Description:** `0501-contents.md` and `0598-index.md` still carry `timestamp: 2026-12-23` after indexing `0534` (`2026-12-25`). `0534` Q3 references `concepts_brief.md` instead of `0534-graphify-modularity-concepts-brief.md`.
*   **Rationale:** Stale timestamps and wrong filenames confuse traceability.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** Directly verified against file headers and `build/egm_artefacts/`.
*   ***Proposed Edit:***
    *   Location: `0501-contents.md:6`, `0598-index.md:6`, `0534` Q3
    *   Change: Update timestamps to `2026-12-25` and point Q3 to `build/egm_artefacts/0534-graphify-modularity-concepts-brief.md`.

### [Issue 11] [`egm-structural`] - Severity: Nit
*   **Affected Scope:** `GLOSSARY.md:21-23`
*   **Discrepancy Description:** `GLOSSARY.md` defines `Cohesion-Split Module` as "the repository line cap" without naming `1,500`, whereas `0534` and `0598-index.md` specify `1,500`.
*   **Rationale:** Keeps wording consistent across glossary, index, and ADR.
*   ***AI Suggestion:*** PROPOSE FIX
*   ***Justification:*** One-word alignment with zero downside.
*   ***Proposed Edit:***
    *   Location: `GLOSSARY.md:22`
    *   Change: Replace `the repository line cap` with `the 1,500-line cap`.
