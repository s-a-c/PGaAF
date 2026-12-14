-- PGaAF PG 19.0 Reference Domain: LedgerDesk (A1, A2, A3, A4, A5)

CREATE SCHEMA IF NOT EXISTS desk AUTHORIZATION pgaaf_migration_owner;
CREATE SCHEMA IF NOT EXISTS migration_staging AUTHORIZATION pgaaf_migration_owner;

GRANT USAGE ON SCHEMA desk, migration_staging
    TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

SET LOCAL ROLE pgaaf_migration_owner;

CREATE DOMAIN desk.work_title AS text
    NOT NULL
    CHECK (pg_catalog.char_length(pg_catalog.btrim(VALUE)) BETWEEN 1 AND 200);

-- ---------------------------------------------------------------------------
-- 1. Core work_item table (100% NOT NULL, ENABLE + FORCE RLS)
-- ---------------------------------------------------------------------------

CREATE TABLE desk.work_item (
    work_item_id uuid NOT NULL DEFAULT pg_catalog.uuidv7(),
    tenant_id uuid NOT NULL,
    title desk.work_title NOT NULL,
    status text NOT NULL DEFAULT 'open',
    version bigint NOT NULL DEFAULT 1,
    created_by text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, work_item_id)
);

ALTER TABLE desk.work_item ENABLE ROW LEVEL SECURITY;
ALTER TABLE desk.work_item FORCE ROW LEVEL SECURITY;

CREATE POLICY work_item_tenant_isolation ON desk.work_item
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    );

GRANT SELECT ON TABLE desk.work_item TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE desk.work_item TO pgaaf_kernel_exec;

-- ---------------------------------------------------------------------------
-- 2. Sidecar migration table (1:1 PK, 100% NOT NULL, ENABLE + FORCE RLS)
-- ---------------------------------------------------------------------------

CREATE TABLE migration_staging.work_item__priority (
    tenant_id uuid NOT NULL,
    work_item_id uuid NOT NULL,
    priority smallint NOT NULL DEFAULT 2 CHECK (priority BETWEEN 0 AND 4),
    PRIMARY KEY (tenant_id, work_item_id),
    FOREIGN KEY (tenant_id, work_item_id)
        REFERENCES desk.work_item (tenant_id, work_item_id)
        ON DELETE CASCADE
);

ALTER TABLE migration_staging.work_item__priority ENABLE ROW LEVEL SECURITY;
ALTER TABLE migration_staging.work_item__priority FORCE ROW LEVEL SECURITY;

CREATE POLICY work_item_priority_tenant_isolation ON migration_staging.work_item__priority
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    );

GRANT SELECT ON TABLE migration_staging.work_item__priority TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE migration_staging.work_item__priority TO pgaaf_kernel_exec;

-- ---------------------------------------------------------------------------
-- 3. Temporal resource_reservation (PG 19 PRIMARY KEY ... WITHOUT OVERLAPS)
-- ---------------------------------------------------------------------------

CREATE TABLE desk.resource_reservation (
    tenant_id uuid NOT NULL,
    resource_id uuid NOT NULL,
    valid_during tstzrange NOT NULL,
    holder text NOT NULL,
    PRIMARY KEY (tenant_id, resource_id, valid_during WITHOUT OVERLAPS)
);

ALTER TABLE desk.resource_reservation ENABLE ROW LEVEL SECURITY;
ALTER TABLE desk.resource_reservation FORCE ROW LEVEL SECURITY;

CREATE POLICY resource_reservation_tenant_isolation ON desk.resource_reservation
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    );

GRANT SELECT, INSERT ON TABLE desk.resource_reservation TO pgaaf_gateway_role, pgaaf_kernel_exec, pgaaf_direct_operator;

-- ---------------------------------------------------------------------------
-- 4. Append-only partitioned ledger (A3: per-leaf ENABLE ALWAYS trigger)
-- ---------------------------------------------------------------------------

CREATE TABLE desk.work_item_fact (
    fact_id uuid NOT NULL DEFAULT pg_catalog.uuidv7(),
    tenant_id uuid NOT NULL,
    work_item_id uuid NOT NULL,
    event_type text NOT NULL,
    payload jsonb NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    PRIMARY KEY (tenant_id, fact_id, occurred_at)
) PARTITION BY RANGE (occurred_at);

ALTER TABLE desk.work_item_fact ENABLE ROW LEVEL SECURITY;
ALTER TABLE desk.work_item_fact FORCE ROW LEVEL SECURITY;

CREATE POLICY work_item_fact_tenant_isolation ON desk.work_item_fact
    FOR ALL
    USING (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    )
    WITH CHECK (
        current_user = 'pgaaf_kernel_exec'
        OR tenant_id = runtime.current_tenant_id()
    );

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE desk.work_item_fact
    FROM PUBLIC, pgaaf_gateway_role, pgaaf_direct_operator;
GRANT SELECT ON TABLE desk.work_item_fact TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT SELECT, INSERT ON TABLE desk.work_item_fact TO pgaaf_kernel_exec;

SELECT runtime.ensure_ledger_partition(
    'desk.work_item_fact'::regclass,
    'desk',
    'work_item_fact_2025',
    '2025-01-01 00:00:00+00'::timestamptz,
    '2026-01-01 00:00:00+00'::timestamptz
);
SELECT runtime.ensure_ledger_partition(
    'desk.work_item_fact'::regclass,
    'desk',
    'work_item_fact_2026',
    '2026-01-01 00:00:00+00'::timestamptz,
    '2027-01-01 00:00:00+00'::timestamptz
);
SELECT runtime.ensure_ledger_partition(
    'desk.work_item_fact'::regclass,
    'desk',
    'work_item_fact_2027',
    '2027-01-01 00:00:00+00'::timestamptz,
    '2028-01-01 00:00:00+00'::timestamptz
);

