#![forbid(unsafe_code)]

use pgaaf_conformance::{gateway_password, operator_password, primary_dsn, worker_password};
use pgaaf_decision_ledgerdesk::generated::{FORMA_IR_SHA256, FORMA_SCHEMA_NAME};
use pgaaf_foundation::DiscoveryEnvelope;
use pgaaf_strata::{SchemaHashError, verify_schema_hash};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

const TIER1_LOCK_KEY: i64 = 19001003;
const TEMPLATE_DB: &str = "pgaaf_tier1_template";
const WORK_DB: &str = "pgaaf_tier1_work";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn sql_dir() -> PathBuf {
    workspace_root().join("sql").join("kernel")
}

fn load_kernel_sql() -> (String, String, String, String) {
    let dir = sql_dir();
    let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("read 01");
    let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("read 02");
    let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("read 03");

    let mut hasher = Sha256::new();
    hasher.update(s1.as_bytes());
    hasher.update(s2.as_bytes());
    hasher.update(s3.as_bytes());
    let checksum = format!("{:x}", hasher.finalize());
    (s1, s2, s3, checksum)
}

fn dsn_for_db(base_dsn: &str, db: &str) -> String {
    let idx = base_dsn.rfind('/').expect("dsn must contain /db");
    format!("{}/{db}", &base_dsn[..idx])
}

fn dsn_for_role(base_dsn: &str, role: &str, password: &str, db: &str) -> String {
    let without_scheme = base_dsn
        .strip_prefix("postgres://")
        .or_else(|| base_dsn.strip_prefix("postgresql://"))
        .expect("postgres:// scheme");
    let at_idx = without_scheme.find('@').expect("user:pass@host");
    let host_and_db = &without_scheme[at_idx + 1..];
    let slash_idx = host_and_db.rfind('/').expect("host/db");
    let host_port = &host_and_db[..slash_idx];
    format!("postgres://{role}:{password}@{host_port}/{db}")
}

async fn connect(dsn: &str) -> Client {
    let (client, connection) = tokio_postgres::connect(dsn, NoTls)
        .await
        .unwrap_or_else(|e| panic!("connect to {dsn} failed: {e}"));
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
}

async fn set_pooled_ctx(client: &Client, tenant: Uuid, instance: Uuid, principal: Uuid) {
    client
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', 'desk_operator', true)",
            &[&tenant.to_string(), &instance.to_string(), &principal.to_string()],
        )
        .await
        .expect("set pooled session context");
}

async fn ensure_tier1_work_db() -> String {
    let admin_dsn = primary_dsn();
    let admin = connect(&admin_dsn).await;
    admin
        .execute("SELECT pg_advisory_lock($1)", &[&TIER1_LOCK_KEY])
        .await
        .expect("acquire advisory lock");

    let (s1, s2, s3, checksum) = load_kernel_sql();

    let template_exists: bool = admin
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_database WHERE datname = $1)",
            &[&TEMPLATE_DB],
        )
        .await
        .expect("check template")
        .get(0);

    let mut rebuild = !template_exists;
    if template_exists {
        let tmpl_client = connect(&dsn_for_db(&admin_dsn, TEMPLATE_DB)).await;
        let stored: Option<String> = tmpl_client
            .query_opt(
                "SELECT pg_catalog.btrim(package_sha256) FROM runtime.schema_migrations WHERE schema_name = '_kernel_bundle'",
                &[],
            )
            .await
            .ok()
            .flatten()
            .map(|r| r.get(0));
        if stored.as_deref() != Some(checksum.as_str()) {
            rebuild = true;
        }
        drop(tmpl_client);
    }

    if rebuild {
        let _ = admin
            .batch_execute(&format!(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname IN ('{WORK_DB}', '{TEMPLATE_DB}') AND pid <> pg_backend_pid();"
            ))
            .await;
        let _ = admin
            .batch_execute(&format!("DROP DATABASE IF EXISTS {WORK_DB};"))
            .await;
        let _ = admin
            .batch_execute(&format!(
                "ALTER DATABASE {TEMPLATE_DB} WITH IS_TEMPLATE false;"
            ))
            .await;
        let _ = admin
            .batch_execute(&format!("DROP DATABASE IF EXISTS {TEMPLATE_DB};"))
            .await;

        admin
            .batch_execute(&format!("CREATE DATABASE {TEMPLATE_DB};"))
            .await
            .expect("create template db");

        let tmpl = connect(&dsn_for_db(&admin_dsn, TEMPLATE_DB)).await;
        tmpl.execute(
            "SELECT set_config('pgaaf.gateway_password', $1, false), set_config('pgaaf.worker_password', $2, false), set_config('pgaaf.operator_password', $3, false)",
            &[&gateway_password(), &worker_password(), &operator_password()],
        )
        .await
        .expect("configure role password settings");
        tmpl.batch_execute(&s1).await.expect("apply 01_roles");
        tmpl.batch_execute(&s2).await.expect("apply 02_runtime");
        tmpl.batch_execute(&s3).await.expect("apply 03_ledgerdesk");
        tmpl.execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) VALUES ($1, '_kernel_bundle', '3.0'), ($2, $3, '3.0')",
            &[&checksum, &FORMA_IR_SHA256, &FORMA_SCHEMA_NAME],
        )
        .await
        .expect("record migration checksums");
        drop(tmpl);

        admin
            .batch_execute(&format!(
                "ALTER DATABASE {TEMPLATE_DB} WITH IS_TEMPLATE true;"
            ))
            .await
            .expect("mark template");
    }

    let work_exists: bool = admin
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM pg_database WHERE datname = $1)",
            &[&WORK_DB],
        )
        .await
        .expect("check work db")
        .get(0);

    if !work_exists {
        admin
            .batch_execute(&format!("CREATE DATABASE {WORK_DB} TEMPLATE {TEMPLATE_DB};"))
            .await
            .expect("clone work db from template");
    }

    admin
        .execute("SELECT pg_advisory_unlock($1)", &[&TIER1_LOCK_KEY])
        .await
        .expect("release advisory lock");

    dsn_for_db(&admin_dsn, WORK_DB)
}

