-- PGaAF Wave 1 Optional Adapter Seam: pg_partman non-superuser A3 fact-ledger partitioning (S-1014, 0324 q6)
-- Isolated in partman + seam_partman schemas; dropping them leaves A1-A6 untouched (Gate 5).

CREATE SCHEMA IF NOT EXISTS partman;
CREATE EXTENSION IF NOT EXISTS pg_partman SCHEMA partman;

CREATE SCHEMA IF NOT EXISTS seam_partman;
ALTER SCHEMA seam_partman OWNER TO pgaaf_migration_owner;

GRANT USAGE ON SCHEMA partman, seam_partman TO pgaaf_migration_owner, pgaaf_direct_operator, pgaaf_gateway_role;
GRANT ALL ON ALL TABLES IN SCHEMA partman TO pgaaf_migration_owner;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA partman TO pgaaf_migration_owner;
GRANT EXECUTE ON ALL PROCEDURES IN SCHEMA partman TO pgaaf_migration_owner;

-- A3 append-only partitioned ledger managed by pg_partman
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

-- Register parent with pg_partman (creates initial child partitions and template table)
SELECT partman.create_parent(
    p_parent_table := 'seam_partman.audit_fact',
    p_control := 'recorded_at',
    p_interval := '1 month',
    p_premake := 2
);

-- Ensure initial child partitions created during bootstrap are owned by pgaaf_migration_owner
-- so non-superuser `dba-ops partition rollover --partman-adapter` can enforce triggers.
DO $$
DECLARE
    v_leaf regclass;
BEGIN
    FOR v_leaf IN
        SELECT inhrelid::regclass
        FROM pg_catalog.pg_inherits
        WHERE inhparent = 'seam_partman.audit_fact'::regclass
    LOOP
        EXECUTE pg_catalog.format('ALTER TABLE %s OWNER TO pgaaf_migration_owner', v_leaf);
    END LOOP;
END
$$;

-- Helper to attach A3 ENABLE ALWAYS triggers on all existing and future leaf partitions
CREATE OR REPLACE FUNCTION seam_partman.enforce_leaf_immutability_triggers()
RETURNS integer
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_leaf regclass;
    v_count integer := 0;
BEGIN
    FOR v_leaf IN
        SELECT inhrelid::regclass
        FROM pg_catalog.pg_inherits
        WHERE inhparent = 'seam_partman.audit_fact'::regclass
    LOOP
        IF NOT EXISTS (
            SELECT 1 FROM pg_catalog.pg_trigger
            WHERE tgrelid = v_leaf AND tgname = 'trg_audit_fact_no_update_delete'
        ) THEN
            EXECUTE pg_catalog.format(
                'CREATE TRIGGER trg_audit_fact_no_update_delete BEFORE UPDATE OR DELETE ON %s FOR EACH ROW EXECUTE FUNCTION seam_partman.forbid_fact_mutation()',
                v_leaf
            );
            EXECUTE pg_catalog.format(
                'ALTER TABLE %s ENABLE ALWAYS TRIGGER trg_audit_fact_no_update_delete',
                v_leaf
            );
        END IF;

        IF NOT EXISTS (
            SELECT 1 FROM pg_catalog.pg_trigger
            WHERE tgrelid = v_leaf AND tgname = 'trg_audit_fact_no_truncate'
        ) THEN
            EXECUTE pg_catalog.format(
                'CREATE TRIGGER trg_audit_fact_no_truncate BEFORE TRUNCATE ON %s FOR EACH STATEMENT EXECUTE FUNCTION seam_partman.forbid_fact_mutation()',
                v_leaf
            );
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
    RETURN v_count;
END;
$$;
ALTER FUNCTION seam_partman.enforce_leaf_immutability_triggers() OWNER TO pgaaf_migration_owner;

SELECT seam_partman.enforce_leaf_immutability_triggers();
