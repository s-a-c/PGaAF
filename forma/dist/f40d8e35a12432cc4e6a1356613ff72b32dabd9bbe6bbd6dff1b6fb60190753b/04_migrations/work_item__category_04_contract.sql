-- Phase 4 (Contract): drop staging sidecar and previous shadow table after rollback window (0508 §6.4)
SET LOCAL ROLE pgaaf_migration_owner;

DROP TABLE IF EXISTS migration_staging.work_item__category;
DROP TABLE IF EXISTS desk.work_item__prev_f40d8e35;

RESET ROLE;
