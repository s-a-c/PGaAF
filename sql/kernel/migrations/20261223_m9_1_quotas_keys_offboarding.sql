-- Standalone, idempotent kernel migration for existing pre-M9.1 databases (ADR-064..067).
-- Upgrades runtime.instance_status, runtime.tenant_entitlements, runtime.error_catalog,
-- adds runtime.tenant_quota_usage, runtime.tenant_keys, runtime.tenant_offboarding_receipt,
-- installs runtime.enforce_tenant_quota / trg_enforce_temporal_insert_quota / ensure_tenant_key,
-- and grants explicit table-level MAINTAIN and pg_control_checkpoint() EXECUTE to pgaaf_direct_operator.
--
-- Usage:
--   psql -v ON_ERROR_STOP=1 -f sql/kernel/migrations/20261223_m9_1_quotas_keys_offboarding.sql

SET ROLE pgaaf_migration_owner;
ALTER TYPE runtime.instance_status ADD VALUE IF NOT EXISTS 'offboarded';
RESET ROLE;

BEGIN;

SET LOCAL ROLE pgaaf_migration_owner;

-- 1. Upgrade runtime.tenant_entitlements with ADR-066/067 columns
ALTER TABLE runtime.tenant_entitlements
    ADD COLUMN IF NOT EXISTS max_storage_bytes     bigint NOT NULL DEFAULT 1073741824 CHECK (max_storage_bytes >= 1024),
    ADD COLUMN IF NOT EXISTS max_writes_per_minute integer NOT NULL DEFAULT 600 CHECK (max_writes_per_minute >= 1),
    ADD COLUMN IF NOT EXISTS lifecycle_state       text NOT NULL DEFAULT 'active' CHECK (lifecycle_state IN ('active', 'offboarded'));

-- 2. Create runtime.tenant_quota_usage (ADR-066)
CREATE TABLE IF NOT EXISTS runtime.tenant_quota_usage (
    tenant_id       uuid        NOT NULL,
    app_instance_id uuid        NOT NULL,
    entity_count    bigint      NOT NULL DEFAULT 0 CHECK (entity_count >= 0),
    storage_bytes   bigint      NOT NULL DEFAULT 0 CHECK (storage_bytes >= 0),
    updated_at      timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, app_instance_id)
);

SELECT runtime.ensure_tenant_instance_rls(
    'runtime.tenant_quota_usage'::regclass,
    'tenant_quota_usage_tenant_instance_isolation'
);

GRANT SELECT ON TABLE runtime.tenant_quota_usage TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.tenant_quota_usage TO pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE runtime.tenant_quota_usage TO pgaaf_kernel_exec;

-- 3. Create runtime.tenant_keys (ADR-067)
CREATE TABLE IF NOT EXISTS runtime.tenant_keys (
    tenant_id         uuid        NOT NULL,
    kid               uuid        NOT NULL,
    kek_version       smallint    NOT NULL DEFAULT 1 CHECK (kek_version >= 1),
    wrapped_dek       bytea       NOT NULL,
    key_digest_sha256 text        NOT NULL CHECK (key_digest_sha256 ~ '^[0-9a-f]{64}$'),
    key_state         text        NOT NULL DEFAULT 'active' CHECK (key_state IN ('active', 'rotating', 'shredded')),
    updated_at        timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, kid)
);

ALTER TABLE runtime.tenant_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.tenant_keys FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS tenant_keys_isolation ON runtime.tenant_keys;
CREATE POLICY tenant_keys_isolation ON runtime.tenant_keys
    FOR ALL
    USING (tenant_id = runtime.current_tenant_id())
    WITH CHECK (tenant_id = runtime.current_tenant_id());

DROP POLICY IF EXISTS tenant_keys_migration_owner ON runtime.tenant_keys;
CREATE POLICY tenant_keys_migration_owner ON runtime.tenant_keys
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.tenant_keys TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.tenant_keys TO pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE runtime.tenant_keys TO pgaaf_kernel_exec;

-- 4. Create append-only A3 runtime.tenant_offboarding_receipt (ADR-067)
CREATE TABLE IF NOT EXISTS runtime.tenant_offboarding_receipt (
    receipt_id         uuid        PRIMARY KEY DEFAULT pg_catalog.uuidv7(),
    tenant_id          uuid        NOT NULL UNIQUE,
    shredded_kid       uuid        NOT NULL,
    key_digest_before  text        NOT NULL CHECK (key_digest_before ~ '^[0-9a-f]{64}$'),
    fact_rows_retained bigint      NOT NULL CHECK (fact_rows_retained >= 0),
    shred_proof_sha256 text        NOT NULL CHECK (shred_proof_sha256 ~ '^[0-9a-f]{64}$'),
    operator_principal text        NOT NULL CHECK (pg_catalog.char_length(pg_catalog.btrim(operator_principal)) > 0),
    shredded_at        timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp()
);

