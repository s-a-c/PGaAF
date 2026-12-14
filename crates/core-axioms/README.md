# core-axioms (`crates/core-axioms`)

## Overview
Rust library crate (`pgaaf-core-axioms`) defining core identity newtypes, validated PostgreSQL Log Sequence Number (`PgLsn`) and causal read-routing types, and the pure decision trait (`PureDecide`).

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Core domain primitives (`TenantId`, `PrincipalId`, `IdempotencyKey`), `PgLsn` / `CausalToken` read-routing, and the `PureDecide` contract.