#[tokio::test]
async fn a1_temporal_without_overlaps_rejects_overlap_with_23p01() {
    let _ = ensure_tier1_work_db().await;
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let client = connect(&gw_dsn).await;

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let resource = Uuid::now_v7();

    client.batch_execute("BEGIN; SAVEPOINT sp_a1;").await.expect("begin");
    set_pooled_ctx(&client, tenant, instance, principal).await;

    client
        .execute(
            "INSERT INTO desk.resource_reservation (tenant_id, app_instance_id, resource_id, valid_during, holder)
             VALUES ($1, $2, $3, tstzrange('2026-06-01 10:00:00+00', '2026-06-01 12:00:00+00'), 'alice')",
            &[&tenant, &instance, &resource],
        )
        .await
        .expect("first reservation must succeed");

    let overlap_err = client
        .execute(
            "INSERT INTO desk.resource_reservation (tenant_id, app_instance_id, resource_id, valid_during, holder)
             VALUES ($1, $2, $3, tstzrange('2026-06-01 11:00:00+00', '2026-06-01 13:00:00+00'), 'bob')",
            &[&tenant, &instance, &resource],
        )
        .await
        .expect_err("overlapping reservation must fail with 23P01");

    assert_eq!(
        overlap_err.code().map(|c| c.code()),
        Some("23P01"),
        "expected SQLSTATE 23P01, got {overlap_err:?}"
    );

    client
        .batch_execute("ROLLBACK TO SAVEPOINT sp_a1; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup");
}

