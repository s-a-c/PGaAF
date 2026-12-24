-- PGaAF PG 19.0 Kernel Baseline: Runtime Schema (A1-A8, 0504, 0507, 0508, 0515, 0516)
-- All tables owned by pgaaf_migration_owner; 100% attnotnull = true.
-- pgaaf_kernel_exec and pgaaf_outbox_worker own 0 tables.

CREATE SCHEMA IF NOT EXISTS runtime AUTHORIZATION pgaaf_migration_owner;

GRANT USAGE ON SCHEMA runtime TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;

SET LOCAL ROLE pgaaf_migration_owner;

-- ---------------------------------------------------------------------------
-- 0. Core kernel custom types & domains (0526 §7.1, §7.5, §7.6)
-- ---------------------------------------------------------------------------

CREATE TYPE runtime.contract_type_kind AS ENUM ('domain', 'enum', 'range');
CREATE TYPE runtime.surface_kind AS ENUM ('cli', 'http', 'mcp', 'web', 'tui', 'desktop-slint', 'a2ui', 'rex');
CREATE TYPE runtime.subscription_tier AS ENUM ('starter', 'free', 'pro', 'enterprise');
CREATE TYPE runtime.instance_status AS ENUM ('active', 'suspended', 'archived', 'offboarded');
CREATE TYPE runtime.surface_tier AS ENUM ('kernel', 'gateway', 'domain');

CREATE DOMAIN runtime.sha256_bytes AS bytea
    NOT NULL
    CHECK (pg_catalog.octet_length(VALUE) = 32);

CREATE DOMAIN runtime.bounded_tstzrange AS tstzrange
    NOT NULL
    CHECK (
        NOT pg_catalog.isempty(VALUE)
        AND NOT pg_catalog.lower_inf(VALUE)
        AND NOT pg_catalog.upper_inf(VALUE)
        AND pg_catalog.isfinite(pg_catalog.lower(VALUE))
        AND pg_catalog.isfinite(pg_catalog.upper(VALUE))
        AND pg_catalog.upper(VALUE) <= '9999-12-31 23:59:59.999999+00'::timestamptz
        AND pg_catalog.lower_inc(VALUE)
        AND NOT pg_catalog.upper_inc(VALUE)
    );

CREATE DOMAIN runtime.no_null_jsonb_object AS jsonb
    NOT NULL
    CHECK (
        VALUE IS JSON OBJECT
        AND pg_catalog.octet_length(VALUE::text) <= 65536
        AND NOT pg_catalog.jsonb_path_exists(VALUE, '$.**{9}')
        AND NOT pg_catalog.jsonb_path_exists(VALUE, '$.** ? (@ == null)')
    );

CREATE TYPE runtime.command_receipt_v1 AS (
    public_id  uuid,
    ledger_seq bigint,
    replayed   boolean,
    detail     runtime.no_null_jsonb_object
);

CREATE DOMAIN runtime.strict_command_receipt_v1 AS runtime.command_receipt_v1
    NOT NULL
    CHECK (pg_catalog.num_nulls(
        (VALUE).public_id,
        (VALUE).ledger_seq,
        (VALUE).replayed,
        (VALUE).detail
    ) = 0);

GRANT USAGE ON TYPE runtime.command_receipt_v1 TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;
GRANT USAGE ON DOMAIN runtime.strict_command_receipt_v1 TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

CREATE DOMAIN runtime.no_null_ident_array AS text[]
    NOT NULL
    CHECK (pg_catalog.array_position(VALUE, NULL) IS NULL);

CREATE DOMAIN runtime.surface_visibility_list AS runtime.surface_kind[]
    NOT NULL
    CHECK (
        pg_catalog.cardinality(VALUE) > 0
        AND pg_catalog.array_position(VALUE, NULL) IS NULL
    );

-- ---------------------------------------------------------------------------
-- 1. Dual-path session trust, principal_bindings & composite context (A2, 0504 §6.4, 0507 §5.1, 0515 q8)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION runtime.is_trusted_pooled_session()
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT session_user = 'pgaaf_gateway_role'
       AND NULLIF(pg_catalog.current_setting('app.tenant_id', true), '') IS NOT NULL
       AND NULLIF(pg_catalog.current_setting('app.instance_id', true), '') IS NOT NULL
       AND NULLIF(pg_catalog.current_setting('app.principal_id', true), '') IS NOT NULL;
END;

GRANT EXECUTE ON FUNCTION runtime.is_trusted_pooled_session()
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;

CREATE TABLE runtime.principal_bindings (
    tenant_id       uuid        NOT NULL,
    app_instance_id uuid        NOT NULL,
    principal_id    uuid        NOT NULL,
    system_user_dn  text                          NOT NULL UNIQUE,
    role_grants     runtime.no_null_ident_array   NOT NULL DEFAULT '{}'::text[],
    policy_epoch    bigint                        NOT NULL DEFAULT 1 CHECK (policy_epoch >= 1),
    updated_at      timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, app_instance_id, principal_id)
);

ALTER TABLE runtime.principal_bindings ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.principal_bindings FORCE ROW LEVEL SECURITY;

-- Non-recursive dual-path RLS policy on principal_bindings (0507 §5.1)
CREATE POLICY principal_bindings_self_read ON runtime.principal_bindings
    FOR SELECT
    USING (
        (
            runtime.is_trusted_pooled_session()
            AND tenant_id = NULLIF(pg_catalog.current_setting('app.tenant_id', true), '')::uuid
            AND app_instance_id = NULLIF(pg_catalog.current_setting('app.instance_id', true), '')::uuid
            AND principal_id = NULLIF(pg_catalog.current_setting('app.principal_id', true), '')::uuid
        )
        OR (
            NOT runtime.is_trusted_pooled_session()
            AND system_user_dn = SYSTEM_USER
        )
    );

CREATE POLICY principal_bindings_migration_owner ON runtime.principal_bindings
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.principal_bindings
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.principal_bindings TO pgaaf_direct_operator;

CREATE OR REPLACE FUNCTION runtime.current_tenant_id()
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT CASE
        WHEN runtime.is_trusted_pooled_session() THEN
            NULLIF(pg_catalog.current_setting('app.tenant_id', true), '')::uuid
        ELSE
            (
                SELECT pb.tenant_id
                FROM runtime.principal_bindings pb
                WHERE pb.system_user_dn = SYSTEM_USER
                LIMIT 1
            )
    END;
END;

CREATE OR REPLACE FUNCTION runtime.current_app_instance_id()
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT CASE
        WHEN runtime.is_trusted_pooled_session() THEN
            NULLIF(pg_catalog.current_setting('app.instance_id', true), '')::uuid
        ELSE
            (
                SELECT pb.app_instance_id
                FROM runtime.principal_bindings pb
                WHERE pb.system_user_dn = SYSTEM_USER
                LIMIT 1
            )
    END;
END;

CREATE OR REPLACE FUNCTION runtime.current_principal_id()
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT CASE
        WHEN runtime.is_trusted_pooled_session() THEN
            NULLIF(pg_catalog.current_setting('app.principal_id', true), '')::uuid
        ELSE
            (
                SELECT pb.principal_id
                FROM runtime.principal_bindings pb
                WHERE pb.system_user_dn = SYSTEM_USER
                LIMIT 1
            )
    END;
END;

CREATE OR REPLACE FUNCTION runtime.caller_roles()
RETURNS text[]
LANGUAGE sql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT CASE
        WHEN runtime.is_trusted_pooled_session() THEN
            COALESCE(
                pg_catalog.string_to_array(
                    NULLIF(pg_catalog.current_setting('app.roles', true), ''),
                    ','
                ),
                '{}'::text[]
            )
        ELSE
            COALESCE(
                (
                    SELECT pb.role_grants::text[]
                    FROM runtime.principal_bindings pb
                    WHERE pb.system_user_dn = SYSTEM_USER
                    LIMIT 1
                ),
                '{}'::text[]
            )
    END;
END;

GRANT EXECUTE ON FUNCTION runtime.current_tenant_id()
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.current_app_instance_id()
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.current_principal_id()
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.caller_roles()
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

-- Composite (tenant_id, app_instance_id) FORCE RLS helper with ZERO pgaaf_kernel_exec bypass for app tables (0516 q5; runtime.outbox and runtime.tenant_keys define dedicated kernel_exec policies)
CREATE OR REPLACE FUNCTION runtime.ensure_tenant_instance_rls(
    p_table regclass,
    p_policy_name text
)
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    EXECUTE pg_catalog.format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', p_table);
    EXECUTE pg_catalog.format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', p_table);
    EXECUTE pg_catalog.format('DROP POLICY IF EXISTS %I ON %s', p_policy_name, p_table);
    EXECUTE pg_catalog.format(
        'CREATE POLICY %I ON %s FOR ALL USING (tenant_id = runtime.current_tenant_id() AND app_instance_id = runtime.current_app_instance_id()) WITH CHECK (tenant_id = runtime.current_tenant_id() AND app_instance_id = runtime.current_app_instance_id())',
        p_policy_name,
        p_table
    );
    EXECUTE pg_catalog.format('DROP POLICY IF EXISTS %I ON %s', p_policy_name || '_migration_owner', p_table);
    EXECUTE pg_catalog.format(
        'CREATE POLICY %I ON %s FOR ALL TO pgaaf_migration_owner USING (true) WITH CHECK (true)',
        p_policy_name || '_migration_owner',
        p_table
    );
