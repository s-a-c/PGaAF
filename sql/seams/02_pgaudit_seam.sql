-- PGaAF S1 Optional Adapter Seam: pgaudit compliance profile (S-1029, S-1104, ADR-074)
-- Requires shared_preload_libraries to include 'pgaudit' (and 'auto_explain' for status view).
-- Isolated in seam_audit schema; dropping this schema + extension + auditor role leaves Core A1-A8 untouched (Gate 5).

CREATE EXTENSION IF NOT EXISTS pgaudit;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgaaf_pgaudit_auditor') THEN
        CREATE ROLE pgaaf_pgaudit_auditor NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;
END
$$;

CREATE SCHEMA IF NOT EXISTS seam_audit;
ALTER SCHEMA seam_audit OWNER TO pgaaf_migration_owner;

REVOKE ALL ON SCHEMA seam_audit FROM PUBLIC;
GRANT USAGE ON SCHEMA seam_audit TO pgaaf_direct_operator, pgaaf_gateway_role, pgaaf_pgaudit_auditor;

-- Least-privilege compliance status view scoped strictly to pgaaf_direct_operator
CREATE OR REPLACE VIEW seam_audit.v_compliance_status
WITH (security_invoker = true) AS
SELECT
    pg_catalog.current_setting('pgaudit.log', true) AS pgaudit_log,
    pg_catalog.current_setting('pgaudit.log_catalog', true) AS pgaudit_log_catalog,
    pg_catalog.current_setting('pgaudit.log_parameter', true) AS pgaudit_log_parameter,
    pg_catalog.current_setting('pgaudit.log_statement_once', true) AS pgaudit_log_statement_once,
    pg_catalog.current_setting('pgaudit.role', true) AS pgaudit_role,
    pg_catalog.current_setting('auto_explain.log_min_duration', true) AS auto_explain_log_min_duration,
    pg_catalog.current_setting('auto_explain.log_analyze', true) AS auto_explain_log_analyze,
    pg_catalog.current_setting('auto_explain.log_parameter_max_length', true) AS auto_explain_log_parameter_max_length;

ALTER VIEW seam_audit.v_compliance_status OWNER TO pgaaf_migration_owner;
REVOKE ALL ON seam_audit.v_compliance_status FROM PUBLIC, pgaaf_gateway_role, pgaaf_outbox_worker;
GRANT SELECT ON seam_audit.v_compliance_status TO pgaaf_direct_operator;

-- OBJECT-audited sensitive registry table under A2 composite FORCE RLS
CREATE TABLE IF NOT EXISTS seam_audit.sensitive_registry (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tenant_id UUID NOT NULL,
    app_instance_id UUID NOT NULL,
    classification TEXT NOT NULL CHECK (char_length(classification) > 0)
);

ALTER TABLE seam_audit.sensitive_registry OWNER TO pgaaf_migration_owner;
SELECT runtime.ensure_tenant_instance_rls(
    'seam_audit.sensitive_registry'::regclass,
    'sensitive_registry_tenant_instance_isolation'
);

REVOKE ALL ON seam_audit.sensitive_registry FROM PUBLIC, pgaaf_outbox_worker;
GRANT SELECT, INSERT ON seam_audit.sensitive_registry TO pgaaf_pgaudit_auditor, pgaaf_gateway_role, pgaaf_direct_operator;
GRANT USAGE, SELECT ON SEQUENCE seam_audit.sensitive_registry_id_seq TO pgaaf_gateway_role, pgaaf_direct_operator;
