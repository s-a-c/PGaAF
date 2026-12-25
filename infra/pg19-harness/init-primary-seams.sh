#!/usr/bin/env bash
set -euo pipefail

# Optional Adapter Seams PG 19 init (S-1014, S-1029, ADR-073..075)
# pg_partman_bgw is intentionally excluded so dba-ops drives run_maintenance() +
# enforce_leaf_immutability_triggers() atomically with zero unprotected leaf window.
cat >> "$PGDATA/postgresql.conf" <<'EOF'
wal_level = replica
synchronous_commit = on
track_commit_timestamp = on
shared_preload_libraries = 'pg_stat_statements,pgaudit,auto_explain'
pg_stat_statements.track = all
pgaudit.log = 'ddl,role'
pgaudit.log_catalog = off
pgaudit.log_parameter = off
pgaudit.log_statement_once = on
pgaudit.role = 'pgaaf_pgaudit_auditor'
auto_explain.log_min_duration = '500ms'
auto_explain.log_analyze = off
auto_explain.log_parameter_max_length = 0
logging_collector = on
log_destination = 'csvlog'
log_directory = 'log'
log_filename = 'postgresql.log'
EOF