END;
$$;

-- ---------------------------------------------------------------------------
-- 2. Multi-instance subscription quotas (0515 q8, 0516 q5)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.tenant_entitlements (
    tenant_id                 uuid                      PRIMARY KEY,
    subscription_tier         runtime.subscription_tier NOT NULL,
    max_app_instances         integer                   NOT NULL CHECK (max_app_instances >= 1),
    max_entities_per_instance bigint                    NOT NULL CHECK (max_entities_per_instance >= 1),
    max_storage_bytes         bigint                    NOT NULL DEFAULT 1073741824 CHECK (max_storage_bytes >= 1024),
    max_writes_per_minute     integer                   NOT NULL DEFAULT 600 CHECK (max_writes_per_minute >= 1),
    lifecycle_state           text                      NOT NULL DEFAULT 'active' CHECK (lifecycle_state IN ('active', 'offboarded')),
    updated_at                timestamptz               NOT NULL DEFAULT pg_catalog.clock_timestamp()
);

ALTER TABLE runtime.tenant_entitlements ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.tenant_entitlements FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_entitlements_isolation ON runtime.tenant_entitlements
    FOR ALL
    USING (tenant_id = runtime.current_tenant_id())
    WITH CHECK (tenant_id = runtime.current_tenant_id());

CREATE POLICY tenant_entitlements_migration_owner ON runtime.tenant_entitlements
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.tenant_entitlements
    TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.tenant_entitlements TO pgaaf_direct_operator;
GRANT SELECT, UPDATE ON TABLE runtime.tenant_entitlements
    TO pgaaf_kernel_exec;

CREATE TABLE runtime.tenant_quota_usage (
    tenant_id       uuid        NOT NULL,
    app_instance_id uuid        NOT NULL,
    entity_count    bigint      NOT NULL DEFAULT 0 CHECK (entity_count >= 0),
    storage_bytes   bigint      NOT NULL DEFAULT 0 CHECK (storage_bytes >= 0),
    updated_at      timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, app_instance_id)
);

SELECT runtime.ensure_tenant_instance_rls('runtime.tenant_quota_usage'::regclass, 'tenant_quota_usage_tenant_instance_isolation');

GRANT SELECT ON TABLE runtime.tenant_quota_usage TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.tenant_quota_usage TO pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE runtime.tenant_quota_usage TO pgaaf_kernel_exec;

CREATE TABLE runtime.tenant_keys (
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

CREATE POLICY tenant_keys_isolation ON runtime.tenant_keys
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    );

CREATE POLICY tenant_keys_migration_owner ON runtime.tenant_keys
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.tenant_keys TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.tenant_keys TO pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE runtime.tenant_keys TO pgaaf_kernel_exec;

CREATE TABLE runtime.tenant_offboarding_receipt (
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

CREATE POLICY tenant_offboarding_receipt_isolation ON runtime.tenant_offboarding_receipt
    FOR SELECT
    USING (tenant_id = runtime.current_tenant_id());

CREATE POLICY tenant_offboarding_receipt_migration_owner ON runtime.tenant_offboarding_receipt
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE runtime.tenant_offboarding_receipt
    FROM PUBLIC, pgaaf_gateway_role, pgaaf_direct_operator, pgaaf_kernel_exec;
GRANT SELECT ON TABLE runtime.tenant_offboarding_receipt TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.tenant_offboarding_receipt TO pgaaf_direct_operator;

CREATE TABLE runtime.app_instances (
    tenant_id       uuid        NOT NULL,
    app_instance_id uuid        NOT NULL DEFAULT pg_catalog.uuidv7(),
    app_slug        text        NOT NULL CHECK (pg_catalog.char_length(pg_catalog.btrim(app_slug)) > 0),
    instance_name   text                    NOT NULL CHECK (pg_catalog.char_length(pg_catalog.btrim(instance_name)) > 0),
    status          runtime.instance_status NOT NULL DEFAULT 'active'::runtime.instance_status,
    created_at      timestamptz             NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, app_instance_id),
    FOREIGN KEY (tenant_id)
        REFERENCES runtime.tenant_entitlements (tenant_id)
        ON DELETE RESTRICT
);

ALTER TABLE runtime.app_instances ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.app_instances FORCE ROW LEVEL SECURITY;

CREATE POLICY app_instances_isolation ON runtime.app_instances
    FOR ALL
    USING (tenant_id = runtime.current_tenant_id())
    WITH CHECK (tenant_id = runtime.current_tenant_id());

CREATE POLICY app_instances_migration_owner ON runtime.app_instances
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.app_instances TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.app_instances TO pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE runtime.app_instances TO pgaaf_kernel_exec;

-- ---------------------------------------------------------------------------
-- 2b. schema_type_epoch & contract_type_facets (0526 §7.5, §7.6)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.schema_type_epoch (
    id              smallint PRIMARY KEY CHECK (id = 1),
    epoch           bigint   NOT NULL DEFAULT 1 CHECK (epoch >= 1),
    ddl_timeline_id integer  NOT NULL DEFAULT 1 CHECK (ddl_timeline_id >= 1),
    ddl_lsn         pg_lsn   NOT NULL DEFAULT '0/0'::pg_lsn
);

ALTER TABLE runtime.schema_type_epoch ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.schema_type_epoch FORCE ROW LEVEL SECURITY;

GRANT SELECT ON TABLE runtime.schema_type_epoch TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.schema_type_epoch TO pgaaf_direct_operator;
GRANT ALL ON TABLE runtime.schema_type_epoch TO pgaaf_migration_owner;

CREATE POLICY schema_type_epoch_read ON runtime.schema_type_epoch
    FOR SELECT TO pgaaf_gateway_role, pgaaf_direct_operator USING (true);
CREATE POLICY schema_type_epoch_write ON runtime.schema_type_epoch
    FOR ALL TO pgaaf_migration_owner USING (true) WITH CHECK (true);

INSERT INTO runtime.schema_type_epoch (id, epoch, ddl_timeline_id, ddl_lsn)
VALUES (1, 1, 1, '0/0'::pg_lsn)
ON CONFLICT (id) DO NOTHING;

CREATE TABLE runtime.contract_type_facets (
    type_schema           text                         NOT NULL,
    type_name             text                         NOT NULL,
    type_kind             runtime.contract_type_kind   NOT NULL,
    facets_json           runtime.no_null_jsonb_object NOT NULL,
    active_enum_labels    runtime.no_null_ident_array  NOT NULL DEFAULT '{}',
    constraint_def_sha256 runtime.sha256_bytes         NOT NULL,
    PRIMARY KEY (type_schema, type_name)
);

ALTER TABLE runtime.contract_type_facets ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.contract_type_facets FORCE ROW LEVEL SECURITY;

GRANT SELECT ON TABLE runtime.contract_type_facets TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.contract_type_facets TO pgaaf_direct_operator;
GRANT ALL ON TABLE runtime.contract_type_facets TO pgaaf_migration_owner;

CREATE POLICY contract_type_facets_read ON runtime.contract_type_facets
    FOR SELECT TO pgaaf_gateway_role, pgaaf_direct_operator USING (true);
CREATE POLICY contract_type_facets_write ON runtime.contract_type_facets
    FOR ALL TO pgaaf_migration_owner USING (true) WITH CHECK (true);

-- ---------------------------------------------------------------------------
-- 3. Typed contract_metadata, zero-NULL contract_task_bindings, v_contract_realization & discover_surface (A5, 0507, 0516 q3)
-- ---------------------------------------------------------------------------

CREATE TYPE runtime.primitive_kind AS ENUM ('command', 'query', 'event', 'policy');
CREATE TYPE runtime.mcp_tier AS ENUM ('core', 'extended', 'hidden');

CREATE TABLE runtime.contract_metadata (
    contract_id          text                            PRIMARY KEY,
    proc_oid             regprocedure                    NOT NULL UNIQUE,
    primitive_kind       runtime.primitive_kind          NOT NULL,
    summary              text                            NOT NULL CHECK (pg_catalog.char_length(pg_catalog.btrim(summary)) > 0),
    required_roles       runtime.no_null_ident_array     NOT NULL DEFAULT '{}'::text[],
    surface_visibility   runtime.surface_visibility_list NOT NULL DEFAULT ARRAY['cli', 'http', 'mcp', 'web', 'tui', 'desktop-slint', 'a2ui', 'rex']::runtime.surface_kind[],
    mcp_tier             runtime.mcp_tier                NOT NULL DEFAULT 'extended',
    idempotent           boolean                         NOT NULL DEFAULT false,
    read_only            boolean                         NOT NULL DEFAULT false,
    resource_key_columns runtime.no_null_ident_array     NOT NULL DEFAULT '{}'::text[],
    min_schema_minor     smallint                        NOT NULL DEFAULT 0 CHECK (min_schema_minor >= 0),
    CONSTRAINT chk_query_read_only
        CHECK (primitive_kind <> 'query' OR read_only = true),
    CONSTRAINT chk_resource_derives_from_query
        CHECK (pg_catalog.cardinality(resource_key_columns) = 0 OR primitive_kind = 'query')
);

ALTER TABLE runtime.contract_metadata ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.contract_metadata FORCE ROW LEVEL SECURITY;

