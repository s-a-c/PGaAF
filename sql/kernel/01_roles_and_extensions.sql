-- PGaAF PG 19.0 Kernel Baseline: Roles and Extensions
-- Target: PostgreSQL 19.0 with btree_gist and plpgsql_check

CREATE EXTENSION IF NOT EXISTS btree_gist;
CREATE EXTENSION IF NOT EXISTS plpgsql_check;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_migration_owner') THEN
        CREATE ROLE pgaaf_migration_owner NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_kernel_exec') THEN
        CREATE ROLE pgaaf_kernel_exec NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_gateway_role') THEN
        CREATE ROLE pgaaf_gateway_role LOGIN PASSWORD 'pgaaf_gateway_pw'
            NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_outbox_worker') THEN
        CREATE ROLE pgaaf_outbox_worker LOGIN PASSWORD 'pgaaf_worker_pw'
            NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_direct_operator') THEN
        CREATE ROLE pgaaf_direct_operator LOGIN PASSWORD 'pgaaf_operator_pw'
            NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;
END
$$;

-- Allow gateway role to inspect timeline and WAL LSN for causal tokens (A6)
GRANT EXECUTE ON FUNCTION pg_catalog.pg_control_checkpoint() TO pgaaf_gateway_role;
GRANT EXECUTE ON FUNCTION pg_catalog.pg_current_wal_lsn() TO pgaaf_gateway_role;
GRANT EXECUTE ON FUNCTION pg_catalog.pg_last_wal_replay_lsn() TO pgaaf_gateway_role;
