-- Phase 3 (Converge — Atomic Shadow Swap): parity check + INNER JOIN + lock_timeout = '2s' + rebind (0508 §6.4)
DO $$
DECLARE
    v_base_count bigint;
    v_sidecar_count bigint;
BEGIN
    SELECT count(*) INTO v_base_count FROM desk.work_item;
    SELECT count(*) INTO v_sidecar_count FROM migration_staging.work_item__category;
    IF v_base_count <> v_sidecar_count THEN
        RAISE EXCEPTION 'Sidecar parity mismatch before converge: base=%, sidecar=%', v_base_count, v_sidecar_count;
    END IF;
END;
$$;

SET LOCAL ROLE pgaaf_migration_owner;

CREATE TABLE desk.work_item__next_b2f0753d (
    id bigint GENERATED ALWAYS AS IDENTITY NOT NULL,
    tenant_id uuid NOT NULL,
    app_instance_id uuid NOT NULL,
    public_id uuid NOT NULL DEFAULT pg_catalog.uuidv7(),
    title desk.work_title NOT NULL,
    status text NOT NULL DEFAULT 'open',
    assignee text NOT NULL DEFAULT '',
    ledger_seq bigint NOT NULL DEFAULT 0,
    created_by uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT pg_catalog.clock_timestamp(),
    category text NOT NULL DEFAULT 'general' CHECK (pg_catalog.char_length(pg_catalog.btrim(category)) > 0),
    PRIMARY KEY (tenant_id, app_instance_id, id),
    UNIQUE (tenant_id, app_instance_id, public_id)
);

INSERT INTO desk.work_item__next_b2f0753d (id, tenant_id, app_instance_id, public_id, title, status, assignee, ledger_seq, created_by, created_at, category)
OVERRIDING SYSTEM VALUE
SELECT b.id, b.tenant_id, b.app_instance_id, b.public_id, b.title, b.status, b.assignee, b.ledger_seq, b.created_by, b.created_at, s.category
FROM desk.work_item b
INNER JOIN migration_staging.work_item__category s
    ON s.tenant_id = b.tenant_id
   AND s.app_instance_id = b.app_instance_id
   AND s.id = b.id;

SELECT runtime.ensure_tenant_instance_rls('desk.work_item__next_b2f0753d'::regclass, 'work_item_tenant_instance_isolation');

GRANT SELECT ON TABLE desk.work_item__next_b2f0753d TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE desk.work_item__next_b2f0753d TO pgaaf_kernel_exec;

SET LOCAL lock_timeout = '2s';
ALTER TABLE desk.work_item RENAME TO work_item__prev_b2f0753d;
ALTER TABLE desk.work_item__next_b2f0753d RENAME TO work_item;

DO $$
DECLARE
    v_max_id bigint;
BEGIN
    SELECT pg_catalog.max(id) INTO v_max_id FROM desk.work_item;
    PERFORM pg_catalog.setval(
        pg_catalog.pg_get_serial_sequence('desk.work_item', 'id'),
        COALESCE(v_max_id, 1),
        v_max_id IS NOT NULL
    );
END;
$$;

ALTER TABLE migration_staging.work_item__priority DROP CONSTRAINT IF EXISTS work_item__priority_tenant_id_app_instance_id_id_fkey;
ALTER TABLE migration_staging.work_item__priority ADD CONSTRAINT work_item__priority_tenant_id_app_instance_id_id_fkey
    FOREIGN KEY (tenant_id, app_instance_id, id)
    REFERENCES desk.work_item (tenant_id, app_instance_id, id)
    ON DELETE RESTRICT;

CREATE OR REPLACE FUNCTION desk.get_work_item(p_work_item_id uuid)
RETURNS TABLE (
    work_item_id uuid,
    title text,
    status text,
    assignee text,
    ledger_seq bigint,
    priority smallint
)
LANGUAGE sql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT
    wi.public_id,
    wi.title::text,
    wi.status,
    wi.assignee,
    wi.ledger_seq,
    wp.priority
FROM desk.work_item wi
INNER JOIN migration_staging.work_item__priority wp
    ON wp.tenant_id = wi.tenant_id
   AND wp.app_instance_id = wi.app_instance_id
   AND wp.id = wi.id
WHERE wi.public_id = p_work_item_id;
END;

GRANT EXECUTE ON FUNCTION desk.get_work_item(uuid) TO pgaaf_gateway_role, pgaaf_direct_operator;

CREATE OR REPLACE FUNCTION desk.list_work_items()
RETURNS TABLE (
    work_item_id uuid,
    title text,
    status text,
    assignee text,
    ledger_seq bigint,
    priority smallint
)
LANGUAGE sql
STABLE
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT
    wi.public_id,
    wi.title::text,
    wi.status,
    wi.assignee,
    wi.ledger_seq,
    wp.priority
FROM desk.work_item wi
INNER JOIN migration_staging.work_item__priority wp
    ON wp.tenant_id = wi.tenant_id
   AND wp.app_instance_id = wi.app_instance_id
   AND wp.id = wi.id
ORDER BY wi.created_at DESC;
END;

GRANT EXECUTE ON FUNCTION desk.list_work_items() TO pgaaf_gateway_role, pgaaf_direct_operator;


RESET ROLE;
