# PGaAF v3

PGaAF v3 is an axiomatically strict application platform built exclusively on server-only PostgreSQL 19 and a single Rust Cargo workspace.

## Language

### Core Architecture & Governance

**AST Variant Leaf**:
A Rust enum variant extracted by syntax analysis as a degree-1 node linked only to its parent enum, representing normal enum structure rather than a missing link.
_Avoid_: dead code, undocumented orphan

**Atelier**:
The first-party **Leaf Consumer App** that manages declarative model projects, verified content-addressed **FormaIR** revisions, temporal release windows, and read-only schema projections.
_Avoid_: admin UI, schema editor daemon

**Axiom Core**:
The minimal set of eight falsifiable PostgreSQL 19 and Rust invariants (`A1`–`A8`) governing every kernel and workspace crate.
_Avoid_: CORE profile, v2 baseline

**Cohesion-Split Module**:
A private submodule extracted to keep a source file below the `1,500`-line cap without changing public crate exports.
_Avoid_: new crate, layer split

**Composition Binary**:
A runnable workspace binary wiring runtime libraries (and **Leaf Surface Crates**) into a deployable server, CLI, desktop host, or operator tool.
_Avoid_: monolith, surface driver

**DAG Spine Type**:
A foundational contract type intentionally shared across crate layers in the workspace dependency graph (`CausalToken`, `SurfaceError`, `FormaIR`).
_Avoid_: god class, accidental coupling

**DomainModule**:
A pluggable **Gateway** module encapsulating a **Leaf Consumer App**'s pinned **FormaIR** digest, pure decision dispatch, and PostgreSQL 19 routine bindings.
_Avoid_: hardcoded service handler, fat controller

**Gateway**:
The composition server that terminates OAuth 2.1 authentication, hosts **DomainModules**, orchestrates **Gather-Decide-Commit** over **Strata**, and serves live **Surfaces**.
_Avoid_: API monolith, direct SQL proxy

**Headless Workspace Partition**:
The non-GUI default member subset of the single Rust workspace used for automated verification inside minimal Rust and PostgreSQL 19 containers.
_Avoid_: multi-repo workspace, split lockfile

**Leaf Consumer App**:
A domain application compiled by `Forma` and hosted exclusively over public **Axiom Core** contracts (`A1`–`A8`) with zero kernel backdoors or vocabulary leakage.
_Avoid_: core plugin, privileged app

**Reference Domain**:
The minimal, zero-coupling domain schema (`LedgerDesk`) proving the **Axiom Core** and all eight **Surfaces** end-to-end across Waves 1–3 without consumer-app coupling.
_Avoid_: demo app, prod tenant

**Rejection Gate**:
The five-step mechanical gate requiring derivation, falsifiable necessity/impossibility, binary minimality, an executable falsifier, and containment before any capability enters outside the **Axiom Core**.
_Avoid_: soft guideline, optional rule, four-step gate

**SSE Eviction Classifier**:
Pure revocation-matching rule that maps a principal, policy epoch, and stream receive outcome to a monotonic eviction epoch without overflow.
_Avoid_: inline epoch math

**Strata**:
The sole runtime PostgreSQL 19 driver layer in the workspace. It owns pooled primary and standby connections, **Causal Token** routing, **Principal Policy Epoch** coordination, wire codecs, and **Event Outbox** execution.
_Avoid_: ORM, ad-hoc SQL client

### Execution, Tenancy & State

**BoundedManager**:
The pod-wide physical-connection pool manager in **Strata** backed by a global semaphore with on-demand cross-pool LRU idle eviction and periodic idle TTL sweeping.
_Avoid_: unbounded pool, per-request connection

**Causal Token**:
The `(timeline_id, lsn)` watermark returned after a write and sent on subsequent reads to enforce monotonic Read-Your-Writes across **Surfaces** and streaming standbys.
_Avoid_: bare LSN, read timestamp

