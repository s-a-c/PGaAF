# surfaces

## Overview
All eight driver-free Leaf Surface Crates for PGaAF v3 (`a2ui`, `cli`, `desktop-slint`, `http`, `mcp`, `rex`, `tui`, `web`). Every surface depends solely on `pgaaf-foundation` wire contracts with zero PostgreSQL driver dependencies (Axiom A7) and projects live operations, types, and errors from `runtime.discover_surface()` (`schema_version = "3.3"`).

## Subdirectories & Boundaries
- **a2ui**: [./a2ui/README.md](./a2ui/README.md) - Google A2UI v1.0 codec, `A2uiOptional`, `PortableClientRegex`, and `/v3/a2ui/*` router with `Last-Event-ID` backfill (`pgaaf-surface-a2ui`).
- **cli**: [./cli/README.md](./cli/README.md) - Dynamic `clap` CLI, OAuth 2.1 `TokenStore` / PKCE S256, `CliConfig`, `CausalTokenCache`, and `TypeCatalog` coercion (`pgaaf-surface-cli`).
- **desktop-slint**: [./desktop-slint/README.md](./desktop-slint/README.md) - Slint desktop GUI (`pgaaf-desktop`), `DesktopClient` SSE backfill, `PendingConflict` dialog, and `AboutSlint` (`pgaaf-surface-desktop-slint`).
- **http**: [./http/README.md](./http/README.md) - OpenAPI 3.1.0 projection, `RequestAuthenticator`, RFC 9457 `problem_response`, and `/v3/*` HTTP/SSE backfill router (`pgaaf-surface-http`).
- **mcp**: [./mcp/README.md](./mcp/README.md) - MCP `2026-07-28` JSON-RPC 2.0 server, 4,000-token core budget, `pgaaf://` resources, and async MCP Tasks (`pgaaf-surface-mcp`).
- **rex**: [./rex/README.md](./rex/README.md) - Rex OSC 7501/7577 framing, `live_pane` `init.lua` generation, and `RexSecretHygiene` (`pgaaf-surface-rex`).
- **tui**: [./tui/README.md](./tui/README.md) - Ratatui TUI with schema switcher, command prompt, `ConflictModalState`, `Last-Event-ID` reconnects, and `run_smoke` (`pgaaf-surface-tui`).
- **web**: [./web/README.md](./web/README.md) - Axum + Maud hypermedia surface under `/web/*` with CSRF checks, conflict dialog, Atelier preview, and coalesced SSE backfill (`pgaaf-surface-web`).
