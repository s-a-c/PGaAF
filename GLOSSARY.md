# PGaAF v3

PGaAF v3 is an axiomatically strict application platform built exclusively on server-only PostgreSQL 19 and a single Rust Cargo workspace.

## Language

**Axiom Core**:
The minimal set of eight falsifiable PostgreSQL 19 and Rust invariants (`A1`–`A8`) governing every kernel and workspace crate.
_Avoid_: CORE profile, v2 baseline

**Command Idempotency Receipt**:
The stored commit outcome keyed by tenant, aggregate, idempotency key, and request hash so retried commands return one identical result.
_Avoid_: dedup cache, retry token

**Composition Binary**:
A runnable binary crate that connects **Leaf Surface Crates** and runtime libraries for deployment or operator tasks.
_Avoid_: monolith, surface driver

**Contract Realization View**:
The read-only view that joins contract metadata to live PostgreSQL catalog tables so orphaned metadata fails visibly.
_Avoid_: cached manifest table, static schema registry

**DecisionSlice**:
The minimal typed read-only snapshot inspected by a pure decision function to evaluate a command.
_Avoid_: full aggregate dump, ORM entity

**Derived Projection**:
A surface concept (`Resource` from keyed `Query`, or `Task` from `Command` plus `Event`) declared via typed catalog columns.
_Avoid_: fifth primitive, ad-hoc JSONB hint

**Error Catalog**:
The pruned v3 table mapping PostgreSQL `SQLSTATE` codes deterministically to CLI exit codes, HTTP `RFC 9457` Problem Details, and MCP `isError` flags.
_Avoid_: exception table, v2 error enum

**Headless Workspace Partition**:
The default member set of the single workspace that runs all non-GUI tests inside a minimal Rust and PostgreSQL 19 container.
_Avoid_: multi-repo workspace, split lockfile

**Leaf Surface Crate**:
A replaceable surface adapter that depends only on presentation wire contracts and carries zero database driver dependencies.
_Avoid_: adapter host, fat client

**Null-Impossible Domain**:
A domain attribute that forbids `NULL` at both type and column level so absence projects explicitly through typed wrappers.
_Avoid_: nullable core column

**Outbox Lease**:
A time-bounded ownership token granted to an outbox worker that expires automatically if the worker crashes.
_Avoid_: permanent row lock, advisory lock

**OutboxIntent**:
A pure post-commit side-effect descriptor returned by a decision and persisted atomically inside the same commit transaction.
_Avoid_: background job, inline HTTP call

**PreconditionProof**:
The typed optimistic concurrency token pairing an aggregate key with its expected ledger sequence checked atomically during commit.
_Avoid_: client version guess, optimistic lock hint

**Principal Policy Epoch**:
A monotonic counter per principal that increments on role revocation and notifies gateway stream coordinators.
_Avoid_: session TTL, cache invalidation timer

**Rejection Gate**:
The five-step mechanical gate that blocks any proposed capability outside the **Axiom Core** unless impossibility, minimality, falsifiability, and containment pass.
_Avoid_: soft guideline, optional rule

**Sidecar Migration Table**:
A 1:1 primary-keyed `NOT NULL` staging table used to backfill new attributes without introducing nullable domain columns.
_Avoid_: nullable staging column

**Surface Discovery Envelope**:
The versioned JSON document returned by `discover_surface()` containing `schema_version`, `policy_epoch`, operations, derived projections, and error mappings.
_Avoid_: OpenAPI dump, unversioned metadata blob
