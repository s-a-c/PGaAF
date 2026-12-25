# Graphify Modularity and Bridge Audit Redesign (0534)

* **Author:** s-a-c
* **Date:** 2026-12-25

## Overview

A Graphify audit of PGaAF `main` (`4,980` nodes, `13,729` edges, `208` communities) flagged three bridge types, 422 isolated symbols, and three low-cohesion communities. Code inspection separates intentional DAG Spine Types (`FormaIR`, `SurfaceError`, `CausalToken`) and AST Variant Leaves (`Json`, `Table`, `Pkce`) from real file bloat. The redesign in `docs/05-architecture/0534-graphify-modularity-redesign-decisions.md` splits three Rust files, extracts shared SSE helpers into `foundation::sse`, and leaves spine types intact. Seven parallel Goldfish reviewers audited that plan directly against the codebase (`egm-design`, `egm-codebase-details`, `egm-zoom-out`, `egm-comprehension`, `egm-implementation-readiness`, `egm-structural`, and `egm-inventive-catalyst`). This brief saves the deduplicated findings under a distinct filename so the existing `2026-12-20` `concepts_brief.md` stays intact.

## Analysis

### Blocker Findings

1. **Duplicate `"all"` constant and existing event ID helper.** `crates/foundation/src/gateway_client.rs:6` already defines `pub const DEFAULT_SSE_CONTRACT_ID: &str = "all"`. `crates/foundation/src/lib.rs:9-12` re-exports both `DEFAULT_SSE_CONTRACT_ID` and `sse::*` at the crate root. Adding `DEFAULT_EVENTS_CONTRACT` creates a second public constant for `"all"`. In addition, `EventNotification::sse_event_id()` (`crates/foundation/src/sse.rs:44-48`) already formats `<tli>:<lsn>:<outbox_seq>`. Reuse `DEFAULT_SSE_CONTRACT_ID`, delegate `batch_max_event_id()` to `sse_event_id()`, and sort by `(timeline_id, lsn, outbox_seq)` rather than `outbox_seq` alone.
2. **Unchecked `auth_epoch + 1` overflow and missing `next_matching_eviction()`.** `crates/surfaces/web/src/router.rs:791-825` computes unchecked `auth_epoch + 1` in both `poll_pending_eviction()` and `next_matching_eviction()`. That panics at `i64::MAX` in debug builds and wraps in release builds. `a2ui/src/router.rs:178-199`, `http/src/router.rs:297-318`, and `foundation/src/sse.rs` use `saturating_add(1)`. Standardize all eviction math on `saturating_add(1)` and decide whether `next_matching_eviction()` moves into `foundation::sse`.
3. **Filename conflict (`exec.rs` vs `partition_exec.rs`) and module wiring.** ADR `0534` names the extracted `PartitionRollover` file `exec.rs`. `GATES.md` (`OWNS`, `G1`) and Linear `S-1099` name `crates/bin/dba-ops/src/partition_exec.rs`, which matches `partition_tests.rs` (`partition.rs:1300-1302`). Using `exec.rs` bypasses the `partition*.rs` filter in `G1`. Also mark `err_connect_failed` and `err_query_failed` as `pub(super)`, and specify `#[path = "partition_exec.rs"] mod partition_exec` plus `pub use partition_exec::PartitionRollover`. Note that `PartitionRollover` spans lines `682-1262` (`581` lines), leaving `721` lines in `partition.rs`.
4. **Missing `tests/mod.rs`, `router_tests` target, and `use super::*` hazard.** ADR `0534` Q4 lists five files under `crates/surfaces/web/src/tests/` without `tests/mod.rs`, which `lib.rs:22` requires. Moving tests into submodules breaks `use super::*` because `super` shifts from `crate` to `crate::tests`. ADR `0534` also omits `#[cfg(test)] mod router_tests` (`router.rs:1203-1281`), which calls private `form_to_command_payload`, `poll_pending_eviction`, and `next_matching_eviction`.

### Major Findings

