-- PGaAF PG 19.0 Kernel Baseline: Roles and Extensions
-- Target: PostgreSQL 19.0 with Core contrib modules and plpgsql_check (S-1013)

CREATE EXTENSION IF NOT EXISTS btree_gist;
CREATE EXTENSION IF NOT EXISTS plpgsql_check;
CREATE EXTENSION IF NOT EXISTS pg_stat_statements;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
-- Allow FORCE RLS queries to push pg_trgm's pure C similarity operator (%) into
-- tenant-scoped GiST trigram indexes without weakening RLS barriers (A2).
ALTER FUNCTION public.similarity_op(text, text) LEAKPROOF;
CREATE EXTENSION IF NOT EXISTS pgstattuple;
CREATE EXTENSION IF NOT EXISTS amcheck;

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

-- Allow gateway, migration, kernel_exec, and direct operator roles to inspect timeline and WAL LSN for causal/epoch tokens, SSE backfill, and PITR drills (A6, 0526 §7.5, ADR-064, ADR-069)
GRANT EXECUTE ON FUNCTION pg_catalog.pg_control_checkpoint() TO pgaaf_gateway_role, pgaaf_migration_owner, pgaaf_direct_operator, pgaaf_kernel_exec;
GRANT EXECUTE ON FUNCTION pg_catalog.pg_current_wal_lsn() TO pgaaf_gateway_role, pgaaf_migration_owner, pgaaf_kernel_exec;
GRANT EXECUTE ON FUNCTION pg_catalog.pg_last_wal_replay_lsn() TO pgaaf_gateway_role, pgaaf_migration_owner;

-- Core introspection privileges strictly scoped to pgaaf_direct_operator (S-1013, 0324 q7, A2)
GRANT pg_read_all_stats TO pgaaf_direct_operator WITH INHERIT TRUE;
GRANT pg_stat_scan_tables TO pgaaf_direct_operator WITH INHERIT TRUE;

REVOKE ALL ON public.pg_stat_statements FROM PUBLIC;
REVOKE ALL ON public.pg_stat_statements_info FROM PUBLIC;
REVOKE ALL ON FUNCTION public.pg_stat_statements(boolean) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.pg_stat_statements_info() FROM PUBLIC;

GRANT SELECT ON public.pg_stat_statements TO pgaaf_direct_operator;
GRANT SELECT ON public.pg_stat_statements_info TO pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION public.pg_stat_statements(boolean) TO pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION public.pg_stat_statements_info() TO pgaaf_direct_operator;

DO $$
DECLARE
    v_proc regprocedure;
BEGIN
    FOR v_proc IN
        SELECT p.oid::regprocedure
        FROM pg_catalog.pg_depend d
        JOIN pg_catalog.pg_extension e ON e.oid = d.refobjid
        JOIN pg_catalog.pg_proc p ON p.oid = d.objid
        WHERE d.deptype = 'e'
          AND e.extname = 'amcheck'
    LOOP
        EXECUTE pg_catalog.format('REVOKE ALL ON FUNCTION %s FROM PUBLIC', v_proc);
        EXECUTE pg_catalog.format('GRANT EXECUTE ON FUNCTION %s TO pgaaf_direct_operator', v_proc);
    END LOOP;
END
$$;
