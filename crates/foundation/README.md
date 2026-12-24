# foundation (`crates/foundation`)

## Overview
Shared surface contract library crate (`pgaaf-foundation`) defining `SurfaceBackend`, `BearerTokenVerifier`, `DiscoveryEnvelope`, `TypeCatalog`, RFC 9457 `ProblemDetails`, `ConflictContext`, monotonic causal token helpers, `SseBackfillCursor`, coalesced SSE streaming, and the optional `http-client` gateway client (`GatewayHttpClient`).

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Surface traits, discovery/type-catalog helpers, `ConflictContext`, `advance_causal_token` (`lib.rs`), SSE backfill and coalesced streaming (`sse.rs`), and SSE parser plus optional `GatewayHttpClient` (`gateway_client.rs`).
