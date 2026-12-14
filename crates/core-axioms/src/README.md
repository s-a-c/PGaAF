# pgaaf-core-axioms (`crates/core-axioms/src`)

## Overview
Core domain primitives, PostgreSQL Log Sequence Number (`PgLsn`) parsing and causal read-routing types, and the pure decision contract (`PureDecide`) for the `pgaaf-core-axioms` crate (`crates/core-axioms/Cargo.toml`).

## Interface
- `[lib.rs:TenantId]` — `pub struct TenantId(pub uuid::Uuid)` (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Hash`, `Serialize`, `Deserialize`) (`[Cargo.toml:uuid]`, `[Cargo.toml:serde]`)
- `[lib.rs:PrincipalId]` — `pub struct PrincipalId(pub String)` (`Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`, `Serialize`, `Deserialize`)
- `[lib.rs:IdempotencyKey]` — `pub struct IdempotencyKey(pub String)` (`Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`, `Serialize`, `Deserialize`)
- `[lib.rs:LsnError]` — `pub enum LsnError { InvalidFormat, InvalidHex }` (`Debug`, `Clone`, `PartialEq`, `Eq`, `fmt::Display`, `std::error::Error`)
- `[lib.rs:PgLsn]` — `pub struct PgLsn` (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash`, `Serialize`, `Deserialize`, `fmt::Display`)
- `[lib.rs:PgLsn::parse]` — `pub fn parse(raw: &str) -> Result<Self, LsnError>`
- `[lib.rs:PgLsn::as_pg_literal]` — `pub fn as_pg_literal(&self) -> String`
- `[lib.rs:ReadRoute]` — `pub enum ReadRoute { StandbyWaitForLsn, PrimaryFailoverFallback }` (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`)
- `[lib.rs:CausalToken]` — `pub struct CausalToken { pub timeline_id: u32, pub lsn: PgLsn }` (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`)
- `[lib.rs:CausalToken::route_standby_or_primary]` — `pub fn route_standby_or_primary(&self, server_tli: u32) -> ReadRoute`
- `[lib.rs:DecisionContext]` — `pub struct DecisionContext { pub tenant_id: TenantId, pub principal_id: PrincipalId, pub idempotency_key: IdempotencyKey, pub policy_epoch: i64 }` (`Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`)
- `[lib.rs:PreconditionProof]` — `pub struct PreconditionProof { pub entity: String, pub key: String, pub expected_version: i64 }` (`Debug`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Serialize`, `Deserialize`)
- `[lib.rs:OutboxIntent]` — `pub struct OutboxIntent { pub topic: String, pub payload: serde_json::Value }` (`Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`) (`[Cargo.toml:serde_json]`)
- `[lib.rs:DecisionOutput]` — `pub struct DecisionOutput { pub command_name: String, pub canonical_payload: serde_json::Value, pub proofs: Vec<PreconditionProof>, pub outbox_intents: Vec<OutboxIntent> }` (`Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`)
- `[lib.rs:PureDecide]` — `pub trait PureDecide<Input, Err>` with `fn decide(ctx: &DecisionContext, input: &Input) -> Result<DecisionOutput, Err>`

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` — Forbids all `unsafe` Rust code at compile time across the crate.
- `[Cargo.toml:uuid]` — Enables `serde` only (no `v4` or ambient RNG/clock features) so pure decision crates remain deterministic under Axiom A4.
- `[lib.rs:PgLsn]` — Encapsulates `upper: u32` and `lower: u32` as private fields and implements total ordering (`Ord`) by `(upper, lower)`.
- `[lib.rs:PgLsn::parse]` — Validates raw input as exactly two `/`-separated components, each non-empty and at most 8 characters (`LsnError::InvalidFormat`), consisting solely of ASCII hex digits parseable as `u32` (`LsnError::InvalidHex`), rejecting non-hex characters and SQL metacharacters.
- `[lib.rs:PgLsn::as_pg_literal]` — Always emits canonical uppercase hex formatted as `{:X}/{:X}` (matching `fmt::Display` for `PgLsn`).
- `[lib.rs:CausalToken::route_standby_or_primary]` — Returns `ReadRoute::StandbyWaitForLsn` if and only if `self.timeline_id == server_tli`; otherwise fences back to `ReadRoute::PrimaryFailoverFallback`.

## Side Effects
- None

## Verification
- Run: `cargo test -p pgaaf-core-axioms`
