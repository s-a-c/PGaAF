# foundation (`crates/foundation`)

## Overview
Shared surface contract library crate (`pgaaf-foundation`) defining the `SurfaceBackend` and `BearerTokenVerifier` traits, `DiscoveryEnvelope` / `TypeCatalog` schema and coercion helpers, RFC 9457 `ProblemDetails` / SQLSTATE resolution, causal token header codecs, coalesced SSE/revocation streaming, and the optional `http-client` gateway client (`GatewayHttpClient`).

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Core surface traits, discovery/type-catalog helpers, coalesced event streaming (`lib.rs`), and SSE parser / optional `GatewayHttpClient` (`gateway_client.rs`).