**Command Idempotency Receipt**:
The stored commit outcome partitioned across a 7-day UTC window and keyed by tenant, application instance, aggregate, idempotency key, and bucket day. Its stored request hash verifies identical payload reuse (`P0010`) and returns a strict **Contract-Seam Composite**.
_Avoid_: dedup cache, retry token

**ConflictContext**:
Typed `RFC 9457` extension payload emitted on `P0009` optimistic-concurrency mismatches. It carries the entity key, expected and actual **Fact Ledger** sequences, and authorized server head snapshot.
_Avoid_: raw 409 string, policy revocation error

**Crypto-Shredding Envelope**:
Per-tenant pure-Rust AEAD DEK/KEK wrapping of PII payloads. Destroying the tenant DEK renders historical `A3` **Fact Ledger** PII unrecoverable without mutating immutable ledger rows.
_Avoid_: DELETE from fact ledger, in-DB plaintext key

**DecisionSlice**:
The minimal typed read-only snapshot inspected by a pure decision function during **Gather-Decide-Commit** to evaluate a command.
_Avoid_: full aggregate dump, ORM entity

**Dual-Path Session Trust**:
The PostgreSQL 19 session-identity model resolving tenant, application instance, principal, and roles from trusted pooled **Gateway** transaction settings or direct `SYSTEM_USER` connections under `FORCE RLS`.
_Avoid_: RLS bypass role, ambient superuser

**Direct Operator Introspection**:
Least-privilege PostgreSQL 19 telemetry and integrity inspection executed solely by `pgaaf_direct_operator` through `dba-ops` over mTLS on non-loopback DSNs, keeping gateway and worker roles at zero introspection access.
_Avoid_: gateway telemetry query, superuser diagnostic

**Event Outbox**:
The transactional post-commit delivery log persisting **OutboxIntents** atomically with domain state. Workers deliver entries under strict-FIFO or relaxed **Outbox Leases** with dead-letter recovery.
_Avoid_: async fire-and-forget queue, inline webhook

**Fact Ledger**:
The append-only, range-partitioned audit log paired with each aggregate head, guarded by immutable triggers and a monotonic ledger sequence.
_Avoid_: mutable audit table, application log

**Gather-Decide-Commit**:
The three-phase write lifecycle separating minimal read snapshot gathering (**DecisionSlice**), pure deterministic Rust evaluation, and single-transaction PostgreSQL 19 commit with **PreconditionProof** verification.
_Avoid_: CRUD handler, active record

**KekRing**:
Pure-Rust multi-version master key ring in **Strata** holding active and historical master keys in zeroized memory. **Gateway** unwraps any key version while `dba-ops` rotates tenant keys online without rewriting **Fact Ledgers**.
_Avoid_: single static KEK, in-DB key ring

**Multi-Instance Tenancy**:
The composite `(tenant_id, app_instance_id)` isolation boundary enforced by `FORCE RLS` across every runtime and domain table so one tenant can host multiple isolated application instances.
_Avoid_: single tenant_id only, schema-per-tenant

**Outbox Lease**:
A time-bounded ownership token granted to an **Event Outbox** worker that expires automatically if the worker crashes.
_Avoid_: permanent row lock, advisory lock

**OutboxIntent**:
A pure post-commit side-effect descriptor returned by a decision and persisted atomically into the **Event Outbox** inside the same commit transaction.
_Avoid_: background job, inline HTTP call

**OffboardingCertificate**:
Machine-readable JSON proof emitted by `dba-ops tenant offboard` and recorded in `runtime.tenant_offboarding_receipt` capturing `shred_proof_sha256`, `fact_rows_retained`, `key_digest_before`, and `operator_principal`.
_Avoid_: manual offboard log

**PreconditionProof**:
The typed optimistic concurrency token pairing an aggregate key with its expected **Fact Ledger** sequence checked atomically during commit.
_Avoid_: client version guess, optimistic lock hint

**Principal Policy Epoch**:
A monotonic counter scoped per tenant, application instance, and principal. It increments on role revocation and notifies **Gateway** stream coordinators to evict stale sessions.
_Avoid_: session TTL, cache invalidation timer

### Type System, Temporal & Forma Compiler