ALTER TABLE runtime.tenant_offboarding_receipt ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.tenant_offboarding_receipt FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS tenant_offboarding_receipt_isolation ON runtime.tenant_offboarding_receipt;
CREATE POLICY tenant_offboarding_receipt_isolation ON runtime.tenant_offboarding_receipt
    FOR SELECT
    USING (tenant_id = runtime.current_tenant_id());

DROP POLICY IF EXISTS tenant_offboarding_receipt_migration_owner ON runtime.tenant_offboarding_receipt;
CREATE POLICY tenant_offboarding_receipt_migration_owner ON runtime.tenant_offboarding_receipt
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

DROP TRIGGER IF EXISTS trg_tenant_offboarding_receipt_immutable ON runtime.tenant_offboarding_receipt;
CREATE TRIGGER trg_tenant_offboarding_receipt_immutable
    BEFORE UPDATE OR DELETE ON runtime.tenant_offboarding_receipt
    FOR EACH ROW
    EXECUTE FUNCTION runtime.forbid_ledger_mutation();
ALTER TABLE runtime.tenant_offboarding_receipt ENABLE ALWAYS TRIGGER trg_tenant_offboarding_receipt_immutable;

DROP TRIGGER IF EXISTS trg_tenant_offboarding_receipt_immutable_trunc ON runtime.tenant_offboarding_receipt;
CREATE TRIGGER trg_tenant_offboarding_receipt_immutable_trunc
    BEFORE TRUNCATE ON runtime.tenant_offboarding_receipt
    FOR EACH STATEMENT
    EXECUTE FUNCTION runtime.forbid_ledger_mutation();
ALTER TABLE runtime.tenant_offboarding_receipt ENABLE ALWAYS TRIGGER trg_tenant_offboarding_receipt_immutable_trunc;

REVOKE UPDATE, DELETE, TRUNCATE, INSERT ON TABLE runtime.tenant_offboarding_receipt
    FROM PUBLIC, pgaaf_gateway_role, pgaaf_direct_operator, pgaaf_kernel_exec;
GRANT SELECT ON TABLE runtime.tenant_offboarding_receipt TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.tenant_offboarding_receipt TO pgaaf_direct_operator;

-- 5. Upsert P0016 into runtime.error_catalog (ADR-067)
INSERT INTO runtime.error_catalog (
    sqlstate, error_code, http_status, cli_exit_code, mcp_is_error, retryable,
    problem_type_uri, title, detail_template, surface_tier
) VALUES (
    'P0016', 'TENANT_OFFBOARDED', 410, 77, true, false,
    'urn:pgaaf:error:tenant-offboarded', 'Tenant Offboarded',
    'Tenant is offboarded and its encryption keys are destroyed.', 'kernel'
)
ON CONFLICT (sqlstate) DO NOTHING;

-- 6. Explicit table-level MAINTAIN grants on existing governed runtime tables (ADR-065)
GRANT MAINTAIN ON TABLE runtime.tenant_entitlements TO pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.app_instances TO pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.principal_bindings TO pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.outbox TO pgaaf_direct_operator;

-- 7. Upgrade runtime quota, temporal trigger, and tenant key routines (ADR-066/067)
RESET ROLE;
GRANT EXECUTE ON FUNCTION pg_catalog.pg_control_checkpoint() TO pgaaf_direct_operator;
GRANT CREATE ON SCHEMA runtime TO pgaaf_kernel_exec;
SET LOCAL ROLE pgaaf_kernel_exec;

CREATE OR REPLACE FUNCTION runtime.enforce_tenant_quota(
    p_entity_delta bigint,
    p_bytes_delta bigint
)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_tenant_id       uuid;
    v_app_instance_id uuid;
    v_has_entitlement boolean := false;
    v_max_entities    bigint;
    v_max_storage     bigint;
    v_lifecycle_state text;
    v_inst_status     runtime.instance_status;
    v_cur_entities    bigint;
    v_cur_bytes       bigint;
    v_next_entities   bigint;
    v_next_bytes      bigint;
