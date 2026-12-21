# pgaaf-core-axioms (`crates/core-axioms/src`)

## Overview
Pure, driver-free domain primitives shared across PGaAF crates: identity newtypes (`TenantId`, `AppInstanceId`, `PrincipalId`, `IdempotencyKey`, `AggregateKey`, `IntentType`), validated PostgreSQL Log Sequence Number (`PgLsn`) and timeline-fenced causal read-routing (`CausalToken`, `ReadRoute`), the `0504` §6.1 associated-type `PureDecide` contract, PG 19 domain/enum/range/digest value types (`Sha256Digest`, `PgTstzRange`, `CommandReceiptV1`, `PgEnumLabel`, `PgDomainValue`), and gateway JSONB ingress validation (`validate_jsonb_payload`).

## Interface
- `Uuid` / `OffsetDateTime` — Re-exported `uuid::Uuid` (`serde`-only) and `time::OffsetDateTime` (`formatting`, `parsing`, `serde`, no local-clock features).
- `MAX_JSONB_COMPACT_BYTES` (`49_152`) / `MAX_JSONB_DEPTH` (`8`) — Gateway JSONB payload limits matching PG `runtime.no_null_jsonb_object` with 25% headroom below 64 KiB.
- `TenantId` / `AppInstanceId` / `PrincipalId` — Typed `Uuid` wrappers (`Copy`, `Ord`, `Hash`, `Serialize`, `Deserialize`).
- `IdempotencyKey` / `AggregateKey` / `IntentType` — Typed `String` wrappers (`AggregateKey` and `IntentType` implement `Display`).
- `OutboxOrdering` — `StrictFifo | Relaxed` (`#[serde(rename_all = "snake_case")]`).
- `PgLsn` / `LsnError` — Strict 32-bit hex `upper/lower` PostgreSQL LSN parser (`PgLsn::parse`) and SQL literal formatter (`as_pg_literal`, `Display`).
- `CausalToken` / `ReadRoute` — `(timeline_id, lsn)` with `route_standby_or_primary(server_tli) -> ReadRoute` (`StandbyWaitForLsn | PrimaryFailoverFallback`).
- `DecisionContext` — Deterministic `(tenant_id, app_instance_id, principal_id, idempotency_key, request_sha256, logical_clock_ms, policy_epoch)`.
- `PreconditionProof` — `(aggregate_key, expected_ledger_seq)` ordered canonically (`Ord`).
- `OutboxIntent` — `(aggregate_key, intent_type, ordering, payload_json)`.
- `DecisionOutput<F>` — `DecisionOutput::new(facts, intents, proofs)` canonically sorts `proofs` by `aggregate_key`.
- `PureDecide` — Associated-type trait (`type Slice; type Command; type Fact; type Error; fn decide(&Self::Slice, Self::Command, &DecisionContext) -> Result<DecisionOutput<Self::Fact>, Self::Error>`).
- `DomainValidationError` — Typed validation error enum (`EmptyValue`, `LengthOutOfBounds`, `PatternMismatch`, `IntOutOfRange`, `InvalidRangeBounds`, `InvalidDigestHex`, `NonObjectJson`, `NullJsonValue`, `JsonSizeExceeded`, `JsonDepthExceeded`, `UnknownEnumLabel`).
- `Sha256Digest` — 32-byte SHA-256 digest (`from_bytes`, `as_bytes`, `from_hex`, `to_hex`, `FromStr`, `Display`, serde as 64 lowercase ASCII hex chars).
- `PgTstzRange` — Finite, non-empty, microsecond-truncated UTC half-open `[start, end)` range (`new`, `start`, `end`, `from_pg_micros`, `to_pg_micros`, `parse_rfc3339_bounds`, `parse_pg_literal`, serde as `{start, end}` object or PG literal string).
- `CommandReceiptV1` — Immutable contract-seam composite `(public_id, ledger_seq, replayed, detail)` matching `runtime.command_receipt_v1` / `runtime.strict_command_receipt_v1`.
- `PgEnumLabel` / `PgDomainValue` — Driver-free traits implemented by Forma-generated PostgreSQL enum ADTs and domain newtypes.
- `validate_jsonb_payload(&Value) -> Result<(), DomainValidationError>` — Validates root object, zero nested `null`, depth `<= 8`, and compact UTF-8 size `<= 49_152` bytes.

## Invariants
- `#![forbid(unsafe_code)]` forbids all `unsafe` Rust code at compile time.
- Zero RNG, wall-clock, network, or database driver dependencies (`uuid` enables `serde` only; `time` uses `default-features = false`), preserving Axiom A4 determinism for pure decision crates.
- `DecisionOutput::new` always canonically sorts `proofs` by `aggregate_key` so multi-aggregate `FOR UPDATE` locking cannot deadlock (`0504` §4.2).
- `PgLsn::parse` rejects non-hex characters, empty segments, and segments longer than 8 hex digits before formatting into `WAIT FOR LSN`.
- `PgTstzRange::new` truncates bounds to UTC microseconds and enforces strict `start < end` after truncation; `from_pg_micros` / `to_pg_micros` convert relative to PostgreSQL epoch `2000-01-01T00:00:00Z`.
- `validate_jsonb_payload` enforces root object, zero `Value::Null` at any depth, 0-indexed depth `<= MAX_JSONB_DEPTH` (8), and compact UTF-8 byte length `<= MAX_JSONB_COMPACT_BYTES` (49,152).

## Side Effects
- None. All functions and types are pure in-memory computations with no I/O, network, filesystem, clock, or global state mutations.

## Verification
- Run: `cargo test -p pgaaf-core-axioms`
