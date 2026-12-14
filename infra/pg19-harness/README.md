# pg19-harness

## Overview

Docker Compose harness and container build specification for a two-node PostgreSQL 19 primary/standby streaming-replication topology with the `plpgsql_check` extension preinstalled. Provides the local database runtime environment against which the PGaAF SQL kernel and conformance suite execute.

## Interface

- `[Dockerfile.pg19:FROM]` Base image `postgres:19` with `plpgsql_check` v2.11.1 compiled via `USE_PGXS=1` against `postgresql-server-dev-19`.
- `[docker-compose.yml:services.pg19-primary]` Primary database service (`container_name: pgaaf-pg19-primary`, image `${PGAAF_PG19_IMAGE:-pgaaf/postgres19-plpgsql-check:19.0-2.11.1}`, port `${PGAAF_PRIMARY_PORT:-55432}:5432`).
- `[docker-compose.yml:services.pg19-primary.environment]` Environment variables: `POSTGRES_USER=postgres`, `POSTGRES_PASSWORD=${PGAAF_PG_PASSWORD:-pgaaf_test_pw}`, `POSTGRES_DB=postgres`, `PGAAF_REPL_PASSWORD=${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}`.
- `[docker-compose.yml:services.pg19-primary.volumes]` Mounts `./init-primary.sh:/docker-entrypoint-initdb.d/01-replication.sh:ro` and named volume `pg19_primary_data:/var/lib/postgresql`.
- `[docker-compose.yml:services.pg19-standby]` Hot-standby database service (`container_name: pgaaf-pg19-standby`, image `${PGAAF_PG19_IMAGE:-pgaaf/postgres19-plpgsql-check:19.0-2.11.1}`, port `${PGAAF_STANDBY_PORT:-55433}:5432`, entrypoint `["/bin/bash", "/usr/local/bin/start-standby.sh"]`).
- `[docker-compose.yml:services.pg19-standby.environment]` Environment variables: `POSTGRES_USER=postgres`, `POSTGRES_PASSWORD=${PGAAF_PG_PASSWORD:-pgaaf_test_pw}`, `PGAAF_REPL_PASSWORD=${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}`.
- `[docker-compose.yml:services.pg19-standby.volumes]` Mounts `./start-standby.sh:/usr/local/bin/start-standby.sh:ro` and named volume `pg19_standby_data:/var/lib/postgresql`.
- `[docker-compose.yml:volumes]` Named Docker volumes: `pg19_primary_data`, `pg19_standby_data`.
- `[init-primary.sh:CREATE ROLE replicator]` Creates replication role `replicator` (`WITH REPLICATION LOGIN PASSWORD`) using `PGAAF_REPL_PASSWORD` (default `pgaaf_repl_pw`).
- `[init-primary.sh:postgresql.conf]` Primary PostgreSQL flags: `wal_level = replica`, `max_wal_senders = 10`, `max_replication_slots = 10`, `hot_standby = on`, `synchronous_commit = on`, `track_commit_timestamp = on`.
- `[init-primary.sh:pg_hba.conf]` Replication HBA rules: `host replication replicator 0.0.0.0/0 scram-sha-256` and `host replication replicator ::/0 scram-sha-256`.
- `[start-standby.sh:exec]` Standby entrypoint reading `PGAAF_REPL_PASSWORD` (default `pgaaf_repl_pw`) and `PGDATA`, invoking `docker-entrypoint.sh postgres -c hot_standby=on`.

## Invariants

- `[docker-compose.yml:services.pg19-primary.healthcheck]` `pg19-primary` is healthy only when `pg_isready -U postgres -d postgres` succeeds (`interval: 2s`, `timeout: 3s`, `retries: 30`).
- `[docker-compose.yml:services.pg19-standby.depends_on]` `pg19-standby` starts only after `pg19-primary` satisfies `condition: service_healthy`.
- `[docker-compose.yml:services.pg19-standby.healthcheck]` `pg19-standby` is healthy only when `pg_isready -U postgres -d postgres` succeeds and `SELECT pg_is_in_recovery()` returns `'t'` (`interval: 2s`, `timeout: 3s`, `retries: 30`).
- `[docker-compose.yml:services.pg19-primary.volumes]` `./init-primary.sh` is mounted read-only (`:ro`).
- `[docker-compose.yml:services.pg19-standby.volumes]` `./start-standby.sh` is mounted read-only (`:ro`).
- `[init-primary.sh:set]` Shell strict mode `set -euo pipefail` and `[init-primary.sh:psql]` `-v ON_ERROR_STOP=1` halt initialization on any shell or SQL failure.
- `[start-standby.sh:set]` Shell strict mode `set -euo pipefail` is active throughout standby bootstrap.
- `[start-standby.sh:pg_isready]` Standby blocks in a 1-second polling loop until `pg_isready -h pg19-primary -p 5432 -U replicator` succeeds.
- `[start-standby.sh:PG_VERSION]` Basebackup initialization executes only when `$PGDATA/PG_VERSION` is absent or empty (`[ ! -s "$PGDATA/PG_VERSION" ]`).
- `[start-standby.sh:rm]` Guarded expansion `${PGDATA:?}` requires `PGDATA` to be set and non-empty before clearing directory contents.
- `[start-standby.sh:chmod]` After basebackup, `$PGDATA` permissions are enforced to `0700` and `/var/lib/postgresql` ownership to `postgres:postgres`.
- `[start-standby.sh:unset PGPASSWORD]` `PGPASSWORD` is unset before `exec` hands off to `docker-entrypoint.sh`.

## Side Effects

- `[Dockerfile.pg19:RUN]` Runs `apt-get update` and installs `build-essential`, `ca-certificates`, `curl`, and `postgresql-server-dev-19`; downloads `plpgsql_check` v2.11.1 over HTTPS from `github.com`, extracts to `/tmp`, compiles and installs via `make USE_PGXS=1 install`, and removes `/tmp/plpgsql_check-2.11.1` and `/var/lib/apt/lists/*`.
- `[init-primary.sh:CREATE ROLE replicator]` Creates the `replicator` role in the primary PostgreSQL cluster.
- `[init-primary.sh:postgresql.conf]` Appends replication and commit-timestamp parameters to `$PGDATA/postgresql.conf`.
- `[init-primary.sh:pg_hba.conf]` Appends IPv4 (`0.0.0.0/0`) and IPv6 (`::/0`) `scram-sha-256` replication entries for `replicator` to `$PGDATA/pg_hba.conf`.
- `[start-standby.sh:pg_isready]` Writes `"Waiting for pg19-primary..."` to stdout every second while the primary is not yet ready.
- `[start-standby.sh:mkdir]` Creates `$PGDATA` and deletes all files under `$PGDATA/*` when `$PGDATA/PG_VERSION` is missing or empty.
- `[start-standby.sh:pg_basebackup]` Streams a plain-format base backup (`-Fp -Xs -R -P`) from `pg19-primary:5432` as `replicator` into `$PGDATA` and writes standby replication configuration (`-R`).
- `[start-standby.sh:chown]` Recursively changes ownership of `/var/lib/postgresql` to `postgres:postgres` and sets mode `0700` on `$PGDATA`.
- `[start-standby.sh:exec]` Replaces the shell process with `docker-entrypoint.sh postgres -c hot_standby=on`.

## Verification

- Run: `cargo test -p pgaaf-conformance`
