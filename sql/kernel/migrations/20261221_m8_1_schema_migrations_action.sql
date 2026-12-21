-- Standalone, idempotent kernel migration for existing pre-M8.1 databases (0529 Q3 / ADR-033).
-- Upgrades runtime.schema_migrations to support append-only 'apply' / 'upgrade' / 'rollback'
-- ledger entries and drops the pre-M8.1 UNIQUE(package_sha256) constraint.
--
-- Usage:
--   psql -v ON_ERROR_STOP=1 -f sql/kernel/migrations/20261221_m8_1_schema_migrations_action.sql

BEGIN;

SET LOCAL ROLE pgaaf_migration_owner;

DO $$
DECLARE
    v_conname text;
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_type t
        JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace
        WHERE n.nspname = 'runtime' AND t.typname = 'migration_action'
    ) THEN
        CREATE TYPE runtime.migration_action AS ENUM ('apply', 'upgrade', 'rollback');
    END IF;

    FOR v_conname IN
        SELECT con.conname
        FROM pg_catalog.pg_constraint con
        JOIN pg_catalog.pg_class c ON c.oid = con.conrelid
        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'runtime'
          AND c.relname = 'schema_migrations'
          AND con.contype = 'u'
          AND con.conkey = ARRAY[(
              SELECT a.attnum
              FROM pg_catalog.pg_attribute a
              WHERE a.attrelid = c.oid
                AND a.attname = 'package_sha256'
                AND NOT a.attisdropped
          )]::smallint[]
    LOOP
        EXECUTE pg_catalog.format(
            'ALTER TABLE runtime.schema_migrations DROP CONSTRAINT %I',
            v_conname
        );
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_catalog.pg_attribute a
        JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'runtime'
          AND c.relname = 'schema_migrations'
          AND a.attname = 'action'
          AND NOT a.attisdropped
    ) THEN
        ALTER TABLE runtime.schema_migrations
            ADD COLUMN action runtime.migration_action NOT NULL DEFAULT 'apply'::runtime.migration_action;
    END IF;
END;
$$;

CREATE INDEX IF NOT EXISTS idx_schema_migrations_schema_seq
    ON runtime.schema_migrations (schema_name, migration_seq DESC);

RESET ROLE;

COMMIT;