CREATE POLICY contract_metadata_visibility ON runtime.contract_metadata
    FOR SELECT
    USING (
        pg_catalog.cardinality(required_roles) = 0
        OR required_roles::text[] && runtime.caller_roles()
    );

CREATE POLICY contract_metadata_migration_owner ON runtime.contract_metadata
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.contract_metadata
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.contract_metadata TO pgaaf_direct_operator;

-- 1:1 100% NOT NULL companion table for Task derivation (0516 q3, preserves A3 attnotnull = true)
CREATE TABLE runtime.contract_task_bindings (
    command_proc_oid regprocedure PRIMARY KEY REFERENCES runtime.contract_metadata (proc_oid) ON DELETE CASCADE,
    event_proc_oid   regprocedure NOT NULL REFERENCES runtime.contract_metadata (proc_oid) ON DELETE RESTRICT
);

ALTER TABLE runtime.contract_task_bindings ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.contract_task_bindings FORCE ROW LEVEL SECURITY;

CREATE POLICY contract_task_bindings_read ON runtime.contract_task_bindings
    FOR SELECT
    USING (
        EXISTS (
            SELECT 1
            FROM runtime.contract_metadata cm
            WHERE cm.proc_oid = command_proc_oid
        )
    );

CREATE POLICY contract_task_bindings_migration_owner ON runtime.contract_task_bindings
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.contract_task_bindings
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.contract_task_bindings TO pgaaf_direct_operator;

CREATE OR REPLACE FUNCTION runtime.validate_contract_task_binding()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_cmd_kind runtime.primitive_kind;
    v_evt_kind runtime.primitive_kind;
BEGIN
    SELECT cm.primitive_kind INTO v_cmd_kind
      FROM runtime.contract_metadata cm
     WHERE cm.proc_oid = NEW.command_proc_oid;

    SELECT cm.primitive_kind INTO v_evt_kind
      FROM runtime.contract_metadata cm
     WHERE cm.proc_oid = NEW.event_proc_oid;

    IF v_cmd_kind <> 'command' THEN
        RAISE EXCEPTION 'contract_task_bindings command_proc_oid must have primitive_kind = command'
            USING ERRCODE = '23514';
    END IF;
    IF v_evt_kind <> 'event' THEN
        RAISE EXCEPTION 'contract_task_bindings event_proc_oid must have primitive_kind = event'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_validate_contract_task_binding
    BEFORE INSERT OR UPDATE ON runtime.contract_task_bindings
    FOR EACH ROW
    EXECUTE FUNCTION runtime.validate_contract_task_binding();

CREATE VIEW runtime.v_contract_realization
WITH (security_invoker = true) AS
SELECT
    cm.contract_id,
    cm.proc_oid,
    n.nspname AS schema_name,
    p.proname AS proc_name,
    cm.primitive_kind,
    cm.summary,
    cm.surface_visibility,
    cm.mcp_tier,
    cm.idempotent,
    cm.read_only,
    cm.resource_key_columns,
    cm.min_schema_minor,
    pg_catalog.pg_get_function_identity_arguments(p.oid) AS identity_args,
    pg_catalog.format_type(p.prorettype, NULL) AS return_type,
    (cm.primitive_kind = 'query' AND pg_catalog.cardinality(cm.resource_key_columns) > 0) AS is_resource,
    (
        cm.primitive_kind = 'command'
        AND EXISTS (
            SELECT 1
            FROM runtime.contract_task_bindings tb
            WHERE tb.command_proc_oid = cm.proc_oid
        )
    ) AS is_task,
    COALESCE(
        (
            SELECT pg_catalog.bool_and(
                ctf.type_name IS NOT NULL
                AND (
                    (
                        t.typtype = 'd'
                        AND ctf.type_kind = 'domain'::runtime.contract_type_kind
                        AND ctf.constraint_def_sha256 = pg_catalog.sha256(
                            pg_catalog.convert_to(
                                COALESCE(
                                    (
                                        SELECT pg_catalog.string_agg(
                                            pg_catalog.pg_get_constraintdef(c.oid), E'\n'
                                            ORDER BY pg_catalog.pg_get_constraintdef(c.oid)
                                        )
                                        FROM pg_catalog.pg_constraint c
                                        WHERE c.contypid = t.oid
                                          AND c.contype IN ('c', 'n')
                                    ),
                                    ''
                                ),
                                'UTF8'
                            )
                        )
                    )
                    OR (
                        t.typtype = 'e'
                        AND ctf.type_kind = 'enum'::runtime.contract_type_kind
                        AND ctf.constraint_def_sha256 = pg_catalog.sha256(''::bytea)
                        AND ctf.active_enum_labels::text[] = COALESCE(
                            (
                                SELECT pg_catalog.array_agg(e.enumlabel::text ORDER BY e.enumsortorder)
                                FROM pg_catalog.pg_enum e
                                WHERE e.enumtypid = t.oid
                            ),
                            '{}'::text[]
                        )
                    )
                )
            )
            FROM (
                SELECT DISTINCT cand.type_oid
                FROM (
                    SELECT
                        CASE
                            WHEN t0.typlen = -1 AND t0.typelem <> 0 AND t0.typcategory = 'A' THEN t0.typelem
                            ELSE t0.oid
                        END AS type_oid
                    FROM pg_catalog.unnest(
                        COALESCE(p.proallargtypes, p.proargtypes::oid[]) || ARRAY[p.prorettype]
                    ) AS raw_oid
                    JOIN pg_catalog.pg_type t0 ON t0.oid = raw_oid
                    UNION
                    SELECT t1.typbasetype AS type_oid
                    FROM pg_catalog.unnest(
                        COALESCE(p.proallargtypes, p.proargtypes::oid[]) || ARRAY[p.prorettype]
                    ) AS raw_oid
                    JOIN pg_catalog.pg_type t0 ON t0.oid = raw_oid
                    JOIN pg_catalog.pg_type t1 ON t1.oid = CASE
                        WHEN t0.typlen = -1 AND t0.typelem <> 0 AND t0.typcategory = 'A' THEN t0.typelem
                        ELSE t0.oid
                    END
                    WHERE t1.typtype = 'd' AND t1.typbasetype <> 0
                ) cand
            ) u
            JOIN pg_catalog.pg_type t ON t.oid = u.type_oid
            JOIN pg_catalog.pg_namespace tn ON tn.oid = t.typnamespace
            LEFT JOIN runtime.contract_type_facets ctf
                ON ctf.type_schema = tn.nspname
               AND ctf.type_name = t.typname
            WHERE tn.nspname NOT IN ('pg_catalog', 'information_schema', 'runtime')
              AND t.typtype IN ('d', 'e')
        ),
        true
    ) AS constraint_hash_matches
FROM runtime.contract_metadata cm
INNER JOIN pg_catalog.pg_proc p ON p.oid = cm.proc_oid
INNER JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace;

GRANT SELECT ON TABLE runtime.v_contract_realization TO pgaaf_gateway_role, pgaaf_direct_operator;

-- ---------------------------------------------------------------------------
-- 4. Pruned v3 error_catalog (0507 §5.4: P0008 and P0014 structurally blocked)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.error_catalog (
    sqlstate         char(5)  PRIMARY KEY CHECK (sqlstate ~ '^[0-9A-Z]{5}$'),
    error_code       text     NOT NULL UNIQUE,
    http_status      smallint NOT NULL CHECK (http_status BETWEEN 400 AND 599),
    cli_exit_code    smallint NOT NULL CHECK (cli_exit_code BETWEEN 1 AND 125),
    mcp_is_error     boolean  NOT NULL DEFAULT true,
    retryable        boolean  NOT NULL DEFAULT false,
    problem_type_uri text     NOT NULL,
    title            text     NOT NULL,
    detail_template  text                 NOT NULL,
    surface_tier     runtime.surface_tier NOT NULL,
    CONSTRAINT chk_no_pruned_v2_codes
        CHECK (sqlstate NOT IN ('P0008', 'P0014'))
);

