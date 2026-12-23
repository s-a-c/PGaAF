#!/usr/bin/env bash
set -euo pipefail

REPL_PW="${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}"

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<-EOSQL
    CREATE ROLE replicator WITH REPLICATION LOGIN PASSWORD '${REPL_PW}';
EOSQL

mkdir -p /var/lib/postgresql/wal_archive
chmod 0777 /var/lib/postgresql/wal_archive 2>/dev/null || true
[ -w /var/lib/postgresql/wal_archive ] || { echo "wal_archive is not writable by $(id)" >&2; exit 1; }

cat >> "$PGDATA/postgresql.conf" <<'EOF'
wal_level = replica
archive_mode = on
archive_command = 'test ! -f /var/lib/postgresql/wal_archive/%f && cp %p /var/lib/postgresql/wal_archive/%f && chmod 0644 /var/lib/postgresql/wal_archive/%f'
archive_timeout = 15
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
host replication postgres 0.0.0.0/0 scram-sha-256
host replication postgres ::/0 scram-sha-256
EOF
