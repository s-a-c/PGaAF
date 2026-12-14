#!/usr/bin/env bash
set -euo pipefail

export PGPASSWORD="${PGAAF_REPL_PASSWORD:-pgaaf_repl_pw}"

until pg_isready -h pg19-primary -p 5432 -U replicator >/dev/null 2>&1; do
    echo "Waiting for pg19-primary..."
    sleep 1
done

if [ ! -s "$PGDATA/PG_VERSION" ]; then
    mkdir -p "$PGDATA"
    rm -rf "${PGDATA:?}"/*
    pg_basebackup \
        -h pg19-primary \
        -p 5432 \
        -U replicator \
        -D "$PGDATA" \
        -Fp \
        -Xs \
        -R \
        -P
    chown -R postgres:postgres /var/lib/postgresql
    chmod 0700 "$PGDATA"
fi

unset PGPASSWORD
exec docker-entrypoint.sh postgres -c hot_standby=on
