#!/usr/bin/env bash
set -euo pipefail

REPL_PW="${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}"

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<-EOSQL
    CREATE ROLE replicator WITH REPLICATION LOGIN PASSWORD '${REPL_PW}';
EOSQL

cat >> "$PGDATA/postgresql.conf" <<'EOF'
wal_level = replica
max_wal_senders = 10
max_replication_slots = 10
hot_standby = on
synchronous_commit = on
track_commit_timestamp = on
shared_preload_libraries = 'pg_stat_statements'
pg_stat_statements.track = all
EOF

cat >> "$PGDATA/pg_hba.conf" <<'EOF'
host replication replicator 0.0.0.0/0 scram-sha-256
host replication replicator ::/0 scram-sha-256
EOF
