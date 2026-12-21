# infra

## Overview

Container and runtime infrastructure definitions supporting local PostgreSQL 19 execution (Core primary/standby streaming replication and optional adapter seams) for PGaAF development and conformance testing.

## Subdirectories & Boundaries

- `pg19-harness`: [./pg19-harness/README.md](./pg19-harness/README.md) - Docker Compose harnesses and container build specifications for the Core `postgres:19` + `plpgsql_check` v2.11.1 primary/standby topology and the layered optional adapter seams (`pgaudit`, `pgvector`, `pg_partman`) single-node topology.