#[tokio::test]
async fn a2_rls_force_multi_instance_system_user_parity_and_quotas() {
    let work_dsn = ensure_tier1_work_db().await;
    let admin = connect(&work_dsn).await;

    // 1. FORCE RLS on every tenant/instance table
    let missing_rls: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_class c
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname IN ('runtime', 'desk', 'migration_staging')
               AND c.relkind IN ('r', 'p')
               AND c.relname NOT IN ('error_catalog', 'schema_migrations')
               AND NOT c.relispartition
               AND NOT (c.relrowsecurity AND c.relforcerowsecurity)",
            &[],
        )
        .await
        .expect("query rls")
        .get(0);
    assert_eq!(missing_rls, 0, "every tenant/instance table must have ENABLE + FORCE RLS");

    // 2. Zero tables owned by pgaaf_kernel_exec or pgaaf_outbox_worker
    let worker_owned: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_class c
             JOIN pg_roles r ON r.oid = c.relowner
             WHERE c.relkind IN ('r', 'p')
               AND r.rolname IN ('pgaaf_kernel_exec', 'pgaaf_outbox_worker')",
            &[],
        )
        .await
        .expect("query worker tables")
        .get(0);
    assert_eq!(worker_owned, 0, "kernel_exec and outbox_worker must own 0 tables");

    // 3. Every SECURITY DEFINER function pins search_path = pg_catalog, pg_temp
    let unpinned: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_proc p
             JOIN pg_namespace n ON n.oid = p.pronamespace
             WHERE n.nspname IN ('runtime', 'desk')
               AND p.prosecdef = true
               AND NOT (COALESCE(p.proconfig, ARRAY[]::text[]) @> ARRAY['search_path=pg_catalog, pg_temp'])",
            &[],
        )
        .await
        .expect("query proconfig")
        .get(0);
    assert_eq!(unpinned, 0, "every SECURITY DEFINER must pin search_path=pg_catalog, pg_temp");

    // 4. Zero pgaaf_kernel_exec RLS bypass on domain & sidecar tables (0516 q5)
    let kernel_bypass: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_policies
             WHERE schemaname IN ('desk', 'migration_staging')
               AND (COALESCE(qual, '') LIKE '%pgaaf_kernel_exec%' OR COALESCE(with_check, '') LIKE '%pgaaf_kernel_exec%')",
            &[],
        )
        .await
        .expect("check kernel bypass")
        .get(0);
    assert_eq!(kernel_bypass, 0, "domain and sidecar RLS policies must not bypass for pgaaf_kernel_exec");

    // 5. Composite (tenant_id, app_instance_id) isolation across instances & tenants
    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let inst_1 = Uuid::now_v7();
    let inst_2 = Uuid::now_v7();
    let principal_a = Uuid::now_v7();

    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let gw = connect(&gw_dsn).await;
    gw.batch_execute("BEGIN; SAVEPOINT sp_a2;").await.expect("begin");
    set_pooled_ctx(&gw, tenant_a, inst_1, principal_a).await;

    let _: serde_json::Value = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Tenant A Inst 1 Secret', 1::smallint)",
            &[&format!("k-a2-{tenant_a}")],
        )
        .await
        .expect("create in tenant_a/inst_1")
        .get(0);

    // Same tenant, DIFFERENT app_instance_id must see 0 rows
    set_pooled_ctx(&gw, tenant_a, inst_2, principal_a).await;
    let visible_inst2 = gw
        .query("SELECT * FROM desk.list_work_items()", &[])
        .await
        .expect("list as inst_2");
    assert_eq!(visible_inst2.len(), 0, "inst_2 of same tenant must see 0 rows of inst_1");

    // Different tenant must see 0 rows
    set_pooled_ctx(&gw, tenant_b, inst_1, principal_a).await;
    let visible_b = gw
        .query("SELECT * FROM desk.list_work_items()", &[])
        .await
        .expect("list as tenant_b");
    assert_eq!(visible_b.len(), 0, "tenant_b must see 0 rows of tenant_a");

    // 6. Transactional subscription quota enforcement (0515 q8, 0516 q5)
    admin
        .execute(
            "INSERT INTO runtime.tenant_entitlements (tenant_id, subscription_tier, max_app_instances, max_entities_per_instance)
             VALUES ($1, 'starter', 1, 100)
             ON CONFLICT (tenant_id) DO UPDATE SET max_app_instances = 1",
            &[&tenant_a],
        )
        .await
        .expect("seed entitlement");

    set_pooled_ctx(&gw, tenant_a, inst_1, principal_a).await;
    let prov1: Uuid = gw
        .query_one("SELECT runtime.provision_app_instance('ledgerdesk', 'primary')", &[])
        .await
        .expect("first instance within quota must succeed")
        .get(0);
    assert_eq!(prov1.get_version_num(), 7, "app_instance_id must be UUIDv7");

    gw.batch_execute("SAVEPOINT sp_quota;").await.expect("sp_quota");
    let quota_err = gw
        .query_one("SELECT runtime.provision_app_instance('ledgerdesk', 'overflow')", &[])
        .await
        .expect_err("second instance exceeding max_app_instances=1 must raise P0013");
    assert_eq!(quota_err.code().map(|c| c.code()), Some("P0013"));
    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_quota;").await.expect("rb quota");

    let gw_surface: serde_json::Value = gw
        .query_one("SELECT runtime.discover_surface('mcp', 3, 'core')", &[])
        .await
        .expect("gw discover_surface")
        .get(0);

    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_a2; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup gw");

    // 7. Direct operator SYSTEM_USER dual-path RLS parity & set_config spoof blocked
    let op_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_direct_operator",
        &operator_password(),
        WORK_DB,
    );
    let op = connect(&op_dsn).await;
    let op_sys_user: String = op
        .query_one("SELECT SYSTEM_USER", &[])
        .await
        .expect("query SYSTEM_USER")
        .get(0);

    admin
        .execute(
            "INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants)
             VALUES ($1, $2, $3, $4, ARRAY['desk_operator']::text[])
             ON CONFLICT (system_user_dn) DO UPDATE SET tenant_id = EXCLUDED.tenant_id, app_instance_id = EXCLUDED.app_instance_id",
            &[&tenant_a, &inst_1, &principal_a, &op_sys_user],
        )
        .await
        .expect("bind direct operator SYSTEM_USER");

    op.batch_execute("BEGIN;").await.expect("begin op");
    // Attempt to spoof tenant_b via set_config
    set_pooled_ctx(&op, tenant_b, inst_2, principal_a).await;

    let trusted: bool = op
        .query_one("SELECT runtime.is_trusted_pooled_session()", &[])
        .await
        .expect("check trusted")
        .get(0);
    assert!(!trusted, "direct operator must never pass is_trusted_pooled_session()");

    let resolved_tenant: Uuid = op
        .query_one("SELECT runtime.current_tenant_id()", &[])
        .await
        .expect("resolve tenant via SYSTEM_USER")
        .get(0);
    assert_eq!(
        resolved_tenant, tenant_a,
        "direct operator must ignore spoofed app.tenant_id GUC and resolve via SYSTEM_USER"
    );

    let op_surface: serde_json::Value = op
        .query_one("SELECT runtime.discover_surface('mcp', 3, 'core')", &[])
        .await
        .expect("op discover_surface")
        .get(0);
    assert_eq!(
        op_surface["operations"], gw_surface["operations"],
        "pooled gateway and direct SYSTEM_USER must see identical discover_surface operations"
    );

    let spoof_err = op
        .query_one(
            "SELECT desk.create_work_item('spoof-key', 'Spoofed', 2::smallint)",
            &[],
        )
        .await
        .expect_err("direct operator must not execute desk.create_work_item");
    assert_eq!(spoof_err.code().map(|c| c.code()), Some("42501"));

    op.batch_execute("ROLLBACK; RESET ALL;").await.expect("cleanup op");
    let _ = admin
        .execute("DELETE FROM runtime.principal_bindings WHERE system_user_dn = $1", &[&op_sys_user])
        .await;
    let _ = admin
        .execute("DELETE FROM runtime.tenant_entitlements WHERE tenant_id = $1", &[&tenant_a])
        .await;
}