INSERT INTO runtime.error_catalog (
    sqlstate, error_code, http_status, cli_exit_code, mcp_is_error, retryable,
    problem_type_uri, title, detail_template, surface_tier
) VALUES
    ('P0001', 'DOMAIN_RULE_VIOLATION',        422, 65, true, false, 'urn:pgaaf:error:domain-rule-violation',      'Domain Rule Violation',            'Pure decision rejected command invariant.',               'domain'),
    ('P0002', 'RESOURCE_NOT_FOUND',           404, 66, true, false, 'urn:pgaaf:error:resource-not-found',         'Resource Not Found',               'Target entity or aggregate was not found.',               'domain'),
    ('P0003', 'INVALID_CAUSAL_CURSOR',        400, 64, true, false, 'urn:pgaaf:error:invalid-causal-cursor',      'Invalid Causal Cursor',            'Malformed PgLsn or timeline cursor.',                     'gateway'),
    ('P0004', 'POLICY_EPOCH_STALE',           409, 75, true, true,  'urn:pgaaf:error:policy-epoch-stale',         'Policy Epoch Stale',               'Principal policy epoch advanced; rediscover surface.',    'gateway'),
    ('P0005', 'UNAUTHORIZED_PRINCIPAL',       401, 77, true, false, 'urn:pgaaf:error:unauthorized-principal',     'Unauthorized Principal',           'Missing or unverified principal binding.',                'gateway'),
    ('P0006', 'FORBIDDEN_OPERATION',          403, 77, true, false, 'urn:pgaaf:error:forbidden-operation',        'Forbidden Operation',              'Operation denied by FORCE RLS or role policy.',           'kernel'),
    ('P0007', 'IMMUTABLE_FACT_LEDGER',        403, 77, true, false, 'urn:pgaaf:error:immutable-fact-ledger',      'Immutable Fact Ledger',            'Append-only fact ledger mutation is forbidden.',          'kernel'),
    ('P0009', 'PRECONDITION_CONFLICT',        409, 75, true, true,  'urn:pgaaf:error:precondition-conflict',      'Precondition Conflict',            'Optimistic concurrency ledger_seq mismatch.',             'kernel'),
    ('P0010', 'IDEMPOTENCY_PAYLOAD_MISMATCH', 409, 65, true, false, 'urn:pgaaf:error:idempotency-mismatch',       'Idempotency Payload Mismatch',     'Idempotency key reused with different request_sha256.',   'kernel'),
    ('P0011', 'CAUSAL_WAIT_TIMEOUT',          503, 75, true, true,  'urn:pgaaf:error:causal-wait-timeout',        'Causal Wait Timeout',              'Standby causal wait budget exhausted.',                   'gateway'),
    ('P0012', 'UNSUPPORTED_SCHEMA_MAJOR',     400, 64, true, false, 'urn:pgaaf:error:unsupported-schema-major',   'Unsupported Schema Major',         'Unsupported discover_surface client major version.',      'kernel'),
    ('P0013', 'RATE_OR_BUDGET_EXCEEDED',      429, 75, true, true,  'urn:pgaaf:error:rate-or-budget-exceeded',    'Rate or Budget Exceeded',          'Subscription quota or surface token budget exceeded.',    'gateway'),
    ('P0016', 'TENANT_OFFBOARDED',            410, 77, true, false, 'urn:pgaaf:error:tenant-offboarded',          'Tenant Offboarded',                'Tenant is offboarded and its encryption keys are destroyed.', 'kernel'),
    ('23P01', 'TEMPORAL_OVERLAP_VIOLATION',   409, 65, true, false, 'urn:pgaaf:error:temporal-overlap',           'Temporal Exclusion Violation',     'Overlapping temporal range rejected by WITHOUT OVERLAPS.','kernel'),
    ('23502', 'NOT_NULL_VIOLATION',           400, 65, true, false, 'urn:pgaaf:error:not-null-violation',         'Not Null Violation',               'Required non-null attribute was missing.',                'kernel'),
    ('23505', 'UNIQUE_CONSTRAINT_CONFLICT',   409, 65, true, false, 'urn:pgaaf:error:unique-constraint-conflict', 'Unique Constraint Conflict',       'Duplicate unique key violation.',                         'kernel'),
    ('23503', 'FOREIGN_KEY_VIOLATION',        422, 65, true, false, 'urn:pgaaf:error:foreign-key-violation',      'Foreign Key Violation',            'Referenced parent entity does not exist.',                'kernel'),
    ('40001', 'SERIALIZATION_FAILURE',        409, 75, true, true,  'urn:pgaaf:error:serialization-failure',      'Serialization Failure',            'Retryable transaction serialization failure.',            'kernel'),
    ('42501', 'INSUFFICIENT_PRIVILEGE',       403, 77, true, false, 'urn:pgaaf:error:insufficient-privilege',     'Insufficient Privilege',           'PostgreSQL privilege or FORCE RLS denial.',               'kernel'),
    ('55P03', 'LOCK_NOT_AVAILABLE',           503, 75, true, true,  'urn:pgaaf:error:lock-not-available',         'Lock Not Available',               'Bounded lock wait timeout reached.',                      'kernel'),
    ('57014', 'STATEMENT_TIMEOUT',            504, 75, true, true,  'urn:pgaaf:error:statement-timeout',          'Statement Timeout',                'PostgreSQL statement timeout exceeded.',                  'kernel');

GRANT SELECT ON TABLE runtime.error_catalog
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.error_catalog TO pgaaf_direct_operator;

