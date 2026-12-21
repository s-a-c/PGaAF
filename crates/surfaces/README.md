# surfaces

## Overview
All eight driver-free Leaf Surface Crates for PGaAF v3 (`a2ui`, `cli`, `desktop-slint`, `http`, `mcp`, `rex`, `tui`, `web`). Every surface depends solely on `pgaaf-foundation` wire contracts with zero PostgreSQL driver dependencies (Axiom A7) and projects live operations, types, and errors from `runtime.discover_surface()` (`schema_version = "3.3"`).

## Subdirectories & Boundaries
- **a2ui**: [./a2ui/README.md](./a2ui/README.md) - Google A2UI v1.0 wire codec, null-safe `A2uiOptional`, RE2-safe `PortableClientRegex`, schema-scoped frame projections, and Axum `/v3/a2ui/stream` + `/v3/a2ui/action` router (`pgaaf-surface-a2ui`).
- **cli**: [./cli/README.md](./cli/README.md) - Dynamic `clap` CLI surface library, OAuth 2.1 `TokenStore` / PKCE S256, non-secret `CliConfig`, persistent `CausalTokenCache`, `TypeCatalog` argument coercion, and JSON/table rendering (`pgaaf-surface-cli`).
- **desktop-slint**: [./desktop-slint/README.md](./desktop-slint/README.md) - Native desktop GUI surface (`pgaaf-desktop` + `LedgerDeskWindow` Slint UI) with `DesktopClient` HTTP/SSE integration, schema switcher, and mandatory `AboutSlint` attribution (`pgaaf-surface-desktop-slint`).
- **http**: [./http/README.md](./http/README.md) - Live OpenAPI 3.1.0 projection, `RequestAuthenticator`, RFC 9457 `problem_response`, and Axum router for `/.well-known/oauth-protected-resource`, `/openapi.json`, and `/v3/*` HTTP/SSE endpoints (`pgaaf-surface-http`).
- **mcp**: [./mcp/README.md](./mcp/README.md) - MCP `2026-07-28` JSON-RPC 2.0 server surface with principal/epoch-bound sessions, 4,000-token budgeted core `tools/list`, progressive extended discovery, `pgaaf://` resources, and async MCP Tasks (`pgaaf-surface-mcp`).
- **rex**: [./rex/README.md](./rex/README.md) - Rex terminal integration implementing OSC 7501 status frames, SHA-256 MAC-authenticated OSC 7577 resume frames, deterministic Lua `init.lua` emission, and startup `RexSecretHygiene` (`pgaaf-surface-rex`).
- **tui**: [./tui/README.md](./tui/README.md) - Ratatui + Crossterm terminal UI with responsive wrapped layout, schema switcher, capability-gated command prompt, headless `run_smoke`, and interactive SSE event loop (`pgaaf-surface-tui`).
- **web**: [./web/README.md](./web/README.md) - Server-driven hypermedia Axum + Maud web surface mounted under `/web/*` with Bearer/cookie auth, same-origin CSRF checks, `Atelier` TOML preview, and 50 ms coalesced SSE fragment streaming (`pgaaf-surface-web`).
