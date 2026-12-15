-- PGaAF PG 19.0 Kernel Baseline: Runtime Schema (A1-A6, 0504, 0507, 0508, 0515, 0516)
-- All tables owned by pgaaf_migration_owner; 100% attnotnull = true.
-- pgaaf_kernel_exec and pgaaf_outbox_worker own 0 tables.

CREATE SCHEMA IF NOT EXISTS runtime AUTHORIZATION pgaaf_migration_owner;

GRANT USAGE ON SCHEMA runtime TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;

SET LOCAL ROLE pgaaf_migration_owner;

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
    system_user_dn  text        NOT NULL UNIQUE,
    role_grants     text[]      NOT NULL DEFAULT '{}'::text[],
    policy_epoch    bigint      NOT NULL DEFAULT 1 CHECK (policy_epoch >= 1),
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
                    SELECT pb.role_grants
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

-- Composite (tenant_id, app_instance_id) FORCE RLS helper with ZERO pgaaf_kernel_exec bypass (0516 q5)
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
    tenant_id                 uuid        PRIMARY KEY,
    subscription_tier         text        NOT NULL CHECK (pg_catalog.char_length(pg_catalog.btrim(subscription_tier)) > 0),
    max_app_instances         integer     NOT NULL CHECK (max_app_instances >= 1),
    max_entities_per_instance bigint      NOT NULL CHECK (max_entities_per_instance >= 1),
    updated_at                timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp()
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
GRANT SELECT, UPDATE ON TABLE runtime.tenant_entitlements
    TO pgaaf_kernel_exec;

CREATE TABLE runtime.app_instances (
    tenant_id       uuid        NOT NULL,
    app_instance_id uuid        NOT NULL DEFAULT pg_catalog.uuidv7(),
    app_slug        text        NOT NULL CHECK (pg_catalog.char_length(pg_catalog.btrim(app_slug)) > 0),
    instance_name   text        NOT NULL CHECK (pg_catalog.char_length(pg_catalog.btrim(instance_name)) > 0),
    status          text        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended', 'archived')),
    created_at      timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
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
GRANT SELECT, INSERT, UPDATE ON TABLE runtime.app_instances TO pgaaf_kernel_exec;

-- ---------------------------------------------------------------------------
-- 3. Typed contract_metadata, zero-NULL contract_task_bindings, v_contract_realization & discover_surface (A5, 0507, 0516 q3)
-- ---------------------------------------------------------------------------

CREATE TYPE runtime.primitive_kind AS ENUM ('command', 'query', 'event', 'policy');
CREATE TYPE runtime.mcp_tier AS ENUM ('core', 'extended', 'hidden');

CREATE TABLE runtime.contract_metadata (
    contract_id          text                   PRIMARY KEY,
    proc_oid             regprocedure           NOT NULL UNIQUE,
    primitive_kind       runtime.primitive_kind NOT NULL,
    summary              text                   NOT NULL CHECK (pg_catalog.char_length(pg_catalog.btrim(summary)) > 0),
    required_roles       text[]                 NOT NULL DEFAULT '{}'::text[],
    surface_visibility   text[]                 NOT NULL DEFAULT '{cli,http,mcp,web,tui,desktop-slint,a2ui,rex}'::text[],
    mcp_tier             runtime.mcp_tier       NOT NULL DEFAULT 'extended',
    idempotent           boolean                NOT NULL DEFAULT false,
    read_only            boolean                NOT NULL DEFAULT false,
    resource_key_columns text[]                 NOT NULL DEFAULT '{}'::text[],
    min_schema_minor     smallint               NOT NULL DEFAULT 0 CHECK (min_schema_minor >= 0),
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
        OR required_roles && runtime.caller_roles()
    );

CREATE POLICY contract_metadata_migration_owner ON runtime.contract_metadata
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.contract_metadata
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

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
    ) AS is_task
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
    detail_template  text     NOT NULL,
    surface_tier     text     NOT NULL CHECK (surface_tier IN ('kernel', 'gateway', 'domain')),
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
     WHERE (p_surface = 'all' OR p_surface = ANY(v.surface_visibility))
       AND (p_surface <> 'mcp' OR p_mcp_tier = 'all' OR v.mcp_tier::text = p_mcp_tier);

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
        'schema_version', '3.2',
        'surface', p_surface,
        'policy_epoch', v_epoch,
        'operations', v_ops,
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
    tenant_id       uuid        NOT NULL,
    app_instance_id uuid        NOT NULL,
    aggregate_key   text        NOT NULL,
    idempotency_key text        NOT NULL,
    bucket_day      date        NOT NULL DEFAULT (pg_catalog.clock_timestamp() AT TIME ZONE 'UTC')::date,
    request_sha256  bytea       NOT NULL CHECK (pg_catalog.octet_length(request_sha256) = 32),
    receipt_json    jsonb       NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, app_instance_id, aggregate_key, idempotency_key, bucket_day)
) PARTITION BY RANGE (bucket_day);

