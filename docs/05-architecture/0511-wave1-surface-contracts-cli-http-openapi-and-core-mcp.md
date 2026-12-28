---
type: spec
title: "Wave 1 Surface Contracts: CLI, HTTP/OpenAPI, and Core MCP 2026-07-28"
description: Normative PGaAF v3 spec for Wave 1 OAuth 2.1 Bearer auth, HTTP/OpenAPI 3.1, CLI clap dispatch, Core MCP 2026-07-28, and the LedgerDesk reference domain.
tags: [architecture, wave1, cli, http, openapi, mcp, oauth21, ledgerdesk, s-1005]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0314, docs/0316, docs/0319, docs/0501, docs/0502, docs/0504, docs/0507, docs/0508, docs/0598]
---

# Wave 1 Surface Contracts: CLI, HTTP/OpenAPI, and Core MCP 2026-07-28

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. OAuth 2.1 Bearer Flow for CLI and HTTP Gateway (q1)](#41-oauth-21-bearer-flow-for-cli-and-http-gateway-q1)
  - [4.2. HTTP/OpenAPI 3.1 Wire Contract and Cross-Transport Causal Propagation (q2)](#42-httpopenapi-31-wire-contract-and-cross-transport-causal-propagation-q2)
  - [4.3. Core MCP 2026-07-28 Transports and 4,000-Token Budget (q3)](#43-core-mcp-2026-07-28-transports-and-4000-token-budget-q3)
  - [4.4. Minimal Reference Domain Schema Proving A1-A8 (q4)](#44-minimal-reference-domain-schema-proving-a1-a8-q4)
  - [4.5. CLI Dynamic Surface Dispatch and Output/Exit Contract (q5)](#45-cli-dynamic-surface-dispatch-and-outputexit-contract-q5)
- [5. Routine Choices](#5-routine-choices)
- [6. Normative Wave 1 Surface and Reference Domain Specification](#6-normative-wave-1-surface-and-reference-domain-specification)
  - [6.1. OAuth 2.1 Bearer and Policy Epoch Revocation Flow](#61-oauth-21-bearer-and-policy-epoch-revocation-flow)
  - [6.2. HTTP/OpenAPI 3.1 Routes, Causal Headers, and CLI Persistence](#62-httpopenapi-31-routes-causal-headers-and-cli-persistence)
  - [6.3. Core MCP 2026-07-28 Transports and Two-Tier Tool Discovery](#63-core-mcp-2026-07-28-transports-and-two-tier-tool-discovery)
  - [6.4. LedgerDesk Minimal Reference Domain Schema](#64-ledgerdesk-minimal-reference-domain-schema)
  - [6.5. CLI Dynamic Dispatch and Deterministic Exit Codes](#65-cli-dynamic-dispatch-and-deterministic-exit-codes)
- [7. Verified Facts](#7-verified-facts)
- [8. Wave 1 Live PG 19 Conformance Matrix](#8-wave-1-live-pg-19-conformance-matrix)
- [9. Risks](#9-risks)
- [10. Deferred](#10-deferred)
- [11. Open Threads](#11-open-threads)

</details>

---

## 1. Summary

This specification ratifies the Wave 1 wire contracts and minimal reference domain for Linear issue `S-1005` (Milestone `M3`). All six interactive interview decisions (`q1`–`q6`) accepted Option `A` on `2026-12-14`. It locks OAuth 2.1 Bearer authentication through `crates/bin/gateway` with zero PostgreSQL drivers in CLI or surface crates (`A7`). It also locks deterministic HTTP/OpenAPI 3.1 routes with `(timeline_id, lsn)` causal propagation (`A6`) and Core MCP `2026-07-28` over Streamable HTTP and `stdio` within `<= 4,000` tokens. Dynamic `clap` CLI dispatch and the `LedgerDesk` reference domain prove `A1`–`A8`. Closing `S-1005` unblocks Wave 2 (`S-1006`) and Wave 3 (`S-1007`).

## 2. Terms

Canonical domain definitions also reside in [GLOSSARY.md](../../GLOSSARY.md):

- **Causal Token:** The `(timeline_id, lsn)` watermark (`<tli>:<lsn>`) returned after a write and sent on subsequent reads to enforce monotonic Read-Your-Writes across transports. Avoid: `bare LSN`, `read timestamp`.
- **Core MCP Tier:** The default subset of authorized operations exposed by `tools/list` within the `<= 4,000`-token context budget, paired with on-demand `extended` tool discovery. Avoid: `full tool dump`, `unbounded MCP catalog`.
- **Reference Domain:** The minimal, zero-coupling domain schema (`LedgerDesk`) proving `A1`–`A8`, `Forma`, and Wave 1 surfaces end-to-end on live PostgreSQL 19 without `Atelier` or `B3ZL`. Avoid: `demo app`, `prod tenant`.

## 3. Why

Milestone `M0` locked the Axiom Core (`0502`), `Gather-Decide-Commit` (`0504`), `discover_surface()` (`0507`), and gateway causal routing (`0319`). Milestone `M2` locked `Forma` compilation (`0508`). Before Wave 1 coding starts, `crates/surfaces/{cli,http,mcp}` and `crates/bin/{cli,gateway}` need exact wire contracts, OAuth 2.1 flows, MCP token-budget mechanics, and one minimal reference domain free of `Atelier` or `B3ZL` coupling.

## 4. Locked Decisions

### 4.1. OAuth 2.1 Bearer Flow for CLI and HTTP Gateway (q1)

**Decision:** **Option A — Use OAuth 2.1 Authorization Code + PKCE (`S256`) on `127.0.0.1` loopback for `pgaaf auth login`, with Device Authorization Grant (`RFC 8628`) for headless SSH and Client Credentials for M2M services. Store refresh tokens only in the OS keychain and scrub `PGAAF_OAUTH_BEARER` from child processes. Check `EdDSA` (`OKP`/`Ed25519`, per `0517` §4.2) JWTs locally in `crates/bin/gateway` against cached JWKS (`<= 5m` TTL) plus `pgaaf_policy_epoch` `NOTIFY` revocation, then bind `app.*` GUCs via `set_config(..., true)`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: OAuth 2.1 PKCE/Device/M2M + OS keychain + local JWKS + `policy_epoch`** | good | good | mixed | good |
| B: RFC 7662 remote token introspection on every gateway request | good | good | mixed | poor |
| C: Static Argon2id API keys in PG 19 (defer OAuth 2.1 to Wave 2) | mixed | mixed | poor | good |

- **Why A won (and weakest axis):** Option A satisfies OAuth 2.1 across CLI, HTTP, and MCP with zero C `libpq` and zero `tokio-postgres` in CLI (`A7`). It also avoids per-request IdP RTT. Its weakest axis is risk. Local JWKS checking relies on short access-token TTLs (`<= 5m`) plus `pgaaf_policy_epoch` `NOTIFY` (`0507`) to cancel revoked sessions immediately.
- **Why B lost:** Calling the IdP on every request adds network latency and turns IdP outages into full gateway downtime.
- **Why C lost:** Static API keys defer required OAuth 2.1 flows and force auth rework before Wave 2.

### 4.2. HTTP/OpenAPI 3.1 Wire Contract and Cross-Transport Causal Propagation (q2)

**Decision:** **Option A — Project HTTP routes and OpenAPI 3.1 (`GET /openapi.json`, `GET /v3/surface`) mechanically from `discover_surface('http', 3, 'all')`. Use `POST /v3/commands/{contract_id}` (`Idempotency-Key` required, returning `X-Pg-Commit-Token: <tli>:<lsn>` and `X-Pg-Policy-Epoch`), `GET /v3/queries/{contract_id}`, `GET /v3/resources/{contract_id}/{key}` (accepting `X-Pg-After-Token`), and `GET /v3/events/{contract_id}` SSE (`Last-Event-ID`). Propagate W3C `traceparent`, emit redacted `RFC 9457` errors, and persist CLI causal tokens in `~/.local/state/pgaaf/causal.json`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Deterministic `discover_surface()` HTTP/OpenAPI + causal headers + CLI cache** | good | good | good | good |
| B: Heuristic REST noun-verb URL synthesis (`PUT`/`PATCH`/`DELETE`) | mixed | poor | poor | good |
| C: GraphQL endpoint over HTTP instead of OpenAPI 3.1 | mixed | mixed | poor | mixed |

- **Why A won:** Best on every axis. Mechanical projection guarantees zero OpenAPI drift (`A5`), maps every error through `runtime.error_catalog` (`0507`), and gives automatic Read-Your-Writes across sequential CLI commands via `causal.json`.
- **Why B lost:** Heuristic verb mapping breaks `A5` determinism and clashes with append-only `Command` semantics.
- **Why C lost:** GraphQL adds query-complexity overhead outside the `S-1005` OpenAPI scope.

### 4.3. Core MCP 2026-07-28 Transports and 4,000-Token Budget (q3)

**Decision:** **Option A — Host MCP `2026-07-28` Streamable HTTP at `/v3/mcp` inside `crates/bin/gateway` (with OAuth 2.1 `RFC 9728` Protected Resource Metadata and `Mcp-Session-Id` tracking causal `(tli, lsn)` + `policy_epoch`). Serve `stdio` through `pgaaf mcp serve --stdio` in `crates/bin/cli` as a zero-PG-driver JSON-RPC proxy to `/v3/mcp`. Cap default `tools/list` to `mcp_tier = 'core'` (`<= 4,000` tokens via `ceil(utf8_bytes / 3.5)`) plus `pgaaf_discover_tools` and `pgaaf_invoke_tool` for `extended` tools. Map `is_resource` to `resources/read`, `is_task` to MCP Tasks, and causal tokens to `_meta["pgaaf.causalToken"]`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Streamable HTTP + `stdio` proxy + `core` `<= 4,000` tokens + `pgaaf_discover_tools`** | good | good | mixed | good |
| B: Expose all authorized tools in `tools/list` via cursor pagination only | mixed | mixed | poor | poor |
| C: Streamable HTTP only in Wave 1 (defer `stdio` to Wave 2) | poor | poor | mixed | good |

- **Why A won (and weakest axis):** Option A supports both local `stdio` and remote Streamable HTTP MCP hosts. It keeps `crates/bin/cli` free of PG drivers (`A7`) and bounds prompt context to `<= 4,000` tokens. Its weakest axis is risk: invoking an `extended` tool takes two LLM hops (`pgaaf_discover_tools` then `pgaaf_invoke_tool`). Keeping frequent operations in `mcp_tier = 'core'` mitigates this cost.
- **Why B lost:** MCP hosts eagerly fetch every page of `tools/list`, exceeding `4,000` tokens on real schemas.
- **Why C lost:** Dropping `stdio` breaks local MCP hosts required by `S-1005`.

### 4.4. Minimal Reference Domain Schema Proving A1-A8 (q4)

**Decision:** **Option A — Lock `LedgerDesk`, a multi-tenant Work-Item and Time-Slot Reservation reference domain with zero `Atelier` or `B3ZL` coupling. Include three tables (`work_item`, `resource_reservation` using `WITHOUT OVERLAPS`, and partitioned `work_item_fact`), three commands (`create_work_item`, `assign_work_item`, `reserve_slot`), two queries (`get_work_item` as a derived `Resource`, `list_work_items`), one event (`work_item_assigned`), two roles (`desk_viewer`, `desk_operator`), and one `migration_staging` sidecar test.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `LedgerDesk` (3 tables, 3 commands, 2 queries, 1 event, 2 roles)** | good | good | good | good |
| B: Minimal single-table Todo CRUD app | good | poor | mixed | good |
| C: Stripped-down `Atelier` vertical slice | mixed | poor | poor | mixed |

- **Why A won:** Best on every axis. `LedgerDesk` proves `WITHOUT OVERLAPS` (`A1`) and multi-role `FORCE RLS` (`A2`). It also proves partitioned `A3` ledgers, `OutboxIntent` (`A4`), `core` MCP discovery (`A5`), and zero `Atelier` coupling.
- **Why B lost:** A Todo CRUD table misses temporal exclusions, derived `Task`, and `extended` MCP tool discovery.
- **Why C lost:** Coupling Wave 1 conformance to `Atelier` violates `0314` §5 and `S-1005`.

### 4.5. CLI Dynamic Surface Dispatch and Output/Exit Contract (q5)

**Decision:** **Option A — Combine static bootstrap subcommands (`auth`, `surface`, `mcp serve --stdio`, `config`) with dynamic `clap` subcommands built from an epoch-checked `discover_surface('cli', 3, 'all')` cache and fallback `pgaaf run <contract_id>`. Output deterministic `--format json|table` (JSON default when non-TTY), map exit codes strictly from `runtime.error_catalog` (`64`/`65`/`66`/`70`/`75`/`77`), generate UUIDv7 `Idempotency-Key` headers automatically, and persist `(tli, lsn)` tokens automatically.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Hybrid static bootstrap + dynamic `clap` from `discover_surface()`** | good | good | mixed | good |
| B: Compile-time generated per-domain CLI binary | poor | mixed | mixed | mixed |
| C: Raw `pgaaf invoke <contract_id> --json` only | poor | good | good | good |

- **Why A won (and weakest axis):** Option A provides typed `--help` and flags while staying 100% driven by live `discover_surface()` (`A5`) with zero PG drivers (`A7`). Its weakest axis is risk: the cached surface envelope can lag after a server migration until refreshed. Comparing `X-Pg-Policy-Epoch` / `ETag` and auto-refreshing on `P0004` or `404` mitigates stale caches.
- **Why B lost:** Recompiling the CLI for each domain migration breaks `A5` live discovery.
- **Why C lost:** Omitting dynamic `clap` flags degrades interactive operator ergonomics.

## 5. Routine Choices

- **Wave 1 live PG 19 conformance matrix (`q6` -> Option A):** Require all seven live PG 19 checks in `crates/conformance` over `LedgerDesk` (§8) to pass. Milestone `M3` closes and Wave 2 (`S-1006`) or Wave 3 (`S-1007`) starts only after all seven pass.

## 6. Normative Wave 1 Surface and Reference Domain Specification

### 6.1. OAuth 2.1 Bearer and Policy Epoch Revocation Flow

All Wave 1 surfaces (`CLI`, `HTTP`, `MCP`) authenticate to `crates/bin/gateway` using OAuth 2.1 Bearer tokens. Neither `crates/surfaces/*` nor `crates/bin/cli` links `tokio-postgres` or C `libpq` (`A7`).

```mermaid
---
title: Wave 1 OAuth 2.1 Bearer Auth and Policy Epoch Revocation Flow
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
sequenceDiagram
    participant CLI as crates/bin/cli (Zero PG Drivers)
    participant IdP as OAuth 2.1 IdP (PKCE / Device / M2M)
    participant GW as crates/bin/gateway (crates/strata)
    participant PG as PG 19 Primary (FORCE RLS)
    CLI->>IdP: Auth Code + PKCE S256 (127.0.0.1 loopback)
    IdP-->>CLI: Access Token (TTL <= 5m) + Refresh Token (OS Keychain)
    CLI->>GW: POST /v3/commands/{id} + Bearer + Idempotency-Key
    GW->>GW: Check JWT (Cached JWKS) + Check Policy Epoch Cache
    GW->>PG: BEGIN + set_config(app.*, true) + Commit Routine + COMMIT
    PG-->>GW: Receipt + (TLI, LSN)
    GW-->>CLI: 200 OK + X-Pg-Commit-Token + X-Pg-Policy-Epoch
    Note over PG,GW: On role revoke, principal_bindings bumps policy_epoch -> NOTIFY pgaaf_policy_epoch -> GW evicts streams
```

Diagram summary: `crates/bin/cli` fetches short-lived OAuth 2.1 tokens via PKCE or Device Code and stores refresh tokens in the OS keychain. `crates/bin/gateway` checks JWTs locally and enforces `pgaaf_policy_epoch` revocations.

Security rules enforced by `crates/bin/cli` and `crates/bin/gateway`:

1. Interactive login uses OAuth 2.1 Authorization Code + PKCE (`S256`) on `127.0.0.1` with an ephemeral port. Headless environments use Device Authorization Grant (`RFC 8628`). Service accounts use Client Credentials.
2. Refresh tokens live only in the OS keychain (`keyring`). `crates/bin/cli` writes zero plaintext tokens to disk and scrubs `PGAAF_OAUTH_BEARER` from any spawned child process (`0307` §4 #8).
3. `crates/bin/gateway` checks `iss`, `aud`, `exp`, `sub`, `tenant_id`, and `roles` against cached JWKS (`EdDSA` / `OKP` `Ed25519` only per `0517` §4.2; `RS256` rejected; access token TTL `<= 5m`). If the caller's epoch trails `runtime.principal_bindings.policy_epoch`, the gateway rejects with `P0004` (`409 Conflict`).

### 6.2. HTTP/OpenAPI 3.1 Routes, Causal Headers, and CLI Persistence

`crates/surfaces/http` (`axum`) projects routes mechanically from `runtime.discover_surface('http', 3, 'all')` (`0507`) and serves the live OpenAPI 3.1 document at `GET /openapi.json`.

| Endpoint | Method | Required / Optional Headers | Response & Semantics |
| --- | --- | --- | --- |
| `/openapi.json` | `GET` | `Authorization: Bearer` | OpenAPI 3.1 JSON projected from caller-visible `discover_surface('http', 3, 'all')`. |
| `/v3/surface` | `GET` | `Authorization: Bearer`, `If-None-Match` | Versioned `3.3` `Surface Discovery Envelope` (`0526`) + `ETag` + `X-Pg-Policy-Epoch`. |
| `/v3/commands/{contract_id}` | `POST` | `Authorization`, `Idempotency-Key` (req), `traceparent` | Executes `Gather-Decide-Commit`. Returns `201 CREATED` (`202 ACCEPTED` for `is_task`, `200 OK` on idempotent replay), `X-Pg-Commit-Token: <tli>:<lsn>`, and `X-Pg-Policy-Epoch`. |
| `/v3/queries/{contract_id}` | `GET` | `Authorization`, `X-Pg-After-Token` (opt), `traceparent` | Routes standby `WAIT FOR LSN` (`0319`). Returns rows and `X-Pg-Observed-Token: <tli>:<lsn>`. |
| `/v3/resources/{contract_id}/{key}` | `GET` | `Authorization`, `X-Pg-After-Token` (opt), `traceparent` | Derived `Resource` (`is_resource = true`) keyed lookup returning entity JSON and `X-Pg-Observed-Token`. |
| `/v3/events/{contract_id}` | `GET` | `Authorization`, `Last-Event-ID` (opt) | SSE (`text/event-stream`) Plane 1 wakeups. Closes immediately on `principal_policy_epoch` increment. |

Error and causal rules:

- **Causal Token format:** `<timeline_id>:<lsn>` (for example `1:0/16B3748`), parsed into `(u32, PgLsn)` before routing (`0319` §4.2). Malformed tokens fail with `P0003` (`400 Bad Request`).
- **Errors:** Every failure returns `Content-Type: application/problem+json` (`RFC 9457`) from `runtime.error_catalog` with redacted diagnostics and `instance = correlation_id` (`0507` §4.6).
- **CLI causal persistence:** `crates/bin/cli` saves the latest `X-Pg-Commit-Token` per `(profile, tenant_id)` in `~/.local/state/pgaaf/causal.json` and attaches `X-Pg-After-Token` automatically on subsequent reads (`--after-token` and `--no-causal` override).

### 6.3. Core MCP 2026-07-28 Transports and Two-Tier Tool Discovery

`crates/surfaces/mcp` implements a lean pure-Rust JSON-RPC 2.0 `McpServer` (`0517` §4.1, with MCP Tasks `tasks/{get,list,result,cancel}` implemented in `0544` / `S-1017`) exposing MCP `2026-07-28` over two transports without duplicating domain logic or pulling PostgreSQL drivers into `crates/bin/cli`:

```mermaid
---
title: Core MCP 2026-07-28 Dual Transport and 4,000-Token Budget Architecture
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
    HOST1["Local MCP Host (stdio)"] --> PROXY["pgaaf mcp serve --stdio (crates/bin/cli, Zero PG Drivers)"]
    HOST2["Remote MCP Host (Streamable HTTP)"] --> MCP["POST/GET/DELETE /v3/mcp (crates/bin/gateway)"]
    PROXY -- "OAuth 2.1 Bearer + Streamable HTTP" --> MCP
    MCP --> CORE["tools/list: mcp_tier='core' (<= 4,000 Tokens)"]
    MCP --> META["Built-in Meta-Tools: pgaaf_discover_tools + pgaaf_invoke_tool"]
    MCP --> RES["resources/list + resources/read (is_resource = true)"]
    MCP --> TASK["MCP Tasks + Progress (is_task = true)"]
    META -- "FORCE RLS Filtered" --> EXT["mcp_tier='extended' Operations"]
```

Diagram summary: Both local `stdio` proxies and remote Streamable HTTP hosts terminate at `/v3/mcp` in `crates/bin/gateway`, which caps `tools/list` to `core` tools (`<= 4,000` tokens) and routes `extended` tools through built-in discovery meta-tools.

Mandatory MCP `2026-07-28` rules:

1. **Auth discovery:** `crates/bin/gateway` serves `/.well-known/oauth-protected-resource` (`RFC 9728`) pointing MCP clients to the OAuth 2.1 authorization server.
2. **Session state:** `Mcp-Session-Id` binds `(principal_id, policy_epoch, causal_token)` in gateway memory. Incrementing `policy_epoch` closes the session SSE stream immediately.
3. **Token budget (`<= 4,000` tokens):** `tools/list` returns only `mcp_tier = 'core'` operations from `discover_surface('mcp', 3, 'core')` plus `pgaaf_discover_tools(query, limit)` and `pgaaf_invoke_tool(contract_id, args, idempotency_key)`. `crates/surfaces/mcp` estimates tokens via `ceil(utf8_bytes / 3.5)` and enforces `<= 4,000` tokens in Tier 1 CI.
4. **Causal metadata and errors:** Every tool response sets `_meta["pgaaf.causalToken"]` and updates the session watermark. Tool failures return `isError: true` with `error_code`, `retryable`, and redacted `correlation_id` from `runtime.error_catalog`.

### 6.4. LedgerDesk Minimal Reference Domain Schema

`LedgerDesk` lives under `forma/ledgerdesk/` (`forma.toml` + `crates/decisions/ledgerdesk`) with zero `Atelier` or `B3ZL` coupling. It exercises every axiom (`A1`–`A8`) on live PG 19:

| Component | Name | Specification | Axioms Proved |
| --- | --- | --- | --- |
| **Table** | `desk.work_item` | `(tenant_id, app_instance_id, id)` PK + unique `public_id`, `title desk.work_title NOT NULL`, `status desk.work_item_status NOT NULL`, `ledger_seq bigint NOT NULL`, `FORCE RLS` (`0526` moves `assignee` into 1:1 optional extension `desk.work_item_assignment`) | `A1`, `A2`, `A3` |
| **Table** | `desk.resource_reservation` | `PRIMARY KEY (tenant_id, app_instance_id, resource_id, valid_during WITHOUT OVERLAPS)` via `btree_gist 1.9`, `FORCE RLS` | `A1`, `A2`, `A8` |
| **Ledger** | `desk.work_item_fact` | `PARTITION BY RANGE (occurred_at)`, per-leaf `ENABLE ALWAYS` `BEFORE UPDATE OR DELETE FOR EACH ROW` plus `BEFORE TRUNCATE FOR EACH STATEMENT` triggers (`P0007`) | `A3` |
| **Sidecars** | `migration_staging.work_item__priority`, `work_item__category` | 1:1 PK `NOT NULL` sidecars exercising four-phase expand, backfill, vertical extension (`priority`), shadow swap (`category`), and rollback (`0508` §6.4, `0526`) | `A3` |
| **Command** | `desk.create_work_item` | `mcp_tier = 'core'`, `idempotent = true`, pure Rust `Decide` + `ON CONFLICT DO SELECT`, derived `Task` linked to `desk.work_item_created` | `A4`, `A5` |
| **Command** | `desk.assign_work_item`, `desk.unassign_work_item` | `mcp_tier = 'core'`, upserts/clears `desk.work_item_assignment`, emits `OutboxIntent` (`ledgerdesk.work_item.assigned`), derived `Task` linked to `desk.work_item_assigned` (`0526`) | `A4`, `A5` |
| **Command** | `desk.reserve_slot` | `mcp_tier = 'extended'`, proves `WITHOUT OVERLAPS` `23P01` rejection and `pgaaf_discover_tools` discovery | `A1`, `A5` |
| **Query** | `desk.get_work_item` | `BEGIN ATOMIC`, `is_resource = true`, `resource_key_columns = '{work_item_id}'` (HTTP `/v3/resources/...`, MCP `resources/read`) | `A5`, `A6` |
| **Query** | `desk.list_work_items` | `BEGIN ATOMIC`, `mcp_tier = 'core'`, proves standby `WAIT FOR LSN` Read-Your-Writes | `A5`, `A6` |
| **Events** | `desk.work_item_created`, `desk.work_item_assigned` | Compact `NOTIFY` wakeups (`< 8 KB`) streaming over SSE and evicted on `policy_epoch` bump | `A2`, `A6` |
| **Policies** | `desk_viewer`, `desk_operator` | `desk_viewer` sees queries only. `desk_operator` sees commands and queries. Revoking `desk_operator` increments `policy_epoch`. | `A2`, `A5`, `A6` |

### 6.5. CLI Dynamic Dispatch and Deterministic Exit Codes

`crates/bin/cli` (`pgaaf`) depends only on `crates/foundation` and `crates/surfaces/{cli,tui,rex}` (`A7`).

- **Active commands (`0517` §4.2, `0543` §4.3, `0544` / `S-1015`–`S-1016`):** `pgaaf auth {login,logout,status}` (with OS `keyring`), `pgaaf config`, `pgaaf surface {inspect,refresh}`, dynamic `<schema> <proc>` subcommands, `pgaaf run <contract_id> [--arg k=v] [--json <payload>]`, `pgaaf mcp serve --stdio`, `pgaaf tui [--smoke]`, `pgaaf rex emit-lua`, with `--after-token`/`--causal-token` and `--no-causal` overrides.
- **Output and exit codes:** Unconditionally default to `--format json` (`CliFormat::Json`, per `2026-12-21_DRIFT_RESOLUTION_DECISIONS.md` `q5`; pass `--format table` explicitly for ASCII tables). Exit `0` on success. Map every failure strictly to `runtime.error_catalog.cli_exit_code` (`64` usage/cursor, `65` data/validation/conflict, `66` not found, `70` redacted fallback, `75` retryable conflict/timeout, `77` auth/forbidden).

## 7. Verified Facts

- `0502` `A7` bans `tokio-postgres`, `postgres`, `deadpool-postgres`, `sqlx`, `diesel`, `libpq-sys`, and `pq-sys` from `crates/foundation`, `crates/surfaces/*`, and `crates/bin/cli` ([0502-axiom-core-rejection-gate-and-workspace-dag.md](0502-axiom-core-rejection-gate-and-workspace-dag.md) §6.1, §6.3).
- `0507` locks `runtime.discover_surface('mcp', 3, 'core')`, `runtime.principal_bindings.policy_epoch`, `pgaaf_policy_epoch` `NOTIFY`, and redacted `RFC 9457` / CLI `70` / MCP `isError` fallbacks ([0507-contract-metadata-discover-surface-and-error-catalog.md](0507-contract-metadata-discover-surface-and-error-catalog.md) §4–§5).
- `0319` locks pinned `WAIT FOR LSN` (`TIMEOUT`, `NO_THROW`), `(timeline_id, lsn)` timeline fencing, `503 Retry-After: 1` circuit breaking, and 61-byte `pgaaf:<traceparent>` in `application_name` ([0319-gateway-semaphore-listen-and-causal-routing.md](../03-research/0319-gateway-semaphore-listen-and-causal-routing.md) §4–§5).

## 8. Wave 1 Live PG 19 Conformance Matrix

Milestone `M3` closes only when `crates/conformance` passes all seven live PostgreSQL 19 checks over `LedgerDesk`:

| # | Check | Tier | Pass Criterion |
| --- | --- | --- | --- |
| 1 | `A7` zero-driver boundary | Tier 1 | `cargo metadata` and `cargo deny check` prove zero PG driver or `libpq` edges in `crates/foundation`, `crates/surfaces/{cli,http,mcp}`, and `crates/bin/cli`. |
| 2 | OAuth 2.1 and `policy_epoch` eviction | Tier 2 | Valid Bearer tokens succeed across CLI, HTTP, and MCP. Invalid tokens return `401`/`77`. Revoking `desk_operator` cancels active SSE and MCP streams before the next delta. |
| 3 | Idempotency and `P0010` parity | Tier 1 | Replaying `create_work_item` with identical `Idempotency-Key` returns the original receipt with zero duplicate facts. An altered payload returns HTTP `409`, CLI exit `65`, and MCP `isError=true`. |
| 4 | Cross-transport `(TLI, LSN)` causality | Tier 2 | Write via CLI (`create_work_item`), then read via HTTP and MCP on a lagging standby using `X-Pg-After-Token` and `_meta["pgaaf.causalToken"]`. A mismatched `TLI` routes fail-closed to primary. |
| 5 | OpenAPI 3.1 and redacted `RFC 9457` | Tier 1 | `GET /openapi.json` matches `discover_surface('http', 3, 'all')` with zero diff. An uncataloged `SQLSTATE` returns HTTP `500` `application/problem+json` with zero raw PG `DETAIL`/`HINT`. |
| 6 | MCP `2026-07-28` dual transport & budget | Tier 1 + Tier 2 | Both `pgaaf mcp serve --stdio` and `/v3/mcp` return `tools/list <= 4,000` tokens (`core` only), find `reserve_slot` via `pgaaf_discover_tools`, serve `get_work_item` via `resources/read`, and map `23P01` to `isError=true`. |
| 7 | `Forma` drift and sidecar cutover | Tier 1 | `forma check --drift` exits `0` on `LedgerDesk`, and `migration_staging.work_item__priority` completes expand, backfill, and shadow swap with `attnotnull = true` on 100% of columns. |

## 9. Risks

- **Two-hop latency for `extended` MCP tools (`q3`):** Discovering an `extended` tool via `pgaaf_discover_tools` before calling `pgaaf_invoke_tool` adds one LLM turn. Mitigation: assign high-frequency domain commands and queries to `mcp_tier = 'core'` while staying under `4,000` tokens.
- **Stale local CLI surface cache (`q5`):** Cached `discover_surface('cli', 3, 'all')` metadata can lag after a migration. Mitigation: compare `X-Pg-Policy-Epoch` and `ETag` on each request and auto-refresh on `P0004` or `404`.
- **Headless keychain unavailability (`q1`):** Minimal Linux CI containers may lack a D-Bus Secret Service daemon. Mitigation: support OAuth 2.1 Client Credentials via ephemeral in-memory tokens for headless CI while banning plaintext token files on disk.

## 10. Deferred

- **Wave 2 surfaces (`S-1006`):** Server-driven hypermedia Web UI (`axum` + `maud` + SSE) and `Ratatui` TUI (`M4`, now unblocked by `S-1005`).
- **Wave 3 foreign-host surfaces (`S-1007`):** `Slint` desktop, `A2UI v1.0`, and `Rex` wire contracts (`M5`, now unblocked by `S-1005`).
- **First-party consumer apps (`Atelier`, `B3ZL`):** Strictly leaf consumers built only after `LedgerDesk` passes all seven Wave 1 conformance checks.

## 11. Open Threads

None. All six decisions (`q1`–`q6`) settled cleanly via Option `A`.
