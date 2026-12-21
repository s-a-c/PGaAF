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
  - `tables.rs` (`emit_tables_rls_sql`, plus `pub(crate)` `emit_entity_table`, `emit_optional_extension_table`, `emit_live_sidecar_table`, `emit_ledger_table`) — Emits `CREATE DOMAIN`, dual-key entity tables (including temporal `WITHOUT OVERLAPS` PKs, generated `VIRTUAL` columns, aggregate heads), 1:1 optional extension tables, live `migration_staging` sidecars, range-partitioned append-only ledgers, temporal/standard FKs, indexes, `security_invoker = true` views, `runtime.ensure_tenant_instance_rls`, and role grants.
  - `routines.rs` (`emit_routines_metadata_sql`, `emit_query_function`, plus `pub(crate)` `emit_contract_type_facets_sql`, `emit_projection_writer_function`, `emit_command_function`) — Emits `BEGIN ATOMIC` SQL queries, event marker functions, `SECURITY DEFINER` command functions (`CreateWorkItem`, `AssignWorkItem`, `ReserveSlot`, plus generic command dispatch), `jsonb_to_recordset` projection writers, and `runtime.contract_metadata` / `runtime.contract_task_bindings` / `runtime.contract_type_facets` seeds.
  - `commands.rs` (`emit_create_entity_function`, `emit_update_entity_function`, `emit_insert_temporal_function`) — Emits generic `SECURITY DEFINER` command routines with trusted-session checks, 7-day rolling `runtime.command_idempotency` probe + `ON CONFLICT DO SELECT FOR UPDATE` gate, canonical `FOR UPDATE` precondition lock, optional `CYCLE`-safe DAG guard with `pg_advisory_xact_lock`, optional extension upsert/clear, ledger append, atomic `runtime.outbox` enqueue, and `pg_notify`.
  - `sidecars.rs` (`emit_sidecar_phases`) — Emits four-phase zero-NULL sidecar migrations supporting `ShadowSwap` (parity check, `INNER JOIN` backfill, `lock_timeout = '2s'` rename swap, sequence sync, FK/query rebind, contract drop) and `VerticalExtension` (`security_invoker = true` view).

## Invariants
- All generated identifiers stay within PostgreSQL's 63-byte `NAMEDATALEN - 1` limit via SHA-256-suffixed truncation (`bounded_pg_ident`, `temporal_fk_constraint_name`).
- `01_types.sql` is marked `pre_commit_tx: true` so `CREATE TYPE ... AS ENUM` and `ALTER TYPE ... ADD VALUE IF NOT EXISTS` commit in Tx 1 before dependent DDL/routines (`0526` §7.4).
- Every generated `SECURITY DEFINER` function pins `SET search_path = pg_catalog, pg_temp`, enforces `runtime.is_trusted_pooled_session()`, revokes `PUBLIC`, and grants `EXECUTE` only to `pgaaf_gateway_role`.
- Every entity, optional extension, live sidecar, and ledger table enforces `NOT NULL` columns and calls `runtime.ensure_tenant_instance_rls(...)`.
- Generated `UpdateEntity` and `AssignWorkItem` routines execute the `command_idempotency` `ON CONFLICT DO SELECT FOR UPDATE` gate before acquiring the `FOR UPDATE` precondition lock (`0504` §6.2).
- Output is byte-deterministic for a given `FormaIR` and `package_sha256` (no timestamps, RNG, or unordered map iteration).

## Side Effects
- None in Rust; this module performs pure in-memory string formatting and SHA-256 hashing. (The emitted SQL, when executed against PostgreSQL, mutates schemas, types, tables, functions, grants, and runtime metadata.)

## Verification
- Run: `cargo test -p pgaaf-forma`
