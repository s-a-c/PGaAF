#![forbid(unsafe_code)]

use pgaaf_conformance::{gateway_password, operator_password, primary_dsn, worker_password};
use pgaaf_core_axioms::{
    CommandReceiptV1, DomainValidationError, PgDomainValue, PgEnumLabel, PgTstzRange, Sha256Digest,
};
use pgaaf_decision_atelier::generated::{
    FORMA_IR_SHA256 as ATELIER_IR_SHA256, FORMA_SCHEMA_NAME as ATELIER_SCHEMA_NAME,
};
use pgaaf_decision_b3zl::generated::{
    FORMA_IR_SHA256 as B3ZL_IR_SHA256, FORMA_SCHEMA_NAME as B3ZL_SCHEMA_NAME,
};
use pgaaf_decision_ledgerdesk::generated::{FORMA_IR_SHA256, FORMA_SCHEMA_NAME};
use pgaaf_foundation::DiscoveryEnvelope;
use pgaaf_strata::{PgDomainWire, PgEnumWire, PgWire, SchemaHashError, verify_schema_hash};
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

fn load_kernel_sql() -> (String, String, String, String, String, String) {
    let dir = sql_dir();
    let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("read 01");
    let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("read 02");
    let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("read 03");
    let s4 = std::fs::read_to_string(dir.join("04_atelier_app.sql")).expect("read 04");
    let s5 = std::fs::read_to_string(dir.join("05_b3zl_app.sql")).expect("read 05");

    let mut hasher = Sha256::new();
    hasher.update(s1.as_bytes());
    hasher.update(s2.as_bytes());
    hasher.update(s3.as_bytes());
    hasher.update(s4.as_bytes());
    hasher.update(s5.as_bytes());
    let checksum = format!("{:x}", hasher.finalize());
    (s1, s2, s3, s4, s5, checksum)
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

    let (s1, s2, s3, s4, s5, checksum) = load_kernel_sql();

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
                "SELECT package_sha256 FROM runtime.schema_migrations WHERE schema_name = '_kernel_bundle'",
                &[],
            )
            .await
            .ok()
            .flatten()
            .and_then(|r| r.try_get::<_, PgWire<Sha256Digest>>(0).ok())
            .map(|w| w.0.to_hex());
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
        tmpl.batch_execute(&s4).await.expect("apply 04_atelier");
        tmpl.batch_execute(&s5).await.expect("apply 05_b3zl");
        let checksum_wire = PgWire(Sha256Digest::from_hex(&checksum).expect("bundle sha"));
        let desk_wire = PgWire(Sha256Digest::from_hex(FORMA_IR_SHA256).expect("desk sha"));
        let atelier_wire = PgWire(Sha256Digest::from_hex(ATELIER_IR_SHA256).expect("atelier sha"));
        let b3zl_wire = PgWire(Sha256Digest::from_hex(B3ZL_IR_SHA256).expect("b3zl sha"));
        tmpl.execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
             VALUES ($1, '_kernel_bundle', '3.0'), ($2, $3, '3.0'), ($4, $5, '3.0'), ($6, $7, '3.0')",
            &[
                &checksum_wire,
                &desk_wire,
                &FORMA_SCHEMA_NAME,
                &atelier_wire,
                &ATELIER_SCHEMA_NAME,
                &b3zl_wire,
                &B3ZL_SCHEMA_NAME,
            ],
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

    let _: PgWire<CommandReceiptV1> = gw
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

    // 6. Transactional subscription quota enforcement (0538 q8, 0516 q5)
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

    let first: PgWire<CommandReceiptV1> = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Ship PG19 Harness', 1::smallint)",
            &[&idem_key],
        )
        .await
        .expect("first create")
        .get(0);
    assert!(!first.0.replayed);
    assert_eq!(first.0.ledger_seq, 1);
    let work_item_id = first.0.public_id;
    assert_eq!(work_item_id.get_version_num(), 7, "external public_id must be UUIDv7");

    let replay: PgWire<CommandReceiptV1> = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Ship PG19 Harness', 1::smallint)",
            &[&idem_key],
        )
        .await
        .expect("idempotent replay")
        .get(0);
    assert!(replay.0.replayed);
    assert_eq!(replay.0.public_id, first.0.public_id);
    assert_eq!(replay.0.ledger_seq, first.0.ledger_seq);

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
    let assigned: PgWire<CommandReceiptV1> = gw
        .query_one(
            "SELECT desk.assign_work_item($1, $2, 'bob', 1::bigint)",
            &[&assign_idem, &work_item_id],
        )
        .await
        .expect("assign with expected_ledger_seq=1 must succeed")
        .get(0);
    assert_eq!(assigned.0.ledger_seq, 2);
    assert!(!assigned.0.replayed);

    // Same-day idempotent replay with original expected_ledger_seq=1 MUST short-circuit BEFORE P0009 check
    let assign_replay: PgWire<CommandReceiptV1> = gw
        .query_one(
            "SELECT desk.assign_work_item($1, $2, 'bob', 1::bigint)",
            &[&assign_idem, &work_item_id],
        )
        .await
        .expect("same-day assign_work_item replay must return stored receipt, not P0009")
        .get(0);
    assert!(assign_replay.0.replayed);
    assert_eq!(assign_replay.0.ledger_seq, 2);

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
    assert_eq!(envelope.schema_version, "3.3");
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

    // 3. pgaaf_direct_operator holds pg_read_all_stats, pg_stat_scan_tables, and amcheck/pg_stat_statements privileges (0331 q7)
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
            read_only_projection: false,
            temporal_key: Some(pgaaf_forma::TemporalKeyDef {
                key_columns: vec!["resource_id".to_string()],
                range_column: "valid_during".to_string(),
            }),
            temporal_foreign_keys: vec![],
            foreign_keys: vec![],
            unique_constraints: vec![],
            check_constraints: vec![],
            indexes: vec![],
            ledger: None,
            columns: vec![
                pgaaf_forma::ir::ColumnDef {
                    name: "resource_id".to_string(),
                    pg_type: Some("uuid".to_string()),
                    domain: None,
                    enum_ref: None,
                    default: None,
                    check: None,
                    generated_virtual: None,
                    nullable: false,
                },
                pgaaf_forma::ir::ColumnDef {
                    name: "valid_during".to_string(),
                    pg_type: Some("tstzrange".to_string()),
                    domain: None,
                    enum_ref: None,
                    default: None,
                    check: None,
                    generated_virtual: None,
                    nullable: false,
                },
            ],
            sidecars: vec![],
            extensions: vec![],
        },
    );
    entities.insert(
        "temp_child_alloc".to_string(),
        pgaaf_forma::ir::EntityDef {
            aggregate_head: false,
            read_only_projection: false,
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
            foreign_keys: vec![],
            unique_constraints: vec![],
            check_constraints: vec![],
            indexes: vec![],
            ledger: None,
            columns: vec![
                pgaaf_forma::ir::ColumnDef {
                    name: "resource_id".to_string(),
                    pg_type: Some("uuid".to_string()),
                    domain: None,
                    enum_ref: None,
                    default: None,
                    check: None,
                    generated_virtual: None,
                    nullable: false,
                },
                pgaaf_forma::ir::ColumnDef {
                    name: "valid_during".to_string(),
                    pg_type: Some("tstzrange".to_string()),
                    domain: None,
                    enum_ref: None,
                    default: None,
                    check: None,
                    generated_virtual: None,
                    nullable: false,
                },
            ],
            sidecars: vec![],
            extensions: vec![],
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
        enums: std::collections::BTreeMap::new(),
        entities,
        queries: std::collections::BTreeMap::new(),
        commands: std::collections::BTreeMap::new(),
        events: std::collections::BTreeMap::new(),
        policies: std::collections::BTreeMap::new(),
        views: std::collections::BTreeMap::new(),
        projection_writers: std::collections::BTreeMap::new(),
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

#[tokio::test]
async fn a1_no_stored_composite_table_columns_across_all_schemas() {
    let work_dsn = ensure_tier1_work_db().await;
    let mut admin = connect(&work_dsn).await;

    // Confirm all kernel + consumer app schemas are loaded in the Tier 1 work DB.
    let loaded_schemas: i64 = admin
        .query_one(
            "SELECT count(*) FROM pg_namespace WHERE nspname IN ('runtime', 'desk', 'atelier', 'b3zl')",
            &[],
        )
        .await
        .expect("check loaded schemas")
        .get(0);
    assert_eq!(
        loaded_schemas, 4,
        "expected runtime, desk, atelier, and b3zl schemas to be loaded in Tier 1 work DB"
    );

    const STORED_COMPOSITE_QUERY: &str = "
        WITH RECURSIVE unwrapped(col_schema, col_table, col_name, cur_oid, cur_typtype, depth) AS (
            SELECT n.nspname, c.relname, a.attname, t.oid, t.typtype, 0
            FROM pg_attribute a
            JOIN pg_class c ON c.oid = a.attrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
            JOIN pg_type t ON t.oid = a.atttypid
            WHERE c.relkind IN ('r', 'p')
              AND a.attnum > 0
              AND NOT a.attisdropped
              AND n.nspname NOT IN ('pg_catalog', 'information_schema')
              AND n.nspname NOT LIKE 'pg_toast%'
              AND ($1::bool OR n.nspname NOT LIKE 'pg_temp%')
            UNION ALL
            SELECT u.col_schema, u.col_table, u.col_name, next_t.oid, next_t.typtype, u.depth + 1
            FROM unwrapped u
            JOIN pg_type cur_t ON cur_t.oid = u.cur_oid
            JOIN pg_type next_t ON next_t.oid = CASE
                WHEN cur_t.typtype = 'd' THEN cur_t.typbasetype
                WHEN cur_t.typlen = -1 AND cur_t.typelem <> 0 AND cur_t.typcategory = 'A' THEN cur_t.typelem
                ELSE 0::oid
            END
            WHERE u.depth < 16
        )
        SELECT DISTINCT col_schema || '.' || col_table || '.' || col_name
        FROM unwrapped
        WHERE cur_typtype = 'c'
        ORDER BY 1
    ";

    let violations: Vec<String> = admin
        .query(STORED_COMPOSITE_QUERY, &[&false])
        .await
        .expect("query stored composite columns")
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .collect();
    assert!(
        violations.is_empty(),
        "0526 A1 violation: physical tables must not store composite, domain-over-composite, or composite-array columns: {violations:?}"
    );

    // Negative control: rolled-back pg_temp composite, domain-over-composite, and composite-array columns MUST be caught.
    let tx = admin.transaction().await.expect("begin negative control tx");
    tx.batch_execute(
        "CREATE TYPE pg_temp.nc_comp AS (a int);
         CREATE DOMAIN pg_temp.nc_dom AS pg_temp.nc_comp;
         CREATE TABLE pg_temp.nc_tbl (
             c1 pg_temp.nc_comp,
             c2 pg_temp.nc_dom,
             c3 pg_temp.nc_comp[]
         );",
    )
    .await
    .expect("create pg_temp negative control types");

    let caught: Vec<String> = tx
        .query(STORED_COMPOSITE_QUERY, &[&true])
        .await
        .expect("run negative control query")
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .collect();
    assert_eq!(
        caught.len(),
        3,
        "negative control must catch all 3 stored-composite column forms, got: {caught:?}"
    );
    tx.rollback().await.expect("rollback negative control");
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TempWireStatus {
    Open,
    Done,
}

impl PgEnumLabel for TempWireStatus {
    const TYPE_SCHEMA: &'static str = "pg_temp";
    const TYPE_NAME: &'static str = "w1_test_status";

    fn as_pg_label(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Done => "done",
        }
    }

    fn from_pg_label(raw: &str) -> Result<Self, DomainValidationError> {
        match raw {
            "open" => Ok(Self::Open),
            "done" => Ok(Self::Done),
            other => Err(DomainValidationError::UnknownEnumLabel {
                type_name: "pg_temp.w1_test_status",
                label: other.to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TempWireTitle(String);

impl PgDomainValue for TempWireTitle {
    const TYPE_SCHEMA: &'static str = "pg_temp";
    const TYPE_NAME: &'static str = "w1_test_title";
    type Base = String;

    fn as_base(&self) -> &Self::Base {
        &self.0
    }

    fn try_from_base(raw: Self::Base) -> Result<Self, DomainValidationError> {
        if raw.is_empty() {
            return Err(DomainValidationError::EmptyValue);
        }
        Ok(Self(raw))
    }
}

#[tokio::test]
async fn w1_strata_wire_binary_roundtrip_live_pg19() {
    let work_dsn = ensure_tier1_work_db().await;
    let mut admin = connect(&work_dsn).await;
    let tx = admin.transaction().await.expect("begin wire roundtrip tx");

    tx.batch_execute(
        "CREATE DOMAIN pg_temp.w1_test_sha256 AS bytea NOT NULL CHECK (pg_catalog.octet_length(VALUE) = 32);
         CREATE DOMAIN pg_temp.w1_test_range AS tstzrange NOT NULL CHECK (
             NOT pg_catalog.isempty(VALUE)
             AND NOT pg_catalog.lower_inf(VALUE)
             AND NOT pg_catalog.upper_inf(VALUE)
             AND pg_catalog.lower_inc(VALUE)
             AND NOT pg_catalog.upper_inc(VALUE)
         );
         CREATE TYPE pg_temp.w1_test_status AS ENUM ('open', 'done');
         CREATE DOMAIN pg_temp.w1_test_title AS text NOT NULL CHECK (pg_catalog.char_length(VALUE) BETWEEN 1 AND 50);
         CREATE TYPE pg_temp.w1_test_receipt_v1 AS (
             public_id uuid,
             ledger_seq bigint,
             replayed boolean,
             detail jsonb
         );
         CREATE DOMAIN pg_temp.w1_test_strict_receipt_v1 AS pg_temp.w1_test_receipt_v1 NOT NULL CHECK (
             pg_catalog.num_nulls((VALUE).public_id, (VALUE).ledger_seq, (VALUE).replayed, (VALUE).detail) = 0
         );",
    )
    .await
    .expect("create pg_temp wire test types");

    // 1. PgWire<Sha256Digest> over domain-over-bytea
    let digest = Sha256Digest::from_bytes([0xAB; 32]);
    let out_digest: PgWire<Sha256Digest> = tx
        .query_one(
            "SELECT $1::pg_temp.w1_test_sha256",
            &[&PgWire(digest)],
        )
        .await
        .expect("sha256 binary roundtrip")
        .get(0);
    assert_eq!(out_digest.0, digest);

    // 2. PgWire<PgTstzRange> over canonical [) domain-over-tstzrange
    let range = PgTstzRange::parse_rfc3339_bounds(
        "2026-07-01T12:00:00.250000Z",
        "2026-07-01T13:30:00.750000Z",
    )
    .expect("valid range");
    let out_range: PgWire<PgTstzRange> = tx
        .query_one("SELECT $1::pg_temp.w1_test_range", &[&PgWire(range)])
        .await
        .expect("tstzrange binary roundtrip")
        .get(0);
    assert_eq!(out_range.0, range);

    // 3. PgEnumWire over pg_temp enum
    let out_status: PgEnumWire<TempWireStatus> = tx
        .query_one(
            "SELECT $1::pg_temp.w1_test_status",
            &[&PgEnumWire(TempWireStatus::Done)],
        )
        .await
        .expect("enum binary roundtrip")
        .get(0);
    assert_eq!(out_status.0, TempWireStatus::Done);

    // 4. PgDomainWire over pg_temp text domain
    let title = TempWireTitle("PG 19 Wire".to_string());
    let out_title: PgDomainWire<TempWireTitle> = tx
        .query_one(
            "SELECT $1::pg_temp.w1_test_title",
            &[&PgDomainWire(title.clone())],
        )
        .await
        .expect("domain binary roundtrip")
        .get(0);
    assert_eq!(out_title.0, title);

    // 5. PgWire<CommandReceiptV1> over both bare composite and strict domain-over-composite
    let receipt = CommandReceiptV1 {
        public_id: Uuid::now_v7(),
        ledger_seq: 42,
        replayed: false,
        detail: serde_json::json!({"entity": "work_item", "receipt_digest": "deadbeef"}),
    };
    let out_comp: PgWire<CommandReceiptV1> = tx
        .query_one(
            "SELECT $1::pg_temp.w1_test_receipt_v1",
            &[&PgWire(receipt.clone())],
        )
        .await
        .expect("composite binary roundtrip")
        .get(0);
    assert_eq!(out_comp.0, receipt);

    let out_strict: PgWire<CommandReceiptV1> = tx
        .query_one(
            "SELECT $1::pg_temp.w1_test_strict_receipt_v1",
            &[&PgWire(receipt.clone())],
        )
        .await
        .expect("strict domain-over-composite binary roundtrip")
        .get(0);
    assert_eq!(out_strict.0, receipt);

    // 6. Partial-null composite must be rejected by PG 19 domain check (SQLSTATE 23514)
    tx.batch_execute("SAVEPOINT sp_partial_null;")
        .await
        .expect("savepoint");
    let partial_err = tx
        .query_one(
            "SELECT ROW($1::uuid, NULL::bigint, false, '{}'::jsonb)::pg_temp.w1_test_strict_receipt_v1",
            &[&receipt.public_id],
        )
        .await
        .expect_err("partial-null strict composite must fail");
    assert_eq!(
        partial_err.code().map(|c| c.code()),
        Some("23514"),
        "expected SQLSTATE 23514 check_violation, got {partial_err:?}"
    );
    tx.batch_execute("ROLLBACK TO SAVEPOINT sp_partial_null;")
        .await
        .expect("rollback savepoint");

    // 7. Bare composite row with NULL field must fail client-side decode cleanly
    let row = tx
        .query_one(
            "SELECT ROW($1::uuid, NULL::bigint, false, '{}'::jsonb)::pg_temp.w1_test_receipt_v1",
            &[&receipt.public_id],
        )
        .await
        .expect("bare composite with null");
    assert!(
        row.try_get::<_, PgWire<CommandReceiptV1>>(0).is_err(),
        "PgWire<CommandReceiptV1> must reject NULL field during decode"
    );

    tx.rollback().await.expect("rollback wire roundtrip tx");
}

#[tokio::test]
async fn w2_kernel_facets_epoch_force_rls_and_two_tx_55p04_migration() {
    let work_dsn = ensure_tier1_work_db().await;
    let admin = connect(&work_dsn).await;

    // 1. Both runtime.schema_type_epoch and runtime.contract_type_facets have ENABLE + FORCE RLS.
    let rls_ok_count: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM pg_class c
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname = 'runtime'
               AND c.relname IN ('schema_type_epoch', 'contract_type_facets')
               AND c.relrowsecurity
               AND c.relforcerowsecurity",
            &[],
        )
        .await
        .expect("check FORCE RLS on Wave 2 kernel tables")
        .get(0);
    assert_eq!(
        rls_ok_count, 2,
        "runtime.schema_type_epoch and runtime.contract_type_facets must both enforce FORCE RLS"
    );

    // 2. contract_type_facets rows exist for desk, atelier, and b3zl with canonical constraint_def_sha256.
    let facet_mismatches: i64 = admin
        .query_one(
            "SELECT count(*)
             FROM runtime.contract_type_facets f
             JOIN pg_namespace n ON n.nspname = f.type_schema
             JOIN pg_type t ON t.typnamespace = n.oid AND t.typname = f.type_name
             WHERE f.constraint_def_sha256 <> pg_catalog.sha256(
                 pg_catalog.convert_to(
                     COALESCE(
                         (SELECT pg_catalog.string_agg(
                             pg_catalog.pg_get_constraintdef(c.oid), E'\\n'
                             ORDER BY pg_catalog.pg_get_constraintdef(c.oid)
                         )
                          FROM pg_catalog.pg_constraint c
                          WHERE c.contypid = t.oid AND c.contype IN ('c', 'n')),
                         ''
                     ),
                     'UTF8'
                 )
             )",
            &[],
        )
        .await
        .expect("verify contract_type_facets constraint_def_sha256 parity")
        .get(0);
    assert_eq!(facet_mismatches, 0, "all contract_type_facets digests must match pg_constraint");

    let facet_count: i64 = admin
        .query_one(
            "SELECT count(*) FROM runtime.contract_type_facets WHERE type_schema IN ('desk', 'atelier', 'b3zl')",
            &[],
        )
        .await
        .expect("count seeded facets")
        .get(0);
    assert!(
        facet_count >= 5,
        "expected seeded contract_type_facets rows across desk/atelier/b3zl, got {facet_count}"
    );

    // 3. Build dba-ops and run two-tx migrate apply (v1 -> v2 adding enum label used in Tx 2 -> zero 55P04)
    //    on an ephemeral DB cloned from TEMPLATE_DB.
    let build_status = std::process::Command::new("cargo")
        .args(["build", "-p", "pgaaf-bin-dba-ops"])
        .current_dir(workspace_root())
        .status()
        .expect("build pgaaf-bin-dba-ops");
    assert!(build_status.success(), "cargo build -p pgaaf-bin-dba-ops must succeed");
    let dba_ops_bin = workspace_root().join("target/debug/pgaaf-bin-dba-ops");

    let suffix = &Uuid::now_v7().simple().to_string()[..10];
    let eph_db = format!("pgaaf_w2_{suffix}");
    let root_admin = connect(&primary_dsn()).await;
    root_admin
        .batch_execute(&format!("CREATE DATABASE {eph_db} TEMPLATE {TEMPLATE_DB};"))
        .await
        .expect("clone ephemeral w2 db from template");
    let eph_dsn = dsn_for_db(&primary_dsn(), &eph_db);

    let tmp_root = workspace_root().join("target").join(format!("w2_55p04_{suffix}"));
    let run_res: Result<(), String> = async {
        let v1_manifest = r#"
[package]
name = "w2_enum_test"
schema = "w2_enum_test"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/w2_enum_test"

[enums.state]
labels = ["open"]
"#;
        let v1_model = r#"
[queries.check_state]
summary = "Return initial enum label."
params = []
returns = [{ name = "val", enum = "w2_enum_test.state" }]
sql_body = "SELECT 'open'::w2_enum_test.state"
"#;
        let v2_manifest = r#"
[package]
name = "w2_enum_test"
schema = "w2_enum_test"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/w2_enum_test"

[enums.state]
labels = ["open", "closed"]
"#;
        let v2_model = r#"
[queries.check_state]
summary = "Return newly added enum label in Tx 2 without 55P04."
params = []
returns = [{ name = "val", enum = "w2_enum_test.state" }]
sql_body = "SELECT 'closed'::w2_enum_test.state"
"#;

        let ir1 = pgaaf_forma::FormaIR::load_from_toml_strings(v1_manifest, &[("m.toml", v1_model)])
            .map_err(|e| format!("ir1: {e}"))?;
        let pkg1 = pgaaf_forma::FormaPackage::compile_ir(&ir1).map_err(|e| format!("pkg1: {e}"))?;
        let dir1 = pkg1
            .write_outputs(&tmp_root.join("dist1"), &tmp_root.join("r1.rs"), None)
            .map_err(|e| format!("write pkg1: {e}"))?;

        let ir2 = pgaaf_forma::FormaIR::load_from_toml_strings(v2_manifest, &[("m.toml", v2_model)])
            .map_err(|e| format!("ir2: {e}"))?;
        let pkg2 = pgaaf_forma::FormaPackage::compile_ir(&ir2).map_err(|e| format!("pkg2: {e}"))?;
        let dir2 = pkg2
            .write_outputs(&tmp_root.join("dist2"), &tmp_root.join("r2.rs"), None)
            .map_err(|e| format!("write pkg2: {e}"))?;

        let out1 = std::process::Command::new(&dba_ops_bin)
            .args(["migrate", "apply", "--dsn", &eph_dsn, "--package"])
            .arg(&dir1)
            .output()
            .map_err(|e| format!("run dba-ops v1: {e}"))?;
        if !out1.status.success() {
            return Err(format!(
                "dba-ops v1 failed: {}",
                String::from_utf8_lossy(&out1.stderr)
            ));
        }

        // Apply v2 adding 'closed' in Tx 1 and immediately using 'closed'::w2_enum_test.state in Tx 2.
        let out2 = std::process::Command::new(&dba_ops_bin)
            .args(["migrate", "apply", "--dsn", &eph_dsn, "--package"])
            .arg(&dir2)
            .output()
            .map_err(|e| format!("run dba-ops v2: {e}"))?;
        if !out2.status.success() {
            return Err(format!(
                "dba-ops v2 failed (possible 55P04): {}",
                String::from_utf8_lossy(&out2.stderr)
            ));
        }

        let eph = connect(&eph_dsn).await;
        let state_val: String = eph
            .query_one("SELECT val::text FROM w2_enum_test.check_state()", &[])
            .await
            .map_err(|e| format!("query check_state: {e}"))?
            .get(0);
        if state_val != "closed" {
            return Err(format!("expected 'closed', got '{state_val}'"));
        }

        let epoch_before_sync: i64 = eph
            .query_one("SELECT epoch FROM runtime.schema_type_epoch WHERE id = 1", &[])
            .await
            .map_err(|e| format!("query epoch: {e}"))?
            .get(0);
        if epoch_before_sync < 3 {
            return Err(format!(
                "expected epoch >= 3 after two migrate applies, got {epoch_before_sync}"
            ));
        }

        // Verify zero lingering advisory locks in this DB.
        let lingering_locks: i64 = eph
            .query_one(
                "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
                &[],
            )
            .await
            .map_err(|e| format!("query pg_locks: {e}"))?
            .get(0);
        if lingering_locks != 0 {
            return Err(format!(
                "expected 0 lingering advisory locks, found {lingering_locks}"
            ));
        }

        // Verify idempotent dba-ops epoch-sync increments epoch.
        let out_sync = std::process::Command::new(&dba_ops_bin)
            .args(["epoch-sync", "--dsn", &eph_dsn])
            .output()
            .map_err(|e| format!("run dba-ops epoch-sync: {e}"))?;
        if !out_sync.status.success() {
            return Err(format!(
                "dba-ops epoch-sync failed: {}",
                String::from_utf8_lossy(&out_sync.stderr)
            ));
        }
        let epoch_after_sync: i64 = eph
            .query_one("SELECT epoch FROM runtime.schema_type_epoch WHERE id = 1", &[])
            .await
            .map_err(|e| format!("query epoch after sync: {e}"))?
            .get(0);
        if epoch_after_sync != epoch_before_sync + 1 {
            return Err(format!(
                "expected epoch {} after epoch-sync, got {epoch_after_sync}",
                epoch_before_sync + 1
            ));
        }

        Ok(())
    }
    .await;

    let _ = std::fs::remove_dir_all(&tmp_root);
    let _ = root_admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{eph_db}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = root_admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {eph_db};"))
        .await;

    run_res.expect("Wave 2 two-tx 55P04 + lock-cleanup + epoch-sync test must pass");
}

#[tokio::test]
async fn w3_no_null_jsonb_object_6_cases_depth9_p99_bench_and_bpchar_upgrade() {
    let _ = ensure_tier1_work_db().await;
    let admin = connect(&dsn_for_db(&primary_dsn(), WORK_DB)).await;

    // 1. 6-case runtime.no_null_jsonb_object domain enforcement + depth 8 vs depth 9 + >64 KiB.
    admin
        .batch_execute(
            "CREATE TEMP TABLE w3_jsonb_bench (
                id integer GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
                payload runtime.no_null_jsonb_object NOT NULL
            );",
        )
        .await
        .expect("create pg_temp.w3_jsonb_bench");

    // Case 1: valid flat object passes
    admin
        .execute(
            "INSERT INTO w3_jsonb_bench (payload) VALUES ($1::jsonb)",
            &[&serde_json::json!({"a": 1, "b": "ok", "tags": ["x", "y"]})],
        )
        .await
        .expect("valid flat object must pass");

    // Case 2: non-object root rejected (23514)
    for bad in [
        serde_json::json!([1, 2, 3]),
        serde_json::json!("scalar"),
        serde_json::json!(42),
    ] {
        let err = admin
            .execute(
                "INSERT INTO w3_jsonb_bench (payload) VALUES ($1::jsonb)",
                &[&bad],
            )
            .await
            .expect_err("non-object root must be rejected");
        assert_eq!(
            err.code().map(|c| c.code()),
            Some("23514"),
            "non-object root must raise 23514"
        );
    }

    // Case 3: top-level null rejected (23514)
    let err = admin
        .execute(
            "INSERT INTO w3_jsonb_bench (payload) VALUES ($1::jsonb)",
            &[&serde_json::json!({"a": null})],
        )
        .await
        .expect_err("top-level null must be rejected");
    assert_eq!(err.code().map(|c| c.code()), Some("23514"));

    // Case 4: deeply nested null inside object rejected (23514)
    let err = admin
        .execute(
            "INSERT INTO w3_jsonb_bench (payload) VALUES ($1::jsonb)",
            &[&serde_json::json!({"a": {"b": {"c": null}}})],
        )
        .await
        .expect_err("nested object null must be rejected");
    assert_eq!(err.code().map(|c| c.code()), Some("23514"));

    // Case 5: null inside nested array rejected (23514)
    let err = admin
        .execute(
            "INSERT INTO w3_jsonb_bench (payload) VALUES ($1::jsonb)",
            &[&serde_json::json!({"items": [1, null, 3]})],
        )
        .await
        .expect_err("nested array null must be rejected");
    assert_eq!(err.code().map(|c| c.code()), Some("23514"));

    // Case 6: > 64 KiB payload rejected (23514)
    let oversized = serde_json::json!({ "blob": "a".repeat(66_000) });
    let err = admin
        .execute(
            "INSERT INTO w3_jsonb_bench (payload) VALUES ($1::jsonb)",
            &[&oversized],
        )
        .await
        .expect_err(">64 KiB JSONB payload must be rejected");
    assert_eq!(err.code().map(|c| c.code()), Some("23514"));

    // Depth-8 (0-indexed: root=0, 8 nested levels) passes
    let depth8 = serde_json::json!({
        "k1": {"k2": {"k3": {"k4": {"k5": {"k6": {"k7": {"k8": 1}}}}}}}
    });
    admin
        .execute(
            "INSERT INTO w3_jsonb_bench (payload) VALUES ($1::jsonb)",
            &[&depth8],
        )
        .await
        .expect("0-indexed depth-8 JSONB object must pass");

    // Depth-9 rejected (23514)
    let depth9 = serde_json::json!({
        "k1": {"k2": {"k3": {"k4": {"k5": {"k6": {"k7": {"k8": {"k9": 1}}}}}}}}
    });
    let err = admin
        .execute(
            "INSERT INTO w3_jsonb_bench (payload) VALUES ($1::jsonb)",
            &[&depth9],
        )
        .await
        .expect_err("0-indexed depth-9 JSONB object must be rejected");
    assert_eq!(err.code().map(|c| c.code()), Some("23514"));

    // 2. Microbenchmark: 10 warmup + 200 timed inserts in one transaction on pg_temp
    //    measured inside PG 19 via clock_timestamp() for both depth-8 and wide ~59 KiB payloads
    //    (< 2.0 ms p99 budget per 0526 §11.1).
    admin
        .batch_execute(
            r#"
            CREATE OR REPLACE FUNCTION pg_temp.w3_bench_no_null_jsonb()
            RETURNS TABLE (label text, payload_bytes integer, p99_ms double precision)
            LANGUAGE plpgsql
            AS $$
            DECLARE
                v_deep jsonb := '{"k1":{"k2":{"k3":{"k4":{"k5":{"k6":{"k7":{"k8":1}}}}}}}}'::jsonb;
                v_wide jsonb;
                v_t0 timestamptz;
                v_t1 timestamptz;
                v_deep_ms double precision[] := '{}';
                v_wide_ms double precision[] := '{}';
                v_i integer;
            BEGIN
                SELECT pg_catalog.jsonb_object_agg('k' || pg_catalog.lpad(g::text, 4, '0'), pg_catalog.repeat('v', 8))
                  INTO v_wide
                  FROM pg_catalog.generate_series(1, 2800) g;

                FOR v_i IN 1..10 LOOP
                    INSERT INTO w3_jsonb_bench (payload) VALUES (v_deep);
                    INSERT INTO w3_jsonb_bench (payload) VALUES (v_wide);
                END LOOP;

                FOR v_i IN 1..200 LOOP
                    v_t0 := pg_catalog.clock_timestamp();
                    INSERT INTO w3_jsonb_bench (payload) VALUES (v_deep);
                    v_t1 := pg_catalog.clock_timestamp();
                    v_deep_ms := pg_catalog.array_append(v_deep_ms, EXTRACT(EPOCH FROM (v_t1 - v_t0)) * 1000.0);

                    v_t0 := pg_catalog.clock_timestamp();
                    INSERT INTO w3_jsonb_bench (payload) VALUES (v_wide);
                    v_t1 := pg_catalog.clock_timestamp();
                    v_wide_ms := pg_catalog.array_append(v_wide_ms, EXTRACT(EPOCH FROM (v_t1 - v_t0)) * 1000.0);
                END LOOP;

                RETURN QUERY
                SELECT
                    'depth8'::text,
                    pg_catalog.octet_length(v_deep::text),
                    (SELECT pg_catalog.percentile_cont(0.99) WITHIN GROUP (ORDER BY x) FROM pg_catalog.unnest(v_deep_ms) AS x);

                RETURN QUERY
                SELECT
                    'wide_60k'::text,
                    pg_catalog.octet_length(v_wide::text),
                    (SELECT pg_catalog.percentile_cont(0.99) WITHIN GROUP (ORDER BY x) FROM pg_catalog.unnest(v_wide_ms) AS x);
            END;
            $$;
            "#,
        )
        .await
        .expect("create pg_temp.w3_bench_no_null_jsonb");

    let mut last_violation: Option<String> = None;
    for attempt in 1..=2 {
        let bench_rows = admin
            .query("SELECT label, payload_bytes, p99_ms FROM pg_temp.w3_bench_no_null_jsonb()", &[])
            .await
            .expect("run pg_temp.w3_bench_no_null_jsonb");
        assert_eq!(bench_rows.len(), 2, "expected 2 benchmark rows");
        last_violation = None;
        for row in bench_rows {
            let label: String = row.get(0);
            let payload_bytes: i32 = row.get(1);
            let p99_ms: f64 = row.get(2);
            if label == "wide_60k" {
                assert!(
                    payload_bytes > 50_000 && payload_bytes <= 65_536,
                    "wide_60k payload should be ~50-64 KiB, got {payload_bytes} B"
                );
            }
            if p99_ms >= 2.0 {
                last_violation = Some(format!(
                    "no_null_jsonb_object {label} ({payload_bytes} B) p99 latency {p99_ms:.3} ms exceeded 2.0 ms budget (attempt {attempt})"
                ));
            }
        }
        if last_violation.is_none() {
            break;
        }
    }
    if let Some(msg) = last_violation {
        panic!("{msg}");
    }

    // 3. Idempotent bpchar -> runtime.sha256_bytes upgrade path verification on ephemeral DB.
    let root_admin = connect(&primary_dsn()).await;
    let eph_db = format!(
        "pgaaf_w3_bpchar_{}",
        Uuid::now_v7().simple().to_string()[..12].to_ascii_lowercase()
    );
    root_admin
        .batch_execute(&format!("CREATE DATABASE {eph_db};"))
        .await
        .expect("create ephemeral bpchar db");

    let eph_dsn = dsn_for_db(&primary_dsn(), &eph_db);
    let run_res: Result<(), String> = async {
        let eph = connect(&eph_dsn).await;
        eph.batch_execute(
            "CREATE SCHEMA runtime;
             CREATE DOMAIN runtime.sha256_bytes AS bytea NOT NULL CHECK (pg_catalog.octet_length(VALUE) = 32);
             CREATE TABLE runtime.schema_migrations (
                 migration_seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
                 package_sha256 char(64) NOT NULL UNIQUE CHECK (package_sha256 ~ '^[0-9a-f]{64}$'),
                 schema_name text NOT NULL,
                 forma_ir_ver text NOT NULL
             );
             INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver)
             VALUES ('0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 'desk', '3.2');",
        )
        .await
        .map_err(|e| format!("setup legacy bpchar table failed: {e}"))?;

        let upgrade_do = r#"
DO $$
DECLARE
    v_conname text;
BEGIN
    IF EXISTS (
        SELECT 1
        FROM pg_catalog.pg_attribute a
        JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
        JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'runtime'
          AND c.relname = 'schema_migrations'
          AND a.attname = 'package_sha256'
          AND a.atttypid = 'pg_catalog.bpchar'::regtype
    ) THEN
        FOR v_conname IN
            SELECT con.conname
            FROM pg_catalog.pg_constraint con
            JOIN pg_catalog.pg_class c ON c.oid = con.conrelid
            JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = 'runtime'
              AND c.relname = 'schema_migrations'
              AND con.contype = 'c'
              AND pg_catalog.pg_get_constraintdef(con.oid) LIKE '%package_sha256%'
        LOOP
            EXECUTE pg_catalog.format(
                'ALTER TABLE runtime.schema_migrations DROP CONSTRAINT %I',
                v_conname
            );
        END LOOP;
        ALTER TABLE runtime.schema_migrations
            ALTER COLUMN package_sha256 TYPE runtime.sha256_bytes
            USING pg_catalog.decode(pg_catalog.btrim(package_sha256), 'hex');
    END IF;
END;
$$;
"#;

        // First run upgrades char(64) -> runtime.sha256_bytes; second run must be a no-op.
        eph.batch_execute(upgrade_do)
            .await
            .map_err(|e| format!("first bpchar upgrade run failed: {e}"))?;
        eph.batch_execute(upgrade_do)
            .await
            .map_err(|e| format!("second (idempotent) bpchar upgrade run failed: {e}"))?;

        let typname: String = eph
            .query_one(
                "SELECT pg_catalog.format_type(a.atttypid, a.atttypmod)
                 FROM pg_catalog.pg_attribute a
                 JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
                 JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                 WHERE n.nspname = 'runtime' AND c.relname = 'schema_migrations' AND a.attname = 'package_sha256'",
                &[],
            )
            .await
            .map_err(|e| format!("inspect upgraded column type: {e}"))?
            .get(0);
        if typname != "runtime.sha256_bytes" {
            return Err(format!(
                "expected upgraded type runtime.sha256_bytes, got {typname}"
            ));
        }

        let wire: PgWire<Sha256Digest> = eph
            .query_one(
                "SELECT package_sha256 FROM runtime.schema_migrations WHERE schema_name = 'desk'",
                &[],
            )
            .await
            .map_err(|e| format!("decode upgraded sha256_bytes: {e}"))?
            .get(0);
        if wire.0.to_hex() != "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" {
            return Err(format!("upgraded digest mismatch: {}", wire.0.to_hex()));
        }

        Ok(())
    }
    .await;

    let _ = root_admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{eph_db}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = root_admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {eph_db};"))
        .await;

    run_res.expect("bpchar -> runtime.sha256_bytes upgrade test must pass");
}

#[tokio::test]
async fn w5_strict_command_receipt_v1_partial_null_concurrent_p0010_and_replay() {
    let _ = ensure_tier1_work_db().await;
    let gw_dsn = dsn_for_role(&primary_dsn(), "pgaaf_gateway_role", &gateway_password(), WORK_DB);
    let gw = connect(&gw_dsn).await;

    // 1. Domain num_nulls(...) = 0 rejects partial-NULL composite instances with SQLSTATE 23514.
    let err_null_public_id = gw
        .query_one(
            "SELECT ROW(NULL::uuid, 1::bigint, false, '{}'::runtime.no_null_jsonb_object)::runtime.strict_command_receipt_v1",
            &[],
        )
        .await
        .expect_err("NULL public_id in strict_command_receipt_v1 must fail with 23514");
    assert_eq!(err_null_public_id.code().map(|c| c.code()), Some("23514"));

    let err_null_detail = gw
        .query_one(
            "SELECT ROW(gen_random_uuid(), 1::bigint, false, NULL::runtime.no_null_jsonb_object)::runtime.strict_command_receipt_v1",
            &[],
        )
        .await
        .expect_err("NULL detail in strict_command_receipt_v1 must fail with 23502");
    assert_eq!(err_null_detail.code().map(|c| c.code()), Some("23502"));

    // 1b. runtime.bounded_tstzrange rejects explicit infinite timestamps and >9999 upper bounds.
    for (label, sql) in [
        (
            "upper_infinity",
            "SELECT tstzrange('2026-01-01T00:00:00Z'::timestamptz, 'infinity'::timestamptz, '[)')::runtime.bounded_tstzrange",
        ),
        (
            "lower_neg_infinity",
            "SELECT tstzrange('-infinity'::timestamptz, '2026-01-01T00:00:00Z'::timestamptz, '[)')::runtime.bounded_tstzrange",
        ),
        (
            "upper_year_20000",
            "SELECT tstzrange('2026-01-01T00:00:00Z'::timestamptz, '20000-01-01T00:00:00Z'::timestamptz, '[)')::runtime.bounded_tstzrange",
        ),
    ] {
        let err = gw
            .query_one(sql, &[])
            .await
            .expect_err(&format!("expected 23514 for {label}"));
        assert_eq!(
            err.code().map(|c| c.code()),
            Some("23514"),
            "expected SQLSTATE 23514 for {label}"
        );
    }

    // 2. Typed binary decode + replay + P0010 conflict check on desk.create_work_item.
    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let idem_key = format!("w5-receipt-{}", Uuid::now_v7());

    gw.batch_execute("BEGIN;").await.expect("begin");
    set_pooled_ctx(&gw, tenant, instance, principal).await;

    let r1: PgWire<CommandReceiptV1> = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Wave 5 Typed Receipt', 2::smallint)",
            &[&idem_key],
        )
        .await
        .expect("first create_work_item")
        .get(0);
    assert!(!r1.0.replayed);
    assert_eq!(r1.0.ledger_seq, 1);
    assert_eq!(r1.0.public_id.get_version_num(), 7);

    let r2: PgWire<CommandReceiptV1> = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Wave 5 Typed Receipt', 2::smallint)",
            &[&idem_key],
        )
        .await
        .expect("replay create_work_item")
        .get(0);
    assert!(r2.0.replayed);
    assert_eq!(r2.0.public_id, r1.0.public_id);
    assert_eq!(r2.0.ledger_seq, r1.0.ledger_seq);
    assert_eq!(r2.0.detail, r1.0.detail);

    gw.batch_execute("SAVEPOINT sp_w5_p0010;")
        .await
        .expect("savepoint");
    let err_p0010 = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Different Wave 5 Title', 2::smallint)",
            &[&idem_key],
        )
        .await
        .expect_err("payload mismatch must raise P0010");
    assert_eq!(err_p0010.code().map(|c| c.code()), Some("P0010"));
    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_w5_p0010; ROLLBACK;")
        .await
        .expect("rollback");
}

#[tokio::test]
async fn w5_tx2_orphan_pg_enum_hidden_and_v_contract_realization_parity() {
    let _ = ensure_tier1_work_db().await;
    let root_admin = connect(&primary_dsn()).await;
    let eph_db = format!(
        "pgaaf_w5_enum_parity_{}",
        Uuid::now_v7().simple().to_string().get(..12).unwrap_or("test")
    );

    let _ = root_admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {eph_db};"))
        .await;
    root_admin
        .batch_execute(&format!("CREATE DATABASE {eph_db} TEMPLATE {TEMPLATE_DB};"))
        .await
        .expect("clone TEMPLATE_DB for w5 enum parity test");

    let run_res: Result<(), String> = async {
        let eph_admin = connect(&dsn_for_db(&primary_dsn(), &eph_db)).await;
        let eph_gw = connect(&dsn_for_role(
            &primary_dsn(),
            "pgaaf_gateway_role",
            &gateway_password(),
            &eph_db,
        ))
        .await;

        // 1. Clean baseline: all rows in v_contract_realization have constraint_hash_matches = true.
        let clean_match: bool = eph_admin
            .query_one(
                "SELECT pg_catalog.bool_and(constraint_hash_matches) FROM runtime.v_contract_realization",
                &[],
            )
            .await
            .map_err(|e| format!("baseline constraint_hash_matches query: {e}"))?
            .get(0);
        if !clean_match {
            return Err("expected baseline v_contract_realization.constraint_hash_matches = true".into());
        }

        // 2. Simulate Tx2 orphan enum label (ADD VALUE committed, contract_type_facets NOT updated).
        eph_admin
            .batch_execute("ALTER TYPE desk.work_item_status ADD VALUE 'orphan_tx2_rollback';")
            .await
            .map_err(|e| format!("alter type add orphan enum value: {e}"))?;

        let tenant = Uuid::now_v7();
        let instance = Uuid::now_v7();
        let principal = Uuid::now_v7();
        eph_gw.batch_execute("BEGIN;").await.map_err(|e| e.to_string())?;
        set_pooled_ctx(&eph_gw, tenant, instance, principal).await;
        let disc: serde_json::Value = eph_gw
            .query_one("SELECT runtime.discover_surface('all', 3, 'all')", &[])
            .await
            .map_err(|e| format!("discover_surface after orphan enum: {e}"))?
            .get(0);
        eph_gw.batch_execute("ROLLBACK;").await.map_err(|e| e.to_string())?;

        let enum_vals = disc["types"]["desk.work_item_status"]["enum"]
            .as_array()
            .ok_or_else(|| format!("missing types['desk.work_item_status'].enum in {disc}"))?;
        if enum_vals
            .iter()
            .any(|v| v.as_str() == Some("orphan_tx2_rollback"))
        {
            return Err(format!(
                "orphan_tx2_rollback leaked into discover_surface: {enum_vals:?}"
            ));
        }

        // 3. v_contract_realization.constraint_hash_matches must flip to false for desk.list_work_items.
        let after_orphan_match: bool = eph_admin
            .query_one(
                "SELECT constraint_hash_matches FROM runtime.v_contract_realization WHERE contract_id = 'desk.list_work_items'",
                &[],
            )
            .await
            .map_err(|e| format!("check list_work_items constraint_hash_matches: {e}"))?
            .get(0);
        if after_orphan_match {
            return Err("expected constraint_hash_matches = false after orphan enum label".into());
        }

        // 4. Tampering a domain constraint_def_sha256 must also flip constraint_hash_matches to false.
        eph_admin
            .execute(
                "UPDATE runtime.contract_type_facets
                 SET constraint_def_sha256 = pg_catalog.sha256('tampered'::bytea)
                 WHERE type_schema = 'desk' AND type_name = 'work_priority'",
                &[],
            )
            .await
            .map_err(|e| format!("tamper work_priority hash: {e}"))?;

        let after_tamper_match: bool = eph_admin
            .query_one(
                "SELECT constraint_hash_matches FROM runtime.v_contract_realization WHERE contract_id = 'desk.create_work_item'",
                &[],
            )
            .await
            .map_err(|e| format!("check create_work_item constraint_hash_matches: {e}"))?
            .get(0);
        if after_tamper_match {
            return Err("expected constraint_hash_matches = false after tampering work_priority hash".into());
        }

        Ok(())
    }
    .await;

    let _ = root_admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{eph_db}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = root_admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {eph_db};"))
        .await;

    run_res.expect("w5_tx2_orphan_pg_enum_hidden_and_v_contract_realization_parity must pass");
}
