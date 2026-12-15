#!/usr/bin/env bash
set -euo pipefail

# Optional Adapter Seams PG 19 init (S-1014)
cat >> "$PGDATA/postgresql.conf" <<'EOF'
wal_level = replica
synchronous_commit = on
track_commit_timestamp = on
shared_preload_libraries = 'pg_stat_statements,pgaudit,pg_partman_bgw'
pg_stat_statements.track = all
pgaudit.log = 'ddl,role'
pgaudit.log_catalog = off
pg_partman_bgw.interval = 3600
pg_partman_bgw.role = 'pgaaf_migration_owner'
pg_partman_bgw.dbname = 'postgres'
EOF
