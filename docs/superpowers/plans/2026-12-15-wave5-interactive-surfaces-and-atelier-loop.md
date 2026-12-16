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

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Linear is operator-only. The executor of this plan makes no Linear write. Before each task, the operator moves its ticket to `In Progress` (`docs/agents/issue-tracker.md` §3). Do not run `git add`, `git commit`, or `git push` between tasks without explicit operator authorization, even when the sub-skill proposes commits.

**Goal:** Complete the interactive multi-app UX and live `Atelier` (schema and revision authoring app) deployment loop across `TUI`, `Desktop-Slint`, `Web`, `Gateway`, and `dba-ops`, preserving Axioms `A1`–`A8` and `B3ZL` (first-party consumer app) vocabulary isolation.

**Tech Stack:** Rust 2024 Cargo workspace with 18 headless `default-members` plus the GUI crate `pgaaf-surface-desktop-slint`, which `default-members` excludes. The stack also uses PostgreSQL 19, `axum` 0.8 + `maud` 0.27, `ratatui` + `crossterm`, and `slint` `~1.14.1` (`i-slint-backend-testing`). `pgaaf-forma` is `Forma`, a declarative TOML-to-SQL compiler. `pgaaf-strata` provides PostgreSQL 19 transport and pooled-connectivity helpers that use `tokio-postgres-rustls`. The `FORCE RLS` kernel lives in `sql/kernel`.

