# Gateway Domain Adapters (`pgaaf-bin-gateway/src/registry`)

## Overview
Implements `DomainModule` adapters for the `atelier` (`atelier.rs`) and `b3zl` (`b3zl.rs`) schemas hosted by `DomainRegistry`.
Each adapter pairs pure `PureDecide` validation with PostgreSQL 19 routine calls and `ConflictContext` error mapping.

## Interface
- `AtelierDomainModule` [`atelier.rs:AtelierDomainModule`]: binds schema `atelier`, `FORMA_IR_SHA256`, and scopes `atelier_viewer`, `atelier_author`.
- Atelier commands [`atelier.rs:AtelierDomainModule::COMMANDS`]: `atelier.create_project`, `atelier.update_project_status`, `atelier.register_revision`, `atelier.publish_release`.
- Atelier queries [`atelier.rs:AtelierDomainModule::QUERIES`]: `atelier.list_projects`, `atelier.get_project`, `atelier.list_revisions`, `atelier.list_releases`, `atelier.list_ast_entities`, `atelier.list_ast_columns`, `atelier.list_ast_types`, `atelier.list_ast_operations`, `atelier.find_type_references`.
- Atelier events [`atelier.rs:AtelierDomainModule::EVENTS`]: `atelier.event_project_created`, `atelier.event_revision_registered`, `atelier.event_release_published`.
- Forma verification helpers [`atelier.rs`]: `VerifiedFormaRevision`, `verify_atelier_revision_forma`, `preview_atelier_revision_forma`.
- `B3zlDomainModule` [`b3zl.rs:B3zlDomainModule`]: binds schema `b3zl`, `FORMA_IR_SHA256`, and scopes `b3zl_viewer`, `b3zl_operator`.
- B3ZL commands [`b3zl.rs:B3zlDomainModule::COMMANDS`]: `b3zl.create_bead`, `b3zl.transition_bead`, `b3zl.clear_bead_owner`, `b3zl.link_beads`, `b3zl.schedule_warp`, `b3zl.schedule_warp_link`.
- B3ZL queries [`b3zl.rs:B3zlDomainModule::QUERIES`]: `b3zl.list_beads`, `b3zl.get_bead`, `b3zl.list_links`, `b3zl.list_warp_links`, `b3zl.search_beads`, `b3zl.list_reachable_beads`.
- B3ZL events [`b3zl.rs:B3zlDomainModule::EVENTS`]: `b3zl.event_bead_created`, `b3zl.event_bead_transitioned`, `b3zl.event_beads_linked`.

## Invariants
- Every command runs pure `PureDecide::decide` before invoking its corresponding PostgreSQL 19 function [`atelier.rs:execute_command`, `b3zl.rs:execute_command`].
- `atelier.register_revision` validates FormaIR, runs the Three-Valued Logic Linter, and checks `forma_ir_sha256` in memory before commit [`atelier.rs:verify_atelier_revision_forma`].
- Non-replayed `atelier.register_revision` commits call `atelier.project_revision_ast` inside the same transaction to materialize Read-Only Projections [`atelier.rs:execute_command`].
- `b3zl.link_beads` loads current edges from `b3zl.list_links()` before calling `LinkBeads::decide`, and delegates `DuplicateLink` handling to PostgreSQL [`b3zl.rs:execute_command`].
- `AtelierDomainModule::map_decide_err` maps `PreconditionMismatch` to `P0009` with `ConflictContext`, and other errors to `P0001` [`atelier.rs:map_decide_err`].
- `B3zlDomainModule::map_decide_err` maps `PreconditionMismatch` to `P0009`, `DuplicateLink` to `23505`, and other errors to `P0001` [`b3zl.rs:map_decide_err`].
- Both adapters marshal domains, enums, ranges, digests, and `CommandReceiptV1` through `PgDomainWire`, `PgEnumWire`, and `PgWire` [`atelier.rs`, `b3zl.rs`].
- `b3zl.search_beads` validates `query` as `SearchQuery` and defaults `min_similarity` to `0.15` [`b3zl.rs:execute_query`].

## Side Effects
- Executes parameterized SQL queries and routine calls on the caller's `tokio_postgres::Transaction` in `atelier.*` and `b3zl.*` [`atelier.rs`, `b3zl.rs`].

## Verification
- Run: `cargo test -p pgaaf-bin-gateway`
