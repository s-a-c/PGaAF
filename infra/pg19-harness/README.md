# pg19-harness

## Overview

Docker Compose harnesses and container build specifications for local PostgreSQL 19 runtime environments used by PGaAF:
1. Core two-node primary/standby streaming replication (`docker-compose.yml` + `Dockerfile.pg19`) with `plpgsql_check` and `pg_stat_statements`.
2. Layered optional adapter seams single-node topology (`docker-compose.seams.yml` + `Dockerfile.pg19-seams`) with pinned `pgaudit`, `pgvector`, and `pg_partman` extensions.
3. Dedicated three-node failover chaos topology (`docker-compose.chaos.yml`) with one primary and two hot standbys.
4. Point-in-time recovery drill topology (`docker-compose.pitr.yml`) with WAL archiving on the primary and a profiled restore container.
5. Isolated `GPL-2.0+` PostGIS 3.7.1 single-node topology (`docker-compose.postgis.yml` + `Dockerfile.pg19-postgis`, `ADR-076`), layered strictly onto Core `Dockerfile.pg19` and separate from permissive `Dockerfile.pg19-seams`.

## Interface

- `[Dockerfile.pg19:FROM]` Base image `postgres:19` with `plpgsql_check` v2.11.1 compiled via `USE_PGXS=1` against `postgresql-server-dev-19`.
- `[Dockerfile.pg19-seams:FROM]` Layered image built from `ARG PGAAF_BASE_IMAGE=pgaaf/postgres19-plpgsql-check:19.0-2.11.1`, adding `pgaudit` (`19.0`), `pgvector` (`1.0.0`, compiled with `OPTFLAGS=""`), and `pg_partman` (`5.5.1`) via `USE_PGXS=1` with SHA-256 verification (configurable build ARGs: `PGAUDIT_VERSION`, `PGAUDIT_SHA256`, `PGVECTOR_VERSION`, `PGVECTOR_SHA256`, `PG_PARTMAN_VERSION`, `PG_PARTMAN_SHA256`).
- `[Dockerfile.pg19-postgis:FROM]` Isolated `GPL-2.0+` image built from `ARG PGAAF_BASE_IMAGE=pgaaf/postgres19-plpgsql-check:19.0-2.11.1`, compiling source-pinned `postgis-3.7.1` (`--without-raster --without-topology --without-sfcgal`, SHA-256 verified) without modifying Core or permissive Wave 1 seams.
- `[docker-compose.postgis.yml:services.pg19-postgis]` Single-node isolated PostGIS service (`container_name: pgaaf-pg19-postgis`, image `${PGAAF_PG19_POSTGIS_IMAGE:-pgaaf/postgres19-postgis:19.0-3.7.1}`, port `${PGAAF_POSTGIS_PORT:-55435}:5432`, mounts `./init-primary-postgis.sh:ro` and `pg19_postgis_data:/var/lib/postgresql`).
- `[docker-compose.yml:services.pg19-primary]` Primary database service (`container_name: pgaaf-pg19-primary`, image `${PGAAF_PG19_IMAGE:-pgaaf/postgres19-plpgsql-check:19.0-2.11.1}`, port `${PGAAF_PRIMARY_PORT:-55432}:5432`).
- `[docker-compose.yml:services.pg19-primary.environment]` Environment variables: `POSTGRES_USER=postgres`, `POSTGRES_PASSWORD=${PGAAF_PG_PASSWORD:-pgaaf_test_pw}`, `POSTGRES_DB=postgres`, `PGAAF_REPL_PASSWORD=${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}`.
- `[docker-compose.yml:services.pg19-primary.volumes]` Mounts `./init-primary.sh:/docker-entrypoint-initdb.d/01-replication.sh:ro` and named volume `pg19_primary_data:/var/lib/postgresql`.
- `[docker-compose.yml:services.pg19-standby]` Hot-standby database service (`container_name: pgaaf-pg19-standby`, image `${PGAAF_PG19_IMAGE:-pgaaf/postgres19-plpgsql-check:19.0-2.11.1}`, port `${PGAAF_STANDBY_PORT:-55433}:5432`, entrypoint `["/bin/bash", "/usr/local/bin/start-standby.sh"]`).
- `[docker-compose.yml:services.pg19-standby.environment]` Environment variables: `POSTGRES_USER=postgres`, `POSTGRES_PASSWORD=${PGAAF_PG_PASSWORD:-pgaaf_test_pw}`, `PGAAF_REPL_PASSWORD=${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}`.
- `[docker-compose.yml:services.pg19-standby.volumes]` Mounts `./start-standby.sh:/usr/local/bin/start-standby.sh:ro` and named volume `pg19_standby_data:/var/lib/postgresql`.
- `[docker-compose.yml:volumes]` Named Docker volumes: `pg19_primary_data`, `pg19_standby_data`.
- `[docker-compose.seams.yml:services.pg19-seams]` Single-node optional adapter seams database service (`container_name: pgaaf-pg19-seams`, image `${PGAAF_PG19_SEAMS_IMAGE:-pgaaf/postgres19-seams:19.0-wave1}`, port `${PGAAF_SEAMS_PORT:-55434}:5432`).
- `[docker-compose.seams.yml:services.pg19-seams.environment]` Environment variables: `POSTGRES_USER=postgres`, `POSTGRES_PASSWORD=${PGAAF_PG_PASSWORD:-pgaaf_test_pw}`, `POSTGRES_DB=postgres`.
- `[docker-compose.seams.yml:services.pg19-seams.volumes]` Mounts `./init-primary-seams.sh:/docker-entrypoint-initdb.d/01-seams.sh:ro` and named volume `pg19_seams_data:/var/lib/postgresql`.
- `[docker-compose.seams.yml:volumes]` Named Docker volume: `pg19_seams_data`.
- `[docker-compose.chaos.yml:services.pg19-primary]` Chaos primary service (`container_name: pgaaf-chaos-pg19-primary`, port `${PGAAF_CHAOS_PRIMARY_PORT:-55442}:5432`, command `postgres -c wal_keep_size=128MB`).
- `[docker-compose.chaos.yml:services.pg19-standby-1]` First chaos standby service (`container_name: pgaaf-chaos-pg19-standby-1`, port `${PGAAF_CHAOS_STANDBY1_PORT:-55443}:5432`, entrypoint `/usr/local/bin/start-standby.sh`).
- `[docker-compose.chaos.yml:services.pg19-standby-2]` Second chaos standby service (`container_name: pgaaf-chaos-pg19-standby-2`, port `${PGAAF_CHAOS_STANDBY2_PORT:-55444}:5432`, entrypoint `/usr/local/bin/start-standby.sh`).
- `[docker-compose.chaos.yml:volumes]` Named Docker volumes: `pg19_chaos_primary_data`, `pg19_chaos_standby1_data`, `pg19_chaos_standby2_data`.
- `[docker-compose.pitr.yml:services.pg19-pitr-primary]` PITR primary service (`container_name: pgaaf-pitr-pg19-primary`, port `${PGAAF_PITR_PRIMARY_PORT:-55452}:5432`, command `postgres -c wal_keep_size=128MB`).
- `[docker-compose.pitr.yml:services.pg19-pitr-primary.volumes]` Mounts `./init-primary-pitr.sh:ro`, `pg19_pitr_primary_data`, and `${PGAAF_PITR_ARCHIVE_DIR:-pg19_pitr_wal_archive}:/var/lib/postgresql/wal_archive`.
- `[docker-compose.pitr.yml:services.pg19-pitr-restore]` Restore service under profile `restore` (`container_name: pgaaf-pitr-pg19-restore`, port `${PGAAF_PITR_RESTORE_PORT:-55453}:5432`, env `PGAAF_RESTORE_POINT`).
- `[docker-compose.pitr.yml:services.pg19-pitr-restore.volumes]` Mounts `${PGAAF_PITR_BACKUP_DIR:-pg19_pitr_backup}:/pitr-backup:ro` and `${PGAAF_PITR_ARCHIVE_DIR:-pg19_pitr_wal_archive}:/pitr-wal:ro`.
- `[docker-compose.pitr.yml:volumes]` Named Docker volumes: `pg19_pitr_primary_data`, `pg19_pitr_wal_archive`, `pg19_pitr_backup`.
- `[init-primary.sh:CREATE ROLE replicator]` Creates replication role `replicator` (`WITH REPLICATION LOGIN PASSWORD`) using `PGAAF_REPL_PASSWORD` (default `pgaaf_repl_pw`).
- `[init-primary.sh:postgresql.conf]` Primary PostgreSQL flags: `wal_level = replica`, `max_wal_senders = 10`, `max_replication_slots = 10`, `hot_standby = on`, `synchronous_commit = on`, `track_commit_timestamp = on`, `shared_preload_libraries = 'pg_stat_statements'`, `pg_stat_statements.track = all`.
- `[init-primary.sh:pg_hba.conf]` Replication HBA rules: `host replication replicator 0.0.0.0/0 scram-sha-256` and `host replication replicator ::/0 scram-sha-256`.
- `[init-primary-pitr.sh:CREATE ROLE replicator]` Creates replication role `replicator` using `PGAAF_REPL_PASSWORD` (default `pgaaf_repl_pw`) and checks `/var/lib/postgresql/wal_archive` writability.
- `[init-primary-pitr.sh:postgresql.conf]` Sets `archive_mode = on`, `archive_command` copying WAL segments into `/var/lib/postgresql/wal_archive`, `archive_timeout = 15`, replication flags, and `pg_stat_statements`.
- `[init-primary-pitr.sh:pg_hba.conf]` Allows IPv4 and IPv6 `scram-sha-256` replication connections for roles `replicator` and `postgres`.
- `[init-primary-seams.sh:postgresql.conf]` Seams PostgreSQL flags: `wal_level = replica`, `synchronous_commit = on`, `track_commit_timestamp = on`, `shared_preload_libraries = 'pg_stat_statements,pgaudit,auto_explain'`, `pg_stat_statements.track = all`, `pgaudit.log = 'ddl,role'`, `pgaudit.log_catalog = off`, `pgaudit.log_parameter = off`, `pgaudit.log_statement_once = on`, `pgaudit.role = 'pgaaf_pgaudit_auditor'`, `auto_explain.log_min_duration = '500ms'`, `auto_explain.log_analyze = off`, `auto_explain.log_parameter_max_length = 0`, `logging_collector = on`, `log_destination = 'csvlog'` (`pg_partman_bgw` intentionally excluded per `ADR-073`).
- `[init-primary-postgis.sh:postgresql.conf]` PostGIS PostgreSQL flags: Core baseline only (`wal_level = replica`, `synchronous_commit = on`, `track_commit_timestamp = on`, `shared_preload_libraries = 'pg_stat_statements'`, `pg_stat_statements.track = all`).
- `[start-standby.sh:exec]` Standby entrypoint reading `PGAAF_REPL_PASSWORD` (default `pgaaf_repl_pw`) and `PGDATA`, invoking `docker-entrypoint.sh postgres -c hot_standby=on`.

