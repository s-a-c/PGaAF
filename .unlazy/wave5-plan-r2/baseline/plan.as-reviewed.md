---
description: "Task-by-task implementation plan for Wave 5 interactive multi-app surfaces and the live Atelier authoring-to-deployment loop (M7, S-1026)."
provenance: agent
related: [docs/0502, docs/0513, docs/0523]
status: draft
tags: [plan, wave5, tui, desktop-slint, web, sse, atelier, dba-ops]
timestamp: 2026-12-15
title: "Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring Implementation Plan"
type: plan
---

# Wave 5 Interactive Multi-App Surfaces and Live Atelier Authoring Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Complete the interactive multi-app UX and live `Atelier` (schema and revision authoring app) deployment loop across `TUI`, `Desktop-Slint`, `Web`, `Gateway`, and `dba-ops`, preserving Axioms `A1`–`A8` and `B3ZL` (first-party consumer app) vocabulary isolation.

**Tech Stack:** Rust 2024 Cargo workspace with 18 headless `default-members` plus the GUI crate `pgaaf-surface-desktop-slint`, which `default-members` excludes. The stack also uses PostgreSQL 19, `axum` 0.8 + `maud` 0.27, `ratatui` + `crossterm`, and `slint` `~1.14.1` (`i-slint-backend-testing`). `pgaaf-forma` is `Forma`, a declarative TOML-to-SQL compiler. `pgaaf-strata` provides PostgreSQL 19 transport and pooled-connectivity helpers that use `tokio-postgres-rustls`. The `FORCE RLS` kernel lives in `sql/kernel`.