5. **Hidden SSE behavioral drift and `a2ui` revocation race.** `a2ui/src/router.rs:480-496` drops `evict_watch` before awaiting `backend.execute_query` in `render_a2ui_delta_event` (`451-462`), risking post-revocation deltas. `a2ui/src/router.rs:433-443` also omits the `schema_prefix` filter enforced by `web/src/router.rs:1126` and `http/src/router.rs:475`. `http/src/router.rs:423` hardcodes `Duration::from_millis(50)` instead of `COALESCE_WINDOW`, emits uncoalesced backfill rows (`384-419`), and uses a `15s` keep-alive.
6. **Internal duplication in `foundation::sse` and double broadcast fan-out.** `coalesce_event_stream` (`crates/foundation/src/sse.rs:178-265`) duplicates wildcard and `Lagged` eviction handling across two `select!` loops. Each SSE stream in `web`, `a2ui`, and `http` also calls `subscribe_policy_evictions()` twice (`evictions_rx` plus `evict_watch`), doubling broadcast fan-out to `2 * N_connections`.
7. **`GATES.md` scope and check gaps.** `GATES.md` claims unchanged public exports even though `foundation::sse` exports shared items through `lib.rs:12` (`pub use sse::*;`). `OWNS` omits `crates/foundation/src/lib.rs`. `G2` uses substring `includes()` instead of anchored `pub const` and `pub fn` checks, misses inline `Duration::from_millis(50)` in `http/src/router.rs`, and omits `DEFAULT_SSE_CONTRACT_ID`. `G5` lacks a concrete rebuild command and numeric baseline.
8. **Inventive contradiction resolution (TRIZ).**
   - *Extraction:* Place one pure eviction-classification helper behind an explicit non-globbed import path. Route `coalesce_event_stream`, `poll_pending_eviction()`, and `next_matching_eviction()` through it so other surface crates gain zero root exports.
   - *Segmentation:* Separate safety invariants (`MAX_SSE_BACKFILL_EVENTS`, `batch_max_event_id()`, eviction classifier) from surface defaults (`COALESCE_WINDOW`, `DEFAULT_SSE_CONTRACT_ID`).
   - *Prod-vs-Test Segmentation:* Consider splitting `web/src/tests.rs` into two cohesive files (HTTP vs SSE) instead of five small files, and consider keeping `router.rs` cohesive until it approaches `1,500` lines.
   - *Declarative Graph Triage:* Derive the allowed DAG Spine Type list from `archify.config.json` and exclude degree-1 `case_of` leaves during Graphify audits against one commit-tagged local SQL-enabled snapshot.

### Structural and Comprehension Notes

- ADR `0534` uses `type: decision`, skips the `<details>` Table of Contents, numbered H2 headings, and `## Navigation` footer used in `0502` and `0532`, and uses long paths in `related:`.
- `0501-contents.md` and `0598-index.md` still show `timestamp: 2026-12-23`.
- `GLOSSARY.md` omits `1,500` in `Cohesion-Split Module`.
- ADR `0534` mentions seven Graphify questions in `Why` without listing all seven or naming the `4,980`-node local snapshot as the audit baseline.

## Goals vs. Non-Goals

* **In-Scope Goals:**
  - Keep `crates/surfaces/web/src/tests.rs` and any split production files under the `1,500`-line cap.
  - Eliminate duplicate SSE eviction and cursor logic across `web`, `a2ui`, `http`, and `foundation::sse`.
  - Normalize eviction overflow behavior to `saturating_add(1)` with an `i64::MAX` unit test.
  - Align ADR `0534`, `GATES.md`, and Linear tickets `S-1096` to `S-1100` on exact filenames and checks.
* **Out-of-Scope Non-Goals:**
  - Splitting or wrapping DAG Spine Types (`FormaIR`, `SurfaceError`, `CausalToken`).
  - Documenting or removing AST Variant Leaves (`Json`, `Table`, `Pkce`).
  - Introducing a generic `SseStreamDriver` trait over heterogeneous surface framing.
  - Splitting `foundation/src/lib.rs`, `dba-ops/src/inspect.rs`, or `conformance/tests/*` in this wave.

## Alternatives Weighed

- **Add `DEFAULT_EVENTS_CONTRACT` beside `DEFAULT_SSE_CONTRACT_ID`:** Rejected after Goldfish review because both equal `"all"` and glob-re-export to the `pgaaf_foundation` root.
- **Name the `PartitionRollover` sibling `exec.rs`:** Rejected after Goldfish review because `dba-ops` uses flat domain prefixes (`partition_tests.rs`) and `GATES.md` G1 checks `partition*.rs`.
- **Keep unchecked `auth_epoch + 1` in `web`:** Rejected because `a2ui`, `http`, and `foundation::sse` already use `saturating_add(1)`.
- **Build a generic `SseStreamDriver` trait (Q5 Option C):** Rejected in grill because `web` HTML, `a2ui` envelopes, and `http` JSON framing differ.
- **Refactor `foundation/src/lib.rs` and `dba-ops/src/inspect.rs` now (Q1 Option C):** Rejected in grill because their production code sits at `941` and `1,007` lines.

## Key Decisions & Staging for Next Steps

Before executing `S-1097` through `S-1100`, resolve these four items with the user:

1. **Lock `partition_exec.rs` and `router_tests`:** Update ADR `0534` to name `partition_exec.rs` (matching `GATES.md` and `S-1099`), add `tests/mod.rs`, and assign `router_tests` to `router/commands.rs` and `router/sse.rs`.
2. **Tighten the `foundation::sse` extraction:** Reuse `DEFAULT_SSE_CONTRACT_ID`, delegate `batch_max_event_id()` to `sse_event_id()` with timeline-aware ordering, move `next_matching_eviction()`, and unify `coalesce_event_stream` on one `saturating_add(1)` classifier.
3. **Decide on `a2ui` live bugs during T1:** Decide whether to fix `a2ui`'s dropped `evict_watch` race and missing `schema_prefix` filter inside `S-1097` or in a separate bug ticket.
4. **Decide on split granularity (YAGNI check):** Keep the locked 4-file `router/` plus 5-file `tests/` layout, or trim to `router_sse.rs` and a 2-file `tests/` split before writing Rust code.
