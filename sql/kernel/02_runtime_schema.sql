-- PGaAF PG 19.0 Kernel Baseline: Runtime Schema (A1-A6)
-- All tables owned by pgaaf_migration_owner.
-- pgaaf_kernel_exec and pgaaf_outbox_worker own 0 tables.

CREATE SCHEMA IF NOT EXISTS runtime AUTHORIZATION pgaaf_migration_owner;

GRANT USAGE ON SCHEMA runtime TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;

SET LOCAL ROLE pgaaf_migration_owner;

-- ---------------------------------------------------------------------------
-- 1. Session trust & tenant/principal context (A2)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION runtime.is_trusted_pooled_session()
RETURNS boolean
LANGUAGE sql
STABLE
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT session_user = 'pgaaf_gateway_role'
       AND NULLIF(pg_catalog.current_setting('app.tenant_id', true), '') IS NOT NULL
       AND NULLIF(pg_catalog.current_setting('app.principal_id', true), '') IS NOT NULL;
END;

GRANT EXECUTE ON FUNCTION runtime.is_trusted_pooled_session()
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;

CREATE TABLE runtime.principal_bindings (
    tenant_id uuid NOT NULL,
    principal_id text NOT NULL,
    db_role text NOT NULL,
    role_name text NOT NULL,
    policy_epoch bigint NOT NULL DEFAULT 1,
    created_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, principal_id, role_name)
);

ALTER TABLE runtime.principal_bindings ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.principal_bindings FORCE ROW LEVEL SECURITY;

CREATE OR REPLACE FUNCTION runtime.current_tenant_id()
RETURNS uuid
LANGUAGE sql
STABLE
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT CASE
        WHEN runtime.is_trusted_pooled_session()
            THEN NULLIF(pg_catalog.current_setting('app.tenant_id', true), '')::uuid
        ELSE NULL::uuid
    END;
END;

GRANT EXECUTE ON FUNCTION runtime.current_tenant_id()
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_outbox_worker, pgaaf_direct_operator;

CREATE POLICY principal_bindings_tenant_isolation ON runtime.principal_bindings
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    );

GRANT SELECT ON TABLE runtime.principal_bindings TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

CREATE OR REPLACE FUNCTION runtime.notify_policy_epoch_change()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    PERFORM pg_catalog.pg_notify('pgaaf_policy_epoch', pg_catalog.clock_timestamp()::text);
    RETURN NULL;
END;
$$;

CREATE TRIGGER trg_principal_bindings_policy_epoch
    AFTER INSERT OR UPDATE OR DELETE ON runtime.principal_bindings
    FOR EACH STATEMENT
    EXECUTE FUNCTION runtime.notify_policy_epoch_change();

CREATE OR REPLACE FUNCTION runtime.caller_roles()
RETURNS TABLE (role_name text)
LANGUAGE sql
STABLE
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT pb.role_name
    FROM runtime.principal_bindings pb
    WHERE runtime.is_trusted_pooled_session()
      AND pb.tenant_id = runtime.current_tenant_id()
      AND pb.principal_id = pg_catalog.current_setting('app.principal_id', true);
END;

GRANT EXECUTE ON FUNCTION runtime.caller_roles()
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

-- ---------------------------------------------------------------------------
-- 2. Contract metadata, realization view & discovery (A5)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.contract_metadata (
    contract_id text NOT NULL PRIMARY KEY,
    surface text NOT NULL,
    major_version integer NOT NULL,
    mcp_tier text NOT NULL DEFAULT 'core',
    operation_name text NOT NULL,
    schema_json jsonb NOT NULL,
    tenant_id uuid NOT NULL DEFAULT '00000000-0000-0000-0000-000000000000'::uuid,
    updated_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp()
);

ALTER TABLE runtime.contract_metadata ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.contract_metadata FORCE ROW LEVEL SECURITY;

CREATE POLICY contract_metadata_read ON runtime.contract_metadata
    FOR SELECT
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = '00000000-0000-0000-0000-000000000000'::uuid
        OR tenant_id = runtime.current_tenant_id()
    );

CREATE POLICY contract_metadata_migration_owner ON runtime.contract_metadata
    FOR ALL
    TO pgaaf_migration_owner
    USING (true)
    WITH CHECK (true);

GRANT SELECT ON TABLE runtime.contract_metadata TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

CREATE VIEW runtime.v_contract_realization
WITH (security_invoker = true) AS
SELECT
    cm.contract_id,
    cm.surface,
    cm.major_version,
    cm.mcp_tier,
    cm.operation_name,
    cm.schema_json,
    p.proname AS realized_proc
FROM runtime.contract_metadata cm
INNER JOIN pg_catalog.pg_proc p
    ON p.proname = pg_catalog.split_part(cm.operation_name, '.', 2)
