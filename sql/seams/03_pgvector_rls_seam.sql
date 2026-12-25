-- PGaAF S1 Optional Adapter Seam: pgvector under A2 FORCE RLS + iterative scans (S-1029, S-1102, ADR-072)
-- Isolated in seam_vector schema; dropping this schema leaves A1-A8 untouched (Gate 5).

CREATE EXTENSION IF NOT EXISTS vector;

CREATE SCHEMA IF NOT EXISTS seam_vector;
ALTER SCHEMA seam_vector OWNER TO pgaaf_migration_owner;

GRANT USAGE ON SCHEMA seam_vector TO pgaaf_gateway_role, pgaaf_direct_operator;

CREATE TABLE IF NOT EXISTS seam_vector.document_embedding (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    public_id UUID NOT NULL DEFAULT pg_catalog.uuidv7() UNIQUE,
    tenant_id UUID NOT NULL,
    app_instance_id UUID NOT NULL,
    title TEXT NOT NULL CHECK (char_length(title) > 0),
    embedding public.vector(3) NOT NULL
);

ALTER TABLE seam_vector.document_embedding OWNER TO pgaaf_migration_owner;
SELECT runtime.ensure_tenant_instance_rls(
    'seam_vector.document_embedding'::regclass,
    'document_embedding_tenant_instance_isolation'
);

CREATE INDEX IF NOT EXISTS document_embedding_hnsw_idx
    ON seam_vector.document_embedding
    USING hnsw (embedding public.vector_l2_ops);

GRANT SELECT, INSERT ON seam_vector.document_embedding TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT USAGE, SELECT ON SEQUENCE seam_vector.document_embedding_id_seq TO pgaaf_gateway_role, pgaaf_direct_operator;

-- Drop legacy 2-arg signature to prevent overload ambiguity on in-place upgrades.
DROP FUNCTION IF EXISTS seam_vector.search_similar(public.vector(3), integer);

-- SECURITY INVOKER search wrapper enforces caller FORCE RLS, validates iterative scan mode,
-- bounds hnsw.max_scan_tuples, and clamps p_limit to 1..100 (pgvector >= 0.8.0).
CREATE OR REPLACE FUNCTION seam_vector.search_similar(
    p_query public.vector(3),
    p_limit integer DEFAULT 5,
    p_scan_mode text DEFAULT 'relaxed_order'
)
RETURNS TABLE (
    public_id UUID,
    title TEXT,
    distance DOUBLE PRECISION
)
LANGUAGE plpgsql
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF p_scan_mode IS NULL OR p_scan_mode NOT IN ('relaxed_order', 'strict_order') THEN
        RAISE EXCEPTION 'Invalid hnsw iterative scan mode: %', COALESCE(p_scan_mode, '<NULL>')
            USING ERRCODE = '22023';
    END IF;
    PERFORM pg_catalog.set_config('hnsw.iterative_scan', p_scan_mode, true);
    PERFORM pg_catalog.set_config('hnsw.max_scan_tuples', '20000', true);
    PERFORM pg_catalog.set_config('hnsw.ef_search', '40', true);
    RETURN QUERY
    SELECT d.public_id, d.title, (d.embedding OPERATOR(public.<->) p_query)::double precision AS distance
    FROM seam_vector.document_embedding d
    ORDER BY d.embedding OPERATOR(public.<->) p_query
    LIMIT GREATEST(1, LEAST(p_limit, 100));
END;
$$;
ALTER FUNCTION seam_vector.search_similar(public.vector(3), integer, text) OWNER TO pgaaf_migration_owner;

REVOKE ALL ON FUNCTION seam_vector.search_similar(public.vector(3), integer, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION seam_vector.search_similar(public.vector(3), integer, text) TO pgaaf_gateway_role, pgaaf_direct_operator;