## Invariants

- `[Dockerfile.pg19]` Default image remains strictly Core-only (`postgres:19` + `plpgsql_check`). Optional third-party extensions live exclusively in `Dockerfile.pg19-seams`.
- `[Dockerfile.pg19-seams:sha256sum]` Every downloaded third-party extension tarball (`pgaudit`, `pgvector`, `pg_partman`) must match its pinned SHA-256 digest before extraction and compilation (`set -eux`).
- `[docker-compose.yml:services.pg19-primary.healthcheck]` `pg19-primary` is healthy only when `pg_isready -U postgres -d postgres` succeeds (`interval: 2s`, `timeout: 3s`, `retries: 30`).
- `[docker-compose.yml:services.pg19-standby.depends_on]` `pg19-standby` starts only after `pg19-primary` satisfies `condition: service_healthy`.
- `[docker-compose.yml:services.pg19-standby.healthcheck]` `pg19-standby` is healthy only when `pg_isready -U postgres -d postgres` succeeds and `SELECT pg_is_in_recovery()` returns `'t'` (`interval: 2s`, `timeout: 3s`, `retries: 30`).
- `[docker-compose.seams.yml:services.pg19-seams.healthcheck]` `pg19-seams` is healthy only when `pg_isready -U postgres -d postgres` succeeds (`interval: 2s`, `timeout: 3s`, `retries: 30`).
- `[docker-compose.chaos.yml:services.pg19-standby-1.depends_on / pg19-standby-2.depends_on]` Both chaos standbys start only after `pg19-primary` reports `condition: service_healthy`.
- `[docker-compose.chaos.yml:services.pg19-standby-1.healthcheck / pg19-standby-2.healthcheck]` Each chaos standby requires `pg_isready` success and `SELECT pg_is_in_recovery()` equal to `'t'`.
- `[docker-compose.pitr.yml:services.pg19-pitr-restore.profiles]` Restore container starts only when the caller activates profile `restore`.
- `[docker-compose.pitr.yml:services.pg19-pitr-restore.healthcheck]` Restore container is healthy only when `pg_isready` succeeds and `SELECT pg_is_in_recovery()` returns `'f'`.
- `[docker-compose.pitr.yml:services.pg19-pitr-restore.volumes]` Backup and WAL archive mounts on the restore container are read-only (`:ro`).
- `[docker-compose.yml / docker-compose.seams.yml / docker-compose.chaos.yml / docker-compose.pitr.yml:volumes]` Init and entrypoint scripts are mounted read-only (`:ro`).
- `[init-primary.sh / init-primary-seams.sh / init-primary-pitr.sh / start-standby.sh:set]` Shell strict mode `set -euo pipefail` stops execution on any shell or SQL failure.
- `[start-standby.sh:pg_isready]` Standby blocks in a 1-second polling loop until `pg_isready -h pg19-primary -p 5432 -U replicator` succeeds.
- `[start-standby.sh:PG_VERSION]` Basebackup initialization executes only when `$PGDATA/PG_VERSION` is absent or empty (`[ ! -s "$PGDATA/PG_VERSION" ]`).
- `[start-standby.sh:rm]` Guarded expansion `${PGDATA:?}` requires `PGDATA` to be set and non-empty before clearing directory contents.
- `[start-standby.sh:chmod]` After basebackup, `$PGDATA` permissions are enforced to `0700` and `/var/lib/postgresql` ownership to `postgres:postgres`.
- `[start-standby.sh:unset PGPASSWORD]` `PGPASSWORD` is unset before `exec` hands off to `docker-entrypoint.sh`.