**Spec & References:** Wave 5 follows [0523 Wave 5 Design Decisions](../../05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md) and the [S-1038 Wave 5 Spec](https://linear.app/s-a-c/issue/S-1038/spec-wave-5-interactive-multi-app-surfaces-and-live-atelier-authoring). Supporting references: [0502 Axiom Core (`A1`–`A8`)](../../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md), [0513 Wave 2 Web and TUI](../../05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md), the [Coding Standards](../../../CODING_STANDARDS.md), the [Glossary](../../../GLOSSARY.md), and the [Wave 5 Gates (`G1`–`G8`)](../../../.unlazy/wave5-interactive-atelier/GATES.md).

> **Terms**
> - *Leaf Surface Crate*: a zero-DB-driver surface crate under `crates/surfaces/*` that depends only on `pgaaf-foundation` (`A7`). *Consumer app*: a first-party schema compiled as a `DomainModule` (`desk`, `atelier`, `b3zl`).
> - `SurfaceBackend`: the `#[async_trait]` in `pgaaf-foundation` that every surface calls. `Web` holds `PgGatewayBackend` in-process. TUI and Desktop go through their `TuiClient`/`DesktopClient` HTTP wrappers (the "raw" methods).
> - `DiscoveryEnvelope` (`A5`): the versioned result of `discover_surface()` listing only contracts the caller's `FORCE RLS` roles can see. Each of `operations[]` carries `contract_id`, `schema`, `primitive` (`command` or `query`), and `args`.
> - Digests: `forma_ir_sha256` == `FormaPackage.manifest.package_sha256`, computed by `FormaPackage::compile_ir` over the canonical IR plus `COMPILER_VERSION` and never declared in TOML. `expected_sha256` on a preview request is the author's optional expectation (empty skips the comparison).
> - Causal token: the `(TLI, LSN)` watermark (`GLOSSARY.md`). `RawQueryResult.observed_token` carries it. `X-Pg-After-Token` is its wire header.
> - Apply Gate 1 asserts `count(runtime.contract_metadata) == count(runtime.v_contract_realization)` (zero orphan contracts). Apply Gate 2 asserts `plpgsql_check_function` reports zero errors for `plpgsql` functions in `runtime` and the target schema.
> - `Atelier` model: a project (with `target_schema`) owns revisions (TOML plus digest) and release windows (`active_during`, `channel`). Roles: `desk_viewer`/`desk_operator`, `atelier_viewer`/`atelier_author`, `b3zl_viewer`/`b3zl_operator`.
> - `docs/03-research/0304-v2-adr-survival-and-elimination-matrix.md` records the ADRs: `ADR-022` side-by-side `Atelier` self-upgrade, `ADR-032` machine-readable compatibility reports, `ADR-033` independent migration and rollback compatibility, `ADR-044` no `Forma` runtime service in `Strata` deployments.
> - Axiom Core (`A1`–`A8`, `0502`):
>   - `A1`: PG 19 relational authority.
>   - `A2`: non-superuser fail-closed `FORCE RLS` + `SYSTEM_USER` separation.
>   - `A3`: append-only fact ledgers + `NOT NULL` domains.
>   - `A4`: pure Rust `Decide` + atomic commit + outbox.
>   - `A5`: live `pg_catalog` meta-circular `discover_surface()`.
>   - `A6`: monotonic `(TLI, LSN)` causal reads.
>   - `A7`: one-way state ownership, enforced as exact crate edges. Every `crates/surfaces/*` crate depends directly only on `pgaaf-foundation`, which depends directly only on `pgaaf-core-axioms`.
>   - `A8`: single-toolchain Rust + PG 19 headless partition.

## Problem Statement

Wave 4 delivered first-party `Atelier` and `B3ZL` schemas on the gateway, but four interactive and operational gaps remain:

- **Hardcoded `desk` (`LedgerDesk`, default work-item app) surfaces:** `TUI` and `Desktop-Slint` bind `run_interactive`, `run_smoke`, and the desktop refresh loop to `desk`. Non-`desk` apps get no schema switching and no capability-gated command invocation, although `GenericAppView` and the raw client helpers already exist.
- **Unscoped Web SSE:** `GET /web/events` updates only `#board-region` and `#state-strip` for `desk`, leaving `/web/apps/{schema}` pages without live SSE refreshes.
- **No in-browser `Atelier` validation:** Authors cannot preview or 3VL-lint TOML revisions in Web before they commit them via `atelier.register_revision`. (`3VL`: SQL three-valued logic. `Forma` rejects constructs that can yield `NULL`, such as `OUTER JOIN` and `CASE` without `ELSE`.)
- **No live `Atelier` deployment pull:** `pgaaf-bin-dba-ops` applies only local package directories and cannot pull a verified `Atelier` revision or active release window directly from PostgreSQL 19.

## Non-Goals

- **No runtime-loaded `Decide` (pure Rust command validator) bypassing `A4`:** Gateway command and query execution stays bound to compiled `DomainModule`s (`desk`, `atelier`, `b3zl`).
- **No `M8` (`S-1027`, Wave 6 deep `B3ZL` expansion) or `M8.1` ([`S-1037`](https://linear.app/s-a-c/issue/S-1037/wayfinder-map-m81-atelier-self-upgrade-and-compatibility-reports-adr), `Atelier` self-upgrade) scope:** Derived `Atelier` SQL AST views, side-by-side self-upgrade (`ADR-022`), and compatibility/rollback reports (`ADR-032`/`033`) stay deferred. Specifically, `dba-ops migrate apply-atelier` supports **greenfield schema creation** and **exact-SHA idempotent re-apply** only. In-place v2 upgrades of already-deployed consumer schemas require expand/contract migrations deferred to `M8.1`.
- **No Wave 2 `TuiClient`/`DesktopClient` HTTP/SSE wrapper deduplication:** Keep the existing `TuiClient`/`DesktopClient` HTTP and `SseLineParser` wrappers separate in Wave 5. They live in different crates with disjoint ticket ownership. Merging them is a follow-up, like the sibling arg parsers below.
- **No JS build toolchain or DB drivers in Leaf Surface Crates:** Zero `package.json`, npm/Bun, or PostgreSQL drivers in `crates/surfaces/*`.
- **No new `crates/forma` APIs:** `FormaIR::load_from_toml_strings` and `FormaPackage::compile_ir` already exist. Wave 5 adds zero new public APIs to `crates/forma`. Task 5 only tightens the existing linter and IR validation (no signature or digest change).
- **No Wave 5 deduplication of sibling arg parsers:** `crates/surfaces/{cli,mcp,http}` keep their own `DiscoveredOperation::args` parsers and coercers (`cli::operation_arg_specs`, `cli::coerce_arg_value`, `mcp::operation_to_mcp_tool`, `http::openapi::parse_pg_args_to_json_schema`). They sit outside every Wave 5 ticket's owned paths. Delegating them to the `pgaaf-foundation` helpers is a follow-up ticket.

## Proposed Architecture

`crates/foundation` exposes a typed **Forma Preview Seam** (`SurfaceBackend::preview_forma_revision`, with a default `404` trait impl) plus five pure, transport-agnostic discovery and projection helpers shared by `TUI`, `Desktop-Slint`, and `Web`. `A7` requires every Leaf Surface Crate to depend directly only on `pgaaf-foundation`, so the seam lives in `crates/foundation`. `PgGatewayBackend` implements `preview_forma_revision` by enforcing `Atelier` RBAC through `atelier.list_projects`: it calls `verify_contract_roles` as a read-only `FORCE RLS` capability proxy for `atelier_viewer`/`atelier_author`, which avoids modifying `atelier`'s `FORMA_IR_SHA256` (pinned in `sql/kernel/04_atelier_app.sql`). It then commits the read-only transaction, explicitly drops the pooled DB client, and runs in-memory `pgaaf-forma` verification inside `tokio::task::spawn_blocking`.

`TUI` and `Desktop-Slint` add capability-gated **Schema Switcher** controls that default non-`desk` schemas to read-only live SSE views and reveal mutation controls only when `DiscoveryEnvelope` authorizes commands. `Web` parameterizes `GET /web/events?schema=<schema>` within the `2,048`-byte `INLINE_JS` budget and adds CSRF-protected `POST /web/apps/atelier/preview`, rendering `#atelier-preview-form` and `#atelier-preview-result` as siblings **outside** `#app-region` so `event: app` SSE swaps never overwrite unsaved TOML drafts. `dba-ops` adds dual-DSN `migrate apply-atelier` with in-memory compilation (`ADR-044`: no `Forma` runtime daemon in `crates/strata`), separating `A2` `SYSTEM_USER` `FORCE RLS` reads from the `--dsn` login role's DDL applies (generated units `SET LOCAL ROLE pgaaf_migration_owner` themselves). Because `apply-atelier` is the first path that executes DDL an operator did not author, Task 5 also hardens `crates/forma` against author-controlled SQL breakouts.

### File Structure

Disjoint file ownership for parallel subagent execution (the operator's `/swarm` command or `superpowers` subagents). Tasks 2, 3, and 4 consume Task 1's shared foundation helpers. They run in parallel once Task 1 lands:

| Task / Ticket | Depends On | Owned Paths | Responsibility |
| --- | --- | --- | --- |
| Task 1 ([`S-1031`](https://linear.app/s-a-c/issue/S-1031/add-forma-preview-seam-in-foundation-and-gateway-with-atelier-rbac)) | None | `crates/foundation/src/lib.rs`, `crates/bin/gateway/src/{registry.rs,backend.rs}` | **Forma Preview Seam** DTOs/trait, shared pure surface helpers, and `PgGatewayBackend` `Atelier` RBAC + `spawn_blocking` preview |
| Task 2 ([`S-1032`](https://linear.app/s-a-c/issue/S-1032/wire-capability-gated-tui-schema-switcher-and-smoke-mode)) | Task 1 | `crates/surfaces/tui/src/{ui.rs,client.rs,lib.rs}`, `crates/bin/cli/src/main.rs` | Capability-gated TUI **Schema Switcher**, `[c]` prompt, schema-filtered SSE, `--schema` CLI & smoke |
| Task 3 ([`S-1033`](https://linear.app/s-a-c/issue/S-1033/add-capability-gated-desktop-slint-schema-switcher-in-a8-gui-lane)) | Task 1 | `crates/surfaces/desktop-slint/ui/app.slint`, `crates/surfaces/desktop-slint/src/{lib.rs,client.rs,bin/pgaaf-desktop.rs}` | Capability-gated Desktop-Slint **Schema Switcher**, `GenericRowView`, raw client calls, `A8` GUI tests |
| Task 4 ([`S-1034`](https://linear.app/s-a-c/issue/S-1034/add-schema-scoped-web-sse-refresh-and-in-browser-atelier-toml-preview)) | Task 1 | `crates/surfaces/web/src/{router.rs,views.rs,lib.rs}` | Schema-scoped `GET /web/events?schema=`, `*_toml` `<textarea>`, `POST /web/apps/atelier/preview`, `2,048`-byte JS cap |
| Task 5 ([`S-1035`](https://linear.app/s-a-c/issue/S-1035/add-dba-ops-migrate-apply-atelier-dual-dsn-deployment-pull)) | None | `crates/bin/dba-ops/Cargo.toml`, `crates/bin/dba-ops/src/main.rs`, `crates/forma/src/{linter.rs,package.rs,ir.rs}`, `Cargo.lock` | Dual-DSN `migrate apply-atelier`, shared idempotent transactional apply helper, guardrails & SHA-256 fail-closed check, Forma author-SQL hardening |
| Task 6 ([`S-1036`](https://linear.app/s-a-c/issue/S-1036/add-wave-5-live-pg-19-tier-1-conformance-and-cross-surface-verification)) | Tasks 1–5 | `crates/conformance/tests/wave5_interactive_atelier.rs`, `.github/workflows/ci.yml` | PG 19 Tier 1 (live-database integration) conformance (`G6`), workspace gate verification (`G7`–`G8`), and CI wiring for the Wave 5 suite |

Gate ownership: `G1` ← Task 1 · `G2` ← Task 2 · `G3` ← Task 3 · `G4` ← Task 4 · `G5` ← Task 5 · `G6` ← Task 6 Steps 1–2 · `G7`–`G8` ← Task 6 Step 3.

## Global Constraints

- **Axiom Core (`A1`–`A8`, `0502`):** see the axiom list under *Terms* above. Every task preserves all eight.
- **Uncompiled `A5` schema handling:** Freshly `apply-atelier`-deployed schemas appear in `discover_surface()` (`A5`).
  - In `TUI`, `Desktop-Slint`, or `Web`, selecting a discovered schema that lacks a compiled `DomainModule` (`A4`) must display an inline status/error message. That selection must not panic or enter an SSE refresh loop.
  - Invoking a discovered command on that schema must likewise surface the gateway `404` without panicking or tearing down the session. Maintaining an idle SSE stream on an uncompiled schema is an accepted `A4`/`A5` trade-off.
  - A freshly deployed package is invisible to `web`, `tui`, and `desktop-slint` unless its TOML lists them in `surface_visibility`. The default is `cli`, `http`, `mcp` (`crates/forma/src/ir.rs:246-248`).
- **Axiom `A7` exact edges (`static_dag_and_purity.rs`):** Every `crates/surfaces/*` crate must depend directly only on `pgaaf-foundation`, and `pgaaf-foundation` must depend directly only on `pgaaf-core-axioms`. Zero PG drivers (`tokio-postgres`, `deadpool-postgres`, `postgres`, `sqlx`, `diesel`, `libpq-sys`, `pq-sys`) in `crates/core-axioms`, `crates/surfaces/*`, `crates/foundation`, `crates/forma`, `crates/bin/cli`, or `crates/decisions/*`.
- **Axiom `A8` headless partition (`0502`, `0513`):** `pgaaf-surface-desktop-slint` stays excluded from root `Cargo.toml` `default-members`. Zero JS toolchain artifacts (`package.json`, `pnpm-lock.yaml`, `bun.lock`, `node_modules`) under `crates/surfaces/web`.
- **Web inline JS budget & preview bounds (`0513` §2.2):**
  - `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES` (`2,048` bytes), with zero-JS HTML `<form method="post">` fallback on all mutations and `Atelier` preview.
  - Render `#atelier-preview-form` and `#atelier-preview-result` outside `#app-region`. (`0513` §6 names `#board-region` and the create `<dialog>`. `#app-region` is a Wave 4 element.) Branch on `r.ok` in `INLINE_JS`. Write non-`2xx` preview responses via `textContent` (never `innerHTML`).
  - Cap `POST /web/apps/atelier/preview` request bodies at `256 KiB` and run in-memory `pgaaf-forma` compilation inside `tokio::task::spawn_blocking` after dropping the pooled DB client.
- **Zero `B3ZL` vocabulary leakage (`wave4_b3zl_vocabulary_isolation_from_core`):** Never place `b3zl`, `bead`, `beads`, `lattice_link`, or `warp_window` in `GLOSSARY.md` or any `.rs` file under `crates/{core-axioms,forma,strata,foundation,surfaces}`. Use neutral schema names (`catalog`, `inventory`) in surface tests (`forma/b3zl` fixtures remain permitted in `gateway`, `dba-ops`, and `conformance`).
- **Stream RBAC (`CODING_STANDARDS.md` §1):** Keep per-subscriber filtering by `(tenant_id, app_instance_id)` and `FORCE RLS`-visible contracts in `PgGatewayBackend::spawn_scoped_event_receiver`. The stream accepts events only at `event.policy_epoch == auth.policy_epoch`, the monotonically incremented RBAC revocation generation. A higher epoch closes the stream immediately (`crates/bin/gateway/src/backend.rs:298`, `crates/foundation/src/lib.rs:469-471`).
- **Draft preservation across live refreshes:**
  - TUI: while `command_prompt.is_some()`, a delta updates `causal_token` and `sse_status` only and skips the view rebuild. After any rebuild, the rebuilt view carries over an open `command_prompt` (Task 2).
  - Desktop: while `show_command_bar` is true, the refresh helper never syncs `command-payload-json`, `selected-command`, or `discovered-commands` (Task 3).
  - Web: `#atelier-preview-form` and `#atelier-preview-result` sit outside `#app-region` (Task 4).
- **`dba-ops` isolation (`A2`, `ADR-044`: no `Forma` runtime daemon in `crates/strata`):**
  - Delegate TLS enforcement on both `--dsn` and `--atelier-dsn` to `pgaaf_strata::connect_checked` (`sslmode=verify-full` for non-loopback, permitting loopback Tier 1 tests).
  - Assert `NOT rolsuper AND NOT rolbypassrls` on `pg_catalog.pg_roles WHERE rolname = current_user` and reject `pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')` on `--atelier-dsn` before reading `Atelier` revisions under `SYSTEM_USER` `FORCE RLS` (error string: `--atelier-dsn must be a non-superuser, non-bypassrls role that is not a member of pgaaf_migration_owner`).
  - Reject reserved target schemas (`runtime`, `atelier`, `desk`, `public`, `migration_staging`, `information_schema`, `pg_*`) and invalid SQL identifiers (`is_safe_ident`), and assert `atelier.get_project($1).target_schema == pkg.manifest.schema` before opening the migration transaction.
  - Refuse an occupied `target_schema` — any `runtime.schema_migrations` row for it with a different `package_sha256` — before opening the migration transaction. This probe, not the reserved list, covers `b3zl` and the other compiled `DomainModule` schemas, which keeps exact-SHA re-apply possible.
  - Apply DDL only via `--dsn`: a login role that is superuser or a member of both `pgaaf_migration_owner` and `pgaaf_kernel_exec`. Generated units `SET LOCAL ROLE` themselves, and `pgaaf_migration_owner` is `NOLOGIN` (`sql/kernel/01_roles_and_extensions.sql:18`). Add no background runtime daemon in `crates/strata`.
  - Operator prerequisite: the `--atelier-dsn` session's `SYSTEM_USER` value must already be bound in `runtime.principal_bindings.system_user_dn` to the deploying `(tenant_id, app_instance_id, principal_id)`. Without that binding, every Atelier read returns zero rows under `FORCE RLS`.
- **Author-controlled SQL hardening (`A2`):** `apply-atelier` is the first path that executes DDL an operator did not author. `atelier_author` can register and publish, and SHA-256 proves integrity, not approval. `crates/forma` must reject every raw-field breakout before compile:
  - Each `query.sql_body` parses to exactly one `Statement::Query`.
  - Every linted expression (`check`, `generated_virtual`, `set_columns`, `default`) parses to exactly one statement.
  - Every `pg_type` matches `^[a-z_][a-z0-9_]*(\s+[a-z_][a-z0-9_]*)*\s*(\(\s*\d+(\s*,\s*\d+)?\s*\))?(\s*\[\])?$`.
- **Code hygiene & CI gates:** `#![forbid(unsafe_code)]`, `cargo clippy --all-targets -- -D warnings`, and `cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check`. The `pgaaf-surface-desktop-slint` crate root is `#![deny(unsafe_code)]` around Slint's isolated `#[allow(unsafe_code)]` macro module (`crates/surfaces/desktop-slint/src/lib.rs:5`). Wave 5 adds no `unsafe` code.
- **Git write gate:** Do not run `git add`, `git commit`, or `git push` without explicit operator authorization.

## Alternatives Considered

Summary of chosen and rejected options from [0523 §4](../../05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md#4-locked-decisions), plus the plan-level choices:

| Seam | Chosen | Rejected Alternatives & Why |
| --- | --- | --- |
| TUI (`q1`) | Capability-gated `A+B` (read-only default + conditional `[c]` command prompt) | Always-visible `[c]` exposes unused mutation controls to viewers. Read-only mode leaves the authoring loop incomplete. Replacing `LedgerDesk` breaks Wave 2 tests. |
| Desktop-Slint (`q2`) | Additive `LedgerDeskWindow` (`A+B`: read-only default + collapsible command bar) | Always-visible command bar exposes unused mutation inputs to viewer roles. A dynamic Slint form builder increases layout fragility. |
| Web Preview (`q3`) | `SurfaceBackend` **Forma Preview Seam** | Direct `pgaaf-forma` dep in `web` violates `A7` exact edges. PG `atelier.preview_revision` cannot run `pgaaf-forma` in PL/pgSQL. |
| `Atelier` preview RBAC (`q3`) | `verify_contract_roles("atelier.list_projects")` under `FORCE RLS` | A hard-coded `auth.roles` check drifts from `runtime.contract_metadata` and bypasses the live contract's `required_roles`. |
| Preview lint failure (`q3`) | `200 OK` with `valid: false` | A `422` would force the zero-JS path to render a problem document instead of the diagnostics. |
| `dba-ops` Pull (`q4`) | Dual-DSN `apply-atelier` (`--atelier-dsn` + `--dsn`) | Adding `reqwest` widens privileged binary attack surface. Two-step disk export requires manual export and temp-file cleanup. |
| Occupied schema (`q4`) | Occupancy probe before `BEGIN;` | Collision-based rollback lets a disjoint-name package commit and poison `runtime.schema_migrations`. |
| Gateway Scope (`q5`) | Compiled `DomainModule` (`A4`) + live `discover_surface()` (`A5`) | Generic SQL executor bypasses pure Rust `Decide` (`A4`). Hiding deployed schemas breaks `A5`. |

## Risks & Limits

| Risk / Limit | Scope & Impact | Mitigation / Operational Ceiling |
| --- | --- | --- |
| **Web SSE DB fan-out** | Inherited from Wave 2 (`router.rs`): each coalesced 50 ms delta batch runs `discover_surface()` + `execute_query()` per connected Web subscriber (`2N` read-only transactions). | Schema-prefix filtering drops unrelated deltas before querying. Wave 5 adds no subscriber cap or shared-cache fan-out beyond existing Wave 2 behavior. |
| **Preview CPU concurrency** | `POST /web/apps/atelier/preview` runs in-memory `pgaaf-forma` compilation on Tokio's blocking pool for authenticated `atelier_viewer`/`atelier_author` principals. | Cap request bodies at `256 KiB` and drop the pooled DB client before `spawn_blocking`. Wave 5 relies on Tokio's default blocking pool with no bespoke semaphore. |
| **Greenfield / exact-SHA `apply-atelier` ceiling** | `crates/forma` emits `CREATE DOMAIN` and entity `CREATE TABLE` without `IF NOT EXISTS`, and `runtime.schema_migrations` is unique on `package_sha256` only, not on `schema_name`. | Wave 5 supports greenfield creation and exact-SHA idempotent re-apply only. The occupancy probe refuses a different-SHA revision for an occupied schema before `BEGIN;`. Collision-based rollback alone is insufficient. Only `CREATE DOMAIN` and entity `CREATE TABLE` collide. A package with disjoint object names would commit and append a newer `runtime.schema_migrations` row. `verify_schema_hash` reads that row first and fails the next gateway start. |
| **Wide-schema rendering** | Arbitrary non-`desk` schemas can expose more columns than a narrow terminal or Slint window width. | ratatui `Table` clips each cell to its `Constraint::Fill(1)` column width, so wide schemas truncate cell text at the terminal edge without overflowing adjacent cells. Wave 5 adds no column compaction. Task 2 Step 1 pins a `60x20` render of an 8-column `catalog` view. Slint applies cell text elision (`overflow: elide`), so cell text never overflows into adjacent cells. |
| **`atelier.list_projects` RBAC coupling** | Preview RBAC proxies through `atelier.list_projects` to preserve `atelier`'s pinned `FORMA_IR_SHA256` (`sql/kernel/04_atelier_app.sql`). | Changing `atelier.list_projects` role grants alters preview access. Pin this invariant in `Task 6` live conformance tests. |
| **Author-controlled DDL in `apply-atelier`** | This command is the first path that executes DDL an operator did not author. Author and approver are the same `atelier_author` role. SHA-256 is integrity, not approval. | Forma rejects multi-statement bodies, multi-statement expressions, and non-type `pg_type` strings at compile (Task 5). The operator still selects `--project` and `--channel` explicitly. Wave 5 defers signed revisions and a separate approver role to `M8.1`. |
| **Direct-operator binding ceiling** | `runtime.principal_bindings.system_user_dn` is `UNIQUE`, so one operator login maps to one tenant and app instance. | Cross-tenant deploys require a rebinding write by an administrator before `apply-atelier`. |

## Review Focus

1. **Cookie-authenticated `POST /web/apps/atelier/preview` CSRF & non-`Atelier` RBAC:** Missing or mismatched `Origin`/`Host` on cookie auth must fail closed with `403 Forbidden` via `verify_same_origin` without running the preview. Principals lacking `atelier_viewer`/`atelier_author` must receive `403 Forbidden` without invoking `pgaaf-forma`. *(Pinned in Tasks 1, 4, and 6: role-predicate unit test, route-level CSRF and RBAC tests, live PG 19 RBAC.)*
2. **Viewer principal selecting a schema with zero authorized commands in TUI or Desktop-Slint:** Render the read-only table (with Slint cell elision). Hide the `[c]` hint / collapsible command bar, and ignore `[c]` keypresses without panic or error. *(Pinned in Tasks 2 and 3.)*
3. **Cross-schema SSE delta on the multiplexed `"all"` stream.** TUI/Desktop receive it on `GET /v3/events/all`. Web receives it on the server-filtered `GET /web/events?schema=`. The active view is `#app-region` on Web and the active table on TUI and Desktop-Slint. A delta from an unrelated schema must not overwrite that view or trigger a list re-query. *(Pinned in Tasks 2, 3, and 4.)*
4. **TUI `[c]` command prompt `Esc` cancellation, key capture, or coercion failures:** While the prompt is open, `q` types into the input instead of quitting. `Esc` sets `command_prompt = None` without quitting the TUI or dispatching. Coercion failures must display an inline status error and leave state unchanged. *(Pinned in Task 2.)*
5. **`pgaaf-bin-dba-ops migrate apply-atelier` fail-closed cases.** The cases are SHA-256 mismatch, empty digest, reserved or mismatched target schema, and an occupied target schema with a different SHA. Two more cases are a privileged `--atelier-dsn` and a missing or ambiguous active `--channel` release window. Each case must fail closed before opening the migration transaction on `--dsn`, leaving zero partial DDL or `runtime.schema_migrations` rows. A revision must also fail closed at compile. One cause is a query `sql_body`, `check`, or `default` with more than one statement. Another cause is a `pg_type` that is not a bare type name. *(Pinned in Tasks 5 and 6.)*

---

## Implementation Tasks

### Task 1: Foundation **Forma Preview Seam**, Shared Surface Helpers, and Gateway `Atelier` RBAC ([`S-1031`](https://linear.app/s-a-c/issue/S-1031/add-forma-preview-seam-in-foundation-and-gateway-with-atelier-rbac))

**Files:**
- Modify: `crates/foundation/src/lib.rs` (`DiscoveryEnvelope`, `SurfaceBackend`, new preview DTOs and shared pure helpers)
- Modify: `crates/bin/gateway/src/registry.rs` (`verify_atelier_revision_forma`, new `preview_atelier_revision_forma` and `roles_allow`)
- Modify: `crates/bin/gateway/src/backend.rs` (`PgGatewayBackend::preview_forma_revision`, and `verify_contract_roles` delegates its role predicate to `registry::roles_allow`)
- Note: `crates/bin/gateway/src/lib.rs` requires no edits (`pub mod registry` already exposes the `registry` module, so adding `pub fn preview_atelier_revision_forma` requires no `lib.rs` change).
- Test: `crates/foundation/src/lib.rs` (`mod tests`), `crates/bin/gateway/src/registry.rs` (`mod tests`)

**Interfaces:**
- Consumes: `crate::registry::verify_atelier_revision_forma`, `PgGatewayBackend::verify_contract_roles`, `pgaaf_forma::{FormaIR, FormaPackage}`.
- Produces (Tasks 2, 3, and 4 use the `pgaaf_foundation` items. Only Task 1's `PgGatewayBackend` uses the two `pgaaf_bin_gateway` items, because leaf surfaces cannot import gateway symbols under `A7`):
  - `pgaaf_foundation::FormaPreviewRequest { pub manifest_toml: String, pub models_toml: String, pub expected_sha256: String }` (defaulting missing `expected_sha256` to `""` on deserialize).
  - `pgaaf_foundation::FormaPreviewResult { pub valid: bool, pub forma_ir_sha256: Option<String>, pub compiled_sql_units: usize, pub diagnostics: Vec<String> }` (`forma_ir_sha256` is identical to `FormaPackage.manifest.package_sha256`).
  - `SurfaceBackend::preview_forma_revision(&self, auth: &AuthContext, req: FormaPreviewRequest) -> Result<FormaPreviewResult, SurfaceError>` (default returns `Err(SurfaceError::not_found(...))`).
  - `DiscoveryEnvelope::discovered_schemas(&self) -> Vec<String>` (deduplicated sorted schema list from `operations`, prioritizing `"desk"` first if present).
  - `pgaaf_foundation::CommandArgSpec { pub name: String, pub sql_type: String }`, `parse_operation_args(args: &str) -> Vec<CommandArgSpec>`, and `coerce_sql_arg_value(raw: &str, sql_type: &str) -> Result<Value, String>`.
  - `pgaaf_foundation::sse_payload_matches_schema(payload: &Value, active_schema: &str) -> bool` inspects `payload["events"][*]`. It returns `true` only when at least one event's `contract_id` starts with `"{active_schema}."`. It returns `false` for empty `events: []` or payloads lacking `contract_id`.
  - `pgaaf_foundation::json_to_generic_table(payload: &Value) -> (Vec<String>, Vec<Vec<String>>)` projects a JSON array or `{"items"|"rows": [...]}`:
    - Headers are the union of keys across all object rows, in `serde_json::Map` iteration order. That order is lexicographic, because this workspace does not enable `preserve_order` and must not enable it.
    - Missing or `Null` values render as `"-"`.
    - The function skips non-object items.
    - Empty or non-array payloads return empty vectors.
  - `pgaaf_bin_gateway::registry::preview_atelier_revision_forma(manifest_toml: &str, models_toml: &str, expected_sha256: &str) -> FormaPreviewResult`.
  - `pgaaf_bin_gateway::registry::roles_allow(required_roles: &[String], caller_roles: &[String]) -> bool` returns `required_roles.is_empty() || required_roles.iter().any(|r| caller_roles.contains(r))`. The function body repeats the predicate at `backend.rs:221` verbatim. `verify_contract_roles` calls it.

- [ ] **Step 1: Write failing unit tests in `crates/foundation/src/lib.rs` and `crates/bin/gateway/src/registry.rs`**

1. In `crates/foundation/src/lib.rs` `mod tests` (using neutral `catalog` schema, zero `B3ZL` terms):
   - `surface_backend_default_preview_forma_revision_returns_404`: minimal `SurfaceBackend` stub without overriding `preview_forma_revision` returns `Err(err)` with `err.problem.status == 404`.
   - `foundation_shared_surface_helpers_cover_schemas_args_coercion_sse_and_tables`, which verifies:
     - `discovered_schemas`: `"desk"` first, then alphabetical.
     - `parse_operation_args("(p_idempotency_key text, p_sku text, p_stock integer DEFAULT 2, p_price numeric, p_active boolean)")`: skip `p_idempotency_key` and strip `p_` and the `DEFAULT 2` clause.
     - `coerce_sql_arg_value`: `integer`/`bigint` -> `i64`, `numeric`/`float8` -> finite `f64`, `boolean` `"on"`/`"0"` -> `true`/`false`, `jsonb` -> parsed JSON, `text` `"00123"` -> `"00123"`, and `"abc"` for `integer` -> `Err`.
     - `sse_payload_matches_schema`: `desk.*` -> `false` for `"catalog"`, `true` for `"desk"`, and `false` for empty `events: []` or a missing `contract_id`.
     - `json_to_generic_table`: an array and `{"items":[...]}` with `null` -> `"-"`. A heterogeneous `[{"b":1},{"a":2}]` payload gives headers `["a","b"]` and rows `[["-","1"],["2","-"]]`. An empty array gives empty headers/rows.
2. In `crates/bin/gateway/src/registry.rs` `mod tests`, add `atelier_preview_returns_structured_diagnostics_for_valid_3vl_and_mismatch`:
   - Valid `forma/b3zl` TOML with empty `expected_sha256` -> `valid == true`, `forma_ir_sha256 == Some(B3ZL_IR_SHA256.to_string())`, `compiled_sql_units >= 3`, `diagnostics.is_empty()`.
   - `LEFT JOIN` 3VL violation -> `valid == false`, `forma_ir_sha256.is_none()`, `compiled_sql_units == 0`, `diagnostics[0]` contains `"Forma compile/3VL lint failed"`.
   - Mismatched 64-hex `expected_sha256` -> `valid == false`, `forma_ir_sha256 == Some(B3ZL_IR_SHA256.to_string())`, `compiled_sql_units >= 3`, `diagnostics[0]` contains `"forma_ir_sha256 mismatch"`.
   - Add `roles_allow_enforces_atelier_viewer_or_author`: `(["atelier_viewer","atelier_author"], ["desk_viewer"])` -> `false`. `(…, ["atelier_author"])` -> `true`. `(…, ["atelier_viewer"])` -> `true`. `([], ["desk_viewer"])` -> `true`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-foundation -p pgaaf-bin-gateway`
Expected: FAIL (missing preview DTOs/trait method, shared surface helpers, `preview_atelier_revision_forma`, and `roles_allow`).

- [ ] **Step 3: Implement preview DTOs, default `SurfaceBackend::preview_forma_revision`, and shared pure helpers in `crates/foundation/src/lib.rs`**

- Add `FormaPreviewRequest`, `FormaPreviewResult`, and default async `SurfaceBackend::preview_forma_revision` returning `Err(SurfaceError::not_found("Forma preview is not enabled on this backend", "forma-preview"))`.
- Implement `DiscoveryEnvelope::discovered_schemas`, `CommandArgSpec`, `sse_payload_matches_schema`, and `json_to_generic_table`:
  - Implement `parse_operation_args`. It skips `p_idempotency_key` and a bare `idempotency_key`. This matches `crates/surfaces/web/src/views.rs:262`.
  - Implement `coerce_sql_arg_value` as a superset of `crates/surfaces/web/src/router.rs::coerce_form_value`. It lowercases and trims `sql_type` and then coerces as follows:
    - `smallint`/`int2`/`integer`/`int4`/`bigint`/`int8` -> `i64`.
    - `numeric`/`real`/`double precision`/`float4`/`float8` -> finite `f64`.
    - `boolean`/`bool` accepts `"true"|"1"|"on"|"yes"` / `"false"|"0"|"off"|"no"` case-insensitively.
    - `json`/`jsonb` -> `serde_json::from_str`.
    - All other SQL types -> `Value::String`.

- [ ] **Step 4: Implement `preview_atelier_revision_forma` and `roles_allow` in `crates/bin/gateway/src/registry.rs` and `PgGatewayBackend::preview_forma_revision` in `crates/bin/gateway/src/backend.rs`**

- In `registry.rs`, extract one internal compile-and-check helper for `FormaIR::load_from_toml_strings`, `FormaPackage::compile_ir`, and SHA-256 verification. `verify_atelier_revision_forma` and `preview_atelier_revision_forma` use the helper. On parse/3VL failures, `preview_atelier_revision_forma` returns `valid: false, forma_ir_sha256: None, compiled_sql_units: 0`. On digest mismatch, it returns `valid: false, forma_ir_sha256: Some(computed_sha), compiled_sql_units: pkg.sql_units.len()` with structured `diagnostics`. Add `pub fn roles_allow` with the inline predicate lifted from `verify_contract_roles`.
- In `backend.rs`, implement `SurfaceBackend::preview_forma_revision` on `PgGatewayBackend`:
  1. Generate `cid` via `Uuid::now_v7().to_string()`.
  2. Acquire a primary pooled `client` and a read-only `tx`, and call `Self::set_pooled_ctx(&tx, auth, &cid)`.
  3. Enforce `atelier_viewer`/`atelier_author` RBAC via `self.verify_contract_roles(&tx, auth, "atelier.list_projects", "query", &cid).await?`.
  4. Run `tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?; drop(client);` to return the primary DB pool slot. `cid` is the per-request correlation id, and `client` is the primary pool connection. No `From<tokio_postgres::Error> for SurfaceError` exists, hence the `map_err`.
  5. Run `preview_atelier_revision_forma` inside `tokio::task::spawn_blocking`, and map `JoinError` to `resolve_sqlstate(&self.error_catalog, "XX000", &cid)`.
- Task 6 (`G6`) verifies live `backend.rs` RBAC enforcement. Unit tests cover the role predicate itself through `registry::roles_allow`.

- [ ] **Step 5: Run tests and static DAG check to verify pass**

Run: `cargo test -p pgaaf-foundation -p pgaaf-bin-gateway && cargo test -p pgaaf-conformance --test static_dag_and_purity a7_surfaces_forma_and_cli_have_zero_pg_driver_dependencies && cargo clippy -p pgaaf-foundation -p pgaaf-bin-gateway --all-targets -- -D warnings`
Expected: `test result: ok.` (satisfies Gate `G1`: preview unit tests plus the RBAC role predicate).

---

### Task 2: Capability-Gated TUI **Schema Switcher** and Smoke Mode ([`S-1032`](https://linear.app/s-a-c/issue/S-1032/wire-capability-gated-tui-schema-switcher-and-smoke-mode))

**Files:**
- Modify: `crates/surfaces/tui/src/ui.rs` (`GenericAppView`, `TuiState`, `render`, `render_generic_app`, new `CommandPromptState`)
- Modify: `crates/surfaces/tui/src/client.rs` (`TuiConfig`, `SmokeReport`, `run_interactive`, `run_smoke`)
- Modify: `crates/surfaces/tui/src/lib.rs` (re-exports and unit tests)
- Modify: `crates/bin/cli/src/main.rs` (`Commands::Tui`, CLI dispatch and tests)
- Test: `crates/surfaces/tui/src/lib.rs` (`mod tests`), `crates/bin/cli/src/main.rs` (`mod tests`)

**Interfaces:**
- Consumes: `pgaaf_foundation::{DiscoveryEnvelope::default_list_query, DiscoveryEnvelope::discovered_schemas, DiscoveredOperation, parse_operation_args, coerce_sql_arg_value, sse_payload_matches_schema, json_to_generic_table}`, `TuiClient::{execute_query_raw, execute_command_raw}`.
- Produces (used by Task 6):
  - `TuiConfig::schema: Option<String>` (default `None`).
  - `SmokeReport::active_schema: String` (preserving `marker: "PGAAF_TUI_SMOKE_OK"`).
  - `CommandPromptState` (`#[derive(Debug, Clone, PartialEq, Eq)]`):
    - `SelectCommand { commands: Vec<DiscoveredOperation>, selected: usize, error: Option<String> }`.
    - `InputArgs { contract_id: String, args: Vec<CommandArgSpec>, arg_index: usize, input: String, collected: Vec<(String, Value)>, error: Option<String> }`.
    - `PromptAction` (`#[derive(Debug, Clone, PartialEq, Eq)]`): `Continue | Cancel | Submit { contract_id: String, payload: Value }`.
    - Methods: `CommandPromptState::set_error(&mut self, msg: String)` and `handle_key(&mut self, code: KeyCode) -> PromptAction`.
    - A zero-argument command submits `json!({})`.
  - `pgaaf_surface_tui::next_schema(schemas: &[String], active: &str, reverse: bool) -> Option<String>` wraps around. It returns `None` when `schemas.len() < 2` or `active` is absent.
  - `pgaaf_surface_tui::sse_refresh_decision(payload: &Value, active_schema: &str) -> SseRefreshDecision` (`Refresh` or `Skip`), a pure wrapper over `sse_payload_matches_schema` that `run_interactive` calls.
  - CLI flag: `pgaaf tui [--schema <schema>] [--smoke] [--title <title>]`.

- [ ] **Step 1: Write failing unit tests in `crates/surfaces/tui/src/lib.rs` and `crates/bin/cli/src/main.rs`**

In `crates/surfaces/tui/src/lib.rs` `mod tests` (neutral `catalog` schema, zero `B3ZL` terms):
1. `generic_app_view_capability_gates_command_hint_at_60x20`: With `TestBackend::new(60, 20)`, verify that `render_generic_app` omits `[c] command` when `authorized_commands` is empty (Review Focus #2). Then verify that it renders `[Tab] switch` + `[c] command` with zero clipped tokens when the envelope authorizes `catalog.create_item`. The fixture envelope carries two schemas (`desk`, `catalog`), because `[Tab] switch` renders only when `discovered_schemas.len() > 1`.
2. `tui_command_prompt_captures_keys_cancels_on_esc_and_validates_coercion`: verify each case.
   - `handle_key(KeyCode::Char('q'))` appends `'q'` to `input` instead of cancelling.
   - `handle_key(KeyCode::Esc)` returns `PromptAction::Cancel` (Review Focus #4).
   - Pressing `Enter` on empty input omits that key from the payload map.
   - `"abc"` for `integer` sets `error` and stays in `InputArgs`.
   - Valid coerced values produce `PromptAction::Submit`.
3. `generic_app_view_renders_wide_schema_without_overflow_at_60x20`: With `TestBackend::new(60, 20)`, render a `GenericAppView` of 8 headers and 2 rows through `render_generic_app`. Verify that it returns without panic. Verify also that it clips no footer token (`[Tab] switch`, `[c] command`).
4. `tui_skips_cross_schema_sse_delta`: `sse_refresh_decision(desk_delta, "catalog") == Skip` and `sse_refresh_decision(catalog_delta, "catalog") == Refresh`.
5. `next_schema_cycles_forward_and_reverse`: for `["a", "b"]`, forward from `a` gives `b` and reverse from `b` gives `a`. For `["a"]`, the result is `None`.

In `crates/bin/cli/src/main.rs` `mod tests`:
6. `cli_parses_tui_schema_flag`: `Cli::try_parse_from(["pgaaf", "tui", "--schema", "atelier", "--smoke"])` yields `Commands::Tui { smoke: true, title: None, schema: Some("atelier".into()) }`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-surface-tui -p pgaaf-bin-cli`
Expected: FAIL (missing `schema`, `CommandPromptState`, `next_schema`, `sse_refresh_decision`).

- [ ] **Step 3: Implement capability-gated `GenericAppView`, retained `TuiState.envelope`, and `CommandPromptState` in `crates/surfaces/tui/src/ui.rs`**

- Extend `GenericAppView` with three fields and a changed constructor signature:
  - `#[serde(default)] pub authorized_commands: Vec<DiscoveredOperation>` holds the retained envelope's operations with `op.schema == view.schema && op.primitive == "command"`, sorted by `contract_id`.
  - `#[serde(default)] pub discovered_schemas: Vec<String>` takes its value from `envelope.discovered_schemas()`.
  - `#[serde(skip)] pub command_prompt: Option<CommandPromptState>`.
  - `GenericAppView::from_json_array(schema, list_contract_id, payload, envelope: &DiscoveryEnvelope)` takes the envelope, so every rebuild re-derives both lists and carries over an open `command_prompt`. It projects JSON responses via `pgaaf_foundation::json_to_generic_table`.
- `TuiState` gains `pub envelope: DiscoveryEnvelope` (the retained discovery result), and `render`'s footer appends `[Tab] switch` only when `state.envelope.discovered_schemas().len() > 1` so existing `60x20` `LedgerDesk` tests pass.
- Implement `CommandPromptState::handle_key` using `pgaaf_foundation::{parse_operation_args, coerce_sql_arg_value}`:
  - In `SelectCommand`: `Up`/`Down`/`j`/`k` move selection and clear `error`. `Enter` on a zero-arg command returns `PromptAction::Submit` with `json!({})`. On any other command, it transitions to `InputArgs`. `Esc` returns `PromptAction::Cancel`.
  - In `InputArgs`:
    - `Char(c)` appends to `input` and clears `error`.
    - `Backspace` pops from `input`.
    - `Enter` omits that key from the payload map if `input.trim().is_empty()`. Otherwise it coerces via `coerce_sql_arg_value`. A coercion failure sets `error` and stays on the current arg. A coercion success advances to the next arg or returns `PromptAction::Submit` after the final arg.
    - `Esc` returns `PromptAction::Cancel`.
- In `render_generic_app`, render `[Tab] switch` when `view.discovered_schemas.len() > 1`, render `[c] command` **only** when `!view.authorized_commands.is_empty()`, and render the wrapped inline command prompt panel when `view.command_prompt.is_some()`.

- [ ] **Step 4: Wire `TuiConfig::schema`, `Tab`/`BackTab`, `[c]`/`Esc`, schema-filtered SSE, and multi-schema `run_smoke` in `crates/surfaces/tui/src/client.rs` and `crates/bin/cli/src/main.rs`**

- Add `pub schema: Option<String>` to `TuiConfig` (initialized `None` in `TuiConfig::new`).
- In `run_interactive`:
  - **Initial schema resolution:** If `envelope.discovered_schemas()` is empty, return `Err("no visible schemas for this principal")`. If `config.schema` is `Some(s)` and absent from `envelope.discovered_schemas()`, return `Err(format!("unknown schema '{s}'"))`. Otherwise default to `"desk"` when present, else to the first discovered schema.
  - **Retained envelope:** `Tab`/`BackTab` and `c` read `state.envelope`. Only `r` re-discovers and replaces it.
  - **Active prompt routing:** When `command_prompt.is_some()`, route `KeyCode` events exclusively to `command_prompt.handle_key`.
    - `Cancel` clears `command_prompt = None` without quitting the TUI.
    - `Submit` calls `execute_command_raw`. On a gateway error, it keeps `command_prompt` open with `set_error(msg)`, for both `SelectCommand` zero-arg and `InputArgs`. On success, it clears `command_prompt`, updates `causal_token`, and refreshes the active schema.
    - A `409` policy-epoch error while the prompt is open closes the prompt. It then calls `state.apply_revocation(err)` like the existing path (`crates/surfaces/tui/src/client.rs:719-723`).
  - **Schema switching (`Tab`/`BackTab`):** Cycle on `KeyCode::Tab` and reverse on `KeyCode::BackTab`. crossterm 0.28 reports Shift+Tab as `BackTab`, never as `Tab` + `SHIFT`. Both keys call `next_schema(&state.envelope.discovered_schemas(), &active_schema, reverse)`. Both then reload via `list_work_items` on `desk`. On non-`desk` schemas, they reload via `execute_query_raw(default_list_query)`. That reload renders an empty `GenericAppView` if `default_list_query` is `None`. It displays an inline `status_message` on `404` uncompiled-module errors.
  - **Table navigation & shortcuts:**
    - `j`/`k`/`Up`/`Down` navigate `GenericAppView` on non-`desk` schemas.
    - The TUI ignores `n`/`a` (the `desk`-only new-item and assign shortcuts) outside `desk`.
    - `c` is a no-op on `desk`. The `LedgerDesk` view exposes no `authorized_commands`, and `S-1032` scopes the picker to non-`desk`.
    - Elsewhere, it opens `CommandPromptState::SelectCommand` only when `!authorized_commands.is_empty()`.
    - `r` re-discovers, replaces `state.envelope`, and refreshes the active schema.
  - **SSE filtering:** On `SseMessage::Delta`, call `sse_refresh_decision`. On `Skip`, still set `sse_status = Connected` and store the delta's `causal_token`, but do not re-query or rebuild the view. Draft preservation: while `command_prompt.is_some()`, a delta updates `causal_token` and `sse_status` only. After any rebuild, the rebuilt view carries over an open `command_prompt`.
- In `run_smoke`:
  - Fail closed (`Err`) on an empty `discovered_schemas()` and on unknown explicit `config.schema`. Preserve the exact `desk` flow when `active_schema == "desk"`.
  - For non-`desk` schemas:
    1. Verify `discover()`.
    2. Run `execute_query_raw(default_list_query)` when `default_list_query` is `Some`. Set `work_items_count = view.rows.len()`, or `0` when it is `None`.
    3. Populate `observed_token` and `policy_epoch` from `RawQueryResult`.
    4. Verify SSE subscription header acceptance.
    5. Abort the SSE task (`sse_handle.abort()`).
    6. Return `SmokeReport` with `marker: "PGAAF_TUI_SMOKE_OK"`, `active_schema`, `created_work_item_id: None`, `commit_token: None`, `sse_event_received: false`, and `sse_event_type: None`.
  - Non-`desk` smoke proves discovery, the list query, and SSE subscription acceptance only (no command, no delta delivery). Task 6 pins delta delivery.
- In `crates/bin/cli/src/main.rs`: add `--schema <schema>` to `Commands::Tui` and pass it into `TuiConfig::schema`.

- [ ] **Step 5: Run tests to verify pass**

Run: `cargo test -p pgaaf-surface-tui -p pgaaf-bin-cli && cargo clippy -p pgaaf-surface-tui -p pgaaf-bin-cli --all-targets -- -D warnings`
Expected: `test result: ok.` (satisfies Gate `G2`).

---

### Task 3: Capability-Gated Desktop-Slint **Schema Switcher** in the `A8` GUI Lane ([`S-1033`](https://linear.app/s-a-c/issue/S-1033/add-capability-gated-desktop-slint-schema-switcher-in-a8-gui-lane))

(`A8` GUI Lane: only the separate GUI CI lane builds and tests the Slint crate. The headless default build never does.)

**Files:**
- Modify: `crates/surfaces/desktop-slint/ui/app.slint` (`GenericRowView`, `LedgerDeskWindow`)
- Modify: `crates/surfaces/desktop-slint/src/client.rs` (`DesktopClient`, `RawQueryResult`)
- Modify: `crates/surfaces/desktop-slint/src/lib.rs` (`DesktopState`, re-exports, GUI tests)
- Modify: `crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs` (window callback wiring and refresh loop)
- Test: `crates/surfaces/desktop-slint/src/lib.rs` (`mod tests`), `crates/surfaces/desktop-slint/src/client.rs` (`mod tests`)

**Interfaces:**
- Consumes: `pgaaf_foundation::{DiscoveryEnvelope::default_list_query, DiscoveryEnvelope::discovered_schemas, DiscoveredOperation, sse_payload_matches_schema, json_to_generic_table}`, `SurfaceBackend` HTTP/SSE wire contract.
- Produces:
  - Slint `export struct GenericRowView { cells: [string] }`. `lib.rs` re-exports it alongside `LedgerDeskWindow` and `WorkItemView`.
  - Additive `LedgerDeskWindow` properties: `discovered-schemas`, `active-schema`, `generic-headers`, `generic-rows`, `discovered-commands`, `selected-command`, `command-payload-json`, `show-command-bar`.
  - Additive callbacks: `select-schema(string)`, `toggle-command-bar()`, and `run-generic-command(contract_id: string, payload_json: string)`.
  - The callback is intentionally named `run-generic-command`, not `0523` §4.2's `invoke-generic-command`. The name makes Slint generate `invoke_run_generic_command` instead of `invoke_invoke_generic_command`. Doc-sync: update `0523` §4.2 and ticket `S-1033` to `run-generic-command`.
  - `DesktopClient::{execute_query_raw, execute_command_raw}` returning `RawQueryResult` (also to be re-exported from `lib.rs`) and `DesktopState::{select_schema, toggle_command_bar, apply_generic_query, sse_matches_active_schema}`.

- [ ] **Step 1: Write failing unit tests in `crates/surfaces/desktop-slint/src/lib.rs` and `client.rs`**

In `crates/surfaces/desktop-slint/src/lib.rs` `mod tests` (neutral `catalog` schema, zero `B3ZL` terms):
1. `slint_schema_switcher_capability_gates_command_bar_and_preserves_about_slint`:
   - Under `init_testing_backend()`, apply a `DiscoveryEnvelope` with `desk` + read-only `catalog` (0 commands). Call `state.select_schema("catalog")` and sync to `LedgerDeskWindow`.
   - Assert `window.get_active_schema() == "catalog"`, `window.get_discovered_commands().row_count() == 0`, and `window.get_show_command_bar() == false`.
   - Assert `ElementHandle::find_by_element_type_name(&window, "AboutSlint").next().is_some()`. This element is the mandatory Slint royalty-free attribution (Review Focus #2).
   - Then apply an envelope with `catalog.create_item`. Assert that `discovered_commands` contains `"catalog.create_item"` and that `show_command_bar` starts `false`.
   - Invoke `window.invoke_toggle_command_bar()` and `window.invoke_run_generic_command("catalog.create_item".into(), "{\"sku\":\"CAT-1\"}".into())`. Assert that the callback `run-generic-command` fires with exactly the arguments passed to `invoke_run_generic_command`. This pins Slint callback plumbing, not `selected-command` wiring.
2. `desktop_state_ignores_cross_schema_sse_deltas`: Assert `state.sse_matches_active_schema(&payload)` delegates to `pgaaf_foundation::sse_payload_matches_schema` and returns `false` for a `desk.*` event while `active_schema == "catalog"` (Review Focus #3).

In `crates/surfaces/desktop-slint/src/client.rs` `mod tests`:
3. Extend mock gateway test to exercise `DesktopClient::execute_query_raw("catalog.list_items", Some(after))` and `DesktopClient::execute_command_raw("catalog.create_item", &json!({"sku":"CAT-1"}))` verifying `X-Pg-After-Token` and UUIDv7 `Idempotency-Key`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-surface-desktop-slint`
Expected: FAIL (missing `GenericRowView`, `select_schema`, `execute_query_raw`).

- [ ] **Step 3: Extend `ui/app.slint` additively**

- Import `ComboBox` from `std-widgets.slint`, add `export struct GenericRowView { cells: [string] }`, and add the additive properties/callbacks to `LedgerDeskWindow`.
- Render the Schema Switcher button bar (`enabled: !root.revoked`) when `root.discovered-schemas.length > 1`.
- Keep `WorkItemView` + quick-create bar when `root.active-schema == "desk"`.
- When `root.active-schema != "desk"`, render `generic-headers` + `ListView` over `generic-rows`. Apply cell text elision (`overflow: elide; horizontal-stretch: 1; min-width: 0px;`) on both header and row cells to prevent overflow into adjacent cells.
- Show a `Commands` toggle button **only** when `root.discovered-commands.length > 0`.
- Render the `ComboBox` (`model: root.discovered-commands; current-value <=> root.selected-command; enabled: !root.revoked;`) + JSON payload `LineEdit` + `Invoke` button (`enabled: !root.revoked`) only when `root.show-command-bar && root.discovered-commands.length > 0`.
- Keep `AboutSlint` unconditionally present.

- [ ] **Step 4: Implement `DesktopClient::{execute_query_raw, execute_command_raw}`, `DesktopState` multi-app projection, and `pgaaf-desktop.rs` wiring**

- Add `RawQueryResult`, `execute_query_raw`, and `execute_command_raw` to `client.rs`.
- Re-export `GenericRowView` and `RawQueryResult` in `lib.rs`. `DesktopState` gains `pub active_schema: String` (default `"desk"`), `pub discovered_schemas: Vec<String>`, `pub operations: Vec<DiscoveredOperation>`, `pub discovered_commands: Vec<String>`, `pub selected_command: String`, `pub show_command_bar: bool`, `pub generic_headers: Vec<String>`, and `pub generic_rows: Vec<Vec<String>>`. In `DesktopState`:
  - `apply_discovery` stores `operations`, computes `discovered_schemas` via `envelope.discovered_schemas()`, leaves `active_schema` unchanged and sets `status_message = "No visible schemas"` when that list is empty, otherwise falls back to `discovered_schemas[0]` if `active_schema` (`"desk"` by default) is absent, and recomputes `discovered_commands`/`selected_command`.
  - `select_schema` updates `active_schema`, resets `show_command_bar = false`, and recomputes `discovered_commands`/`selected_command`.
  - `toggle_command_bar` flips `show_command_bar` only when `!self.discovered_commands.is_empty()`.
  - `apply_generic_query(&mut self, res: &RawQueryResult)` projects `generic_headers` and `generic_rows` via `pgaaf_foundation::json_to_generic_table` and updates `causal_token` and `policy_epoch`.
  - `sse_matches_active_schema` delegates to `pgaaf_foundation::sse_payload_matches_schema`.
  - `sync_to_window` projects the new properties to `LedgerDeskWindow`. It never writes `command-payload-json` or `selected-command`, which are user-edited window state. It rebuilds the `discovered-commands` model only when the list differs from the one last synced (Slint resets `current-index` to 0 on every model change). Only `select_schema` and `toggle_command_bar` write `selected-command`.
  - Draft preservation: while `show_command_bar` is true, the shared refresh helper never syncs `command-payload-json`, `selected-command`, or `discovered-commands`.
- In `bin/pgaaf-desktop.rs`:
  - Extract one shared active-schema refresh helper used by bootstrap, SSE delta refresh (only when `sse_matches_active_schema` is `true`), `on_refresh_requested`, `on_select_schema`, and post-command refresh (displaying `404` uncompiled-module errors in `status_message` without panicking).
  - Wire `window.on_toggle_command_bar(...)` to `DesktopState::toggle_command_bar` + `sync_to_window`.
  - Wire `window.on_run_generic_command(contract_id, payload_json)`:
    - If `payload_json.trim().is_empty()`, send `json!({})`. Otherwise parse the payload with `serde_json::from_str::<Value>`. On invalid JSON, set `status_message` and do not call the gateway.
    - On successful command execution, clear `command-payload-json` and refresh.
    - On a gateway error, keep `show-command-bar` open and set `status_message`.

- [ ] **Step 5: Run tests, clippy, and `cargo-deny` to verify pass**

Run: `cargo test -p pgaaf-surface-desktop-slint && cargo clippy -p pgaaf-surface-desktop-slint --all-targets -- -D warnings && cargo deny check`
Expected: `test result: ok.` and `licenses ok` (satisfies Gate `G3`).

---

### Task 4: Schema-Scoped Web SSE Refresh and In-Browser `Atelier` TOML Preview ([`S-1034`](https://linear.app/s-a-c/issue/S-1034/add-schema-scoped-web-sse-refresh-and-in-browser-atelier-toml-preview))

**Files:**
- Modify: `crates/surfaces/web/src/router.rs` (`build_web_router`, `handle_web_app`, `handle_web_events`, `coerce_form_value` delegation, new `handle_atelier_preview`)
- Modify: `crates/surfaces/web/src/views.rs` (`INLINE_JS`, `render_variant_a_page`, `render_generic_app_page`, remove duplicate discovery/arg/table helpers, add panel/preview helpers)
- Modify: `crates/surfaces/web/src/lib.rs` (`variant_a_html_and_inline_script_cap_hold` and new Wave 5 unit tests)
- Test: `crates/surfaces/web/src/lib.rs` (`mod tests`)

**Interfaces:**
- Consumes: Task 1's `FormaPreviewRequest`, `FormaPreviewResult`, `SurfaceBackend::preview_forma_revision`, and `pgaaf_foundation::{DiscoveryEnvelope::default_list_query, DiscoveryEnvelope::discovered_schemas, parse_operation_args, coerce_sql_arg_value, json_to_generic_table}`, plus `verify_same_origin` (`auth.rs`).
- Produces (used by Task 6):
  - `GET /web/events?schema=<schema>` has these rules. An omitted or blank `schema` defaults to `"desk"`. An explicit `schema` absent from `envelope.discovered_schemas()` returns `404 Not Found`, and `desk` counts as explicit. The route emits `event: board` for `desk` and `event: app` for non-`desk`. It also emits `event: state` and `event: revoked`.
  - `POST /web/apps/atelier/preview`:
    - Body cap `256 KiB`. An oversize body gets `413 Payload Too Large`.
    - `verify_same_origin` CSRF-checks cookie sessions.
    - The route accepts `application/x-www-form-urlencoded` only, via `Form<FormaPreviewRequest>`. Other content types and malformed bodies get `400`.
    - For `X-Requested-With: fetch`, it returns an HTML preview fragment. For a zero-JS POST, it returns the full `/web/apps/atelier` page with preserved inputs and an inline preview result.
- Local Invariant (a Task 4 internal constraint, not a Task 6 interface): `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES` (`2,048` bytes).

- [ ] **Step 1: Write failing unit tests in `crates/surfaces/web/src/lib.rs`**

Extend the `crates/surfaces/web/src/lib.rs` test doubles with `PreviewBackend`, which overrides `preview_forma_revision` to return a canned `FormaPreviewResult` or `SurfaceError::forbidden` (the existing `FakeBackend` and `MultiSchemaBackend` fall through to the default `404`). Add tests in `crates/surfaces/web/src/lib.rs` `mod tests`:
1. `web_events_schema_param_streams_app_fragment_ignores_other_schemas_and_rejects_unknown`: Open `GET /web/events?schema=catalog`, publish a `desk.event_work_item_created` notification followed by a `catalog.event_item_created` notification, assert the SSE stream emits `event: app` containing `catalog.list_items` and `event: state` and **never** emits `event: board` (Review Focus #3). Also assert `GET /web/events?schema=unknown` returns `404 Not Found`.
2. `web_app_uncompiled_schema_renders_inline_error_banner`: When `execute_query` returns `404 Not Found` for a discovered schema, `GET /web/apps/catalog` returns `200 OK` HTML with an inline error banner instead of raw `application/problem+json` (while `401`/`403`/`409` still return `problem_response`).
3. `generic_app_renders_textarea_for_toml_args_and_sets_body_data_schema`: For an `atelier` discovery envelope with `manifest_toml` and `models_toml` args, assert that the page renders `<textarea` for both `*_toml` fields. Also assert that `<body data-schema="atelier">` is present and that `#atelier-preview-form` renders outside `#app-region`. Assert `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES`.
4. `atelier_preview_endpoint_returns_diagnostics_enforces_csrf_and_preserves_zero_js_fallback`:
   - Valid `POST /web/apps/atelier/preview` (`application/x-www-form-urlencoded` + `X-Requested-With: fetch` + Bearer auth) -> `200 OK`, HTML fragment contains computed `forma_ir_sha256` and SQL unit count.
   - Zero-JS form POST (no `X-Requested-With`) with invalid 3VL preview -> `200 OK` full `/web/apps/atelier` page displaying the diagnostic message and preserving submitted TOML.
   - Cookie-authenticated `POST /web/apps/atelier/preview` without `Origin` header -> `403 Forbidden` (Review Focus #1).
   - Cookie-authenticated `POST /web/apps/atelier/preview` with a mismatched `Origin` header -> `403 Forbidden` (Review Focus #1).
   - Backend returning `SurfaceError::forbidden` -> `403 Forbidden` `application/problem+json` (Review Focus #1).
   - A body of `256 KiB + 1` byte -> `413 Payload Too Large`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-surface-web`
Expected: FAIL (missing `?schema=` handling, inline `404` error banner, `<textarea>`, `/web/apps/atelier/preview`).

- [ ] **Step 3: Implement schema-scoped SSE, `handle_web_app` inline `404` handling, `coerce_form_value` delegation, and `POST /web/apps/atelier/preview` in `crates/surfaces/web/src/router.rs`**

- Mount `/web/apps/atelier/preview` with a route-scoped `.layer(DefaultBodyLimit::max(256 * 1024))`.
- Delegate `coerce_form_value` to `pgaaf_foundation::coerce_sql_arg_value`, keeping its key-prefixed error text — `format!("invalid value for '{key}': {msg}")`, as `router.rs:335-339` does today — and delete the duplicate coercion logic in `router.rs`.
- In `handle_web_app`: when `execute_query` returns `Err(err)` with `err.problem.status == 404`, render `200 OK` HTML via `render_generic_app_page(..., query_error: Some(&err.problem.detail), preview: None)` so discovered-but-uncompiled `A5` schemas display an inline error banner. Preserve `problem_response(&err.problem)` for `401`/`403`/`409` and other errors.
- In `handle_web_events`:
  - Accept optional `?schema=` query param, normalizing blank/missing values to `"desk"`.
  - Call `state.backend.discover(&auth, "web", 3, "all")` (`(auth, surface, major_version, tier)`) upfront for every request, and return `404 Not Found` when `schema` is non-empty and `!envelope.discovered_schemas().contains(&schema)`.
  - Filter coalesced deltas to matching `(tenant_id, app_instance_id)` and `contract_id` starting with `"{schema}."`.
  - On `Err(err)` inside the stream loop, terminate the loop in two cases:
    - On `401`/`403`, emit `event: revoked` with the new pure `render_session_lost_fragment(&err.problem.title)`. The text is `"Session unauthorized or forbidden: {reason}. Reload or re-authenticate."`
    - On `409`, emit `event: revoked` with `render_revoked_fragment(st.auth.policy_epoch)`. `st` is the router `State`.
    - On any other error, do not terminate. Skip the tick.
  - Emit `event: board` + `event: state` for `"desk"`, or run `envelope.default_list_query(&schema)` (skipping if `None`) and emit `event: app` + `event: state` for non-`desk` schemas.
- Implement `handle_atelier_preview`:
  - Authenticate via `authenticate_request` and enforce `verify_same_origin(&headers)` when `source == AuthSource::SessionCookie`.
  - Accept `application/x-www-form-urlencoded` via `Form<FormaPreviewRequest>`. Both the `fetch` path, which sends `URLSearchParams`, and the zero-JS form send urlencoded data. Map extraction rejections to `SurfaceError::bad_request` (`400`). `DefaultBodyLimit` rejections are the exception. They keep axum's `413`.
  - Call `state.backend.preview_forma_revision(&auth, req).await`. On `Err(err)`, return `problem_response(&err.problem)` on both `fetch` and zero-JS paths.
  - On `Ok(result)`:
    - When `X-Requested-With: fetch` is present, return `render_atelier_preview_fragment`.
    - Otherwise call `discover(&auth, "web", 3, "all")` and `default_list_query("atelier")`. Return `problem_response` if discovery fails. Pass `query_error` on `404`.
    - Re-render `/web/apps/atelier` via `render_generic_app_page` with `preview: Some((&req, &result))`. Preserve the submitted TOML inputs. Pre-fill the `atelier.register_revision` dialog's `manifest_toml`/`models_toml` textareas with the same draft.

- [ ] **Step 4: Update `crates/surfaces/web/src/views.rs` and `crates/surfaces/web/src/lib.rs`**

- Delete the local duplicate `CommandArgSpec`, `parse_operation_args`, `discovered_schemas`, and `extract_dynamic_rows` in `views.rs` and delegate to `pgaaf_foundation::{CommandArgSpec, parse_operation_args, DiscoveryEnvelope::discovered_schemas, json_to_generic_table}`. Delete the now-unused `format_json_cell`, `is_integer_sql_type`, `is_boolean_sql_type`, and the `BTreeSet` import in `views.rs` and `router.rs`.
- Add `data-schema="desk"` on `render_variant_a_page` (default server-rendered `desk` page) `<body>` and `data-schema=(schema)` on generic `<body>`.
- Update `INLINE_JS` (keeping `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES`, `2,048` bytes) to open `EventSource('/web/events?schema=' + encodeURIComponent(document.body.dataset.schema))`, handle `board` (`#board-region`), `app` (`#app-region`), `state` (`#state-strip`), `revoked` (`#revoked-banner`), and intercept `#atelier-preview-form` submit using `new URLSearchParams(new FormData(f))` with `headers: {'X-Requested-With': 'fetch'}` — swapping `#atelier-preview-result` via `innerHTML` when `r.ok` and via `textContent` when `!r.ok` (never `innerHTML` on non-`2xx` responses). Diagnostics echo author TOML. Render them through maud escaping, never `PreEscaped`.
- Update `variant_a_html_and_inline_script_cap_hold` (`render_variant_a_page` is the existing server-rendered `desk` page, `0513` "Variant A") in `crates/surfaces/web/src/lib.rs` to assert `script_body.contains("EventSource('/web/events?schema='")`.
- Extract shared panel and state-strip fragments for `handle_web_app` and `handle_web_events`, render `<textarea rows="8">` for any `*_toml` argument, and pass `query_error: Option<&str>` and `preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>` directly to `render_generic_app_page`. When `schema == "atelier"` and discovery returns `atelier.list_projects`, render `#atelier-preview-form` (`method="post" action="/web/apps/atelier/preview"`, field names `manifest_toml`, `models_toml`, `expected_sha256`) and `#atelier-preview-result` as a sibling section **outside** `#app-region`. This holds for `atelier_viewer` too, who may preview without holding `atelier_author`.
- View signatures:
  - `render_state_strip(envelope: &DiscoveryEnvelope, row_count: usize, causal_token: Option<CausalToken>, last_event: &str) -> Markup`. Callers pass `items.len()` on `desk`. Today the signature types the parameter `items: &[WorkItemRow]`.
  - `render_app_region(envelope: &DiscoveryEnvelope, schema: &str, list_contract_id: &str, payload: &Value) -> Markup` returns only the inner `<section class="table-panel">` that `event: app` swaps into `#app-region`.
  - `render_atelier_preview_fragment(req: &FormaPreviewRequest, res: &FormaPreviewResult) -> Markup` returns the inner content of `#atelier-preview-result` (no wrapper). The content is a `valid` badge, `forma_ir_sha256` (or `-` when `None`), `compiled_sql_units`, and a `<ul>` of `diagnostics`. Maud escapes all of it.
- Handoff to commit: On the zero-JS path, the re-rendered page shows the computed `forma_ir_sha256` in `#atelier-preview-result` next to a "Register this revision" hint. The author submits the pre-filled `atelier.register_revision` dialog once. On the `fetch` path, the server renders the dialog's textareas from the same submitted values on the next page load.

- [ ] **Step 5: Run tests, clippy, and `A7`/`A8` conformance checks to verify pass**

Run: `cargo test -p pgaaf-surface-web && cargo test -p pgaaf-conformance --test static_dag_and_purity a8_web_surface_has_zero_js_toolchain_artifacts && cargo clippy -p pgaaf-surface-web --all-targets -- -D warnings`
Expected: `test result: ok.` (satisfies Gate `G4`).

---

### Task 5: Dual-DSN `pgaaf-bin-dba-ops migrate apply-atelier` Deployment Pull and Forma Author-SQL Hardening ([`S-1035`](https://linear.app/s-a-c/issue/S-1035/add-dba-ops-migrate-apply-atelier-dual-dsn-deployment-pull))

**Files:**
- Modify: `crates/bin/dba-ops/Cargo.toml` (`uuid` dependency)
- Modify: `crates/bin/dba-ops/src/main.rs` (`main`, usage string, `cmd_migrate_apply`, new `apply_compiled_sql_units`, `parse_apply_atelier_args`, `compile_and_verify_atelier_revision`, `pick_release_revision`, `ensure_target_schema`, `cmd_migrate_apply_atelier`)
- Modify: `crates/forma/src/linter.rs`, `crates/forma/src/package.rs`, `crates/forma/src/ir.rs` (author-SQL hardening, with no public API change)
- Modify: `Cargo.lock` (the `uuid` dependency)
- Test: `crates/bin/dba-ops/src/main.rs` (`mod tests`), `crates/forma/src/{linter.rs,package.rs,ir.rs}` (`mod tests`)

**Interfaces:**
- Consumes: `pgaaf_forma::{FormaIR, FormaPackage, sha256_hex}`, `pgaaf_strata::connect_checked`, existing `is_safe_ident`.
- Produces (used by Task 6):
  - CLI command: `pgaaf-bin-dba-ops migrate apply-atelier --dsn <MIGRATION_DSN> --atelier-dsn <OPERATOR_MTLS_DSN> --project <UUID> (--revision <UUID> | --channel <CHANNEL>)`.
  - `ApplyAtelierArgs { pub dsn: String, pub atelier_dsn: String, pub project: Uuid, pub selector: RevisionSelector }`, `RevisionSelector::{Revision(Uuid), Channel(String)}`.
  - `parse_apply_atelier_args(args: &[String]) -> Result<ApplyAtelierArgs, String>`.
  - `compile_and_verify_atelier_revision(manifest_toml: &str, models_toml: &str, expected_sha256: &str) -> Result<FormaPackage, String>`.
  - `pick_release_revision(windows: &[(Uuid, String)], channel: &str) -> Result<Uuid, String>` requires exactly one `(revision_id, channel)` row for `channel`. Otherwise it returns `Err("no active release window on channel '{channel}'")` or `Err("ambiguous active release windows on channel '{channel}': {n} match")`.
  - `ensure_target_schema(project_target: Option<&str>, package_schema: &str) -> Result<(), String>` maps `None` to `Err("project has no target_schema")`. A mismatch maps to `Err("project target_schema '{t}' does not match package schema '{s}'")`.
  - Shared `async fn apply_compiled_sql_units(dsn: &str, schema: &str, package_sha256: &str, forma_ir_version: &str, core_sql_units: &[(String, String)]) -> Result<String, String>` (`forma_ir_version` is `FormaManifest.forma_ir_version`. "Core" units are every unit outside `04_migrations/`).
  - `crates/forma`: `pub(crate) fn is_bare_pg_type(s: &str) -> bool` plus the three hardened checks below.

- [ ] **Step 1: Write failing unit tests in `crates/bin/dba-ops/src/main.rs` and `crates/forma`**

Add tests in `crates/bin/dba-ops/src/main.rs` `mod tests`:
1. `parse_apply_atelier_args_validates_dual_dsn_and_mutually_exclusive_selector`:
   - Valid `--revision` and valid `--channel` return `Ok(ApplyAtelierArgs)`.
   - Missing `--dsn`, missing `--atelier-dsn`, missing `--project`, empty `--channel ""`, both `--revision` and `--channel`, neither selector, or invalid UUID return `Err`.
2. `compile_and_verify_atelier_revision_fails_closed_on_digest_mismatch_empty_reserved_or_3vl`:
   - Valid `forma/b3zl` TOML + matching SHA-256 returns `Ok(pkg)` with `>= 3` SQL units (`dba-ops` has no `pgaaf-decision-b3zl` dependency. Embed `B3ZL_IR_SHA256` as a test constant copied from `crates/decisions/b3zl/src/generated/mod.rs:6`. Task 6 asserts it live).
   - Empty `expected_sha256 = ""` returns `Err` (fail closed).
   - Tampered `expected_sha256` returns `Err` containing `"forma_ir_sha256 mismatch"` (Review Focus #5).
   - Reserved target schemas: `runtime`, `atelier`, `desk`, `public`, `migration_staging`, `information_schema`, and `pg_temp`. For each one:
     1. Rewrite `schema = "b3zl"` to `schema = "<reserved>"` in the manifest text.
     2. Compile the mutated manifest directly (`FormaIR::load_from_toml_strings` + `FormaPackage::compile_ir`) to obtain its real `package_sha256`.
     3. Call `compile_and_verify_atelier_revision` with that digest. Assert that `Err` contains `"reserved target schema"`.
     The digest check runs first. Passing the unmodified `B3ZL_IR_SHA256` would fail at the digest check and never reach the reserved branch. The invalid-identifier branch is defense in depth and unreachable through `FormaIR::validate`.
   - 3VL `LEFT JOIN` query returns `Err` in memory (failing closed before opening `--dsn`).
3. `pick_release_revision_and_ensure_target_schema_fail_closed`:
   - Zero rows -> `Err` containing `"no active release window"`.
   - Two rows on the channel -> `Err` containing `"ambiguous"`.
   - One row -> `Ok(revision_id)`.
   - `ensure_target_schema(Some("b3zl"), "inventory")` -> `Err` containing `"does not match"`.
   - `(None, "inventory")` -> `Err` containing `"no target_schema"`.
   - `(Some("inventory"), "inventory")` -> `Ok(())`.

In `crates/forma/src/{linter.rs,package.rs,ir.rs}` `mod tests`:
4. `forma_rejects_author_sql_breakouts`:
   - `lint_sql("query.x", "SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1")` yields a `ParseError` violation containing `"exactly one SQL statement"`.
   - `lint_check_expr("domain.x.check", "true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` yields the same.
   - `FormaPackage::compile_ir` rejects a `query.sql_body` of `INSERT INTO t VALUES (1)` with `"must be a single SELECT"`.
   - `FormaIR::validate` rejects `type = "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --"` with `"invalid pg_type"`.
   - A column `default = "0; DROP TABLE t"` fails `compile_ir` with `"exactly one SQL statement"`.
   - `is_bare_pg_type` accepts `text`, `uuid`, `numeric(12,2)`, `character varying (160)`, `timestamp with time zone`, `text[]`, and `tstzrange`, and rejects any string containing `;`, `-`, `'`, `"`, or `.`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-bin-dba-ops -p pgaaf-forma`
Expected: FAIL (`parse_apply_atelier_args`, `compile_and_verify_atelier_revision`, `pick_release_revision`, `ensure_target_schema`, and the `crates/forma` hardening are not defined).

- [ ] **Step 3: Harden `crates/forma`, extract `apply_compiled_sql_units`, and implement `cmd_migrate_apply_atelier` in `crates/bin/dba-ops/src/main.rs`**

- Harden `crates/forma` (no API change):
  - In `linter.rs::lint_sql`, after `Ok(stmts)`, push `LintViolation { kind: LintViolationKind::ParseError, context, detail: format!("expected exactly one SQL statement, found {}", stmts.len()) }` when `stmts.len() != 1`.
  - In `package.rs::compile_ir`, require each `query.sql_body` to parse to one `Statement::Query`. Otherwise return `ParseError` with ``query `{name}` sql_body must be a single SELECT``. Also extend the `lint_check_expr` loop to every `default`. That covers column, sidecar, and each `ParamDef` list: `QueryDef.params`, `QueryDef.returns`, `CommandDef.params`.
  - In `ir.rs::validate`, reject every `pg_type` that fails `is_bare_pg_type` (the regex in Global Constraints) with `"invalid pg_type"`. That covers domain, column, sidecar, and each `ParamDef` in `QueryDef.params`, `QueryDef.returns` (spliced into `RETURNS TABLE (…)`), and `CommandDef.params`.
- Add `uuid = "1"` to `[dependencies]` in `crates/bin/dba-ops/Cargo.toml` and update the CLI usage string in `main.rs` to document `migrate apply-atelier`.
- Factor the transactional PG 19 apply out of `cmd_migrate_apply` into `apply_compiled_sql_units`. The factored code covers Apply Gate 1 (`runtime.v_contract_realization` under `SET LOCAL ROLE pgaaf_migration_owner`), Apply Gate 2 (`plpgsql_check_function`), and the `runtime.schema_migrations` insert.
- Before `BEGIN;`, outside the DDL transaction, run the occupancy probe: `SELECT btrim(package_sha256) FROM runtime.schema_migrations WHERE schema_name = $1 ORDER BY migration_seq DESC LIMIT 1`. The probe has three outcomes.
  - A row equal to `package_sha256` short-circuits to `Ok(format!("dba-ops migrate apply ok: schema={schema} sha256={package_sha256} (already applied)"))` without executing any unit. `crates/forma` emits `CREATE DOMAIN` and entity `CREATE TABLE` without `IF NOT EXISTS`.
  - A row with a different digest fails closed with `Err(format!("schema '{schema}' is already deployed with package_sha256 {other}; in-place upgrades are deferred to M8.1"))`.
  - No row proceeds to the apply.
- The probe serves both `migrate apply --package DIR` and `apply-atelier`. Behavior change: `migrate apply --package DIR` re-runs of an already-recorded `package_sha256` now exit `0` with `(already applied)` instead of failing on duplicate DDL.
- In `compile_and_verify_atelier_revision`:
  - Reject an empty `expected_sha256`.
  - Compile in memory via `FormaIR::load_from_toml_strings` + `FormaPackage::compile_ir` (`ADR-044`).
  - Fail closed if `pkg.manifest.package_sha256 != expected_sha256`. Return `Err("forma_ir_sha256 mismatch: expected {expected}, compiled {computed}")`. `forma_ir_sha256` is identical to `package_sha256`.
  - Reject reserved target schemas: `runtime`, `atelier`, `desk`, `public`, `migration_staging`, `information_schema`, or the prefix `pg_`. Return `Err("reserved target schema '{schema}'")`.
  - Reject schemas that fail `is_safe_ident` with `Err("invalid target schema '{schema}'; use lowercase ASCII snake_case")`. This is defense in depth. `validate_ident` in `FormaIR::validate` already enforces that charset.
- `b3zl` and the other compiled `DomainModule` schemas are deliberately not reserved. The occupancy probe refuses a different digest for them, which keeps exact-SHA re-apply possible.
- Implement `cmd_migrate_apply_atelier`:
  1. Parse `ApplyAtelierArgs`.
  2. Connect to `--atelier-dsn` via `connect_checked` (never `SET LOCAL ROLE pgaaf_migration_owner` on this connection — relies on `A2` `SYSTEM_USER` `FORCE RLS`). Assert `NOT rolsuper AND NOT rolbypassrls` on `pg_catalog.pg_roles WHERE rolname = current_user` and fail closed if `pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')` is `true` (error string: `--atelier-dsn must be a non-superuser, non-bypassrls role that is not a member of pgaaf_migration_owner`).
  3. Fetch the project record via `atelier.get_project($1)` (`$1 = project_id`) and capture its `target_schema` (failing closed if absent).
  4. If `RevisionSelector::Channel(ch)`, read the active release windows with `SELECT rw.revision_id, rw.channel FROM atelier.list_releases() rw WHERE rw.project_id = $1 AND rw.channel = $2 AND rw.active_during @> pg_catalog.clock_timestamp()`. Bind `$1 = project_id`. `active_during` is `tstzrange`, which tokio-postgres cannot decode in this workspace. Therefore filter in SQL and select only `revision_id` and `channel`. Then call `pick_release_revision(&rows, &ch)`, which fails closed unless exactly one row matches (Review Focus #5).
  5. Query `manifest_toml`, `models_toml`, and `forma_ir_sha256` from `atelier.list_revisions($1)` (`$1 = project_id`) filtered by `WHERE revision_id = $2` (failing closed if absent). Run the project, release, and revision reads in one `REPEATABLE READ READ ONLY` transaction, then drop the read client.
  6. Run `compile_and_verify_atelier_revision(&manifest_toml, &models_toml, &forma_ir_sha256)?`, then `ensure_target_schema(project.target_schema.as_deref(), &pkg.manifest.schema)?`, in memory and before opening `--dsn`.
  7. Exclude `04_migrations/` units (`04_migrations/` holds four-phase sidecar scripts — `01_expand`, `02_backfill`, `03_converge`, `04_contract` — applied separately), sort the remaining units by `order`, map `(u.path.clone(), u.content.clone())`, and call `apply_compiled_sql_units`.
- Dispatch `migrate apply-atelier` in `main()`.

- [ ] **Step 4: Run tests, clippy, and kernel-package drift checks to verify pass**

Run:
```sh
cargo test -p pgaaf-bin-dba-ops -p pgaaf-forma \
  && cargo clippy -p pgaaf-bin-dba-ops -p pgaaf-forma --all-targets -- -D warnings \
  && cargo run -p pgaaf-forma --bin forma -- check --drift --manifest forma/ledgerdesk/forma.toml --out forma/dist --rust-out crates/decisions/ledgerdesk/src/generated/mod.rs --sql-bundle-out sql/kernel/03_ledgerdesk_reference.sql \
  && cargo run -p pgaaf-forma --bin forma -- check --drift --manifest forma/atelier/forma.toml --out forma/dist --rust-out crates/decisions/atelier/src/generated/mod.rs --sql-bundle-out sql/kernel/04_atelier_app.sql \
  && cargo run -p pgaaf-forma --bin forma -- check --drift --manifest forma/b3zl/forma.toml --out forma/dist --rust-out crates/decisions/b3zl/src/generated/mod.rs --sql-bundle-out sql/kernel/05_b3zl_app.sql
```
Expected: `test result: ok.` and zero drift for `ledgerdesk`, `atelier`, and `b3zl` (satisfies Gate `G5`).

---

### Task 6: Wave 5 PG 19 Tier 1 Conformance and Full Gate Verification ([`S-1036`](https://linear.app/s-a-c/issue/S-1036/add-wave-5-live-pg-19-tier-1-conformance-and-cross-surface-verification))

**Files:**
- Create: `crates/conformance/tests/wave5_interactive_atelier.rs`
- Modify: `.github/workflows/ci.yml` (Wave 5 conformance step)
- Test: `crates/conformance/tests/wave5_interactive_atelier.rs`

**Interfaces:**
- Consumes: Tasks 1–5 (`POST /web/apps/atelier/preview`, `GET /web/events?schema=`, `pgaaf_surface_tui::run_smoke`, `pgaaf-bin-dba-ops migrate apply-atelier`) and the `Wave4Env` bootstrap pattern (`crates/conformance/tests/wave4_consumer_apps.rs`). Wave 5 accepts the local `MockIdp`/ephemeral PG 19 harness duplication in `wave5_interactive_atelier.rs` to keep Task 6 file ownership disjoint.
- Produces: Executable Tier 1 live PG 19 proof for Gate `G6` (Steps 1–2). The task also produces workspace gate verification for `G7`–`G8` (Step 3).
- Harness prerequisite: Tier 1 defaults to `127.0.0.1:55432` and the standby to `55433` (`PGAAF_PRIMARY_DSN`/`PGAAF_STANDBY_DSN` override — `crates/conformance/src/lib.rs:16-23`). Start it with `docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait`.

- [ ] **Step 1: Write `crates/conformance/tests/wave5_interactive_atelier.rs`**

Include three `#[tokio::test(flavor = "multi_thread", worker_threads = 4)]` integration tests following the ephemeral PG 19 + `MockIdp` + `GatewayServer::start_with_required_schemas` harness pattern from `wave4_consumer_apps.rs`:
1. `wave5_web_atelier_preview_csrf_rbac_and_schema_scoped_sse`:
   - `POST /web/apps/atelier/preview` as `atelier_author` returns `200 OK` with the canonical SHA-256 for valid TOML and returns a 3VL diagnostic for `LEFT JOIN` TOML. As `atelier_viewer`, it returns `200 OK` (pins the `atelier.list_projects` RBAC coupling).
   - `POST /web/apps/atelier/preview` as `desk_viewer` returns `403 Forbidden`.
   - Cookie-authenticated `POST /web/apps/atelier/preview` without `Origin` returns `403 Forbidden`.
   - Mint the author JWT with roles `["atelier_author", "desk_operator", "b3zl_operator"]`. With these roles, the backend contract filter does not pre-drop `desk` and `b3zl` events. The route-level schema filter is what is under test. Open `GET /web/events?schema=atelier`. Run `desk.create_work_item`, then `b3zl.create_bead`, then `atelier.create_project`. Assert that no `event: app` and no `event: board` frame arrives before the `atelier` command. Assert that the first `event: app` arrives after it. Open `GET /web/events?schema=b3zl`, run `b3zl.create_bead`, and assert `event: app`. Cross-tenant: a JWT for a different `(tenant_id, app_instance_id)` runs `atelier.create_project`, and the first stream emits no frame.
   - Commit after preview: `POST /web/commands/atelier.register_revision` (form-encoded author session) with the previewed TOML, then `GET /v3/queries/atelier.list_revisions` returns a revision whose `forma_ir_sha256` equals the preview digest.
   - Hostile query `sql_body` that breaks out of `BEGIN ATOMIC … END`:
     - Body: `SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1`.
     - `POST /v3/commands/atelier.register_revision` for the project created above returns `400 Bad Request` and inserts zero `atelier.model_revision` rows.
     - `POST /web/apps/atelier/preview` with the same TOML returns `valid == false` with a diagnostic containing `exactly one SQL statement`.
2. `wave5_tui_smoke_supports_default_desk_and_non_desk_schema`:
   - Run `pgaaf_surface_tui::run_smoke` with `schema: None` (`desk`) and with `schema: Some("atelier".into())` against the live gateway, asserting `PGAAF_TUI_SMOKE_OK` and matching `active_schema`.
3. `wave5_dba_ops_apply_atelier_deploys_verified_revision_to_pg19_and_discover_surface`:
   - Bind the direct PG session:
     1. Connect to PG 19 as `pgaaf_direct_operator` and query `SELECT SYSTEM_USER`. It returns `<auth_method>:<identity>` for password auth and the bare identity under `trust` or `peer`. Seed the queried value.
     2. Seed that exact string into `runtime.principal_bindings.system_user_dn` on the admin (superuser) client. `pgaaf_direct_operator` has only `SELECT` on that table (`sql/kernel/02_runtime_schema.sql:67-68`, precedent `crates/conformance/tests/tier1_axioms.rs:386-400`).
     3. The binding maps the direct PG session to `(tenant_id, app_instance_id, principal_id)` under `A2` `FORCE RLS`.
   - Register the `inventory` fixture below as `atelier_author` (precedent `crates/conformance/tests/wave4_consumer_apps.rs:409-456, 504-518`), plus an active `release_window` on channel `"stable"` covering `clock_timestamp()`.

     ```toml
     # INVENTORY_MANIFEST_TOML
     [package]
     name = "inventory"
     schema = "inventory"
     forma_ir_version = "3.0"
     rust_crate = "crates/decisions/inventory"
     ```

     ```toml
     # INVENTORY_MODELS_TOML
     [entities.item]
     aggregate_head = true
     columns = [
       { name = "sku", type = "text" },
       { name = "stock", type = "integer", default = "0" },
     ]

     [entities.item.ledger]
     table_name = "item_fact"
     partition_interval = "yearly"
     partitions = [
       { suffix = "2026", from = "2026-01-01 00:00:00+00", to = "2027-01-01 00:00:00+00" },
       { suffix = "2027", from = "2027-01-01 00:00:00+00", to = "2028-01-01 00:00:00+00" },
     ]

     [queries.list_items]
     summary = "List inventory items in the active tenant and app instance."
     required_roles = []
     surface_visibility = ["cli", "http", "mcp", "web", "tui", "desktop-slint"]
     mcp_tier = "core"
     resource_key_columns = []
     params = []
     returns = [
       { name = "item_id", pg_type = "uuid" },
       { name = "sku", pg_type = "text" },
       { name = "stock", pg_type = "integer" },
       { name = "ledger_seq", pg_type = "bigint" },
     ]
     sql_body = """
     SELECT
         i.public_id,
         i.sku,
         i.stock,
         i.ledger_seq
     FROM inventory.item i
     ORDER BY i.created_at DESC
     """
     ```

     Embed both as constants in `wave5_interactive_atelier.rs`. Then run three commands:
     - `POST /v3/commands/atelier.create_project` with `{"slug":"inventory","title":"Inventory","target_schema":"inventory"}` -> `202`.
     - `POST /v3/commands/atelier.register_revision` with `{"project_id","version_label":"0.1.0","manifest_toml":INVENTORY_MANIFEST_TOML,"models_toml":INVENTORY_MODELS_TOML}` -> `202` with `forma_ir_sha256`.
     - `POST /v3/commands/atelier.publish_release` with `{"project_id","revision_id","active_during":"[2026-01-01 00:00:00+00,2027-01-01 00:00:00+00)","channel":"stable"}` -> `202`. The gateway casts the text to `tstzrange` (`crates/bin/gateway/src/registry.rs:637`).
   - Invoke `pgaaf-bin-dba-ops` via `Command::new(env!("CARGO")).args(["run", "-q", "-p", "pgaaf-bin-dba-ops", "--", "migrate", "apply-atelier", ...])`.
   - Assert `--channel missing` fails non-zero before mutating DB (Review Focus #5).
   - Assert three more negative spawns. Each exits non-zero and leaves the `runtime.schema_migrations` row count unchanged (Review Focus #5):
     - (i) `--atelier-dsn` = superuser DSN -> stderr contains `non-superuser`.
     - (ii) A second project whose `target_schema` is `catalog`, pointed at the `inventory` revision -> stderr contains `does not match`, before any `--dsn` connect.
     - (iii) `--project` = a project created in another tenant and app instance (a second `atelier_author` JWT) -> non-zero exit before any `--dsn` connect.
   - Run `--channel stable` for `inventory` and assert exit `0` + `dba-ops migrate apply ok: schema=inventory`, verify `runtime.schema_migrations` contains the `inventory` SHA-256, and verify `GET /v3/surface` exposes `inventory.*` contracts (`A5`). Re-run it and assert exit `0` with `(already applied)`.
   - `A4` negative and cross-surface visibility:
     - `POST /v3/queries/inventory.list_items` -> `404 Not Found`.
     - `GET /web/apps/inventory` -> `200 OK` with the inline uncompiled-schema banner.
     - As the gateway role, `SELECT runtime.discover_surface('<surface>', 3, 'all')` includes `inventory.list_items` for `<surface>` in `http`, `tui`, and `desktop-slint`.
   - Also register the `b3zl` revision (as Wave 4 does) and run `apply-atelier --project <b3zl project> --revision <b3zl revision id>`. Because `Wave4Env::start` pre-applies `05_b3zl_app.sql` and seeds `runtime.schema_migrations` with `B3ZL_IR_SHA256` (`crates/conformance/tests/wave4_consumer_apps.rs:218-232`), this run proves the `--revision` selector and the exact-SHA short-circuit only (exit `0`, `(already applied)`, no DDL re-executed). It does not prove a `b3zl` DDL apply — a declared deviation from the `b3zl` half of `0523` §4.5. `inventory` carries that proof. Then assert compiled `DomainModule` execution still passes: `POST /v3/commands/atelier.create_project` -> `202` and `GET /v3/queries/desk.list_work_items` -> `200`.

- [ ] **Step 2: Run Wave 5 live PG 19 conformance test**

Run: `cargo test -p pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1 --nocapture`
Expected: `test result: ok.` (satisfies Gate `G6`).

- [ ] **Step 2b: Wire the Wave 5 conformance step into CI**

In `.github/workflows/ci.yml`, directly after the Wave 4 step, add a step named `Run Wave 5 Interactive Atelier Conformance Matrix (0523)` running `cargo test --package pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1 --nocapture`. The test's nested `cargo run -p pgaaf-bin-dba-ops` builds inside the CI job.
Expected: the step passes in the headless job.

- [ ] **Step 3: Run full Wave 5 verification gates (`G7` and `G8`)**

Run from the workspace root (`PGaAF/main`). These gates need the PG 19 harness as well, because the first command runs every conformance suite. The `wave4_consumer_apps` target invocation runs only the `B3ZL` vocabulary-isolation test named after it, which satisfies `G6`'s vocabulary clause. The last line is the workstation-local ASD-STE100 prose-lint gate (`G8`) for 0523. Skip it in bare CI where the skill is absent.
```sh
cargo test -- --test-threads=1 \
  && cargo clippy --all-targets -- -D warnings \
  && cargo deny --exclude pgaaf-surface-desktop-slint check \
  && cargo deny check \
  && cargo test -p pgaaf-conformance --test wave4_consumer_apps wave4_b3zl_vocabulary_isolation_from_core \
  && python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md
```
Expected: All suites exit `0`, `licenses ok`, `0 violations`.

- [ ] **Step 4: Handoff (Git Write Gate)**

Do **not** commit or push automatically. Present changed files, executed verification results, and proposed `git add`/`git commit` commands for explicit operator approval.

Tracker closeout (`docs/agents/issue-tracker.md` §3): move `S-1031`–`S-1036` to `In Progress` before work starts and close each with a one-sentence decision comment.

Doc-sync before closing:
- Update `0523` §4.2 and ticket `S-1033` from `invoke-generic-command` to `run-generic-command` (Task 3).
- Note in `0513` §2.2 that `EventSource` now takes `?schema=` (Task 4).
- Update `.unlazy/wave5-interactive-atelier/GATES.md` (Task 6):
  - Add `crates/forma/src/{linter,package,ir}.rs`, `Cargo.lock`, and `.github/workflows/ci.yml` to the `OWNS` list.
  - Retitle `G1` to "…preview unit tests and the RBAC role predicate pass".
  - Note on `G6` that the Step 3 run of `wave4_b3zl_vocabulary_isolation_from_core` satisfies its vocabulary clause.
- Add `Schema Switcher`, `Forma Preview Seam`, and `Atelier Deployment Pull` (the three `0523` §2 terms) to `GLOSSARY.md`. Each entry must keep `wave4_b3zl_vocabulary_isolation_from_core` green.
- File the follow-up ticket to delegate `cli`, `mcp`, and `http` arg parsing to `pgaaf-foundation`.
