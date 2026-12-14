# infra

## Overview

Container and runtime infrastructure definitions supporting local PostgreSQL 19 primary/standby execution and conformance testing for PGaAF.

## Subdirectories & Boundaries

- `pg19-harness`: [./pg19-harness/README.md](./pg19-harness/README.md) - Docker Compose harness and `postgres:19` + `plpgsql_check` v2.11.1 image build providing a primary/standby streaming-replication topology with healthchecks and bootstrap scripts.
