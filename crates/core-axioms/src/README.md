# pgaaf-core-axioms (`crates/core-axioms/src`)

## Overview
Core domain primitives (`TenantId`, `AppInstanceId`, `PrincipalId`, `IdempotencyKey`, `AggregateKey`, `IntentType`, `OutboxOrdering`), validated PostgreSQL Log Sequence Number (`PgLsn`) and causal read-routing types, and the `0504` §6.1 associated-type `PureDecide` contract.

## Interface
- `[lib.rs:Uuid]` — Re-exported `uuid::Uuid` (`serde`-only; zero `v4`/`v7` RNG or clock features).
- `[lib.rs:TenantId]` / `[lib.rs:AppInstanceId]` / `[lib.rs:PrincipalId]` — Typed `Uuid` wrappers (`Copy`, `Ord`, `Hash`, `Serialize`, `Deserialize`).
- `[lib.rs:IdempotencyKey]` / `[lib.rs:AggregateKey]` / `[lib.rs:IntentType]` — Typed `String` wrappers.
- `[lib.rs:OutboxOrdering]` — `StrictFifo | Relaxed` (`#[serde(rename_all = "snake_case")]`).
- `[lib.rs:PgLsn]` / `[lib.rs:CausalToken]` / `[lib.rs:ReadRoute]` — Strict hex LSN parser/formatter and timeline-fenced causal read routing.
- `[lib.rs:DecisionContext]` — Deterministic `(tenant_id, app_instance_id, principal_id, idempotency_key, request_sha256, logical_clock_ms, policy_epoch)`.
- `[lib.rs:PreconditionProof]` — `(aggregate_key, expected_ledger_seq)` ordered canonically.
- `[lib.rs:OutboxIntent]` — `(aggregate_key, intent_type, ordering, payload_json)`.
- `[lib.rs:DecisionOutput<F>]` — `DecisionOutput::new(facts, intents, proofs)` canonically sorts `proofs` by `aggregate_key`.
- `[lib.rs:PureDecide]` — Associated-type trait (`type Slice; type Command; type Fact; type Error; fn decide(&Self::Slice, Self::Command, &DecisionContext) -> Result<DecisionOutput<Self::Fact>, Self::Error>`).

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` — Forbids all `unsafe` Rust code at compile time.
- `[Cargo.toml:uuid]` — Enables `serde` only so pure decision crates remain deterministic under Axiom A4.

## Verification
- Run: `cargo test -p pgaaf-conformance --test static_dag_and_purity`
