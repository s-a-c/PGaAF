# `pgaaf-bin-gateway` (`crates/bin/gateway`)

## Overview
Crate root for `pgaaf-bin-gateway`, the multi-surface Gateway and Event Outbox worker Composition Binary uniting `pgaaf-strata`, `pgaaf-forma`, `pgaaf-decision-{ledgerdesk,atelier,b3zl}`, and `pgaaf-surface-{http,mcp,web,a2ui,rex}` [`Cargo.toml`].

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Gateway server (`lib.rs`), binary CLI (`main.rs`), Ed25519 JWKS authenticator (`auth.rs`), PostgreSQL 19 `SurfaceBackend` (`backend.rs`, `backend_sse.rs`), and `DomainRegistry` (`registry.rs`, `registry/`).
