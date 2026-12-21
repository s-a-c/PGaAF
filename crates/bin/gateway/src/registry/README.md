# Gateway B3ZL Domain Adapter (`pgaaf-bin-gateway/src/registry`)

## Overview
Domain-specific gateway adapter submodule (`b3zl.rs`) implementing `DomainModule` for the `b3zl` schema. Bridges HTTP/MCP/Web/A2UI gateway requests to pure `pgaaf-decision-b3zl` `PureDecide` evaluations and PostgreSQL 19 `b3zl.*` routines.

## Interface
- `B3zlDomainModule` (`b3zl.rs`, `impl DomainModule`):
  - Schema & IR binding: `b3zl` (`FORMA_SCHEMA_NAME`), `FORMA_IR_SHA256`, scopes `["b3zl_viewer", "b3zl_operator"]`.
  - Command contracts: `b3zl.create_bead`, `b3zl.transition_bead`, `b3zl.clear_bead_owner`, `b3zl.link_beads`, `b3zl.schedule_warp`, `b3zl.schedule_warp_link`.
  - Query contracts: `b3zl.list_beads`, `b3zl.get_bead`, `b3zl.list_links`, `b3zl.list_warp_links`, `b3zl.search_beads`, `b3zl.list_reachable_beads`.
  - Event contracts: `b3zl.event_bead_created`, `b3zl.event_bead_transitioned`, `b3zl.event_beads_linked`.

## Invariants
- Every command deserializes typed Forma command payloads and runs pure `pgaaf-decision-b3zl` `PureDecide::decide` before invoking the corresponding `b3zl.*` PostgreSQL function.
- `b3zl.link_beads` loads current lattice edges from `b3zl.list_links()` inside the active transaction so `LinkBeads::decide` validates self-links and DAG acyclicity prior to calling `b3zl.link_beads(...)`, while explicitly bypassing `Err(B3zlError::DuplicateLink { .. })` (`b3zl.rs:228-237`) so PostgreSQL `b3zl.link_beads(...)` handles duplicate and idempotent replay semantics.
- `B3zlError` maps deterministically to SQLSTATEs via `runtime.error_catalog`: `PreconditionMismatch` → `P0009`, `DuplicateLink` → `23505`, all other errors → `P0001`.
- Domain values, PostgreSQL enums, ranges (`PgTstzRange`), and `CommandReceiptV1` are marshaled strictly through `PgDomainWire`, `PgEnumWire`, and `PgWire`, returning `TypeCacheCallError::Pg` on wire/DB errors so callers can retry stale type-cache errors.
- `b3zl.search_beads` validates `query` as `SearchQuery` and defaults `min_similarity` to `0.15`.

## Side Effects
- Executes parameterized SQL queries and routine calls against the caller-provided `tokio_postgres::Transaction` (`b3zl.*` functions).

## Verification
- Run: `cargo test -p pgaaf-bin-gateway`