#[tokio::test]
async fn a3_ledger_immutability_dual_keys_not_null_and_4phase_sidecar_migration() {
    let work_dsn = ensure_tier1_work_db().await;
    let admin = connect(&work_dsn).await;

    async fn count_nullable(client: &Client) -> i64 {
        client
            .query_one(
                "SELECT count(*)
                 FROM pg_attribute a
                 JOIN pg_class c ON c.oid = a.attrelid
                 JOIN pg_namespace n ON n.oid = c.relnamespace
                 WHERE n.nspname IN ('runtime', 'desk', 'migration_staging')
                   AND c.relkind IN ('r', 'p')
                   AND a.attnum > 0
                   AND NOT a.attisdropped
                   AND NOT a.attnotnull",
                &[],
            )
            .await
            .expect("query attnotnull")
            .get::<_, i64>(0)
    }

    // 1. 100% NOT NULL across all runtime/desk/migration_staging tables
    assert_eq!(
        count_nullable(&admin).await,
        0,
        "all kernel and domain columns must have attnotnull = true"
    );

    // 2. Negative control: prove the catalog check catches a nullable column
    admin.batch_execute("BEGIN; SAVEPOINT sp_neg_null;").await.expect("begin");
    admin
        .batch_execute("CREATE TABLE desk._neg_nullable_probe (id uuid NOT NULL, bad_col text NULL);")
        .await
        .expect("create negative probe");
    assert_eq!(
        count_nullable(&admin).await,
        1,
        "negative control must catch nullable column"
    );
    admin
        .batch_execute("ROLLBACK TO SAVEPOINT sp_neg_null; ROLLBACK;")
        .await
        .expect("rollback neg");

    // 3. Dual keys verified (BIGINT GENERATED ALWAYS AS IDENTITY + UUIDv7 public_id)
    let id_identity: String = admin
        .query_one(
            "SELECT attidentity::text
             FROM pg_attribute
             WHERE attrelid = 'desk.work_item'::regclass AND attname = 'id'",
            &[],
        )
        .await
        .expect("check id identity")
        .get(0);
    assert_eq!(id_identity, "a", "desk.work_item.id must be GENERATED ALWAYS AS IDENTITY");

    // 4. Every leaf partition of desk.work_item_fact has ENABLE ALWAYS trigger (tgenabled = 'A')
    let missing_always: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_inherits i
             JOIN pg_class child ON child.oid = i.inhrelid
             WHERE i.inhparent = 'desk.work_item_fact'::regclass
               AND NOT EXISTS (
                   SELECT 1 FROM pg_trigger t
                   WHERE t.tgrelid = child.oid
                     AND NOT t.tgisinternal
                     AND t.tgenabled = 'A'
               )",
            &[],
        )
        .await
        .expect("check leaf triggers")
        .get(0);
    assert_eq!(missing_always, 0, "every ledger leaf must have an ENABLE ALWAYS trigger");

    // 5. Even superuser under session_replication_role = replica hits P0007
    admin.batch_execute("BEGIN; SAVEPOINT sp_rep;").await.expect("begin rep");
    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let wi_pub = Uuid::now_v7();
    admin
        .execute(
            "INSERT INTO desk.work_item_fact (tenant_id, app_instance_id, work_item_id, work_item_public_id, ledger_seq, event_type, payload, occurred_at)
             VALUES ($1, $2, 1, $3, 1, 'probe', '{}'::jsonb, '2026-06-15 12:00:00+00'::timestamptz)",
            &[&tenant, &instance, &wi_pub],
        )
        .await
        .expect("seed fact");

    admin
        .batch_execute("SET LOCAL session_replication_role = replica;")
        .await
        .expect("set replica role");

    admin.batch_execute("SAVEPOINT sp_del;").await.expect("sp_del");
    let del_err = admin
        .execute(
            "DELETE FROM desk.work_item_fact WHERE tenant_id = $1",
            &[&tenant],
        )
        .await
        .expect_err("DELETE under replica role must raise P0007");
    assert_eq!(del_err.code().map(|c| c.code()), Some("P0007"));
    admin.batch_execute("ROLLBACK TO SAVEPOINT sp_del;").await.expect("rb del");

    let upd_err = admin
        .execute(
            "UPDATE desk.work_item_fact SET event_type = 'tampered' WHERE tenant_id = $1",
            &[&tenant],
        )
        .await
        .expect_err("UPDATE under replica role must raise P0007");
    assert_eq!(upd_err.code().map(|c| c.code()), Some("P0007"));

    admin
        .batch_execute("ROLLBACK TO SAVEPOINT sp_rep; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup rep");

    // 6. Execute Forma-generated 4-phase NOT NULL sidecar migration (Expand -> Backfill -> Converge -> Contract)
    let mig_dir = workspace_root()
        .join("forma")
        .join("dist")
        .join(FORMA_IR_SHA256)
        .join("04_migrations");
    let phases = [
        "work_item__category_01_expand.sql",
        "work_item__category_02_backfill.sql",
        "work_item__category_03_converge.sql",
        "work_item__category_04_contract.sql",
    ];

    admin.batch_execute("BEGIN; SAVEPOINT sp_sidecar;").await.expect("begin sidecar");
    let principal = Uuid::now_v7();
    admin
        .execute(
            "INSERT INTO desk.work_item (tenant_id, app_instance_id, title, created_by) VALUES ($1, $2, 'Sidecar Probe', $3)",
            &[&tenant, &instance, &principal],
        )
        .await
        .expect("seed base row for sidecar");

    for phase in phases {
        let sql = std::fs::read_to_string(mig_dir.join(phase))
            .unwrap_or_else(|e| panic!("read {phase}: {e}"));
        admin
            .batch_execute(&sql)
            .await
            .unwrap_or_else(|e| panic!("execute {phase} failed: {e}"));
        assert_eq!(
            count_nullable(&admin).await,
            0,
            "attnotnull = true must hold continuously after {phase}"
        );
    }

    let migrated_cat: String = admin
        .query_one(
            "SELECT category FROM desk.work_item WHERE tenant_id = $1 AND app_instance_id = $2",
            &[&tenant, &instance],
        )
        .await
        .expect("read converged category column")
        .get(0);
    assert_eq!(migrated_cat, "general");

    // Verify converged table preserves GENERATED ALWAYS AS IDENTITY and synchronized sequence (0516 q2)
    let post_swap_identity: String = admin
        .query_one(
            "SELECT attidentity::text FROM pg_attribute WHERE attrelid = 'desk.work_item'::regclass AND attname = 'id'",
            &[],
        )
        .await
        .expect("check post-swap attidentity")
        .get(0);
    assert_eq!(post_swap_identity, "a", "shadow-swapped desk.work_item.id must stay GENERATED ALWAYS AS IDENTITY");

    let next_id: i64 = admin
        .query_one(
            "INSERT INTO desk.work_item (tenant_id, app_instance_id, title, created_by)
             VALUES ($1, $2, 'Post-Swap Row', $3)
             RETURNING id",
            &[&tenant, &instance, &principal],
        )
        .await
        .expect("insert after shadow-swap must advance identity sequence without PK collision")
        .get(0);
    assert!(next_id >= 2, "post-swap identity must advance past copied id=1, got {next_id}");

    admin
        .batch_execute("ROLLBACK TO SAVEPOINT sp_sidecar; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup sidecar");
}

