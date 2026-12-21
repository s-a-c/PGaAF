# sql

## Overview

PostgreSQL 19.0 SQL DDL modules defining the PGaAF Core database kernel, multi-tenant runtime primitives, `Forma`-generated consumer application schemas (`desk`, `atelier`, `b3zl`), and isolated opt-in adapter seams.

## Subdirectories & Boundaries

- `kernel`: [./kernel/README.md](./kernel/README.md) - Ordered Core DDL scripts (`01_roles_and_extensions.sql` through `05_b3zl_app.sql`) establishing least-privilege roles, Core `contrib` + `plpgsql_check` extensions, the `FORCE RLS`-enforced `runtime` substrate (dual-path session trust, contract discovery, error catalog, 7-day range-partitioned idempotency, strict-FIFO transactional outbox, append-only ledger helpers), and the `Forma`-generated `desk`, `atelier`, and `b3zl` application schemas.
- `seams`: [./seams/README.md](./seams/README.md) - Opt-in optional adapter seam DDL scripts (`01_contrib_optin.sql` through `05_b3zl_vector_seam.sql`) installing `pgcrypto`, `ltree`, `pgaudit`, and `vector` (`pgvector`) in `public` plus `pg_partman` in `SCHEMA partman`, with all seam tables and functions isolated in `seam_vector` and `seam_partman` while preserving A1–A6 Core invariants.
