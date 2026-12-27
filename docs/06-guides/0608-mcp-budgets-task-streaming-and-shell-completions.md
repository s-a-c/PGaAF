---
type: playbook
title: Multi-App MCP Budgets, Task Streaming, and Shell Completions
description: Operator guide for inspecting 4,000-token MCP core budgets, streaming staged Atelier build tasks, handling policy revocation, and installing shell completions for pgaaf.
tags: [guides, mcp, budgets, tasks, sse, completions, cli, m11]
timestamp: 2026-12-27
provenance: agent
status: stable
related: [docs/0502, docs/0511, docs/0534, docs/0564, docs/0601, docs/0604, docs/0698]
---

# Multi-App MCP Budgets, Task Streaming, and Shell Completions

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Overview](#1-overview)
- [2. Inspect Multi-App MCP Core Budgets](#2-inspect-multi-app-mcp-core-budgets)
  - [2.1. Read budget metadata from tools/list](#21-read-budget-metadata-from-toolslist)
  - [2.2. Discover overflow operations with pgaaf_discover_tools](#22-discover-overflow-operations-with-pgaaf_discover_tools)
- [3. Stream Staged Atelier Build Tasks](#3-stream-staged-atelier-build-tasks)
  - [3.1. Start a preview or revision task over HTTP and SSE](#31-start-a-preview-or-revision-task-over-http-and-sse)
  - [3.2. Stream tasks concurrently over pgaaf mcp serve --stdio](#32-stream-tasks-concurrently-over-pgaaf-mcp-serve---stdio)
  - [3.3. Cancel active tasks and handle policy revocation](#33-cancel-active-tasks-and-handle-policy-revocation)
- [4. Configure pgaaf Shell Completions](#4-configure-pgaaf-shell-completions)
  - [4.1. Static completion scripts for all five shells](#41-static-completion-scripts-for-all-five-shells)
  - [4.2. Dynamic surface.json-backed Tab completion](#42-dynamic-surfacejson-backed-tab-completion)
  - [4.3. Verify offline dynamic completion and fail-closed errors](#43-verify-offline-dynamic-completion-and-fail-closed-errors)
- [5. Navigation](#5-navigation)

</details>

---

## 1. Overview

This guide shows how to operate three Milestone `M11` features locked in [0564](../05-architecture/0564-m11-multi-app-mcp-budgets-task-streaming-and-completions-decisions.md):

1. Schema-fair `4,000`-token packing for MCP `tools/list` with overflow discovery.
2. Live staged `notifications/tasks/status` and `notifications/progress` streaming for `Atelier` builds over HTTP SSE and stdio.
3. Static and live `surface.json`-backed `clap_complete` shell completions for `bash`, `zsh`, `fish`, `powershell`, and `elvish`.

```mermaid
---
title: M11 MCP Budgets, Task Streaming, and Shell Completions Flow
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
    HOST["MCP Host or Terminal"]
    STDIO["pgaaf mcp serve --stdio"]
    GW["Gateway /v3/mcp"]
    BUD["budget.rs (<= 4,000 tokens)"]
    TASK["tasks.rs (Atelier Stages)"]
    SSE["GET /v3/mcp SSE (event: revoked)"]
    COMP["pgaaf completions"]
    CACHE["<state_dir>/surface.json"]

    HOST --> STDIO
    STDIO --> GW
    HOST --> GW
    GW --> BUD
    GW --> TASK
    TASK --> SSE
    SSE --> STDIO
    HOST --> COMP
    COMP --> CACHE
```

Diagram summary: MCP hosts connect to `/v3/mcp` directly or through `pgaaf mcp serve --stdio`. The gateway packs `tools/list` within `4,000` tokens in `budget.rs` and emits staged build updates from `tasks.rs`. Revoked principals receive `event: revoked` on `GET /v3/mcp` and the stdio relay stops cleanly. Shell completions read `<state_dir>/surface.json` locally with zero network calls.

## 2. Inspect Multi-App MCP Core Budgets

### 2.1. Read budget metadata from tools/list

When multiple apps mount in one gateway, `tools/list` keeps the response at or below `4,000` tokens and returns HTTP `200`. It never returns HTTP `500` on overflow.

1. Reserve built-in tools first: `pgaaf_discover_tools`, `pgaaf_invoke_tool`, and `atelier.preview_revision` when the caller has `atelier` access.
2. Pack `core` operations round-robin across schemas (`desk` first, then alphabetical schema order).
3. Read `_meta["pgaaf.mcpBudget"]` on the response.

```sh
curl -sS -X POST "${PGAAF_GATEWAY_URL}/v3/mcp" \
  -H "Authorization: Bearer ${PGAAF_OAUTH_BEARER}" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
  | jq '.result._meta["pgaaf.mcpBudget"]'
```

| Field | Meaning |
| --- | --- |
| `cap` | Token ceiling (`4000`). |
| `usedTokens` | Estimated token count for the full `tools/list` result (`ceil(utf8_bytes / 3.5)`). |
| `includedCount` | Count of packed operation tools (excludes reserved meta-tools). |
| `overflowCount` | Count of authorized core operations moved to discovery. |
| `overflowSchemas` | Sorted list of schemas that have one or more overflow operations. |
| `totalCoreCandidates` | Total authorized core candidates (`includedCount + overflowCount`). |

### 2.2. Discover overflow operations with pgaaf_discover_tools

Use `pgaaf_discover_tools` with `schema`, `query`, and `limit` (`1` to `100`, default `25`) to inspect overflow or extended-tier contracts.

```sh
curl -sS -X POST "${PGAAF_GATEWAY_URL}/v3/mcp" \
  -H "Authorization: Bearer ${PGAAF_OAUTH_BEARER}" \
  -H "Content-Type: application/json" \
  -d '{
    "jsonrpc": "2.0",
    "id": 2,
    "method": "tools/call",
    "params": {
      "name": "pgaaf_discover_tools",
      "arguments": {
        "schema": "atelier",
        "query": "revision",
        "limit": 10
      }
    }
  }' | jq '.result.structuredContent | {totalMatches, truncated, tools: [.tools[].name]}'
```

Call any discovered contract through `pgaaf_invoke_tool` with `contract_id` and `arguments`.

## 3. Stream Staged Atelier Build Tasks

### 3.1. Start a preview or revision task over HTTP and SSE

Staged `Atelier` build contracts emit `_meta["pgaaf.stage"]` on every `notifications/tasks/status` update.

- `atelier.preview_revision` emits `queued` -> `validating_ir` -> `compiling_sql` -> `completed` (or `failed` / `cancelled`). It runs in memory and skips `committing`.
- `atelier.register_revision` emits `queued` -> `validating_ir` -> `compiling_sql` -> `committing` -> `completed` (or `failed` / `cancelled`).

Include `params._meta.progressToken` to receive matching `notifications/progress` frames.

1. Open the SSE stream in terminal A.

```sh
curl -N -sS "${PGAAF_GATEWAY_URL}/v3/mcp" \
  -H "Authorization: Bearer ${PGAAF_OAUTH_BEARER}" \
  -H "Accept: text/event-stream"
```

2. Initialize a session and start an `atelier.preview_revision` task in terminal B.

```sh
SESSION_ID="$(curl -sS -D - -o /dev/null -X POST "${PGAAF_GATEWAY_URL}/v3/mcp" \
  -H "Authorization: Bearer ${PGAAF_OAUTH_BEARER}" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize"}' \
  | awk -F': ' 'tolower($1)=="mcp-session-id"{print $2}' | tr -d '\r')"

curl -sS -X POST "${PGAAF_GATEWAY_URL}/v3/mcp" \
  -H "Authorization: Bearer ${PGAAF_OAUTH_BEARER}" \
  -H "Mcp-Session-Id: ${SESSION_ID}" \
  -H "Content-Type: application/json" \
  -d '{
    "jsonrpc": "2.0",
    "id": 2,
    "method": "tools/call",
    "params": {
      "name": "atelier.preview_revision",
      "arguments": {
        "manifest_toml": "[package]\nname = \"sample\"\nschema = \"sample\"\nforma_ir_version = \"3.0\"\nrust_crate = \"crates/decisions/sample\"\n",
        "models_toml": "[entities.item]\naggregate_head = true\ncolumns = [{ name = \"label\", type = \"text\" }]\n[entities.item.ledger]\ntable_name = \"item_fact\"\npartition_interval = \"yearly\"\npartitions = [{ suffix = \"2026\", from = \"2026-01-01 00:00:00+00\", to = \"2027-01-01 00:00:00+00\" }]\n"
      },
      "task": { "ttl": 60000 },
      "_meta": { "progressToken": "prog-1" }
    }
  }' | jq '.result.task'
```

### 3.2. Stream tasks concurrently over pgaaf mcp serve --stdio

`pgaaf mcp serve --stdio` runs concurrent `POST /v3/mcp` dispatch and a background `GET /v3/mcp` SSE relay. Task and progress notifications arrive on `stdout` without blocking `tasks/cancel`.

```sh
printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  | pgaaf --gateway "${PGAAF_GATEWAY_URL}" mcp serve --stdio
```

Export `PGAAF_OAUTH_BEARER` or authenticate first with `pgaaf auth login`. The proxy exits cleanly on `stdin` EOF or on `event: revoked`.

### 3.3. Cancel active tasks and handle policy revocation

Send `tasks/cancel` with the active `taskId` to stop an in-flight build before commit.

```sh
curl -sS -X POST "${PGAAF_GATEWAY_URL}/v3/mcp" \
  -H "Authorization: Bearer ${PGAAF_OAUTH_BEARER}" \
  -H "Mcp-Session-Id: ${SESSION_ID}" \
  -H "Content-Type: application/json" \
  -d "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tasks/cancel\",\"params\":{\"taskId\":\"${TASK_ID}\"}}" \
  | jq '.result | {status, stage: ._meta["pgaaf.stage"]}'
```

When `runtime.principal_bindings.policy_epoch` increases:

- An active `GET /v3/mcp` stream receives `event: revoked` with `{"revoked":true,"min_policy_epoch":...}` and closes immediately.
- A new `GET /v3/mcp` request carrying the stale epoch returns HTTP `409` (`Policy Epoch Stale`).
- On internal broadcast lag or wildcard (`Uuid::nil()`) eviction, the gateway closes affected streams fail-closed.

## 4. Configure pgaaf Shell Completions

`pgaaf completions` supports `bash`, `zsh`, `fish`, `powershell`, and `elvish`. Refresh `<state_dir>/surface.json` first with `pgaaf surface refresh` when you want completions for your mounted app schemas.

### 4.1. Static completion scripts for all five shells

Static mode emits a `clap_complete` script augmented from `--surface-json <PATH>` or `<state_dir>/surface.json`.

```sh
# Bash
pgaaf completions bash > "${XDG_DATA_HOME:-$HOME/.local/share}/bash-completion/completions/pgaaf"

# Zsh
pgaaf completions zsh > "${ZDOTDIR:-$HOME}/.zfunc/_pgaaf"

# Fish
pgaaf completions fish > "${HOME}/.config/fish/completions/pgaaf.fish"

# PowerShell
pgaaf completions powershell > "${HOME}/pgaaf.ps1"

# Elvish
pgaaf completions elvish > "${HOME}/.config/elvish/lib/pgaaf.elv"
```

### 4.2. Dynamic surface.json-backed Tab completion

Pass `--dynamic` to emit a `CompleteEnv` registration hook. On each Tab press, `pgaaf` reads `<state_dir>/surface.json` locally with zero network calls.

```sh
# Bash
source <(pgaaf completions bash --dynamic)

# Zsh
source <(pgaaf completions zsh --dynamic)

# Fish
pgaaf completions fish --dynamic | source

# PowerShell
pgaaf completions powershell --dynamic | Out-String | Invoke-Expression

# Elvish
eval (pgaaf completions elvish --dynamic | slurp)
```

> [!NOTE]
> `clap_complete` `4.6.12` deduplicates a canonical snake_case subcommand (`create_work_item`) and its kebab-case `visible_alias` (`create-work-item`). On prefix `create`, Tab returns `create-work-item`. On prefix `create_`, Tab returns `create_work_item`.

### 4.3. Verify offline dynamic completion and fail-closed errors

Test dynamic completion without a gateway connection by setting an unreachable `PGAAF_GATEWAY_URL`.

```sh
PGAAF_STATE_DIR=/path/to/state PGAAF_GATEWAY_URL=http://127.0.0.1:1 \
  COMPLETE=bash _CLAP_COMPLETE_INDEX=2 pgaaf -- pgaaf desk ""
```

Explicit `--surface-json` paths fail closed:

- Missing or unreadable file: exit `66`.
- Malformed JSON or invalid discovery envelope: exit `65`.

## 5. Navigation

- Up: [Guides Documentation Contents](0601-contents.md)
- Previous: [Signed Releases, OCI Images, and SBOM Verification](0607-signed-releases-oci-and-sbom-verification.md)
- Related: [Local Dev Bootstrap and CLI Reference](0604-local-dev-bootstrap-and-cli-reference.md), [Milestone M11 Decisions (ADR-091 to ADR-095)](../05-architecture/0564-m11-multi-app-mcp-budgets-task-streaming-and-completions-decisions.md)
- Index: [Guides Semantic Index and Glossary](0698-index.md)