#[tokio::test]
async fn a4_idempotency_7day_on_conflict_do_select_p0010_and_p0009_concurrency() {
    let _ = ensure_tier1_work_db().await;
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let gw = connect(&gw_dsn).await;

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let idem_key = format!("idem-{}", Uuid::now_v7());

    gw.batch_execute("BEGIN; SAVEPOINT sp_a4;").await.expect("begin");
    set_pooled_ctx(&gw, tenant, instance, principal).await;

    let first: serde_json::Value = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Ship PG19 Harness', 1::smallint)",
            &[&idem_key],
        )
        .await
        .expect("first create")
        .get(0);
    assert_eq!(first["replayed"], false);
    assert_eq!(first["ledger_seq"], 1);
    let work_item_id = Uuid::parse_str(first["work_item_id"].as_str().unwrap()).unwrap();
    assert_eq!(work_item_id.get_version_num(), 7, "external public_id must be UUIDv7");

    let replay: serde_json::Value = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Ship PG19 Harness', 1::smallint)",
            &[&idem_key],
        )
        .await
        .expect("idempotent replay")
        .get(0);
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["work_item_id"], first["work_item_id"]);

    let rows = gw
        .query("SELECT * FROM desk.list_work_items()", &[])
        .await
        .expect("list work items");
    assert_eq!(rows.len(), 1, "idempotent replay must not duplicate work_item");

    gw.batch_execute("SAVEPOINT sp_p0010;").await.expect("sp_p0010");
    let conflict_err = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Mutated Payload', 1::smallint)",
            &[&idem_key],
        )
        .await
        .expect_err("payload mismatch must raise P0010");
    assert_eq!(conflict_err.code().map(|c| c.code()), Some("P0010"));
    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_p0010;").await.expect("rb p0010");

    // Optimistic concurrency assign_work_item (ledger_seq 1 -> 2, same-day replay -> replayed=true, payload mismatch -> P0010, stale 1 -> P0009)
    let assign_idem = format!("assign-1-{}", Uuid::now_v7());
    let assigned: serde_json::Value = gw
        .query_one(
            "SELECT desk.assign_work_item($1, $2, 'bob', 1::bigint)",
            &[&assign_idem, &work_item_id],
        )
        .await
        .expect("assign with expected_ledger_seq=1 must succeed")
        .get(0);
    assert_eq!(assigned["ledger_seq"], 2);
    assert_eq!(assigned["replayed"], false);

    // Same-day idempotent replay with original expected_ledger_seq=1 MUST short-circuit BEFORE P0009 check
    let assign_replay: serde_json::Value = gw
        .query_one(
            "SELECT desk.assign_work_item($1, $2, 'bob', 1::bigint)",
            &[&assign_idem, &work_item_id],
        )
        .await
        .expect("same-day assign_work_item replay must return stored receipt, not P0009")
        .get(0);
    assert_eq!(assign_replay["replayed"], true);
    assert_eq!(assign_replay["ledger_seq"], 2);

    gw.batch_execute("SAVEPOINT sp_assign_p0010;").await.expect("sp_assign_p0010");
    let assign_mismatch = gw
        .query_one(
            "SELECT desk.assign_work_item($1, $2, 'mallory', 1::bigint)",
            &[&assign_idem, &work_item_id],
        )
        .await
        .expect_err("reused assign idempotency key with different assignee must raise P0010");
    assert_eq!(assign_mismatch.code().map(|c| c.code()), Some("P0010"));
    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_assign_p0010;").await.expect("rb assign p0010");

    gw.batch_execute("SAVEPOINT sp_p0009;").await.expect("sp_p0009");
    let stale_err = gw
        .query_one(
            "SELECT desk.assign_work_item($1, $2, 'carol', 1::bigint)",
            &[&format!("assign-stale-{}", Uuid::now_v7()), &work_item_id],
        )
        .await
        .expect_err("stale expected_ledger_seq=1 must raise P0009");
    assert_eq!(stale_err.code().map(|c| c.code()), Some("P0009"));
    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_p0009;").await.expect("rb p0009");

    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_a4; ROLLBACK; RESET ALL;")
        .await
        .expect("cleanup a4");
}