## Side Effects

- `[Dockerfile.pg19:RUN]` Runs `apt-get update` and installs `build-essential`, `ca-certificates`, `curl`, and `postgresql-server-dev-19`. Downloads `plpgsql_check` v2.11.1 over HTTPS from `github.com`, extracts to `/tmp`, compiles and installs via `make USE_PGXS=1 install`, and removes `/tmp/plpgsql_check-2.11.1` and `/var/lib/apt/lists/*`.
- `[Dockerfile.pg19-seams:RUN]` Runs `apt-get update` and installs `build-essential`, `ca-certificates`, `curl`, `libkrb5-dev`, `libssl-dev`, and `postgresql-server-dev-19`. Downloads, SHA-256 verifies, compiles, and installs `pgaudit` 19.0, `pgvector` 1.0.0, and `pg_partman` 5.5.1 from `github.com`, then removes `/tmp/seams-build` and `/var/lib/apt/lists/*`.
- `[init-primary.sh:CREATE ROLE replicator]` Creates the `replicator` role in the primary PostgreSQL cluster.
- `[init-primary.sh:postgresql.conf]` Appends replication, commit-timestamp, and `pg_stat_statements` parameters to `$PGDATA/postgresql.conf`.
- `[init-primary.sh:pg_hba.conf]` Appends IPv4 (`0.0.0.0/0`) and IPv6 (`::/0`) `scram-sha-256` replication entries for `replicator` to `$PGDATA/pg_hba.conf`.
- `[init-primary-pitr.sh:mkdir]` Creates `/var/lib/postgresql/wal_archive` and attempts `chmod 0777` before checking write access.
- `[init-primary-pitr.sh:CREATE ROLE replicator]` Creates role `replicator` and appends archive, replication, and `pg_stat_statements` settings to `$PGDATA/postgresql.conf` and `$PGDATA/pg_hba.conf`.
- `[docker-compose.pitr.yml:services.pg19-pitr-restore.entrypoint]` Copies `/pitr-backup` to `/tmp/pgdata-restore`, creates `recovery.signal`, appends recovery settings to `postgresql.auto.conf`, and starts `postgres`.
- `[init-primary-seams.sh:postgresql.conf]` Appends replication, `pg_stat_statements`, `pgaudit`, and `pg_partman_bgw` parameters to `$PGDATA/postgresql.conf`.
- `[start-standby.sh:pg_isready]` Writes `"Waiting for pg19-primary..."` to stdout every second while the primary is not yet ready.
- `[start-standby.sh:mkdir]` Creates `$PGDATA` and deletes all files under `$PGDATA/*` when `$PGDATA/PG_VERSION` is missing or empty.
- `[start-standby.sh:pg_basebackup]` Streams a plain-format base backup (`-Fp -Xs -R -P`) from `pg19-primary:5432` as `replicator` into `$PGDATA` and writes standby replication configuration (`-R`).
- `[start-standby.sh:chown]` Recursively changes ownership of `/var/lib/postgresql` to `postgres:postgres` and sets mode `0700` on `$PGDATA`.
- `[start-standby.sh:exec]` Replaces the shell process with `docker-entrypoint.sh postgres -c hot_standby=on`.

## Verification

- Run: `docker compose -f infra/pg19-harness/docker-compose.yml config`
- Run: `docker compose -f infra/pg19-harness/docker-compose.seams.yml config`
- Run: `docker compose -f infra/pg19-harness/docker-compose.postgis.yml config`
- Run: `docker compose -f infra/pg19-harness/docker-compose.chaos.yml config`
- Run: `docker compose -f infra/pg19-harness/docker-compose.pitr.yml config`
- Run: `./scripts/local-ci.sh --lane pg19`
- Run: `./scripts/local-ci.sh --lane seams`
- Run: `./scripts/local-ci.sh --lane postgis`
- Run: `./scripts/local-ci.sh --lane chaos`
- Run: `./scripts/local-ci.sh --lane pitr`
