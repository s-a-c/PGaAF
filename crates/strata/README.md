# strata (`crates/strata`)

## Overview
PostgreSQL 19 driver, pooling, TLS/mTLS, causal read-routing, `LISTEN/NOTIFY` coordination, outbox dispatch, and binary wire-codec crate (`pgaaf-strata`) built on `pgaaf-core-axioms`, `tokio-postgres`, `deadpool-postgres`, and `rustls`.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Clean pool builders, `rustls` TLS/mTLS connectors, `SchemaTypeEpochHandle` / `EpochAwareManager` / `CausalReadRouter`, `PolicyEpochCoordinator`, `OutboxFifoWorker`, and `PgWire` / `PgEnumWire` / `PgDomainWire` binary codecs.
