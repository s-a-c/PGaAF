# sql

## Overview

PostgreSQL 19.0 SQL DDL modules defining the PGaAF Core database kernel, multi-tenant runtime primitives, `Forma`-generated consumer application schemas (`desk`, `atelier`, `b3zl`), and isolated opt-in adapter seams.

## Subdirectories & Boundaries

- `kernel`: [./kernel/README.md](./kernel/README.md) - Ordered Core DDL scripts (`01`–`05`) plus standalone upgrades in [./kernel/migrations/README.md](./kernel/migrations/README.md) covering roles, `runtime` substrate (`FORCE RLS`, discovery, error catalog, quotas, keys, offboarding, idempotency, outbox, SSE backfill), and generated `desk`, `atelier`, and `b3zl` schemas.
- `seams`: [./seams/README.md](./seams/README.md) - Opt-in optional adapter seam DDL scripts (`01_contrib_optin.sql` through `05_b3zl_vector_seam.sql`) installing `pgcrypto`, `ltree`, `pgaudit`, and `vector` (`pgvector`) in `public` plus `pg_partman` in `SCHEMA partman`, with all seam tables and functions isolated in `seam_vector` and `seam_partman` while preserving A1–A8 Core invariants.
