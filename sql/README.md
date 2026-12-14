# sql

## Overview

PostgreSQL 19 SQL DDL modules defining the PGaAF database kernel, multi-tenant runtime primitives, and the LedgerDesk reference domain schema.

## Subdirectories & Boundaries

- `kernel`: [./kernel/README.md](./kernel/README.md) - Ordered DDL scripts (`01_roles_and_extensions.sql`, `02_runtime_schema.sql`, `03_ledgerdesk_reference.sql`) establishing least-privilege roles, `btree_gist`/`plpgsql_check` extensions, the RLS-enforced `runtime` substrate (session trust, contract discovery, error catalog, hash-partitioned idempotency, transactional outbox, append-only ledger helpers), and the `desk`/`migration_staging` LedgerDesk reference schema.
