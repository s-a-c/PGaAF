-- Standalone, idempotent kernel migration for existing pre-M10 databases (ADR-069, ADR-071).
-- Grants pg_control_checkpoint() / pg_current_wal_lsn() EXECUTE to pgaaf_kernel_exec,
-- extends runtime.outbox with commit_tli/commit_lsn/contract_id/channel and SSE backfill indexes,
-- widens runtime.tenant_keys RLS for pgaaf_kernel_exec, and installs SECURITY DEFINER routines
-- runtime.read_sse_backfill, runtime.list_tenant_keys_for_rotation, and runtime.rotate_tenant_key.
--
-- Usage:
--   psql -v ON_ERROR_STOP=1 -f sql/kernel/migrations/20261223_m10_sse_backfill_and_kek_rotation.sql

BEGIN;

SET LOCAL lock_timeout = '5s';

-- 1. Grant timeline and WAL LSN inspection functions to pgaaf_kernel_exec (ADR-069)
GRANT EXECUTE ON FUNCTION pg_catalog.pg_control_checkpoint() TO pgaaf_kernel_exec;
GRANT EXECUTE ON FUNCTION pg_catalog.pg_current_wal_lsn() TO pgaaf_kernel_exec;

SET LOCAL ROLE pgaaf_migration_owner;

-- 2. Extend runtime.outbox with SSE backfill metadata (ADR-069)
ALTER TABLE runtime.outbox
    ADD COLUMN IF NOT EXISTS commit_tli  integer NOT NULL DEFAULT 1,
    ADD COLUMN IF NOT EXISTS commit_lsn  pg_lsn  NOT NULL DEFAULT '0/0'::pg_lsn,
    ADD COLUMN IF NOT EXISTS contract_id text    NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS channel     text    NOT NULL DEFAULT '';

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
          FROM pg_catalog.pg_constraint c
          JOIN pg_catalog.pg_class t ON t.oid = c.conrelid
          JOIN pg_catalog.pg_namespace n ON n.oid = t.relnamespace
         WHERE n.nspname = 'runtime'
           AND t.relname = 'outbox'
           AND c.conname = 'outbox_commit_tli_check'
    ) THEN
        ALTER TABLE runtime.outbox
            ADD CONSTRAINT outbox_commit_tli_check
            CHECK (commit_tli >= 1) NOT VALID;
    END IF;
END;
$$;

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

-- 3. Widen runtime.tenant_keys RLS policy for pgaaf_kernel_exec SECURITY DEFINER rotation routines (ADR-071)
DROP POLICY IF EXISTS tenant_keys_isolation ON runtime.tenant_keys;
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

RESET ROLE;

-- 4. Install SECURITY DEFINER routines owned by pgaaf_kernel_exec (CODING_STANDARDS.md §3)
GRANT CREATE ON SCHEMA runtime TO pgaaf_kernel_exec;
SET LOCAL ROLE pgaaf_kernel_exec;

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

REVOKE ALL ON FUNCTION runtime.read_sse_backfill(bigint, integer, text[], integer) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.list_tenant_keys_for_rotation(smallint, smallint, uuid, uuid, uuid, integer) FROM PUBLIC;
REVOKE ALL ON FUNCTION runtime.rotate_tenant_key(uuid, uuid, smallint, smallint, bytea, text) FROM PUBLIC;

GRANT EXECUTE ON FUNCTION runtime.read_sse_backfill(bigint, integer, text[], integer) TO pgaaf_gateway_role;
GRANT EXECUTE ON FUNCTION runtime.list_tenant_keys_for_rotation(smallint, smallint, uuid, uuid, uuid, integer) TO pgaaf_direct_operator;
GRANT EXECUTE ON FUNCTION runtime.rotate_tenant_key(uuid, uuid, smallint, smallint, bytea, text) TO pgaaf_direct_operator;

RESET ROLE;
REVOKE CREATE ON SCHEMA runtime FROM pgaaf_kernel_exec;

COMMIT;

-- CONCURRENT_INDEXES
SET ROLE pgaaf_migration_owner;

ALTER TABLE runtime.outbox VALIDATE CONSTRAINT outbox_commit_tli_check;

CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_outbox_sse_backfill
    ON runtime.outbox (tenant_id, app_instance_id, outbox_seq);

CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_outbox_delivered_prune
    ON runtime.outbox (created_at, outbox_seq)
    WHERE status = 'delivered';

RESET ROLE;