**Contract-Seam Composite**:
A PostgreSQL composite type (wrapped in a strict non-null domain such as `strict_command_receipt_v1`) used strictly at SQL, PL/pgSQL, and **Strata** routine boundaries. Tables never store it as a column.
_Avoid_: stored composite column, entity struct column

**Contract Realization View**:
The read-only invoker-scoped catalog view joining contract metadata to live PostgreSQL routine OIDs, type facets, and enum labels. Orphaned metadata or drifted constraints fail visibly.
_Avoid_: cached manifest table, static schema registry

**DAG Guard**:
A declarative **FormaIR** command invariant that enforces directed-graph acyclicity during commit via a transaction-advisory-locked recursive cycle check, paired with pure Rust decision validation.
_Avoid_: client-only cycle check, unguarded recursive trigger

**FormaIR**:
Canonical typed intermediate representation parsed from declarative model sources before PostgreSQL 19 SQL and Rust code generation.
_Avoid_: schema blob, raw AST

**FormaPackage**:
A content-addressed deterministic bundle compiled from **FormaIR** containing a `sha256` manifest and ordered PostgreSQL 19 SQL units (including a pre-commit enum-only unit). It also includes generated Rust enum ADTs, validated domain newtypes, slice/command/fact structs, and digest constants.
_Avoid_: migration folder, SQL dump

**FormaTypeRef**:
The single canonical **FormaIR** type reference (`Builtin | Domain | Enum`) compiled into PostgreSQL 19 DDL, Rust ADTs, and **TypeCatalog** JSON Schema facets.
_Avoid_: raw SQL type string, untyped column spec

**Generic Forma Command**:
A declarative **FormaIR** mutation primitive (`create_entity`, `update_entity`, `insert_temporal`) that generates full **Axiom Core** commit routines without domain-specific compiler variants.
_Avoid_: custom SQL template, domain-specific codegen branch

**Null-Impossible Domain**:
A domain attribute forbidding `NULL` at type and column level. Models represent optional absence explicitly through **Optional Extension Tables** rather than nullable columns.
_Avoid_: nullable core column

**Read-Only Projection**:
A normalized derived table and invoker-scoped view materialized atomically from a canonical source of truth. Direct write privileges stay revoked from runtime and operator roles.
_Avoid_: mutable cache table, secondary source of truth, Derived Surface Projection

**Schema Type Epoch**:
A monotonic counter incremented on PostgreSQL type DDL changes so pooled **Strata** connections and **Surface Discovery Envelopes** invalidate cached type OIDs cleanly.
_Avoid_: static OID cache, restart-only migration

**Temporal Constraint**:
A native PostgreSQL 19 temporal integrity rule enforcing non-overlapping validity ranges (`WITHOUT OVERLAPS`) or bounded temporal referential integrity (`FOREIGN KEY ... PERIOD` with `NO ACTION`).
_Avoid_: trigger-emulated date overlap check, unvalidated range column

**Three-Valued Logic Linter**:
The pure-Rust SQL AST verifier in `Forma` that rejects three-valued-logic traps (`NOT IN`, unguarded outer joins, `CASE` without `ELSE`), dynamic `EXECUTE`, and invalid PG 19 syntax before compilation.
_Avoid_: regex SQL checker, runtime SQL error

**TypeCatalog**:
The driver-free catalog in the shared foundation layer projecting scoped PostgreSQL type metadata from the **Surface Discovery Envelope**. It emits deduplicated JSON Schema `$defs`, enum labels, and typed argument coercion.
_Avoid_: per-surface type parser, hardcoded schema map

### Discovery & Surfaces

**CoalescedEventStream**:
A bounded, policy-epoch-aware event stream adapter coalescing bursty real-time notifications within a short window for interactive **Surfaces** without starving revocation signals.
_Avoid_: unbounded broadcast channel, raw LISTEN socket

**Core MCP Tier**:
The default subset of authorized operations exposed by MCP tool discovery within the `<= 4,000`-token context budget, paired with on-demand extended tool discovery.
_Avoid_: full tool dump, unbounded MCP catalog