-- ---------------------------------------------------------------------------
-- 5. BEGIN ATOMIC read function (tracked in pg_depend)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION desk.list_work_items()
RETURNS TABLE (
    work_item_id uuid,
    title text,
    status text,
    version bigint,
    priority smallint
)
LANGUAGE sql
STABLE
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT
        wi.work_item_id,
        wi.title::text,
        wi.status,
        wi.version,
        wp.priority
    FROM desk.work_item wi
    INNER JOIN migration_staging.work_item__priority wp
        ON wp.tenant_id = wi.tenant_id
       AND wp.work_item_id = wi.work_item_id
    ORDER BY wi.created_at DESC;
END;

GRANT EXECUTE ON FUNCTION desk.list_work_items() TO pgaaf_gateway_role, pgaaf_direct_operator;

-- ---------------------------------------------------------------------------
-- 6. Register operations in runtime.contract_metadata
-- ---------------------------------------------------------------------------

INSERT INTO runtime.contract_metadata (
    contract_id, surface, major_version, mcp_tier, operation_name, schema_json
) VALUES
    (
        'desk.list_work_items.v3.mcp',
        'mcp',
        3,
        'core',
        'desk.list_work_items',
        '{"input":{},"output":{"type":"array"}}'::jsonb
    ),
    (
        'desk.create_work_item.v3.mcp',
        'mcp',
        3,
        'core',
        'desk.create_work_item',
        '{"input":{"idempotency_key":"string","title":"string","priority":"integer"},"output":{"type":"object"}}'::jsonb
    ),
    (
        'desk.create_work_item.v3.http',
        'http',
        3,
        'core',
        'desk.create_work_item',
        '{"method":"POST","path":"/v3/desk/work-items"}'::jsonb
    ),
    (
        'desk.create_work_item.v3.cli',
        'cli',
        3,
        'core',
        'desk.create_work_item',
        '{"command":"desk work-item create"}'::jsonb
    );

RESET ROLE;

-- ---------------------------------------------------------------------------
-- 7. SECURITY DEFINER command procedure owned by pgaaf_kernel_exec
--    Uses PG 19 ON CONFLICT DO SELECT FOR UPDATE + P0010 + atomic outbox
-- ---------------------------------------------------------------------------

GRANT CREATE ON SCHEMA desk TO pgaaf_kernel_exec;

SET LOCAL ROLE pgaaf_kernel_exec;

CREATE OR REPLACE FUNCTION desk.create_work_item(
    p_idempotency_key text,
    p_title text,
    p_priority smallint DEFAULT 2
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_tenant_id uuid;
    v_principal_id text;
    v_payload_hash text;
    v_new_id uuid;
    v_new_response jsonb;
    v_existing_hash text;
    v_existing_response jsonb;
BEGIN
    IF NOT runtime.is_trusted_pooled_session() THEN
        RAISE EXCEPTION 'Untrusted session cannot invoke desk.create_work_item'
            USING ERRCODE = '42501';
    END IF;

    v_tenant_id := runtime.current_tenant_id();
    v_principal_id := pg_catalog.current_setting('app.principal_id', true);
    v_payload_hash := pg_catalog.encode(
        pg_catalog.sha256(pg_catalog.convert_to(p_title || ':' || p_priority::text, 'UTF8')),
        'hex'
    );
    v_new_id := pg_catalog.uuidv7();
    v_new_response := pg_catalog.jsonb_build_object(
        'work_item_id', v_new_id,
        'title', p_title,
        'priority', p_priority,
        'replayed', false
    );

    INSERT INTO runtime.command_idempotency (
        tenant_id, idempotency_key, command_name, payload_hash, response_json
    ) VALUES (
        v_tenant_id, p_idempotency_key, 'desk.create_work_item', v_payload_hash, v_new_response
    )
    ON CONFLICT (tenant_id, idempotency_key) DO SELECT FOR UPDATE
    RETURNING payload_hash, response_json
    INTO v_existing_hash, v_existing_response;

    IF v_existing_hash <> v_payload_hash THEN
        RAISE EXCEPTION 'Idempotency key reused with conflicting payload'
            USING ERRCODE = 'P0010';
    END IF;

    IF (v_existing_response->>'work_item_id')::uuid <> v_new_id THEN
        RETURN v_existing_response || pg_catalog.jsonb_build_object('replayed', true);
    END IF;

    INSERT INTO desk.work_item (work_item_id, tenant_id, title, created_by)
    VALUES (v_new_id, v_tenant_id, p_title, v_principal_id);

    INSERT INTO migration_staging.work_item__priority (tenant_id, work_item_id, priority)
    VALUES (v_tenant_id, v_new_id, p_priority);

    INSERT INTO desk.work_item_fact (tenant_id, work_item_id, event_type, payload)
    VALUES (
        v_tenant_id,
        v_new_id,
        'work_item.created',
        pg_catalog.jsonb_build_object('title', p_title, 'priority', p_priority, 'actor', v_principal_id)
    );

    INSERT INTO runtime.outbox (tenant_id, topic, payload)
    VALUES (
        v_tenant_id,
        'ledgerdesk.work_item.created',
        pg_catalog.jsonb_build_object('work_item_id', v_new_id, 'title', p_title, 'priority', p_priority)
    );

    PERFORM pg_catalog.pg_notify('pgaaf_outbox_ready', v_tenant_id::text);

    RETURN v_new_response;
END;
$$;

REVOKE ALL ON FUNCTION desk.create_work_item(text, text, smallint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION desk.create_work_item(text, text, smallint) TO pgaaf_gateway_role;

RESET ROLE;

REVOKE CREATE ON SCHEMA desk FROM pgaaf_kernel_exec;
