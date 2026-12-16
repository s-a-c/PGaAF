#!/bin/bash
# Round-3 evidence probe: what does a READ ONLY transaction reject on PG 19.0?
# Scratch database only; dropped at exit. Uses the container's local socket (trust auth), no credentials.
set -u
DB=egm_r3_ro
psql_local() { docker exec -i pgaaf-pg19-primary psql -U postgres -X -q "$@"; }
cleanup() { psql_local -d postgres -c "DROP DATABASE IF EXISTS $DB;" >/dev/null 2>&1
  echo "--- cleanup check (scratch DB left, expect 0): $(docker exec pgaaf-pg19-primary psql -U postgres -Atc "SELECT count(*) FROM pg_database WHERE datname='$DB'" 2>&1)"; }
trap cleanup EXIT
echo "server: $(docker exec pgaaf-pg19-primary psql -U postgres -Atc "SHOW server_version")"
psql_local -d postgres -c "CREATE DATABASE $DB;" >/dev/null && echo "created $DB"
echo "gateway execute_query opens its transaction with .read_only(true) (crates/bin/gateway/src/backend.rs:412-436)."
for q in \
  "WITH d AS (INSERT INTO t VALUES (1) RETURNING *) SELECT * FROM d" \
  "WITH d AS (UPDATE t SET a = 2 RETURNING *) SELECT * FROM d" \
  "SELECT 1 INTO t2" \
  "SELECT * FROM t FOR UPDATE" \
  "SELECT pg_sleep(0)" \
  "SELECT count(*) FROM t"; do
  out=$(psql_local -d "$DB" -c "CREATE TABLE IF NOT EXISTS t (a int); TRUNCATE t;" -c "BEGIN TRANSACTION READ ONLY;" -c "$q;" -c "ROLLBACK;" 2>&1)
  if echo "$out" | grep -q "ERROR"; then
    echo "  REJECTED  $q  =>  $(echo "$out" | grep -m1 ERROR | cut -c1-110)"
  else
    echo "  ALLOWED   $q"
  fi
done
echo "=== end of probe ==="
