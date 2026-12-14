-- PGaAF PG 19.0 Kernel Baseline: Roles and Extensions
-- Target: PostgreSQL 19.0 with btree_gist and plpgsql_check

CREATE EXTENSION IF NOT EXISTS btree_gist;
CREATE EXTENSION IF NOT EXISTS plpgsql_check;

DO $$
DECLARE
    v_gateway_pw text := NULLIF(pg_catalog.current_setting('pgaaf.gateway_password', true), '');
    v_worker_pw text := NULLIF(pg_catalog.current_setting('pgaaf.worker_password', true), '');
    v_operator_pw text := NULLIF(pg_catalog.current_setting('pgaaf.operator_password', true), '');
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_migration_owner') THEN
        CREATE ROLE pgaaf_migration_owner NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_kernel_exec') THEN
        CREATE ROLE pgaaf_kernel_exec NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_gateway_role') THEN
        IF v_gateway_pw IS NULL THEN
            RAISE EXCEPTION 'Missing session setting pgaaf.gateway_password for pgaaf_gateway_role creation';
        END IF;
        EXECUTE pg_catalog.format(
            'CREATE ROLE pgaaf_gateway_role LOGIN PASSWORD %L NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS',
            v_gateway_pw
        );
    ELSIF v_gateway_pw IS NOT NULL THEN
        EXECUTE pg_catalog.format('ALTER ROLE pgaaf_gateway_role WITH PASSWORD %L', v_gateway_pw);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_outbox_worker') THEN
        IF v_worker_pw IS NULL THEN
            RAISE EXCEPTION 'Missing session setting pgaaf.worker_password for pgaaf_outbox_worker creation';
        END IF;
        EXECUTE pg_catalog.format(
            'CREATE ROLE pgaaf_outbox_worker LOGIN PASSWORD %L NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS',
            v_worker_pw
        );
    ELSIF v_worker_pw IS NOT NULL THEN
        EXECUTE pg_catalog.format('ALTER ROLE pgaaf_outbox_worker WITH PASSWORD %L', v_worker_pw);
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_direct_operator') THEN
        IF v_operator_pw IS NULL THEN
            RAISE EXCEPTION 'Missing session setting pgaaf.operator_password for pgaaf_direct_operator creation';
        END IF;
        EXECUTE pg_catalog.format(
            'CREATE ROLE pgaaf_direct_operator LOGIN PASSWORD %L NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS',
            v_operator_pw
        );
    ELSIF v_operator_pw IS NOT NULL THEN
        EXECUTE pg_catalog.format('ALTER ROLE pgaaf_direct_operator WITH PASSWORD %L', v_operator_pw);
    END IF;
END
$$;

-- Allow gateway role to inspect timeline and WAL LSN for causal tokens (A6)
GRANT EXECUTE ON FUNCTION pg_catalog.pg_control_checkpoint() TO pgaaf_gateway_role;
GRANT EXECUTE ON FUNCTION pg_catalog.pg_current_wal_lsn() TO pgaaf_gateway_role;
GRANT EXECUTE ON FUNCTION pg_catalog.pg_last_wal_replay_lsn() TO pgaaf_gateway_role;