BEGIN
    v_tenant_id := runtime.current_tenant_id();
    v_app_instance_id := runtime.current_app_instance_id();
    IF v_tenant_id IS NULL OR v_app_instance_id IS NULL THEN
        RAISE EXCEPTION 'Untrusted session cannot enforce tenant quota'
            USING ERRCODE = '42501';
    END IF;

    PERFORM pg_catalog.pg_advisory_xact_lock_shared(
        pg_catalog.hashtextextended('pgaaf:tenant_lifecycle:' || v_tenant_id::text, 0)
    );

    SELECT te.max_entities_per_instance, te.max_storage_bytes, te.lifecycle_state
      INTO v_max_entities, v_max_storage, v_lifecycle_state
      FROM runtime.tenant_entitlements te
     WHERE te.tenant_id = v_tenant_id;

    IF FOUND THEN
        v_has_entitlement := true;
        IF v_lifecycle_state = 'offboarded' THEN
            RAISE EXCEPTION 'Tenant % is offboarded and its encryption keys are destroyed.', v_tenant_id
                USING ERRCODE = 'P0016';
        END IF;
    END IF;

    SELECT ai.status
      INTO v_inst_status
      FROM runtime.app_instances ai
     WHERE ai.tenant_id = v_tenant_id
       AND ai.app_instance_id = v_app_instance_id;

    IF FOUND AND v_inst_status = 'offboarded'::runtime.instance_status THEN
        RAISE EXCEPTION 'Tenant instance % is offboarded and its encryption keys are destroyed.', v_app_instance_id
            USING ERRCODE = 'P0016';
    END IF;

    INSERT INTO runtime.tenant_quota_usage (
        tenant_id, app_instance_id, entity_count, storage_bytes, updated_at
    ) VALUES (
        v_tenant_id, v_app_instance_id, 0, 0, pg_catalog.clock_timestamp()
    )
    ON CONFLICT (tenant_id, app_instance_id) DO NOTHING;

    SELECT u.entity_count, u.storage_bytes
      INTO v_cur_entities, v_cur_bytes
      FROM runtime.tenant_quota_usage u
     WHERE u.tenant_id = v_tenant_id
       AND u.app_instance_id = v_app_instance_id
     FOR UPDATE;

    v_next_entities := v_cur_entities + GREATEST(0::bigint, COALESCE(p_entity_delta, 0::bigint));
    v_next_bytes := v_cur_bytes + GREATEST(0::bigint, COALESCE(p_bytes_delta, 0::bigint));

    IF v_has_entitlement THEN
        IF v_next_entities > v_max_entities THEN
            RAISE EXCEPTION 'Tenant entity quota exceeded (% / %)', v_next_entities, v_max_entities
                USING ERRCODE = 'P0013',
                      DETAIL = pg_catalog.jsonb_build_object(
                          'quota_dimension', 'entities',
                          'limit', v_max_entities,
                          'current', v_cur_entities
                      )::text;
        END IF;

        IF v_next_bytes > v_max_storage THEN
            RAISE EXCEPTION 'Tenant storage quota exceeded (% / %)', v_next_bytes, v_max_storage
                USING ERRCODE = 'P0013',
                      DETAIL = pg_catalog.jsonb_build_object(
                          'quota_dimension', 'storage_bytes',
                          'limit', v_max_storage,
                          'current', v_cur_bytes
                      )::text;
        END IF;
    END IF;

    UPDATE runtime.tenant_quota_usage
       SET entity_count = v_next_entities,
           storage_bytes = v_next_bytes,
           updated_at = pg_catalog.clock_timestamp()
     WHERE tenant_id = v_tenant_id
       AND app_instance_id = v_app_instance_id;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.trg_enforce_temporal_insert_quota()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF runtime.current_tenant_id() IS NULL OR runtime.current_app_instance_id() IS NULL THEN
        IF pg_catalog.current_setting('is_superuser', true) = 'on'
           OR current_user = 'pgaaf_migration_owner' THEN
            RETURN NEW;
        END IF;
    END IF;
    PERFORM runtime.enforce_tenant_quota(1::bigint, pg_catalog.pg_column_size(NEW)::bigint);
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.ensure_tenant_key(
    p_kid uuid,
    p_kek_version smallint,
    p_wrapped_dek bytea,
    p_key_digest_sha256 text
)
RETURNS TABLE (
    kid uuid,
    kek_version smallint,
    wrapped_dek bytea,
    key_digest_sha256 text,
    key_state text
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_tenant_id       uuid;
    v_lifecycle_state text;
    v_existing        RECORD;
BEGIN
    IF NOT runtime.is_trusted_pooled_session() THEN
        RAISE EXCEPTION 'Untrusted session cannot access tenant keys'
            USING ERRCODE = '42501';
    END IF;

    v_tenant_id := pg_catalog.error_on_null(runtime.current_tenant_id());

    PERFORM pg_catalog.pg_advisory_xact_lock_shared(
        pg_catalog.hashtextextended('pgaaf:tenant_lifecycle:' || v_tenant_id::text, 0)
    );

    SELECT te.lifecycle_state
      INTO v_lifecycle_state
      FROM runtime.tenant_entitlements te
     WHERE te.tenant_id = v_tenant_id;

    IF FOUND AND v_lifecycle_state = 'offboarded' THEN
        RAISE EXCEPTION 'Tenant % is offboarded and its encryption keys are destroyed.', v_tenant_id
            USING ERRCODE = 'P0016';
    END IF;

    PERFORM pg_catalog.pg_advisory_xact_lock(
        pg_catalog.hashtextextended('runtime.tenant_keys:' || v_tenant_id::text, 0)
    );

    SELECT tk.kid, tk.kek_version, tk.wrapped_dek, tk.key_digest_sha256, tk.key_state
      INTO v_existing
      FROM runtime.tenant_keys tk
     WHERE tk.tenant_id = v_tenant_id
       AND tk.key_state = 'active'
     ORDER BY tk.updated_at DESC
     LIMIT 1;

    IF FOUND THEN
        RETURN QUERY SELECT v_existing.kid, v_existing.kek_version, v_existing.wrapped_dek, v_existing.key_digest_sha256, v_existing.key_state;
        RETURN;
    END IF;

    IF EXISTS (
        SELECT 1
          FROM runtime.tenant_keys tk
         WHERE tk.tenant_id = v_tenant_id
           AND tk.key_state = 'shredded'
    ) THEN
        RAISE EXCEPTION 'Tenant % encryption key is shredded.', v_tenant_id
            USING ERRCODE = 'P0016';
    END IF;

    INSERT INTO runtime.tenant_keys (
        tenant_id, kid, kek_version, wrapped_dek, key_digest_sha256, key_state, updated_at
    ) VALUES (
        v_tenant_id, p_kid, p_kek_version, p_wrapped_dek, p_key_digest_sha256, 'active', pg_catalog.clock_timestamp()
    );

    RETURN QUERY SELECT p_kid, p_kek_version, p_wrapped_dek, p_key_digest_sha256, 'active'::text;
END;
$$;

REVOKE ALL ON FUNCTION runtime.enforce_tenant_quota(bigint, bigint) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.trg_enforce_temporal_insert_quota() FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.ensure_tenant_key(uuid, smallint, bytea, text) FROM PUBLIC;

GRANT EXECUTE ON FUNCTION runtime.enforce_tenant_quota(bigint, bigint)
    TO pgaaf_kernel_exec, pgaaf_gateway_role, pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.trg_enforce_temporal_insert_quota()
    TO pgaaf_migration_owner, pgaaf_kernel_exec;
GRANT EXECUTE ON FUNCTION runtime.ensure_tenant_key(uuid, smallint, bytea, text)
    TO pgaaf_gateway_role;

RESET ROLE;
REVOKE CREATE ON SCHEMA runtime FROM pgaaf_kernel_exec;

-- 8. Attach temporal quota/lifecycle triggers on existing app temporal tables (ADR-066/067)
SET LOCAL ROLE pgaaf_migration_owner;

DO $$
DECLARE
    v_item text[];
    v_tbl  text;
    v_trg  text;
BEGIN
    FOREACH v_item SLICE 1 IN ARRAY ARRAY[
        ARRAY['desk.resource_reservation', 'trg_resource_reservation_enforce_quota'],
        ARRAY['atelier.release_window',    'trg_release_window_enforce_quota'],
        ARRAY['b3zl.warp_link',            'trg_warp_link_enforce_quota'],
        ARRAY['b3zl.warp_window',          'trg_warp_window_enforce_quota']
    ]
    LOOP
        v_tbl := v_item[1];
        v_trg := v_item[2];
        IF pg_catalog.to_regclass(v_tbl) IS NOT NULL THEN
            EXECUTE pg_catalog.format('DROP TRIGGER IF EXISTS %I ON %s', v_trg, v_tbl);
            EXECUTE pg_catalog.format(
                'CREATE TRIGGER %I BEFORE INSERT ON %s FOR EACH ROW EXECUTE FUNCTION runtime.trg_enforce_temporal_insert_quota()',
                v_trg,
                v_tbl
            );
        END IF;
    END LOOP;
END;
$$;

COMMIT;