#[tokio::test]
async fn a5_pg_depend_plpgsql_check_discover_surface_error_catalog_and_gateway_handshake() {
    let work_dsn = ensure_tier1_work_db().await;
    let admin = connect(&work_dsn).await;

    // 1. pg_depend tracks desk.list_work_items -> desk.work_item
    let dep_count: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_depend d
             WHERE d.classid = 'pg_proc'::regclass
               AND d.objid = 'desk.list_work_items()'::regprocedure
               AND d.refclassid = 'pg_class'::regclass
               AND d.refobjid = 'desk.work_item'::regclass",
            &[],
        )
        .await
        .expect("query pg_depend")
        .get(0);
    assert!(
        dep_count >= 1,
        "BEGIN ATOMIC desk.list_work_items() must record compile-time dependency on desk.work_item"
    );

    // 2. Zero orphan contract_metadata rows under pgaaf_migration_owner
    admin.batch_execute("BEGIN; SET LOCAL ROLE pgaaf_migration_owner;").await.expect("role");
    let meta_cnt: i64 = admin
        .query_one("SELECT count(*) FROM runtime.contract_metadata", &[])
        .await
        .expect("count metadata")
        .get(0);
    let real_cnt: i64 = admin
        .query_one("SELECT count(*) FROM runtime.v_contract_realization", &[])
        .await
        .expect("count realization")
        .get(0);
    admin.batch_execute("ROLLBACK;").await.expect("rb");
    assert!(meta_cnt >= 5, "expected at least 5 registered LedgerDesk contracts, got {meta_cnt}");
    assert_eq!(meta_cnt, real_cnt, "zero-orphan v_contract_realization gate must hold");

    // 3. plpgsql_check_function(p.oid, fatal_errors => true) reports 0 errors across runtime & desk
    let check_errors: Vec<String> = admin
        .query(
            "SELECT p.oid::regprocedure::text || ': ' || msg
             FROM pg_proc p
             JOIN pg_namespace n ON n.oid = p.pronamespace
             JOIN pg_language l ON l.oid = p.prolang
             CROSS JOIN LATERAL plpgsql_check_function(p.oid, fatal_errors => true) AS msg
             WHERE n.nspname IN ('runtime', 'desk')
               AND l.lanname = 'plpgsql'
               AND p.prorettype <> 'trigger'::regtype",
            &[],
        )
        .await
        .expect("run plpgsql_check")
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .collect();
    assert!(
        check_errors.is_empty(),
        "plpgsql_check reported errors: {check_errors:?}"
    );

    // 4. discover_surface('mcp', 3, 'core') deserializes into DiscoveryEnvelope <= 4,000 tokens
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let gw = connect(&gw_dsn).await;
    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();

    gw.batch_execute("BEGIN;").await.expect("begin discover");
    set_pooled_ctx(&gw, tenant, instance, principal).await;
    let payload: serde_json::Value = gw
        .query_one("SELECT runtime.discover_surface('mcp', 3, 'core')", &[])
        .await
        .expect("discover_surface")
        .get(0);
    let envelope: DiscoveryEnvelope =
        serde_json::from_value(payload.clone()).expect("deserialize DiscoveryEnvelope");
    assert_eq!(envelope.schema_version, "3.2");
    assert!(envelope.operations.iter().any(|op| op.proc == "list_work_items" && op.read_only));
    assert!(envelope.operations.iter().any(|op| op.proc == "get_work_item" && op.is_resource));
    assert!(envelope.operations.iter().any(|op| op.proc == "create_work_item" && op.is_task));
    assert!(envelope.operations.iter().any(|op| op.proc == "assign_work_item" && op.is_task));
    assert!(
        !envelope.operations.iter().any(|op| op.proc == "reserve_slot"),
        "extended-tier reserve_slot must not appear in core MCP discovery"
    );
    assert!(envelope.error_catalog.len() >= 18, "expected full pruned v3 error_catalog");

    let serialized = serde_json::to_string(&payload).expect("serialize discovery");
    let approx_tokens = serialized.len().div_ceil(4);
    assert!(
        approx_tokens <= 4000,
        "MCP core discovery payload exceeded 4,000 token budget: {approx_tokens}"
    );

    // 4b. desk_viewer role sees read-only queries and 0 mutating commands
    gw.execute("SELECT set_config('app.roles', 'desk_viewer', true)", &[])
        .await
        .expect("switch to desk_viewer");
    let viewer_payload: serde_json::Value = gw
        .query_one("SELECT runtime.discover_surface('mcp', 3, 'all')", &[])
        .await
        .expect("viewer discover_surface")
        .get(0);
    let viewer_envelope: DiscoveryEnvelope =
        serde_json::from_value(viewer_payload).expect("deserialize viewer DiscoveryEnvelope");
    assert!(
        viewer_envelope.operations.iter().all(|op| op.primitive != "command"),
        "desk_viewer must see zero mutating commands, got: {:?}",
        viewer_envelope.operations
    );
    assert!(
        viewer_envelope.operations.iter().any(|op| op.proc == "list_work_items")
            && viewer_envelope.operations.iter().any(|op| op.proc == "get_work_item"),
        "desk_viewer must see list_work_items and get_work_item"
    );
    gw.batch_execute("ROLLBACK;").await.expect("rollback discover");

    // 5. Unsupported major version raises P0012
    let major_err = gw
        .query_one("SELECT runtime.discover_surface('mcp', 2, 'core')", &[])
        .await
        .expect_err("unsupported major version must raise P0012");
    assert_eq!(major_err.code().map(|c| c.code()), Some("P0012"));

    // 6. Gateway startup FORMA_IR_SHA256 hash handshake (0508 §4.2)
    verify_schema_hash(&gw, FORMA_SCHEMA_NAME, FORMA_IR_SHA256)
        .await
        .expect("matching FORMA_IR_SHA256 must pass gateway handshake");
    let mismatch = verify_schema_hash(&gw, FORMA_SCHEMA_NAME, &"0".repeat(64))
        .await
        .expect_err("mismatched FORMA_IR_SHA256 must fail closed");
    assert!(matches!(mismatch, SchemaHashError::HashMismatch { .. }));

    // 7. Pruned v3 error_catalog blocks P0008 and P0014
    let pruned_present: i64 = admin
        .query_one(
            "SELECT count(*) FROM runtime.error_catalog WHERE sqlstate IN ('P0008', 'P0014')",
            &[],
        )
        .await
        .expect("query pruned codes")
        .get(0);
    assert_eq!(pruned_present, 0, "P0008 and P0014 must be absent from error_catalog");

    admin.batch_execute("BEGIN; SAVEPOINT sp_errcat;").await.expect("begin");
    for forbidden in ["P0008", "P0014"] {
        admin.batch_execute("SAVEPOINT sp_ins;").await.expect("sp_ins");
        let err = admin
            .execute(
                "INSERT INTO runtime.error_catalog
                 (sqlstate, error_code, http_status, cli_exit_code, mcp_is_error, retryable, problem_type_uri, title, detail_template, surface_tier)
                 VALUES ($1, 'BLOCKED', 500, 70, true, false, 'urn:pgaaf:error:blocked', 'Blocked', 'Blocked', 'kernel')",
                &[&forbidden],
            )
            .await
            .expect_err("pruned sqlstate must be rejected by CHECK constraint");
        assert_eq!(err.code().map(|c| c.code()), Some("23514"));
        admin
            .batch_execute("ROLLBACK TO SAVEPOINT sp_ins;")
            .await
            .expect("rb ins");
    }
    admin
        .batch_execute("ROLLBACK TO SAVEPOINT sp_errcat; ROLLBACK;")
        .await
        .expect("cleanup errcat");
}