**Derived Surface Projection**:
A surface concept (`Resource` from a keyed query, or `Task` from a command and event) projected in the **Surface Discovery Envelope**.
_Avoid_: fifth primitive, ad-hoc JSONB hint, Read-Only Projection

**Error Catalog**:
The pruned v3 mapping of PostgreSQL `SQLSTATE` codes to deterministic CLI exit codes, HTTP `RFC 9457` Problem Details, and MCP `isError` flags across all eight **Surfaces**.
_Avoid_: exception table, v2 error enum

**Forma Preview Seam**:
The driver-free backend boundary that compiles and runs the **Three-Valued Logic Linter** on an **Atelier** revision in memory. **Leaf Surface Crates** keep zero compiler or database dependencies.
_Avoid_: browser compiler, direct forma dep

**Leaf Surface Crate**:
A replaceable presentation adapter for a **Surface** that depends only on shared wire contracts and carries zero database driver dependencies.
_Avoid_: adapter host, fat client

**McpTask**:
A long-running MCP execution handle derived from a command-plus-event **Derived Surface Projection** so MCP clients can poll or cancel asynchronous work deterministically.
_Avoid_: ad-hoc background thread, untracked RPC

**RexLivePane**:
Live Rex terminal status pane bridge consuming `(TLI, LSN)` event streams and **Principal Policy Epoch** revocations. It emits OSC `7501` status frames, SHA-256 MAC OSC `7577` resume payloads, and `init.lua` pane hooks.
_Avoid_: Lua daemon, raw PTY scraper

**Schema Switcher**:
The navigation control in interactive **Surfaces** (`Web`, `TUI`, `Desktop-Slint`) that selects which schema from the **Surface Discovery Envelope** is currently displayed.
_Avoid_: hardcoded tab, app router

**SseBackfillCursor**:
The canonical `(tli, lsn, seq)` event cursor carried in SSE `id` frames and HTTP `Last-Event-ID` headers to replay missed events under `FORCE RLS` and detect post-failover timeline jumps.
_Avoid_: bare timestamp cursor, unauthenticated offset

**Surface**:
Any of the eight presentation adapters (`CLI`, `HTTP`, `MCP`, `Web`, `TUI`, `Desktop-Slint`, `A2UI`, `Rex`) rendered and routed solely from the **Surface Discovery Envelope**.
_Avoid_: bespoke frontend, hardcoded endpoint

**Surface Discovery Envelope**:
The versioned JSON contract (`3.3`) returned by PostgreSQL live discovery. It carries the active **Principal Policy Epoch**, authorized operations, **TypeCatalog** metadata, **Derived Surface Projections**, and **Error Catalog** mappings.
_Avoid_: OpenAPI dump, unversioned metadata blob

### Deployment, Seams & Migrations

**Atelier Deployment Pull**:
The operator workflow reading a verified **Atelier** revision over an RLS-enforced connection. It verifies the **FormaIR** digest in memory and applies **FormaPackage** DDL under a migration role.
_Avoid_: auto-DDL daemon, RLS bypass migration

**Gate 5 Optional Seam**:
An opt-in PostgreSQL extension and isolated `seam_*` schema verified under the **Rejection Gate**. Removing it with `DROP ... CASCADE` leaves the **Axiom Core** and core consumer schemas intact.
_Avoid_: core contrib extension, Optional Extension Table, Sidecar Migration Table

**Optional Extension Table**:
A permanent 1:1 primary-keyed table in an owning domain schema holding an optional `NOT NULL` attribute (`DELETE`-to-clear) instead of a nullable column.
_Avoid_: nullable attribute column, empty-string sentinel, Sidecar Migration Table, Gate 5 Optional Seam

**Partition Rollover Seam**:
The Core `dba-ops` interface creating idempotency and **Fact Ledger** partitions with `ENABLE ALWAYS` triggers. It detaches expired partitions concurrently with zero `pg_partman` dependency.
_Avoid_: pg_partman hard dependency, manual DROP TABLE rotation

