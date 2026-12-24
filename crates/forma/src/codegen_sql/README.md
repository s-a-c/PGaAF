# codegen_sql (`crates/forma/src/codegen_sql`)

## Overview
PostgreSQL 19.0 SQL code generator submodule of `pgaaf-forma`. Transforms a validated `FormaIR` into ordered, deterministic DDL and PL/pgSQL units: pre-commit enum/schema creation (`01_types.sql`), domains/tables/optional extensions/sidecars/partitioned ledgers/temporal FKs/views/FORCE RLS (`02_tables_rls.sql`), `BEGIN ATOMIC` queries, event markers, `SECURITY DEFINER` command and projection-writer routines, and typed `runtime.contract_metadata` / `runtime.contract_type_facets` seeds (`03_routines_metadata.sql`), plus four-phase `NOT NULL` sidecar migration scripts (`04_migrations/*.sql`).

## Interface
- `GeneratedSqlUnit` (`mod.rs`) — `{ order, path, content, pre_commit_tx }` representing one ordered SQL output unit.
- `generate_sql_units(ir: &FormaIR, package_sha256: &str) -> Vec<GeneratedSqlUnit>` (`mod.rs`) — Emits core units (`01_types.sql` with `pre_commit_tx = true`, `02_tables_rls.sql`, `03_routines_metadata.sql`) followed by four-phase sidecar migrations (`01_expand`, `02_backfill`, `03_converge`, `04_contract`).
- `bundle_core_sql(units: &[GeneratedSqlUnit], package_sha256: &str) -> String` (`mod.rs`) — Concatenates non-migration units into a single `@generated` SQL bundle with `FORMA_IR_SHA256` header.
- `bounded_pg_ident(raw: &str, tag: &str) -> String` (`helpers.rs`) — Truncates PostgreSQL identifiers exceeding 63 bytes with an 8-hex-char SHA-256 hash suffix (`_{hash8}_{tag}`).
- `temporal_fk_constraint_name(entity_name: &str, references_entity: &str, idx: usize) -> String` (`helpers.rs`) — Deterministically builds a `<= 63`-byte temporal FK constraint name (`_pfk` hash suffix when exceeding `NAMEDATALEN - 1`).
- Internal / crate-visible submodules (`pub(crate)` modules `helpers`, `routines`, and `tables` are also consumed by `crate::upgrade`):
  - `tables.rs` (`emit_tables_rls_sql`, plus `pub(crate)` `emit_entity_table`, `emit_optional_extension_table`, `emit_live_sidecar_table`, `emit_ledger_table`) — Emits `CREATE DOMAIN`, dual-key entity tables (including temporal `WITHOUT OVERLAPS` PKs, generated `VIRTUAL` columns, and aggregate heads), 1:1 optional extension tables, live `migration_staging` sidecars, range-partitioned append-only ledgers, temporal/standard FKs, indexes, `security_invoker = true` views, `runtime.ensure_tenant_instance_rls`, `MAINTAIN` grants for `pgaaf_direct_operator`, and `trg_{name}_enforce_quota` triggers on temporal tables.
  - `routines.rs` (`emit_routines_metadata_sql`, `emit_query_function`, plus `pub(crate)` `emit_contract_type_facets_sql`, `emit_projection_writer_function`, `emit_command_function`) — Emits `BEGIN ATOMIC` SQL queries (setting clamped `pg_trgm.similarity_threshold` when `trgm_threshold_param` is configured), event marker functions, `SECURITY DEFINER` command functions (`CreateWorkItem`, `AssignWorkItem`, `ReserveSlot`, and generic command dispatch), `jsonb_to_recordset` projection writers, and `runtime.contract_metadata` / `runtime.contract_task_bindings` / `runtime.contract_type_facets` seeds.
  - `commands.rs` (`emit_create_entity_function`, `emit_update_entity_function`, `emit_insert_temporal_function`) — Emits generic `SECURITY DEFINER` command routines with trusted-session checks, 7-day `runtime.command_idempotency` probe, `ON CONFLICT DO SELECT FOR UPDATE` gate, canonical `FOR UPDATE` precondition lock, structured `P0009` conflict `DETAIL`, optional `CYCLE`-safe DAG guard with `pg_advisory_xact_lock`, optional extension upsert/clear, `app.fact_payload_override` ledger append, `runtime.enforce_tenant_quota`, atomic `runtime.outbox` enqueue with `(commit_tli, commit_lsn, contract_id, channel)`, and `pg_notify` with `outbox_seq`.
  - `sidecars.rs` (`emit_sidecar_phases`) — Emits four-phase zero-NULL sidecar migrations supporting `ShadowSwap` (parity check, `INNER JOIN` backfill, `lock_timeout = '2s'` rename swap, `MAINTAIN` grants, sequence sync, FK/query rebind, and contract drop) and `VerticalExtension` (`security_invoker = true` view).
  - `helpers.rs` (`bounded_pg_ident`, `temporal_fk_constraint_name`, plus `pub(crate)` SQL formatting helpers) — Formats `pg_notify('pgaaf_domain_event', ...)` payloads with `outbox_seq`, `commit_tli`, and `commit_lsn` (`format_domain_event_notify`).

