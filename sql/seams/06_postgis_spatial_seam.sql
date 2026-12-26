-- PGaAF S2 Optional Adapter Seam: Isolated GPL-2.0+ PostGIS 3.7.1 (S-1029, S-1106, ADR-076)
-- Runs strictly in Dockerfile.pg19-postgis; never installed in Core or permissive Wave 1 seams.
-- Dropping seam_spatial + postgis leaves all Core A1-A8 invariants untouched (Gate 5).

CREATE EXTENSION IF NOT EXISTS postgis;

CREATE SCHEMA IF NOT EXISTS seam_spatial;
ALTER SCHEMA seam_spatial OWNER TO pgaaf_migration_owner;

GRANT USAGE ON SCHEMA seam_spatial TO pgaaf_gateway_role, pgaaf_direct_operator;

CREATE TABLE IF NOT EXISTS seam_spatial.geo_asset (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    public_id UUID NOT NULL DEFAULT pg_catalog.uuidv7() UNIQUE,
    tenant_id UUID NOT NULL,
    app_instance_id UUID NOT NULL,
    label TEXT NOT NULL CHECK (char_length(label) > 0),
    geom public.geometry(Point, 4326) NOT NULL
);

ALTER TABLE seam_spatial.geo_asset OWNER TO pgaaf_migration_owner;
SELECT runtime.ensure_tenant_instance_rls(
    'seam_spatial.geo_asset'::regclass,
    'geo_asset_tenant_instance_isolation'
);

-- Composite GiST index uses Core btree_gist on (tenant_id, app_instance_id) so FORCE RLS
-- selects an index scan without marking PostGIS operators LEAKPROOF (A2, Gate 5).
CREATE INDEX IF NOT EXISTS geo_asset_tenant_geom_gist_idx
    ON seam_spatial.geo_asset
    USING gist (tenant_id, app_instance_id, geom);

GRANT SELECT, INSERT ON seam_spatial.geo_asset TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT USAGE, SELECT ON SEQUENCE seam_spatial.geo_asset_id_seq TO pgaaf_gateway_role, pgaaf_direct_operator;

-- Serialize spatial writes against tenant offboarding (exclusive lock in offboard.rs)
-- and fail closed with P0016 once the tenant or app instance is marked offboarded.
CREATE OR REPLACE FUNCTION seam_spatial.enforce_tenant_active()
RETURNS trigger
LANGUAGE plpgsql
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_lifecycle_state text;
    v_inst_status runtime.instance_status;
BEGIN
    PERFORM pg_catalog.pg_advisory_xact_lock_shared(
        pg_catalog.hashtextextended('pgaaf:tenant_lifecycle:' || NEW.tenant_id::text, 0)
    );

    SELECT te.lifecycle_state
      INTO v_lifecycle_state
      FROM runtime.tenant_entitlements te
     WHERE te.tenant_id = NEW.tenant_id;

    IF FOUND AND v_lifecycle_state = 'offboarded' THEN
        RAISE EXCEPTION 'Tenant % is offboarded and spatial writes are blocked.', NEW.tenant_id
            USING ERRCODE = 'P0016';
    END IF;

    SELECT ai.status
      INTO v_inst_status
      FROM runtime.app_instances ai
     WHERE ai.tenant_id = NEW.tenant_id
       AND ai.app_instance_id = NEW.app_instance_id;

    IF FOUND AND v_inst_status = 'offboarded'::runtime.instance_status THEN
        RAISE EXCEPTION 'Tenant instance % is offboarded and spatial writes are blocked.', NEW.app_instance_id
            USING ERRCODE = 'P0016';
    END IF;

    RETURN NEW;
END;
$$;
ALTER FUNCTION seam_spatial.enforce_tenant_active() OWNER TO pgaaf_migration_owner;

REVOKE ALL ON FUNCTION seam_spatial.enforce_tenant_active() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION seam_spatial.enforce_tenant_active() TO pgaaf_gateway_role, pgaaf_direct_operator;

DROP TRIGGER IF EXISTS trg_geo_asset_enforce_tenant_active ON seam_spatial.geo_asset;
CREATE TRIGGER trg_geo_asset_enforce_tenant_active
    BEFORE INSERT OR UPDATE ON seam_spatial.geo_asset
    FOR EACH ROW
    EXECUTE FUNCTION seam_spatial.enforce_tenant_active();

