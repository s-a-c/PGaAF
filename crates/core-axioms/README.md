# core-axioms (`crates/core-axioms`)

## Overview
Rust library crate (`pgaaf-core-axioms`) defining driver-free core identity newtypes, validated PostgreSQL Log Sequence Number (`PgLsn`) and causal read-routing types, the pure decision trait (`PureDecide`), PG 19 domain/enum/range/digest types, and gateway JSONB ingress validation.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - Core domain primitives (`TenantId`, `PrincipalId`, `IdempotencyKey`), `PgLsn` / `CausalToken` read-routing, `PureDecide` contract, `Sha256Digest` / `PgTstzRange` / `CommandReceiptV1`, `PgEnumLabel` / `PgDomainValue` traits, and `validate_jsonb_payload`.