CREATE OR REPLACE FUNCTION runtime.discover_surface(
    p_surface text DEFAULT 'all',
    p_client_major integer DEFAULT 3,
    p_mcp_tier text DEFAULT 'core'
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_epoch bigint;
    v_ops   jsonb;
    v_types jsonb;
    v_errs  jsonb;
BEGIN
    IF p_client_major <> 3 THEN
        RAISE EXCEPTION 'Unsupported discover_surface major version %', p_client_major
            USING ERRCODE = 'P0012';
    END IF;

    SELECT COALESCE(MAX(pb.policy_epoch), 1)
      INTO v_epoch
      FROM runtime.principal_bindings pb;

    SELECT COALESCE(
        pg_catalog.jsonb_agg(
            pg_catalog.jsonb_build_object(
                'contract_id', v.contract_id,
                'schema', v.schema_name,
                'proc', v.proc_name,
                'primitive', v.primitive_kind,
                'summary', v.summary,
                'args', v.identity_args,
                'arg_specs', COALESCE(
                    (
                        SELECT pg_catalog.jsonb_agg(
                            pg_catalog.jsonb_build_object(
                                'name', pg_catalog.regexp_replace(
                                    COALESCE(p.proargnames[a.ord], 'arg' || a.ord::text),
                                    '^p_',
                                    ''
                                ),
                                'type_ref', CASE
                                    WHEN tn.nspname = 'pg_catalog' THEN pg_catalog.format_type(t.oid, NULL)
                                    WHEN t.typlen = -1 AND t.typelem <> 0 AND t.typcategory = 'A' THEN
                                        (
                                            SELECT CASE
                                                WHEN en.nspname = 'pg_catalog' THEN pg_catalog.format_type(et.oid, NULL) || '[]'
                                                ELSE en.nspname || '.' || et.typname || '[]'
                                            END
                                            FROM pg_catalog.pg_type et
                                            JOIN pg_catalog.pg_namespace en ON en.oid = et.typnamespace
                                            WHERE et.oid = t.typelem
                                        )
                                    ELSE tn.nspname || '.' || t.typname
                                END,
                                'required', (a.ord <= (p.pronargs - p.pronargdefaults))
                            ) ORDER BY a.ord
                        )
                        FROM pg_catalog.pg_proc p
                        CROSS JOIN LATERAL pg_catalog.unnest(p.proargtypes::oid[]) WITH ORDINALITY AS a(arg_oid, ord)
                        JOIN pg_catalog.pg_type t ON t.oid = a.arg_oid
                        JOIN pg_catalog.pg_namespace tn ON tn.oid = t.typnamespace
                        WHERE p.oid = v.proc_oid
                    ),
                    '[]'::jsonb
                ),
                'returns', v.return_type,
                'idempotent', v.idempotent,
                'read_only', v.read_only,
                'is_resource', v.is_resource,
                'resource_key_columns', v.resource_key_columns,
                'is_task', v.is_task,
                'mcp_tier', v.mcp_tier
            ) ORDER BY v.contract_id
        ),
        '[]'::jsonb
    )
      INTO v_ops
      FROM runtime.v_contract_realization v
     WHERE (p_surface = 'all' OR p_surface::runtime.surface_kind = ANY(v.surface_visibility))
       AND (p_surface <> 'mcp' OR p_mcp_tier = 'all' OR v.mcp_tier::text = p_mcp_tier);

    SELECT COALESCE(
        pg_catalog.jsonb_object_agg(
            ref_types.type_ref,
            pg_catalog.jsonb_strip_nulls(
                pg_catalog.jsonb_build_object(
                    'kind', CASE ref_types.typtype
                        WHEN 'd' THEN 'domain'
                        WHEN 'e' THEN 'enum'
                        WHEN 'r' THEN 'range'
                        ELSE 'other'
                    END,
                    'base', CASE
                        WHEN ref_types.typtype = 'd' THEN pg_catalog.format_type(ref_types.typbasetype, NULL)
                        ELSE NULL
                    END,
                    'enum', CASE
                        WHEN ref_types.typtype = 'e' THEN COALESCE(
                            (
                                SELECT pg_catalog.jsonb_agg(e.enumlabel ORDER BY e.enumsortorder)
                                FROM pg_catalog.pg_enum e
                                WHERE e.enumtypid = ref_types.type_oid
                                  AND (
                                      ref_types.type_schema = 'runtime'
                                      OR (
                                          ref_types.active_enum_labels IS NOT NULL
                                          AND e.enumlabel::text = ANY(ref_types.active_enum_labels::text[])
                                      )
                                  )
                            ),
                            '[]'::jsonb
                        )
                        ELSE NULL
                    END,
                    'facets', COALESCE(ref_types.facets_json::jsonb, '{}'::jsonb)
                )
            )
            ORDER BY ref_types.type_ref
        ),
        '{}'::jsonb
    )
      INTO v_types
      FROM (
          SELECT DISTINCT
              t.oid AS type_oid,
              tn.nspname AS type_schema,
              tn.nspname || '.' || t.typname AS type_ref,
              t.typtype,
              t.typbasetype,
              ctf.facets_json,
              ctf.active_enum_labels
          FROM runtime.v_contract_realization v
          JOIN pg_catalog.pg_proc p ON p.oid = v.proc_oid
          CROSS JOIN LATERAL pg_catalog.unnest(COALESCE(p.proallargtypes, p.proargtypes::oid[])) AS raw_oid
          JOIN pg_catalog.pg_type t0 ON t0.oid = raw_oid
          JOIN pg_catalog.pg_type t ON t.oid = CASE
              WHEN t0.typlen = -1 AND t0.typelem <> 0 AND t0.typcategory = 'A' THEN t0.typelem
              ELSE t0.oid
          END
          JOIN pg_catalog.pg_namespace tn ON tn.oid = t.typnamespace
          LEFT JOIN runtime.contract_type_facets ctf
              ON ctf.type_schema = tn.nspname
             AND ctf.type_name = t.typname
          WHERE (p_surface = 'all' OR p_surface::runtime.surface_kind = ANY(v.surface_visibility))
            AND (p_surface <> 'mcp' OR p_mcp_tier = 'all' OR v.mcp_tier::text = p_mcp_tier)
            AND tn.nspname NOT IN ('pg_catalog', 'information_schema')
            AND t.typtype IN ('d', 'e', 'r')
      ) ref_types;

    SELECT COALESCE(
        pg_catalog.jsonb_agg(
            pg_catalog.jsonb_build_object(
                'sqlstate', pg_catalog.btrim(e.sqlstate),
                'error_code', e.error_code,
                'http_status', e.http_status,
                'cli_exit_code', e.cli_exit_code,
                'mcp_is_error', e.mcp_is_error,
                'retryable', e.retryable,
                'problem_type_uri', e.problem_type_uri,
                'title', e.title
            ) ORDER BY e.sqlstate
        ),
        '[]'::jsonb
    )
      INTO v_errs
      FROM runtime.error_catalog e;

    RETURN pg_catalog.jsonb_build_object(
        'schema_version', '3.3',
        'surface', p_surface,
        'policy_epoch', v_epoch,
        'operations', v_ops,
        'types', v_types,
        'error_catalog', v_errs
    );
END;
$$;

GRANT EXECUTE ON FUNCTION runtime.discover_surface(text, integer, text)
    TO pgaaf_gateway_role, pgaaf_direct_operator;

-- ---------------------------------------------------------------------------
-- 5. 7-day UTC bucket_day range-partitioned command_idempotency (0504 §6.2, 0508 §6.5, 0516 q1)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.command_idempotency (
    tenant_id       uuid                         NOT NULL,
    app_instance_id uuid                         NOT NULL,
    aggregate_key   text                         NOT NULL,
    idempotency_key text                         NOT NULL,
    bucket_day      date                         NOT NULL DEFAULT (pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date,
    request_sha256  runtime.sha256_bytes         NOT NULL,
    attempt_id      uuid                         NOT NULL,
    public_id       uuid                         NOT NULL,
    ledger_seq      bigint                       NOT NULL,
    detail          runtime.no_null_jsonb_object NOT NULL,
    created_at      timestamptz                  NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)
) PARTITION BY RANGE (bucket_day);

SELECT runtime.ensure_tenant_instance_rls('runtime.command_idempotency'::regclass, 'command_idempotency_tenant_instance_isolation');

GRANT SELECT, INSERT, UPDATE ON TABLE runtime.command_idempotency TO pgaaf_kernel_exec;
GRANT MAINTAIN ON TABLE runtime.command_idempotency TO pgaaf_direct_operator;

CREATE OR REPLACE FUNCTION runtime.ensure_idempotency_partition(p_day date)
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_part_name text := 'command_idempotency_' || pg_catalog.to_char(p_day, 'YYYYMMDD');
    v_next_day  date := p_day + 1;
BEGIN
    EXECUTE pg_catalog.format(
        'CREATE TABLE IF NOT EXISTS runtime.%I PARTITION OF runtime.command_idempotency FOR VALUES FROM (%L) TO (%L)',
        v_part_name,
        p_day,
        v_next_day
    );
    EXECUTE pg_catalog.format(
        'GRANT MAINTAIN ON TABLE runtime.%I TO pgaaf_direct_operator',
        v_part_name
    );
END;
$$;

-- Provision rolling 15-day UTC window (-7..+7 days) at bootstrap
DO $$
DECLARE
    v_base date := (pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date;
    v_off  integer;
BEGIN
    FOR v_off IN -7..7 LOOP
        PERFORM runtime.ensure_idempotency_partition(v_base + v_off);
    END LOOP;
END;
$$;

-- ---------------------------------------------------------------------------
-- 6. Zero-NULL outbox_seq FIFO transactional outbox (0504 §6.3, 0515 q8)
-- ---------------------------------------------------------------------------

CREATE TYPE runtime.outbox_status AS ENUM ('pending', 'in_flight', 'delivered', 'dead_letter');
CREATE TYPE runtime.outbox_ordering AS ENUM ('strict_fifo', 'relaxed');

CREATE TABLE runtime.outbox (
    outbox_seq      bigint                  GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tenant_id       uuid                    NOT NULL,
    app_instance_id uuid                    NOT NULL,
    aggregate_key   text                    NOT NULL,
    intent_type     text                    NOT NULL,
    ordering        runtime.outbox_ordering      NOT NULL DEFAULT 'strict_fifo',
    payload_json    runtime.no_null_jsonb_object NOT NULL,
    status          runtime.outbox_status        NOT NULL DEFAULT 'pending',
    attempt_count   integer                 NOT NULL DEFAULT 0 CHECK (attempt_count >= 0),
    max_attempts    integer                 NOT NULL DEFAULT 10 CHECK (max_attempts > 0),
    available_at    timestamptz             NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    lease_token     uuid                    NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000'::uuid,
    last_error      text                    NOT NULL DEFAULT '',
    created_at      timestamptz             NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    commit_tli      integer                 NOT NULL DEFAULT 1 CHECK (commit_tli >= 1),
    commit_lsn      pg_lsn                  NOT NULL DEFAULT '0/0'::pg_lsn,
    contract_id     text                    NOT NULL DEFAULT '',
    channel         text                    NOT NULL DEFAULT ''
);

CREATE INDEX idx_outbox_claimable
    ON runtime.outbox (status, available_at, outbox_seq)
    WHERE status IN ('pending', 'in_flight');

CREATE INDEX idx_outbox_aggregate_fifo
    ON runtime.outbox (tenant_id, app_instance_id, aggregate_key, outbox_seq)
    WHERE status IN ('pending', 'in_flight', 'dead_letter');

CREATE INDEX idx_outbox_sse_backfill
    ON runtime.outbox (tenant_id, app_instance_id, outbox_seq);

CREATE INDEX idx_outbox_delivered_prune
    ON runtime.outbox (created_at, outbox_seq)
    WHERE status = 'delivered';

ALTER TABLE runtime.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.outbox FORCE ROW LEVEL SECURITY;

-- Scoped pgaaf_kernel_exec access strictly on runtime.outbox for cross-tenant worker claim/ack/nack (0504 §4.3, 0516 q5)
CREATE POLICY outbox_kernel_and_tenant_instance ON runtime.outbox
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR (
            tenant_id = runtime.current_tenant_id()
            AND app_instance_id = runtime.current_app_instance_id()
        )
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR (
            tenant_id = runtime.current_tenant_id()
            AND app_instance_id = runtime.current_app_instance_id()
        )
    );

CREATE POLICY outbox_migration_owner ON runtime.outbox
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

REVOKE ALL ON TABLE runtime.outbox FROM PUBLIC, pgaaf_outbox_worker, pgaaf_gateway_role, pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE runtime.outbox TO pgaaf_kernel_exec;
GRANT MAINTAIN ON TABLE runtime.outbox TO pgaaf_direct_operator;
GRANT USAGE ON SEQUENCE runtime.outbox_outbox_seq_seq TO pgaaf_kernel_exec;

CREATE OR REPLACE FUNCTION runtime.trg_outbox_commit_order()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    -- Serialize per-(tenant_id, app_instance_id) outbox_seq assignment until COMMIT so
    -- concurrent transactions cannot commit a lower outbox_seq after a higher one.
    PERFORM pg_catalog.pg_advisory_xact_lock(
        pg_catalog.hashtextextended(
            'runtime.outbox:' || NEW.tenant_id::text || ':' || NEW.app_instance_id::text,
            0
        )
    );
    NEW.outbox_seq := pg_catalog.nextval('runtime.outbox_outbox_seq_seq'::regclass);
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_outbox_commit_order ON runtime.outbox;
CREATE TRIGGER trg_outbox_commit_order
    BEFORE INSERT ON runtime.outbox
    FOR EACH ROW
    EXECUTE FUNCTION runtime.trg_outbox_commit_order();

-- ---------------------------------------------------------------------------
-- 7. Append-only ledger guard & per-leaf partition helper (A3, 0508 §6.5)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION runtime.forbid_ledger_mutation()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    RAISE EXCEPTION 'Append-only ledger mutation forbidden on %', TG_TABLE_NAME
        USING ERRCODE = 'P0007';
END;
$$;

CREATE TRIGGER trg_tenant_offboarding_receipt_immutable
    BEFORE UPDATE OR DELETE ON runtime.tenant_offboarding_receipt
    FOR EACH ROW
    EXECUTE FUNCTION runtime.forbid_ledger_mutation();
ALTER TABLE runtime.tenant_offboarding_receipt ENABLE ALWAYS TRIGGER trg_tenant_offboarding_receipt_immutable;

CREATE TRIGGER trg_tenant_offboarding_receipt_immutable_trunc
    BEFORE TRUNCATE ON runtime.tenant_offboarding_receipt
    FOR EACH STATEMENT
    EXECUTE FUNCTION runtime.forbid_ledger_mutation();
ALTER TABLE runtime.tenant_offboarding_receipt ENABLE ALWAYS TRIGGER trg_tenant_offboarding_receipt_immutable_trunc;

CREATE OR REPLACE FUNCTION runtime.ensure_ledger_partition(
    p_parent regclass,
    p_leaf_schema text,
    p_leaf_table text,
    p_from timestamptz,
    p_to timestamptz
)
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_fq_leaf  text := pg_catalog.format('%I.%I', p_leaf_schema, p_leaf_table);
    v_trg_name text := p_leaf_table || '_immutable';
BEGIN
    EXECUTE pg_catalog.format(
        'CREATE TABLE IF NOT EXISTS %s PARTITION OF %s FOR VALUES FROM (%L) TO (%L)',
        v_fq_leaf,
        p_parent,
        p_from,
        p_to
    );

    EXECUTE pg_catalog.format(
        'REVOKE UPDATE, DELETE, TRUNCATE ON TABLE %s FROM PUBLIC, pgaaf_gateway_role, pgaaf_direct_operator',
        v_fq_leaf
    );
    EXECUTE pg_catalog.format(
        'GRANT MAINTAIN ON TABLE %s TO pgaaf_direct_operator',
        v_fq_leaf
    );

    EXECUTE pg_catalog.format('DROP TRIGGER IF EXISTS %I ON %s', v_trg_name, v_fq_leaf);
    EXECUTE pg_catalog.format(
        'CREATE TRIGGER %I BEFORE UPDATE OR DELETE ON %s FOR EACH ROW EXECUTE FUNCTION runtime.forbid_ledger_mutation()',
        v_trg_name,
        v_fq_leaf
    );
    EXECUTE pg_catalog.format(
        'ALTER TABLE %s ENABLE ALWAYS TRIGGER %I',
        v_fq_leaf,
        v_trg_name
    );

    EXECUTE pg_catalog.format('DROP TRIGGER IF EXISTS %I ON %s', v_trg_name || '_trunc', v_fq_leaf);
    EXECUTE pg_catalog.format(
        'CREATE TRIGGER %I BEFORE TRUNCATE ON %s FOR EACH STATEMENT EXECUTE FUNCTION runtime.forbid_ledger_mutation()',
        v_trg_name || '_trunc',
        v_fq_leaf
    );
    EXECUTE pg_catalog.format(
        'ALTER TABLE %s ENABLE ALWAYS TRIGGER %I',
        v_fq_leaf,
        v_trg_name || '_trunc'
    );
END;
$$;

-- ---------------------------------------------------------------------------
-- 8. Schema migrations ledger (0508 §6.5, 0529 Q3 / ADR-033 append-only action)
-- ---------------------------------------------------------------------------

CREATE TYPE runtime.migration_action AS ENUM ('apply', 'upgrade', 'rollback');

CREATE TABLE runtime.schema_migrations (
    migration_seq  bigint                   GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    package_sha256 runtime.sha256_bytes     NOT NULL,
    schema_name    text                     NOT NULL,
    forma_ir_ver   text                     NOT NULL,
    action         runtime.migration_action NOT NULL DEFAULT 'apply'::runtime.migration_action,
    applied_by     text                     NOT NULL DEFAULT SYSTEM_USER,
    applied_at     timestamptz              NOT NULL DEFAULT pg_catalog.clock_timestamp()
);

CREATE INDEX IF NOT EXISTS idx_schema_migrations_schema_seq
    ON runtime.schema_migrations (schema_name, migration_seq DESC);

-- Existing pre-M8.1 databases upgrade via sql/kernel/migrations/20261221_m8_1_schema_migrations_action.sql (0529 Q3).

-- Idempotent upgrade path for pre-Wave-3 char(64) package_sha256 columns (0526 §13.1.3)
DO $$
DECLARE
    v_conname text;
BEGIN
    IF EXISTS (
        SELECT 1
        FROM pg_catalog.pg_attribute a
        JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'runtime'
          AND c.relname = 'schema_migrations'
          AND a.attname = 'package_sha256'
          AND a.atttypid = 'pg_catalog.bpchar'::regtype
    ) THEN
        FOR v_conname IN
            SELECT con.conname
            FROM pg_catalog.pg_constraint con
            JOIN pg_catalog.pg_class c ON c.oid = con.conrelid
            JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = 'runtime'
              AND c.relname = 'schema_migrations'
              AND con.contype = 'c'
              AND pg_catalog.pg_get_constraintdef(con.oid) LIKE '%package_sha256%'
        LOOP
            EXECUTE pg_catalog.format(
                'ALTER TABLE runtime.schema_migrations DROP CONSTRAINT %I',
                v_conname
            );
        END LOOP;
        ALTER TABLE runtime.schema_migrations
            ALTER COLUMN package_sha256 TYPE runtime.sha256_bytes
            USING pg_catalog.decode(pg_catalog.btrim(package_sha256), 'hex');
    END IF;
END;
$$;

GRANT SELECT ON TABLE runtime.schema_migrations
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE runtime.schema_migrations TO pgaaf_direct_operator;

-- Operator replay/skip for dead_letter outbox rows (granted strictly to pgaaf_migration_owner / dba-ops)
CREATE OR REPLACE FUNCTION runtime.outbox_operator_replay(p_outbox_seq bigint)
RETURNS boolean
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_updated integer;
BEGIN
    UPDATE runtime.outbox
       SET status = 'pending',
           attempt_count = 0,
           available_at = pg_catalog.clock_timestamp(),
           lease_token = '00000000-0000-0000-0000-000000000000'::uuid,
           last_error = ''
     WHERE outbox_seq = p_outbox_seq
       AND status = 'dead_letter';

    GET DIAGNOSTICS v_updated = ROW_COUNT;
    RETURN v_updated = 1;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.outbox_operator_skip(p_outbox_seq bigint)
RETURNS boolean
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_updated integer;
BEGIN
    UPDATE runtime.outbox
       SET status = 'delivered',
           lease_token = '00000000-0000-0000-0000-000000000000'::uuid
     WHERE outbox_seq = p_outbox_seq
       AND status = 'dead_letter';

    GET DIAGNOSTICS v_updated = ROW_COUNT;
    RETURN v_updated = 1;
END;
$$;

REVOKE ALL ON FUNCTION runtime.outbox_operator_replay(bigint) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_operator_skip(bigint) FROM PUBLIC;

-- Read-only outbox enqueue-age snapshot for least-privilege gateway, outbox worker, and direct operator telemetry.
-- Exposes only non-identifying (status, app_db, lag_seconds) and samples each state independently so
-- retained dead_letter rows never starve pending or in_flight lag observations (A2 / ADR-059).
CREATE OR REPLACE FUNCTION runtime.outbox_lag_snapshot(
    p_limit integer DEFAULT 200
)
RETURNS TABLE (
    status text,
    app_db text,
    lag_seconds double precision
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_limit integer := GREATEST(1, COALESCE(p_limit, 200));
BEGIN
    RETURN QUERY
    (
        SELECT
            o.status::text AS status,
            pg_catalog.split_part(o.aggregate_key, '.', 1) AS app_db,
            GREATEST(
                0.0::double precision,
                EXTRACT(EPOCH FROM (pg_catalog.clock_timestamp() - o.created_at))::double precision
            ) AS lag_seconds
        FROM runtime.outbox o
        WHERE o.status = 'pending'
        ORDER BY o.created_at ASC
        LIMIT v_limit
    )
    UNION ALL
    (
        SELECT
            o.status::text AS status,
            pg_catalog.split_part(o.aggregate_key, '.', 1) AS app_db,
            GREATEST(
                0.0::double precision,
                EXTRACT(EPOCH FROM (pg_catalog.clock_timestamp() - o.created_at))::double precision
            ) AS lag_seconds
        FROM runtime.outbox o
        WHERE o.status = 'in_flight'
        ORDER BY o.created_at ASC
        LIMIT v_limit
    )
    UNION ALL
    (
        SELECT
            o.status::text AS status,
            pg_catalog.split_part(o.aggregate_key, '.', 1) AS app_db,
            GREATEST(
                0.0::double precision,
                EXTRACT(EPOCH FROM (pg_catalog.clock_timestamp() - o.created_at))::double precision
            ) AS lag_seconds
        FROM runtime.outbox o
        WHERE o.status = 'dead_letter'
        ORDER BY o.created_at ASC
        LIMIT v_limit
    );
END;
$$;

REVOKE ALL ON FUNCTION runtime.outbox_lag_snapshot(integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION runtime.outbox_lag_snapshot(integer)
    TO pgaaf_gateway_role, pgaaf_outbox_worker, pgaaf_direct_operator;

-- Least-privilege claimed-row enqueue age lookup strictly for pgaaf_outbox_worker (A2).
CREATE OR REPLACE FUNCTION runtime.outbox_claimed_ages(
    p_seqs bigint[]
)
RETURNS TABLE (
    seq bigint,
    lag_seconds double precision
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    RETURN QUERY
    SELECT
        o.outbox_seq AS seq,
        GREATEST(
            0.0::double precision,
            EXTRACT(EPOCH FROM (pg_catalog.clock_timestamp() - o.created_at))::double precision
        ) AS lag_seconds
    FROM runtime.outbox o
    WHERE o.outbox_seq = ANY(p_seqs);
END;
$$;

REVOKE ALL ON FUNCTION runtime.outbox_claimed_ages(bigint[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION runtime.outbox_claimed_ages(bigint[])
    TO pgaaf_outbox_worker;

RESET ROLE;

-- ---------------------------------------------------------------------------
-- 9. SECURITY DEFINER kernel procedures owned by pgaaf_kernel_exec
--    (pgaaf_kernel_exec owns 0 tables; search_path pinned to pg_catalog, pg_temp)
-- ---------------------------------------------------------------------------

GRANT CREATE ON SCHEMA runtime TO pgaaf_kernel_exec;

SET LOCAL ROLE pgaaf_kernel_exec;

CREATE OR REPLACE FUNCTION runtime.notify_policy_epoch()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF NEW.policy_epoch > OLD.policy_epoch THEN
        PERFORM pg_catalog.pg_notify(
            'pgaaf_policy_epoch',
            pg_catalog.jsonb_build_object(
                'tenant_id', NEW.tenant_id,
                'app_instance_id', NEW.app_instance_id,
                'principal_id', NEW.principal_id,
                'policy_epoch', NEW.policy_epoch
            )::text
        );
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.provision_app_instance(
    p_app_slug text,
    p_instance_name text
)
RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_tenant_id       uuid;
    v_max_instances   integer;
    v_lifecycle_state text;
    v_active_count    integer;
    v_new_id          uuid;
BEGIN
    v_tenant_id := runtime.current_tenant_id();
    IF v_tenant_id IS NULL THEN
        RAISE EXCEPTION 'Untrusted session cannot provision app instance'
            USING ERRCODE = '42501';
    END IF;

    SELECT te.max_app_instances, te.lifecycle_state
      INTO v_max_instances, v_lifecycle_state
      FROM runtime.tenant_entitlements te
     WHERE te.tenant_id = v_tenant_id
     FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Tenant entitlement missing for %', v_tenant_id
            USING ERRCODE = 'P0006';
    END IF;

    IF v_lifecycle_state = 'offboarded' THEN
        RAISE EXCEPTION 'Tenant % is offboarded and its encryption keys are destroyed.', v_tenant_id
            USING ERRCODE = 'P0016';
    END IF;

    SELECT pg_catalog.count(*)::integer
      INTO v_active_count
      FROM runtime.app_instances ai
     WHERE ai.tenant_id = v_tenant_id
       AND ai.status = 'active';

    IF v_active_count >= v_max_instances THEN
        RAISE EXCEPTION 'Subscription app instance quota exceeded (% / %)', v_active_count, v_max_instances
            USING ERRCODE = 'P0013',
                  DETAIL = pg_catalog.jsonb_build_object(
                      'quota_dimension', 'instances',
                      'limit', v_max_instances,
                      'current', v_active_count
                  )::text;
    END IF;

    INSERT INTO runtime.app_instances (tenant_id, app_slug, instance_name)
    VALUES (v_tenant_id, pg_catalog.btrim(p_app_slug), pg_catalog.btrim(p_instance_name))
    RETURNING app_instance_id INTO v_new_id;

    RETURN v_new_id;
END;
$$;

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

REVOKE ALL ON FUNCTION runtime.trg_enforce_temporal_insert_quota() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION runtime.trg_enforce_temporal_insert_quota() TO pgaaf_migration_owner, pgaaf_kernel_exec;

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

CREATE OR REPLACE FUNCTION runtime.outbox_claim(
    p_batch_size integer DEFAULT 10,
    p_lease_ms integer DEFAULT 30000
)
RETURNS TABLE (
    outbox_seq bigint,
    tenant_id uuid,
    app_instance_id uuid,
    aggregate_key text,
    intent_type text,
    ordering runtime.outbox_ordering,
    payload_json jsonb,
    attempt_count integer,
    max_attempts integer,
    lease_token uuid
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_now timestamptz := pg_catalog.clock_timestamp();
BEGIN
    RETURN QUERY
    WITH picked AS (
        SELECT o.outbox_seq
        FROM runtime.outbox o
        WHERE o.status IN ('pending', 'in_flight')
          AND o.available_at <= v_now
          AND (
              o.ordering = 'relaxed'
              OR NOT EXISTS (
                  SELECT 1
                  FROM runtime.outbox earlier
                  WHERE earlier.tenant_id = o.tenant_id
                    AND earlier.app_instance_id = o.app_instance_id
                    AND earlier.aggregate_key = o.aggregate_key
                    AND earlier.outbox_seq < o.outbox_seq
                    AND earlier.status IN ('pending', 'in_flight', 'dead_letter')
              )
          )
        ORDER BY o.outbox_seq ASC
        LIMIT p_batch_size
        FOR UPDATE SKIP LOCKED
    )
    UPDATE runtime.outbox o
       SET status = 'in_flight',
           attempt_count = o.attempt_count + 1,
           lease_token = pg_catalog.uuidv7(),
           available_at = v_now + pg_catalog.make_interval(secs => (p_lease_ms::double precision / 1000.0))
      FROM picked
     WHERE o.outbox_seq = picked.outbox_seq
     RETURNING
        o.outbox_seq,
        o.tenant_id,
        o.app_instance_id,
        o.aggregate_key,
        o.intent_type,
        o.ordering,
        o.payload_json::jsonb,
        o.attempt_count,
        o.max_attempts,
        o.lease_token;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.outbox_ack(
    p_outbox_seq bigint,
    p_lease_token uuid
)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_updated integer;
BEGIN
    UPDATE runtime.outbox
       SET status = 'delivered'
     WHERE outbox_seq = p_outbox_seq
       AND status = 'in_flight'
       AND lease_token = p_lease_token;

    GET DIAGNOSTICS v_updated = ROW_COUNT;
    RETURN v_updated = 1;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.outbox_nack(
    p_outbox_seq bigint,
    p_lease_token uuid,
    p_error text
)
RETURNS runtime.outbox_status
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_status runtime.outbox_status;
BEGIN
    UPDATE runtime.outbox
       SET status = CASE
               WHEN attempt_count >= max_attempts THEN 'dead_letter'::runtime.outbox_status
               ELSE 'pending'::runtime.outbox_status
           END,
           available_at = CASE
               WHEN attempt_count >= max_attempts THEN pg_catalog.clock_timestamp()
               ELSE pg_catalog.clock_timestamp() + pg_catalog.make_interval(
                   secs => LEAST(300.0, POWER(2.0, GREATEST(0, attempt_count - 1)))
               )
           END,
           lease_token = '00000000-0000-0000-0000-000000000000'::uuid,
           last_error = p_error
     WHERE outbox_seq = p_outbox_seq
       AND status = 'in_flight'
       AND lease_token = p_lease_token
    RETURNING status INTO v_status;

    RETURN v_status;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.read_sse_backfill(
    p_after_seq bigint,
    p_client_tli integer,
    p_allowed_contracts text[],
    p_max_events integer DEFAULT 256
)
RETURNS TABLE (
    resync_required boolean,
    resync_reason   text,
    server_tli      integer,
    latest_cursor   text,
    outbox_seq      bigint,
    contract_id     text,
    channel         text,
    commit_tli      integer,
    commit_lsn      pg_lsn,
    payload_json    jsonb
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_tenant_id       uuid;
    v_app_instance_id uuid;
    v_limit           integer;
    v_server_tli      integer;
    v_now_lsn         pg_lsn;
    v_max_seq         bigint;
    v_latest_cursor   text;
    v_rows            jsonb;
BEGIN
    IF NOT runtime.is_trusted_pooled_session() THEN
        RAISE EXCEPTION 'Untrusted session cannot read SSE backfill'
            USING ERRCODE = '42501';
    END IF;

    v_tenant_id := pg_catalog.error_on_null(runtime.current_tenant_id());
    v_app_instance_id := pg_catalog.error_on_null(runtime.current_app_instance_id());
    v_limit := LEAST(GREATEST(COALESCE(p_max_events, 256), 1), 256);

    SELECT c.timeline_id
      INTO v_server_tli
      FROM pg_catalog.pg_control_checkpoint() c;

    IF p_client_tli IS DISTINCT FROM v_server_tli THEN
        SELECT MAX(o.outbox_seq)
          INTO v_max_seq
          FROM runtime.outbox o
         WHERE o.tenant_id = v_tenant_id
           AND o.app_instance_id = v_app_instance_id
           AND o.contract_id <> ''
           AND o.contract_id = ANY(COALESCE(p_allowed_contracts, '{}'::text[]))
           AND o.created_at >= pg_catalog.clock_timestamp() - interval '24 hours';
        v_now_lsn := pg_catalog.pg_current_wal_lsn();
        v_latest_cursor := v_server_tli::text || ':' || v_now_lsn::text || ':' || COALESCE(v_max_seq, 0)::text;
        RETURN QUERY SELECT
            true, 'tli_mismatch'::text, v_server_tli, v_latest_cursor,
            NULL::bigint, NULL::text, NULL::text, NULL::integer, NULL::pg_lsn, NULL::jsonb;
        RETURN;
    END IF;

    IF p_after_seq > 0 AND NOT EXISTS (
        SELECT 1
          FROM runtime.outbox o
         WHERE o.tenant_id = v_tenant_id
           AND o.app_instance_id = v_app_instance_id
           AND o.outbox_seq = p_after_seq
           AND o.created_at >= pg_catalog.clock_timestamp() - interval '24 hours'
    ) THEN
        SELECT MAX(o.outbox_seq)
          INTO v_max_seq
          FROM runtime.outbox o
         WHERE o.tenant_id = v_tenant_id
           AND o.app_instance_id = v_app_instance_id
           AND o.contract_id <> ''
           AND o.contract_id = ANY(COALESCE(p_allowed_contracts, '{}'::text[]))
           AND o.created_at >= pg_catalog.clock_timestamp() - interval '24 hours';
        v_now_lsn := pg_catalog.pg_current_wal_lsn();
        v_latest_cursor := v_server_tli::text || ':' || v_now_lsn::text || ':' || COALESCE(v_max_seq, 0)::text;
        RETURN QUERY SELECT
            true, 'retention_gap'::text, v_server_tli, v_latest_cursor,
            NULL::bigint, NULL::text, NULL::text, NULL::integer, NULL::pg_lsn, NULL::jsonb;
        RETURN;
    END IF;

    -- Materialize bounded rows first, then sample pg_current_wal_lsn() strictly after so
    -- every returned event and latest_cursor carries an LSN >= the commit LSN of all rows.
    SELECT COALESCE(
        pg_catalog.jsonb_agg(
            pg_catalog.jsonb_build_object(
                'outbox_seq', sub.outbox_seq,
                'contract_id', sub.contract_id,
                'channel', sub.channel,
                'payload_json', sub.payload_json::jsonb
            )
            ORDER BY sub.outbox_seq ASC
        ),
        '[]'::jsonb
    )
      INTO v_rows
      FROM (
          SELECT o.outbox_seq, o.contract_id, o.channel, o.payload_json
            FROM runtime.outbox o
           WHERE o.tenant_id = v_tenant_id
             AND o.app_instance_id = v_app_instance_id
             AND o.outbox_seq > p_after_seq
             AND o.contract_id <> ''
             AND o.contract_id = ANY(COALESCE(p_allowed_contracts, '{}'::text[]))
             AND o.created_at >= pg_catalog.clock_timestamp() - interval '24 hours'
           ORDER BY o.outbox_seq ASC
           LIMIT v_limit + 1
      ) sub;

    SELECT MAX(o.outbox_seq)
      INTO v_max_seq
      FROM runtime.outbox o
     WHERE o.tenant_id = v_tenant_id
       AND o.app_instance_id = v_app_instance_id
       AND o.contract_id <> ''
       AND o.contract_id = ANY(COALESCE(p_allowed_contracts, '{}'::text[]))
       AND o.created_at >= pg_catalog.clock_timestamp() - interval '24 hours';

    v_now_lsn := pg_catalog.pg_current_wal_lsn();
    v_latest_cursor := v_server_tli::text || ':' || v_now_lsn::text || ':' || COALESCE(v_max_seq, 0)::text;

    IF pg_catalog.jsonb_array_length(v_rows) > v_limit THEN
        RETURN QUERY SELECT
            true, 'cap_exceeded'::text, v_server_tli, v_latest_cursor,
            NULL::bigint, NULL::text, NULL::text, NULL::integer, NULL::pg_lsn, NULL::jsonb;
        RETURN;
    END IF;

    RETURN QUERY
    SELECT
        false,
        NULL::text,
        v_server_tli,
        v_latest_cursor,
        (elem->>'outbox_seq')::bigint,
        (elem->>'contract_id')::text,
        (elem->>'channel')::text,
        v_server_tli,
        v_now_lsn,
        elem->'payload_json'
      FROM pg_catalog.jsonb_array_elements(v_rows) AS elem;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.list_tenant_keys_for_rotation(
    p_from_version smallint,
    p_to_version smallint,
    p_tenant_id uuid,
    p_after_tenant_id uuid,
    p_after_kid uuid,
    p_limit integer
)
RETURNS TABLE (
    tenant_id uuid,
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
    v_limit integer;
BEGIN
    IF session_user <> 'pgaaf_direct_operator' THEN
        RAISE EXCEPTION 'Only pgaaf_direct_operator may list tenant keys for rotation'
            USING ERRCODE = '42501';
    END IF;

    v_limit := LEAST(GREATEST(COALESCE(p_limit, 100), 1), 1000);

    RETURN QUERY
    SELECT
        tk.tenant_id,
        tk.kid,
        tk.kek_version,
        tk.wrapped_dek,
        tk.key_digest_sha256,
        tk.key_state
      FROM runtime.tenant_keys tk
     WHERE (p_tenant_id IS NULL OR tk.tenant_id = p_tenant_id)
       AND (tk.key_state = 'shredded' OR tk.kek_version IN (p_from_version, p_to_version))
       AND (
           p_after_tenant_id IS NULL
           OR (tk.tenant_id, tk.kid) > (p_after_tenant_id, p_after_kid)
       )
     ORDER BY tk.tenant_id ASC, tk.kid ASC
     LIMIT v_limit;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.rotate_tenant_key(
    p_tenant_id uuid,
    p_kid uuid,
    p_from_version smallint,
    p_to_version smallint,
    p_new_wrapped_dek bytea,
    p_expected_digest text
)
RETURNS text
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_key_state   text;
    v_kek_version smallint;
    v_updated     integer;
BEGIN
    IF session_user <> 'pgaaf_direct_operator' THEN
        RAISE EXCEPTION 'Only pgaaf_direct_operator may rotate tenant keys'
            USING ERRCODE = '42501';
    END IF;

    PERFORM pg_catalog.pg_advisory_xact_lock_shared(
        pg_catalog.hashtextextended('pgaaf:tenant_lifecycle:' || p_tenant_id::text, 0)
    );
    PERFORM pg_catalog.pg_advisory_xact_lock(
        pg_catalog.hashtextextended('runtime.tenant_keys:' || p_tenant_id::text, 0)
    );

    SELECT tk.key_state, tk.kek_version
      INTO v_key_state, v_kek_version
      FROM runtime.tenant_keys tk
     WHERE tk.tenant_id = p_tenant_id
       AND tk.kid = p_kid;

    IF NOT FOUND THEN
        RETURN 'conflict';
    END IF;

    IF v_key_state = 'shredded' THEN
        RETURN 'skipped_shredded';
    END IF;

    IF v_kek_version = p_to_version THEN
        RETURN 'already_current';
    END IF;

    UPDATE runtime.tenant_keys
       SET kek_version = p_to_version,
           wrapped_dek = p_new_wrapped_dek,
           updated_at = pg_catalog.clock_timestamp()
     WHERE tenant_id = p_tenant_id
       AND kid = p_kid
       AND key_state = 'active'
       AND kek_version = p_from_version
       AND key_digest_sha256 = p_expected_digest;

    GET DIAGNOSTICS v_updated = ROW_COUNT;
    IF v_updated = 1 THEN
        RETURN 'rotated';
    END IF;

    RETURN 'conflict';
END;
$$;

REVOKE ALL ON FUNCTION runtime.provision_app_instance(text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.enforce_tenant_quota(bigint, bigint) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.ensure_tenant_key(uuid, smallint, bytea, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_claim(integer, integer) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_ack(bigint, uuid) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_nack(bigint, uuid, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.read_sse_backfill(bigint, integer, text[], integer) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.list_tenant_keys_for_rotation(smallint, smallint, uuid, uuid, uuid, integer) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.rotate_tenant_key(uuid, uuid, smallint, smallint, bytea, text) FROM PUBLIC;

GRANT EXECUTE ON FUNCTION runtime.provision_app_instance(text, text) TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.enforce_tenant_quota(bigint, bigint) TO pgaaf_kernel_exec, pgaaf_gateway_role, pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.ensure_tenant_key(uuid, smallint, bytea, text) TO pgaaf_gateway_role;
GRANT EXECUTE ON FUNCTION runtime.outbox_claim(integer, integer) TO pgaaf_outbox_worker;
GRANT EXECUTE ON FUNCTION runtime.outbox_ack(bigint, uuid) TO pgaaf_outbox_worker;
GRANT EXECUTE ON FUNCTION runtime.outbox_nack(bigint, uuid, text) TO pgaaf_outbox_worker;
GRANT EXECUTE ON FUNCTION runtime.read_sse_backfill(bigint, integer, text[], integer) TO pgaaf_gateway_role;
GRANT EXECUTE ON FUNCTION runtime.list_tenant_keys_for_rotation(smallint, smallint, uuid, uuid, uuid, integer) TO pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.rotate_tenant_key(uuid, uuid, smallint, smallint, bytea, text) TO pgaaf_direct_operator;

RESET ROLE;

REVOKE CREATE ON SCHEMA runtime FROM pgaaf_kernel_exec;

-- Attach policy_epoch trigger owned by pgaaf_migration_owner
SET LOCAL ROLE pgaaf_migration_owner;

CREATE TRIGGER trg_principal_bindings_policy_epoch
    AFTER UPDATE OF policy_epoch ON runtime.principal_bindings
    FOR EACH ROW
    EXECUTE FUNCTION runtime.notify_policy_epoch();

RESET ROLE;
