-- PGaAF S1 Optional Adapter Seam: B3ZL bead pgvector semantic search under A2 FORCE RLS (S-1029, S-1102, ADR-072)
-- Isolated strictly in seam_vector schema; dropping seam_vector + vector leaves b3zl and A1-A8 untouched (Gate 5).

CREATE TABLE IF NOT EXISTS seam_vector.b3zl_bead_embedding (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tenant_id UUID NOT NULL,
    app_instance_id UUID NOT NULL,
    bead_public_id UUID NOT NULL,
    embedding public.vector(3) NOT NULL,
    UNIQUE (tenant_id, app_instance_id, bead_public_id),
    FOREIGN KEY (tenant_id, app_instance_id, bead_public_id)
        REFERENCES b3zl.bead (tenant_id, app_instance_id, public_id)
        ON DELETE RESTRICT
);

ALTER TABLE seam_vector.b3zl_bead_embedding OWNER TO pgaaf_migration_owner;
SELECT runtime.ensure_tenant_instance_rls(
    'seam_vector.b3zl_bead_embedding'::regclass,
    'b3zl_bead_embedding_tenant_instance_isolation'
);

CREATE INDEX IF NOT EXISTS b3zl_bead_embedding_hnsw_idx
    ON seam_vector.b3zl_bead_embedding
    USING hnsw (embedding public.vector_l2_ops);

GRANT SELECT, INSERT ON seam_vector.b3zl_bead_embedding TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT USAGE, SELECT ON SEQUENCE seam_vector.b3zl_bead_embedding_id_seq TO pgaaf_gateway_role, pgaaf_direct_operator;

-- Drop legacy 2-arg signature to prevent overload ambiguity on in-place upgrades.
DROP FUNCTION IF EXISTS seam_vector.search_similar_beads(public.vector(3), integer);

-- SECURITY INVOKER search wrapper enforces caller FORCE RLS on both seam_vector and b3zl.bead,
-- validates iterative scan mode, bounds hnsw.max_scan_tuples, and clamps p_limit to 1..100.
CREATE OR REPLACE FUNCTION seam_vector.search_similar_beads(
    p_query public.vector(3),
    p_limit integer DEFAULT 5,
    p_scan_mode text DEFAULT 'relaxed_order'
)
RETURNS TABLE (
    bead_id UUID,
    label b3zl.bead_label,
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
    SELECT
        b.public_id,
        b.label,
        (e.embedding OPERATOR(public.<->) p_query)::double precision AS distance
    FROM seam_vector.b3zl_bead_embedding e
    JOIN b3zl.bead b
      ON b.tenant_id = e.tenant_id
     AND b.app_instance_id = e.app_instance_id
     AND b.public_id = e.bead_public_id
    ORDER BY e.embedding OPERATOR(public.<->) p_query
    LIMIT GREATEST(1, LEAST(p_limit, 100));
END;
$$;
ALTER FUNCTION seam_vector.search_similar_beads(public.vector(3), integer, text) OWNER TO pgaaf_migration_owner;

REVOKE ALL ON FUNCTION seam_vector.search_similar_beads(public.vector(3), integer, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION seam_vector.search_similar_beads(public.vector(3), integer, text)
    TO pgaaf_gateway_role, pgaaf_direct_operator;
