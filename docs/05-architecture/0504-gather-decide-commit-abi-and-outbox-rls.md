---
type: spec
title: Gather-Decide-Commit ABI, Outbox RLS, and Optimistic Concurrency
description: Ratified Rust and PostgreSQL 19 ABIs for Gather-Decide-Commit, optimistic concurrency, command idempotency, cross-tenant outbox RLS, and session GUC binding.
tags: [architecture, rust, postgresql, pg19, outbox, rls, concurrency, idempotency, spec]
timestamp: 2026-12-14
provenance: mixed
status: ratified
related: [docs/0501, docs/0502, docs/0598, docs/0307, docs/0316, docs/0319]
---

# Gather-Decide-Commit ABI, Outbox RLS, and Optimistic Concurrency

<details>
  <summary style="font-size: 1.25em; font-weight: bold; margin: 0.83em 0; cursor: pointer;">
    Expand for Table of Contents
  </summary>

- [1. Summary](#1-summary)
- [2. Terms](#2-terms)
- [3. Why](#3-why)
- [4. Locked Decisions](#4-locked-decisions)
  - [4.1. Rust Gather-Decide-Commit ABI and PreconditionProof Coupling (q1)](#41-rust-gather-decide-commit-abi-and-preconditionproof-coupling-q1)
  - [4.2. Optimistic Concurrency Token, Isolation Level, and Retry Budget (q2)](#42-optimistic-concurrency-token-isolation-level-and-retry-budget-q2)
  - [4.3. Cross-Tenant pgaaf_outbox_worker FORCE RLS Boundary (q3)](#43-cross-tenant-pgaaf_outbox_worker-force-rls-boundary-q3)
  - [4.4. Command Idempotency via PG 19 ON CONFLICT DO SELECT (q4)](#44-command-idempotency-via-pg-19-on-conflict-do-select-q4)
  - [4.5. Outbox Lease Recovery, Per-Aggregate FIFO, and Dead-Letter Queue (q5)](#45-outbox-lease-recovery-per-aggregate-fifo-and-dead-letter-queue-q5)
  - [4.6. Session Context GUC Tamper-Resistance (q6)](#46-session-context-guc-tamper-resistance-q6)
- [5. Routine Choices](#5-routine-choices)
- [6. Normative Rust and PostgreSQL 19 Reference](#6-normative-rust-and-postgresql-19-reference)
  - [6.1. Rust Gather-Decide-Commit ABI](#61-rust-gather-decide-commit-abi)
  - [6.2. Commit Precondition Check and Command Idempotency DDL](#62-commit-precondition-check-and-command-idempotency-ddl)
  - [6.3. Zero-NULL Outbox DDL, FORCE RLS, and Worker Routines](#63-zero-null-outbox-ddl-force-rls-and-worker-routines)
  - [6.4. Dual-Path is_trusted_pooled_session() Contract](#64-dual-path-is_trusted_pooled_session-contract)
- [7. Verified Facts](#7-verified-facts)
- [8. Risks](#8-risks)
- [9. Deferred](#9-deferred)
- [10. Open Threads](#10-open-threads)

</details>

---

## 1. Summary

This specification ratifies the Rust and PostgreSQL 19 ABIs for `Gather-Decide-Commit`, optimistic concurrency, command idempotency, cross-tenant `runtime.outbox` delivery under `FORCE ROW LEVEL SECURITY`, and session GUC tamper-resistance (`S-1000`). All six interactive interview decisions (`q1`–`q6`) selected Option A, building directly on [0502-axiom-core-rejection-gate-and-workspace-dag.md](0502-axiom-core-rejection-gate-and-workspace-dag.md) (`A2`, `A3`, `A4`, and `A7`) and [0319-gateway-semaphore-listen-and-causal-routing.md](../03-research/0319-gateway-semaphore-listen-and-causal-routing.md). This specification resolves Stage 2b Blocker `B4` (runtime ABI and outbox RLS) from [0316-stage2-egm-goldfish-synthesis.md](../03-research/0316-stage2-egm-goldfish-synthesis.md) and unblocks `S-1003` and `S-1004`.

## 2. Terms

Canonical domain definitions also reside in [GLOSSARY.md](../../GLOSSARY.md):

- **Command Idempotency Receipt:** The stored commit outcome keyed by `(tenant_id, aggregate_key, idempotency_key)` and `request_sha256`, returned via PG 19 `ON CONFLICT DO SELECT`. Avoid: `dedup cache`, `retry token`.
- **DecisionSlice:** The minimal, typed read-only snapshot gathered from PostgreSQL 19 that a pure Rust `Decide` function inspects to evaluate a `Command`. Avoid: `full aggregate dump`, `ORM entity`.
- **Outbox Lease:** A time-bounded ownership token granted to `pgaaf_outbox_worker` via `FOR UPDATE SKIP LOCKED` that expires automatically if the worker crashes. Avoid: `permanent row lock`, `advisory lock`.
- **OutboxIntent:** A pure post-commit side-effect descriptor returned by `Decide` and persisted atomically to `runtime.outbox` inside the same PG 19 `Commit` transaction. Avoid: `background job`, `inline HTTP call`.
- **PreconditionProof:** The typed optimistic concurrency token pairing an aggregate key with its expected `ledger_seq` checked atomically inside `Commit`. Avoid: `client version guess`, `optimistic lock hint`.

## 3. Why

Without a locked `Gather-Decide-Commit` ABI, `crates/decisions/*` and PG 19 commit routines can drift. Concurrent mutations also lack a standard conflict SQLSTATE or retry bound, and `pgaaf_outbox_worker` cannot claim cross-tenant rows without weakening `A2` `FORCE ROW LEVEL SECURITY`. Locking `q1`–`q6` gives `S-1003` (falsification CI) and `S-1004` (`Forma` codegen) one unambiguous runtime contract.

## 4. Locked Decisions

### 4.1. Rust Gather-Decide-Commit ABI and PreconditionProof Coupling (q1)

**Decision:** **Option A — Use `Forma`-projected typed structs in `crates/core-axioms` and `crates/decisions/*` with `fn decide(slice: &DecisionSlice, cmd: Command, ctx: &DecisionContext) -> Result<DecisionOutput, DomainError>`. `DecisionOutput` returns `(facts, intents, proof)`. `DecisionContext` injects deterministic `(principal_id, tenant_id, idempotency_key, logical_clock)`, and `PreconditionProof` carries `(aggregate_key, expected_ledger_seq)` checked atomically by the PG 19 `SECURITY DEFINER` commit routine.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Typed `Forma`-projected structs + deterministic `DecisionContext`** | good | good | mixed | good |
| B: Generic JSONB `DecisionSlice(serde_json::Value)` dynamic trait | mixed | poor | poor | good |
| C: Move `Decide` into PL/pgSQL `SECURITY DEFINER` routines | poor | mixed | mixed | good |

- **Why A won (and weakest axis):** Typed structs provide compile-time exhaustiveness, offline property tests with deterministic `DecisionContext`, and strict coupling to PG 19 `PreconditionProof` checks. Its weakest axis is risk: keeping Rust structs and SQL commit routines synchronized relies on `Forma` codegen in `S-1004` (verified first by hand-written Wave 1 reference proofs).
- **Why B lost:** Untyped JSONB envelopes push schema mismatches to runtime and weaken Rust algebraic error handling.
- **Why C lost:** Reverses Stage 2a `q1` and loses Rust sum types and offline unit tests.

### 4.2. Optimistic Concurrency Token, Isolation Level, and Retry Budget (q2)

**Decision:** **Option A — Check per-aggregate monotonic `ledger_seq BIGINT NOT NULL` inside a `READ COMMITTED` `Commit` transaction using `SELECT ... FOR UPDATE` on the aggregate head row. Use canonical key lock order for multi-aggregate writes and raise `SQLSTATE P0009` on mismatch. The gateway currently returns HTTP `409 Conflict` immediately on `P0009` (wrapping calls only in `0A000` stale type-cache retry), with automatic bounded re-gather/re-decide retries (max 3 attempts, `10ms`–`100ms` full jitter) deferred to `M9` (`S-1028`, per `2026-12-21_DRIFT_RESOLUTION_DECISIONS.md` `q4`).**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: `ledger_seq` + `READ COMMITTED` `FOR UPDATE` + 3 jittered retries** | good | good | mixed | good |
| B: Single `SERIALIZABLE` transaction covering `Gather` and `Commit` | good | good | mixed | poor |
| C: Mutable `row_version` with zero automatic gateway retries | poor | mixed | good | good |

- **Why A won (and weakest axis):** Anchoring concurrency to the `A3` `ledger_seq` keeps PG 19 lock hold times short under `READ COMMITTED` and absorbs brief contention automatically. Its weakest axis is risk: multi-aggregate commits MUST sort aggregate head keys in canonical order before `FOR UPDATE` to prevent deadlocks.
- **Why B lost:** Holding one `SERIALIZABLE` transaction across `Gather`, `Decide`, and `Commit` increases lock duration and SSI `40001` abort rates under contention.
- **Why C lost:** Forcing clients to retry every transient conflict degrades interactive UX.

### 4.3. Cross-Tenant pgaaf_outbox_worker FORCE RLS Boundary (q3)

**Decision:** **Option A — Combine a scoped `FORCE RLS` policy on `runtime.outbox` with narrow `SECURITY DEFINER` routines (`runtime.outbox_claim`, `runtime.outbox_ack`, `runtime.outbox_nack`) owned by `pgaaf_kernel_exec` with `SET search_path = pg_catalog, pg_temp`. Grant `pgaaf_outbox_worker` `EXECUTE`-only access on those routines and zero direct `SELECT`/`UPDATE` on domain tables, `migration_staging`, or outbox payloads.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Scoped `FORCE RLS` + `EXECUTE`-only `SECURITY DEFINER` claim/ack/nack** | good | good | good | good |
| B: Direct `SELECT`/`UPDATE` on `runtime.outbox` with raw SQL in `strata` | good | mixed | mixed | good |
| C: Sequential per-tenant polling setting `app.tenant_id` per tenant | poor | good | good | poor |

- **Why A won:** Best on every axis. `EXECUTE`-only routines owned by `pgaaf_kernel_exec` satisfy `A2` fail-closed `FORCE RLS`, block outbox payload tampering, and execute atomic `FOR UPDATE SKIP LOCKED` batches across tenants.
- **Why B lost:** Direct `UPDATE` privileges allow a compromised worker to mutate outbox payloads or skip lease token checks.
- **Why C lost:** Iterating tenants sequentially adds `O(T)` polling overhead and increases outbox lag as tenant count grows.

### 4.4. Command Idempotency via PG 19 ON CONFLICT DO SELECT (q4)

**Decision:** **Option A — Execute atomic `INSERT INTO runtime.command_idempotency (...) ON CONFLICT (tenant_id, aggregate_key, idempotency_key) DO SELECT RETURNING ...` inside the `Commit` transaction, storing `request_sha256` (`NOT NULL`) and the receipt. Matching hashes short-circuit with the stored receipt (`0` duplicate facts, `0` dead tuples). Mismatched hashes abort with `SQLSTATE P0010` (HTTP `409`/`422`). Range-partition with a 7-day default TTL rotated via `DETACH PARTITION CONCURRENTLY`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Atomic PG 19 `ON CONFLICT DO SELECT` + `request_sha256` + 7d partition TTL** | good | good | good | good |
| B: Key on `(tenant_id, idempotency_key)` without `request_sha256` check | good | poor | poor | good |
| C: Gateway memory or external Redis idempotency cache | poor | poor | poor | poor |

- **Why A won:** Best on every axis. PG 19 `ON CONFLICT DO SELECT` returns the existing receipt without generating dead tuples or WAL writes, catches accidental key reuse via `request_sha256`, and rotates cleanly with `DETACH PARTITION CONCURRENTLY`.
- **Why B lost:** Silently returning an old receipt for a different payload hides client bugs and corrupts intent semantics.
- **Why C lost:** External caches violate `A1` and `A8` and split atomicity from the PG 19 commit transaction.

### 4.5. Outbox Lease Recovery, Per-Aggregate FIFO, and Dead-Letter Queue (q5)

**Decision:** **Option A — Keep `runtime.outbox` 100% `NOT NULL` (`status` enum `pending|in_flight|delivered|dead_letter`, `available_at TIMESTAMPTZ NOT NULL` acting as both initial schedule and `locked_until` expiry, `lease_token UUID NOT NULL DEFAULT nil UUID`, `last_error TEXT NOT NULL DEFAULT ''`, `attempt_count`). Claim via `FOR UPDATE SKIP LOCKED` only the lowest `outbox_seq` per `(tenant_id, aggregate_key)` with no earlier unfinished row (strict per-aggregate FIFO). Transition automatically to `dead_letter` after `max_attempts = 10` (exponential backoff `1s`–`5m`) with `crates/bin/dba-ops` replay or skip. A `dead_letter` row pauses that aggregate unless the intent carries `ordering = 'relaxed'`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Zero-`NULL` `available_at` lease + strict per-aggregate FIFO + `dead_letter`** | mixed | good | good | good |
| B: Unordered parallel `FOR UPDATE SKIP LOCKED` with nullable columns | good | poor | poor | good |
| C: Per-aggregate PG advisory locks held across external HTTP delivery | poor | mixed | poor | poor |

- **Why A won (and weakest axis):** Using `available_at` as the lease expiry with `lease_token` fencing recovers automatically from worker crashes without holding DB locks across network calls. It keeps `runtime.outbox` zero-`NULL` and prevents out-of-order side effects. Its weakest axis is UX: a poison message reaching `dead_letter` pauses later strict-ordered intents for that single aggregate until an operator replays or skips it via `crates/bin/dba-ops`.
- **Why B lost:** Unordered delivery allows stale side effects to overwrite newer state downstream.
- **Why C lost:** Holding advisory locks across external HTTP calls pins database connections and stalls pools under downstream slowness.

### 4.6. Session Context GUC Tamper-Resistance (q6)

**Decision:** **Option A — Enforce dual-path `is_trusted_pooled_session()` checking `session_user` (never `current_user`). When `session_user = 'pgaaf_gateway_role'` (held exclusively by `crates/bin/gateway` over private mTLS with `RecyclingMethod::Clean` and zero direct user SQL), RLS trusts transaction-local `set_config('app.*', ..., true)`. When `session_user <> 'pgaaf_gateway_role'`, RLS ignores `app.*` GUCs completely and derives principal and tenant strictly from PG 19 `SYSTEM_USER` via `runtime.principal_bindings`.**

| Option | UX | Correct | Risk | Cost |
| --- | --- | --- | --- | --- |
| **A: Dual-path `session_user` vs `SYSTEM_USER` (`runtime.principal_bindings`)** | good | good | good | good |
| B: Per-row HMAC-signed `app.context_sig` check via `SECURITY DEFINER` | mixed | mixed | mixed | poor |

- **Why A won:** Best on every axis. Separating `pgaaf_gateway_role` from direct mTLS sessions adds zero per-row cryptographic cost and makes direct `set_config('app.*', ...)` a proven no-op under Tier 1 `A2` falsifiers.
- **Why B lost:** Evaluating HMAC signatures on every RLS row check adds CPU overhead and requires runtime secret distribution inside PostgreSQL.

## 5. Routine Choices

None. All six decisions (`q1`–`q6`) are durable architectural contracts locked in §4.

## 6. Normative Rust and PostgreSQL 19 Reference

### 6.1. Rust Gather-Decide-Commit ABI

`crates/decisions/*` MUST depend only on `crates/core-axioms` (per `0502` `A4` and `A7`) and MUST compile with zero async/I/O crates and disallowed `std::net`/`std::fs`/`std::time`. Every pure decision implements the following contract:

```rust
pub struct DecisionContext {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub principal_id: PrincipalId,
    pub idempotency_key: IdempotencyKey,
    pub request_sha256: [u8; 32],
    pub logical_clock_ms: i64,
    pub policy_epoch: i64,
}

pub struct PreconditionProof {
    pub aggregate_key: AggregateKey,
    pub expected_ledger_seq: i64,
}

pub struct OutboxIntent {
    pub aggregate_key: AggregateKey,
    pub intent_type: IntentType,
    pub ordering: OutboxOrdering, // StrictFifo | Relaxed
    pub payload_json: serde_json::Value,
}

pub struct DecisionOutput<F> {
    pub facts: Vec<F>,
    pub intents: Vec<OutboxIntent>,
    pub proofs: Vec<PreconditionProof>, // sorted canonically by aggregate_key
}

pub trait PureDecide {
    type Slice;
    type Command;
    type Fact;
    type Error;

    fn decide(
        slice: &Self::Slice,
        cmd: Self::Command,
        ctx: &DecisionContext,
    ) -> Result<DecisionOutput<Self::Fact>, Self::Error>;
}
```

```mermaid
---
title: Gather-Decide-Commit Execution and Bounded Retry Pipeline
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
sequenceDiagram
    participant C as Client
    participant GW as Rust Gateway (crates/strata)
    participant DEC as Pure Decide (crates/decisions/*)
    participant PG as PG 19 Primary (SECURITY DEFINER)
    C->>GW: Command + Idempotency-Key
    Note over GW,PG: Automatic 3-attempt jittered P0009 retries deferred to M9 (S-1028); gateway currently returns 409 immediately
    GW->>PG: Gather: Read-Only DecisionSlice + ledger_seq
    PG-->>GW: DecisionSlice
    GW->>DEC: decide(&slice, cmd, &ctx)
    DEC-->>GW: DecisionOutput(facts, intents, proofs)
    GW->>PG: Commit (READ COMMITTED): ON CONFLICT DO SELECT + FOR UPDATE + Append Facts + Insert Outbox
    alt Committed or Idempotent Replay
        PG-->>GW: Receipt + (TLI, LSN)
        GW-->>C: 201 Created / 200 OK + X-Pg-Commit-Token
    else SQLSTATE P0009 (Conflict)
        PG-->>GW: Rollback (0 outbox rows) -> HTTP 409 Conflict
    else SQLSTATE P0010 (Hash Mismatch)
        PG-->>GW: Abort -> HTTP 409 / 422
    end
```

Diagram summary: The gateway gathers outside write locks, runs pure Rust `Decide`, commits atomically with `ON CONFLICT DO SELECT` and `FOR UPDATE`, and returns `409 Conflict` on `P0009` (server-side retries deferred to `M9` `S-1028`).

### 6.2. Commit Precondition Check and Command Idempotency DDL

Every `Commit` transaction runs under `READ COMMITTED` with `set_config(..., true)` context GUCs and executes four atomic steps:

1. **Idempotency gate (PG 19 `ON CONFLICT DO SELECT`):** Insert into `runtime.command_idempotency` (`PARTITION BY RANGE (bucket_day)` per `0516` §4.1, 7-day default retention rotated via `DETACH PARTITION CONCURRENTLY`). If a row already exists with matching `request_sha256` (`runtime.sha256_bytes`), return the stored flat receipt columns (`attempt_id`, `public_id`, `ledger_seq`, `detail` projected as `runtime.strict_command_receipt_v1` per `0526`) immediately with zero fact inserts and zero dead tuples. If `request_sha256` differs, raise `SQLSTATE P0010`.
2. **Canonical `FOR UPDATE` precondition lock:** Lock every aggregate head row referenced in `proofs` in ascending `aggregate_key` order (`SELECT ledger_seq FROM <head> WHERE ... FOR UPDATE`). If any `ledger_seq <> expected_ledger_seq`, raise `SQLSTATE P0009`.
3. **Immutable fact append and state projection:** Append facts to the `A3` ledger (incrementing `ledger_seq`), update `NOT NULL` domain projections, and persist flat receipt columns (`attempt_id`, `public_id`, `ledger_seq`, `detail`) in `runtime.command_idempotency`.
4. **Atomic outbox enqueue:** Insert `OutboxIntent` rows into `runtime.outbox` inside the same transaction. Rollback leaves zero outbox rows (`A4`).

```sql
CREATE TABLE runtime.command_idempotency (
    tenant_id       UUID                         NOT NULL,
    app_instance_id UUID                         NOT NULL,
    aggregate_key   TEXT                         NOT NULL,
    idempotency_key TEXT                         NOT NULL,
    bucket_day      DATE                         NOT NULL DEFAULT (pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date,
    request_sha256  runtime.sha256_bytes         NOT NULL,
    attempt_id      UUID                         NOT NULL,
    public_id       UUID                         NOT NULL,
    ledger_seq      BIGINT                       NOT NULL,
    detail          runtime.no_null_jsonb_object NOT NULL DEFAULT '{}'::jsonb,
    created_at      TIMESTAMPTZ                  NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)
) PARTITION BY RANGE (bucket_day);
```

### 6.3. Zero-NULL Outbox DDL, FORCE RLS, and Worker Routines

`runtime.outbox` enforces `ENABLE` and `FORCE ROW LEVEL SECURITY` (`A2`) and keeps 100% of columns `NOT NULL`:

```sql
CREATE TYPE runtime.outbox_status AS ENUM ('pending', 'in_flight', 'delivered', 'dead_letter');
CREATE TYPE runtime.outbox_ordering AS ENUM ('strict_fifo', 'relaxed');

CREATE TABLE runtime.outbox (
    outbox_seq      BIGINT                   GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tenant_id       UUID                     NOT NULL,
    app_instance_id UUID                     NOT NULL,
    aggregate_key   TEXT                     NOT NULL,
    intent_type   TEXT                     NOT NULL,
    ordering      runtime.outbox_ordering  NOT NULL DEFAULT 'strict_fifo',
    payload_json  runtime.no_null_jsonb_object NOT NULL,
    status        runtime.outbox_status    NOT NULL DEFAULT 'pending',
    attempt_count INTEGER                  NOT NULL DEFAULT 0 CHECK (attempt_count >= 0),
    max_attempts  INTEGER                  NOT NULL DEFAULT 10 CHECK (max_attempts > 0),
    available_at  TIMESTAMPTZ              NOT NULL DEFAULT clock_timestamp(),
    lease_token   UUID                     NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000',
    last_error    TEXT                     NOT NULL DEFAULT '',
    created_at    TIMESTAMPTZ              NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE runtime.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.outbox FORCE ROW LEVEL SECURITY;
```

Worker privilege and lease rules:

- `pgaaf_outbox_worker` (`NOSUPERUSER NOBYPASSRLS NOINHERIT`, owns zero tables) holds `EXECUTE` ONLY on three `SECURITY DEFINER` routines owned by `pgaaf_kernel_exec` (`SET search_path = pg_catalog, pg_temp`):
  1. `runtime.outbox_claim(p_batch_size INT, p_lease_ms INT)`: Selects up to `p_batch_size` rows where `status IN ('pending', 'in_flight') AND available_at <= clock_timestamp()` using `FOR UPDATE SKIP LOCKED`. For `strict_fifo` rows, it excludes any row where a lower `outbox_seq` for the same `(tenant_id, aggregate_key)` has `status IN ('pending', 'in_flight', 'dead_letter')`. It stamps a fresh `lease_token`, sets `status = 'in_flight'`, sets `available_at = clock_timestamp() + make_interval(secs => p_lease_ms / 1000.0)`, and increments `attempt_count`.
  2. `runtime.outbox_ack(p_outbox_seq BIGINT, p_lease_token UUID)`: Transitions the row to `status = 'delivered'` ONLY when `status = 'in_flight' AND lease_token = p_lease_token` (fencing stale workers).
  3. `runtime.outbox_nack(p_outbox_seq BIGINT, p_lease_token UUID, p_error TEXT)`: When `attempt_count >= max_attempts`, transitions to `status = 'dead_letter'` and stores `last_error`. Otherwise sets `status = 'pending'` and advances `available_at` with capped exponential backoff (`1s` to `5m`).
- Operator replay and skip commands run exclusively through `crates/bin/dba-ops`.

```mermaid
---
title: Zero-NULL Outbox Lease State Machine and Per-Aggregate FIFO Rules
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
stateDiagram-v2
    [*] --> pending : Atomic Commit Enqueue
    pending --> in_flight : outbox_claim() (SKIP LOCKED + Head-of-Line FIFO + New lease_token)
    in_flight --> delivered : outbox_ack(seq, lease_token)
    in_flight --> pending : outbox_nack() (attempt < max_attempts, Backoff 1s-5m)
    in_flight --> in_flight : Worker Crash -> available_at Expired -> Re-claimed with New lease_token
    in_flight --> dead_letter : outbox_nack() (attempt >= max_attempts)
    dead_letter --> pending : dba-ops Operator Replay
    dead_letter --> delivered : dba-ops Operator Skip
    delivered --> [*]
```

Diagram summary: Outbox rows move from `pending` through fenced `in_flight` leases to `delivered` or `dead_letter`, recovering from crashes automatically when `available_at` expires.

### 6.4. Dual-Path is_trusted_pooled_session() Contract

Every `FORCE RLS` policy evaluates principal, tenant, and instance context through `runtime.current_tenant_id()`, `runtime.current_app_instance_id()`, and `runtime.current_principal_id()`, which branch on `runtime.is_trusted_pooled_session()`:

- **Pooled path (`session_user = 'pgaaf_gateway_role'`):** Reads `current_setting('app.tenant_id', true)`, `current_setting('app.instance_id', true)`, and `current_setting('app.principal_id', true)` set transaction-locally (`set_config(..., true)`). Fails closed (returns zero rows) if any GUC is missing or blank (`0515` §4.7).
- **Direct mTLS path (`session_user <> 'pgaaf_gateway_role'`):** Ignores `app.*` GUCs completely and resolves `(tenant_id, principal_id)` strictly from PostgreSQL 19 `SYSTEM_USER` via `runtime.principal_bindings`. Direct `set_config('app.*', ...)` therefore cannot elevate visibility (`A2`).

```mermaid
---
title: Dual-Path A2 Session Context Binding (Pooled Gateway vs Direct mTLS)
config:
  theme: redux-dark-color
  themeVariables:
    background: "#1e1e2e"
    primaryColor: "#313244"
    primaryTextColor: "#cdd6f4"
    primaryBorderColor: "#89b4fa"
    lineColor: "#74c7ec"
    secondaryColor: "#45475a"
    secondaryTextColor: "#cdd6f4"
    secondaryBorderColor: "#cba6f7"
    tertiaryColor: "#181825"
    tertiaryTextColor: "#cdd6f4"
    tertiaryBorderColor: "#94e2d5"
    mainBkg: "#313244"
    secondBkg: "#45475a"
    tertiaryBkg: "#181825"
    textColor: "#cdd6f4"
    nodeTextColor: "#cdd6f4"
    nodeBorder: "#89b4fa"
    clusterBkg: "#181825"
    clusterBorder: "#b4befe"
    edgeLabelBackground: "#1e1e2e"
    titleColor: "#cdd6f4"
    fontSize: 16px
---
flowchart LR
    SESS["Incoming PG 19 Session"] --> CHK{"session_user = pgaaf_gateway_role?"}
    CHK -- "Yes (Pooled Gateway mTLS)" --> GUC["Read Transaction-Local app.* GUCs (set_config true)"]
    GUC -- "Missing or Blank" --> DENY["Fail Closed: Zero Rows"]
    GUC -- "Present" --> RLS["Enforce FORCE RLS Policy"]
    CHK -- "No (Direct Operator / Test Role)" --> SYS["Ignore app.* GUCs; Map PG 19 SYSTEM_USER via runtime.principal_bindings"]
    SYS -- "Unbound" --> DENY
    SYS -- "Bound" --> RLS
```

Diagram summary: Checking `session_user` separates trusted pooled gateway transactions from direct mTLS sessions, preventing `set_config('app.*', ...)` spoofing.

## 7. Verified Facts

- PostgreSQL 19.0 live-verified `INSERT ... ON CONFLICT ... DO SELECT RETURNING` with zero dead tuples on conflict ([0307-pg19-server-only-relational-invariants.md](../03-research/0307-pg19-server-only-relational-invariants.md) §2.1).
- `deadpool-postgres` `RecyclingMethod::Clean` runs session cleanup while preserving prepared statements and discards aborted `25P02` connections after Axum cancellation ([0319-gateway-semaphore-listen-and-causal-routing.md](../03-research/0319-gateway-semaphore-listen-and-causal-routing.md) §2.1).
- Ratified `0502` Axiom `A2` enforces `ENABLE` + `FORCE ROW LEVEL SECURITY` on `runtime.outbox` and `NOSUPERUSER NOBYPASSRLS NOINHERIT` + zero table ownership on `pgaaf_outbox_worker` ([0502-axiom-core-rejection-gate-and-workspace-dag.md](0502-axiom-core-rejection-gate-and-workspace-dag.md) §6.1).

## 8. Risks

- **Multi-aggregate deadlock under `FOR UPDATE` (`q2`):** Unordered head-row locks across multiple aggregates can deadlock. Mitigation: `DecisionOutput::proofs` MUST sort `PreconditionProof` entries canonically by `aggregate_key`, enforced by a Tier 1 `A4` unit test.
- **Head-of-line pause on poison `dead_letter` (`q5`):** A strict-FIFO intent hitting `dead_letter` pauses later strict-ordered intents for that aggregate. Mitigation: expose `crates/bin/dba-ops outbox replay|skip` now, and emit `pgaaf_outbox_lag_seconds{state="dlq"}` alerts once `M9` (`S-1028` OTel telemetry hardening) ships.
- **Partitioned idempotency key uniqueness (`q4`):** Because `runtime.command_idempotency` partitions by UTC `bucket_day` (`0516` §4.1), PostgreSQL requires `bucket_day` in the primary key. Mitigation: `Commit` probes the rolling 7-day partition window before inserting into the current UTC `bucket_day` partition.

## 9. Deferred

- **Distributed multi-database two-phase commit (XA / 2PC):** Out of scope. Cross-app coordination uses `OutboxIntent` eventual delivery.

## 10. Open Threads

None. All six decisions (`q1`–`q6`) settled cleanly via Option A.
