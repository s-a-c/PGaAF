# Desktop Slint UI (`crates/surfaces/desktop-slint/ui`)

## Overview
Declarative Slint UI definition (`app.slint`) for the `pgaaf-surface-desktop-slint` desktop application. Defines the `LedgerDeskWindow` root window and its view-model structs for rendering the `desk` work-item list, generic discovered-schema tables, schema switcher, capability-gated command bar, revocation banner, and mandatory Slint attribution.

## Interface
- `WorkItemView` (`export struct` in `app.slint`): `id: string`, `title: string`, `status: string`, `priority: int`, `assignee: string`, `ledger-seq: int`.
- `GenericRowView` (`export struct` in `app.slint`): `cells: [string]`.
- `ConflictDialogState` (`export struct` in `app.slint`): `visible: bool`, `entity_key: string`, `expected_seq: int`, `actual_seq: int`, `server_head_summary: string`, `can_reapply: bool`, `detail: string`.
- `LedgerDeskWindow` (`export component` inheriting `Window` in `app.slint`):
  - Properties (`in-out`): `schema-version`, `policy-epoch`, `causal-token`, `status-message`, `revoked`, `revoked-banner-text`, `work-items`, `draft-title`, `draft-priority`, `discovered-schemas`, `active-schema`, `generic-headers`, `generic-rows`, `discovered-commands`, `selected-command`, `command-payload-json`, `show-command-bar`, `conflict-dialog`.
  - Callbacks: `create-item(string, int)`, `refresh-requested()`, `select-schema(string)`, `toggle-command-bar()`, `run-generic-command(string, string)`, `reload-after-conflict()`, `reapply-conflict()`, `dismiss-conflict()`.

## Invariants
- Always renders the `AboutSlint` attribution widget inside `LedgerDeskWindow` (`LicenseRef-Slint-Royalty-free-2.0` requirement).
- When `revoked` is `true`, displays the accessible revocation banner (`accessible-label: "Session Revoked Banner"`) and disables all mutating/navigation controls (schema switcher, quick-create, refresh, command toggle, command bar inputs/invoke).
- Schema switcher bar renders only when `discovered-schemas.length > 1`.
- Desk quick-create inputs and structured `WorkItemView` list render only when `active-schema == "desk"`. Non-`desk` schemas render the generic header/row table (`generic-headers`, `generic-rows`).
- The collapsible command bar and its toggle button are capability-gated on `discovered-commands.length > 0` (and `show-command-bar` for the expanded bar).
- `schema-version` defaults to `"3.3"`.

## Side Effects
- Compiled at build time into Rust bindings by `../build.rs` via `slint-build`. No runtime side effects occur outside Slint rendering and callback dispatch.

## Verification
- Run: `cargo test -p pgaaf-surface-desktop-slint`