**Spec & References:** Wave 5 follows [0523 Wave 5 Design Decisions](../../05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md) and the [S-1038 Wave 5 Spec](https://linear.app/s-a-c/issue/S-1038/spec-wave-5-interactive-multi-app-surfaces-and-live-atelier-authoring). Supporting references: [0502 Axiom Core (`A1`–`A8`)](../../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md), [0513 Wave 2 Web and TUI](../../05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md), the [Coding Standards](../../../CODING_STANDARDS.md), the [Glossary](../../../GLOSSARY.md), and the [Wave 5 Gates (`G1`–`G8`)](../../../.unlazy/wave5-interactive-atelier/GATES.md).

> **Terms**
> - *Leaf Surface Crate*: a zero-DB-driver surface crate under `crates/surfaces/*` that depends only on `pgaaf-foundation` (`A7`). *Consumer app*: a first-party schema compiled as a `DomainModule` (`atelier`, `b3zl`). `desk` (`LedgerDesk`) is the *Reference Domain*, the zero-coupling schema that proves the axioms (`GLOSSARY.md`).
> - `DomainModule`: the trait a compiled first-party schema implements for the gateway (`crates/bin/gateway/src/registry.rs:41`). An implementation consists of generated Rust plus its `Decide` logic, registered in `DomainRegistry`. `desk`, `atelier`, and `b3zl` each have one. `A4` means execution through one. A schema without one is discoverable (`A5`) but not executable.
> - `SurfaceBackend`: the `#[async_trait]` in `pgaaf-foundation` that the in-process surfaces (`web`, `http`, `mcp`, `a2ui`) call. TUI and Desktop go through their `TuiClient`/`DesktopClient` HTTP wrappers (the "raw" methods) and never touch the trait.
> - `DiscoveryEnvelope` (`A5`): the versioned result of `discover_surface()` listing only contracts the caller's `FORCE RLS` roles can see. Each `operations[]` entry carries `contract_id`, `schema`, `primitive` (`command`, `query`, `event`, or `policy`), and `args` (`sql/kernel/02_runtime_schema.sql:260`).
> - `DiscoveryEnvelope::default_list_query(&self, schema) -> Option<&DiscoveredOperation>`: an existing method of `pgaaf-foundation` (`crates/foundation/src/lib.rs:109`), not a Wave 5 addition. It returns the schema's first zero-argument non-resource query, then its first zero-argument query, then its first non-resource query. It returns `None` when the schema has none. For `atelier` it is `atelier.list_projects`. For `desk` it is `desk.list_work_items`.
> - *Sidecar*: an entity attribute that lives in its own `migration_staging.<entity>__<attribute>` table (`SidecarDef`, `crates/forma/src/ir.rs:127-138`). Compiling a package that declares one also emits `04_migrations/<entity>__<attribute>_<phase>.sql` scripts.
> - Digests: `forma_ir_sha256` == `FormaPackage.manifest.package_sha256`, computed by `FormaPackage::compile_ir` over the canonical IR plus `COMPILER_VERSION` and never declared in TOML. `expected_sha256` on a preview request is the author's optional expectation (empty skips the comparison).
> - Causal token: the `(TLI, LSN)` watermark (`GLOSSARY.md`). `RawQueryResult.observed_token` carries it from the `X-Pg-Observed-Token` response header. `X-Pg-After-Token` is the request header that sends it back (`crates/foundation/src/lib.rs:16-18`).
> - Apply Gate 1 asserts `count(runtime.contract_metadata) == count(runtime.v_contract_realization)`. The view lists each contract next to its resolved function. An *orphan* is a contract row without one. Apply Gate 2 asserts `plpgsql_check_function` reports zero errors for `plpgsql` functions in `runtime` and the target schema. The non-superuser apply role gets the same rows as a superuser (measured on PG 19.0).
> - `Atelier` model: a project (with `target_schema`) owns revisions (TOML plus digest) and release windows (`active_during`, `channel`). Roles: `desk_viewer`/`desk_operator`, `atelier_viewer`/`atelier_author`, `b3zl_viewer`/`b3zl_operator`.
> - `docs/03-research/0304-v2-adr-survival-and-elimination-matrix.md` records the ADRs: `ADR-022` side-by-side `Atelier` self-upgrade, `ADR-032` machine-readable compatibility reports, `ADR-033` independent migration and rollback compatibility, `ADR-044` no `Forma` runtime service in `Strata` deployments.
> - `M7`: the Linear milestone for Wave 5. [`S-1026`](https://linear.app/s-a-c/issue/S-1026/wayfinder-map-wave-5-interactive-multi-app-surfaces-and-live-atelier): its Wayfinder map ticket and the parent of `S-1031`–`S-1036`. Initiative [`I-2`](https://linear.app/s-a-c/initiative/pgaaf-v3-axiomatically-strict-rust-postgresql-19-269e1b2f0a8f) holds them (`docs/agents/issue-tracker.md` §1). `M8` and `M8.1` are the two milestones after it.
> - `B3ZL`: the first-party consumer app in schema `b3zl` ([`0522`](../../05-architecture/0522-wave4-atelier-b3zl-design-decisions.md)). The repository does not expand the name.
> - *Atelier Deployment Pull*: `dba-ops migrate apply-atelier`. It reads a verified `Atelier` revision over an RLS-enforced connection and applies its DDL over a separate role.
> - *Strata deployments*: deployments that use `pgaaf-strata` for transport. `ADR-044` forbids requiring a `Forma` runtime service in them (`docs/03-research/0304-v2-adr-survival-and-elimination-matrix.md:181`). The plan keeps that rule: `apply-atelier` compiles in memory and starts no service.
> - *SQL unit*: one generated `.sql` file of a compiled package: `01_domains.sql`, `02_tables_rls.sql`, `03_routines_metadata.sql`, and any `04_migrations/*.sql` ([`0508` §5](../../05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md)).
> - Forma fields: `check` is a boolean SQL expression that becomes `CHECK (…)`. `generated_virtual` is a column's `GENERATED ALWAYS AS (…) VIRTUAL` expression. `default` is a column or parameter `DEFAULT`. `set_columns` is the `column -> SQL expression` map a command applies to its target row.
> - `pgaaf_migration_owner`: the `NOLOGIN` role that owns the kernel tables. `pgaaf_kernel_exec`: the `NOLOGIN` role that owns the generated `SECURITY DEFINER` command routines. Generated units switch to each with `SET LOCAL ROLE` (`crates/forma/src/codegen_sql.rs:96, 388`).
> - `pgaaf_strata::verify_schema_hash` compares the newest `runtime.schema_migrations` row for a schema with the digest compiled into the gateway. Gateway start fails when they differ (`crates/strata/src/lib.rs:285-317`).
> - `(tenant_id, app_instance_id, principal_id)`: the RLS and stream-scoping key. A tenant is the data-isolation boundary. An app instance is one deployment of the product for that tenant. A principal is one authenticated user or operator in it.
> - `tier` is the fourth `discover` argument and is `"all"` in Wave 5. `mcp_tier` (`core`, `extended`, `hidden`) is a per-contract visibility flag. Neither is *Tier 1*, the live-database conformance tier.
> - `--atelier-dsn <OPERATOR_DSN>`: the RLS-enforced read connection. It logs in as `pgaaf_direct_operator` with TLS through `connect_checked` (`sslmode=verify-full` off loopback). Client certificates are not required. `0523` §4.4 and `S-1035` name the value `<OPERATOR_MTLS_DSN>`. That difference is a declared deviation.
> - `POST /web/commands/{contract_id}`: the Web form route for cookie sessions (`crates/surfaces/web/src/router.rs:46`).
> - `/swarm`: the operator's parallel-dispatch command named in `0523` §5. `superpowers` subagents are the fallback.
> - `G7`: the full headless workspace test suite, the static `A4`/`A7`/`A8` DAG conformance, `clippy -D warnings`, and `cargo-deny`. `G8`: the STE lint of `0523`.
> - Axiom Core (`A1`–`A8`, `0502`):
>   - `A1`: PG 19 relational authority.
>   - `A2`: non-superuser fail-closed `FORCE RLS` + `SYSTEM_USER` separation.
>   - `A3`: append-only fact ledgers + `NOT NULL` domains.
>   - `A4`: pure Rust `Decide` + atomic commit + outbox.
>   - `A5`: live `pg_catalog` meta-circular `discover_surface()`.
>   - `A6`: monotonic `(TLI, LSN)` causal reads.
>   - `A7`: one-way state ownership, enforced as exact crate edges. Every `crates/surfaces/*` crate depends directly only on `pgaaf-foundation`, which depends directly only on `pgaaf-core-axioms`.
>   - `A8`: single-toolchain Rust + PG 19 headless partition.
> - *Principal Policy Epoch* (`policy_epoch`): the counter on each `runtime.principal_bindings` row. It starts at `1` (`sql/kernel/02_runtime_schema.sql:37`). `discover_surface()` returns the caller's `MAX(policy_epoch)` (`sql/kernel/02_runtime_schema.sql:462`). Each HTTP response echoes it in the `X-Pg-Policy-Epoch` header (`crates/foundation/src/lib.rs:21`, `crates/surfaces/http/src/router.rs:116`). A higher epoch on a later discovery closes the principal's long-lived streams (the eviction guard). No kernel routine raises it today. The only writer is the test `crates/conformance/tests/tier2_distributed.rs:406`.
> - *Seam N*: the six test seams of the `S-1038` spec. `Seam 1` is foundation and gateway. `Seam 6` is the live PG 19 conformance suite.
> - `REG`: `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f`, the local cargo registry source root. A citation into `REG` is outside the repository.

## Problem Statement

Wave 4 delivered first-party `Atelier` and `B3ZL` schemas on the gateway, but four interactive and operational gaps remain:

- **Hardcoded `desk` (`LedgerDesk`, default work-item app) surfaces:** `TUI` and `Desktop-Slint` bind `run_interactive`, `run_smoke`, and the desktop refresh loop to `desk`. Non-`desk` apps get no schema switching and no capability-gated command invocation, although the `TUI` already has `GenericAppView` and raw client helpers, which `Desktop-Slint` lacks (Task 3 adds them).
- **Unscoped Web SSE:** `GET /web/events` updates only `#board-region` and `#state-strip` for `desk`, leaving `/web/apps/{schema}` pages without live `app`-region refreshes. Any delta for the same tenant and app instance still injects the `desk` state strip into those pages today (`crates/surfaces/web/src/router.rs:525-579`).
- **No in-browser `Atelier` validation:** Authors cannot preview or 3VL-lint TOML revisions in Web before they commit them via `atelier.register_revision`. (`3VL`: SQL three-valued logic. `Forma` rejects constructs that can yield `NULL`, such as `OUTER JOIN` and `CASE` without `ELSE`.)
- **No live `Atelier` deployment pull:** `pgaaf-bin-dba-ops` applies only local package directories and cannot pull a verified `Atelier` revision or active release window directly from PostgreSQL 19.

## Non-Goals

- **No runtime-loaded `Decide` (pure Rust command validator) bypassing `A4`:** Gateway command and query execution stays bound to compiled `DomainModule`s (`desk`, `atelier`, `b3zl`).
- **No `M8` (`S-1027`, Wave 6 deep `B3ZL` expansion) or `M8.1` ([`S-1037`](https://linear.app/s-a-c/issue/S-1037/wayfinder-map-m81-atelier-self-upgrade-and-compatibility-reports-adr), `Atelier` self-upgrade) scope:** Derived `Atelier` SQL AST views, side-by-side self-upgrade (`ADR-022`), and compatibility/rollback reports (`ADR-032`/`033`) stay deferred. Specifically, `dba-ops migrate apply-atelier` supports **greenfield schema creation** and **exact-SHA idempotent re-apply** only. In-place v2 upgrades of already-deployed consumer schemas require expand/contract migrations deferred to `M8.1`.
- **No `TuiClient`/`DesktopClient` HTTP/SSE wrapper deduplication:** Keep the existing `TuiClient`/`DesktopClient` HTTP and `SseLineParser` wrappers separate in Wave 5. They live in different crates with disjoint ticket ownership (`desktop-slint` is a Wave 3 surface, [`0519`](../../05-architecture/0519-m5-wave3-implementation-decisions.md), `0502:58`). Merging them is a follow-up, like the sibling arg parsers below.
- **No JS build toolchain or DB drivers in Leaf Surface Crates:** Zero `package.json`, npm/Bun, or PostgreSQL drivers in `crates/surfaces/*`.
- **No new `crates/forma` APIs:** `FormaIR::load_from_toml_strings` and `FormaPackage::compile_ir` already exist. Wave 5 adds zero new public APIs to `crates/forma`. Task 5 only tightens the existing linter and IR validation (no signature or digest change).
- **No Wave 5 deduplication of sibling arg parsers:** `crates/surfaces/{cli,mcp,http}` keep their own `DiscoveredOperation::args` parsers and coercers (`cli::operation_arg_specs`, `cli::coerce_arg_value`, `mcp::operation_to_mcp_tool`, `http::openapi::parse_pg_args_to_json_schema`). They sit outside every Wave 5 ticket's owned paths. Delegating them to the `pgaaf-foundation` helpers is a follow-up ticket.
- **No undeploy path:** Wave 5 adds no `dba-ops` command that drops a schema or retracts a `runtime.schema_migrations` row. Removing a deployed schema is an operator-run SQL task.
- **No multi-line command arguments in `TUI` or `Desktop-Slint`:** the prompt input and the Slint `LineEdit` take one line. An argument that holds a TOML document is a Web-only path (`manifest_toml` of `atelier.register_revision`, `forma/atelier/models/atelier.toml:234`).

## Proposed Architecture

`crates/foundation` exposes a typed **Forma Preview Seam** (`SurfaceBackend::preview_forma_revision`, with a default `404` trait impl) plus five pure, transport-agnostic discovery and projection helpers shared by `TUI`, `Desktop-Slint`, and `Web`. `A7` requires every Leaf Surface Crate to depend directly only on `pgaaf-foundation`, so the seam lives in `crates/foundation`. `PgGatewayBackend` implements `preview_forma_revision` by enforcing `Atelier` RBAC through `atelier.list_projects`: it calls `verify_contract_roles` as a read-only `FORCE RLS` capability proxy for `atelier_viewer`/`atelier_author`, which avoids modifying `atelier`'s `FORMA_IR_SHA256` (pinned in `sql/kernel/04_atelier_app.sql`). It then commits the read-only transaction, explicitly drops the pooled DB client, and runs in-memory `pgaaf-forma` verification inside `tokio::task::spawn_blocking`.

`TUI` and `Desktop-Slint` add capability-gated **Schema Switcher** controls that default non-`desk` schemas to read-only live SSE views and reveal mutation controls only when `DiscoveryEnvelope` authorizes commands. `Web` parameterizes `GET /web/events?schema=<schema>` within the `2,048`-byte `INLINE_JS` budget and adds CSRF-protected `POST /web/apps/atelier/preview`, rendering `#atelier-preview-form` and `#atelier-preview-result` as siblings **outside** `#app-region` so `event: app` SSE swaps never overwrite unsaved TOML drafts. `dba-ops` adds dual-DSN `migrate apply-atelier` with in-memory compilation (`ADR-044`), separating `A2` `SYSTEM_USER` `FORCE RLS` reads from the `--dsn` login role's DDL applies (generated units `SET LOCAL ROLE pgaaf_migration_owner` themselves). Because `apply-atelier` is the first path that executes DDL an operator did not author, Task 5 also hardens `crates/forma` against author-controlled SQL breakouts.

### File Structure

Disjoint file ownership for parallel subagent execution (the operator's `/swarm` command or `superpowers` subagents). Tasks 2, 3, and 4 consume Task 1's shared foundation helpers. They run in parallel once Task 1 lands:

| Task / Ticket | Depends On | Owned Paths | Responsibility |
| --- | --- | --- | --- |
| Task 1 ([`S-1031`](https://linear.app/s-a-c/issue/S-1031/add-forma-preview-seam-in-foundation-and-gateway-with-atelier-rbac)) | None | `crates/foundation/src/lib.rs`, `crates/bin/gateway/src/{registry.rs,backend.rs}` | **Forma Preview Seam** DTOs/trait, shared pure surface helpers, and `PgGatewayBackend` `Atelier` RBAC + `spawn_blocking` preview |
| Task 2 ([`S-1032`](https://linear.app/s-a-c/issue/S-1032/wire-capability-gated-tui-schema-switcher-and-smoke-mode)) | Task 1 | `crates/surfaces/tui/src/{ui.rs,client.rs,lib.rs}`, `crates/bin/cli/src/main.rs` | Capability-gated TUI **Schema Switcher**, `[c]` prompt, schema-filtered SSE, `--schema` CLI & smoke |
| Task 3 ([`S-1033`](https://linear.app/s-a-c/issue/S-1033/add-capability-gated-desktop-slint-schema-switcher-in-a8-gui-lane)) | Task 1 | `crates/surfaces/desktop-slint/ui/app.slint`, `crates/surfaces/desktop-slint/src/{lib.rs,client.rs,bin/pgaaf-desktop.rs}` | Capability-gated Desktop-Slint **Schema Switcher**, `GenericRowView`, raw client calls, `A8` GUI tests |
| Task 4 ([`S-1034`](https://linear.app/s-a-c/issue/S-1034/add-schema-scoped-web-sse-refresh-and-in-browser-atelier-toml-preview)) | Task 1 | `crates/surfaces/web/src/{router.rs,views.rs,lib.rs}` | Schema-scoped `GET /web/events?schema=`, `*_toml` `<textarea>`, `POST /web/apps/atelier/preview`, `2,048`-byte JS cap |
| Task 5 ([`S-1035`](https://linear.app/s-a-c/issue/S-1035/add-dba-ops-migrate-apply-atelier-dual-dsn-deployment-pull)) | None | `crates/bin/dba-ops/Cargo.toml`, `crates/bin/dba-ops/src/main.rs`, `crates/forma/src/{linter.rs,package.rs,ir.rs}`, `Cargo.lock` | Dual-DSN `migrate apply-atelier`, shared idempotent transactional apply helper, guardrails & SHA-256 fail-closed check, Forma author-SQL hardening |
| Task 6 ([`S-1036`](https://linear.app/s-a-c/issue/S-1036/add-wave-5-live-pg-19-tier-1-conformance-and-cross-surface-verification)) | Tasks 1–5 | `crates/conformance/tests/wave5_interactive_atelier.rs`, `.github/workflows/ci.yml`, `docs/05-architecture/{0523-wave5-interactive-surfaces-and-atelier-loop-decisions,0513-wave2-hypermedia-web-ui-and-ratatui-tui,0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations}.md`, `GLOSSARY.md`, `.unlazy/wave5-interactive-atelier/GATES.md` | PG 19 Tier 1 (live-database integration) conformance (`G6`), workspace gate verification (`G7`–`G8`), and CI wiring for the Wave 5 suite |

Gate ownership: `G1` ← Task 1 · `G2` ← Task 2 · `G3` ← Task 3 · `G4` ← Task 4 · `G5` ← Task 5. Task 6 owns `G6` (Steps 1–3 live proof, Step 6 vocabulary clause) and `G7`–`G8` (Step 6).

## Global Constraints

- **Axiom Core (`A1`–`A8`, `0502`):** see the axiom list under *Terms* above.
- **Uncompiled `A5` schema handling:** Freshly `apply-atelier`-deployed schemas appear in `discover_surface()` (`A5`).
  - In `TUI`, `Desktop-Slint`, or `Web`, selecting a discovered schema that lacks a compiled `DomainModule` (`A4`) must display an inline status/error message. That selection must not panic or enter an SSE refresh loop.
  - Invoking a discovered command on that schema must likewise surface the gateway `404` without panicking or tearing down the session. The plan accepts an idle SSE stream on an uncompiled schema as an `A4`/`A5` trade-off.
  - A freshly deployed package is invisible to `web`, `tui`, and `desktop-slint` unless its TOML lists them in `surface_visibility`. The default is `cli`, `http`, `mcp` (`crates/forma/src/ir.rs:246-248`).
- **Axiom `A7` exact edges (`static_dag_and_purity.rs`):** Every `crates/surfaces/*` crate must depend directly only on `pgaaf-foundation`, and `pgaaf-foundation` must depend directly only on `pgaaf-core-axioms`. Zero PG drivers (`tokio-postgres`, `deadpool-postgres`, `postgres`, `sqlx`, `diesel`, `libpq-sys`, `pq-sys`) in `crates/core-axioms`, `crates/surfaces/*`, `crates/foundation`, `crates/forma`, `crates/bin/cli`, or `crates/decisions/*`.
- **Axiom `A8` headless partition (`0502`, `0513`):** `pgaaf-surface-desktop-slint` stays excluded from root `Cargo.toml` `default-members`. Zero JS toolchain artifacts (`package.json`, `pnpm-lock.yaml`, `bun.lock`, `node_modules`) under `crates/surfaces/web`.
- **Web inline JS budget & preview bounds (`0513` §2.2):**
  - `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES` (`2,048` bytes), with zero-JS HTML `<form method="post">` fallback on all mutations and `Atelier` preview.
  - Render `#atelier-preview-form` and `#atelier-preview-result` outside `#app-region`. (`0513` §6 names `#board-region` and the create `<dialog>`. `#app-region` is a Wave 4 element.) Branch on `r.ok` in `INLINE_JS`. Write non-`2xx` preview responses via `textContent` (never `innerHTML`).
  - Cap `POST /web/apps/atelier/preview` request bodies at `256 KiB` and run in-memory `pgaaf-forma` compilation inside `tokio::task::spawn_blocking` after dropping the pooled DB client.
- **Zero `B3ZL` vocabulary leakage (`wave4_b3zl_vocabulary_isolation_from_core`):** Never place `b3zl`, `bead`, `beads`, `lattice_link`, or `warp_window` in `GLOSSARY.md` or any `.rs` file under `crates/{core-axioms,forma,strata,foundation,surfaces}`. Use neutral schema names (`catalog`, `inventory`) in surface tests (`forma/b3zl` fixtures remain permitted in `gateway`, `dba-ops`, and `conformance`).
- **Stream RBAC (`CODING_STANDARDS.md` §1):** Keep per-subscriber filtering by `(tenant_id, app_instance_id)` and `FORCE RLS`-visible contracts in `PgGatewayBackend::spawn_scoped_event_receiver`. `CODING_STANDARDS.md` §1 also requires exact *Principal Policy Epoch* matching on long-lived streams. The implemented mechanism is the eviction guard: a higher epoch for the same principal closes the stream immediately (`crates/bin/gateway/src/backend.rs:298`, `crates/foundation/src/lib.rs:469-472`). `EventNotification` carries no `policy_epoch` field. Wave 5 changes none of this.
- **Draft preservation across live refreshes:**
  - TUI: `command_prompt` lives on `TuiState`, so a rebuild never discards it. While it is `Some`, a delta updates `causal_token` and `sse_status` only and skips the view rebuild.
  - Desktop: while `show_command_bar` is true, the refresh helper never syncs `command-payload-json`, `selected-command`, or `discovered-commands` (Task 3).
  - Web: `#atelier-preview-form` and `#atelier-preview-result` sit outside `#app-region` (Task 4).
- **`dba-ops` isolation (`A2`, `ADR-044`):**
  - Delegate TLS enforcement on both `--dsn` and `--atelier-dsn` to `pgaaf_strata::connect_checked` (`sslmode=verify-full` for non-loopback, permitting loopback Tier 1 tests).
  - Assert `NOT rolsuper AND NOT rolbypassrls` on `pg_catalog.pg_roles WHERE rolname = current_user` and reject `pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')` on `--atelier-dsn` before reading `Atelier` revisions under `SYSTEM_USER` `FORCE RLS` (error string: `--atelier-dsn must be a non-superuser, non-bypassrls role that is not a member of pgaaf_migration_owner`).
  - Reject reserved target schemas (`runtime`, `atelier`, `desk`, `public`, `migration_staging`, `information_schema`, `pg_*`) and invalid SQL identifiers (`is_safe_ident`), and assert `atelier.get_project($1).target_schema == pkg.manifest.schema` before opening the migration transaction.
  - Refuse an occupied `target_schema`: its newest `runtime.schema_migrations` row carries a different `package_sha256`. Decide this under a per-schema `pg_advisory_xact_lock` inside `BEGIN;` before executing any DDL unit (rolling back cleanly on refusal or exact-SHA short-circuit). This probe, not the reserved list, covers `b3zl`, which keeps exact-SHA re-apply possible.
  - Apply DDL only via `--dsn`. For `apply-atelier`, that is a non-superuser, non-bypassrls login role that is a member of both `pgaaf_migration_owner` and `pgaaf_kernel_exec`, with `INHERIT`. An injected `RESET ROLE;` would otherwise run as a superuser session. Generated units `SET LOCAL ROLE` themselves, and `pgaaf_migration_owner` is `NOLOGIN` (`sql/kernel/01_roles_and_extensions.sql:18`).
    - The role also needs `CREATE` on the target database. An administrator grants it once: `GRANT CREATE ON DATABASE <db> TO <apply login>`. The kernel grants no database privilege.
    - Each statement that runs as the session role needs one privilege. PG 19.0 measurements back each line:
      1. `CREATE SCHEMA IF NOT EXISTS … AUTHORIZATION pgaaf_migration_owner` needs `CREATE` on the database and membership in `pgaaf_migration_owner` (unit 01, `crates/forma/src/codegen_sql.rs:81-89`). Without the grant it fails with `permission denied for database`.
      2. `GRANT USAGE ON SCHEMA …` and `GRANT CREATE` / `REVOKE CREATE ON SCHEMA …` need the owner privileges of `pgaaf_migration_owner` through `INHERIT` (`crates/forma/src/codegen_sql.rs:90-95, 387, 400-403`). With `NOINHERIT` they fail with `permission denied for schema`.
      3. `SET LOCAL ROLE pgaaf_kernel_exec` needs membership in `pgaaf_kernel_exec` (`crates/forma/src/codegen_sql.rs:388`). Without it the apply fails with `permission denied to set role`.
      4. `INSERT INTO runtime.schema_migrations` needs the owner privileges of `pgaaf_migration_owner` through `INHERIT`. With `NOINHERIT` it fails with `permission denied for schema runtime`.
      Membership in `pgaaf_kernel_exec` alone fails on the first statement with `must be able to SET ROLE`.
  - Operator prerequisite: the `--atelier-dsn` session must already be bound in `runtime.principal_bindings`. Without that binding, every Atelier read returns zero rows under `FORCE RLS`. Wave 5 adds no binding command.
    - *Login role.* `--atelier-dsn` logs in as `pgaaf_direct_operator`, the operator login role (`sql/kernel/01_roles_and_extensions.sql:49-58`). It holds `EXECUTE` on `atelier.get_project`, `atelier.list_releases`, and `atelier.list_revisions` (`sql/kernel/04_atelier_app.sql:169, 223, 251`). It needs no `atelier_*` role membership: the three functions filter rows by tenant and app instance only.
    - *Writer.* The only write policy of the table is for `pgaaf_migration_owner` (`sql/kernel/02_runtime_schema.sql:61-66`). An administrator runs the statement as that role or as a superuser. The harness admin client is a superuser.
    - *Statement.* `INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) VALUES ($1, $2, $3, $4, '{}'::text[]) ON CONFLICT (system_user_dn) DO UPDATE SET tenant_id = EXCLUDED.tenant_id, app_instance_id = EXCLUDED.app_instance_id`.
    - *Inputs.* `$1`–`$3` are the deploying `tenant_id`, `app_instance_id`, and `principal_id`. They are the claims that the IdP token of a deploying principal carries. `$4` is `SELECT SYSTEM_USER` on the `--atelier-dsn` session. Under password auth it is `<auth_method>:<role>`, for example `scram-sha-256:pgaaf_direct_operator`. It is `NULL` under `trust`, so that session must use password auth.
    - *Context.* For direct sessions, `runtime.current_tenant_id()` and `runtime.current_app_instance_id()` read this binding (`sql/kernel/02_runtime_schema.sql:70-109`). The Tier 1 precedent is `crates/conformance/tests/tier1_axioms.rs:386-400`.
- **Author-controlled SQL hardening (`A2`):** `apply-atelier` is the first path that executes DDL an operator did not author. `atelier_author` can register and publish, and SHA-256 proves integrity, not approval. Before compile, `crates/forma` must place every IR string field that reaches generated SQL in one validation class and reject every raw-field breakout:
  - *Identifier class.* The field passes `validate_ident`. Wave 5 adds `column.domain` (each `.`-separated part), `query.params[].name`, and `query.returns[].name`.
  - *Token and literal class.* `pg_type` passes the `is_bare_pg_type` check (Task 5 Step 3). The string holds only lowercase ASCII letters, digits, `_`, space, comma, parentheses, and brackets. It also parses as exactly one data type: `SELECT CAST(NULL AS <pg_type>)` is one `Statement::Query` with one projection, `CAST(NULL AS …)`. A column constraint inside a type string, such as `text default now`, fails. `ledger.partitions[].suffix` is a non-empty `[a-z0-9_]+` string. `partitions[].from` and `.to` are 10 to 25 bytes from digits, `-`, `:`, `+`, and space. `outbox_intent_type` is one or more identifier tokens joined by `.`.
  - *SQL expression class.* `query.sql_body`, `check`, `generated_virtual`, `set_columns` values, and `default`. Each parses into exactly one statement that consumes the whole input. Each holds no dollar-quote opener (`$$` or `$tag$`, including non-ASCII tag bytes). `query.sql_body` must be a `Statement::Query`. Every single-expression field (`check`, `generated_virtual`, `set_columns` values, `default`) must also have no trailing semicolon and parse under `SELECT <expr>` as one unnamed projection with no `WITH`, `FROM`, `WHERE`, `GROUP BY`, `HAVING`, `ORDER BY`, `LIMIT`, `OFFSET`, `FETCH`, `INTO`, `DISTINCT`, `WINDOW`, or lock clauses. Task 5 Step 3 names the call site of each field.
  - *Escaped literal class.* `summary`, `required_roles[]`, `surface_visibility[]`, and `resource_key_columns[]`. The generator already escapes them (`escape_sql_literal`, `format_pg_text_array`).
  - A table-driven test injects three breakout payloads into every field of the first three classes. `FormaIR::validate` or `FormaPackage::compile_ir` must reject each pair.
- **Code hygiene & CI gates:** `#![forbid(unsafe_code)]` at 17 crate roots. `crates/surfaces/rex` and `crates/surfaces/desktop-slint` use `#![deny(unsafe_code)]` around isolated `#[allow(unsafe_code)]` items (`crates/surfaces/rex/src/lib.rs:1`, `crates/surfaces/rex/src/hygiene.rs:96`, `crates/surfaces/desktop-slint/src/lib.rs:5`). Wave 5 adds no `unsafe` code. Gates: `cargo clippy --all-targets -- -D warnings`, and `cargo deny --exclude pgaaf-surface-desktop-slint check && cargo deny check`.
- **Git write gate:** Do not run `git add`, `git commit`, or `git push` without explicit operator authorization.

## Alternatives Considered

Summary of chosen and rejected options from [0523 §4](../../05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md#4-locked-decisions), plus the plan-level choices (rows labelled `(plan)`):

| Seam | Chosen | Rejected Alternatives & Why |
| --- | --- | --- |
| TUI (`q1`) | Capability-gated `A+B` (read-only default + conditional `[c]` command prompt) | Always-visible `[c]` exposes unused mutation controls to viewers. Read-only mode leaves the authoring loop incomplete. Replacing `LedgerDesk` breaks Wave 2 tests. |
| Desktop-Slint (`q2`) | Additive `LedgerDeskWindow` (`A+B`: read-only default + collapsible command bar) | Always-visible command bar exposes unused mutation inputs to viewer roles. A dynamic Slint form builder increases layout fragility. |
| Web Preview (`q3`) | `SurfaceBackend` **Forma Preview Seam** | Direct `pgaaf-forma` dep in `web` violates `A7` exact edges. PG `atelier.preview_revision` cannot run `pgaaf-forma` in PL/pgSQL. |
| `Atelier` preview RBAC (`q3`) | `verify_contract_roles("atelier.list_projects")` under `FORCE RLS` | A hard-coded `auth.roles` check drifts from `runtime.contract_metadata` and bypasses the live contract's `required_roles`. |
| Preview lint failure (`q3`) | `200 OK` with `valid: false` | A `422` would force the zero-JS path to render a problem document instead of the diagnostics. |
| `dba-ops` Pull (`q4`) | Dual-DSN `apply-atelier` (`--atelier-dsn` + `--dsn`) | Adding `reqwest` widens privileged binary attack surface. Two-step disk export requires manual export and temp-file cleanup. |
| Occupied schema (`q4`) | Occupancy probe under per-schema `pg_advisory_xact_lock` inside `BEGIN;` before any DDL unit | Collision-based rollback lets a disjoint-name package commit and poison `runtime.schema_migrations`. An unlocked pre-`BEGIN;` probe leaves a concurrent TOCTOU window. |
| Author-DDL safety (`q4`) | Compile-time validation classes + full-input parse + non-superuser `--dsn` | PostgreSQL-side validation cannot run `pgaaf-forma`. A post-DDL catalog fence needs a snapshot and diff of five system catalogs (deferred to `M8.1`). Deferring `apply-atelier` to `M8.1` leaves the authoring loop without a deployment proof. |
| Gateway Scope (`q5`) | Compiled `DomainModule` (`A4`) + live `discover_surface()` (`A5`) | Generic SQL executor bypasses pure Rust `Decide` (`A4`). Hiding deployed schemas breaks `A5`. |
| Command-list order (plan) | Lexicographic headers and `contract_id`-sorted commands | First-seen order follows row order and differs between surfaces. |
| `[c]` on `desk` (plan) | One prompt for every schema | A `desk` exemption needs a second dispatch path in the event loop. |
| Preview body (plan) | `application/x-www-form-urlencoded` only | A JSON body needs a second `INLINE_JS` branch and a second extractor path. |
| Apply scope (plan) | Occupancy probe and role assertions on `apply-atelier` only | A change to `migrate apply --package DIR` has no ticket and no test. |

### Declared Deviations from the Tickets and `0523`

- `S-1031` and `S-1038` Seam 1 ask for a gateway unit test of `403 Forbidden`. `verify_contract_roles` is a PostgreSQL query (`crates/bin/gateway/src/backend.rs:191-231`). Task 1 unit-tests the role predicate `registry::roles_allow`. Task 6 test 1 proves the `403` live.
- `0523` §4.3 names `verify_atelier_revision_forma`. It is a free function (`crates/bin/gateway/src/registry.rs:407`), not a method of `AtelierDomainModule` as `S-1031` says. Task 1 adds `preview_atelier_revision_forma`, and both share one internal helper.
- `S-1033` names the callback `invoke-generic-command`. The plan uses `run-generic-command` (Task 3).
- `S-1035` owns `crates/bin/dba-ops/**`. Task 5 also updates `Cargo.lock` (for `dba-ops`'s `uuid` dependency) and hardens `crates/forma/src/{linter.rs,package.rs,ir.rs}`, because the compiler is where author SQL must stop.
- `S-1036` owns `crates/conformance/tests/wave5_interactive_atelier.rs`. Task 6 also wires `.github/workflows/ci.yml` and performs the doc-sync.
- `S-1034` and `0523` `q3` do not mention stream termination on `401`/`403`/`409`. Task 4 adds it, and a route test pins it.
- `0523` §4.5, `b3zl` half: Task 6 test 3 proves the exact-SHA short-circuit only.
- `0523` §4.4 and `S-1035` name the second DSN `<OPERATOR_MTLS_DSN>`. The plan uses `<OPERATOR_DSN>`, and `connect_checked` makes client certificates optional (`crates/strata/src/lib.rs:148-150, 233-235`). Doc-sync: Task 6 Step 5 updates `0523` §4.4. Operator decision: accept the relaxation, or require client certificates before Task 5 starts.
- `S-1036` item 3 names `pgaaf tui --smoke --schema <schema>`. Task 6 test 2 calls `run_smoke` directly. A CLI parser unit test covers the flag.

Operator action before execution: add a one-line scope note to `S-1031`, `S-1033` (`run-generic-command`), `S-1035` (`<OPERATOR_DSN>`), and `S-1036` in Linear. Linear is operator-only (preamble).

## Risks & Mitigations

| Risk / Limit | Scope & Impact | Mitigation / Operational Ceiling |
| --- | --- | --- |
| **Web SSE DB fan-out** | Inherited from Wave 2 (`crates/surfaces/web/src/router.rs`): each coalesced 50 ms delta batch runs `discover_surface()` + `execute_query()` per connected Web subscriber (`2N` read-only transactions). | Schema-prefix filtering drops unrelated deltas before querying. Wave 5 adds no subscriber cap or shared-cache fan-out beyond existing Wave 2 behavior. Each subscriber's query holds one connection of the configurable `pool_size` (`crates/bin/gateway/src/lib.rs:43`). |
| **Preview CPU concurrency** | `POST /web/apps/atelier/preview` runs in-memory `pgaaf-forma` compilation on Tokio's blocking pool for authenticated `atelier_viewer`/`atelier_author` principals. | Cap request bodies at `256 KiB` and drop the pooled DB client before `spawn_blocking`. Wave 5 relies on Tokio's default blocking pool with no custom semaphore. The `256 KiB` cap is below the axum default body limit of `2,097,152` bytes that applies to `/v3/commands` (`REG/axum-core-0.5.6/src/extract/default_body_limit.rs:127-128`). A larger revision can be registered but not previewed. |
| **Greenfield / exact-SHA `apply-atelier` ceiling** | `crates/forma` emits `CREATE DOMAIN` and entity `CREATE TABLE` without `IF NOT EXISTS`, and `runtime.schema_migrations` is unique on `package_sha256` only, not on `schema_name`. | Wave 5 supports greenfield creation and exact-SHA idempotent re-apply only. The occupancy probe refuses a different-SHA revision for an occupied schema inside `BEGIN;` under a per-schema `pg_advisory_xact_lock`, rolling back before executing any DDL unit. Collision-based rollback alone is insufficient. Three kinds of core-unit statement collide: plain `CREATE DOMAIN` (`crates/forma/src/codegen_sql.rs:101`), `CREATE TABLE` (`:160, 245, 292`), and the temporal foreign-key `ALTER TABLE … ADD CONSTRAINT` (`:139-144`). A package with disjoint object names would commit and append a newer `runtime.schema_migrations` row. `verify_schema_hash` reads that row first and fails the next gateway start. |
| **Sidecar-declaring revisions** | A revision whose package emits `04_migrations/*` units (`crates/forma/src/codegen_sql.rs:34-46`) would record a `runtime.schema_migrations` row after its core units alone. | `apply-atelier` fails closed before `--dsn` when the package holds one `04_migrations/` path. A unit test pins it. Sidecar packages wait for `M8.1`. |
| **Wide-schema rendering** | Arbitrary non-`desk` schemas can expose more columns than a narrow terminal or Slint window width. | ratatui `Table` clips each cell to its `Constraint::Fill(1)` column width, so wide schemas truncate cell text at its column edge without overflowing adjacent cells. Wave 5 adds no column compaction. Task 2 Step 1 pins a `60x20` render of an 8-column `catalog` view. Task 3 Step 3 adds cell text elision (`overflow: elide`) on Slint header and row cells. No automated test asserts the rendered elision. Inspect wide cells in the GUI lane. |
| **`atelier.list_projects` RBAC coupling** | Preview RBAC proxies through `atelier.list_projects` to preserve `atelier`'s pinned `FORMA_IR_SHA256` (`sql/kernel/04_atelier_app.sql`). | Changing `atelier.list_projects` role grants alters preview access. Pin this invariant in the Task 6 live conformance tests. |
| **Author-controlled DDL in `apply-atelier`** | This command is the first path that executes DDL an operator did not author. Author and approver are the same `atelier_author` role. SHA-256 is integrity, not approval. | Forma places every IR string field in a validation class and rejects breakouts at compile (Task 5). A table-driven test covers each field of the identifier, token, and expression classes. The operator still selects `--project` and `--channel` explicitly. Wave 5 defers signed revisions, a separate approver role, and a post-DDL catalog fence to `M8.1`. |
| **Direct-operator binding ceiling** | `runtime.principal_bindings.system_user_dn` is `UNIQUE`, so one operator login maps to one tenant and app instance. | Cross-tenant deploys require a rebinding write by an administrator before `apply-atelier`. |
| **Residual author-DDL surface** | The validation classes cover the IR string fields listed in Task 5 Step 3. A splice point added later needs a class and a test row. | Code review checks each new IR field against the class list. Function calls inside expressions and `sql_body` pass the gate. `query.sql_body` runs later as `pgaaf_gateway_role` inside a read-only transaction (`crates/bin/gateway/src/backend.rs:412-436`), where PostgreSQL rejects writes from data-modifying CTEs (`WITH … AS (INSERT …)`) or `SELECT … INTO` (measured on PG 19.0). `CommandDef.set_columns` runs inside `SECURITY DEFINER` routines owned by `pgaaf_kernel_exec` (`crates/forma/src/codegen_sql.rs:1151, 1340`) in read-write transactions (unreachable via gateway HTTP/Web without a compiled `DomainModule` under `A4`, though directly callable by `pgaaf_gateway_role`). `default`, `check`, and `generated_virtual` run during DDL/DML writes. Signed revisions, a separate approver role, and a catalog fence stay in `M8.1`. |
| **Compiler-version skew** | `package_sha256` covers `COMPILER_VERSION` plus the IR, not the emitted SQL (`crates/forma/src/ir.rs:9`, `:594-601`). A gateway and a `dba-ops` from builds with different `COMPILER_VERSION` values disagree on a stored revision. | The mismatch fails closed as `forma_ir_sha256 mismatch`. Ship both binaries from one workspace build. |

## Review Focus

1. **Cookie-authenticated `POST /web/apps/atelier/preview` CSRF & non-`Atelier` RBAC:** Missing or mismatched `Origin`/`Host` on cookie auth must fail closed with `403 Forbidden` via `verify_same_origin` without running the preview. Principals lacking `atelier_viewer`/`atelier_author` must receive `403 Forbidden` without invoking `pgaaf-forma`. *(Pinned in Tasks 1, 4, and 6: role-predicate unit test, route-level CSRF and RBAC tests, live PG 19 RBAC.)*
2. **Viewer principal selecting a schema with zero authorized commands in TUI or Desktop-Slint:** Render the read-only table (Desktop: Task 3 Step 3 adds elision). Hide the `[c]` hint / collapsible command bar, and ignore `[c]` keypresses without panic or error. *(Pinned in Tasks 2 and 3: `render_generic_app` and `render` omit the hint, and `TuiState::open_command_prompt` and `DesktopState::toggle_command_bar` leave the controls closed.)*
3. **Cross-schema SSE delta on the multiplexed `"all"` stream.** TUI/Desktop receive it on `GET /v3/events/all`. Web receives it on the server-filtered `GET /web/events?schema=`. The active view is `#app-region` on Web and the active table on TUI and Desktop-Slint. A delta from an unrelated schema must not overwrite that view or trigger a list re-query. *(Pinned at the predicate and route level in Tasks 2, 3, and 4: `sse_refresh_decision`, `sse_matches_active_schema`, and the `/web/events?schema=` route test. Task 6 test 2 pins live TUI delta delivery for `atelier`. The event-loop wiring in `run_interactive` and `pgaaf-desktop.rs` has no automated test.)*
4. **TUI `[c]` command prompt `Esc` cancellation, key capture, or coercion failures:** While the prompt is open, `q` types into the input instead of quitting. `Esc` sets `command_prompt = None` without quitting the TUI or dispatching. Coercion failures must display an inline status error and leave state unchanged. *(Pinned in Task 2.)*
5. **`pgaaf-bin-dba-ops migrate apply-atelier` fail-closed cases.** The pre-transaction cases are SHA-256 mismatch, empty digest, reserved or mismatched target schema, a privileged `--atelier-dsn`, and a missing or ambiguous active `--channel` release window. Each pre-transaction case must fail closed before opening the migration transaction on `--dsn`. An occupied target schema with a different SHA must fail closed inside `BEGIN;` under `pg_advisory_xact_lock`, rolling back cleanly before executing any DDL unit. Every case leaves zero partial DDL and zero new `runtime.schema_migrations` rows. A revision must also fail closed at compile. One cause is a raw SQL field that is not exactly one fully consumed statement. Another cause is a string outside its validation class. *(Pinned in Tasks 5 and 6: `occupancy_outcome` covers the ledger outcomes, and Task 6 test 3 runs the different-SHA refusal live.)*

---

## Implementation Tasks

### Task 1: Foundation **Forma Preview Seam**, Shared Surface Helpers, and Gateway `Atelier` RBAC ([`S-1031`](https://linear.app/s-a-c/issue/S-1031/add-forma-preview-seam-in-foundation-and-gateway-with-atelier-rbac))

**Files:**
- Modify: `crates/foundation/src/lib.rs` (`DiscoveryEnvelope`, `SurfaceBackend`, new preview DTOs and shared pure helpers)
- Modify: `crates/bin/gateway/src/registry.rs` (`verify_atelier_revision_forma`, new `preview_atelier_revision_forma` and `roles_allow`)
- Modify: `crates/bin/gateway/src/backend.rs` (`PgGatewayBackend::preview_forma_revision`, and `verify_contract_roles` delegates its role predicate to `registry::roles_allow`)
- Note: `crates/bin/gateway/src/lib.rs` requires no edits (`pub mod registry` already exposes the `registry` module, so adding `pub(crate) fn preview_atelier_revision_forma` requires no `lib.rs` change).
- Test: `crates/foundation/src/lib.rs` (`mod tests`), `crates/bin/gateway/src/registry.rs` (`mod tests`)

**Interfaces:**
- Consumes: `pgaaf_forma::{FormaIR, FormaPackage}`. Task 1 changes `crate::registry::verify_atelier_revision_forma` to use the new helper. It also extends `PgGatewayBackend::verify_contract_roles` to delegate its role predicate to `registry::roles_allow`.
- Produces (Tasks 2, 3, and 4 use the `pgaaf_foundation` items. Only Task 1's `PgGatewayBackend` uses the two `pgaaf_bin_gateway` items, because leaf surfaces cannot import gateway symbols under `A7`):
  - `pgaaf_foundation::FormaPreviewRequest { pub manifest_toml: String, pub models_toml: String, pub expected_sha256: String }` (defaulting missing `expected_sha256` to `""` on deserialize).
  - `pgaaf_foundation::FormaPreviewResult { pub valid: bool, pub forma_ir_sha256: Option<String>, pub compiled_sql_units: usize, pub diagnostics: Vec<String> }` (`forma_ir_sha256` is identical to `FormaPackage.manifest.package_sha256`). `FormaPreviewRequest` derives `Debug, Clone, PartialEq, Eq, Serialize, Deserialize`, with `#[serde(default)]` on `expected_sha256`. `FormaPreviewResult` and `CommandArgSpec` derive the same six, like `DiscoveredOperation` (`crates/foundation/src/lib.rs:80`).
  - `SurfaceBackend::preview_forma_revision(&self, auth: &AuthContext, req: FormaPreviewRequest) -> Result<FormaPreviewResult, SurfaceError>` (default returns `Err(SurfaceError::not_found(...))`).
  - `DiscoveryEnvelope::discovered_schemas(&self) -> Vec<String>` (deduplicated sorted schema list from `operations`, prioritizing `"desk"` first if present).
  - `pgaaf_foundation::CommandArgSpec { pub name: String, pub sql_type: String }`, `parse_operation_args(args: &str) -> Vec<CommandArgSpec>`, and `coerce_sql_arg_value(raw: &str, sql_type: &str) -> Result<Value, String>`.
  - `pgaaf_foundation::sse_payload_matches_schema(payload: &Value, active_schema: &str) -> bool` inspects `payload["events"][*]`. It returns `true` only when at least one event's `contract_id` starts with `"{active_schema}."`. It returns `false` for empty `events: []` or payloads lacking `contract_id`.
  - `pgaaf_foundation::json_to_generic_table(payload: &Value) -> (Vec<String>, Vec<Vec<String>>)` projects a JSON array or `{"items"|"rows": [...]}`:
    - Headers are the union of keys across all object rows, collected into a `BTreeSet<String>`. The order is lexicographic by construction, not by a Cargo feature. This changes today's first-seen order for heterogeneous rows (`crates/surfaces/tui/src/ui.rs:83-92`). No existing test pins that order.
    - Missing or `Null` values render as `"-"`.
    - The function skips non-object items.
    - Empty or non-array payloads return empty vectors.
  - `pgaaf_bin_gateway::registry::preview_atelier_revision_forma(manifest_toml: &str, models_toml: &str, expected_sha256: &str) -> FormaPreviewResult`. The function is `pub(crate)`. Only `backend.rs` and the `registry.rs` unit tests call it.
  - `pgaaf_bin_gateway::registry::roles_allow(required_roles: &[String], caller_roles: &[String]) -> bool` returns `required_roles.is_empty() || required_roles.iter().any(|r| caller_roles.contains(r))`. The function body is the positive form of the predicate at `backend.rs:221`. `verify_contract_roles` calls it. The contract filter at `backend.rs:496-497` calls it too, so no inline copy of the predicate remains. The function is `pub(crate)`. Only `backend.rs` and the `registry.rs` unit tests call it.

- [ ] **Step 1: Write failing unit tests in `crates/foundation/src/lib.rs` and `crates/bin/gateway/src/registry.rs`**

1. In `crates/foundation/src/lib.rs` `mod tests` (using neutral `catalog` schema, zero `B3ZL` terms):
   - `surface_backend_default_preview_forma_revision_returns_404`: minimal `SurfaceBackend` stub without overriding `preview_forma_revision` returns `Err(err)` with `err.problem.status == 404`.
   - `foundation_shared_surface_helpers_cover_schemas_args_coercion_sse_and_tables`, which verifies:
     - `discovered_schemas`: `"desk"` first, then alphabetical.
     - `parse_operation_args("(p_idempotency_key text, p_sku text, p_stock integer DEFAULT 2, p_price numeric, p_active boolean)")`: skip `p_idempotency_key` and strip `p_` and the `DEFAULT 2` clause. Also `parse_operation_args("(p_price numeric(12,2), p_label character varying (160))")` yields `[{ name: "price", sql_type: "numeric(12,2)" }, { name: "label", sql_type: "character varying (160)" }]`.
     - `coerce_sql_arg_value`: `integer`/`bigint` -> `i64`, `numeric`/`numeric(12,2)`/`float8` -> finite `f64`, `boolean` `"on"`/`"0"` -> `true`/`false`, `jsonb` -> parsed JSON, `text` `"00123"` -> `"00123"`, and `"abc"` for `integer` -> `Err`.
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
  - Implement `parse_operation_args`. It skips `p_idempotency_key` and a bare `idempotency_key`. This matches `crates/surfaces/web/src/views.rs:262`. The other rules of that parser stay. A missing type is `text`. The parser lowercases the type. It matches a `DEFAULT` clause as `" DEFAULT "` or `" default "` with a space on each side (`crates/surfaces/web/src/views.rs:266-274`). It splits the argument list on top-level commas only: parenthesis depth `0` and outside single quotes. `p_price numeric(12,2)` stays one argument. `crates/surfaces/web/src/views.rs:255` splits on every comma today.
  - Implement `coerce_sql_arg_value` as a superset of `crates/surfaces/web/src/router.rs::coerce_form_value`. It lowercases and trims `sql_type`, strips any trailing `(...)` type modifier (so `numeric(12,2)` matches `numeric`), and then coerces as follows:
    - `smallint`/`int2`/`integer`/`int4`/`bigint`/`int8` -> `i64`.
    - `numeric`/`real`/`double precision`/`float4`/`float8` -> finite `f64`.
    - `boolean`/`bool` accepts `"true"|"1"|"on"|"yes"` / `"false"|"0"|"off"|"no"` case-insensitively.
    - `json`/`jsonb` -> `serde_json::from_str`.
    - All other SQL types -> `Value::String`.
    - Each failure returns `Err("expected an integer")`, `Err("expected a finite number")`, `Err("expected a boolean")`, or `Err("expected JSON")`.

- [ ] **Step 4: Implement `preview_atelier_revision_forma` and `roles_allow` in `crates/bin/gateway/src/registry.rs` and `PgGatewayBackend::preview_forma_revision` in `crates/bin/gateway/src/backend.rs`**

- In `registry.rs`, add the internal helper `fn compile_and_check(manifest_toml: &str, models_toml: &str, expected_sha256: &str) -> Result<(FormaPackage, String), FormaPreviewResult>`. It runs `FormaIR::load_from_toml_strings` and `FormaPackage::compile_ir`. It returns `Ok((pkg, computed_sha))` when `expected_sha256` is empty or equals the computed digest. Otherwise it returns `Err(result)` with the structured result. `diagnostics` holds exactly one entry: the `detail` of the `SurfaceError` that `verify_atelier_revision_forma` returns for the same input. The three detail texts stay byte-identical (`crates/bin/gateway/src/registry.rs:413-428`): `Forma IR validation failed: {e}`, `Forma compile/3VL lint failed: {e}`, and `forma_ir_sha256 mismatch: caller supplied '{supplied}', compiled FormaIR digest is '{computed_sha}'`. The mismatch text needs the supplied digest, so `compile_and_check` formats it from its own `expected_sha256` argument. `verify_atelier_revision_forma` maps `Err(result)` to its existing error. `preview_atelier_revision_forma` returns `FormaPreviewResult`. On parse or 3VL failures, the result is `valid: false, forma_ir_sha256: None, compiled_sql_units: 0`. On digest mismatch, it is `valid: false, forma_ir_sha256: Some(computed_sha), compiled_sql_units: pkg.sql_units.len()` with structured `diagnostics`. Add `pub(crate) fn roles_allow` with the inline predicate lifted from `verify_contract_roles`. The contract filter at `backend.rs:496-497` calls it too.
- In `backend.rs`, implement `SurfaceBackend::preview_forma_revision` on `PgGatewayBackend`:
  1. Generate `cid` via `Uuid::now_v7().to_string()`.
  2. Acquire a primary pooled `client` and a read-only `tx`, and call `Self::set_pooled_ctx(&tx, auth, &cid)`.
  3. Enforce `atelier_viewer`/`atelier_author` RBAC via `self.verify_contract_roles(&tx, auth, "atelier.list_projects", "query", &cid).await?`.
  4. Run `tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?; drop(client);` to return the primary DB pool slot. `cid` is the per-request correlation id, and `client` is the primary pool connection. No `From<tokio_postgres::Error> for SurfaceError` exists, hence the `map_err`.
  5. Run `preview_atelier_revision_forma` inside `tokio::task::spawn_blocking`, and map `JoinError` to `SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid))`.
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
  - `TuiState` gains `pub active_schema: String` (default `"desk"` in `TuiState::new`), `pub envelope: DiscoveryEnvelope`, and `pub command_prompt: Option<CommandPromptState>`. `TuiState::new(schema_version, policy_epoch)` keeps its two arguments. It builds `DiscoveryEnvelope { schema_version, surface: "tui".into(), policy_epoch, operations: Vec::new(), error_catalog: Vec::new() }`. The struct has no `Default` (`crates/foundation/src/lib.rs:97-104`).
  - `TuiState::authorized_commands(&self, schema: &str) -> Vec<DiscoveredOperation>` returns the envelope's operations with `op.schema == schema && op.primitive == "command"`, sorted by `contract_id`.
  - `TuiState::open_command_prompt(&mut self) -> bool` sets `command_prompt = Some(SelectCommand { commands, selected: 0, error: None })` from `authorized_commands(&self.active_schema)` and returns `true`. When that list is empty, it leaves `None` and returns `false`.
  - `CommandPromptState` (`#[derive(Debug, Clone, PartialEq, Eq)]`):
    - `SelectCommand { commands: Vec<DiscoveredOperation>, selected: usize, error: Option<String> }`.
    - `InputArgs { contract_id: String, args: Vec<CommandArgSpec>, arg_index: usize, input: String, collected: Vec<(String, Value)>, error: Option<String> }`.
    - `PromptAction` (`#[derive(Debug, Clone, PartialEq, Eq)]`): `Continue | Cancel | Submit { contract_id: String, payload: Value }`.
    - Methods: `CommandPromptState::set_error(&mut self, msg: String)` and `handle_key(&mut self, code: KeyCode) -> PromptAction`.
    - A zero-argument command submits `json!({})`.
  - `pgaaf_surface_tui::next_schema(schemas: &[String], active: &str, reverse: bool) -> Option<String>` wraps around. It returns `None` when `schemas.len() < 2` or `active` is absent.
  - `pgaaf_surface_tui::sse_refresh_decision(payload: &Value, active_schema: &str) -> SseRefreshDecision` (`Refresh` or `Skip`), a pure wrapper over `sse_payload_matches_schema` that `run_interactive` calls.
  - `pgaaf_surface_tui::render_command_prompt(frame: &mut Frame, prompt: &CommandPromptState, area: Rect)` in `ui.rs`. Both render functions call it (Step 3).
  - CLI flag: `pgaaf tui [--schema <schema>] [--smoke] [--title <title>]`.

- [ ] **Step 1: Write failing unit tests in `crates/surfaces/tui/src/lib.rs` and `crates/bin/cli/src/main.rs`**

In `crates/surfaces/tui/src/lib.rs` `mod tests` (neutral `catalog` schema, zero `B3ZL` terms):
1. `generic_app_view_capability_gates_command_hint_at_60x20`: With `TestBackend::new(60, 20)`, verify that `render_generic_app` omits `[c] command` when `authorized_commands` is empty (Review Focus #2). Then verify that it renders `[Tab] switch` + `[c] command` with zero clipped tokens when the envelope authorizes `catalog.create_item`. The fixture envelope carries two schemas (`desk`, `catalog`), because `[Tab] switch` renders only when `discovered_schemas.len() > 1`. Also render a `TuiState` whose envelope holds `desk.create_work_item` with `active_schema = "desk"`. The footer shows `[c] command`. With a viewer-only envelope it does not.
2. `tui_command_prompt_captures_keys_cancels_on_esc_and_validates_coercion`: verify each case.
   - `handle_key(KeyCode::Char('q'))` appends `'q'` to `input` instead of cancelling.
   - `handle_key(KeyCode::Esc)` returns `PromptAction::Cancel` (Review Focus #4).
   - Pressing `Enter` on empty input omits that key from the payload map.
   - `handle_key(KeyCode::Char('r'))` in `InputArgs` appends `'r'`. It does not start a refresh.
   - `"abc"` for `integer` sets `error` and stays in `InputArgs`.
   - Valid coerced values produce `PromptAction::Submit`.
3. `generic_app_view_renders_wide_schema_and_keeps_footer_tokens_at_60x20`: With `TestBackend::new(60, 20)`, render a `GenericAppView` of 8 headers and 2 rows through `render_generic_app`. Verify that it returns without panic and clips no footer token (`[Tab] switch`, `[c] command`).
4. `tui_skips_cross_schema_sse_delta`: `sse_refresh_decision(desk_delta, "catalog") == Skip` and `sse_refresh_decision(catalog_delta, "catalog") == Refresh`.
5. `next_schema_cycles_forward_and_reverse`: for `["a", "b"]`, forward from `a` gives `b` and reverse from `b` gives `a`. For `["a"]`, the result is `None`.
6. `tui_open_command_prompt_is_a_no_op_without_authorized_commands`: with a viewer-only envelope, `state.open_command_prompt()` returns `false` and leaves `command_prompt == None`. With an operator envelope it returns `true` and sets `SelectCommand` (Review Focus #2).
7. `generic_app_view_renders_open_prompt_at_60x20`: with `TestBackend::new(60, 20)`, build a `TuiState` with `active_schema = "catalog"`. Its envelope authorizes four `catalog` commands, and `command_prompt` is `SelectCommand { selected: 3, .. }`. Render it through `render_generic_app` with a `GenericAppView` for `catalog`. Verify that `render_generic_app` returns without panic. Verify that the buffer holds the four contract ids, with `>` on the fourth row. Verify that it clips no footer token.

- In `crates/bin/cli/src/main.rs` `mod tests`, add test 8:
  - `cli_parses_tui_schema_flag`: `Cli::try_parse_from(["pgaaf", "tui", "--schema", "atelier", "--smoke"])` yields `Commands::Tui { smoke: true, title: None, schema: Some("atelier".into()) }`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-surface-tui -p pgaaf-bin-cli`
Expected: FAIL (missing `schema`, `CommandPromptState`, `next_schema`, `sse_refresh_decision`).

- [ ] **Step 3: Implement capability-gated `GenericAppView`, retained `TuiState.envelope`, and `CommandPromptState` in `crates/surfaces/tui/src/ui.rs`**

- Extend `GenericAppView` with two fields and one method:
  - `#[serde(default)] pub authorized_commands: Vec<DiscoveredOperation>` holds the envelope's operations with `op.schema == view.schema && op.primitive == "command"`, sorted by `contract_id`.
  - `#[serde(default)] pub discovered_schemas: Vec<String>` takes its value from `envelope.discovered_schemas()`.
  - `GenericAppView::from_json_array(schema, list_contract_id, payload)` keeps its three arguments. It projects JSON responses through `pgaaf_foundation::json_to_generic_table`.
  - `GenericAppView::apply_envelope(&mut self, envelope: &DiscoveryEnvelope)` fills both lists. `run_interactive` calls it after every rebuild. The existing three-argument test call (`crates/surfaces/tui/src/lib.rs:209`) compiles unchanged.
- `TuiState` gains `pub active_schema: String` (default `"desk"` in `TuiState::new`), `pub envelope: DiscoveryEnvelope` (the retained discovery result), and `pub command_prompt: Option<CommandPromptState>`. The existing `TuiState::new(schema_version, policy_epoch)` call sites (`crates/surfaces/tui/src/lib.rs:48, 102, 190`) compile unchanged. `render`'s footer appends `[Tab] switch` only when `state.envelope.discovered_schemas().len() > 1`. It appends `[c] command` only when the `LedgerDesk` view is active and `!state.authorized_commands(&state.active_schema).is_empty()`. A test envelope without commands keeps every existing `60x20` `LedgerDesk` test green. Both renderers separate footer tokens with two spaces, as today (`crates/surfaces/tui/src/ui.rs:291, 454`).
- Implement `CommandPromptState::handle_key` using `pgaaf_foundation::{parse_operation_args, coerce_sql_arg_value}`:
  - In `SelectCommand`: `Up`/`Down`/`j`/`k` move selection and clear `error`. `Enter` on a zero-arg command returns `PromptAction::Submit` with `json!({})`. On any other command, it transitions to `InputArgs`. `Esc` returns `PromptAction::Cancel`.
  - In `InputArgs`:
    - `Char(c)` appends to `input` and clears `error`.
    - `Backspace` pops from `input`.
    - `Enter` omits that key from the payload map if `input.trim().is_empty()` and then advances to the next arg (or returns `PromptAction::Submit` after the final arg). Otherwise it coerces via `coerce_sql_arg_value`. A coercion failure sets `error` and stays on the current arg. A coercion success advances to the next arg or returns `PromptAction::Submit` after the final arg.
    - `Esc` returns `PromptAction::Cancel`.
    - Every other `KeyCode` (including `Tab`, `Up`, and `Down`) does nothing. The global shortcuts (`q`, `r`, `Tab`, `c`, `j`, `k`) do not fire while the prompt is open, because key events route only to `handle_key`.
- In `render_generic_app`, render `[Tab] switch` when `view.discovered_schemas.len() > 1`. Render `[c] command` **only** when `!view.authorized_commands.is_empty()`.
- Both render functions draw the prompt the same way. `render(frame, &mut TuiState)` (`crates/surfaces/tui/src/ui.rs:270`) draws `LedgerDesk`. `render_generic_app(frame, &TuiState, &mut GenericAppView)` (`crates/surfaces/tui/src/ui.rs:433`) draws a generic schema. `run_interactive` owns the `GenericAppView` value as a local. Each function keeps its constraint list (`crates/surfaces/tui/src/ui.rs:302-308`, `:465-471`). When `state.command_prompt.is_some()`, each pushes one more constraint, `Constraint::Length(5)`, between the content row and the footer. The content row (`Min(4)`) shrinks. Each then calls `render_command_prompt(frame, prompt, chunk)` on that chunk. The panel has no border.
- The panel splits its chunk into a one-row title `Paragraph` and a four-row body. In `SelectCommand`, `{schema}` comes from `commands.first().map(|c| c.schema.as_str()).unwrap_or("")`. The title reads `Commands for {schema} (Esc cancels)`, or `Commands for {schema} — {msg}` in red when `error` is `Some(msg)`. The body is a `List` with a `ListState` whose offset follows `selected`. Each row is one `contract_id`, and the selected row starts with `> `. Four rows show four commands, so `desk` (three commands), `atelier`, and `b3zl` (four commands each) fit without scrolling. More commands scroll with `selected`.
- In `InputArgs` the title is `[{contract_id}] {arg name} ({sql_type}): {input}`. The body shows the `error` in red. The prompt does not pre-fill defaults. A blank required argument returns the gateway `400`. The prompt shows that text as `error` and stays open.

- [ ] **Step 4: Wire `TuiConfig::schema`, `Tab`/`BackTab`, `[c]`/`Esc`, schema-filtered SSE, and multi-schema `run_smoke` in `crates/surfaces/tui/src/client.rs` and `crates/bin/cli/src/main.rs`**

- Add `pub schema: Option<String>` to `TuiConfig` (initialized `None` in `TuiConfig::new`).
- In `run_interactive`:
  - **Initial schema resolution:** If `envelope.discovered_schemas()` is empty, return `Err("no visible schemas for this principal")`. If `config.schema` is `Some(s)` and absent from `envelope.discovered_schemas()`, return `Err(format!("unknown schema '{s}'"))`. Otherwise default to `"desk"` when present, else to the first discovered schema. The initial load is then the schema-switch load below.
  - **Retained envelope:** `Tab`/`BackTab` and `c` read `state.envelope`. Only `r` re-discovers and replaces it.
  - **Active prompt routing:** When `command_prompt.is_some()`, route `KeyCode` events exclusively to `command_prompt.handle_key`.
    - `Cancel` clears `command_prompt = None` without quitting the TUI.
    - `Submit` calls `execute_command_raw`. On a gateway error, it keeps `command_prompt` open with `set_error(msg)`, for both `SelectCommand` zero-arg and `InputArgs`. On success, it clears `command_prompt`, updates `causal_token`, and refreshes the active schema.
    - A `409` policy-epoch error while the prompt is open closes the prompt. It then calls `state.apply_revocation(err)` like the existing path (`crates/surfaces/tui/src/client.rs:719-723`).
  - **Schema switching (`Tab`/`BackTab`):** Cycle on `KeyCode::Tab` and reverse on `KeyCode::BackTab`. crossterm 0.28 reports Shift+Tab as `BackTab`, never as `Tab` + `SHIFT`. Both keys call `next_schema(&state.envelope.discovered_schemas(), &active_schema, reverse)`. Both then reload via `list_work_items` on `desk`. On non-`desk` schemas, they reload via `execute_query_raw(default_list_query)`. That reload renders an empty `GenericAppView` (with `apply_envelope(&state.envelope)` called) when `default_list_query` is `None`. On a `404` uncompiled-module error (or any non-`409` query error) during startup or schema switching, replace `generic_view` with an empty `GenericAppView` for `active_schema` (calling `apply_envelope(&state.envelope)`) and display an inline `status_message`. The same load runs once at start-up for the initial schema.
  - **Table navigation & shortcuts:**
    - `j`/`k`/`Up`/`Down` navigate `GenericAppView` on non-`desk` schemas.
    - The TUI ignores `n`/`a` (the `desk`-only new-item and assign shortcuts) outside `desk`.
    - `c` opens the prompt on every schema, `desk` included. It calls `state.open_command_prompt()`, which is a no-op when the active schema has no authorized command. `0523` §4.1 and `S-1032` gate the command prompt on authorization only. On `desk`, a `desk_operator` gets `desk.create_work_item`, `desk.assign_work_item`, and `desk.reserve_slot` (`crates/bin/gateway/src/registry.rs:154-158`).
    - `r` re-discovers, replaces `state.envelope`, and refreshes the active schema. When the active schema is no longer discovered, `r` resolves a fallback without re-enforcing `config.schema` (`"desk"` when present, else `discovered_schemas[0]`, returning `Err("no visible schemas for this principal")` only if `discovered_schemas()` is empty) and sets `status_message` to `schema '{s}' is no longer visible`.
  - **SSE filtering:** On `SseMessage::Delta`, call `sse_refresh_decision`. On `Skip`, still set `sse_status = Connected` and store the delta's `causal_token`, but do not re-query or rebuild the view. Draft preservation: while `command_prompt.is_some()`, a delta updates `causal_token` and `sse_status` only. While `desk` is active, the local `GenericAppView` of `run_interactive` is `None`.
  - **Status detection:** Detect `404` and `409` on the `Err(String)` text with `starts_with("HTTP 404")` and `starts_with("HTTP 409")`. The text is `HTTP {status} {title}: {detail}` (`crates/surfaces/tui/src/client.rs:557-564`). Do not use `contains`, which the existing `:720` does. The rule applies to the new branches only. The five existing `contains("409")` sites (`crates/surfaces/tui/src/client.rs:676, 720, 747, 799, 831`) are not edited.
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
- Modify: `crates/surfaces/desktop-slint/src/client.rs` (`DesktopClient`, new `RawQueryResult`)
- Modify: `crates/surfaces/desktop-slint/src/lib.rs` (`DesktopState`, re-exports, GUI tests)
- Modify: `crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs` (window callback wiring and refresh loop)
- Test: `crates/surfaces/desktop-slint/src/lib.rs` (`mod tests`), `crates/surfaces/desktop-slint/src/client.rs` (`mod tests`)

**Interfaces:**
- Consumes: `pgaaf_foundation::{DiscoveryEnvelope::default_list_query, DiscoveryEnvelope::discovered_schemas, DiscoveredOperation, sse_payload_matches_schema, json_to_generic_table}`, the gateway HTTP/SSE wire contract.
- Produces:
  - Slint `export struct GenericRowView { cells: [string] }`. `lib.rs` re-exports it alongside `LedgerDeskWindow` and `WorkItemView`.
  - Additive `LedgerDeskWindow` properties: `discovered-schemas`, `active-schema`, `generic-headers`, `generic-rows`, `discovered-commands`, `selected-command`, `command-payload-json`, `show-command-bar`.
  - Additive callbacks: `select-schema(string)`, `toggle-command-bar()`, and `run-generic-command(contract_id: string, payload_json: string)`.
  - The callback is intentionally named `run-generic-command`, not `0523` §4.2's `invoke-generic-command`. The name makes Slint generate `invoke_run_generic_command` instead of `invoke_invoke_generic_command`. Doc-sync: Task 6 Step 5 updates `0523` §4.2 to `run-generic-command` (the operator updates ticket `S-1033`).
  - `DesktopClient::execute_query_raw(&self, contract_id: &str, after_token: Option<CausalToken>) -> Result<RawQueryResult, HttpError>` and `DesktopClient::execute_command_raw(&self, contract_id: &str, payload: &Value) -> Result<CommandCallResult, HttpError>`.
  - `HttpError { pub status: u16, pub title: String, pub detail: String }` is new. `status` is the HTTP status code of the response, or `0` for non-HTTP transport and JSON decode failures (`title: String::new(), detail: e.to_string()`). Its `Display` prints `detail` when `status == 0`. Otherwise it prints `{title} ({status}): {detail}` when `title` is not empty, or `HTTP {status}` (appending `: {detail}` when the body is not empty), mirroring `format_http_error` (`crates/surfaces/desktop-slint/src/client.rs:435-446`, without the reason phrase because `status` is `u16`). Callers match on `status` and never parse the text.
  - `RawQueryResult` is new and mirrors the TUI type (`crates/surfaces/tui/src/client.rs:49-54`): `#[derive(Debug, Clone)] pub struct RawQueryResult { pub payload: Value, pub observed_token: Option<CausalToken>, pub policy_epoch: Option<i64> }`. `HttpError`, `RawQueryResult`, and `RefreshOutcome` are re-exported from `lib.rs`.

- [ ] **Step 1: Write failing unit tests in `crates/surfaces/desktop-slint/src/lib.rs` and `client.rs`**

In `crates/surfaces/desktop-slint/src/lib.rs` `mod tests` (neutral `catalog` schema, zero `B3ZL` terms):
1. `slint_schema_switcher_capability_gates_command_bar_and_preserves_about_slint`:
   - Under `init_testing_backend()`, apply a `DiscoveryEnvelope` with `desk` + read-only `catalog` (0 commands). Call `state.select_schema("catalog")` and sync to `LedgerDeskWindow`.
   - Assert `window.get_active_schema() == "catalog"`, `window.get_discovered_commands().row_count() == 0`, and `window.get_show_command_bar() == false`.
   - Assert `ElementHandle::find_by_element_type_name(&window, "AboutSlint").next().is_some()`. This element is the mandatory Slint royalty-free attribution (`0523` §4.2).
   - Then apply an envelope with `catalog.create_item`. Assert that `discovered_commands` contains `"catalog.create_item"` and that `show_command_bar` starts `false`.
   - Invoke `window.invoke_toggle_command_bar()` and `window.invoke_run_generic_command("catalog.create_item".into(), "{\"sku\":\"CAT-1\"}".into())`. Assert that the callback `run-generic-command` fires with exactly the arguments passed to `invoke_run_generic_command`. This pins Slint callback plumbing, not `selected-command` wiring.
   - Under the read-only `catalog` envelope, `state.toggle_command_bar()` leaves `show_command_bar == false`.
2. `desktop_state_ignores_cross_schema_sse_deltas`: Assert `state.sse_matches_active_schema(&payload)` delegates to `pgaaf_foundation::sse_payload_matches_schema` and returns `false` for a `desk.*` event while `active_schema == "catalog"` (Review Focus #3).

- In `crates/surfaces/desktop-slint/src/client.rs` `mod tests`, extend the mock gateway test. Exercise `DesktopClient::execute_query_raw("catalog.list_items", Some(after))` and `DesktopClient::execute_command_raw("catalog.create_item", &json!({"sku":"CAT-1"}))`. Verify the `X-Pg-After-Token` and UUIDv7 `Idempotency-Key` headers. Assert that a `404` problem response yields `HttpError { status: 404, .. }` with `detail` equal to the problem detail.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-surface-desktop-slint`
Expected: FAIL (missing `GenericRowView`, `select_schema`, `execute_query_raw`).

- [ ] **Step 3: Extend `ui/app.slint` additively**

- Import `ComboBox` from `std-widgets.slint`, add `export struct GenericRowView { cells: [string] }`, and add the additive properties/callbacks to `LedgerDeskWindow`.
- Render the Schema Switcher bar as a `HorizontalBox` above the status row when `root.discovered-schemas.length > 1`. It holds one `Button` per schema: `for schema in root.discovered-schemas: Button { text: schema; checkable: true; checked: schema == root.active-schema; enabled: !root.revoked; clicked => { root.select-schema(schema); } }`. Slint 1.14.1 `Button` declares `checkable` and `checked` (`REG/i-slint-compiler-1.14.1/widgets/fluent/button.slint:11-17`).
- Keep `WorkItemView` + quick-create inputs when `root.active-schema == "desk"`, while keeping the `Refresh` button and the conditional `Commands` toggle button visible in the action bar on every schema.
- When `root.active-schema != "desk"`, render `generic-headers` + `ListView` over `generic-rows`. Apply cell text elision (`overflow: elide; horizontal-stretch: 1; min-width: 0px;`) on both header and row cells to prevent overflow into adjacent cells.
- Show a `Commands` toggle button **only** when `root.discovered-commands.length > 0`.
- Render the `ComboBox` (`model: root.discovered-commands; current-value <=> root.selected-command; enabled: !root.revoked;`) + JSON payload `LineEdit` (`text <=> root.command-payload-json; enabled: !root.revoked;`) + `Invoke` button (`enabled: !root.revoked; clicked => { root.run-generic-command(root.selected-command, root.command-payload-json); }`) only when `root.show-command-bar && root.discovered-commands.length > 0`.
- Keep `AboutSlint` unconditionally present.

- [ ] **Step 4: Implement `DesktopClient::{execute_query_raw, execute_command_raw}`, `DesktopState` multi-app projection, and `pgaaf-desktop.rs` wiring**

- Add `RawQueryResult`, `execute_query_raw`, and `execute_command_raw` to `client.rs`.
- Define `pub enum RefreshOutcome { WorkItems(WorkItemListResult), Rows(RawQueryResult), NoList }` in `lib.rs` and re-export `GenericRowView`, `HttpError`, and `RawQueryResult`. `DesktopState` gains `pub active_schema: String` (default `"desk"`), `pub discovered_schemas: Vec<String>`, `pub envelope: DiscoveryEnvelope` (`DesktopState::default()` constructs `DiscoveryEnvelope { schema_version: "3.2".into(), surface: "desktop-slint".into(), policy_epoch: 0, operations: Vec::new(), error_catalog: Vec::new() }`), `pub discovered_commands: Vec<String>`, `pub selected_command: String`, `pub show_command_bar: bool`, `pub generic_headers: Vec<String>`, and `pub generic_rows: Vec<Vec<String>>`. In `DesktopState`:
  - `apply_discovery` and `select_schema` both call `recompute_commands(&mut self)`. It rebuilds `discovered_commands` for the active schema, sorted by `contract_id`. It keeps `selected_command` when that value is still present, else takes the first command, else sets `""`.
  - `apply_discovery` stores `envelope` and computes `discovered_schemas` via `envelope.discovered_schemas()`. It leaves `active_schema` unchanged. It sets `status_message = "No visible schemas"` when that list is empty. Otherwise it falls back to `discovered_schemas[0]` when `active_schema` (`"desk"` by default) is absent. It then calls `recompute_commands`.
  - `select_schema` updates `active_schema`, clears `generic_headers` and `generic_rows` whenever `active_schema` changes (so a subsequent `404` on an uncompiled schema does not leave the previous schema's rows visible), resets `show_command_bar = false`, and calls `recompute_commands`.
  - `toggle_command_bar` flips `show_command_bar` only when `!self.discovered_commands.is_empty()`.
  - `apply_generic_query(&mut self, res: &RawQueryResult)` projects `generic_headers` and `generic_rows` via `pgaaf_foundation::json_to_generic_table` and updates `causal_token` and `policy_epoch`.
  - `apply_refresh(&mut self, outcome: RefreshOutcome)` calls `apply_work_items(&res)` for `RefreshOutcome::WorkItems(res)` and `apply_generic_query(&res)` for `RefreshOutcome::Rows(res)`. For `RefreshOutcome::NoList`, it empties `generic_headers` and `generic_rows`.
  - `sse_matches_active_schema` delegates to `pgaaf_foundation::sse_payload_matches_schema`.
  - `sync_to_window(&self, window: &LedgerDeskWindow)` keeps its `&self` receiver (working across `sync_state_async`'s cloned snapshots) and projects the new properties to `LedgerDeskWindow`. It always writes `active-schema`, `discovered-schemas`, `generic-headers`, `generic-rows`, and `show-command-bar`. While `show_command_bar` is `false`, it compares `self.discovered_commands` directly against the window's live model (`window.get_discovered_commands().iter()`), rebuilding `discovered-commands` and writing `selected-command` only when the list differs. Slint resets `current-index` to 0 on every model change (`REG/i-slint-compiler-1.14.1/widgets/common/combobox-base.slint:56-58, 68-70`). While `show_command_bar` is `true`, it writes none of `command-payload-json`, `selected-command`, or `discovered-commands`. Those are user-edited window state at that moment.
- In `bin/pgaaf-desktop.rs`:
  - Split the refresh into I/O and a state update. `async fn fetch_active_schema(client: &DesktopClient, active_schema: &str, default_list: Option<&DiscoveredOperation>, after_token: Option<CausalToken>) -> Result<RefreshOutcome, HttpError>` awaits and never locks state. When `active_schema == "desk"`, `fetch_active_schema` calls `client.execute_query_raw("desk.list_work_items", after_token)`, parses `res.payload` via the existing `pgaaf_surface_desktop_slint::parse_work_item_rows` helper (`crates/surfaces/desktop-slint/src/client.rs:370`, re-exported at `lib.rs:17`, mapping any parse error to `HttpError { status: 0, title: String::new(), detail }`), and returns `RefreshOutcome::WorkItems(WorkItemListResult { items, observed_token: res.observed_token, policy_epoch: res.policy_epoch })`. `DesktopState::apply_refresh` is the reducer. `pgaaf-desktop.rs` shares the state as `Arc<std::sync::Mutex<DesktopState>>` across `tokio::spawn` tasks (`crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs:17-22, 30`). `std::sync::MutexGuard` is `!Send`, so a helper that holds `&mut DesktopState` across an `await` does not compile there. Each caller captures `target_schema` before `.await`, awaits `fetch_active_schema`, and then locks state. After locking, apply `401`/`403`/`409` revocation errors unconditionally, but discard stale `Ok(outcome)` and non-revocation `Err(err)` responses when `guard.active_schema != target_schema`. Bootstrap, SSE delta refresh (only when `sse_matches_active_schema` is `true`), `on_refresh_requested`, `on_select_schema`, and post-command refresh all use this pair.
  - Error rule, by `HttpError::status`: `404` sets `status_message` to `err.detail` and keeps the rows (uncompiled module). `401` and `403` set `status_message` to `err.to_string()` and `revoked = true`. `409` sets `revoked = true` and `revoked_reason`. Any other status sets `status_message` to `err.to_string()`. `NoList` sets `status_message` to `"{schema} exposes no list query"`.
  - Wire `window.on_toggle_command_bar(...)` to `DesktopState::toggle_command_bar` + `sync_to_window`.
  - Wire `window.on_run_generic_command(contract_id, payload_json)`:
    - If `payload_json.trim().is_empty()`, send `json!({})`. Otherwise parse the payload with `serde_json::from_str::<Value>`. On invalid JSON, set `status_message` and do not call the gateway.
    - On successful command execution, clear `command-payload-json` directly on the `LedgerDeskWindow` handle (`window.set_command_payload_json("".into())` via `upgrade_in_event_loop`) and refresh.
    - On a gateway error, apply the same `401`/`403`/`409` revocation rule above, keep `show-command-bar` open (with `enabled: !root.revoked` disabling inputs if revoked), and set `status_message`.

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
  - `GET /web/events?schema=<schema>` has these rules. An omitted or blank `schema` means `"desk"`. The route applies one rule to the resolved value: a schema absent from `envelope.discovered_schemas()` returns `404 Not Found`. There is no fallback to another schema. A principal who cannot see `desk` must pass `?schema=` explicitly. When the upfront `discover` fails, the route returns `problem_response(&err.problem)`. The route emits `event: board` for `desk` and `event: app` for non-`desk`. It also emits `event: state` and `event: revoked`.
  - `POST /web/apps/atelier/preview`:
    - Body cap `256 KiB`. An oversize body gets `413 Payload Too Large`.
    - `verify_same_origin` CSRF-checks cookie sessions.
    - The route accepts `application/x-www-form-urlencoded` only, via `Form<FormaPreviewRequest>`. Other content types and malformed bodies get `400`.
    - For `X-Requested-With: fetch`, it returns an HTML preview fragment. For a zero-JS POST, it returns the full `/web/apps/atelier` page with preserved inputs and an inline preview result.
- Local Invariant (a Task 4 internal constraint, not a Task 6 interface): `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES` (`2,048` bytes).

- [ ] **Step 1: Write failing unit tests in `crates/surfaces/web/src/lib.rs`**

Extend the `crates/surfaces/web/src/lib.rs` test doubles with `PreviewBackend`, which overrides `preview_forma_revision` to return a canned `FormaPreviewResult` or `SurfaceError::forbidden` (the existing `FakeBackend` and `MultiSchemaBackend` fall through to the default `404`). Add tests in `crates/surfaces/web/src/lib.rs` `mod tests`:
1. `web_events_schema_param_streams_app_fragment_ignores_other_schemas_and_rejects_unknown`: Open `GET /web/events?schema=catalog`, publish a `desk.event_work_item_created` notification followed by a `catalog.event_item_created` notification, assert the SSE stream emits `event: app` containing `catalog.list_items` and `event: state` and **never** emits `event: board` (Review Focus #3). Also assert that no `event: state` frame arrives before the `catalog` notification. Also assert `GET /web/events?schema=unknown` returns `404 Not Found`.
2. `web_app_uncompiled_schema_renders_inline_error_banner`: When `execute_query` returns `404 Not Found` for a discovered schema, `GET /web/apps/catalog` returns `200 OK` HTML with an inline error banner instead of raw `application/problem+json` (while `401`/`403`/`409` still return `problem_response`).
3. `generic_app_renders_textarea_for_toml_args_and_sets_body_data_schema`: For an `atelier` discovery envelope with `manifest_toml` and `models_toml` args, assert that the page renders `<textarea` for both `*_toml` fields. Also assert that `<body data-schema="atelier">` is present and that `#atelier-preview-form` renders outside `#app-region`. Assert `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES`.
4. `atelier_preview_endpoint_returns_diagnostics_enforces_csrf_and_preserves_zero_js_fallback`:
   - Valid `POST /web/apps/atelier/preview` (`application/x-www-form-urlencoded` + `X-Requested-With: fetch` + Bearer auth) -> `200 OK`, HTML fragment contains computed `forma_ir_sha256` and SQL unit count.
   - Zero-JS form POST (no `X-Requested-With`) with invalid 3VL preview -> `200 OK` full `/web/apps/atelier` page displaying the diagnostic message and preserving submitted TOML.
   - Cookie-authenticated `POST /web/apps/atelier/preview` without `Origin` header -> `403 Forbidden` (Review Focus #1).
   - Cookie-authenticated `POST /web/apps/atelier/preview` with a mismatched `Origin` header -> `403 Forbidden` (Review Focus #1).
   - Backend returning `SurfaceError::forbidden` -> `403 Forbidden` `application/problem+json` (Review Focus #1).
   - A body of `256 KiB + 1` byte -> `413 Payload Too Large`.
5. `web_events_terminates_with_revoked_on_401_and_409`: a `MultiSchemaBackend` whose `execute_query` returns `401` makes `GET /web/events?schema=catalog` emit one `event: revoked` and then end. The same holds for `409`. An error with any other status skips the tick and keeps the stream open.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-surface-web`
Expected: FAIL (missing `?schema=` handling, inline `404` error banner, `<textarea>`, `/web/apps/atelier/preview`).

- [ ] **Step 3: Implement schema-scoped SSE, `handle_web_app` inline `404` handling, `coerce_form_value` delegation, and `POST /web/apps/atelier/preview` in `crates/surfaces/web/src/router.rs`**

- Mount `/web/apps/atelier/preview` with a route-scoped `.layer(DefaultBodyLimit::max(256 * 1024))`.
- Delegate `coerce_form_value` to `pgaaf_foundation::coerce_sql_arg_value` and delete the duplicate coercion logic in `crates/surfaces/web/src/router.rs`. This changes the `400` detail text. Today each failure has its own message (`Invalid integer for '{key}'` and four siblings, `crates/surfaces/web/src/router.rs:335-369`). The new detail is `invalid value for '{key}': {msg}`, where `msg` is the foundation error text. No test pins the old strings.
- In `handle_web_app`: when `execute_query` returns `Err(err)` with `err.problem.status == 404`, render `200 OK` HTML via `render_generic_app_page(..., query_error: Some(&err.problem.detail), preview: None)` so discovered-but-uncompiled `A5` schemas display an inline error banner. Preserve `problem_response(&err.problem)` for `401`/`403`/`409` and other errors.
- In `handle_web_events`:
  - Read `?schema=` as `Option<String>`. A missing value and a blank value both mean `"desk"`. Call `state.backend.discover(&auth, "web", 3, "all")` (`(auth, surface, major_version, tier)`) upfront for every request. A `discover` error returns `problem_response(&err.problem)`. Return `404 Not Found` when `!envelope.discovered_schemas().contains(&schema)`.
  - Filter coalesced deltas to matching `(tenant_id, app_instance_id)` and `contract_id` starting with `"{schema}."`.
  - On `Err(err)` inside the stream loop, terminate the loop in two cases:
    - On `401`/`403`, emit `event: revoked` with the new pure `render_session_lost_fragment(&err.problem.title)`. The text is `"Session unauthorized or forbidden: {reason}. Reload or re-authenticate."`
    - On `409`, emit `event: revoked` with `render_revoked_fragment(st.auth.policy_epoch)`. `st` is the stream state `WebSseState` (`crates/surfaces/web/src/router.rs:469`), which holds `auth`.
    - On any other error, do not terminate. Skip the tick.
  - Emit `event: board` + `event: state` for `"desk"`, or run `envelope.default_list_query(&schema)` (skipping if `None`) and emit `event: app` + `event: state` for non-`desk` schemas.
- Implement `handle_atelier_preview` with the signature of `handle_web_command`: `State(state): State<WebSurfaceState>, req: Request` (`crates/surfaces/web/src/router.rs:251-267`). The body runs in this order, so that no unauthenticated request reaches the form extractor:
  1. `authenticate_request`. An error returns `problem_response(&err.problem)`. That is the `401` reply for a missing or bad token.
  2. `verify_same_origin(&headers)` when `source == AuthSource::SessionCookie`. A failure returns `problem_response(&err.problem)`, the `403` reply.
  3. `Form::<FormaPreviewRequest>::from_request(req, &state)`. `FormRejection::BytesRejection(BytesRejection::FailedToBufferBody(FailedToBufferBody::LengthLimitError(_)))` keeps the axum `413` response (`REG/axum-core-0.5.6/src/extract/rejection.rs:11-15, 70-72`). Every other `FormRejection` becomes `SurfaceError::bad_request`, a `400` (`REG/axum-0.8.9/src/extract/rejection.rs:107-112`). A wrong content type is one of them: its `415` becomes `400`.
  4. Call `state.backend.preview_forma_revision(&auth, req).await`. On `Err(err)`, return `problem_response(&err.problem)` on both `fetch` and zero-JS paths.
  5. On `Ok(result)`:
    - When `X-Requested-With: fetch` is present, return `render_atelier_preview_fragment`.
    - Otherwise build the page through `render_app_page(backend, auth, schema: &str, preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>) -> Response`. `handle_web_app` calls it with `(backend, auth, &schema, None)`, and `handle_atelier_preview` calls it with `(backend, auth, "atelier", Some((&req, &result)))`. The helper runs `discover`, checks `schema`, runs `default_list_query(schema)`, and renders `render_generic_app_page`. `default_list_query("atelier")` is `atelier.list_projects`. It maps discovery errors and non-`404` list-query errors directly via `problem_response(&err.problem)`. A `404` on the list query passes `query_error`.
    - The helper preserves the submitted TOML inputs. It pre-fills the `atelier.register_revision` dialog's `manifest_toml`/`models_toml` textareas with the same draft.

- [ ] **Step 4: Update `crates/surfaces/web/src/views.rs` and `crates/surfaces/web/src/lib.rs`**

- Delete the local duplicate `CommandArgSpec`, `parse_operation_args`, `discovered_schemas`, and `extract_dynamic_rows` in `views.rs`. Delegate to `pgaaf_foundation::{CommandArgSpec, parse_operation_args, DiscoveryEnvelope::discovered_schemas, json_to_generic_table}`. Keep `is_integer_sql_type` and `is_boolean_sql_type`. `render_generic_app_page` still calls them to pick each argument's form control (`views.rs:511, 516`). Delete the now-unused `format_json_cell` and the `BTreeSet` import in `views.rs`. The schema nav changes from alphabetical to `desk`-first (`views.rs:286-294` is alphabetical today). No test asserts the order.
- Add `data-schema="desk"` on `render_variant_a_page` (default server-rendered `desk` page) `<body>` and `data-schema=(schema)` on generic `<body>`.
- Update `INLINE_JS` (keeping `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES`, `2,048` bytes) to open `EventSource('/web/events?schema=' + encodeURIComponent(document.body.dataset.schema))` and handle `board` (`#board-region`), `app` (`#app-region`), `state` (`#state-strip`), and `revoked` (`#revoked-banner`). Intercept `#atelier-preview-form` submit with `new URLSearchParams(new FormData(f))` and `headers: {'X-Requested-With': 'fetch'}`. Write `#atelier-preview-result` via `innerHTML` when `r.ok` and via `textContent` when `!r.ok` (never `innerHTML` on non-`2xx` responses). Diagnostics echo author TOML. Render them through maud escaping, never `PreEscaped`.
- Update `variant_a_html_and_inline_script_cap_hold` (`render_variant_a_page` is the existing server-rendered `desk` page, `0513` "Variant A") in `crates/surfaces/web/src/lib.rs` to assert `script_body.contains("EventSource('/web/events?schema='")`.
- Extract shared panel and state-strip fragments for `handle_web_app` and `handle_web_events`, render `<textarea rows="8">` for any `*_toml` argument, and pass `query_error: Option<&str>` and `preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>` directly to `render_generic_app_page`. When `schema == "atelier"` and discovery returns `atelier.list_projects`, render `#atelier-preview-form` (`method="post" action="/web/apps/atelier/preview"`, field names `manifest_toml`, `models_toml`, `expected_sha256`) and `#atelier-preview-result` as a sibling section **outside** `#app-region`. This holds for `atelier_viewer` too, who may preview without holding `atelier_author`.

Required `INLINE_JS` text (about 1,000 bytes):

```js
if(!('commandForElement' in HTMLButtonElement.prototype)){import('https://esm.run/invokers-polyfill');}
const schema=encodeURIComponent(document.body.dataset.schema||'desk');
const es=new EventSource('/web/events?schema='+schema);
const swap=(id,e)=>{const el=document.getElementById(id);if(el)el.innerHTML=e.data;};
es.addEventListener('board',e=>swap('board-region',e));
es.addEventListener('app',e=>swap('app-region',e));
es.addEventListener('state',e=>swap('state-strip',e));
es.addEventListener('revoked',e=>{const b=document.getElementById('revoked-banner');if(b){b.innerHTML=e.data;b.hidden=false;}es.close();});
const f=document.getElementById('atelier-preview-form'),r=document.getElementById('atelier-preview-result');
if(f&&r)f.addEventListener('submit',e=>{e.preventDefault();fetch(f.action,{method:'POST',body:new URLSearchParams(new FormData(f)),headers:{'X-Requested-With':'fetch'}}).then(x=>x.text().then(t=>{if(x.ok)r.innerHTML=t;else r.textContent=t;})).catch(()=>f.submit());});
```

- View signatures:
  - `render_state_strip(envelope: &DiscoveryEnvelope, row_count: usize, causal_token: Option<CausalToken>, last_event: &str) -> Markup`. Callers pass `items.len()` on `desk`. Today the signature types the parameter `items: &[WorkItemRow]`.
  - `render_app_region(envelope: &DiscoveryEnvelope, schema: &str, list_contract_id: &str, payload: &Value) -> Markup` returns only the inner `<section class="table-panel">` that `event: app` swaps into `#app-region`.
  - `render_atelier_preview_fragment(res: &FormaPreviewResult) -> Markup` returns the inner content of `#atelier-preview-result` (no wrapper). The content is a `valid` badge, `forma_ir_sha256` (or `-` when `None`), `compiled_sql_units`, and a `<ul>` of `diagnostics`. When `valid` is `true`, it adds one line: `Register this revision: copy forma_ir_sha256 into the atelier.register_revision dialog.` Maud escapes all of it.
  - `render_session_lost_fragment(reason: &str) -> Markup` renders `"Session unauthorized or forbidden: {reason}. Reload or re-authenticate."` (used by `handle_web_events` on `401`/`403`).
- Registering a previewed revision: the author copies `forma_ir_sha256` from `#atelier-preview-result` into the `atelier.register_revision` dialog and submits that dialog. The preview form registers nothing. On the zero-JS path, the reloaded page pre-fills the dialog with the draft. On the `fetch` path, the page does not reload. The author then pastes the draft into the dialog by hand.

- [ ] **Step 5: Run tests, clippy, and the `A8` conformance check to verify pass**

Run: `cargo test -p pgaaf-surface-web && cargo test -p pgaaf-conformance --test static_dag_and_purity a8_web_surface_has_zero_js_toolchain_artifacts && cargo clippy -p pgaaf-surface-web --all-targets -- -D warnings`
Expected: `test result: ok.` (satisfies Gate `G4`).

---

### Task 5: Dual-DSN `pgaaf-bin-dba-ops migrate apply-atelier` Deployment Pull and Forma Author-SQL Hardening ([`S-1035`](https://linear.app/s-a-c/issue/S-1035/add-dba-ops-migrate-apply-atelier-dual-dsn-deployment-pull))

**Files:**
- Modify: `crates/bin/dba-ops/Cargo.toml` (`uuid` dependency)
- Modify: `crates/bin/dba-ops/src/main.rs` (`main`, usage string, `cmd_migrate_apply`, new `apply_compiled_sql_units`, `parse_apply_atelier_args`, `compile_and_verify_atelier_revision`, `pick_release_revision`, `ensure_target_schema`, `cmd_migrate_apply_atelier`)
- Modify: `crates/forma/src/linter.rs`, `crates/forma/src/package.rs`, `crates/forma/src/ir.rs` (author-SQL hardening, with no public API change)
- Modify: `Cargo.lock` (the `uuid` dependency)
- Test: `crates/bin/dba-ops/src/main.rs` (`mod tests`). `crates/forma/src/{linter.rs,package.rs,ir.rs}`: one new `#[cfg(test)] mod tests` block at the end of each owned file. The linter cases live in `linter.rs`, the `compile_ir` cases in `package.rs`, and the validation cases in `ir.rs`. `crates/forma/src/lib.rs` is not edited.

**Interfaces:**
- Consumes: `pgaaf_forma::{FormaIR, FormaPackage, sha256_hex}`, `pgaaf_strata::connect_checked`, existing `is_safe_ident`.
- Produces (used by Task 6):
  - CLI command: `pgaaf-bin-dba-ops migrate apply-atelier --dsn <MIGRATION_DSN> --atelier-dsn <OPERATOR_DSN> --project <UUID> (--revision <UUID> | --channel <CHANNEL>)`.
  - `ApplyAtelierArgs { pub dsn: String, pub atelier_dsn: String, pub project: Uuid, pub selector: RevisionSelector }`, `RevisionSelector::{Revision(Uuid), Channel(String)}`.
  - `parse_apply_atelier_args(args: &[String]) -> Result<ApplyAtelierArgs, String>`.
  - `compile_and_verify_atelier_revision(manifest_toml: &str, models_toml: &str, expected_sha256: &str) -> Result<FormaPackage, String>`.
  - `pick_release_revision(revision_ids: &[Uuid], channel: &str) -> Result<Uuid, String>` requires exactly one `revision_id`. The caller's `WHERE` clause filters the project and the channel, because `atelier.list_releases()` returns every release (`crates/bin/gateway/src/registry.rs:765-766`). Otherwise it returns `Err("no active release window on channel '{channel}'")` or `Err("ambiguous active release windows on channel '{channel}': {n} match")`.
  - `ensure_target_schema(project_target: Option<&str>, package_schema: &str) -> Result<(), String>` maps `None` to `Err("project has no target_schema")`. A mismatch maps to `Err("project target_schema '{t}' does not match package schema '{s}'")`.
  - `occupancy_outcome(result: Result<(), SchemaHashError>, schema_exists: bool) -> Result<Occupancy, String>` with `Occupancy::{AlreadyApplied, Proceed}`. It is the pure mapping of the occupancy probe.
  - `atelier_core_units(pkg: &FormaPackage) -> Result<Vec<(String, String)>, String>` sorts the units by `order` and rejects any package that contains a `04_migrations/` path with `apply-atelier does not deploy sidecar units: {path}; sidecar packages are deferred to M8.1`. Only `cmd_migrate_apply_atelier` calls it.
  - Shared `async fn apply_compiled_sql_units(client: &Client, schema: &str, package_sha256: &str, forma_ir_version: &str, core_sql_units: &[(String, String)]) -> Result<String, String>`. Both `cmd_migrate_apply` and `cmd_migrate_apply_atelier` open `BEGIN;` before calling it. The helper runs the units, Apply Gate 1, Apply Gate 2, the `runtime.schema_migrations` insert, and `COMMIT;` inside the caller's open transaction. On any failure, it issues `ROLLBACK;` before returning `Err`. It returns `dba-ops migrate apply ok: schema={schema} sha256={package_sha256} contracts={meta_cnt}`, the success text of today (`crates/bin/dba-ops/src/main.rs:199-202`). `forma_ir_version` is `FormaManifest.forma_ir_version`. "Core" units are every unit outside `04_migrations/`.
  - `crates/forma`: the private `is_bare_pg_type(s: &str) -> bool` in `ir.rs`, the `pub(crate) fn parse_single_statement(sql: &str) -> Result<Statement, String>` and `pub(crate) fn lint_single_statement(context: &str, sql: &str) -> Vec<LintViolation>` in `linter.rs`, and the validation classes of Global Constraints. No public name or signature changes.

- [ ] **Step 1: Write failing unit tests in `crates/bin/dba-ops/src/main.rs` and `crates/forma`**

Add tests in `crates/bin/dba-ops/src/main.rs` `mod tests`:
1. `parse_apply_atelier_args_validates_dual_dsn_and_mutually_exclusive_selector`:
   - Valid `--revision` and valid `--channel` return `Ok(ApplyAtelierArgs)`.
   - Missing `--dsn`, missing `--atelier-dsn`, missing `--project`, empty `--channel ""`, both `--revision` and `--channel`, neither selector, or invalid UUID return `Err`.
2. `compile_and_verify_atelier_revision_fails_closed_on_digest_mismatch_empty_reserved_or_3vl`:
   - Valid `forma/b3zl` TOML + matching SHA-256 returns `Ok(pkg)` with `>= 3` SQL units (`dba-ops` has no `pgaaf-decision-b3zl` dependency. Embed the digest as a test constant `B3ZL_IR_SHA256`. Its value is `FORMA_IR_SHA256` in `crates/decisions/b3zl/src/generated/mod.rs:6`. The gateway and Wave 4 import that constant under the same alias. Task 6 asserts the live value).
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
   - `occupancy_outcome(Ok(()), true)` and `occupancy_outcome(Ok(()), false)` return `AlreadyApplied`.
   - `occupancy_outcome` maps `Err(HashMismatch { .. })` to `Err` containing `"already deployed with package_sha256"`.
   - It maps `Err(MissingMigration { .. })` with `schema_exists == false` to `Proceed`.
   - It maps `Err(MissingMigration { .. })` with `schema_exists == true` to `Err` containing `"exists without a runtime.schema_migrations row"`.
   - It maps `Err(QueryFailed(e))` to `Err(e)`.
4. `atelier_core_units_fails_closed_on_sidecar_units`:
   - A `forma/b3zl` package has no `04_migrations/` unit, so `atelier_core_units` returns its core units in `order`.
   - A unit list that holds `04_migrations/item__note_01_expand.sql` returns `Err` containing `does not deploy sidecar units`.

- In `crates/forma/src/{linter.rs,package.rs,ir.rs}`, add one `#[cfg(test)] mod tests` block at the end of each owned file. `crates/forma/src/lib.rs` stays unchanged.
  - In `linter.rs`, `linter_rejects_breakouts_and_keeps_file_lint_tolerant`:
    - `lint_sql("query.x", "SELECT 1; SELECT 2")` yields no `ParseError` violation. The public `lint_sql` stays multi-statement tolerant for `forma lint-sql`.
    - `lint_check_expr("domain.x.check", "true; ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` yields a `ParseError` violation. Its detail contains `"must be exactly one SQL statement: expected exactly one SQL statement, found 2"`.
    - `lint_check_expr("domain.x.check", "true\nEND;\nALTER TABLE t DISABLE ROW LEVEL SECURITY")` yields a `ParseError` violation. Its detail contains `"must be exactly one SQL statement: trailing SQL after statement 1"`.
    - `lint_check_expr("domain.x.check", "true); ALTER TABLE t DISABLE ROW LEVEL SECURITY; --")` yields a `ParseError` violation. Its detail contains `"must be exactly one SQL statement: sql parser error"`.
    - `lint_check_expr("atelier.sha256_hex.check", "VALUE ~ '^[0-9a-f]{64}$'")` yields no `ParseError` violation. A `$` that opens no dollar quote stays legal.
  - In `package.rs`, `compile_ir_rejects_breakout_sql_body_and_defaults`:
    - Define `HOSTILE_SQL_BODY` as `SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1`.
    - A query with `sql_body = HOSTILE_SQL_BODY` fails `compile_ir` with `FormaError::SqlLint`. The violation has context `"query.list_items.sql_body"` and detail `"must be exactly one SQL statement: trailing SQL after statement 1"`.
    - A `query.sql_body` of `INSERT INTO t VALUES (1)` fails with detail ``query `list_items` sql_body must be a single SELECT``.
    - A `query.sql_body` of `SELECT 1;` compiles. The generator strips a trailing semicolon.
    - A column `default = "0; DROP TABLE t"` fails with detail containing `"must be exactly one SQL statement: expected exactly one SQL statement, found 2"`.
    - A column `check = "true $$; ALTER TABLE t DISABLE ROW LEVEL SECURITY; --"` fails with detail containing `"must be exactly one SQL statement: dollar-quote opener is forbidden"`.
    - A command `set_columns` value `'ok', tenant_id = '00000000-0000-0000-0000-000000000000'::uuid` fails with detail `"must be a single SQL expression"`.
    - `FormaIR::validate` rejects `type = "integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --"` with `"invalid pg_type"`.
    - Build each fixture with `FormaIR::load_from_toml_strings` on inline TOML.
  - In `ir.rs`, `is_bare_pg_type_accepts_bare_types_only`:
    - `is_bare_pg_type` accepts `text`, `uuid`, `smallint`, `numeric(12,2)`, `character varying (160)`, `timestamp with time zone`, `text[]`, and `tstzrange`. These are the types of the three fixtures.
    - It rejects `text default now`, `text unique`, `text generated always as identity`, `tstzrange null`, `text[] default 'x'`, `"text"`, `pg_catalog.text`, and `integer DEFAULT 0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p pgaaf-bin-dba-ops -p pgaaf-forma`
Expected: FAIL (`parse_apply_atelier_args`, `compile_and_verify_atelier_revision`, `pick_release_revision`, `ensure_target_schema`, and the `crates/forma` hardening are not defined).

- [ ] **Step 3: Harden `crates/forma`, extract `apply_compiled_sql_units`, and implement `cmd_migrate_apply_atelier` in `crates/bin/dba-ops/src/main.rs`**

- Harden `crates/forma`. Public names and signatures do not change. `lint_sql` keeps its behavior.
  - In `linter.rs`, add two `pub(crate)` functions (`parse_single_statement`, `lint_single_statement`) and one private function (`has_dollar_quote_opener`).
    - `pub(crate) fn parse_single_statement(sql: &str) -> Result<Statement, String>` builds the parser with `Parser::new(&PostgreSqlDialect {}).try_with_sql(sql).map_err(|e| e.to_string())?` and calls `parse_statements().map_err(|e| e.to_string())?`. It returns `Err(format!("trailing SQL after statement {}", stmts.len()))` unless `parser.peek_token().token == Token::EOF`. It then returns `Err(format!("expected exactly one SQL statement, found {}", stmts.len()))` unless exactly one statement remains. sqlparser 0.53.0 stops its statement list at a bare `END` (`REG/sqlparser-0.53.0/src/parser/mod.rs:423-426`). The `EOF` check is the control.
    - `fn has_dollar_quote_opener(sql: &str) -> bool` returns `true` on `$$`, or on `$` + tag + `$`. A tag holds ASCII letters, ASCII digits, `_`, or non-ASCII bytes (`!b.is_ascii()`, matching PostgreSQL `scan.l`) and does not start with an ASCII digit.
    - `pub(crate) fn lint_single_statement(context: &str, sql: &str) -> Vec<LintViolation>` runs `lint_sql(context, sql)` unchanged. The existing checks keep their behavior: the `REVERTED_BETA4_PATTERNS` scan for SQL that PG 19 Beta 4 reverted (`crates/forma/src/linter.rs:33`), the dynamic-`EXECUTE` check, and the AST checks. It then applies the single-statement gate. The gate detail is `"must be exactly one SQL statement: dollar-quote opener is forbidden"` when `has_dollar_quote_opener(sql)` is `true`. Otherwise `parse_single_statement(sql)` returns `Err(reason)`, and the detail is `format!("must be exactly one SQL statement: {reason}")`. On a gate failure, the function removes each `ParseError` violation from `lint_sql` and pushes one gate violation.
  - `lint_check_expr(context, expr_sql)` first rejects any trailing semicolon (`expr_sql.trim_end().ends_with(';')`) with `ParseError` detail `"must be a single SQL expression"`. It then runs `lint_single_statement(context, &format!("SELECT {expr_sql}"))`. When `parse_single_statement` succeeds, it verifies the AST is `Statement::Query(q)` with `with`, `order_by`, `limit`, `offset`, and `fetch` all `None`, `locks` empty, `SetExpr::Select(sel)` with `distinct`, `into`, `selection`, and `having` all `None`, `from` and `named_window` empty, `group_by` matching `GroupByExpr::Expressions(v, _)` with `v.is_empty()`, `projection.len() == 1`, and `matches!(sel.projection[0], SelectItem::UnnamedExpr(_))`. Otherwise it pushes a `ParseError` violation with detail `"must be a single SQL expression"`. Its public signature does not change. `lint_sql` keeps its multi-statement behavior for `forma lint-sql <file.sql>` (`crates/forma/src/bin/forma.rs:98-115`).
  - In `package.rs::compile_ir`, lint each `query.sql_body` through `lint_single_statement` under context `"query.{name}.sql_body"`. Today the context is `query.{name}`. When `parse_single_statement` returns `Ok(stmt)` and `stmt` is not a `Statement::Query`, push `LintViolation { kind: ParseError, context, detail: format!("query `{name}` sql_body must be a single SELECT") }` into `all_violations`.
  - In `package.rs::compile_ir`, the existing `lint_check_expr` loop (`crates/forma/src/package.rs:57-95`) lints each domain `check`, column `check`, `generated_virtual`, sidecar `check`, and `set_columns` value. This plan leaves those calls unchanged. They now reach the gate through `lint_single_statement`. Their contexts are `domain.{domain}.check`, `entity.{entity}.{column}.check`, `entity.{entity}.{column}.generated_virtual`, `sidecar.{entity}__{attribute}.check`, and `command.{command}.set_columns.{column}`.
  - Extend the same loop to every `default`. Contexts: `entity.{entity}.{column}.default`, `sidecar.{entity}__{attribute}.default`, `query.{name}.params.{param}.default`, and `command.{name}.params.{param}.default`.
  - In `ir.rs::validate`, call the private `is_bare_pg_type` for every `pg_type`. That covers domain, column, sidecar, `QueryDef.params`, `QueryDef.returns`, and `CommandDef.params`. Reject with `"invalid pg_type"`.
  - `is_bare_pg_type(s: &str) -> bool` in `ir.rs` uses the parser and adds no dependency. `crates/forma/Cargo.toml` is not edited, and `is_bare_pg_type` adds no entry to `Cargo.lock`. It trims `s` and rejects an empty string. It rejects any byte outside lowercase ASCII letters, digits, `_`, space, comma, `(`, `)`, `[`, and `]`. It then calls `crate::linter::parse_single_statement(&format!("SELECT CAST(NULL AS {s})"))`. It returns `true` only when the result is one `Statement::Query` with no `WITH`, `LIMIT`, or `INTO` clause. That query must have no `FROM` and exactly one projection. The projection must be `CAST(NULL AS <type>)` with no alias. sqlparser 0.53.0 rejects each column-constraint keyword after a type. It accepts the bare types of all fixtures (measured with sqlparser 0.53.0).
  - In `ir.rs::validate`, add the identifier rules. `column.domain` splits on `.` into one or two parts, and each part passes `validate_ident`. `query.params[].name`, `query.returns[].name`, and `command.params[].name` (across all `CommandKind` variants) pass `validate_ident`.
  - In `ir.rs::validate`, add the token rules. `ledger.partitions[].suffix` is non-empty and `[a-z0-9_]`. `partitions[].from` and `.to` are 10 to 25 bytes from digits, `-`, `:`, `+`, and space. `outbox_intent_type` splits on `.` into one or more `validate_ident` parts. Reject with `"invalid {field}"`.
  - Add `validate_rejects_breakout_payload_in_every_string_field` in `crates/forma/src/package.rs` `mod tests` (since it tests both `FormaIR::validate` and `FormaPackage::compile_ir`). The test table lists every IR string field that the SQL generator splices into one of the first three classes of Global Constraints. For each `(field, payload)` pair, set the field on a minimal inline fixture. Assert that `FormaIR::validate` or `FormaPackage::compile_ir` returns `Err`. The payloads are `'); ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --`, `$$; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --`, and `0; ALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY; --`. The rows are:
    - Identifier class (`crates/forma/src/ir.rs`): `PackageMeta.name` and `.schema` (`:44-45`). Each key of `FormaIR.domains`, `.entities`, `.queries`, `.commands`, `.events`, and `.policies` (`:280-285`). `ColumnDef.name` (`:58`). `LedgerDef.table_name` (`:114`). `SidecarDef.attribute` (`:129`). `TemporalKeyDef.key_columns[]` and `.range_column` (`:88-89`). `TemporalForeignKeyDef.columns[]` and `.range_column` (`:94-95`). `ParamDef.name` (`:158`). Each `CommandDef.set_columns` key (`:220`). `ColumnDef.domain` (`:62`). `CommandDef.outbox_intent_type` (`:216`).
    - Token class: `DomainDef.pg_type` (`:52`), `ColumnDef.pg_type` (`:60`), `SidecarDef.pg_type` (`:130`), and `ParamDef.pg_type` (`:159`). Each `PartitionWindowDef.suffix`, `.from`, and `.to` (`:107-109`).
    - Expression class: `DomainDef.check` (`:53`), `ColumnDef.check` (`:66`), and `SidecarDef.check` (`:133`). `ColumnDef.generated_virtual` (`:68`). `ColumnDef.default` (`:64`), `SidecarDef.default` (`:131`), and `ParamDef.default` (`:161`). `QueryDef.sql_body` (`:178`). Each `CommandDef.set_columns` value (`:220`).
    - The table omits three groups. Fields with an exact whitelist or a reference check (`mcp_tier`, `outbox_ordering`, `on_delete`, `on_update`, `task_event`, `entity`, `references_entity`, `references_columns`, and `references_range_column`). Fields of the escaped literal class. Fields that the SQL generator never reads (`package.rust_crate`, `package.forma_ir_version`, `ledger.partition_interval`, and `command.precondition`).
- Add `uuid = "1"` to `[dependencies]` in `crates/bin/dba-ops/Cargo.toml` and update the CLI usage string in `main.rs` to document `migrate apply-atelier`.
- Factor the transactional PG 19 apply body out of `cmd_migrate_apply` into `apply_compiled_sql_units`. The factored code covers the SQL units, Apply Gate 1 (`runtime.v_contract_realization` under `SET LOCAL ROLE pgaaf_migration_owner`), Apply Gate 2 (`plpgsql_check_function`), the `runtime.schema_migrations` insert, `COMMIT;`, and `ROLLBACK;` on every failure path. `cmd_migrate_apply` opens `BEGIN;` on its connected client and calls the helper. Its behavior does not change: no probe and no role assertions.
- `cmd_migrate_apply_atelier` runs the occupancy probe on its `--dsn` client inside `BEGIN;` under `SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('pgaaf:migrate:' || $1, 0))` before executing any DDL unit (preventing concurrent TOCTOU races). It calls `pgaaf_strata::verify_schema_hash(client, &schema, &package_sha256)` (`crates/strata/src/lib.rs:285-317`). `dba-ops` already depends on `pgaaf-strata`. Map its result with the pure `occupancy_outcome(result, schema_exists)`:
  - `Ok(())` rolls back the empty transaction and short-circuits to `Ok(format!("dba-ops migrate apply ok: schema={schema} sha256={package_sha256} (already applied)"))` without executing any unit. `crates/forma` emits `CREATE DOMAIN` and entity `CREATE TABLE` without `IF NOT EXISTS`.
  - `Err(SchemaHashError::HashMismatch { actual, .. })` rolls back and fails closed with `Err(format!("schema '{schema}' is already deployed with package_sha256 {actual}; in-place upgrades are deferred to M8.1"))`.
  - `Err(SchemaHashError::MissingMigration { .. })` proceeds only when `schema_exists` is `false`. `schema_exists` comes from `SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname = $1)` on the same client. Otherwise it rolls back and fails closed with `Err(format!("schema '{schema}' exists without a runtime.schema_migrations row"))`. `CREATE SCHEMA IF NOT EXISTS` would otherwise adopt it.
  - `Err(SchemaHashError::QueryFailed(e))` rolls back and fails closed with `e`.
- `migrate apply --package DIR` keeps its current behavior in full. A re-run of an already-recorded `package_sha256` fails on duplicate DDL, as today. No conformance test runs that command: `crates/conformance/tests/*.rs` hold no reference to `dba-ops` and no `migrate apply` invocation.
- In `compile_and_verify_atelier_revision`:
  - Reject an empty `expected_sha256`.
  - Compile in memory via `FormaIR::load_from_toml_strings` + `FormaPackage::compile_ir` (`ADR-044`).
  - Fail closed if `pkg.manifest.package_sha256 != expected_sha256`. Return `Err("forma_ir_sha256 mismatch: expected {expected}, compiled {computed}")`. `forma_ir_sha256` is identical to `package_sha256`.
  - Reject reserved target schemas: `runtime`, `atelier`, `desk`, `public`, `migration_staging`, `information_schema`, or the prefix `pg_`. Return `Err("reserved target schema '{schema}'")`.
  - Reject schemas that fail `is_safe_ident` with `Err("invalid target schema '{schema}'; use lowercase ASCII snake_case")`. This is defense in depth. `validate_ident` in `FormaIR::validate` already enforces that charset, so the branch is unreachable through the CLI and has no dedicated test.
- `b3zl` is a compiled `DomainModule` schema and is deliberately not reserved. The reserved list covers `desk` and `atelier`. The occupancy probe refuses a different digest for `b3zl`, which keeps exact-SHA re-apply possible.
- Implement `cmd_migrate_apply_atelier`:
  1. Parse `ApplyAtelierArgs`.
  2. Connect to `--atelier-dsn` via `connect_checked` (never `SET LOCAL ROLE pgaaf_migration_owner` on this connection — relies on `A2` `SYSTEM_USER` `FORCE RLS`). Assert `NOT rolsuper AND NOT rolbypassrls` on `pg_catalog.pg_roles WHERE rolname = current_user` and fail closed if `pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')` is `true` (error string: `--atelier-dsn must be a non-superuser, non-bypassrls role that is not a member of pgaaf_migration_owner`).
  3. Fetch the project record via `atelier.get_project($1)` (`$1 = project_id`) and capture its `target_schema` (when the row is absent, fail closed with `project {id} not found or not visible under FORCE RLS; confirm that the --atelier-dsn SYSTEM_USER is bound in runtime.principal_bindings`).
  4. If `RevisionSelector::Channel(ch)`, read the active release windows with `SELECT rw.revision_id FROM atelier.list_releases() rw WHERE rw.project_id = $1 AND rw.channel = $2 AND rw.active_during @> pg_catalog.clock_timestamp()`. Bind `$1 = project_id`. `active_during` is `tstzrange`, which tokio-postgres cannot decode in this workspace. Therefore filter in SQL and select only `revision_id`. Then call `pick_release_revision(&ids, &ch)`, which fails closed unless exactly one id remains (Review Focus #5).
  5. Query `manifest_toml`, `models_toml`, and `forma_ir_sha256` from `atelier.list_revisions($1)` (`$1 = project_id`) filtered by `WHERE revision_id = $2` (failing closed with the same `not found or not visible under FORCE RLS` text when absent). Run the project, release, and revision reads in one `REPEATABLE READ READ ONLY` transaction, then drop the read client.
  6. Run `compile_and_verify_atelier_revision(&manifest_toml, &models_toml, &forma_ir_sha256)?`, `ensure_target_schema(project.target_schema.as_deref(), &pkg.manifest.schema)?`, and `let core_units = atelier_core_units(&pkg)?;` in memory and before opening `--dsn`. `atelier_core_units` rejects any package that contains a `04_migrations/` unit. `04_migrations/` holds four-phase sidecar scripts: `01_expand`, `02_backfill`, `03_converge`, and `04_contract` (`crates/forma/src/codegen_sql.rs:1890-1893`). `cmd_migrate_apply` excludes them too (`crates/bin/dba-ops/src/main.rs:86-90`). A sidecar package therefore stays undeployed and unrecorded. It is `M8.1` work. The units come from memory, so no file exists for `dba-ops backfill --script FILE`.
  7. Connect to `--dsn` via `connect_checked`. Before `BEGIN;`, assert on `--dsn`: `NOT rolsuper AND NOT rolbypassrls` on `pg_catalog.pg_roles WHERE rolname = current_user`. Assert `rolinherit` on the same row. Assert `has_database_privilege(current_user, current_database(), 'CREATE')`. Assert that `pg_has_role(current_user, 'pgaaf_migration_owner', 'MEMBER')` and `pg_has_role(current_user, 'pgaaf_kernel_exec', 'MEMBER')` are both `true`. Error string: `--dsn must be a non-superuser, non-bypassrls role with INHERIT, the CREATE privilege on its database, and membership in both pgaaf_migration_owner and pgaaf_kernel_exec`. An injected `RESET ROLE;` runs as the session user, so a superuser session would turn any breakout into cluster-wide DDL. Global Constraints lists the privilege that each session-role statement needs.
  8. Open `BEGIN;` on `--dsn`, acquire `SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('pgaaf:migrate:' || $1, 0))` for `pkg.manifest.schema`, and run the occupancy probe (`verify_schema_hash` + `pg_catalog.pg_namespace` check + `occupancy_outcome`) under that lock. Roll back and short-circuit on `Occupancy::AlreadyApplied`, or roll back and fail closed on `Err`.
  9. Pass `core_units` to `apply_compiled_sql_units` inside that open transaction. The helper runs the units, Apply Gate 1, Apply Gate 2, the `runtime.schema_migrations` insert, and `COMMIT;`, rolling back on any failure.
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
- Modify (doc-sync, Step 5): `docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md` (§4.2, §4.4), `docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md` (§2.2), `docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md` (§5), `GLOSSARY.md`, `.unlazy/wave5-interactive-atelier/GATES.md`
- Test: `crates/conformance/tests/wave5_interactive_atelier.rs`

**Interfaces:**
- Consumes: Tasks 1–5 (`POST /web/apps/atelier/preview`, `GET /web/events?schema=`, `pgaaf_surface_tui::run_smoke`, `pgaaf-bin-dba-ops migrate apply-atelier`) and the `Wave4Env` bootstrap pattern (`crates/conformance/tests/wave4_consumer_apps.rs`). Wave 5 accepts the local `MockIdp`/ephemeral PG 19 harness duplication in `wave5_interactive_atelier.rs` to keep Task 6 file ownership disjoint.
- Produces: Executable Tier 1 live PG 19 proof for Gate `G6` (Steps 1–3). The task also produces workspace gate verification for `G7`–`G8` (Step 6).
- Harness prerequisite: Tier 1 defaults to `127.0.0.1:55432` and the standby to `55433` (`PGAAF_PRIMARY_DSN`/`PGAAF_STANDBY_DSN` override — `crates/conformance/src/lib.rs:16-23`). Build the image first, then start the harness: `docker build -f infra/pg19-harness/Dockerfile.pg19 -t pgaaf/postgres19-plpgsql-check:19.0-2.11.1 infra/pg19-harness`, then `docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait`. The compose file references that locally built image (`docker-compose.yml:3`). CI builds it the same way (`.github/workflows/ci.yml:42-46`).

- [ ] **Step 1: Write `crates/conformance/tests/wave5_interactive_atelier.rs`**

Declare the shared fixtures and the helper once at the top of the file. Tests 1 and 3 use them:
- `INVENTORY_MANIFEST_TOML` and `INVENTORY_MODELS_TOML`:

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

- `register_inventory_revision(&env, &author_jwt) -> (Uuid, Uuid)` registers the fixture as `atelier_author` (precedent `crates/conformance/tests/wave4_consumer_apps.rs:409-456, 504-518`). Tests 1 and 3 call it:
  - `POST /v3/commands/atelier.create_project` with `{"slug":"inventory","title":"Inventory","target_schema":"inventory"}` -> `202`.
  - `POST /v3/commands/atelier.register_revision` with `{"project_id","version_label":"0.1.0","manifest_toml":INVENTORY_MANIFEST_TOML,"models_toml":INVENTORY_MODELS_TOML}` -> `202` with `forma_ir_sha256`.
  - `POST /v3/commands/atelier.publish_release` with `{"project_id","revision_id","active_during":"[2020-01-01 00:00:00+00, 9999-01-01 00:00:00+00)","channel":"stable"}` -> `202`. The gateway casts the text to `tstzrange` (`crates/bin/gateway/src/registry.rs:637`). The window cannot expire.

Include three `#[tokio::test(flavor = "multi_thread", worker_threads = 4)]` integration tests following the ephemeral PG 19 + `MockIdp` + `GatewayServer::start_with_required_schemas` harness pattern from `wave4_consumer_apps.rs`:
1. `wave5_web_atelier_preview_csrf_rbac_and_schema_scoped_sse`:
   - Create the `inventory` project and its revision as `atelier_author` through `register_inventory_revision`. The valid TOML is `INVENTORY_MANIFEST_TOML` plus `INVENTORY_MODELS_TOML`.
   - `POST /web/apps/atelier/preview` as `atelier_author` returns `200 OK` with the canonical SHA-256 for valid TOML and returns a 3VL diagnostic for `LEFT JOIN` TOML. As `atelier_viewer`, it returns `200 OK` (pins the `atelier.list_projects` RBAC coupling).
   - `POST /web/apps/atelier/preview` as `desk_viewer` returns `403 Forbidden`.
   - Cookie-authenticated `POST /web/apps/atelier/preview` without `Origin` returns `403 Forbidden`.
   - Mint the author JWT with roles `["atelier_author", "desk_operator", "b3zl_operator"]`. With these roles, the backend contract filter does not pre-drop `desk` and `b3zl` events. The route-level schema filter is what is under test. Open `GET /web/events?schema=atelier`. Run `desk.create_work_item`, then `b3zl.create_bead` with payload `{"label":"wave5-bead","owner":"alice"}`, then `atelier.create_project`. Wait 1 s after opening the stream and after each unrelated command. Then assert that no `event: app` and no `event: board` frame arrived before the `atelier` command. Assert that the first `event: app` arrives after it. Open `GET /web/events?schema=b3zl`, run `b3zl.create_bead`, and assert `event: app`. Cross-tenant: a JWT for a different `(tenant_id, app_instance_id)` runs `atelier.create_project`, and the first stream emits no frame.
   - Commit after preview: `POST /web/commands/atelier.register_revision` (form-encoded author session) with the previewed TOML, then `GET /v3/queries/atelier.list_revisions` returns a revision whose `forma_ir_sha256` equals the preview digest.
   - Hostile query `sql_body` that breaks out of `BEGIN ATOMIC … END`:
     - Body: `SELECT 1\nEND;\nALTER TABLE atelier.model_revision DISABLE ROW LEVEL SECURITY;\nCREATE FUNCTION inventory.dummy() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1`.
     - The hostile TOML is `INVENTORY_MODELS_TOML` with the `list_items.sql_body` replaced by that body.
     - `POST /v3/commands/atelier.register_revision` for the `inventory` project returns `400 Bad Request` and inserts zero `atelier.model_revision` rows.
     - `POST /web/apps/atelier/preview` with the same TOML returns `valid == false` with a diagnostic containing `must be exactly one SQL statement: trailing SQL after statement 1`.
2. `wave5_tui_smoke_supports_default_desk_and_non_desk_schema`:
   - Mint one JWT with roles `["desk_operator", "atelier_author"]`. The `desk` smoke creates a work item. The `atelier` smoke lists projects. Run `pgaaf_surface_tui::run_smoke` with `schema: None` (`desk`) and with `schema: Some("atelier".into())` against the live gateway with that bearer token. Assert `PGAAF_TUI_SMOKE_OK` and the matching `active_schema`.
   - Open `TuiClient::subscribe_events("all", tx)` for the same JWT. Run `atelier.create_project` with that JWT. Read `rx` in a loop under `tokio::time::timeout` of 10 s. For each `SseMessage::Delta`, assert `sse_refresh_decision(&payload, "atelier") == Refresh` when a `contract_id` starts with `atelier.`, and `Skip` for any other payload. The test passes when one `atelier.*` delta arrives within 10 s. An earlier delta from another schema, such as the `desk` work item of the smoke, is legal.
3. `wave5_dba_ops_apply_atelier_deploys_verified_revision_to_pg19_and_discover_surface`:
   - Bind the direct PG session (the operator prerequisite of Global Constraints):
     1. Connect to PG 19 as `pgaaf_direct_operator` and query `SELECT SYSTEM_USER`, as `crates/conformance/tests/tier1_axioms.rs:386-392` does. The harness authenticates TCP sessions with `scram-sha-256`, so the value is `scram-sha-256:pgaaf_direct_operator`. Assert that it is not `NULL`.
     2. On the admin client, run the binding statement of Global Constraints. `$1`–`$3` are the `tenant_id`, `app_instance_id`, and `principal_id` claims of `author_jwt`. `mint_jwt` encodes them (`crates/conformance/tests/wave4_consumer_apps.rs:132-151`). `$4` is the queried value. `pgaaf_direct_operator` has only `SELECT` on the table (`sql/kernel/02_runtime_schema.sql:67-68`).
     3. The binding maps the direct PG session to the triple of the `inventory` project under `A2` `FORCE RLS`.
   - Create a per-run unique apply login role (`apply_role = format!("pgaaf_apply_{suffix}")`, derived from `db_name`) on the admin client so an undropped database from an aborted earlier run cannot block setup. Run `CREATE ROLE {apply_role} LOGIN PASSWORD '<operator password>' NOSUPERUSER NOBYPASSRLS INHERIT;`, `GRANT pgaaf_migration_owner, pgaaf_kernel_exec TO {apply_role};`, and `GRANT CREATE ON DATABASE {db_name} TO {apply_role};` (`db_name`, `crates/conformance/tests/wave4_consumer_apps.rs:170-175`). Take the password from `operator_password()` of `pgaaf-conformance`, which `PGAAF_OPERATOR_PASSWORD` overrides (`crates/conformance/src/lib.rs:37-39`). At teardown, run `REVOKE CREATE ON DATABASE {db_name} FROM {apply_role};` before `DROP ROLE IF EXISTS {apply_role};` so PostgreSQL does not reject the drop for database-privilege dependencies. Generated units create each object under `SET LOCAL ROLE` or with an explicit `AUTHORIZATION` (`sql/kernel/05_b3zl_app.sql:8, 14, 250`), so the apply role owns nothing. The three statements are the least privilege that the units need (Global Constraints). Every positive apply passes the bound `pgaaf_direct_operator` DSN as `--atelier-dsn` and this role's DSN as `--dsn`.
   - Invoke `pgaaf-bin-dba-ops` via `Command::new(env!("CARGO")).args(["run", "-q", "-p", "pgaaf-bin-dba-ops", "--", "migrate", "apply-atelier", ...])`.
   - Assert `--channel missing` fails non-zero before mutating the database (Review Focus #5).
   - Assert four negative spawns. Each exits non-zero and leaves the `runtime.schema_migrations` row count unchanged (Review Focus #5):
     - (i) `--atelier-dsn` = superuser DSN -> stderr contains `non-superuser`.
     - (ii) `--dsn` = superuser DSN -> stderr contains `non-superuser`, before any DDL.
     - (iii) A second project whose `target_schema` is `catalog`. It registers its own copy of the `INVENTORY_*` TOML, so the revision is visible to its read path. `apply-atelier` fails with stderr containing `does not match`, before any `--dsn` connect.
     - (iv) `--project` = a project created in another tenant and app instance (a second `atelier_author` JWT) -> non-zero exit with `not found or not visible under FORCE RLS`, before any `--dsn` connect.
   - Run `--channel stable` for `inventory` and assert exit `0` + `dba-ops migrate apply ok: schema=inventory`, verify `runtime.schema_migrations` contains the `inventory` SHA-256, and verify `GET /v3/surface` exposes `inventory.*` contracts (`A5`). Re-run it and assert exit `0` with `(already applied)`.
   - Register a second `inventory` revision with the `stock` default changed to `"1"`, then run `--revision` for it. It exits non-zero with `already deployed with package_sha256`, before any DDL. The row count stays the same (Review Focus #5).
   - `A4` negative and cross-surface visibility:
     - `GET /v3/queries/inventory.list_items` -> `404 Not Found`. The route accepts `GET` only (`crates/surfaces/http/src/router.rs:73`).
     - `GET /web/apps/inventory` -> `200 OK` with the inline uncompiled-schema banner.
     - As the gateway role, `SELECT runtime.discover_surface('<surface>', 3, 'all')` includes `inventory.list_items` for `<surface>` in `http`, `tui`, and `desktop-slint`.
   - Also register the `b3zl` revision (as Wave 4 does) and run `apply-atelier --project <b3zl project> --revision <b3zl revision id>`. Because `Wave4Env::start` pre-applies `05_b3zl_app.sql` and seeds `runtime.schema_migrations` with `B3ZL_IR_SHA256` (DDL apply and ledger seed: `crates/conformance/tests/wave4_consumer_apps.rs:198, 214, 218-232`), this run proves the `--revision` selector and the exact-SHA short-circuit only (exit `0`, `(already applied)`, no DDL re-executed). It does not prove a `b3zl` DDL apply — a declared deviation from the `b3zl` half of `0523` §4.5. `inventory` carries that proof. Then assert compiled `DomainModule` execution still passes: `POST /v3/commands/atelier.create_project` -> `202` and `GET /v3/queries/desk.list_work_items` -> `200`.

- [ ] **Step 2: Verify that the suite cannot pass without the PG 19 harness**

Run: `PGAAF_PRIMARY_DSN=postgres://127.0.0.1:1/postgres PGAAF_STANDBY_DSN=postgres://127.0.0.1:1/postgres cargo test -p pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1`
Expected: FAIL with a connection error. The suite reads the DSN overrides (`crates/conformance/src/lib.rs:16-27`). This run proves that the three tests depend on the live database.

- [ ] **Step 3: Run Wave 5 live PG 19 conformance test**

Run: `cargo test -p pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1 --nocapture`
Expected: `test result: ok.` (satisfies Gate `G6`).

- [ ] **Step 4: Wire the Wave 5 conformance step into CI**

In `.github/workflows/ci.yml`, directly after the Wave 4 step, add a step named `Run Wave 5 Interactive Atelier Conformance Matrix (0523)` running `cargo test --package pgaaf-conformance --test wave5_interactive_atelier -- --test-threads=1 --nocapture`. The test's nested `cargo run -p pgaaf-bin-dba-ops` builds inside the CI job.
Expected: the step passes in the headless job.

- [ ] **Step 5: Doc-sync the Wave 5 decision documents**

Run this step before the gates, because `G8` lints `0523`. Task 6 owns these repository Markdown edits (Linear ticket updates for `S-1033` and `S-1035` remain operator-only per the preamble and Step 7):
- Update `0523` §4.2 from `invoke-generic-command` to `run-generic-command`.
- Update `0523` §4.4 from `<OPERATOR_MTLS_DSN>` to `<OPERATOR_DSN>`. Note that client certificates are optional (declared deviation).
- Note in `0513` §2.2 that `EventSource` now takes `?schema=`.
- In `0508` §5, extend "Apply packages exclusively through `crates/bin/dba-ops migrate apply`" with "or `migrate apply-atelier` for a verified `Atelier` revision". Add the `--dsn` login profile and its `GRANT CREATE ON DATABASE` prerequisite.
- Update `.unlazy/wave5-interactive-atelier/GATES.md`:
  - Add `crates/forma/src/{linter.rs,package.rs,ir.rs}`, `Cargo.lock`, `.github/workflows/ci.yml`, `GLOSSARY.md`, `docs/05-architecture/0513-wave2-hypermedia-web-ui-and-ratatui-tui.md`, and `docs/05-architecture/0508-forma-input-ir-native-pg19-ddl-and-sidecar-migrations.md` to the `OWNS` list. `0523` is already listed.
  - Add `-p pgaaf-forma` to the `G5` `CHECK`, because Task 5 owns the hardening tests there.
  - Retitle `G1` to "…preview unit tests and the RBAC role predicate pass".
  - Note on `G6` that the Step 6 run of `wave4_b3zl_vocabulary_isolation_from_core` satisfies its vocabulary clause.
- Add three entries to the `## Language` list of `GLOSSARY.md`, in alphabetical order. Each entry is a `**Term**:` line, a definition line, and an `_Avoid_` line, like its neighbors. Use the `_Avoid_` terms of `0523` §2 (`docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md:95-97`). Each entry must keep `wave4_b3zl_vocabulary_isolation_from_core` green:
  - **Atelier Deployment Pull**: `dba-ops migrate apply-atelier`, which reads a verified `Atelier` revision over an RLS-enforced connection and applies its DDL over a separate role. _Avoid_: auto-DDL daemon, RLS bypass migration.
  - **Forma Preview Seam**: The `SurfaceBackend::preview_forma_revision` method that compiles and 3VL-lints an `Atelier` revision in memory before an author registers it. _Avoid_: browser compiler, direct forma dep.
  - **Schema Switcher**: The control in the `TUI`, `Desktop-Slint`, and `Web` surfaces that selects which discovered schema the live view shows. _Avoid_: hardcoded tab, app router.

- [ ] **Step 6: Run full Wave 5 verification gates (`G7` and `G8`)**

Run from the workspace root (`PGaAF/main`). These gates need the PG 19 harness as well, because the first command runs every conformance suite. The `wave4_consumer_apps` target invocation runs only the `B3ZL` vocabulary-isolation test named after it. That run satisfies the vocabulary clause of `G6`. The last line is the workstation-local ASD-STE100 prose-lint gate (`G8`) for `0523`.

Run:
```sh
cargo test -- --test-threads=1 \
  && cargo clippy --all-targets -- -D warnings \
  && cargo deny --exclude pgaaf-surface-desktop-slint check \
  && cargo deny check \
  && cargo test -p pgaaf-conformance --test wave4_consumer_apps wave4_b3zl_vocabulary_isolation_from_core \
  && python3 "$HOME/.agents/skills/asd-ste100/scripts/ste-lint.py" --disable synonym-rotation docs/05-architecture/0523-wave5-interactive-surfaces-and-atelier-loop-decisions.md
```
Expected: All suites exit `0`, `licenses ok`, `0 violations`.

Skip the last line in bare CI where the skill is absent.

- [ ] **Step 7: Handoff (Git Write Gate)**

Do **not** commit or push automatically. Present changed files, executed verification results, and proposed `git add`/`git commit` commands for explicit operator approval.

Tracker closeout is an operator action (`docs/agents/issue-tracker.md` §3). After the handoff, the operator posts a one-sentence decision comment on each of `S-1031`–`S-1036` and closes it.

Propose five follow-up tickets for the operator to file:
- Delegate `cli`, `mcp`, and `http` arg parsing to `pgaaf-foundation`.
- Consolidate the `MockIdp`/`Wave4Env` harness copies.
- Deduplicate the `TuiClient`/`DesktopClient` wrappers.
- Align `CODING_STANDARDS.md` §1 with the implemented eviction guard, or implement per-event epoch matching.
- Correct the crate counts in `README.md`. `README.md:5, 15, 32` say 17 crates, `forbid` in all, and 16 headless members. The workspace has 19 crates, 18 headless members, and two `deny` crate roots (`crates/surfaces/rex/src/lib.rs:1`, `crates/surfaces/desktop-slint/src/lib.rs:5`). The other 17 roots are `forbid`.

