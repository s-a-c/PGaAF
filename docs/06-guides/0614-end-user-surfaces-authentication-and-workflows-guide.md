---
type: playbook
title: End User Guide to Surfaces, Authentication, and Daily Workflows
description: User guide for OAuth 2.1 sign-in, eight PGaAF v3 surfaces, causal reads, conflict recovery, and daily Atelier and B3ZL workflows.
tags: [guides, users, surfaces, oauth, cli, web, tui, desktop, rex, mcp, a2ui]
timestamp: 2026-12-28
provenance: agent
status: stable
related: [docs/0507, docs/0511, docs/0513, docs/0519, docs/0523, docs/0532, docs/0544, docs/0564, docs/0601, docs/0602, docs/0608, docs/0698]
---

# End User Guide to Surfaces, Authentication, and Daily Workflows

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Overview: One Contract, Eight Surfaces](#1-overview-one-contract-eight-surfaces)
- [2. Sign In and Manage Profiles](#2-sign-in-and-manage-profiles)
- [3. Discover Operations and Switch Apps](#3-discover-operations-and-switch-apps)
- [4. Daily Workflows in Atelier, B3ZL, and Rex](#4-daily-workflows-in-atelier-b3zl-and-rex)
- [5. Causal Reads and Conflict Recovery](#5-causal-reads-and-conflict-recovery)
- [6. Navigation](#6-navigation)

</details>

---

## 1. Overview: One Contract, Eight Surfaces

PGaAF v3 publishes one live contract catalog through `discover_surface()` to eight client surfaces. You can sign in once and switch apps across terminal, browser, desktop, and agent hosts.

```mermaid
---
title: One Contract Catalog Across Eight User Surfaces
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
    CAT["discover_surface() 3.3"]
    CLI["CLI (pgaaf)"]
    HTTP["HTTP / OpenAPI 3.1"]
    MCP["MCP 2026-07-28"]
    WEB["Web (/web/apps/...)"]
    TUI["TUI (Ratatui)"]
    DESK["Desktop (Slint)"]
    A2UI["A2UI v1.0"]
    REX["Rex Live Panes"]

    CAT --> CLI
    CAT --> HTTP
    CAT --> MCP
    CAT --> WEB
    CAT --> TUI
    CAT --> DESK
    CAT --> A2UI
    CAT --> REX
```

Diagram summary: The PostgreSQL 19 `discover_surface()` catalog feeds eight client surfaces: CLI, HTTP/OpenAPI, MCP, Web, TUI, Desktop-Slint, A2UI, and Rex.

Choose the surface that fits your task:

| Surface | Entry Point | Best For |
| --- | --- | --- |
| CLI | `pgaaf` | Scripts, CI jobs, and fast command calls. |
| HTTP / OpenAPI | `/v3/*` | Custom REST clients and automation tools. |
| MCP | `/v3/mcp` or `pgaaf mcp serve --stdio` | AI coding agents using `tools/list` and `tools/call`. |
| Web | `/web/apps/<schema>` | Browser forms, live SSE updates, and `Atelier` previews. |
| TUI | `pgaaf tui --schema <name>` | Keyboard-first terminal browsing and app switching. |
| Desktop | `pgaaf-desktop` | Native Skia desktop window with `Schema Switcher`. |
| A2UI | A2UI router | Declarative agent UI payloads. |
| Rex | `pgaaf rex watch` / `status` | Live terminal status frames (`OSC 7501` and `OSC 7577`). |

## 2. Sign In and Manage Profiles

Authenticate with OAuth 2.1 through `pgaaf auth login`. The CLI stores tokens in your OS keyring unless you pass `--no-keyring`.

```sh
pgaaf --gateway https://pgaaf.example.com --profile work auth login
pgaaf --profile work auth status
pgaaf --profile work config show
```

Supported OAuth flows are `pkce`, `device`, and `client-credentials`.

- Use `--profile <name>` to separate environments such as `dev`, `staging`, and `prod`.
- Use `--state-dir <path>` to isolate `config.json`, `surface.json`, and `causal.json` per workspace.
- Use `--no-keyring` only in headless CI environments with short-lived bearer tokens.
- In the Web UI, the gateway stores your session in the `pgaaf_session` cookie.

## 3. Discover Operations and Switch Apps

Refresh your local catalog cache before you run commands in a new environment or after a role change.

```sh
pgaaf --profile work surface refresh
pgaaf --profile work surface inspect --tier core
```

Switch between mounted apps on any interactive surface:

- **TUI:** Start `pgaaf tui --schema desk` and open the `Schema Switcher` to move to `atelier` or `b3zl`.
- **Desktop:** Start `pgaaf-desktop` and select an app from the `Schema Switcher`.
- **Web:** Open `/web/apps/desk`, `/web/apps/atelier`, or `/web/apps/b3zl` in your browser.

## 4. Daily Workflows in Atelier, B3ZL, and Rex

Run any discovered command with `pgaaf run` and an explicit idempotency key for safe retries.

```sh
pgaaf --profile work run desk.create_work_item \
  --arg title="Check standby lag" \
  --idempotency-key "$(uuidgen)"
```

Follow these common app workflows:

1. **Atelier authoring:** Open `/web/apps/atelier` to edit TOML models and preview diagnostics before you submit a revision.
2. **B3ZL tracking:** Create beads, update ownership, and add temporal `lattice_link` or `warp_link` dependencies in `b3zl`.
3. **Rex live panes:** Stream live SSE status frames in your terminal without polling.

```sh
pgaaf --profile work rex status --schema desk
pgaaf --profile work rex watch --schema desk --contract all
```

## 5. Causal Reads and Conflict Recovery

Every write returns a Causal Token in the format `<timeline_id>:<HEX>/<HEX>`. The CLI saves this token and sends `X-Pg-After-Token` automatically on your next read so you see your own write.

```sh
pgaaf --profile work --causal-token "1:0/1A2B3C40" run desk.list_work_items
pgaaf --profile work --no-causal run desk.list_work_items
```

Recover cleanly from the three most common client errors:

- **`P0009` (`PRECONDITION_CONFLICT`, HTTP `409`):** Another user updated the same record. Read the `ConflictContext` payload, inspect the new `ledger_seq`, and submit your edit again.
- **`P0004` (`POLICY_EPOCH_STALE`, HTTP `409`):** An admin changed your roles. Run `pgaaf surface refresh` and reconnect your SSE or Rex stream.
- **`P0010` (`IDEMPOTENCY_PAYLOAD_MISMATCH`, HTTP `409`):** You reused an idempotency key with different input data. Generate a new key for a new request.

## 6. Navigation

- Up: [Guides Documentation Contents](0601-contents.md)
- Previous: [Developer Guide to Domain Modules, Forma Types, and Local CI](0613-developer-domain-modules-forma-types-and-local-ci.md)
- Related: [Build Your First Consumer App in Atelier](0602-build-your-first-consumer-app-in-atelier.md), [Multi-App MCP Budgets, Task Streaming, and Shell Completions](0608-mcp-budgets-task-streaming-and-shell-completions.md)
- Index: [Guides Semantic Index and Glossary](0698-index.md)
