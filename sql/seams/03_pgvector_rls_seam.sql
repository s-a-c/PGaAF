-- PGaAF Wave 1 Optional Adapter Seam: pgvector under A2 FORCE RLS + iterative scans (S-1014, 0324 q6)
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

GRANT SELECT, INSERT ON seam_vector.document_embedding TO pgaaf_gateway_role;
GRANT USAGE, SELECT ON SEQUENCE seam_vector.document_embedding_id_seq TO pgaaf_gateway_role;

-- SECURITY INVOKER search wrapper enforces caller FORCE RLS and enables HNSW iterative scan (pgvector >= 0.8.0)
CREATE OR REPLACE FUNCTION seam_vector.search_similar(
    p_query public.vector(3),
    p_limit integer DEFAULT 5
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
    PERFORM pg_catalog.set_config('hnsw.iterative_scan', 'relaxed_order', true);
    RETURN QUERY
    SELECT d.public_id, d.title, (d.embedding OPERATOR(public.<->) p_query)::double precision AS distance
    FROM seam_vector.document_embedding d
    ORDER BY d.embedding OPERATOR(public.<->) p_query
    LIMIT GREATEST(1, LEAST(p_limit, 100));
END;
$$;

GRANT EXECUTE ON FUNCTION seam_vector.search_similar(public.vector(3), integer) TO pgaaf_gateway_role;
