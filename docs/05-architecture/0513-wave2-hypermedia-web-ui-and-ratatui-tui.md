---
type: spec
title: Wave 2 Server-Driven Hypermedia Web UI and Ratatui TUI
description: Ratified PGaAF v3 Wave 2 specification for axum and maud Server-Driven Hypermedia over coalesced SSE and pure-Rust ratatui TUI over Wave 1 wire contracts.
tags: [architecture, wave2, web, hypermedia, sse, maud, ratatui, tui, s-1006]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0501, docs/0502, docs/0507, docs/0511, docs/0316, docs/0319, docs/0598]
---

# Wave 2 Server-Driven Hypermedia Web UI and Ratatui TUI

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary and Operator HITL Verdict](#1-summary-and-operator-hitl-verdict)
- [2. Ratified Wave 2 Web UI Contract](#2-ratified-wave-2-web-ui-contract)
  - [2.1. Variant A Layout and Native HTML Primitives](#21-variant-a-layout-and-native-html-primitives)
  - [2.2. Coalesced SSE HTML Fragment Streaming and Inline JS Cap](#22-coalesced-sse-html-fragment-streaming-and-inline-js-cap)
- [3. Ratified Ratatui TUI Contract](#3-ratified-ratatui-tui-contract)
- [4. Prototype Evidence and A7/A8 Checks](#4-prototype-evidence-and-a7a8-checks)
- [5. Mechanical Falsification and Wave 2 CI Gates](#5-mechanical-falsification-and-wave-2-ci-gates)
- [6. Risks, Deferred Items, and Prototype Provenance](#6-risks-deferred-items-and-prototype-provenance)

</details>

---

## 1. Summary and Operator HITL Verdict

This specification ratifies Wave 2 (`M4`) for Linear issue [S-1006](https://linear.app/s-a-c/issue/S-1006/validate-wave-2-server-driven-hypermedia-web-ui-and-ratatui-tui). Live human-in-the-loop testing of the throwaway Rust prototype (`prototype/s-1006-wave2-web-tui`) passed on `2026-12-14` with three explicit operator decisions:

1. **Verdict (`pass`):** Server-Driven Hypermedia over coalesced SSE (`axum` + `maud` + native HTML) paired with a pure-Rust `ratatui` TUI delivers fluid Wave 2 interactivity. It uses the Wave 1 HTTP/SSE wire contract ([0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md](0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md)) with zero JS build toolchain (`A8`) and zero PostgreSQL drivers (`A7`).
2. **Winning layout (`Variant A`):** Adopt **Variant A (Operational Table + Native `<dialog>` Modal)** as the canonical Wave 2 Web UI layout over Variant B (Split-Pane Inspector).
3. **TUI responsive wrapping:** The top wire-state bar and bottom key-hint bar in `crates/surfaces/tui` MUST wrap responsively to terminal width (`Wrap { trim: true }` with dynamic row height). Narrow terminals MUST never clip status fields.

```mermaid
---
title: Validated Wave 2 Hypermedia Web UI and Ratatui TUI Architecture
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
    GW["crates/bin/gateway (Wave 1 HTTP + 50ms Coalesced SSE)"]
    WEB["crates/surfaces/web (axum + maud, Variant A Table + Modal)"]
    TUI["crates/surfaces/tui (ratatui + crossterm, Wrapped Status Bars)"]
    BR["Browser (Native dialog/popover/form + <= 2 KB Inline EventSource)"]
    TERM["Terminal PTY (Zero PG Drivers, OAuth 2.1 Bearer)"]
    GW -- "discover_surface('web', 3, 'all') + Coalesced HTML SSE" --> WEB
    WEB -- "HTML + Native Forms (Zero JS Bundler)" --> BR
    BR -- "POST-Redirect-GET Commands" --> WEB
    GW -- "discover_surface('tui', 3, 'all') + Coalesced JSON SSE" --> TUI
    TUI -- "Responsive Wrapped Status + Live Board" --> TERM
    TERM -- "POST /v3/commands/* + Idempotency-Key" --> GW
```

Diagram summary: Both `crates/surfaces/web` and `crates/surfaces/tui` consume the identical Wave 1 gateway contract with 50ms coalesced SSE wakeups, zero PG drivers, and zero JS build toolchain.

## 2. Ratified Wave 2 Web UI Contract

### 2.1. Variant A Layout and Native HTML Primitives

`crates/surfaces/web` lives inside `default-members` (`A8`) and depends ONLY on `crates/foundation` (`A7`). It consumes `runtime.discover_surface('web', 3, 'all')` under additive minor version `3.3` (`0507` §4.4, `0526`) and renders **Variant A (Operational Table + Native `<dialog>` Modal)** via `axum` and `maud`:

- **Theme and contrast:** Declare `<meta name="color-scheme" content="light dark">` and `:root { color-scheme: light dark; }` with Catppuccin Mocha and Latte high-contrast CSS custom properties.
- **Native modal creation:** Trigger command dialogs via `<button type="button" commandfor="create-modal" command="show-modal">` and close via `command="close"`. Apply `overscroll-behavior: contain` on `dialog:modal` and `dialog::backdrop` (`overflow: hidden`) without redundant `role="dialog"` or `aria-modal` attributes.
- **Native popover inspection:** Render the live `discover_surface()` and `(TLI, LSN)` `Causal Token` inspector inside a `[popover]` element toggled by `commandfor` and `command="toggle-popover"`.
- **Native form validation:** Use HTML constraint attributes (`required`, `minlength`, `maxlength`, `pattern`) with `:user-invalid` styling and visible error text so feedback appears only after interaction.
- **Zero-JS mutation fallback:** Every create, assign, and operator action submits through standard `<form method="post">` with POST-Redirect-GET so all domain mutations work even without browser JavaScript.

### 2.2. Coalesced SSE HTML Fragment Streaming and Inline JS Cap

Pure zero-JS HTML cannot apply live DOM updates from Server-Sent Events (`0316` §2.5). Wave 2 resolves this trade-off with a strict boundary:

1. **Zero JS build toolchain (`A8`):** The repository MUST NOT add `package.json`, `node_modules`, npm, Bun, Vite, or TypeScript to `crates/surfaces/web`.
2. **Coalesced 50ms HTML fragments:** The gateway buffers burst delta wakeups over a 50ms window and streams `maud`-rendered HTML fragments (`event: board`, `event: app` for `/web/apps/{schema}`, `event: state`, `event: revoked`) over `GET /web/events`.
3. **Bounded inline listener (`<= 2 KB`):** `maud` embeds one inline `<script type="module">` (`~0.9 KB` in the prototype, hard cap `<= 2 KB` in CI). It opens `EventSource('/web/events?schema=<schema>')` (Wave 5 parameterized `?schema=`, defaulting to `desk`), swaps `#board-region` (or `#app-region` on `/web/apps/{schema}`) and `#state-strip`, intercepts `#atelier-preview-form` via `fetch()` (`0523`), shows `#revoked-banner` on `policy_epoch` bump, and loads `invokers-polyfill` only when `'commandForElement'` is absent.

## 3. Ratified Ratatui TUI Contract

`crates/surfaces/tui` depends ONLY on `crates/foundation` (`A7`, zero PG drivers) and compiles into `crates/bin/cli` (`0502` §6.3):

- **Identical Wave 1 wire contract:** Calls `GET /v3/surface`, `GET /v3/queries/*` (with `X-Pg-After-Token`), `POST /v3/commands/*` (with UUIDv7 `Idempotency-Key`), and `GET /v3/events/*` (50ms coalesced JSON SSE) over OAuth 2.1 Bearer HTTP (`0511`).
- **Responsive wrapped status lines:** The top wire-state bar (`schema_version`, `policy_epoch`, `Causal Token`, SSE state) and bottom key-hint bar MUST apply `Paragraph::wrap(Wrap { trim: true })`. Each frame MUST compute dynamic row heights from `f.area().width` so narrow terminals wrap cleanly without clipping.
- **Instant `policy_epoch` eviction:** On receiving `event: revoked` (or stream EOF after epoch increment), the TUI shows a prominent revocation status and prompts the operator to re-discover `GET /v3/surface` and reconnect.

## 4. Prototype Evidence and A7/A8 Checks

The throwaway three-crate workspace (`proto-foundation`, `proto-gateway-web`, `proto-tui`) ran live against `LedgerDesk` and passed all four unlazy gates (`G1`–`G4`):

| Gate | Scope | Measured Outcome |
| --- | --- | --- |
| `G1` | Workspace build (`cargo build`) | Compiled cleanly on `rustc 1.100.1` (`0` errors). |
| `G2` | `A7` and `A8` boundary check | `cargo metadata` found `0` PG driver crates. Zero `package.json` or `node_modules` files existed. |
| `G3` | Live Web + TUI SSE smoke check | `GET /v3/surface` (`3.1`), `GET /?variant=A`, `POST /v3/commands/desk.create_work_item`, coalesced SSE delta sync, and `policy_epoch` stream close passed (`PROTO_TUI_SMOKE_OK`). |
| `G4` | Operator HITL live inspection | Operator passed `S-1006`, selected **Variant A**, and verified responsive TUI status-bar wrapping. |

## 5. Mechanical Falsification and Wave 2 CI Gates

| Check | Tier | Pass Criterion |
| --- | --- | --- |
| Zero PG driver boundary (`A7`) | Tier 1 | `cargo metadata` and `cargo deny check` prove `crates/surfaces/{web,tui}` depend only on `crates/foundation` with zero PG drivers. |
| Zero JS build toolchain (`A8`) | Tier 1 | CI rejects any `package.json`, `pnpm-lock.yaml`, `bun.lock`, or `node_modules` under `crates/surfaces/web`. |
| Inline JS byte cap | Tier 1 | Rendered `<script>` block inside `crates/surfaces/web` stays `<= 2,048` UTF-8 bytes. |
| Narrow-terminal TUI wrap test | Tier 1 | `ratatui::backend::TestBackend::new(60, 20)` renders top status and bottom key-hint bars with zero clipped tokens. |
| Cross-surface live SSE and revocation | Tier 2 | Mutating `LedgerDesk` from `tui` pushes a coalesced HTML fragment to `web` within `200ms`, and bumping `policy_epoch` closes both SSE streams before the next delta. |

## 6. Risks, Deferred Items, and Prototype Provenance

- **Risk — Coarse fragment swap resets inline focus:** Swapping `#board-region` whole during an SSE wakeup can interrupt an open inline text input. Mitigation: keep primary creation inside Variant A's native `<dialog>` outside `#board-region` so background SSE board updates never close or reset the modal form.
- **Deferred — Offline client read cache (Plane 2):** Remains outside core unless a future consumer clears Gates 1–5 of the Rejection Gate (`0502`).
- **Throwaway prototype provenance:** Throwaway branch `prototype/s-1006-wave2-web-tui` preserves the full source (`prototypes/s-1006-wave2-hypermedia-tui/`), while `main` retains only this ratified specification.
