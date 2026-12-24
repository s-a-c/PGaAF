# strata (`crates/strata`)

## Overview
PostgreSQL 19 driver, pod-wide pooling, TLS/mTLS, causal read-routing, `LISTEN/NOTIFY` coordination, outbox dispatch, crypto-shredding, write-rate limiting, telemetry, and binary wire-codec crate (`pgaaf-strata`).

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - `CausalReadRouter` (`lib.rs`), `BoundedManager` / `MultiStandbyRing` (`pool.rs`), `SchemaTypeEpochHandle` / `EpochAwareManager` (`epoch.rs`), `PolicyEpochCoordinator` / `OutboxFifoWorker` (`outbox.rs`), `rustls` TLS/mTLS (`tls.rs`), `KekRing` / `TenantDek` (`crypto.rs`), `TenantWriteRateLimiter` (`quota.rs`), `TelemetrySink` / optional `OtlpTracer` (`telemetry.rs`), and `PgWire` / `PgEnumWire` / `PgDomainWire` (`wire.rs`).