## Invariants
- `[helpers.rs:bounded_pg_ident]`, `[helpers.rs:temporal_fk_constraint_name]`: Truncates generated identifiers to 63 bytes (`NAMEDATALEN - 1`) with an 8-hex-char SHA-256 suffix.
- `[mod.rs:emit_types_sql]`: Marks `01_types.sql` as `pre_commit_tx: true` so enum DDL commits in Tx 1 before dependent DDL and routines.
- `[commands.rs:emit_create_entity_function]`, `[commands.rs:emit_update_entity_function]`, `[commands.rs:emit_insert_temporal_function]`, `[routines.rs:emit_command_function]`, `[routines.rs:emit_projection_writer_function]`: Every generated `SECURITY DEFINER` function pins `SET search_path = pg_catalog, pg_temp`, enforces `runtime.is_trusted_pooled_session()`, revokes `PUBLIC`, and grants `EXECUTE` only to `pgaaf_gateway_role`.
- `[tables.rs:emit_entity_table]`, `[tables.rs:emit_optional_extension_table]`, `[tables.rs:emit_live_sidecar_table]`, `[tables.rs:emit_ledger_table]`: Enforces `NOT NULL` columns, calls `runtime.ensure_tenant_instance_rls(...)`, and grants `MAINTAIN` to `pgaaf_direct_operator`.
- `[tables.rs:emit_entity_table]`: Attaches `trg_{name}_enforce_quota` calling `runtime.trg_enforce_temporal_insert_quota()` on every entity with `temporal_key`.
- `[commands.rs:emit_update_entity_function]`, `[routines.rs:emit_command_function]`: Executes the `command_idempotency` `ON CONFLICT DO SELECT FOR UPDATE` gate before the `FOR UPDATE` precondition lock and emits JSON `DETAIL` on `P0009`.
- `[commands.rs:emit_create_entity_function]`, `[commands.rs:emit_update_entity_function]`, `[routines.rs:emit_command_function]`: Clears `app.fact_payload_override` via `set_config(..., '', true)` immediately after reading it for ledger inserts.
- `[mod.rs:generate_sql_units]`: Emits byte-deterministic output for a given `FormaIR` and `package_sha256` without timestamps, RNG, or unordered map iteration.

## Side Effects
- None in Rust (`generate_sql_units` and `bundle_core_sql` perform pure in-memory formatting and SHA-256 hashing).
- When executed in PostgreSQL, emitted SQL mutates schemas, types, tables, triggers, functions, grants, `runtime.contract_*`, `runtime.command_idempotency`, `runtime.outbox`, and `pg_notify` channels.

## Verification
- Run: `cargo test -p pgaaf-forma`
