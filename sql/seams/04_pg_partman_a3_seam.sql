-- PGaAF S1 Optional Adapter Seam: pg_partman non-superuser A3 fact-ledger partitioning (S-1029, S-1103, ADR-073)
-- Isolated in partman + seam_partman schemas; dropping them leaves A1-A8 untouched (Gate 5).

CREATE SCHEMA IF NOT EXISTS partman;
CREATE EXTENSION IF NOT EXISTS pg_partman SCHEMA partman;

CREATE SCHEMA IF NOT EXISTS seam_partman;
ALTER SCHEMA seam_partman OWNER TO pgaaf_migration_owner;

GRANT USAGE ON SCHEMA partman, seam_partman TO pgaaf_migration_owner, pgaaf_direct_operator, pgaaf_gateway_role;
GRANT ALL ON ALL TABLES IN SCHEMA partman TO pgaaf_migration_owner;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA partman TO pgaaf_migration_owner;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA partman TO pgaaf_migration_owner;
GRANT EXECUTE ON ALL PROCEDURES IN SCHEMA partman TO pgaaf_migration_owner;

-- A3 append-only partitioned ledger managed by pg_partman (zero DEFAULT partition for ADR-062 detach)
CREATE TABLE IF NOT EXISTS seam_partman.audit_fact (
    fact_seq BIGINT GENERATED ALWAYS AS IDENTITY,
    tenant_id UUID NOT NULL,
    app_instance_id UUID NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL,
    payload_hash runtime.sha256_bytes NOT NULL,
    PRIMARY KEY (recorded_at, fact_seq)
) PARTITION BY RANGE (recorded_at);

ALTER TABLE seam_partman.audit_fact OWNER TO pgaaf_migration_owner;
SELECT runtime.ensure_tenant_instance_rls(
    'seam_partman.audit_fact'::regclass,
    'audit_fact_tenant_instance_isolation'
);

REVOKE UPDATE, DELETE, TRUNCATE ON seam_partman.audit_fact FROM PUBLIC, pgaaf_gateway_role, pgaaf_outbox_worker;
GRANT SELECT, INSERT ON seam_partman.audit_fact TO pgaaf_gateway_role;
GRANT USAGE, SELECT ON SEQUENCE seam_partman.audit_fact_fact_seq_seq TO pgaaf_gateway_role;

-- Explicit template table owned by pgaaf_migration_owner so new leaves inherit constraints and indexes
CREATE TABLE IF NOT EXISTS seam_partman.audit_fact_template (
    LIKE seam_partman.audit_fact INCLUDING DEFAULTS INCLUDING CONSTRAINTS INCLUDING INDEXES
);
ALTER TABLE seam_partman.audit_fact_template OWNER TO pgaaf_migration_owner;
REVOKE UPDATE, DELETE, TRUNCATE ON seam_partman.audit_fact_template FROM PUBLIC, pgaaf_gateway_role, pgaaf_outbox_worker;

-- Guard function for A3 accidental-DML protection (P0007)
CREATE OR REPLACE FUNCTION seam_partman.forbid_fact_mutation()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    RAISE EXCEPTION 'seam_partman.audit_fact is append-only (A3)' USING ERRCODE = 'P0007';
END;
$$;
ALTER FUNCTION seam_partman.forbid_fact_mutation() OWNER TO pgaaf_migration_owner;

-- Register parent with pg_partman (zero DEFAULT partition; explicit seam_partman template table)
SELECT partman.create_parent(
    p_parent_table := 'seam_partman.audit_fact',
    p_control := 'recorded_at',
    p_interval := '1 month',
    p_premake := 2,
    p_default_table := false,
    p_template_table := 'seam_partman.audit_fact_template'
);

-- Set infinite_time_partitions = true so partman.run_maintenance() advances purely from
-- CURRENT_TIMESTAMP without bypassing A2 FORCE RLS to read tenant rows.
UPDATE partman.part_config
SET inherit_privileges = true,
    infinite_time_partitions = true
WHERE parent_table = 'seam_partman.audit_fact';

