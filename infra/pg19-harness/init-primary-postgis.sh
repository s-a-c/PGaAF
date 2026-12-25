#!/usr/bin/env bash
set -euo pipefail

# Isolated GPL-2.0+ PostGIS 3.7.1 PG 19 init (S-1029, ADR-076)
# Keeps Core baseline preloads only — zero third-party shared_preload_libraries.
cat >> "$PGDATA/postgresql.conf" <<'EOF'
wal_level = replica
synchronous_commit = on
track_commit_timestamp = on
shared_preload_libraries = 'pg_stat_statements'
pg_stat_statements.track = all
EOF
