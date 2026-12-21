# http

## Overview
The `pgaaf-surface-http` workspace crate implements the HTTP/REST and Server-Sent Events (SSE) surface for PGaAF, projecting `DiscoveryEnvelope` contracts into an OpenAPI 3.1.0 document and serving `/v3/*`, `/openapi.json`, and `/.well-known/oauth-protected-resource` via Axum.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - OpenAPI 3.1.0 schema projector (`openapi.rs`), Axum HTTP/SSE router and `RequestAuthenticator` (`router.rs`), and RFC 9457 `problem_response` mapping.