-- SECURITY INVOKER radius lookup wrapper enforces caller FORCE RLS and validates finite bounds.
CREATE OR REPLACE FUNCTION seam_spatial.find_within_degrees(
    p_lon double precision,
    p_lat double precision,
    p_radius_deg double precision,
    p_limit integer DEFAULT 20
)
RETURNS TABLE (
    public_id UUID,
    label TEXT,
    distance_deg DOUBLE PRECISION
)
LANGUAGE plpgsql
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_target public.geometry;
BEGIN
    IF p_lon IS NULL OR p_lat IS NULL OR p_radius_deg IS NULL
       OR p_lon < -180 OR p_lon > 180
       OR p_lat < -90 OR p_lat > 90
       OR p_radius_deg <= 0 OR p_radius_deg > 180
       OR p_lon IN ('NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision)
       OR p_lat IN ('NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision)
       OR p_radius_deg IN ('NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision)
    THEN
        RAISE EXCEPTION 'Invalid spatial radius query bounds: lon=%, lat=%, radius=%', p_lon, p_lat, p_radius_deg
            USING ERRCODE = '22023';
    END IF;

    v_target := public.ST_SetSRID(public.ST_MakePoint(p_lon, p_lat), 4326);
    RETURN QUERY
    SELECT
        a.public_id,
        a.label,
        public.ST_Distance(a.geom, v_target)::double precision AS distance_deg
    FROM seam_spatial.geo_asset a
    WHERE public.ST_DWithin(a.geom, v_target, p_radius_deg)
    ORDER BY public.ST_Distance(a.geom, v_target), a.id
    LIMIT GREATEST(1, LEAST(COALESCE(p_limit, 20), 100));
END;
$$;
ALTER FUNCTION seam_spatial.find_within_degrees(double precision, double precision, double precision, integer) OWNER TO pgaaf_migration_owner;

REVOKE ALL ON FUNCTION seam_spatial.find_within_degrees(double precision, double precision, double precision, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION seam_spatial.find_within_degrees(double precision, double precision, double precision, integer) TO pgaaf_gateway_role, pgaaf_direct_operator;

-- SECURITY INVOKER bounding-box wrapper enforces caller FORCE RLS and validates finite bounds.
CREATE OR REPLACE FUNCTION seam_spatial.find_in_bbox(
    p_min_lon double precision,
    p_min_lat double precision,
    p_max_lon double precision,
    p_max_lat double precision,
    p_limit integer DEFAULT 20
)
RETURNS TABLE (
    public_id UUID,
    label TEXT
)
LANGUAGE plpgsql
SECURITY INVOKER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    v_bbox public.geometry;
BEGIN
    IF p_min_lon IS NULL OR p_min_lat IS NULL OR p_max_lon IS NULL OR p_max_lat IS NULL
       OR p_min_lon < -180 OR p_min_lon > 180
       OR p_max_lon < -180 OR p_max_lon > 180
       OR p_min_lat < -90 OR p_min_lat > 90
       OR p_max_lat < -90 OR p_max_lat > 90
       OR p_min_lon > p_max_lon OR p_min_lat > p_max_lat
       OR p_min_lon IN ('NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision)
       OR p_max_lon IN ('NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision)
       OR p_min_lat IN ('NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision)
       OR p_max_lat IN ('NaN'::double precision, 'Infinity'::double precision, '-Infinity'::double precision)
    THEN
        RAISE EXCEPTION 'Invalid spatial bbox bounds: min_lon=%, min_lat=%, max_lon=%, max_lat=%', p_min_lon, p_min_lat, p_max_lon, p_max_lat
            USING ERRCODE = '22023';
    END IF;

    v_bbox := public.ST_MakeEnvelope(p_min_lon, p_min_lat, p_max_lon, p_max_lat, 4326);
    RETURN QUERY
    SELECT a.public_id, a.label
    FROM seam_spatial.geo_asset a
    WHERE public.ST_Intersects(a.geom, v_bbox)
    ORDER BY a.id
    LIMIT GREATEST(1, LEAST(COALESCE(p_limit, 20), 100));
END;
$$;
ALTER FUNCTION seam_spatial.find_in_bbox(double precision, double precision, double precision, double precision, integer) OWNER TO pgaaf_migration_owner;

REVOKE ALL ON FUNCTION seam_spatial.find_in_bbox(double precision, double precision, double precision, double precision, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION seam_spatial.find_in_bbox(double precision, double precision, double precision, double precision, integer) TO pgaaf_gateway_role, pgaaf_direct_operator;
