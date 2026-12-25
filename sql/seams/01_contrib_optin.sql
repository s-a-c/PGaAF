-- PGaAF S1 Optional Adapter Seam: In-tree PG 19 contrib opt-in bundle (S-1029, S-1104, ADR-074)
-- Note: auto_explain is loaded via shared_preload_libraries in init-primary-seams.sh (no SQL extension).
-- Isolated in seam_contrib schema; dropping this schema + extensions leaves Core A1-A8 untouched (Gate 5).

CREATE EXTENSION IF NOT EXISTS pgcrypto;
CREATE EXTENSION IF NOT EXISTS ltree;

CREATE SCHEMA IF NOT EXISTS seam_contrib;
ALTER SCHEMA seam_contrib OWNER TO pgaaf_migration_owner;

GRANT USAGE ON SCHEMA seam_contrib TO pgaaf_gateway_role, pgaaf_direct_operator;

-- ltree hierarchy fixture under A2 composite FORCE RLS with GiST index
CREATE TABLE IF NOT EXISTS seam_contrib.taxonomy_node (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    public_id UUID NOT NULL DEFAULT pg_catalog.uuidv7() UNIQUE,
    tenant_id UUID NOT NULL,
    app_instance_id UUID NOT NULL,
    path public.ltree NOT NULL,
    label TEXT NOT NULL CHECK (char_length(label) > 0)
);

ALTER TABLE seam_contrib.taxonomy_node OWNER TO pgaaf_migration_owner;
SELECT runtime.ensure_tenant_instance_rls(
    'seam_contrib.taxonomy_node'::regclass,
    'taxonomy_node_tenant_instance_isolation'
);

-- Composite GiST index uses Core btree_gist on (tenant_id, app_instance_id) so FORCE RLS
-- uses an index scan without marking global ltree operators LEAKPROOF (A2, Gate 5).
CREATE INDEX IF NOT EXISTS taxonomy_node_path_gist_idx
    ON seam_contrib.taxonomy_node
    USING gist (tenant_id, app_instance_id, path);

GRANT SELECT, INSERT ON seam_contrib.taxonomy_node TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT USAGE, SELECT ON SEQUENCE seam_contrib.taxonomy_node_id_seq TO pgaaf_gateway_role, pgaaf_direct_operator;

-- Deterministic SHA-256 hash-chain helper backed by pgcrypto (safe under NOSUPERUSER / FORCE RLS)
CREATE OR REPLACE FUNCTION seam_contrib.sha256_chain_link(
    p_prev bytea,
    p_payload text
)
RETURNS bytea
LANGUAGE sql
IMMUTABLE
STRICT
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
AS $$
    SELECT public.digest(p_prev || pg_catalog.convert_to(p_payload, 'UTF8'), 'sha256');
$$;
ALTER FUNCTION seam_contrib.sha256_chain_link(bytea, text) OWNER TO pgaaf_migration_owner;

REVOKE ALL ON FUNCTION seam_contrib.sha256_chain_link(bytea, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION seam_contrib.sha256_chain_link(bytea, text) TO pgaaf_gateway_role, pgaaf_direct_operator;
