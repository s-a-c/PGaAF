-- Phase 2 (Dual-Write + Chunked Backfill): 0 LEFT JOINs, idempotent ON CONFLICT DO NOTHING (0508 §6.4)
INSERT INTO migration_staging.work_item__category (tenant_id, app_instance_id, id, category)
SELECT b.tenant_id, b.app_instance_id, b.id, 'general'
FROM desk.work_item b
WHERE NOT EXISTS (
    SELECT 1
    FROM migration_staging.work_item__category s
    WHERE s.tenant_id = b.tenant_id
      AND s.app_instance_id = b.app_instance_id
      AND s.id = b.id
)
ON CONFLICT (tenant_id, app_instance_id, id) DO NOTHING;
