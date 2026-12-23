-- Phase 1 (Expand): 1:1 PK NOT NULL sidecar in migration_staging + FORCE RLS (0508 §6.4)
SET LOCAL ROLE pgaaf_migration_owner;

CREATE TABLE IF NOT EXISTS migration_staging.work_item__priority (
    tenant_id uuid NOT NULL,
    app_instance_id uuid NOT NULL,
    id bigint NOT NULL,
    priority smallint NOT NULL DEFAULT 2 CHECK (priority BETWEEN 0 AND 4),
    PRIMARY KEY (tenant_id, app_instance_id, id),
    FOREIGN KEY (tenant_id, app_instance_id, id)
        REFERENCES desk.work_item (tenant_id, app_instance_id, id)
        ON DELETE RESTRICT
);

SELECT runtime.ensure_tenant_instance_rls('migration_staging.work_item__priority'::regclass, 'work_item_priority_tenant_instance_isolation');

GRANT SELECT ON TABLE migration_staging.work_item__priority TO pgaaf_gateway_role, pgaaf_direct_operator;
GRANT MAINTAIN ON TABLE migration_staging.work_item__priority TO pgaaf_direct_operator;
GRANT SELECT, INSERT, UPDATE ON TABLE migration_staging.work_item__priority TO pgaaf_kernel_exec;

RESET ROLE;