#[tokio::test]
async fn a8_core_contrib_extensions_and_operator_only_introspection() {
    let work_dsn = ensure_tier1_work_db().await;
    let admin = connect(&work_dsn).await;

    // 1. All six Core extensions (baseline + S-1013 contrib quartet) are installed
    let installed: Vec<String> = admin
        .query(
            "SELECT extname FROM pg_catalog.pg_extension
             WHERE extname IN ('btree_gist', 'plpgsql_check', 'pg_stat_statements', 'pg_trgm', 'pgstattuple', 'amcheck')
             ORDER BY extname",
            &[],
        )
        .await
        .expect("query pg_extension")
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(
        installed,
        vec![
            "amcheck",
            "btree_gist",
            "pg_stat_statements",
            "pg_trgm",
            "pgstattuple",
            "plpgsql_check",
        ],
        "all 6 Core extensions must be installed in the kernel template"
    );

    // 2. pg_trgm is usable by pooled gateway sessions
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let gw = connect(&gw_dsn).await;
    let sim: f32 = gw
        .query_one("SELECT public.similarity('ledgerdesk', 'ledger_desk')", &[])
        .await
        .expect("pg_trgm similarity must work for gateway")
        .get(0);
    assert!(sim > 0.5, "expected pg_trgm similarity > 0.5, got {sim}");

    // 3. pgaaf_direct_operator holds pg_read_all_stats, pg_stat_scan_tables, and amcheck/pg_stat_statements privileges (0324 q7)
    let op_grants: (bool, bool, bool, bool) = admin
        .query_one(
            "SELECT
                pg_has_role('pgaaf_direct_operator', 'pg_read_all_stats', 'USAGE'),
                pg_has_role('pgaaf_direct_operator', 'pg_stat_scan_tables', 'USAGE'),
                has_table_privilege('pgaaf_direct_operator', 'public.pg_stat_statements', 'SELECT'),
                has_function_privilege('pgaaf_direct_operator', 'public.bt_index_check(regclass)', 'EXECUTE')",
            &[],
        )
        .await
        .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
        .expect("query operator introspection privileges");
    assert_eq!(
        op_grants,
        (true, true, true, true),
        "pgaaf_direct_operator must hold all Core introspection privileges"
    );

    let op_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_direct_operator",
        &operator_password(),
        WORK_DB,
    );
    let op = connect(&op_dsn).await;
    let pages: i64 = op
        .query_one("SELECT public.pg_relpages('desk.work_item')", &[])
        .await
        .expect("pgaaf_direct_operator must run pgstattuple pg_relpages")
        .get(0);
    assert!(pages >= 0, "pg_relpages must return non-negative page count");

    // 4. Non-operator roles hold zero introspection privileges (A2 least privilege)
    for role in ["pgaaf_gateway_role", "pgaaf_outbox_worker", "pgaaf_kernel_exec"] {
        let leaks: (bool, bool, bool, bool) = admin
            .query_one(
                "SELECT
                    pg_has_role($1, 'pg_read_all_stats', 'USAGE'),
                    pg_has_role($1, 'pg_stat_scan_tables', 'USAGE'),
                    has_table_privilege($1, 'public.pg_stat_statements', 'SELECT'),
                    has_function_privilege($1, 'public.bt_index_check(regclass)', 'EXECUTE')",
                &[&role],
            )
            .await
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
            .expect("query role privilege leaks");
        assert_eq!(
            leaks,
            (false, false, false, false),
            "role {role} must have zero introspection privileges"
        );
    }

    // 5. Runtime execution under pgaaf_gateway_role fails closed with SQLSTATE 42501
    for sql in [
        "SELECT count(*) FROM public.pg_stat_statements",
        "SELECT public.pg_relpages('desk.work_item')",
        "SELECT public.bt_index_check('desk.work_item_pkey')",
    ] {
        let err = gw
            .query(sql, &[])
            .await
            .expect_err("gateway introspection query must fail closed");
        assert_eq!(
            err.code().map(|c| c.code()),
            Some("42501"),
            "expected SQLSTATE 42501 for `{sql}`, got {err:?}"
        );
    }
}