**PITR Verification Drill**:
Automated `pg_basebackup`, WAL archive, `pg_verifybackup`, restore-point recovery, and `amcheck` proof verifying RPO=0 and bounded RTO on live PostgreSQL 19.
_Avoid_: untested backup dump, logical pg_dump backup

**REPACK (CONCURRENTLY)**:
Native PostgreSQL 19 online table compaction replacing `pg_repack`, executed by `pgaaf_direct_operator` under explicit table-level `MAINTAIN` and monitored through `pg_stat_progress_repack`.
_Avoid_: pg_repack, VACUUM FULL

**Sidecar Migration Table**:
A temporary 1:1 primary-keyed `NOT NULL` staging table in `migration_staging` used to backfill mandatory attributes without introducing nullable domain columns.
_Avoid_: nullable staging column, Optional Extension Table, Gate 5 Optional Seam

**TelemetrySink**:
The pure-Rust observability seam in **Strata** recording bounded-cardinality Prometheus metrics on an admin `/metrics` listener and exporting W3C OTLP/HTTP JSON spans over rustls.
_Avoid_: telemetry sidecar, unbounded metric registry

**Tenant Quota Gate**:
Combined PostgreSQL 19 transactional row/storage enforcement and **Gateway** write-rate limiting mapped to canonical **Error Catalog** codes and bounded **TelemetrySink** counters.
_Avoid_: soft client cap, per-tenant Prometheus label

**Two-Transaction Type Upgrade**:
The session-locked migration split committing enum-only DDL in Transaction 1 before applying domains, tables, routines, and facets in Transaction 2. It prevents PostgreSQL `55P04` errors and bumps **Schema Type Epoch**.
_Avoid_: single-transaction enum migration, ALTER TYPE IF NOT EXISTS hack

### Documentation Portal & Governance

**A8 Boundary**:
The governance rule that keeps non-Rust toolchains out of the core Rust workspace and headless verification container.
_Avoid_: docs-in-core

**Accessible Diagram Pair**:
An animated interactive diagram delivered with a reduced-motion static fallback, keyboard-navigable steps, and a text summary.
_Avoid_: animation-only diagram, mouse-only SVG

**Canonical v3 Architecture**:
The verified server-only PostgreSQL 19 and Rust platform delivered under completed Initiative `I-2`, excluding excised v2 technologies.
_Avoid_: v2 polyglot stack, PGlite architecture

**Documentation Portal**:
The published static site and companion views presenting platform docs, architecture graphs, explainers, and infographics under one navigation shell.
_Avoid_: core runtime, v2 wiki

**Dual-Mode Graph Viewer**:
A graph or architecture view published statically for public reading and paired with an optional local refresh workflow.
_Avoid_: localhost-only docs, static-only dump

**Explainer Episode**:
An interactive walkthrough pairing step controls, animated visuals, and a **Narration Bundle** for one core platform mechanism.
_Avoid_: blog post, static slide deck

**High-Contrast Token Pair**:
Dedicated dark and light high-contrast presentation palettes inside the **Theme Token Matrix** delivering WCAG AAA text legibility.
_Avoid_: inverted theme, OS-only override

**Infographic Sheet**:
A high-contrast interactive reference visual paired with a static reduced-motion fallback and a semantic reference table.
_Avoid_: PNG poster, table-only page

**Narration Bundle**:
A paired spoken audio clip, caption track, and transcript generated from one controlled script within a fixed size budget.
_Avoid_: raw audio dump, uncaptioned clip

**Portal CI Lane**:
The dedicated verification and deployment pipeline for the **Documentation Portal**, kept separate from the **A8 Boundary**.
_Avoid_: A8 docs step

**Theme Token Matrix**:
The single semantic color contract governing portal chrome, diagrams, and companion views across Catppuccin, Archify, and high-contrast themes.
_Avoid_: per-page theme, hardcoded hex

**Unified Portal**:
A single site serving documentation, architecture diagrams, explainers, infographics, and graph viewers under one theme, navigation, and audio bar.
_Avoid_: multi-site sprawl, disconnected viewers
