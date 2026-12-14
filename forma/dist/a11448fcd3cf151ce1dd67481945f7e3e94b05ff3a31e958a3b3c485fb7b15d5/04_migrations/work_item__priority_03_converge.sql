-- Phase 3 (Converge — Opt-In Permanent 1:1 Vertical Extension View) (0508 §6.4)
SET LOCAL ROLE pgaaf_migration_owner;

CREATE OR REPLACE VIEW desk.v_work_item_priority
WITH (security_invoker = true) AS
SELECT b.*, s.priority
FROM desk.work_item b
INNER JOIN migration_staging.work_item__priority s
    ON s.tenant_id = b.tenant_id
   AND s.app_instance_id = b.app_instance_id
   AND s.id = b.id;

GRANT SELECT ON TABLE desk.v_work_item_priority TO pgaaf_gateway_role, pgaaf_direct_operator;

RESET ROLE;
