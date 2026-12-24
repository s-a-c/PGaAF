# crates

## Overview
Single Rust Cargo workspace (edition 2024, 19 members: 18 headless `default-members` plus `surfaces/desktop-slint` isolated under Axiom A8). It organizes pure axioms, the `Forma` compiler, shared surface contracts, the `Strata` PostgreSQL 19 driver layer, three pure domain decision crates, eight driver-free Leaf Surface Crates, three composition binaries, and the live PG 19 conformance harness.

## Subdirectories & Boundaries
- **bin**: [./bin/README.md](./bin/README.md) - Composition binaries for the user CLI (`pgaaf-bin-cli` with OAuth 2.1, MCP stdio proxy, and `RexLivePane`), PostgreSQL 19 DBA ops (`pgaaf-bin-dba-ops` covering migrations, `inspect`, `partition`, `repack`, `pitr`, and `tenant` commands), and multi-surface API gateway plus FIFO outbox worker (`pgaaf-bin-gateway`).
- **conformance**: [./conformance/README.md](./conformance/README.md) - Axiom conformance and falsification harness library plus 18 integration test suites (`MockIdp`, `MultiAppEnv`, DSN helpers) (`pgaaf-conformance`).
- **core-axioms**: [./core-axioms/README.md](./core-axioms/README.md) - Pure, driver-free identity newtypes, validated `PgLsn`, timeline-fenced `CausalToken` read routing, `PureDecide`, PG 19 value types, and JSONB validation (`pgaaf-core-axioms`).
- **decisions**: [./decisions/README.md](./decisions/README.md) - Pure domain decision crates (`atelier`, `b3zl`, `ledgerdesk`) implementing `PureDecide` under Axiom A4 static I/O bans (`clippy.toml`).
- **forma**: [./forma/README.md](./forma/README.md) - Pure-Rust `Forma` compiler library and CLI (`forma`) for `FormaIR` validation, 3VL SQL linting, AST projection, compatibility diffs, expand/contract upgrades, dual PG 19 SQL and Rust codegen, and drift checks (`pgaaf-forma`).
- **foundation**: [./foundation/README.md](./foundation/README.md) - Driver-free shared surface wire contracts, RFC 9457 error resolution, `ConflictContext`, `DiscoveryEnvelope` plus `TypeCatalog`, `SurfaceBackend`/`BearerTokenVerifier`, `SseBackfillCursor`, coalesced SSE streams, and optional `GatewayHttpClient` (`pgaaf-foundation`).
- **strata**: [./strata/README.md](./strata/README.md) - Sole runtime PostgreSQL 19 driver layer owning `BoundedManager` pools, `MultiStandbyRing`, `rustls` TLS/mTLS, `SchemaTypeEpoch` invalidation, `CausalReadRouter`, `PolicyEpochCoordinator`, `OutboxFifoWorker`, `KekRing`/`TenantDek`, `TenantWriteRateLimiter`, `TelemetrySink`/`OtlpTracer`, and `PgWire` codecs (`pgaaf-strata`).
- **surfaces**: [./surfaces/README.md](./surfaces/README.md) - Eight driver-free Leaf Surface Crates (`a2ui`, `cli`, `desktop-slint`, `http`, `mcp`, `rex`, `tui`, `web`) with `Last-Event-ID` backfill and P0009 conflict UX depending solely on `pgaaf-foundation`.