#[tokio::test]
async fn temporal_foreign_key_period_enforced_by_live_pg19() {
    let work_dsn = ensure_tier1_work_db().await;
    let mut admin = connect(&work_dsn).await;

    let mut entities = std::collections::BTreeMap::new();
    entities.insert(
        "temp_parent_window".to_string(),
        pgaaf_forma::ir::EntityDef {
            aggregate_head: false,
            temporal_key: Some(pgaaf_forma::TemporalKeyDef {
                key_columns: vec!["resource_id".to_string()],
                range_column: "valid_during".to_string(),
            }),
            temporal_foreign_keys: vec![],
            ledger: None,
            columns: vec![
                pgaaf_forma::ir::ColumnDef {
                    name: "resource_id".to_string(),
                    pg_type: Some("uuid".to_string()),
                    domain: None,
                    default: None,
                    check: None,
                    generated_virtual: None,
                    nullable: false,
                },
                pgaaf_forma::ir::ColumnDef {
                    name: "valid_during".to_string(),
                    pg_type: Some("tstzrange".to_string()),
                    domain: None,
                    default: None,
                    check: None,
                    generated_virtual: None,
                    nullable: false,
                },
            ],
            sidecars: vec![],
        },
    );
    entities.insert(
        "temp_child_alloc".to_string(),
        pgaaf_forma::ir::EntityDef {
            aggregate_head: false,
            temporal_key: Some(pgaaf_forma::TemporalKeyDef {
                key_columns: vec!["resource_id".to_string()],
                range_column: "valid_during".to_string(),
            }),
            temporal_foreign_keys: vec![pgaaf_forma::TemporalForeignKeyDef {
                columns: vec!["resource_id".to_string()],
                range_column: "valid_during".to_string(),
                references_entity: "temp_parent_window".to_string(),
                references_columns: vec!["resource_id".to_string()],
                references_range_column: "valid_during".to_string(),
                on_delete: Some("NO ACTION".to_string()),
                on_update: None,
            }],
            ledger: None,
            columns: vec![
                pgaaf_forma::ir::ColumnDef {
                    name: "resource_id".to_string(),
                    pg_type: Some("uuid".to_string()),
                    domain: None,
                    default: None,
                    check: None,
                    generated_virtual: None,
                    nullable: false,
                },
                pgaaf_forma::ir::ColumnDef {
                    name: "valid_during".to_string(),
                    pg_type: Some("tstzrange".to_string()),
                    domain: None,
                    default: None,
                    check: None,
                    generated_virtual: None,
                    nullable: false,
                },
            ],
            sidecars: vec![],
        },
    );

    let ir = pgaaf_forma::FormaIR {
        package: pgaaf_forma::ir::PackageMeta {
            name: "temporal_fk_fixture".to_string(),
            schema: "desk".to_string(),
            forma_ir_version: "3.0".to_string(),
            rust_crate: "pgaaf-decision-ledgerdesk".to_string(),
        },
        domains: std::collections::BTreeMap::new(),
        entities,
        queries: std::collections::BTreeMap::new(),
        commands: std::collections::BTreeMap::new(),
        events: std::collections::BTreeMap::new(),
        policies: std::collections::BTreeMap::new(),
    };
    ir.validate().expect("synthetic temporal FK IR must validate");
    let sha = ir
        .ir_sha256(pgaaf_forma::COMPILER_VERSION)
        .expect("sha256");
    let units = pgaaf_forma::codegen_sql::generate_sql_units(&ir, &sha);
    let tables_sql = &units[1].content;

    let tx = admin.transaction().await.expect("begin tx");
    tx.batch_execute(tables_sql)
        .await
        .expect("PG 19 must execute Forma FOREIGN KEY ... PERIOD DDL");

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let resource = Uuid::now_v7();
    tx.execute(
        "SELECT set_config('app.tenant_id', $1, true), set_config('app.instance_id', $2, true)",
        &[&tenant.to_string(), &instance.to_string()],
    )
    .await
    .expect("set tenant/instance GUC");

    tx.execute(
        "INSERT INTO desk.temp_parent_window (tenant_id, app_instance_id, resource_id, valid_during) \
         VALUES ($1, $2, $3, '[2026-01-01 00:00:00+00, 2026-01-10 00:00:00+00)'::tstzrange)",
        &[&tenant, &instance, &resource],
    )
    .await
    .expect("parent temporal window insert");

    // Valid contained child range succeeds
    tx.execute(
        "INSERT INTO desk.temp_child_alloc (tenant_id, app_instance_id, resource_id, valid_during) \
         VALUES ($1, $2, $3, '[2026-01-02 00:00:00+00, 2026-01-05 00:00:00+00)'::tstzrange)",
        &[&tenant, &instance, &resource],
    )
    .await
    .expect("contained child temporal range must succeed");

    // Out-of-range child must be rejected by PG 19 FOREIGN KEY ... PERIOD with SQLSTATE 23503
    let err = tx
        .execute(
            "INSERT INTO desk.temp_child_alloc (tenant_id, app_instance_id, resource_id, valid_during) \
             VALUES ($1, $2, $3, '[2026-01-08 00:00:00+00, 2026-01-15 00:00:00+00)'::tstzrange)",
            &[&tenant, &instance, &resource],
        )
        .await
        .expect_err("out-of-range child temporal FK must fail");
    assert_eq!(
        err.code().map(|c| c.code()),
        Some("23503"),
        "expected SQLSTATE 23503 foreign_key_violation, got {err:?}"
    );

    tx.rollback().await.expect("rollback synthetic fixture");
}
