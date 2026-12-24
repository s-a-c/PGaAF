# infra

## Overview

Container definitions for local PostgreSQL 19 test environments, covering replication, optional adapter seams, failover chaos, and PITR drills.

## Subdirectories & Boundaries

- `pg19-harness`: [./pg19-harness/README.md](./pg19-harness/README.md) - Docker Compose harnesses and Dockerfiles for Core replication, optional seams (`pgaudit`, `pgvector`, `pg_partman`), three-node chaos failover, and PITR backup/restore drills.
