---
type: architecture
title: Milestone M10 Wave 8 Conflict Resolution UX, SSE Reconnect Backfill, Rex Live Panes, and Online KEK Rotation Decisions
description: Locked Milestone M10 decisions (ADR-068 to ADR-071) for P0009 conflict UX, SSE reconnect backfill, live Rex panes, and online KEK rotation.
tags: [architecture, m10, wave8, conflict-ux, sse, backfill, rex, osc, kek-rotation, pg19]
timestamp: 2026-12-23
provenance: mixed
status: ratified
related: [docs/0322, docs/0331, docs/0501, docs/0502, docs/0504, docs/0513, docs/0519, docs/0523, docs/0528, docs/0531, docs/0541, docs/0549, docs/0598]
---

# Milestone M10 Wave 8 Conflict Resolution UX, SSE Reconnect Backfill, Rex Live Panes, and Online KEK Rotation Decisions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Structured P0009 Wire Payload and Fail-Fast Retry Posture (q1, ADR-068)](#41-structured-p0009-wire-payload-and-fail-fast-retry-posture-q1-adr-068)
  - [4.2. Three-Surface Conflict UX and Strict 409 Disambiguation (q4, ADR-068)](#42-three-surface-conflict-ux-and-strict-409-disambiguation-q4-adr-068)
  - [4.3. Durable SSE Backfill Source and Canonical (TLI, LSN) Cursor (q2, ADR-069)](#43-durable-sse-backfill-source-and-canonical-tli-lsn-cursor-q2-adr-069)
  - [4.4. Eviction-First Backfill Handoff, Route Parity, and Cursor Persistence (q5, ADR-069)](#44-eviction-first-backfill-handoff-route-parity-and-cursor-persistence-q5-adr-069)
  - [4.5. Live Rex Pane CLI Bridge and OSC 7501 State Mapping (q3, ADR-070)](#45-live-rex-pane-cli-bridge-and-osc-7501-state-mapping-q3-adr-070)
  - [4.6. Rex init.lua Live Pane Schema and Headless CI Verification (q6, ADR-070)](#46-rex-initlua-live-pane-schema-and-headless-ci-verification-q6-adr-070)
  - [4.7. Online Zero-Ledger-Rewrite KEK Rotation and Multi-Version KekRing (Pre-Decided, ADR-071)](#47-online-zero-ledger-rewrite-kek-rotation-and-multi-version-kekring-pre-decided-adr-071)
- [5. Routine Choices](#5-routine-choices)
- [6. Verified Facts](#6-verified-facts)
- [7. Risks](#7-risks)
- [8. Deferred](#8-deferred)
- [9. Open Threads](#9-open-threads)
- [10. Detailed Implementation Plan](#10-detailed-implementation-plan)
  - [10.1. Phased Implementation Plan and File Target Allowlist](#101-phased-implementation-plan-and-file-target-allowlist)
  - [10.2. SQL, Wire, Crypto, and Telemetry Contracts](#102-sql-wire-crypto-and-telemetry-contracts)
  - [10.3. Operator CLI Help Strings, JSON Schemas, and Error Messages (Strict STE100)](#103-operator-cli-help-strings-json-schemas-and-error-messages-strict-ste100)
    - [10.3.1. Help Strings](#1031-help-strings)
    - [10.3.2. JSON Output Fields and Exit Codes](#1032-json-output-fields-and-exit-codes)
    - [10.3.3. Error Messages](#1033-error-messages)
  - [10.4. Operator Runbook Procedures (Strict STE100)](#104-operator-runbook-procedures-strict-ste100)
    - [10.4.1. Zero-Downtime Online KEK Rotation (V1 to V2)](#1041-zero-downtime-online-kek-rotation-v1-to-v2)
    - [10.4.2. Post-Failover SSE Resync and Batched Outbox Pruning](#1042-post-failover-sse-resync-and-batched-outbox-pruning)
  - [10.5. Conformance Matrix and Verification Commands](#105-conformance-matrix-and-verification-commands)
- [11. Navigation](#11-navigation)

</details>

---

## 1. Summary

This specification locks all Milestone `M10` (Wave 8) architecture decisions (`ADR-068` through `ADR-071`) under Project `P-S-15` (`PGaAF-v3 / 05-Operations-Failover-and-Observability`). An interactive visual architecture companion accompanies this document at [0556-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions-visual.html](0556-m10-wave8-conflict-ux-sse-backfill-and-rex-live-panes-decisions-visual.html).

Milestone `M10` is the final milestone of `P-S-15`. It delivers four capabilities inside the [Axiom Core (`A1`–`A8`)](0502-axiom-core-rejection-gate-and-workspace-dag.md) boundary:

1. **Interactive `P0009` Conflict Resolution UX (`ADR-068`):** `ProblemDetails` adds a typed `ConflictContext` (`entity_key`, `expected_ledger_seq`, `actual_ledger_seq`, optional `server_head` under `FORCE RLS`). Live requests detect `P0009` inside PG 19 commit routines (preserving Step 1 idempotent replay) and populate `server_head` via primary-pinned lookup. All commands fail fast with HTTP `409`. Surfaces disambiguate `urn:pgaaf:error:precondition-conflict` from `urn:pgaaf:error:policy-epoch-stale` and render reload/reapply dialogs with a safe reload-only fallback.
2. **Eviction-First `(TLI, LSN)` SSE Reconnect Backfill (`ADR-069`):** `runtime.outbox` adds `commit_tli`, `commit_lsn`, `contract_id`, and `channel` with a `SECURITY DEFINER` `runtime.read_sse_backfill(...)` routine owned by `pgaaf_kernel_exec` (zero new tables). All three SSE endpoints (`/v3/events/{contract_id}`, `/web/events`, `/v3/a2ui/stream`) emit `id: <tli>:<lsn>:<outbox_seq>` and subscribe to evictions and live broadcasts before verifying `policy_epoch` and querying backfill on the primary. They deduplicate overlap with an exact `HashSet<i64>` and emit `event: resync` on stale timelines, retention gaps, `> 256` overflow, or broadcast lag.
3. **Live Rex Status Panes over OSC `7501` / `7577` (`ADR-070`):** `pgaaf rex watch` (including `--smoke`) and `pgaaf rex status` consume gateway SSE and discovery with `(TLI, LSN)` backfill and policy eviction. PTY output stays within upstream Rex OSC `7501` states (`blocked` + `kind=question` for conflict, `blocked` + `kind=auth` for revoked) using Base64 `msg` tokens. It signs OSC `7577` resume frames carrying `last_event_id` with zero secrets and extends `emit_lua` with deterministic `live_pane` tables verified by `luaparse-rs` AST and golden `sha256` checks.
4. **Online Zero-Ledger-Rewrite KEK Rotation (`ADR-071`):** `crates/strata` adds pure-Rust `KekRing` (`Zeroizing<[u8; 32]>`, `PGAAF_TENANT_KEK_RING`, full `PGAAF_TENANT_KEK_HEX` v1 compatibility). `Gateway` unwraps any `runtime.tenant_keys.kek_version` via `KekProvider` on both write provisioning and audit decryption and wraps new DEKs under `KekRing::active()`. `dba-ops tenant rotate-kek` re-wraps `runtime.tenant_keys` online as `pgaaf_direct_operator` over verified mTLS via `SECURITY DEFINER` routines with zero `A3` Fact Ledger writes.

```mermaid
---
title: Milestone M10 Wave 8 Architecture — Conflict UX, SSE Backfill, Rex Panes, and Online KEK Rotation
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart LR
    WEB["Web Surface (HTML dialog + <=2KB JS)"]
    TUI["TUI Surface (Modal + Last-Event-ID)"]
    SLINT["Desktop-Slint (GUI Lane + Conflict Dialog)"]
    REX["Rex CLI (pgaaf rex watch + OSC 7501/7577 + init.lua)"]
    FND["crates/foundation (ConflictContext + SseLineParser + Resync)"]
    GW["crates/bin/gateway (PgGatewayBackend + KekRing + Eviction-First SSE)"]
    PG["PG 19 Primary (runtime.outbox Backfill + P0009 DETAIL + tenant_keys)"]
    DBA["dba-ops tenant rotate-kek (pgaaf_direct_operator + mTLS)"]

    WEB --> FND
    TUI --> FND
    SLINT --> FND
    REX --> FND
    FND -- "HTTP/SSE + Last-Event-ID + 409 ConflictContext" --> GW
    GW -- "read_sse_backfill + ensure_tenant_key + Decide/Commit" --> PG
    DBA -- "list_tenant_keys_for_rotation + rotate_tenant_key" --> PG
```

Diagram summary: All interactive surfaces consume `ConflictContext` and `(TLI, LSN)` SSE backfill cursors through `crates/foundation` and `Gateway`. PostgreSQL 19 serves `P0009` `DETAIL` payloads, `runtime.outbox` SSE backfill via `SECURITY DEFINER`, and online `runtime.tenant_keys` KEK rotation via `dba-ops`.

## 2. Terms

Full platform vocabulary lives in [GLOSSARY.md](../../GLOSSARY.md) and [GLOSSARY-MAP.md](../../GLOSSARY-MAP.md). Terms locked in `M10`:

- **ConflictContext:** Typed `RFC 9457` extension payload emitted on `P0009` optimistic-concurrency mismatches. It carries the entity key, expected and actual **Fact Ledger** sequences, and authorized server head snapshot. Avoid: `raw 409 string`, `policy revocation error`.
- **KekRing:** Pure-Rust multi-version master key ring in **Strata** holding active and historical master keys in zeroized memory. **Gateway** unwraps any key version while `dba-ops` rotates tenant keys online without rewriting **Fact Ledgers**. Avoid: `single static KEK`, `in-DB key ring`.
- **RexLivePane:** Live Rex terminal status pane bridge consuming `(TLI, LSN)` event streams and **Principal Policy Epoch** revocations. It emits OSC `7501` status frames, SHA-256 MAC OSC `7577` resume payloads, and `init.lua` pane hooks. Avoid: `Lua daemon`, `raw PTY scraper`.
- **SseBackfillCursor:** Canonical `(tli, lsn, seq)` event cursor carried in SSE `id` frames and HTTP `Last-Event-ID` headers to replay missed events under `FORCE RLS` and detect post-failover timeline jumps. Avoid: `bare timestamp cursor`, `unauthenticated offset`.

Key platform roles and protocols referenced below (defined in [0502](0502-axiom-core-rejection-gate-and-workspace-dag.md), [0504](0504-gather-decide-commit-abi-and-outbox-rls.md), and [0322](../03-research/0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md)):

- **`pgaaf_gateway_role` / `pgaaf_kernel_exec` / `pgaaf_direct_operator`:** Non-superuser `NOINHERIT` PG 19 roles. `pgaaf_gateway_role` executes pooled gateway sessions. `pgaaf_kernel_exec` owns zero tables and owns `SECURITY DEFINER` runtime/domain routines. `pgaaf_direct_operator` runs direct mTLS operator CLI commands (`dba-ops`).
- **`desk` / `A2UI` / `OSC 7501` / `OSC 7577`:** `desk` is the schema name for the `LedgerDesk` reference domain. `A2UI` is the Google Agent-to-UI v1.0 streaming surface. `OSC 7501` reports PTY program status and `OSC 7577` signs terminal resume metadata using `OSC7577_TOKEN` injected by Rex (omitted silently when unset).
- **`SessionTimeouts`:** Operator CLI timeout guard (`--lock-timeout`, default `5000` ms, and `--statement-timeout`, default `30000` ms) from [0331](../03-research/0331-pg19-extensions-grill-decisions.md) `q7`.

## 3. Why

Milestones `M9` ([0549](0549-wave7-production-ops-failover-and-telemetry-decisions.md)) and `M9.1` ([0531](0531-m9-1-pitr-repack-and-tenant-offboarding-decisions.md)) closed failover chaos, telemetry, PITR drills, `REPACK (CONCURRENTLY)`, hybrid quotas, and `A3` crypto-shredding. Four user-facing and operational seams remained to complete `P-S-15`:

1. Concurrent edits returned raw `P0009` `409` errors with no structured `ConflictContext`. `TUI`, `Web`, and `GatewayHttpClient::subscribe_events` also conflated HTTP `409` responses with `policy_epoch` revocation.
2. SSE endpoints (`/v3/events/{contract_id}`, `/web/events`, `/v3/a2ui/stream`) emitted no `id:` cursor and ignored `Last-Event-ID`, dropping missed updates across reconnects and failover promotions.
3. `crates/surfaces/rex` emitted only static `init.lua` contract maps and single-shot `--rex-osc` frames with no live SSE status pane bridge.
4. `runtime.tenant_keys` reserved `kek_version` ([0531](0531-m9-1-pitr-repack-and-tenant-offboarding-decisions.md) §8), but `Gateway` ignored `kek_version` on both `load_or_create_tenant_dek` and `decode_fact_payload_for_tenant`, and `dba-ops` lacked an online KEK re-wrapping command.

**Non-Goals:** External cloud KMS adapters (AWS/GCP KMS, Vault), automatic server-side `P0009` retries, and an autonomous outbox pruning daemon remain outside `M10` scope (detailed in [§8 Deferred](#8-deferred)).

This specification locks all four pillars before implementation begins.

## 4. Locked Decisions

Question IDs (`q1`–`q6`) below trace each locked decision back to its design-grill thread.

### 4.1. Structured P0009 Wire Payload and Fail-Fast Retry Posture (q1, ADR-068)

**Decision:** **Option D (Hybrid A+B) — Add a typed `ConflictContext` (`entity_key`, `expected_ledger_seq`, `actual_ledger_seq`, optional `server_head` JSON object capped at `8,192` bytes under `FORCE RLS`) to `ProblemDetails`. Live command handlers keep synthetic placeholder slices (minimal aggregate state populated with `ledger_seq = cmd.expected_ledger_seq`) so PG 19 commit routines execute Step 1 idempotent replay ([0504](0504-gather-decide-commit-abi-and-outbox-rls.md)) before checking `expected_ledger_seq`. This prevents network retries with the same `idempotency_key` from raising spurious `P0009` errors. Parse PG `P0009` `DETAIL` JSON and run a primary-pinned read-only `FORCE RLS` head lookup after rolling back the aborted write transaction. Populate `ConflictContext` via unit-tested `map_decide_err(...)` for unit tests and any non-placeholder pure-Rust `Decide` callers. Fail fast with HTTP `409` on all commands, retiring silent gateway retries (`ErrorCatalog` keeps `retryable = true` so non-interactive callers re-gather and retry explicitly).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| A: Full `ConflictContext` + fail-fast interactive + opt-in non-interactive server retry | good | good | mixed | good |
| B: Minimal `ConflictContext` (no `server_head`) + fail-fast `409` on all commands | mixed | good | good | good |
| C: Automatic 3-attempt jittered server retries on all commands | mixed | mixed | poor | mixed |
| **D: Hybrid A+B — Full `ConflictContext` (with `server_head`) + uniform fail-fast `409`** | good | good | mixed | good |

- **Why D won (and weakest axis):** Option D gives `Web`, `TUI`, and `Desktop-Slint` one-round-trip `server_head` diffs while keeping Step 1 idempotent replay ahead of `P0009`. Non-interactive callers still see `retryable: true` on `P0009` and retry with a fresh `expected_ledger_seq`. Its weakest axis is risk because updating `Forma` SQL codegen for `P0009` `DETAIL` JSON regenerates `forma/dist/*` SQL unit digests and requires a primary-pinned post-abort head lookup on commit-race conflicts.
- **Why A lost:** Maintaining an opt-in server retry loop adds hidden double-gather latency without helping interactive users.
- **Why B lost:** Omitting `server_head` forces every surface to issue a second round-trip `GET` before rendering a conflict diff.
- **Why C lost:** Silent server retries on interactive edits can overwrite concurrent changes without user consent.

### 4.2. Three-Surface Conflict UX and Strict 409 Disambiguation (q4, ADR-068)

**Decision:** **Combined `A+B` — Disambiguate HTTP `409` strictly by `RFC 9457` `type` (`urn:pgaaf:error:precondition-conflict` vs `urn:pgaaf:error:policy-epoch-stale`) via `HttpError::is_precondition_conflict()` and `is_policy_epoch_stale()` across `GatewayHttpClient`, `Web`, `TUI`, and `Desktop-Slint`. Render interactive conflict resolution with Reload and one-click Reapply (`actual_ledger_seq` plus a fresh `idempotency_key` to prevent `P0010` collisions) when `server_head` is present and the command takes `expected_ledger_seq`. Fall back to a Reload-only conflict banner when reapply is unsafe or `server_head` is absent. `Web` returns HTTP `409 text/html` rendering `<dialog open id="conflict-dialog">` on browser form POSTs (zero-JS fallback, `INLINE_JS <= 2,048` B) and `409 application/problem+json` on JSON requests. `TUI` opens a `ratatui` modal (`[r]` reload, `[a]` reapply, `[Esc]` cancel), tested at `60x20` and `--smoke`. `Desktop-Slint` adds `ConflictDialogState` and `reload-after-conflict` / `reapply-conflict` callbacks in `ui/app.slint` verified in `gui-slint-lane` (the isolated `cargo test --package pgaaf-surface-desktop-slint` lane).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A+B: Strict `409` disambiguation + Reload/Reapply dialogs with Reload-only fallback** | good | good | good | good |
| A: Strict `409` disambiguation + Reload/Reapply dialogs only | good | good | good | good |
| B: Strict `409` disambiguation + Reload-only banners | mixed | good | good | good |
| C: Client-side JS fetch conflict merge in Web + text-only TUI/Slint | mixed | mixed | poor | good |

- **Why A+B won:** Option A+B scores `good` on every axis. Matching `ProblemDetails.type` eliminates the live `409 -> Revoked` conflation bugs in `crates/foundation/src/gateway_client.rs`, `crates/surfaces/tui/src/client.rs`, and `crates/surfaces/web/src/router.rs`. Combining one-click reapply with a safe reload-only fallback handles both normal updates and degraded head lookups cleanly inside the `2,048`-byte `INLINE_JS` budget ([0513](0513-wave2-hypermedia-web-ui-and-ratatui-tui.md)).
- **Why pure A lost:** Always assuming reapply eligibility breaks when a post-abort head lookup fails (`server_head: None`) or a command lacks an `expected_ledger_seq` field.
- **Why pure B lost:** Requiring manual re-entry on every conflict adds unnecessary friction for routine updates.
- **Why C lost:** Client-side JS merge logic threatens the `2,048`-byte `INLINE_JS` cap and leaves `TUI` and `Desktop-Slint` without structured conflict dialogs.

### 4.3. Durable SSE Backfill Source and Canonical (TLI, LSN) Cursor (q2, ADR-069)

**Decision:** **Option D (Hybrid A+B) — Extend `runtime.outbox` with `commit_tli integer NOT NULL`, `commit_lsn pg_lsn NOT NULL`, `contract_id text NOT NULL`, and `channel text NOT NULL` plus `idx_outbox_sse_backfill (tenant_id, app_instance_id, outbox_seq)` and partial `idx_outbox_delivered_prune (created_at, outbox_seq) WHERE status = 'delivered'` (zero new tables, single atomic write per commit). Expose backfill strictly through a primary-pinned `SECURITY DEFINER` routine `runtime.read_sse_backfill(...)` owned by `pgaaf_kernel_exec` (`SET search_path = pg_catalog, pg_temp`). Because `outbox_kernel_and_tenant_instance` exempts `pgaaf_kernel_exec`, `read_sse_backfill` enforces tenant/instance isolation in SQL via `runtime.is_trusted_pooled_session()`, `pg_catalog.error_on_null(runtime.current_tenant_id())`, `pg_catalog.error_on_null(runtime.current_app_instance_id())`, and `p_allowed_contracts`. Emit canonical cursor `<tli>:<lsn>:<outbox_seq>`, clamp replay to `1..=256`, and emit `event: resync` on stale `TLI`, tenant-scoped retention gap, or cap overflow.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| A: Dedicated `FORCE RLS` `runtime.sse_event_log` table | good | good | mixed | mixed |
| B: Direct `SELECT` on extended `runtime.outbox` | good | mixed | mixed | good |
| C: In-memory gateway ring buffer only | mixed | poor | poor | good |
| **D: Hybrid A+B — Extended `runtime.outbox` + `SECURITY DEFINER` `runtime.read_sse_backfill(...)`** | good | good | mixed | good |

- **Why D won (and weakest axis):** Option D adds zero new runtime tables and zero extra write amplification per commit while preserving `A2` tenant isolation. `pgaaf_gateway_role` receives `EXECUTE` on `runtime.read_sse_backfill(...)` and zero direct `SELECT` on `runtime.outbox`. Existing outbox workers already mark rows `status = 'delivered'` in place without deleting them. Its weakest axis is risk because `delivered` outbox rows must stay retained for the 24-hour SSE backfill window before batched operator pruning. Offboarding already scrubs `runtime.outbox` payloads (`offboard.rs`) and bumps `policy_epoch` so offboarded streams abort with `revoked` first.
- **Why A lost:** Adding a second event-log table duplicates outbox payloads and adds an extra indexed insert to every write transaction.
- **Why B lost:** Granting direct `SELECT` on `runtime.outbox` to `pgaaf_gateway_role` weakens `A2` isolation established in [0504](0504-gather-decide-commit-abi-and-outbox-rls.md).
- **Why C lost:** An in-memory ring buffer loses events across gateway restarts and multi-gateway load balancing.

### 4.4. Eviction-First Backfill Handoff, Route Parity, and Cursor Persistence (q5, ADR-069)

**Decision:** **Option A — Enforce eviction-first, subscribe-before-query handoff across `/v3/events/{contract_id}`, `/web/events`, and `/v3/a2ui/stream`. First, subscribe to `subscribe_policy_evictions()` and live `subscribe_events()` (with shared `event_tx` / `eviction_tx` capacity `>= 1024` and scoped channel capacity `512`) before querying PostgreSQL. Second, when `Last-Event-ID` is present, verify `policy_epoch` and execute `runtime.read_sse_backfill(...)` in one primary-pinned read-only transaction. Call standalone `verify_policy_epoch(&auth)` only when `Last-Event-ID` is absent, returning HTTP `409 Policy Epoch Stale` if stale or `event: revoked` on eviction. Third, emit backfilled frames with `id: <tli>:<lsn>:<outbox_seq>` (coalesced into 1 HTML render on `/web/events` and 1 `updateDataModel` on `/v3/a2ui/stream`), or emit `event: resync` on stale `TLI`, retention gap, or `> 256` overflow. Fourth, drain `coalesce_event_stream` deduplicating against an exact `HashSet<i64>` of backfilled `outbox_seq` values and propagating broadcast lag across every forwarder hop via sentinel items into `CoalescedEvent::Resync` (`reason = "broadcast_lag"`) or fail-closed `CoalescedEvent::Revoked`. `Web` uses browser-native `EventSource` `Last-Event-ID` plus `resync` reload inside `INLINE_JS <= 2,048` B. `TUI`, `Desktop-Slint`, and `Rex` reconnect with bounded jittered exponential backoff (`250 ms` base, `2x` multiplier, `10 s` cap, full jitter), send `Last-Event-ID` via `GatewayHttpClient`, and persist cursors in memory (with `Rex` also atomically caching per-profile/per-schema files `<state_dir>/rex_cursor_<profile>_<schema>.json`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Eviction-first + subscribe-before-query handoff across HTTP, Web, and A2UI** | good | good | good | good |
| B: Backfill on `/v3/events/{contract_id}` only, with full refresh on Web and A2UI | mixed | mixed | good | good |
| C: Query backfill before subscribing to live broadcast | mixed | poor | poor | good |

- **Why A won:** Option A scores `good` on every axis. Subscribing to policy evictions and live broadcasts before verifying `policy_epoch` and querying `runtime.read_sse_backfill(...)` prevents missed events and revocations during the connection window. Exact-set deduplication avoids dropping out-of-order concurrent commits, and lag sentinels enforce fail-closed eviction and resync across [CODING_STANDARDS.md](../../CODING_STANDARDS.md) §1.
- **Why B lost:** Omitting backfill on `/web/events` and `/v3/a2ui/stream` breaks uniform `(TLI, LSN)` cursor behavior across surfaces.
- **Why C lost:** Querying the database before subscribing to live broadcast drops events committed between the query snapshot and subscription start.

### 4.5. Live Rex Pane CLI Bridge and OSC 7501 State Mapping (q3, ADR-070)

**Decision:** **Option D (Hybrid A+B) — Add `pgaaf rex watch [--schema SCHEMA] [--contract CONTRACT] [--last-event-id CURSOR] [--smoke]` and `pgaaf rex status [--schema SCHEMA]` in `crates/bin/cli`, inheriting global `--gateway`, `--state-dir`, and `--format` (`--output`) from root `Cli` `GlobalOpts`. `pgaaf rex watch` subscribes to `GET /v3/events/{contract}` (default `contract = "all"`, default `schema = "desk"`) via `GatewayHttpClient` with `(TLI, LSN)` backfill and policy-epoch eviction. `pgaaf rex status` calls `GET /v3/surface?surface=rex&tier=all` and reads `<state_dir>/rex_cursor_<profile>_<schema>.json` for `last_event_id`. Because `GET /v3/surface` and `GET /v3/events/{contract}` serve read-only requests, `pgaaf rex status` and `watch` handle `409 is_precondition_conflict()` defensively while live `conflict` OSC `7501` frames originate from command-issuing CLI and TUI workflows (`--rex-osc`). Add `RexStatusState::Idle` (`"idle"`) to `crates/surfaces/rex/src/osc.rs` so OSC `7501` covers all 6 upstream states (`idle`, `working`, `blocked`, `done`, `error`, `clear`). Map `conflict` to `state=blocked:kind=question` with Base64 `msg` `conflict:<entity_key>` and `revoked` to `state=blocked:kind=auth` with Base64 `msg` `revoked:epoch=<N>`. Emit SHA-256 MAC-authenticated OSC `7577` resume frames carrying `{cwd, argv, intent, schema, last_event_id}` (zero secrets, skipped when `OSC7577_TOKEN` is unset). Expose first-class `conflict` and `revoked` semantic states in `emit_lua` `live_pane.states` and `pgaaf rex watch`/`status` JSON output.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| A: Strict OSC `7501` wire states only | good | good | good | good |
| B: Non-standard `state=conflict` and `state=revoked` on OSC `7501` wire | good | mixed | mixed | good |
| C: Live status inside `pgaaf tui --rex-osc` only | poor | mixed | good | good |
| **D: Hybrid A+B — Strict OSC `7501` wire + structured `msg` + first-class Lua/JSON states** | good | good | good | good |

- **Why D won:** Option D scores `good` on every axis. Staying inside upstream Rex's 6 valid OSC `7501` states prevents parser drops on live terminals. Structured `msg` tokens and `live_pane.states` give Rex Lua widgets distinct `conflict` and `revoked` styling.
- **Why A lost:** Raw `blocked` wire states without structured `msg` tokens or Lua `live_pane.states` leave Rex widgets unable to distinguish conflict prompts from auth revocations.
- **Why B lost:** Emitting non-standard `state` values on the PTY wire risks rejection by strict upstream Rex OSC `7501` parsers.
- **Why C lost:** Coupling Rex live panes to interactive `pgaaf tui` prevents lightweight background status panes.

### 4.6. Rex init.lua Live Pane Schema and Headless CI Verification (q6, ADR-070)

**Decision:** **Option A — Extend `crates/surfaces/rex::emit_lua` additively with a deterministic `live_pane` table (`watch_argv`, `status_argv`, `states` mapping `idle|working|conflict|revoked|done|error` to OSC `7501` wire tuples and badges, and `hooks.program_status_changed` metadata). Verify output with double-quoted `escape_lua_string`, golden `sha256` snapshots, and pure-Rust `luaparse-rs` (Lua 5.4) AST checks with zero Lua runtime in headless `A8` pure-Rust CI. Verify live streaming in headless CI via `pgaaf rex watch --smoke` against a live gateway/PG 19 instance. Assert deterministic OSC `7501` and SHA-256 MAC OSC `7577` frames and confirm `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and `PGPASSWORD` remain scrubbed.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Additive `emit_lua` `live_pane` table + `luaparse-rs` AST + `pgaaf rex watch --smoke`** | good | good | good | good |
| B: Separate `--live-pane` flag only without `pgaaf rex watch --smoke` | mixed | mixed | good | good |

- **Why A won:** Option A scores `good` on every axis. Additive emission preserves existing `contracts` consumers and keeps `A8` CI free of any Lua interpreter ([0322](../03-research/0322-wave3-foreign-host-wire-contracts-slint-a2ui-rex.md) §4). `pgaaf rex watch --smoke` mirrors `pgaaf tui --smoke` and proves live SSE, backfill, OSC `7501`/`7577`, and secret scrubbing end-to-end.
- **Why B lost:** Omitting `pgaaf rex watch --smoke` leaves the live SSE-to-OSC bridge untested in headless CI.

### 4.7. Online Zero-Ledger-Rewrite KEK Rotation and Multi-Version KekRing (Pre-Decided, ADR-071)

**Decision:** **Option A (Pre-Decided Scope) — Implement pure-Rust `KekProvider` and multi-version `KekRing` in `crates/strata`, and migrate `Gateway` write provisioning and audit decryption to unwrap by `row.kek_version`. Add online zero-ledger-rewrite `dba-ops tenant rotate-kek` over verified mTLS as `pgaaf_direct_operator`, closing [0531](0531-m9-1-pitr-repack-and-tenant-offboarding-decisions.md) §8.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Pure-Rust `KekRing` + `dba-ops tenant rotate-kek` (`pgaaf_direct_operator` + `SECURITY DEFINER`, zero ledger writes)** | good | good | mixed | good |
| B: Full `A3` Fact Ledger re-encryption or lazy on-read Gateway re-wrapping | mixed | poor | poor | poor |
| C: Direct `UPDATE` on `runtime.tenant_keys` under `pgaaf_migration_owner` | mixed | mixed | mixed | good |
| D: External cloud KMS adapters (AWS/GCP KMS, Vault) in `M10` | good | good | mixed | poor |

- **Why A won (and weakest axis):** Option A keeps `A3` Fact Ledgers 100% immutable, adds zero new runtime tables, and preserves `deny.toml` pure-Rust `A8` purity. It runs under least-privilege `pgaaf_direct_operator` over verified mTLS via `verify_direct_operator_preflight`. Its weakest axis is risk because widening `runtime.tenant_keys` RLS for `pgaaf_kernel_exec` requires strict `session_user = 'pgaaf_direct_operator'` and CAS `kek_version = p_from_version` checks inside `SECURITY DEFINER` routines.
- **Why B lost:** Re-encrypting `A3` Fact Ledgers violates `A3` immutability (`P0007`), and lazy on-read rotation leaves idle tenants unrotated so `V1` can never be retired.
- **Why C lost:** Requiring `pgaaf_migration_owner` mixes routine key rotation with DDL ownership credentials.
- **Why D lost:** Cloud KMS SDKs add external network and license dependencies outside `M10` scope. They plug cleanly behind `KekProvider` later.

Locked `ADR-071` rules:

1. **In-Scope (`M10`):** Online KEK rotation and DEK re-wrapping are in scope for `M10`. External cloud KMS adapters remain out of scope and plug behind the pure-Rust `KekProvider` / `KekRing` seam in `crates/strata`.
2. **Multi-Version `KekRing` (`crates/strata/src/crypto.rs`):**
   - Add pure-Rust `KekProvider` (implemented for both `MasterKek` and `KekRing`) and `KekRing` storing `active_version: i16` and `keys: BTreeMap<i16, MasterKek>` (`Zeroizing<[u8; 32]>`, redacted `Debug`, never logged).
   - Load from `PGAAF_TENANT_KEK_RING` (comma-separated `<version>:<64-hex>` pairs, active defaulting to highest version or explicit `PGAAF_TENANT_KEK_ACTIVE_VERSION`) with full `PGAAF_TENANT_KEK_HEX` (`version = 1`) compatibility. Fail closed on malformed hex, duplicate versions, version `< 1`, or missing active version.
   - `Gateway` migrates `load_or_create_tenant_dek` to `&KekRing` and `decode_fact_payload_for_tenant` to `&(impl KekProvider + ?Sized)` (keeping `MasterKek` callers in `m9_1_pitr_repack_quota_offboard.rs` compiling unchanged), selecting `kek_version` from `runtime.ensure_tenant_key` / `runtime.tenant_keys`, unwrapping via `KekProvider::get(version)`, and wrapping newly provisioned DEKs under `KekRing::active()`. Add `GatewayServer::start_with_required_schemas_and_kek_ring` and `PgGatewayBackend::with_kek_ring`, switch `GatewayServer::start_with_required_schemas` from `MasterKek::from_env()` to `KekRing::from_env()`, and preserve `GatewayServer::start_with_required_schemas_and_kek` and `PgGatewayBackend::with_master_kek` as single-key `KekRing` wrappers.
3. **Online Zero-Ledger-Rewrite CLI (`dba-ops tenant rotate-kek`):**
   - Command: `dba-ops tenant rotate-kek --dsn DSN --from-version V_OLD --to-version V_NEW [--tenant-id UUID] [--batch-size N] [--dry-run] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]`.
   - Enforces verified mTLS, `current_user = session_user = 'pgaaf_direct_operator'`, `pg_stat_ssl.ssl = true`, and `SessionTimeouts` via existing `verify_direct_operator_preflight` and `apply_operator_session_timeouts` ([0331](../03-research/0331-pg19-extensions-grill-decisions.md) `q7`).
   - Re-wraps only `runtime.tenant_keys.(kek_version, wrapped_dek, updated_at)` in bounded per-tenant transactions via `SECURITY DEFINER` routines (`runtime.list_tenant_keys_for_rotation`, `runtime.rotate_tenant_key`) owned by `pgaaf_kernel_exec` (`GRANT EXECUTE` strictly to `pgaaf_direct_operator`). This produces zero writes to immutable `A3` Fact Ledgers and zero new runtime tables.
   - Acquires `pg_advisory_xact_lock_shared('pgaaf:tenant_lifecycle:<tenant_id>')` first and exclusive `pg_advisory_xact_lock('runtime.tenant_keys:<tenant_id>')` second (exact lock order of `runtime.ensure_tenant_key`), serializing safely against `offboard.rs` and DEK provisioning without stalling concurrent tenant writes ([CODING_STANDARDS.md](../../CODING_STANDARDS.md) §3).
   - Strictly skips `key_state = 'shredded'` rows (`A3` offboarding irreversibility) and already-rotated rows at `V_NEW` (idempotent resume), enforcing CAS `AND kek_version = p_from_version`.
   - Verifies `SHA-256(unwrapped_dek) == row.key_digest_sha256` before re-wrapping under `V_NEW` (fail-closed on digest mismatch or missing `V_OLD` key).
   - Emits a deterministic, secret-free JSON/table rotation report (`rotated`, `already_current`, `skipped_shredded`, `failed`, `duration_ms`) to stdout. Exposes library seam `run_rotate_kek_with_telemetry(&opts, Option<&TelemetrySink>)` with `pub kek_ring: Option<KekRing>` on `TenantRotateKekOptions` (falling back to `KekRing::from_env()` when `None`) so parallel Rust 2024 `#![forbid(unsafe_code)]` tests inject keys without `std::env::set_var`, updating bounded `pgaaf_kek_rotations_total{outcome}` (`rotated`, `already_current`, `skipped_shredded`, `failed`).
4. **Conformance proof:** Live PG 19 test in `M10` conformance proving dual-version read across `V1` -> `V2` rotation, idempotent rerun, and `shredded` skip. It also proves zero Fact Ledger mutation and post-rotation read after retiring `V1` from `KekRing`.

## 5. Routine Choices

- **Kernel Migration Packaging:** Combine the `ADR-069` (`01_roles_and_extensions.sql` grants, `runtime.outbox` columns + index + `runtime.read_sse_backfill`) and `ADR-071` (`runtime.tenant_keys` policy + rotation routines) upgrades into `sql/kernel/migrations/20261223_m10_sse_backfill_and_kek_rotation.sql`. Pair it with `sql/kernel/02_runtime_schema.sql` and a fail-closed `verify_runtime_m10_compat` startup check in `crates/bin/gateway/src/lib.rs` ([CODING_STANDARDS.md](../../CODING_STANDARDS.md) §3).

## 6. Verified Facts

- `sql/kernel/01_roles_and_extensions.sql:67-68` grants `EXECUTE` on `pg_control_checkpoint()` (to `pgaaf_gateway_role`, `pgaaf_migration_owner`, `pgaaf_direct_operator`) and `pg_current_wal_lsn()` (to `pgaaf_gateway_role`, `pgaaf_migration_owner`), omitting `pgaaf_kernel_exec`.
- `sql/kernel/02_runtime_schema.sql:696` already registers `P0009` (`PRECONDITION_CONFLICT`, HTTP `409`, CLI `75`, `mcp_is_error=true`, `retryable=true`, `urn:pgaaf:error:precondition-conflict`).
- `crates/bin/gateway/src/registry.rs:195,274-335,666,751-768` and `crates/bin/gateway/src/registry/b3zl.rs:53,133-190` construct synthetic placeholder slices with `ledger_seq: cmd.expected_ledger_seq`, leaving live `P0009` detection in `sql/kernel/{03_ledgerdesk_reference.sql:413,915, 04_atelier_app.sql:1384, 05_b3zl_app.sql:625,1399}` and `crates/forma/src/codegen_sql/{commands.rs:573, routines.rs:624}` (currently raising `P0009` without `DETAIL` JSON).
- `crates/foundation/src/gateway_client.rs:37-41,388-396`, `crates/surfaces/tui/src/client.rs:550,563-568`, and `crates/surfaces/web/src/router.rs:610-614` currently map raw HTTP `409` responses to revocation without strict `ProblemDetails.type` checking.
- `crates/surfaces/web/src/views.rs:12-21` holds `INLINE_JS` at ~918 UTF-8 bytes out of `INLINE_SCRIPT_MAX_BYTES = 2_048`.
- Live SSE routes are `GET /v3/events/{contract_id}` (`crates/surfaces/http/src/router.rs:274`), `GET /web/events` (`crates/surfaces/web/src/router.rs:619`), and `GET /v3/a2ui/stream` (`crates/surfaces/a2ui/src/router.rs:119`). None emit `id:` or parse `Last-Event-ID`, `crates/bin/gateway/src/backend.rs:186,190,213,773,796,808` uses `broadcast::channel(128)`, sets `causal_token: None`, and swallows `RecvError::Lagged(_)`, and `coalesce_event_stream` (`crates/foundation/src/lib.rs:909,945,954`) also ignores `RecvError::Lagged(_)`.
- `crates/surfaces/rex/Cargo.toml:16` uses `luaparse-rs` (Lua 5.4) for AST verification in `crates/surfaces/rex/src/lib.rs:272-279`. `RexStatusState` (`crates/surfaces/rex/src/osc.rs:16-22`) currently has 5 variants (`Working`, `Blocked`, `Done`, `Error`, `Clear`) without `Idle`. `crates/bin/cli/src/main.rs:31-62` already declares global `--gateway`, `--state-dir` (default `.pgaaf-state`), and `--output` (`alias = "format"`), plus existing subcommand `pgaaf rex emit-lua`.
- `crates/bin/gateway/src/backend.rs:398-408` (`load_or_create_tenant_dek`) and `568-634` (`decode_fact_payload_for_tenant`, called directly by `m9_1_pitr_repack_quota_offboard.rs:1051`) currently take `&MasterKek` and omit `kek_version`.
- `crates/bin/dba-ops/src/inspect.rs:326-346` provides `verify_direct_operator_preflight` enforcing mTLS, `pg_stat_ssl.ssl = true`, and `current_user = session_user = 'pgaaf_direct_operator'`.

## 7. Risks

- **SQL codegen drift (`ADR-068`, `ADR-069`):** Updating `crates/forma/src/codegen_sql/*` without bumping `COMPILER_VERSION` updates `forma/dist/<existing_sha>/manifest.json` (`sql_units[*].sha256`), `forma/dist/<existing_sha>/sql/*`, and `sql/kernel/{03,04,05}_*.sql` while keeping `FORMA_IR_SHA256` unchanged. Mitigation: regenerate all three apps and verify `forma check --drift` passes in `--lane static`.
- **Inline JS byte cap (`ADR-068`, `ADR-069`):** Adding `event: resync` handling to `INLINE_JS` must stay `<= 2,048` bytes. Mitigation: render `<dialog open id="conflict-dialog">` purely server-side in `maud` (zero JS required for conflict resolution) and enforce `INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES` in unit tests.
- **Concurrent-commit `outbox_seq` inversion and outbox growth (`ADR-069`):** Under `READ COMMITTED`, two concurrent writes can commit out of `outbox_seq` allocation order, and retaining `delivered` rows for 24 hours increases `runtime.outbox` bloat if unpruned. Mitigation: use exact `HashSet<i64>` deduplication during backfill-to-live handoff so late lower-sequence commits never drop. Clients recover from rare disconnect-window inversions on the next refresh or explicit resync, and operators run the batched 24-hour pruning procedure in [§10.4](#104-operator-runbook-procedures-strict-ste100) under `pgaaf_migration_owner`.
- **`pgaaf_kernel_exec` RLS bypass surface (`ADR-069`, `ADR-071`):** Both `runtime.outbox` and `runtime.tenant_keys` exempt `current_user = 'pgaaf_kernel_exec'` from row-level predicates so `SECURITY DEFINER` routines can run across tenants. Mitigation: enforce `runtime.is_trusted_pooled_session()` + `WHERE o.tenant_id = v_tenant_id AND o.app_instance_id = v_app_instance_id` inside `read_sse_backfill`, enforce `session_user = 'pgaaf_direct_operator'` inside rotation routines, and add Tier 1 cross-tenant isolation tests.
- **Rex PTY secret scrubbing and host compatibility (`ADR-070`):** Background `pgaaf rex watch` could leak `OSC7577_TOKEN` or `PGAAF_OAUTH_BEARER` to child processes or emit frames dropped by strict Rex parsers. Mitigation: preserve single pre-runtime `RexSecretHygiene::capture_and_scrub()` in `crates/bin/cli/src/main.rs` before Tokio starts, keep OSC `7501` strictly within upstream 6-state values, and prove zero secret leakage in `pgaaf rex watch --smoke`.
- **KEK rotation race with offboarding (`ADR-071`):** Concurrent offboarding could shred a DEK while `rotate-kek` re-wraps it. Mitigation: `runtime.rotate_tenant_key` acquires `pg_advisory_xact_lock_shared('pgaaf:tenant_lifecycle:<tenant_id>')` then exclusive `pg_advisory_xact_lock('runtime.tenant_keys:<tenant_id>')`, skips `key_state = 'shredded'`, and enforces `AND kek_version = p_from_version`.

## 8. Deferred

- **External Cloud KMS Adapters (AWS KMS, GCP KMS, HashiCorp Vault):** Out of scope for `M10`. They plug behind the pure-Rust `KekProvider` trait in `crates/strata/src/crypto.rs` without changing `Gateway` or `dba-ops` workflows.
- **Automatic Server-Side `P0009` Retries ([0504](0504-gather-decide-commit-abi-and-outbox-rls.md) §4.2):** Retired in favor of fail-fast `409` with full `ConflictContext` (`ADR-068`).
- **Scheduled Outbox Pruning Daemon:** Automated 24-hour pruning of `delivered` `runtime.outbox` rows runs via the operator runbook in [§10.4](#104-operator-runbook-procedures-strict-ste100) rather than a core daemon (`A8`). Conformance tests simulate pruning directly to verify `retention_gap`.

## 9. Open Threads

None. All six design decisions (`q1`–`q6`) settled cleanly (`q1`–`q3` Option `D`, `q4` `A+B`, `q5`–`q6` Option `A`). This specification locks `ADR-071` as pre-decided scope.

## 10. Detailed Implementation Plan

### 10.1. Phased Implementation Plan and File Target Allowlist

Execute implementation in seven ordered, buildable, testable phases:

| Phase | Action | File Target | Responsibility & Checkpoint |
| --- | --- | --- | --- |
| **Phase 1: Kernel SQL & Forma** | `Modify` | `sql/kernel/01_roles_and_extensions.sql` | Grant `EXECUTE` on `pg_catalog.pg_control_checkpoint()` and `pg_catalog.pg_current_wal_lsn()` to `pgaaf_kernel_exec` |
| **Phase 1** | `Modify` | `sql/kernel/02_runtime_schema.sql` | Add `commit_tli`, `commit_lsn`, `contract_id`, `channel` + `idx_outbox_sse_backfill` + `idx_outbox_delivered_prune` on `runtime.outbox`, add `runtime.read_sse_backfill`, and add `pgaaf_kernel_exec` policy + `list_tenant_keys_for_rotation` / `rotate_tenant_key` on `runtime.tenant_keys` |
| **Phase 1** | `Create` | `sql/kernel/migrations/20261223_m10_sse_backfill_and_kek_rotation.sql` | Standalone idempotent kernel upgrade mirroring `01_roles_and_extensions.sql` and `02_runtime_schema.sql` ([CODING_STANDARDS.md](../../CODING_STANDARDS.md) §3) |
| **Phase 1** | `Modify` | `crates/forma/src/codegen_sql/commands.rs`, `crates/forma/src/codegen_sql/routines.rs`, `crates/forma/src/codegen_sql/helpers.rs`, `sql/kernel/03_ledgerdesk_reference.sql`, `sql/kernel/04_atelier_app.sql`, `sql/kernel/05_b3zl_app.sql`, `forma/dist/*` | Emit `P0009` `DETAIL` JSON, populate `runtime.outbox.(commit_tli, commit_lsn, contract_id, channel)`, and emit `outbox_seq`, `commit_tli`, `commit_lsn` in `pg_notify`. **Checkpoint:** `forma check --drift` + Tier 1 SQL tests pass |
| **Phase 2: Foundation & Strata** | `Modify` | `crates/foundation/src/lib.rs`, `crates/foundation/src/gateway_client.rs` | Add `ConflictContext`, `ProblemDetails.conflict`, `HttpError.conflict`, strict `is_precondition_conflict()` / `is_policy_epoch_stale()` (removing title fallback and raw `409` conflation in `subscribe_events`), `EventNotification.outbox_seq` + `lag_sentinel` / `is_lag_sentinel`, `SseBackfillCursor`, `SseBackfillResult`, `SseMessage::Delta.event_id`, `SseMessage::Resync`, `CoalescedEvent::Resync` + lag/sentinel handling, `id:` parsing, `subscribe_events_with_cursor`, and default `SurfaceBackend::read_sse_backfill` + `verify_policy_epoch` |
| **Phase 2** | `Modify` | `crates/strata/src/crypto.rs`, `crates/strata/src/telemetry.rs`, `crates/strata/src/lib.rs` | Add `KekProvider` (impl for `MasterKek` and `KekRing`), multi-version `KekRing`, `pgaaf_kek_rotations_total{outcome}`, and re-exports in `crates/strata/src/lib.rs`. **Checkpoint:** `cargo test -p pgaaf-foundation -p pgaaf-strata` |
| **Phase 3: Gateway** | `Modify` | `crates/bin/gateway/src/lib.rs`, `crates/bin/gateway/src/backend.rs`, `crates/bin/gateway/src/registry.rs`, `crates/bin/gateway/src/registry/b3zl.rs` | Add `verify_runtime_m10_compat`, `DomainModule::fetch_server_head`, post-abort primary-pinned `server_head` lookup (`8 KiB` cap), and `map_decide_err` `ConflictContext`. Add single-tx `policy_epoch` + `read_sse_backfill`, `pg_notify` normalization, `event_tx`/`eviction_tx` cap `>= 1024`, lag sentinels, and `512` scoped cap. Add `start_with_required_schemas_and_kek_ring` / `with_kek_ring`, `KekRing::from_env()` cutover, and `KekRing`/`KekProvider` in `load_or_create_tenant_dek` and both `decode_fact_payload_for_tenant` branches. **Checkpoint:** `cargo test -p pgaaf-bin-gateway` |
| **Phase 4: Surfaces** | `Modify` | `crates/surfaces/http/src/router.rs`, `crates/surfaces/web/src/router.rs`, `crates/surfaces/web/src/views.rs`, `crates/surfaces/web/src/tests.rs`, `crates/surfaces/a2ui/src/router.rs`, `crates/surfaces/a2ui/src/lib.rs` | Emit SSE `id:` frames, run eviction-first subscribe-before-query backfill + `event: resync` (coalesced refresh on `/web/events`, `updateDataModel` on `/v3/a2ui/stream`), and update `web/src/router.rs` `evict_watch` for wildcard/lag revocation. Fix `409` disambiguation, render `409 text/html` `<dialog open id="conflict-dialog">` with fresh Reapply `idempotency_key` inside `INLINE_JS <= 2,048` B, and update `EventNotification` test literals |
| **Phase 4** | `Modify` | `crates/surfaces/tui/src/ui.rs`, `crates/surfaces/tui/src/client.rs`, `crates/surfaces/tui/src/lib.rs`, `crates/surfaces/desktop-slint/ui/app.slint`, `crates/surfaces/desktop-slint/src/lib.rs`, `crates/surfaces/desktop-slint/src/client.rs`, `crates/surfaces/desktop-slint/src/bin/pgaaf-desktop.rs` | Fix `409` disambiguation, preserve `HttpError` in both `TuiClient` and `DesktopClient`, add `TUI` conflict modal (`60x20` + `--smoke`), add `Desktop-Slint` `ConflictDialogState` + callbacks (minting fresh `idempotency_key` on Reapply), add `DesktopClient::subscribe_events_with_cursor`, and persist/send `Last-Event-ID` with jittered exponential backoff. **Checkpoint:** headless surface tests + `cargo test -p pgaaf-surface-desktop-slint` |
| **Phase 5: Rex & CLI** | `Modify` | `crates/surfaces/rex/src/lib.rs`, `crates/surfaces/rex/src/osc.rs`, `crates/surfaces/rex/src/lua.rs`, `crates/bin/cli/Cargo.toml`, `crates/bin/cli/src/main.rs` | Keep `pgaaf-surface-rex` pure sync (add `RexStatusState::Idle`, `Osc7501Frame::idle()`, `schema`/`last_event_id` on `Osc7577ResumePayload`, additive `emit_lua` `live_pane` verified with `luaparse-rs`). Wire async `pgaaf rex watch [--smoke]` and `pgaaf rex status` in `crates/bin/cli/src/main.rs` inheriting global `--gateway`/`--state-dir`/`--format` (enabling `pgaaf-foundation/http-client`), atomic per-profile/per-schema cursor files, `resync` cursor updates, and jittered reconnect backoff. **Checkpoint:** `cargo test -p pgaaf-surface-rex -p pgaaf-bin-cli` |
| **Phase 6: dba-ops** | `Create` | `crates/bin/dba-ops/src/rotate_kek.rs` | Implement `dba-ops tenant rotate-kek`, `TenantRotateKekOptions { ..., pub kek_ring: Option<KekRing> }`, and `run_rotate_kek_with_telemetry` reusing `verify_direct_operator_preflight` and `apply_operator_session_timeouts` |
| **Phase 6** | `Modify` | `crates/bin/dba-ops/src/lib.rs`, `crates/bin/dba-ops/src/offboard.rs` | Register `pub mod rotate_kek;`, update `CLI_USAGE`, and extend `TenantCommand` / `parse_tenant_args` to dispatch `tenant rotate-kek`. **Checkpoint:** `cargo test -p pgaaf-bin-dba-ops` |
| **Phase 7: Conformance & CI** | `Create` | `crates/conformance/tests/m10_wave8_ux_sse_rex_kek.rs` | Live PG 19 conformance covering `ADR-068`–`ADR-071` across `desk`, `atelier`, and `b3zl`. **Checkpoint:** Full 4-lane `./scripts/local-ci.sh` + isolated `desktop-slint` check |

### 10.2. SQL, Wire, Crypto, and Telemetry Contracts

1. **Structured `P0009` `ConflictContext`, Post-Abort Lookup, and Web `409` HTML (`ADR-068`):**
   - PG 19 commit routines raise:
     ```sql
     RAISE EXCEPTION 'Precondition conflict: expected ledger_seq %, found %',
         p_expected_ledger_seq, v_current_seq
         USING ERRCODE = 'P0009',
               DETAIL = pg_catalog.jsonb_build_object(
                   'entity_key', v_aggregate_key,
                   'expected_ledger_seq', p_expected_ledger_seq,
                   'actual_ledger_seq', v_current_seq
               )::text;
     ```
   - Live command handlers keep synthetic placeholder slices so PG 19 commit routines enforce Step 1 idempotent replay before `P0009`. Pure-Rust `Decide` mismatch formatting is unit-tested via `map_decide_err(error_catalog, err, entity_key, server_head, cid)`. On PG `P0009` abort (`25P02`), `PgGatewayBackend::execute_command` rolls back the write transaction, opens a separate **primary-pinned** read-only `FORCE RLS` transaction with `set_pooled_ctx`, and calls `DomainModule::fetch_server_head(&self, tx, entity_key) -> Result<Option<Value>, tokio_postgres::Error>`:
     - `desk.work_item:<uuid>` -> `desk.get_work_item($1)`, `atelier.model_project:<uuid>` -> `atelier.get_project($1)`, `b3zl.bead:<uuid>` -> `b3zl.get_bead($1)`, unknown prefix -> `Ok(None)`.
     - If `server_head` carries `ledger_seq > actual_ledger_seq`, Gateway reconciles `conflict.actual_ledger_seq` to `server_head.ledger_seq`. Gateway caps serialized `server_head` at `8,192` bytes (`8 KiB`) and never logs raw `server_head` payloads (PII hygiene). If lookup returns `None`, fails, or exceeds `8,192` bytes, Gateway degrades safely to `server_head: None` (triggering Reload-only UX).
   - Define `ConflictContext` in `crates/foundation/src/lib.rs` as:
     ```rust
     #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
     pub struct ConflictContext {
         pub entity_key: String,
         pub expected_ledger_seq: i64,
         pub actual_ledger_seq: i64,
         #[serde(default, skip_serializing_if = "Option::is_none")]
         pub server_head: Option<serde_json::Value>,
     }
     ```
   - `ProblemDetails` adds `#[serde(default, skip_serializing_if = "Option::is_none")] pub conflict: Option<ConflictContext>` and `HttpError` adds `pub conflict: Option<ConflictContext>` populated by `parse_http_error`:
     ```json
     {
       "type": "urn:pgaaf:error:precondition-conflict",
       "title": "Precondition Conflict",
       "status": 409,
       "retryable": true,
       "conflict": {
         "entity_key": "desk.work_item:<uuid>",
         "expected_ledger_seq": 2,
         "actual_ledger_seq": 3,
         "server_head": { "work_item_id": "<uuid>", "status": "assigned", "ledger_seq": 3 }
       }
     }
     ```
   - `HttpError::is_precondition_conflict()` returns `true` iff `status == 409 && problem_type == "urn:pgaaf:error:precondition-conflict"`. `HttpError::is_policy_epoch_stale()` returns `true` iff `status == 409 && problem_type == "urn:pgaaf:error:policy-epoch-stale"` (removing the legacy title fallback and raw `409` check in `GatewayHttpClient::subscribe_events`).
   - On `POST /web/commands/{contract_id}` returning `P0009`: browser form POSTs (`application/x-www-form-urlencoded` without `Accept: application/json`) return HTTP `409 Conflict` with `Content-Type: text/html; charset=utf-8` rendering the active page plus `<dialog open id="conflict-dialog">`. The dialog shows `server_head` fields, a Reload link (`<a href="/web">` or `/web/apps/{schema}`), and a Reapply `<form method="post" action="/web/commands/{contract_id}">`. The Reapply form preserves submitted inputs with `expected_ledger_seq` set to `actual_ledger_seq` and a fresh server-generated hidden `idempotency_key` (`Uuid::now_v7()`, matching `crates/surfaces/web/Cargo.toml` `v7`). In `handle_web_command`, extract and remove `idempotency_key` from `form` before calling `form_to_command_payload`, using it as `CommandRequest.idempotency_key` when non-empty or falling back to `Uuid::now_v7()`. TUI and Desktop-Slint Reapply actions also mint a fresh `idempotency_key` alongside `actual_ledger_seq` to prevent `P0010` payload-hash collisions. Surfaces fall back to a Reload-only banner when `server_head` is absent or the command lacks `expected_ledger_seq`. JSON callers receive `409 application/problem+json`.
2. **SSE Backfill Schema, Rust Types, Lag Sentinels, and Route Parity (`ADR-069`):**
   - `runtime.outbox` adds `commit_tli integer NOT NULL DEFAULT 1 CHECK (commit_tli >= 1)`, `commit_lsn pg_lsn NOT NULL DEFAULT '0/0'::pg_lsn`, `contract_id text NOT NULL DEFAULT ''`, and `channel text NOT NULL DEFAULT ''`. Index it with `idx_outbox_sse_backfill ON runtime.outbox (tenant_id, app_instance_id, outbox_seq)` and partial `idx_outbox_delivered_prune ON runtime.outbox (created_at, outbox_seq) WHERE status = 'delivered'`. Forma commit routines populate `contract_id` with the bound **event** `contract_id` and `channel` with the emitted `pg_notify` channel, or `''` when a command has no bound event contract.
   - Domain `pg_notify` JSON payloads add `"outbox_seq": v_outbox_seq`, `"commit_tli": v_commit_tli`, and `"commit_lsn": v_commit_lsn::text`. `PgGatewayBackend` parses these into `EventNotification { outbox_seq: Some(seq), causal_token: Some(CausalToken { timeline_id, lsn }), ... }`.
   - `runtime.read_sse_backfill(p_after_seq bigint, p_client_tli integer, p_allowed_contracts text[], p_max_events integer DEFAULT 256)` (`SECURITY DEFINER`, owned by `pgaaf_kernel_exec`, `SET search_path = pg_catalog, pg_temp`, `GRANT EXECUTE` strictly to `pgaaf_gateway_role`) runs strictly on `self.router.primary_checked()` and returns:
     ```sql
     RETURNS TABLE (
         resync_required boolean,
         resync_reason   text,
         server_tli      integer,
         latest_cursor   text,
         outbox_seq      bigint,
         contract_id     text,
         channel         text,
         commit_tli      integer,
         commit_lsn      pg_lsn,
         payload_json    jsonb
     )
     ```
   - `read_sse_backfill` checks `runtime.is_trusted_pooled_session()`, binds `v_tenant_id := pg_catalog.error_on_null(runtime.current_tenant_id())` and `v_app_instance_id := pg_catalog.error_on_null(runtime.current_app_instance_id())`, clamps `v_limit := LEAST(GREATEST(p_max_events, 1), 256)`, reads `v_server_tli := (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint())` and `v_now_lsn := pg_catalog.pg_current_wal_lsn()`, and computes `latest_cursor := v_server_tli::text || ':' || v_now_lsn::text || ':' || COALESCE(v_max_seq, 0)::text` (`v_max_seq` filtered by `o.tenant_id = v_tenant_id AND o.app_instance_id = v_app_instance_id AND o.contract_id <> '' AND o.contract_id = ANY(p_allowed_contracts)`). `SseBackfillCursor` parses and validates `lsn` (`PgLsn`) as causal/diagnostic metadata while backfill fences on `p_client_tli` and `p_after_seq`.
   - `resync_required = true` triggers in three tenant/instance-scoped cases: (1) `p_client_tli <> v_server_tli` (`tli_mismatch`), (2) `p_after_seq > 0` and `NOT EXISTS (SELECT 1 FROM runtime.outbox o WHERE o.tenant_id = v_tenant_id AND o.app_instance_id = v_app_instance_id AND o.outbox_seq = p_after_seq AND o.created_at >= pg_catalog.clock_timestamp() - interval '24 hours')` (`retention_gap`, ensuring old retained `dead_letter` rows cannot mask pruned `delivered` rows), or (3) rows matching `o.tenant_id = v_tenant_id AND o.app_instance_id = v_app_instance_id AND o.outbox_seq > p_after_seq AND o.contract_id <> '' AND o.contract_id = ANY(p_allowed_contracts)` (across all statuses) exceed `v_limit` (`cap_exceeded`, fetching `v_limit + 1`). Wildcard `/v3/events/all` passes the caller's full `FORCE RLS`-authorized event contract list as `p_allowed_contracts`.
   - Rust types in `crates/foundation/src/lib.rs` and `crates/foundation/src/gateway_client.rs`:
     - `EventNotification` adds `#[serde(default)] pub outbox_seq: Option<i64>`, `EventNotification::lag_sentinel(tenant_id, app_instance_id)` (`channel = "__pgaaf_broadcast_lag__"`, `contract_id = "__pgaaf_broadcast_lag__"`), and `EventNotification::is_lag_sentinel(&self) -> bool`.
     - `pub struct SseBackfillCursor { pub timeline_id: i32, pub lsn: PgLsn, pub outbox_seq: i64 }` formatted as `<tli>:<lsn>:<outbox_seq>`.
     - `pub struct SseBackfillResult { pub resync_required: bool, pub resync_reason: Option<String>, pub server_tli: i32, pub latest_cursor: String, pub events: Vec<EventNotification> }`.
     - `SseMessage::Delta` adds `pub event_id: Option<String>`. Add `SseMessage::Resync { reason: String, server_tli: Option<i32>, latest_cursor: Option<String> }` and `CoalescedEvent::Resync { reason: String }`.
     - `GatewayHttpClient` adds `subscribe_events_with_cursor(&self, contract_id: &str, last_event_id: Option<&str>, tx: mpsc::UnboundedSender<SseMessage>, default_event_type: &str)` (with matching `DesktopClient::subscribe_events_with_cursor(...) -> Result<JoinHandle<()>, HttpError>`), keeping `subscribe_events(...)` as a `None` delegate. `TUI`, `Desktop-Slint`, and `Rex` reconnect after disconnect or `event: resync` using bounded jittered exponential backoff (`250 ms` base, `2x` multiplier, `10 s` cap, full jitter).
     - `SurfaceBackend` adds default methods `async fn read_sse_backfill(&self, _auth: &AuthContext, _contract_id: &str, _cursor: &SseBackfillCursor, _max_events: u32) -> Result<SseBackfillResult, SurfaceError>` (returning empty non-resync) and `async fn verify_policy_epoch(&self, _auth: &AuthContext) -> Result<(), SurfaceError>` (returning `Ok(())`) so existing mock backends compile unchanged. When `Last-Event-ID` is present, `PgGatewayBackend::read_sse_backfill` checks `runtime.principal_bindings.policy_epoch` and calls `runtime.read_sse_backfill(...)` in one primary-pinned read-only transaction, returning HTTP `409 Policy Epoch Stale` if stale. Routes call standalone `verify_policy_epoch` only when `Last-Event-ID` is absent.
   - Lag propagation without trait churn: Domain events flow `PG LISTEN -> domain_rx -> event_tx -> per-subscriber raw_rx -> spawn_scoped_event_receiver -> coalesce_event_stream`, and policy evictions flow `LISTEN pgaaf_policy_epoch -> singleton raw_evict_rx -> eviction_tx -> per-subscriber evict_rx / coalesce_event_stream / web evict_watch`. `PgGatewayBackend::new_with_telemetry_and_catalog` raises shared `event_tx` and `eviction_tx` capacities to `>= 1024`, and `spawn_scoped_event_receiver` raises its scoped channel capacity to `512`. Global `domain_rx` `RecvError::Lagged(_)` emits wildcard `EventNotification::lag_sentinel(TenantId(Uuid::nil()), AppInstanceId(Uuid::nil()))`, and `raw_rx` `RecvError::Lagged(_)` emits a tenant-scoped lag sentinel. `spawn_scoped_event_receiver` forwards `ev.is_lag_sentinel()` unconditionally (bypassing tenant, instance, and contract filters). On `RecvError::Lagged(_)`, the singleton `raw_evict_rx` forwarder in `new_with_telemetry_and_catalog` clears `rate_limit_cache_bg`, sends wildcard `(PrincipalId(Uuid::nil()), i64::MAX)` on `eviction_tx_bg`, and continues looping (exiting only on `RecvError::Closed`). Inside `spawn_scoped_event_receiver`, the per-subscriber `evict_rx` arm breaks on `RecvError::Lagged(_)` or wildcard `pid.0.is_nil()` so background tasks do not leak. `coalesce_event_stream` translates lag sentinels or `events` `RecvError::Lagged` into `CoalescedEvent::Resync { reason: "broadcast_lag".into() }` (`{"reason":"broadcast_lag","server_tli":null,"latest_cursor":null}`), and translates wildcard eviction sentinels or `evictions` `RecvError::Lagged` into fail-closed `CoalescedEvent::Revoked { policy_epoch: initial_policy_epoch + 1 }` ([0541](0541-m4-wave2-implementation-decisions.md)). In `crates/surfaces/web/src/router.rs`, `evict_watch` (`poll_pending_eviction` and `next_matching_eviction`) treats both wildcard `pid.0.is_nil()` and `RecvError::Lagged(_)` as fail-closed revocation (`auth_epoch + 1`).
   - Route projection parity: `/web/events` coalesces any non-empty backfill batch (`1..=256`) into one `execute_query` HTML fragment render (`event: board`/`app` + `event: state`) stamped with `id: <tli>:<lsn>:<max_outbox_seq>`, and `INLINE_JS` adds `es.addEventListener('resync',()=>location.reload());`. `/v3/a2ui/stream` subscribes before `discover()`/`execute_query()`. On valid `Last-Event-ID` backfill (`resync_required = false`), it skips the 3 bootstrap frames (`createSurface`, `updateComponents`, `updateDataModel`) and emits one coalesced `updateDataModel` stamped with `id: <tli>:<lsn>:<max_outbox_seq>`. Otherwise it emits `event: resync` (if `resync_required`) followed by `createSurface`, `updateComponents`, and `updateDataModel` with `id: <latest_cursor>` on the final `updateDataModel` frame.
   - `verify_runtime_m10_compat` in `crates/bin/gateway/src/lib.rs` fails closed on startup if any of the following are missing: `runtime.outbox.(commit_tli, commit_lsn, contract_id, channel)`, `idx_outbox_sse_backfill`, `idx_outbox_delivered_prune`, `runtime.read_sse_backfill`, `runtime.list_tenant_keys_for_rotation`, `runtime.rotate_tenant_key`, or `pgaaf_kernel_exec` `EXECUTE` grants on `pg_control_checkpoint()` and `pg_current_wal_lsn()`.
3. **Rex OSC `7501` / `7577`, State Derivation, Cursor Cache, and `init.lua` Schema (`ADR-070`):**
   - `RexStatusState` adds `Idle` (`"idle"`) and `Osc7501Frame::idle()`. Wire mapping: `idle` -> `state=idle`, `working` -> `state=working`, `conflict` -> `state=blocked:kind=question:msg=<b64(conflict:<entity_key>)>`, `revoked` -> `state=blocked:kind=auth:msg=<b64(revoked:epoch=<N>)>`, `done` -> `state=done`, `error` -> `state=error:msg=<b64(<code_or_reason>)>`.
   - `Osc7577ResumePayload` adds `schema: Option<String>` and `last_event_id: Option<String>` (`skip_serializing_if = "Option::is_none"`), signed with SHA-256 MAC over `OSC7577_TOKEN` held in `Zeroizing<String>` (skipped when unset).
   - Cursor cache: `<state_dir>` resolves from global `--state-dir` (default `.pgaaf-state` in `crates/bin/cli/src/main.rs`). Store each profile/schema cursor in `<state_dir>/rex_cursor_<profile>_<schema>.json` (defaulting `<profile>` to `"default"` when authenticating solely via `PGAAF_OAUTH_BEARER`, and sanitizing `<profile>` and `<schema>` to `[A-Za-z0-9_-]`) holding `{"last_event_id":"<tli>:<lsn>:<seq>"}`. Write updates atomically via a same-directory temp file and rename to prevent concurrent multi-pane races, and fail closed with exit `65` on malformed JSON ([CODING_STANDARDS.md](../../CODING_STANDARDS.md) §2).
   - State derivation: `pgaaf rex status` calls `GET /v3/surface?surface=rex&tier=all` and reads `<state_dir>/rex_cursor_<profile>_<schema>.json` (`null` if absent), mapping `200` -> `idle`, `409` `is_policy_epoch_stale()` -> `revoked`, defensive `409` `is_precondition_conflict()` -> `conflict`, and transport/4xx/5xx -> `error`. `pgaaf rex watch` connects to `GET /v3/events/{contract}` (default `all`, default `--schema desk` filtering `<schema>.*` events), emitting `working` on connect/resync, `done` then `idle` on `Delta`, `revoked` on `Revoked` (exiting), defensive `conflict` on `409` `is_precondition_conflict()`, and `error` on transport/parse failures. On `event: resync`, `pgaaf rex watch` overwrites the cached `last_event_id` with `latest_cursor` when present or clears it to `None` when `null` before reconnecting, preventing infinite resync loops. Live `conflict` OSC `7501` frames originate from command-issuing CLI and TUI workflows (`--rex-osc`), because `GET /v3/surface` and `GET /v3/events/{contract}` serve read-only requests.
   - Additive deterministic `live_pane` table emitted by `emit_lua` (lexicographically sorted keys, double-quoted strings):
     ```lua
     live_pane = {
       hooks = {
         program_status_changed = "pgaaf_live_pane_status",
       },
       states = {
         conflict = { badge = "CONFLICT", kind = "question", osc7501 = "blocked" },
         done = { badge = "DONE", osc7501 = "done" },
         error = { badge = "ERROR", osc7501 = "error" },
         idle = { badge = "IDLE", osc7501 = "idle" },
         revoked = { badge = "REVOKED", kind = "auth", osc7501 = "blocked" },
         working = { badge = "WORKING", osc7501 = "working" },
       },
       status_argv = { "pgaaf", "rex", "status", "--format", "json" },
       watch_argv = { "pgaaf", "rex", "watch", "--contract", "all" },
     },
     ```
4. **Multi-Version `KekRing`, Rotation Routines, and Telemetry (`ADR-071`):**
   - `KekRing::from_env()` reads `PGAAF_TENANT_KEK_RING` (`<v>:<64-hex>,...`) and optional `PGAAF_TENANT_KEK_ACTIVE_VERSION`, falling back to `PGAAF_TENANT_KEK_HEX` (`version = 1`). Fails closed on invalid hex, duplicate version, version `< 1`, or missing active version. `GatewayServer` adds `start_with_required_schemas_and_kek_ring(cfg, required_schemas, Option<Arc<KekRing>>)`, `PgGatewayBackend` adds `with_kek_ring(Option<Arc<KekRing>>)`, and `GatewayServer::start_with_required_schemas` switches from `MasterKek::from_env()` to `KekRing::from_env()`.
   - `Gateway` queries `SELECT kid, kek_version, wrapped_dek FROM runtime.ensure_tenant_key($1, $2, $3, $4)` in `load_or_create_tenant_dek`. In `decode_fact_payload_for_tenant`, update both `SELECT` branches (`Some(kid)` and the `None` latest-active fallback) to select `kid, kek_version, wrapped_dek, key_state` so row column indices stay aligned.
   - `runtime.tenant_keys` adds a `current_user = 'pgaaf_kernel_exec'` policy clause and two `SECURITY DEFINER` routines owned by `pgaaf_kernel_exec` (`SET search_path = pg_catalog, pg_temp`, `GRANT EXECUTE` strictly to `pgaaf_direct_operator`), both checking `session_user = 'pgaaf_direct_operator'`:
     - `runtime.list_tenant_keys_for_rotation(p_from_version smallint, p_to_version smallint, p_tenant_id uuid, p_after_tenant_id uuid, p_after_kid uuid, p_limit integer)` returning `TABLE (tenant_id uuid, kid uuid, kek_version smallint, wrapped_dek bytea, key_digest_sha256 text, key_state text)` filtered by `(p_tenant_id IS NULL OR tenant_id = p_tenant_id) AND (key_state = 'shredded' OR kek_version IN (p_from_version, p_to_version))` and ordered by `(tenant_id, kid)` with composite keyset pagination `(p_after_tenant_id IS NULL OR (tenant_id, kid) > (p_after_tenant_id, p_after_kid))`.
     - `runtime.rotate_tenant_key(p_tenant_id uuid, p_kid uuid, p_from_version smallint, p_to_version smallint, p_new_wrapped_dek bytea, p_expected_digest text) RETURNS text` acquiring `pg_advisory_xact_lock_shared(hashtextextended('pgaaf:tenant_lifecycle:' || p_tenant_id::text, 0))` first and `pg_advisory_xact_lock(hashtextextended('runtime.tenant_keys:' || p_tenant_id::text, 0))` second. Returns `'skipped_shredded'` for `shredded` rows, `'already_current'` when `kek_version = p_to_version`, `'rotated'` when `UPDATE ... WHERE tenant_id = p_tenant_id AND kid = p_kid AND key_state = 'active' AND kek_version = p_from_version AND key_digest_sha256 = p_expected_digest` updates 1 row, and `'conflict'` when 0 rows match.
   - Dry-run & batch failure semantics: `TenantRotateKekOptions` includes `pub kek_ring: Option<KekRing>` (falling back to `KekRing::from_env()` when `None` in CLI mode). `--dry-run` verifies `V_OLD` unwrap and `SHA-256` digest without executing `UPDATE`, reports candidate counts in `rotated` with `dry_run: true`, and suppresses `TelemetrySink` increments. Live runs fail fast on `ERR_KEK_DIGEST_MISMATCH` or `ERR_KEK_VERSION_MISSING`, and continue across remaining tenants (incrementing `failed`) on per-row `'conflict'` or lock timeout.
   - `TelemetrySink` adds `pgaaf_kek_rotations_total` (Counter) with closed label `outcome` (`rotated`, `already_current`, `skipped_shredded`, `failed`).

### 10.3. Operator CLI Help Strings, JSON Schemas, and Error Messages (Strict STE100)

All operator help text, error strings, and runbook steps below follow Simplified Technical English (`ASD-STE100`).

#### 10.3.1. Help Strings

- `dba-ops tenant rotate-kek --dsn DSN --from-version V_OLD --to-version V_NEW [--tenant-id UUID] [--batch-size N] [--dry-run] [--lock-timeout MS] [--statement-timeout MS] [--format json|table]` — Re-wrap active tenant DEKs in `runtime.tenant_keys` from `V_OLD` to `V_NEW` as `pgaaf_direct_operator` over verified mTLS without modifying `A3` Fact Ledgers. Defaults: `--batch-size 100`, `--lock-timeout 5000`, `--statement-timeout 30000`.
- `pgaaf rex watch [--schema SCHEMA] [--contract CONTRACT] [--last-event-id CURSOR] [--smoke]` (inherits global `--gateway`, `--state-dir`, `--format`) — Stream live gateway SSE updates with `(TLI, LSN)` backfill using the active CLI profile or `PGAAF_OAUTH_BEARER`, emitting OSC `7501` status frames and SHA-256 MAC OSC `7577` resume frames. Defaults: `--schema desk`, `--contract all`. In `--smoke` mode, exits `0` after receiving 1 live SSE `Delta` frame (5-second timeout, else exit `70`).
- `pgaaf rex status [--schema SCHEMA]` (inherits global `--gateway`, `--state-dir`, `--format`) — Fetch a one-shot Rex status snapshot from `GET /v3/surface?surface=rex&tier=all` plus `<state_dir>/rex_cursor_<profile>_<schema>.json` and emit the matching OSC `7501` frame. Default: `--schema desk`.

#### 10.3.2. JSON Output Fields and Exit Codes

- `dba-ops tenant rotate-kek` outputs `{"command":"tenant rotate-kek","ok":true,"from_version":1,"to_version":2,"dry_run":false,"rotated":N,"already_current":N,"skipped_shredded":N,"failed":0,"duration_ms":N}`. When `failed == 0`, output `"ok": true` and exit `0`. When `failed > 0` or pre-flight fails, output `"ok": false` and exit `1`.
- `pgaaf rex watch --smoke` outputs `{"marker":"PGAAF_REX_SMOKE_OK","schema":"desk","last_event_id":"...","osc7501_frames":N,"osc7577_verified":true,"secrets_scrubbed":true}` (`exit 0` ok, `exit 65` invalid cursor or malformed cursor JSON, `exit 70` stream/smoke failure).
- `pgaaf rex status --format json` outputs `{"command":"rex status","ok":true,"schema":"desk","state":"idle|working|conflict|revoked|done|error","policy_epoch":N,"last_event_id":null|"<cursor>"}` (`exit 0` ok, `exit 65` malformed cursor JSON, `exit 69` gateway unreachable, `exit 70` protocol error).

#### 10.3.3. Error Messages

- `ERR_KEK_RING_INVALID`: `Invalid KEK ring configuration: '<reason>'. Fix PGAAF_TENANT_KEK_RING or PGAAF_TENANT_KEK_ACTIVE_VERSION and retry.`
- `ERR_KEK_VERSION_MISSING`: `KEK version '<version>' is absent from KekRing. Load the required key version and retry.`
- `ERR_KEK_DIGEST_MISMATCH`: `Unwrapped DEK digest for tenant '<tenant_id>' does not match runtime.tenant_keys.key_digest_sha256. Abort rotation.`
- `ERR_SSE_CURSOR_INVALID`: `Invalid Last-Event-ID cursor '<raw>'. Expected <tli>:<lsn>:<seq>.` (HTTP `400` `ProblemDetails` on SSE endpoints, exit `65` on CLI `--last-event-id`).

### 10.4. Operator Runbook Procedures (Strict STE100)

#### 10.4.1. Zero-Downtime Online KEK Rotation (`V1` to `V2`)

1. Phase A rollout: set `PGAAF_TENANT_KEK_RING="1:<V1_HEX>,2:<V2_HEX>"` with `PGAAF_TENANT_KEK_ACTIVE_VERSION=1` on all `Gateway` pods and roll them so every pod can unwrap `V2` DEKs.
2. Phase B rollout: update `PGAAF_TENANT_KEK_ACTIVE_VERSION=2` on all `Gateway` pods and roll them so new DEKs wrap under `V2` while `V1` DEKs remain readable.
3. Export the same `PGAAF_TENANT_KEK_RING` and `OPERATOR_DSN` (`user=pgaaf_direct_operator sslmode=verify-full sslcert=... sslkey=... sslrootcert=...`) in the operator shell running `dba-ops`.
4. Run `dba-ops tenant rotate-kek --dsn "$OPERATOR_DSN" --from-version 1 --to-version 2 --dry-run` to verify `V1` unwraps and inspect candidate counts.
5. Run `dba-ops tenant rotate-kek --dsn "$OPERATOR_DSN" --from-version 1 --to-version 2 --batch-size 100` and confirm `failed == 0`.
6. Re-run the unfiltered command once to confirm zero unshredded `V1` keys remain (`rotated == 0`, `failed == 0`, `already_current > 0`, `skipped_shredded` unchanged).
7. Remove `V1` from `PGAAF_TENANT_KEK_RING` (`"2:<V2_HEX>"`) and reload `Gateway` pods.

#### 10.4.2. Post-Failover SSE Resync and Batched Outbox Pruning

1. Apply `sql/kernel/migrations/20261223_m10_sse_backfill_and_kek_rotation.sql` and confirm `verify_runtime_m10_compat` passes on gateway startup.
2. After primary promotion (`TLI` increments), confirm reconnecting clients sending a prior-timeline `Last-Event-ID` receive `event: resync` with `reason = "tli_mismatch"` and refresh cleanly.
3. Schedule a daily batched prune under `pgaaf_migration_owner` (`$MIGRATION_DSN`) deleting `runtime.outbox` rows where `status = 'delivered' AND created_at < clock_timestamp() - interval '24 hours'` in batches of `5000` rows.

### 10.5. Conformance Matrix and Verification Commands

- **Live PG 19 Conformance (`crates/conformance/tests/m10_wave8_ux_sse_rex_kek.rs`):**
  1. **Conflict UX (`ADR-068`):** Trigger `P0009` on `desk`, `atelier`, and `b3zl` via PG commit race (plus unit test `map_decide_err` for Decide mismatch). Assert structured `ConflictContext` (`entity_key`, `expected_ledger_seq`, `actual_ledger_seq`, `server_head`), degraded `server_head: None` fallback, `Web` `409 text/html` `<dialog open id="conflict-dialog">` + `INLINE_JS <= 2,048` B, `TUI` modal + `60x20` wrap + `--smoke`, and strict `409` disambiguation (never `Revoked`).
  2. **SSE Backfill (`ADR-069`):** Disconnect and reconnect `/v3/events/all` (wildcard for authorized contracts), `/web/events`, and `/v3/a2ui/stream` with `Last-Event-ID`. Assert exact missed-event replay with zero duplicates and cross-tenant `read_sse_backfill` isolation. Assert `event: resync` on stale `TLI`, `> 256` cap overflow, broadcast lag, and simulated `retention_gap` (proving pruned `delivered` rows and `> 24h` anchors trigger resync even while older `dead_letter` rows remain). Also assert immediate `409` or `event: revoked` before backfill on `policy_epoch` bump.
  3. **Rex Live Panes (`ADR-070`):** Run `pgaaf rex watch --smoke`, `pgaaf rex status`, and existing `pgaaf rex emit-lua`. Assert OSC `7501` frames, SHA-256 MAC OSC `7577` resume payload with `last_event_id`, `luaparse-rs` AST + golden `sha256`, and zero leakage of `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, or `PGPASSWORD`.
  4. **Online KEK Rotation (`ADR-071`):** Provision tenants under `V1`, shred one tenant, and rotate `V1 -> V2` via `run_rotate_kek_with_telemetry` and `dba-ops tenant rotate-kek`. Assert dual-version write and audit read (`decode_fact_payload_for_tenant`), idempotent rerun, `shredded` skip, zero `A3` Fact Ledger mutations, `pgaaf_kek_rotations_total` increments, and post-rotation read after retiring `V1` from `KekRing`.
  5. **Isolated GUI Lane (`A8`):** Verify `Desktop-Slint` `ConflictDialogState`, reload/reapply callbacks, and `Last-Event-ID` reconnect under `i-slint-backend-testing` in `gui-slint-lane`.

```bash
cargo deny --exclude pgaaf-surface-desktop-slint check
cargo clippy --all-targets -- -D warnings
cargo test --package pgaaf-conformance --test static_dag_and_purity
./scripts/local-ci.sh --lane static --lane archify --lane pg19 --lane chaos
cargo test --package pgaaf-surface-desktop-slint
cargo deny check --workspace
```

## 11. Navigation

- Up: [Architecture Documentation Contents](0501-contents.md)
- Previous: [Milestone M9.1 Automated PITR Drills, REPACK Runbooks, Quotas, and Tenant Offboarding Decisions](0531-m9-1-pitr-repack-and-tenant-offboarding-decisions.md)
- Index: [Architecture Semantic Index and Glossary](0598-index.md)
