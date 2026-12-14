# crates

## Overview
Rust Cargo workspace crates (edition 2024, 17 members, 16 headless `default-members` excluding `surfaces/desktop-slint` under Axiom A8). Per `docs/05-architecture/0515-alignment-and-reconciliation-decisions.md` (`q1=B`), this blueprint links only to deep-module contracts; shallow placeholder directories (`bin/`, `forma/`, `foundation/`, `surfaces/`) are excluded via `.egmignore`.

## Subdirectories & Boundaries
- **conformance**: [./conformance/README.md](./conformance/README.md) - Zero-runtime-dependency conformance library (`pgaaf-conformance`) exporting primary/standby PostgreSQL DSN and role-password environment lookup helpers.
- **core-axioms**: [./core-axioms/README.md](./core-axioms/README.md) - Core identity newtypes (`TenantId`, `PrincipalId`, `IdempotencyKey`), validated `PgLsn` parsing and `CausalToken` read-routing, and the `PureDecide` contract (`pgaaf-core-axioms`).
- **decisions**: [./decisions/README.md](./decisions/README.md) - Pure domain decision crates implementing `PureDecide` under Axiom A4 purity lints (`pgaaf-decision-ledgerdesk`).
- **strata**: [./strata/README.md](./strata/README.md) - `deadpool-postgres` clean pool-recycling/manager configuration and safe `WAIT FOR LSN` / `application_name` formatting helpers (`pgaaf-strata`).