SELECT runtime.ensure_tenant_instance_rls('runtime.command_idempotency'::regclass, 'command_idempotency_tenant_instance_isolation');

GRANT SELECT, INSERT, UPDATE ON TABLE runtime.command_idempotency TO pgaaf_kernel_exec;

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
    ordering        runtime.outbox_ordering NOT NULL DEFAULT 'strict_fifo',
    payload_json    jsonb                   NOT NULL,
    status          runtime.outbox_status   NOT NULL DEFAULT 'pending',
    attempt_count   integer                 NOT NULL DEFAULT 0 CHECK (attempt_count >= 0),
    max_attempts    integer                 NOT NULL DEFAULT 10 CHECK (max_attempts > 0),
    available_at    timestamptz             NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    lease_token     uuid                    NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000'::uuid,
    last_error      text                    NOT NULL DEFAULT '',
    created_at      timestamptz             NOT NULL DEFAULT pg_catalog.clock_timestamp()
);

CREATE INDEX idx_outbox_claimable
    ON runtime.outbox (status, available_at, outbox_seq)
    WHERE status IN ('pending', 'in_flight');

CREATE INDEX idx_outbox_aggregate_fifo
    ON runtime.outbox (tenant_id, app_instance_id, aggregate_key, outbox_seq)
    WHERE status IN ('pending', 'in_flight', 'dead_letter');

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
-- 8. Schema migrations ledger (0508 §6.5)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.schema_migrations (
    migration_seq  bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    package_sha256 char(64)    NOT NULL UNIQUE CHECK (package_sha256 ~ '^[0-9a-f]{64}$'),
    schema_name    text        NOT NULL,
    forma_ir_ver   text        NOT NULL,
    applied_by     text        NOT NULL DEFAULT SYSTEM_USER,
    applied_at     timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp()
);

GRANT SELECT ON TABLE runtime.schema_migrations
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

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
    v_tenant_id     uuid;
    v_max_instances integer;
    v_active_count  integer;
    v_new_id        uuid;
BEGIN
    v_tenant_id := runtime.current_tenant_id();
    IF v_tenant_id IS NULL THEN
        RAISE EXCEPTION 'Untrusted session cannot provision app instance'
            USING ERRCODE = '42501';
    END IF;

    SELECT te.max_app_instances
      INTO v_max_instances
      FROM runtime.tenant_entitlements te
     WHERE te.tenant_id = v_tenant_id
     FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Tenant entitlement missing for %', v_tenant_id
            USING ERRCODE = 'P0006';
    END IF;

    SELECT pg_catalog.count(*)::integer
      INTO v_active_count
      FROM runtime.app_instances ai
     WHERE ai.tenant_id = v_tenant_id
       AND ai.status = 'active';

    IF v_active_count >= v_max_instances THEN
        RAISE EXCEPTION 'Subscription app instance quota exceeded (% / %)', v_active_count, v_max_instances
            USING ERRCODE = 'P0013';
    END IF;

    INSERT INTO runtime.app_instances (tenant_id, app_slug, instance_name)
    VALUES (v_tenant_id, pg_catalog.btrim(p_app_slug), pg_catalog.btrim(p_instance_name))
    RETURNING app_instance_id INTO v_new_id;

    RETURN v_new_id;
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
        o.payload_json,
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

REVOKE ALL ON FUNCTION runtime.provision_app_instance(text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_claim(integer, integer) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_ack(bigint, uuid) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_nack(bigint, uuid, text) FROM PUBLIC;

GRANT EXECUTE ON FUNCTION runtime.provision_app_instance(text, text) TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.outbox_claim(integer, integer) TO pgaaf_outbox_worker;
GRANT EXECUTE ON FUNCTION runtime.outbox_ack(bigint, uuid) TO pgaaf_outbox_worker;
GRANT EXECUTE ON FUNCTION runtime.outbox_nack(bigint, uuid, text) TO pgaaf_outbox_worker;

RESET ROLE;

REVOKE CREATE ON SCHEMA runtime FROM pgaaf_kernel_exec;

-- Attach policy_epoch trigger owned by pgaaf_migration_owner
SET LOCAL ROLE pgaaf_migration_owner;

CREATE TRIGGER trg_principal_bindings_policy_epoch
    AFTER UPDATE OF policy_epoch ON runtime.principal_bindings
    FOR EACH ROW
    EXECUTE FUNCTION runtime.notify_policy_epoch();

RESET ROLE;