INNER JOIN pg_catalog.pg_namespace n
    ON n.oid = p.pronamespace
   AND n.nspname = pg_catalog.split_part(cm.operation_name, '.', 1);

GRANT SELECT ON TABLE runtime.v_contract_realization TO pgaaf_gateway_role, pgaaf_direct_operator;

CREATE OR REPLACE FUNCTION runtime.discover_surface(
    p_surface text,
    p_client_major integer,
    p_mcp_tier text DEFAULT 'core'
)
RETURNS jsonb
LANGUAGE sql
STABLE
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT pg_catalog.jsonb_build_object(
        'contract_version', '3.0',
        'surface', p_surface,
        'client_major', p_client_major,
        'mcp_tier', p_mcp_tier,
        'operations', COALESCE(
            (
                SELECT pg_catalog.jsonb_agg(
                    pg_catalog.jsonb_build_object(
                        'contract_id', v.contract_id,
                        'operation', v.operation_name,
                        'schema', v.schema_json
                    )
                    ORDER BY v.contract_id
                )
                FROM runtime.v_contract_realization v
                WHERE v.surface = p_surface
                  AND v.major_version = p_client_major
                  AND v.mcp_tier = p_mcp_tier
            ),
            '[]'::jsonb
        )
    );
END;

GRANT EXECUTE ON FUNCTION runtime.discover_surface(text, integer, text)
    TO pgaaf_gateway_role, pgaaf_direct_operator;

-- ---------------------------------------------------------------------------
-- 3. Error catalog (pruned v3: P0008 and P0014 structurally blocked)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.error_catalog (
    sqlstate text NOT NULL PRIMARY KEY
        CHECK (sqlstate NOT IN ('P0008', 'P0014')),
    problem_type text NOT NULL,
    title text NOT NULL,
    http_status integer NOT NULL,
    cli_exit_code integer NOT NULL,
    mcp_is_error boolean NOT NULL,
    retryable boolean NOT NULL
);

INSERT INTO runtime.error_catalog (
    sqlstate, problem_type, title, http_status, cli_exit_code, mcp_is_error, retryable
) VALUES
    ('23P01', 'https://pgaaf.local/errors/temporal-overlap', 'Temporal exclusion violation', 409, 65, true, false),
    ('23502', 'https://pgaaf.local/errors/not-null-violation', 'Required field missing', 400, 65, true, false),
    ('23505', 'https://pgaaf.local/errors/unique-violation', 'Duplicate resource', 409, 65, true, false),
    ('42501', 'https://pgaaf.local/errors/forbidden', 'Insufficient privilege', 403, 77, true, false),
    ('P0007', 'https://pgaaf.local/errors/ledger-immutable', 'Append-only ledger mutation forbidden', 409, 65, true, false),
    ('P0010', 'https://pgaaf.local/errors/idempotency-conflict', 'Idempotency payload mismatch', 409, 65, true, false);

GRANT SELECT ON TABLE runtime.error_catalog TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

-- ---------------------------------------------------------------------------
-- 4. Command idempotency (partitioned by HASH(tenant_id) for ON CONFLICT DO SELECT)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.command_idempotency (
    tenant_id uuid NOT NULL,
    idempotency_key text NOT NULL,
    command_name text NOT NULL,
    payload_hash text NOT NULL,
    response_json jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, idempotency_key)
) PARTITION BY HASH (tenant_id);

CREATE TABLE runtime.command_idempotency_p0 PARTITION OF runtime.command_idempotency
    FOR VALUES WITH (MODULUS 4, REMAINDER 0);
CREATE TABLE runtime.command_idempotency_p1 PARTITION OF runtime.command_idempotency
    FOR VALUES WITH (MODULUS 4, REMAINDER 1);
CREATE TABLE runtime.command_idempotency_p2 PARTITION OF runtime.command_idempotency
    FOR VALUES WITH (MODULUS 4, REMAINDER 2);
CREATE TABLE runtime.command_idempotency_p3 PARTITION OF runtime.command_idempotency
    FOR VALUES WITH (MODULUS 4, REMAINDER 3);

ALTER TABLE runtime.command_idempotency ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.command_idempotency FORCE ROW LEVEL SECURITY;

CREATE POLICY command_idempotency_tenant_isolation ON runtime.command_idempotency
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    );

GRANT SELECT, INSERT, UPDATE ON TABLE runtime.command_idempotency TO pgaaf_kernel_exec;

-- ---------------------------------------------------------------------------
-- 5. Transactional outbox (100% NOT NULL, FORCE RLS, EXECUTE-only worker API)
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.outbox (
    outbox_id uuid NOT NULL PRIMARY KEY DEFAULT pg_catalog.uuidv7(),
    tenant_id uuid NOT NULL,
    topic text NOT NULL,
    payload jsonb NOT NULL,
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'leased', 'acked', 'dlq')),
    attempts integer NOT NULL DEFAULT 0,
    max_attempts integer NOT NULL DEFAULT 3,
    lease_owner text NOT NULL DEFAULT '',
    leased_until timestamptz NOT NULL DEFAULT '-infinity'::timestamptz,
    last_error text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp()
);