-- Helper to attach/repair A3 ENABLE ALWAYS triggers, FORCE RLS, revokes, and ownership across
-- every parent registered in partman.part_config under schema seam_partman.
CREATE OR REPLACE FUNCTION seam_partman.enforce_leaf_immutability_triggers()
RETURNS integer
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_parent regclass;
    v_leaf regclass;
    v_owner name;
    v_row_enabled "char";
    v_trunc_enabled "char";
    v_count integer := 0;
BEGIN
    FOR v_parent IN
        SELECT pc.parent_table::regclass
        FROM partman.part_config pc
        JOIN pg_catalog.pg_class c ON c.oid = pg_catalog.to_regclass(pc.parent_table)
        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'seam_partman'
    LOOP
        FOR v_leaf IN
            SELECT i.inhrelid::regclass
            FROM pg_catalog.pg_inherits i
            WHERE i.inhparent = v_parent
        LOOP
            SELECT pg_catalog.pg_get_userbyid(c.relowner)
            INTO v_owner
            FROM pg_catalog.pg_class c
            WHERE c.oid = v_leaf;

            IF v_owner <> 'pgaaf_migration_owner' THEN
                EXECUTE pg_catalog.format('ALTER TABLE %s OWNER TO pgaaf_migration_owner', v_leaf);
            END IF;

            EXECUTE pg_catalog.format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', v_leaf);
            EXECUTE pg_catalog.format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', v_leaf);

            SELECT t.tgenabled
            INTO v_row_enabled
            FROM pg_catalog.pg_trigger t
            WHERE t.tgrelid = v_leaf
              AND t.tgname = 'trg_audit_fact_no_update_delete'
              AND t.tgparentid = 0
              AND NOT t.tgisinternal;

            IF v_row_enabled IS NULL THEN
                EXECUTE pg_catalog.format(
                    'CREATE TRIGGER trg_audit_fact_no_update_delete BEFORE UPDATE OR DELETE ON %s FOR EACH ROW EXECUTE FUNCTION seam_partman.forbid_fact_mutation()',
                    v_leaf
                );
                EXECUTE pg_catalog.format(
                    'ALTER TABLE %s ENABLE ALWAYS TRIGGER trg_audit_fact_no_update_delete',
                    v_leaf
                );
            ELSIF v_row_enabled <> 'A' THEN
                EXECUTE pg_catalog.format(
                    'ALTER TABLE %s ENABLE ALWAYS TRIGGER trg_audit_fact_no_update_delete',
                    v_leaf
                );
            END IF;

            SELECT t.tgenabled
            INTO v_trunc_enabled
            FROM pg_catalog.pg_trigger t
            WHERE t.tgrelid = v_leaf
              AND t.tgname = 'trg_audit_fact_no_truncate'
              AND t.tgparentid = 0
              AND NOT t.tgisinternal;

            IF v_trunc_enabled IS NULL THEN
                EXECUTE pg_catalog.format(
                    'CREATE TRIGGER trg_audit_fact_no_truncate BEFORE TRUNCATE ON %s FOR EACH STATEMENT EXECUTE FUNCTION seam_partman.forbid_fact_mutation()',
                    v_leaf
                );
                EXECUTE pg_catalog.format(
                    'ALTER TABLE %s ENABLE ALWAYS TRIGGER trg_audit_fact_no_truncate',
                    v_leaf
                );
            ELSIF v_trunc_enabled <> 'A' THEN
                EXECUTE pg_catalog.format(
                    'ALTER TABLE %s ENABLE ALWAYS TRIGGER trg_audit_fact_no_truncate',
                    v_leaf
                );
            END IF;

            EXECUTE pg_catalog.format(
                'REVOKE UPDATE, DELETE, TRUNCATE ON %s FROM PUBLIC, pgaaf_gateway_role, pgaaf_outbox_worker',
                v_leaf
            );
            v_count := v_count + 1;
        END LOOP;
    END LOOP;
    RETURN v_count;
END;
$$;
ALTER FUNCTION seam_partman.enforce_leaf_immutability_triggers() OWNER TO pgaaf_migration_owner;

REVOKE ALL ON FUNCTION seam_partman.enforce_leaf_immutability_triggers() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION seam_partman.enforce_leaf_immutability_triggers() TO pgaaf_migration_owner, pgaaf_direct_operator;

SELECT seam_partman.enforce_leaf_immutability_triggers();
