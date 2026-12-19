# PGaAF v3

PGaAF v3 is an axiomatically strict application platform built exclusively on server-only PostgreSQL 19 and a single Rust Cargo workspace.

## Language

**Atelier Deployment Pull**:
`dba-ops migrate apply-atelier`, which reads a verified `Atelier` revision over an RLS-enforced connection and applies its DDL over a separate role.
_Avoid_: auto-DDL daemon, RLS bypass migration

**Axiom Core**:
The minimal set of eight falsifiable PostgreSQL 19 and Rust invariants (`A1`–`A8`) governing every kernel and workspace crate.
_Avoid_: CORE profile, v2 baseline

**Baseline Acceptance**:
A recorded static-analysis baseline entry with an explicit reason for an intentional structural signal that should not trigger code changes.
_Avoid_: ignored warning, silenced lint

**Causal Token**:
The `(timeline_id, lsn)` watermark returned after a write and sent on subsequent reads to enforce monotonic Read-Your-Writes across transports.
_Avoid_: bare LSN, read timestamp

**Command Idempotency Receipt**:
The stored commit outcome keyed by tenant, aggregate, idempotency key, and request hash so retried commands return one identical result.
_Avoid_: dedup cache, retry token

**Composition Binary**:
A runnable binary crate that connects **Leaf Surface Crates** and runtime libraries for deployment or operator tasks.
_Avoid_: monolith, surface driver

**Contract-Seam Composite**:
A PostgreSQL composite type used exclusively as a PL/pgSQL routine parameter or return contract (such as `runtime.command_receipt_v1`) and never stored as a physical table column (`relkind IN ('r', 'p')`).
_Avoid_: stored composite column, entity struct column

**Contract Realization View**:
The read-only view that joins contract metadata to live PostgreSQL catalog tables so orphaned metadata fails visibly.
_Avoid_: cached manifest table, static schema registry

**Core MCP Tier**:
The default subset of authorized operations exposed by MCP tool discovery within the `<= 4,000`-token context budget, paired with on-demand extended tool discovery.
_Avoid_: full tool dump, unbounded MCP catalog

**DecisionSlice**:
The minimal typed read-only snapshot inspected by a pure decision function to evaluate a command.
_Avoid_: full aggregate dump, ORM entity

**Derived Projection**:
A surface concept (`Resource` from keyed `Query`, or `Task` from `Command` plus `Event`) declared via typed catalog columns.
_Avoid_: fifth primitive, ad-hoc JSONB hint

**Error Catalog**:
The pruned v3 table mapping PostgreSQL `SQLSTATE` codes deterministically to CLI exit codes, HTTP `RFC 9457` Problem Details, and MCP `isError` flags.
_Avoid_: exception table, v2 error enum

**Forma Preview Seam**:
The `SurfaceBackend::preview_forma_revision` method that compiles and 3VL-lints an `Atelier` revision in memory before an author registers it.
_Avoid_: browser compiler, direct forma dep

**FormaIR**:
Canonical typed intermediate representation parsed from declarative model sources before PostgreSQL 19 SQL and Rust code generation.
_Avoid_: schema blob, raw AST

**FormaPackage**:
Content-addressed deterministic bundle containing a `sha256` manifest, ordered native PostgreSQL 19 SQL units, and generated Rust structs.
_Avoid_: migration folder, SQL dump

**FormaTypeRef**:
The single canonical `FormaIR` type reference (`Builtin | Domain | Enum`) compiled into PostgreSQL 19 DDL, Rust ADTs, and JSON Schema facets.
_Avoid_: raw SQL type string, untyped column spec

**Headless Workspace Partition**:
The default member set of the single workspace that runs all non-GUI tests inside a minimal Rust and PostgreSQL 19 container.
_Avoid_: multi-repo workspace, split lockfile

**Leaf Surface Crate**:
A replaceable surface adapter that depends only on presentation wire contracts and carries zero database driver dependencies.
_Avoid_: adapter host, fat client

**Null-Impossible Domain**:
A domain attribute that forbids `NULL` at both type and column level so absence projects explicitly through typed wrappers.
_Avoid_: nullable core column

**Optional Extension Table**:
A permanent 1:1 primary-keyed table in an owning domain schema holding an optional `NOT NULL` attribute (`DELETE`-to-clear) instead of a nullable column or empty-string sentinel, distinct from temporary `migration_staging` **Sidecar Migration Tables**.
_Avoid_: nullable attribute column, empty-string sentinel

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

**Reference Domain**:
The minimal, zero-coupling domain schema (`LedgerDesk`) proving the **Axiom Core** and Wave 1 surfaces end-to-end without consumer app coupling.
_Avoid_: demo app, prod tenant

**Rejection Gate**:
The five-step mechanical gate that blocks any proposed capability outside the **Axiom Core** unless impossibility, minimality, falsifiability, and containment pass.
_Avoid_: soft guideline, optional rule

**Schema Switcher**:
The control in the `TUI`, `Desktop-Slint`, and `Web` surfaces that selects which discovered schema the live view shows.
_Avoid_: hardcoded tab, app router

**Sidecar Migration Table**:
A temporary 1:1 primary-keyed `NOT NULL` staging table in `migration_staging` used to backfill mandatory attributes without introducing nullable domain columns; permanent optional domain attributes belong in **Optional Extension Tables**.
_Avoid_: nullable staging column

**Surface Discovery Envelope**:
The versioned JSON document returned by `discover_surface()` containing `schema_version`, `policy_epoch`, scoped `pg_type` `$defs` (`types` and `arg_specs`), operations, derived projections, and error mappings.
_Avoid_: OpenAPI dump, unversioned metadata blob
