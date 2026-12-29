# Episode 7: Atelier Self-Upgrade and Expand/Contract Migrations

## Step 1: Commit enum additions in Transaction 1

PostgreSQL forbids use of new enum values inside the same transaction. Forma therefore commits 01_types.sql first by itself. Compatibility reports compare old and new FormaIR before any DDL runs.

## Step 2: Apply facets and bump schema_type_epoch

Transaction 2 installs tables, functions, and contract facets. It then increments runtime.schema_type_epoch. Clients detect the new epoch and get fresh discover_surface metadata.

## Step 3: Expand with a 1:1 NOT NULL sidecar table

When a new column lacks a static default, Forma creates a sidecar table. The sidecar lives in migration_staging with a 1:1 primary key. Staging tables hold zero nullable columns and need zero CI allowlists.

## Step 4: Backfill with dual-write parity

Atelier updates both the primary row and the sidecar row on each write. Backfill workers copy historical keys in bounded batches. Queries never use LEFT JOIN reads against unbackfilled rows.

## Step 5: Cutover, drop staging, and reclaim space

After 100 percent of rows converge, Forma promotes the extension and removes staging. Operators then run REPACK CONCURRENTLY to reclaim table space. Every remaining table keeps ENABLE and FORCE ROW LEVEL SECURITY.