CREATE INDEX idx_outbox_pending ON runtime.outbox (status, leased_until, created_at)
    WHERE status IN ('pending', 'leased');

ALTER TABLE runtime.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE runtime.outbox FORCE ROW LEVEL SECURITY;

CREATE POLICY outbox_kernel_and_tenant ON runtime.outbox
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    );

REVOKE ALL ON TABLE runtime.outbox FROM PUBLIC, pgaaf_outbox_worker, pgaaf_gateway_role, pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE runtime.outbox TO pgaaf_kernel_exec;

-- ---------------------------------------------------------------------------
-- 6. Append-only ledger guard & per-leaf partition helper (A3)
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
    v_fq_leaf text := pg_catalog.format('%I.%I', p_leaf_schema, p_leaf_table);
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
-- 7. Schema migrations ledger
-- ---------------------------------------------------------------------------

CREATE TABLE runtime.schema_migrations (
    version text NOT NULL PRIMARY KEY,
    checksum text NOT NULL,
    applied_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp()
);

RESET ROLE;

-- ---------------------------------------------------------------------------
-- 8. Outbox SECURITY DEFINER worker procedures owned by pgaaf_kernel_exec
--    (pgaaf_kernel_exec owns 0 tables; search_path pinned to pg_catalog, pg_temp)
-- ---------------------------------------------------------------------------

GRANT CREATE ON SCHEMA runtime TO pgaaf_kernel_exec;

SET LOCAL ROLE pgaaf_kernel_exec;

CREATE OR REPLACE FUNCTION runtime.outbox_claim(
    p_worker_id text,
    p_limit integer DEFAULT 10,
    p_lease_seconds integer DEFAULT 30
)
RETURNS TABLE (
    outbox_id uuid,
    tenant_id uuid,
    topic text,
    payload jsonb,
    attempts integer,
    max_attempts integer
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    RETURN QUERY
    WITH picked AS (
        SELECT o.outbox_id
        FROM runtime.outbox o
        WHERE o.status = 'pending'
           OR (o.status = 'leased' AND o.leased_until < pg_catalog.clock_timestamp())
        ORDER BY o.created_at
        LIMIT p_limit
        FOR UPDATE SKIP LOCKED
    )
    UPDATE runtime.outbox o
    SET status = 'leased',
        attempts = o.attempts + 1,
        lease_owner = p_worker_id,
        leased_until = pg_catalog.clock_timestamp() + pg_catalog.make_interval(secs => p_lease_seconds)
    FROM picked
    WHERE o.outbox_id = picked.outbox_id
    RETURNING o.outbox_id, o.tenant_id, o.topic, o.payload, o.attempts, o.max_attempts;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.outbox_ack(
    p_outbox_id uuid,
    p_worker_id text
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
    SET status = 'acked',
        leased_until = '-infinity'::timestamptz
    WHERE outbox_id = p_outbox_id
      AND status = 'leased'
      AND lease_owner = p_worker_id;

    GET DIAGNOSTICS v_updated = ROW_COUNT;
    RETURN v_updated = 1;
END;
$$;

CREATE OR REPLACE FUNCTION runtime.outbox_nack(
    p_outbox_id uuid,
    p_worker_id text,
    p_error text
)
RETURNS text
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_status text;
BEGIN
    UPDATE runtime.outbox
    SET status = CASE WHEN attempts >= max_attempts THEN 'dlq' ELSE 'pending' END,
        lease_owner = '',
        leased_until = '-infinity'::timestamptz,
        last_error = p_error
    WHERE outbox_id = p_outbox_id
      AND status = 'leased'
      AND lease_owner = p_worker_id
    RETURNING status INTO v_status;

    RETURN COALESCE(v_status, 'not_found');
END;
$$;

REVOKE ALL ON FUNCTION runtime.outbox_claim(text, integer, integer) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_ack(uuid, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.outbox_nack(uuid, text, text) FROM PUBLIC;

GRANT EXECUTE ON FUNCTION runtime.outbox_claim(text, integer, integer) TO pgaaf_outbox_worker;
GRANT EXECUTE ON FUNCTION runtime.outbox_ack(uuid, text) TO pgaaf_outbox_worker;
GRANT EXECUTE ON FUNCTION runtime.outbox_nack(uuid, text, text) TO pgaaf_outbox_worker;

RESET ROLE;

REVOKE CREATE ON SCHEMA runtime FROM pgaaf_kernel_exec;
