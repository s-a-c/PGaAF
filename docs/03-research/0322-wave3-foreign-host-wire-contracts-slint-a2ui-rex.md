---
description: Primary-source wire contracts, golden-byte CI falsifiers, and cargo-deny license and target boundaries for Slint Desktop, Google A2UI v1.0, and Rex.
provenance: agent
related: [docs/0301, docs/0308, docs/0314, docs/0316, docs/0502, docs/0507, docs/0511, docs/0398]
status: ratified
tags: [research, wave3, slint, a2ui, rex, cargo-deny, wire-contracts, s-1007]
timestamp: 2026-12-14
title: Wave 3 Foreign-Host Wire Contracts for Slint Desktop, A2UI v1.0, and Rex
type: research
---

# Wave 3 Foreign-Host Wire Contracts for Slint Desktop, A2UI V1.0, and Rex

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

* [1. Summary and Primary-Source Findings](#1-summary-and-primary-source-findings)
* [2. Slint Desktop Licensing, Cargo-Deny Isolation, and GUI CI Lane](#2-slint-desktop-licensing-cargo-deny-isolation-and-gui-ci-lane)
  * [2.1. Slint Triple-License SPDX Expression and Scoped Exceptions](#21-slint-triple-license-spdx-expression-and-scoped-exceptions)
  * [2.2. Headless A8 Partitioning and Display-Free Testing](#22-headless-a8-partitioning-and-display-free-testing)
* [3. Google A2UI V1.0 Wire Contract and Golden-Byte Falsifiers](#3-google-a2ui-v10-wire-contract-and-golden-byte-falsifiers)
  * [3.1. A2UI V1.0 Envelopes and Null-Deletion Isolation](#31-a2ui-v10-envelopes-and-null-deletion-isolation)
  * [3.2. Pure-Rust JSON Schema 2020-12 and Golden-Byte Checks](#32-pure-rust-json-schema-2020-12-and-golden-byte-checks)
* [4. Rex Terminal OSC 7501/7577, Token Scrubbing, and Foreign Init.lua Emission](#4-rex-terminal-osc-75017577-token-scrubbing-and-foreign-initlua-emission)
  * [4.1. OSC 7501 Program Status and OSC 7577 Resume Hygiene](#41-osc-7501-program-status-and-osc-7577-resume-hygiene)
  * [4.2. Schema-Tested Foreign Init.lua Emission Without Lua in CI](#42-schema-tested-foreign-initlua-emission-without-lua-in-ci)
* [5. Cross-Surface Wire Parity and Wave 3 Conformance Gates](#5-cross-surface-wire-parity-and-wave-3-conformance-gates)
* [6. Primary Sources](#6-primary-sources)

</details>

---

## 1. Summary and Primary-Source Findings

This research specification resolves [S-1007](https://linear.app/s-a-c/issue/S-1007/define-wave-3-foreign-host-wire-contracts-for-slint-desktop-a2ui-v10) (Milestone `M5`) against primary Slint, `cargo-deny`, Google `A2UI v1.0`, and Superlogical Rex sources. It builds on [0502-axiom-core-rejection-gate-and-workspace-dag.md](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) (`A7`, `A8`), [0507-contract-metadata-discover-surface-and-error-catalog.md](../05-architecture/0507-contract-metadata-discover-surface-and-error-catalog.md), and [0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md](../05-architecture/0511-wave1-surface-contracts-cli-http-openapi-and-core-mcp.md).

Primary-source review locked four concrete engineering rules for Wave 3 leaf surface crates:

1. **Slint triple-licensing and headless testing:** `slint` declares `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. Scoped `[[licenses.exceptions]]` in root `deny.toml` keep copyleft and proprietary exceptions isolated from headless core crates, while `i-slint-backend-testing` runs pure-Rust GUI tests without X11 or Wayland.
2. **A2UI v1.0 explicit `null` key removal:** A2UI v1.0 renamed wire envelopes to `agent_to_renderer` and `renderer_to_agent` and added `@path` and `@call` bindings. It also mandated `"value": null` in `updateDataModel` as explicit key removal. Isolating `{is_some, value}` strictly inside `crates/surfaces/a2ui` prevents optional fields from removing bound keys while keeping PG 19 and Rust core models clean (`0314` §4.6).
3. **Rex OSC 7501/7577 MAC authentication and scrubbing:** OSC 7501 reports PTY program states, and OSC 7577 authenticates resume commands with a SHA-256 MAC over `OSC7577_TOKEN`. `crates/surfaces/rex` MUST capture `OSC7577_TOKEN` at startup and remove it from the process and every child environment immediately.
4. **Zero foreign toolchains in `A8` CI:** `crates/surfaces/a2ui` and `crates/surfaces/rex` live in `default-members` and test emitted JSON and `init.lua` frames in pure Rust. Headless `A8` CI needs zero Flutter, Swift, Kotlin, or Lua runtimes.

## 2. Slint Desktop Licensing, Cargo-Deny Isolation, and GUI CI Lane

### 2.1. Slint Triple-License SPDX Expression and Scoped Exceptions

The `slint` crate declares this SPDX license expression in `Cargo.toml` ([Slint Cargo.toml](https://github.com/slint-ui/slint/blob/master/Cargo.toml), [docs.rs/slint](https://docs.rs/slint/latest/slint/)):

```toml
license = "GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0"
```

| SPDX Identifier | Target Use | Cost | Key Constraint |
| --- | --- | --- | --- |
| `GPL-3.0-only` | Open-source desktop, mobile, web, and embedded apps | Free | Application redistribution MUST comply with GPLv3 terms. |
| `LicenseRef-Slint-Royalty-free-2.0` | Proprietary desktop, mobile, and web apps | Free | Requires visible Slint attribution (`AboutSlint` badge/widget). Excludes embedded systems. |
| `LicenseRef-Slint-Software-3.0` | Proprietary commercial and embedded apps | Paid | Permits closed-source distribution without attribution across all targets. |

Global `[licenses] allow` in root `deny.toml` MUST NOT include `GPL-3.0-only` or `LicenseRef-Slint-*`, because global allowance permits copyleft or proprietary dependencies inside headless kernel crates. Instead, root `deny.toml` MUST isolate Slint crates via `[[licenses.exceptions]]` ([cargo-deny licenses](https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html)):

```toml
[licenses]
allow = [
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Unicode-3.0",
    "Zlib",
]

[[licenses.exceptions]]
crate = "slint"
allow = ["GPL-3.0-only", "LicenseRef-Slint-Royalty-free-2.0"]

[[licenses.exceptions]]
crate = "slint-build"
allow = ["GPL-3.0-only", "LicenseRef-Slint-Royalty-free-2.0"]

[[licenses.exceptions]]
crate = "i-slint-core"
allow = ["GPL-3.0-only", "LicenseRef-Slint-Royalty-free-2.0"]
```

Any proprietary distribution selecting `LicenseRef-Slint-Royalty-free-2.0` MUST render the `AboutSlint` attribution view in `crates/surfaces/desktop-slint`, checked by a unit test in the GUI CI lane.

### 2.2. Headless A8 Partitioning and Display-Free Testing

Per [0502](../05-architecture/0502-axiom-core-rejection-gate-and-workspace-dag.md) §6.3, `crates/surfaces/desktop-slint` depends ONLY on `crates/foundation` (`A7`, zero PG drivers) and calls `crates/bin/gateway` over HTTP/SSE with OAuth 2.1 Bearer tokens and `(TLI, LSN)` causal headers (`0511`).

To keep `wayland`, `x11`, `libxkbcommon`, and `fontconfig` packages out of the minimal Rust + PG 19 `A8` container:

1. **Workspace partition:** Keep `crates/surfaces/desktop-slint` in root `Cargo.toml` `members`, excluded from `default-members`.
2. **Headless `A8` CI lane:** Run `cargo test` (default members only), `cargo metadata` `A7` DAG checks, and `cargo deny check --exclude pgaaf-surface-desktop-slint` ([cargo-deny check](https://embarkstudios.github.io/cargo-deny/cli/check.html)).
3. **Separate GUI CI lane:** Trigger on changes to `crates/core-axioms/**`, `crates/foundation/**`, `crates/surfaces/desktop-slint/**`, `Cargo.toml`, `Cargo.lock`, or `deny.toml`. Run `cargo deny check --workspace`, compile `desktop-slint` with `backend-winit`, `renderer-skia`, `renderer-software`, `wayland`, `x11`, and `fontconfig`, and run display-free integration tests using `i-slint-backend-testing` (`init_integration_test_with_mock_time()`) ([i-slint-backend-testing](https://docs.rs/i-slint-backend-testing/latest/i_slint_backend_testing/)).

```mermaid
---
title: Two-Lane Cargo Workspace and cargo-deny Isolation for Slint Desktop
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
flowchart TB
    LOCK["Single Cargo.lock + Root deny.toml"] --> H["Headless A8 CI (default-members)"]
    LOCK --> G["GUI CI Lane (members incl. desktop-slint)"]
    H --> H1["cargo test (Zero Wayland/X11/Fontconfig)"]
    H --> H2["cargo deny check --exclude pgaaf-surface-desktop-slint"]
    G --> G1["cargo deny check --workspace (Scoped Slint Exceptions)"]
    G --> G2["i-slint-backend-testing (Display-Free Mock-Time Tests)"]
    G2 --> GW["HTTP/SSE + OAuth 2.1 -> crates/bin/gateway (Zero PG Drivers)"]
```

Diagram summary: One workspace lockfile and `deny.toml` drive a headless `A8` lane excluding `desktop-slint` and a dedicated GUI lane running scoped Slint license checks and display-free `i-slint-backend-testing` tests.

## 3. Google A2UI V1.0 Wire Contract and Golden-Byte Falsifiers

### 3.1. A2UI V1.0 Envelopes and Null-Deletion Isolation

Google `A2UI v1.0` streams JSONL or SSE envelopes between an agent/gateway and any foreign renderer (Flutter, SwiftUI, Kotlin, Web) ([A2UI Spec](https://a2ui.org/), [google/A2UI](https://github.com/google/A2UI)).

Key v1.0 protocol rules that govern `crates/surfaces/a2ui`:

1. **Envelope direction names:** Top-level messages use `"version": "1.0"` with `agent_to_renderer` (`createSurface`, `updateComponents`, `updateDataModel`, `deleteSurface`, `callRendererFunction`) and `renderer_to_agent` (user actions and `callAgentFunction`).
2. **Flat adjacency list with `@` bindings:** `updateComponents` emits a flat `components` array linked by string IDs, using `@path` for reactive data-model bindings and `@call` for action dispatch.
3. **Required `value` and explicit `null` key removal:** In `A2UI v1.0`, `updateDataModel` requires the `value` property, and `"value": null` removes the key at `path`.

Because A2UI v1.0 treats `"value": null` as key deletion, `crates/surfaces/a2ui` isolates the `{is_some, value}` wrapper strictly at its leaf adapter boundary (`0314` §4.6). Core PG 19 tables remain `NOT NULL` and Rust types remain native `Option<T>`:

```json
{
  "version": "1.0",
  "agent_to_renderer": {
    "updateComponents": {
      "surfaceId": "ledgerdesk-work-item",
      "components": [
        { "id": "root", "component": "Column", "children": ["title", "assignBtn"] },
        { "id": "title", "component": "Text", "text": { "@path": "/workItem/title" } },
        { "id": "assignBtn", "component": "Button", "label": "Assign", "onClick": { "@call": "desk.assign_work_item" } }
      ]
    }
  }
}
```

```json
{
  "version": "1.0",
  "agent_to_renderer": {
    "updateDataModel": {
      "surfaceId": "ledgerdesk-work-item",
      "path": "/workItem",
      "value": {
        "title": "Audit A2UI wire schema",
        "optionalNote": { "is_some": false }
      }
    }
  }
}
```

Explicit key removal emits `"value": null` deliberately only during surface cleanup or explicit key eviction. Any `portable_client_regex` (`<= 256` RE2-safe code points) check lives strictly inside `crates/surfaces/a2ui` and never enters PG 19 catalog tables (`0308` §4).

### 3.2. Pure-Rust JSON Schema 2020-12 and Golden-Byte Checks

`crates/surfaces/a2ui` stays in `default-members` (`A8` headless CI) with zero Flutter, Swift, or Kotlin toolchains:

1. Vendor the official A2UI v1.0 JSON Schemas (`agent_to_renderer.json`, `renderer_to_agent.json`, `common_types.json`, `catalog.json`) under `crates/surfaces/a2ui/schemas/v1_0/`.
2. Check 100% of emitted `LedgerDesk` `agent_to_renderer` frames during `cargo test` using the pure-Rust `jsonschema` crate (Draft 2020-12).
3. Assert deterministic canonical JSON key ordering and `sha256` golden-byte snapshot parity for `createSurface`, `updateComponents`, `updateDataModel`, `deleteSurface`, and `renderer_to_agent` command translation.
4. Assert that every `renderer_to_agent` `@call` action rejects uncataloged `contract_id`s, requires an `Idempotency-Key`, and attaches `(TLI, LSN)` causal tokens (`0511`).

```mermaid
---
title: Pure-Rust A2UI v1.0 Wire Projection and Schema Falsification Flow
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
flowchart TB
    DISC["discover_surface('a2ui', 3, 'all') (v3.2)"] --> ADPT["crates/surfaces/a2ui (Pure Rust, foundation Only)"]
    ADPT --> OPT["Isolate Option<T> -> {is_some, value}"]
    OPT --> WIRE["agent_to_renderer JSONL / SSE (v1.0)"]
    WIRE --> CI["A8 CI: jsonschema Draft 2020-12 + Golden sha256"]
    WIRE --> HOST["Foreign Renderer (Flutter / SwiftUI / Kotlin / Web)"]
    HOST -- "renderer_to_agent (@call + Idempotency-Key)" --> ADPT
    ADPT --> GW["POST /v3/commands/{contract_id} (crates/bin/gateway)"]
```

Diagram summary: `crates/surfaces/a2ui` projects `discover_surface()` into v1.0 `agent_to_renderer` frames, isolates `{is_some, value}` locally, and checks all frames with pure-Rust JSON Schema 2020-12 and golden-byte tests.

## 4. Rex Terminal OSC 7501/7577, Token Scrubbing, and Foreign Init.lua Emission

### 4.1. OSC 7501 Program Status and OSC 7577 Resume Hygiene

Superlogical's **Rex** terminal emulator and multiplexer defines two PTY-native Operating System Command (OSC) protocols ([mitchellh.com](https://mitchellh.com/), [superlogical.com](https://superlogical.com/)):

1. **OSC 7501 (Program Status Protocol):**
   * Wire format: `ESC ] 7501 ; key=value:key=value ESC \` (terminated with ST `\x1b\\`).
   * Required `state` accepts `idle`, `working`, `blocked`, `done`, `error`, or `clear`. Optional keys include `kind` (`permission`, `question`, `auth`), `app`, Base64-encoded `msg`, numeric `progress`, and hierarchical `id`.
   * PGaAF mapping emitted by `crates/surfaces/rex` when stdout/stderr targets a PTY:

| PGaAF Runtime Event | OSC 7501 Sequence Payload |
| --- | --- |
| Gateway command or `WAIT FOR LSN` in flight | `state=working:app=pgaaf:msg=<base64(contract_id)>` |
| OAuth 2.1 PKCE or Device Code login prompt | `state=blocked:kind=auth:app=pgaaf:msg=<base64(login_hint)>` |
| Command or query succeeded | `state=done:app=pgaaf` |
| `runtime.error_catalog` failure | `state=error:app=pgaaf:msg=<base64(error_code)>` |
| Process exit cleanup | `state=clear:app=pgaaf` |

2. **OSC 7577 (Program Resume Protocol) and `OSC7577_TOKEN` Scrubbing:**
   * Rex injects a per-pane secret `OSC7577_TOKEN` into spawned processes so applications can report restart metadata (`cwd`, `argv`, lifecycle intent) authenticated with a **SHA-256 MAC** over the payload and `OSC7577_TOKEN`.
   * The MAC blocks untrusted terminal output (such as `cat` on log files or remote SSH output) from forging restart commands.
   * **Mandatory child-process hygiene (`0307` §4 #8):** On startup, `crates/surfaces/rex` MUST read `OSC7577_TOKEN` once into a zeroize-on-drop struct. It MUST immediately remove `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and `PGPASSWORD` from the process environment and call `Command::env_remove("OSC7577_TOKEN")` on every child process.

### 4.2. Schema-Tested Foreign Init.lua Emission Without Lua in CI

`crates/surfaces/rex` stays 100% pure Rust in `default-members` (`A7` and `A8` clean, zero `mlua`, zero C Lua library). `pgaaf rex emit-lua` renders deterministic foreign `init.lua` configuration data that hooks `terminal.program_status_changed` and invokes domain operations strictly through `pgaaf run <contract_id> --format json`:

```lua
-- @generated by crates/surfaces/rex — DO NOT EDIT.
local pgaaf = {
  schema_version = "3.2",
  policy_epoch = 1,
  contracts = {
    ["desk.create_work_item"] = { kind = "command", argv = { "pgaaf", "run", "desk.create_work_item", "--format", "json" } },
  },
}
return pgaaf
```

Headless `A8` CI checks emitted `init.lua` without installing a Lua interpreter:

1. **Deterministic golden-byte snapshots:** Assert exact `sha256` equality between `LedgerDesk` `emit-lua` output and checked-in golden fixtures.
2. **String-escape and injection fuzz tests:** Assert control characters, quotes, backslashes, newlines, NUL bytes, and `]]` long-bracket terminators cannot break out of emitted Lua string literals.
3. **Pure-Rust Lua syntax check:** Parse emitted `init.lua` in `crates/surfaces/rex` `dev-dependencies` using a pure-Rust Lua parser (`full_moon`, zero C FFI) so syntax errors fail Tier 1 CI immediately.

```mermaid
---
title: Rex PTY OSC 7501/7577 Hygiene and Emitted init.lua Architecture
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
flowchart TB
    REX["Rex Host (PTY + Lua init.lua)"] -- "Injects OSC7577_TOKEN" --> CLI["crates/bin/cli + crates/surfaces/rex"]
    CLI --> SCRUB["Read Once -> Zeroize Buffer -> env_remove(OSC7577_TOKEN, PGAAF_OAUTH_BEARER, PGPASSWORD)"]
    SCRUB -- "OSC 7501 Status + SHA-256 MAC OSC 7577" --> REX
    SCRUB -- "OAuth 2.1 Bearer HTTP" --> GW["crates/bin/gateway (Zero PG Drivers in CLI)"]
    CLI -- "pgaaf rex emit-lua" --> LUA["Deterministic init.lua (Tested via Golden sha256 + Pure-Rust AST)"]
    LUA --> REX
```

Diagram summary: `crates/surfaces/rex` captures and scrubs `OSC7577_TOKEN` at startup, emits OSC 7501 status and MAC-authenticated OSC 7577 resume frames, and generates deterministic `init.lua` verified without Lua in CI.

## 5. Cross-Surface Wire Parity and Wave 3 Conformance Gates

All three Wave 3 surfaces consume `runtime.discover_surface(p_surface, 3, 'all')` under additive minor version `3.2` (`min_schema_minor = 2`). Wave 1 `3.0` parsers ignore `3.2` optional presentation fields cleanly (`0507` §4.4), and zero Wave 3 vendor quirks leak into `crates/core-axioms`, `crates/strata`, or PG 19 core tables.

| Surface | CI Lane | Mechanical Falsifier |
| --- | --- | --- |
| **Slint Desktop** | Headless `A8` | `cargo test` (default members) and `cargo deny check --exclude pgaaf-surface-desktop-slint` pass with zero GUI system packages. |
| **Slint Desktop** | GUI CI Lane | `cargo deny check --workspace` passes with scoped Slint `[[licenses.exceptions]]`, `cargo metadata` checks zero PG drivers (`A7`), and `i-slint-backend-testing` runs mock-time tests cleanly. |
| **Google A2UI v1.0** | Headless `A8` | Pure-Rust `jsonschema` (Draft 2020-12) and golden-byte `sha256` tests pass on `LedgerDesk` `agent_to_renderer` and `renderer_to_agent` frames with zero raw `null` in optional domain fields. |
| **Rex Terminal** | Headless `A8` | Golden-byte `sha256` tests pass on OSC 7501, SHA-256 MAC OSC 7577, and `init.lua` (plus pure-Rust Lua AST check). Child-process test asserts `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and `PGPASSWORD` are absent from child `env`. |

## 6. Primary Sources

1. Slint Rust crate docs and `Cargo.toml` license expression: <https://docs.rs/slint/latest/slint/> and <https://github.com/slint-ui/slint/blob/master/Cargo.toml>
2. Slint Rust reference and `i-slint-backend-testing`: <https://docs.slint.dev/latest/docs/rust/slint/> and <https://docs.rs/i-slint-backend-testing/latest/i_slint_backend_testing/>
3. `cargo-deny` license exceptions, graph configuration, and CLI flags: <https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html>, <https://embarkstudios.github.io/cargo-deny/checks/cfg.html>, and <https://embarkstudios.github.io/cargo-deny/cli/check.html>
4. Google A2UI v1.0 specification and official JSON schemas: <https://a2ui.org/> and <https://github.com/google/A2UI>
5. Rex terminal emulator, OSC 7501 (Program Status Protocol), and OSC 7577 (Program Resume Protocol): <https://mitchellh.com/> and <https://superlogical.com/>
