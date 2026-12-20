#![forbid(unsafe_code)]

use futures_util::future::poll_fn;
use pgaaf_conformance::{
    gateway_password, operator_password, primary_dsn, standby_dsn, worker_password,
};
use pgaaf_core_axioms::{CausalToken, CommandReceiptV1, PgLsn, ReadRoute};
use pgaaf_strata::{
    CausalReadRouter, PgWire, PolicyEpochCoordinator, RetrySafety, SchemaTypeEpochHandle,
    TypeCacheCallError, current_commit_token, execute_with_type_cache_retry, format_wait_for_lsn,
};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_postgres::{AsyncMessage, Client, NoTls, SimpleQueryMessage};
use uuid::Uuid;

fn sql_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("sql")
        .join("kernel")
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
        .expect("set pooled ctx");
}

async fn create_ephemeral_db() -> String {
    let db_name = format!("pgaaf_t2_{}", Uuid::now_v7().simple());
    let admin = connect(&primary_dsn()).await;
    admin
        .batch_execute(&format!("CREATE DATABASE {db_name};"))
        .await
        .expect("create ephemeral db");

    let dir = sql_dir();
    let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("01");
    let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("02");
    let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("03");

    let db_client = connect(&dsn_for_db(&primary_dsn(), &db_name)).await;
    db_client
        .execute(
            "SELECT set_config('pgaaf.gateway_password', $1, false), set_config('pgaaf.worker_password', $2, false), set_config('pgaaf.operator_password', $3, false)",
            &[&gateway_password(), &worker_password(), &operator_password()],
        )
        .await
        .expect("configure role password settings");
    db_client.batch_execute(&s1).await.expect("apply 01");
    db_client.batch_execute(&s2).await.expect("apply 02");
    db_client.batch_execute(&s3).await.expect("apply 03");
    db_name
}

async fn drop_ephemeral_db(db_name: &str) {
    let admin = connect(&primary_dsn()).await;
    let _ = admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{db_name}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {db_name};"))
        .await;
}

#[tokio::test]
async fn a4_outbox_seq_strict_fifo_relaxed_lease_fencing_dlq_and_operator_skip() {
    let db = create_ephemeral_db().await;
    let admin = connect(&dsn_for_db(&primary_dsn(), &db)).await;

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();

    // Seed 2 strict_fifo rows + 1 relaxed row for agg:A, and 1 strict_fifo row for agg:B
    let seq_a1: i64 = admin
        .query_one(
            "INSERT INTO runtime.outbox (tenant_id, app_instance_id, aggregate_key, intent_type, ordering, payload_json, max_attempts)
             VALUES ($1, $2, 'agg:A', 'evt.1', 'strict_fifo', '{}'::jsonb, 2)
             RETURNING outbox_seq",
            &[&tenant, &instance],
        )
        .await
        .expect("seed a1")
        .get(0);
    let seq_a2: i64 = admin
        .query_one(
            "INSERT INTO runtime.outbox (tenant_id, app_instance_id, aggregate_key, intent_type, ordering, payload_json, max_attempts)
             VALUES ($1, $2, 'agg:A', 'evt.2', 'strict_fifo', '{}'::jsonb, 2)
             RETURNING outbox_seq",
            &[&tenant, &instance],
        )
        .await
        .expect("seed a2")
        .get(0);
    let seq_a_relaxed: i64 = admin
        .query_one(
            "INSERT INTO runtime.outbox (tenant_id, app_instance_id, aggregate_key, intent_type, ordering, payload_json, max_attempts)
             VALUES ($1, $2, 'agg:A', 'evt.relaxed', 'relaxed', '{}'::jsonb, 2)
             RETURNING outbox_seq",
            &[&tenant, &instance],
        )
        .await
        .expect("seed a_relaxed")
        .get(0);
    let seq_b1: i64 = admin
        .query_one(
            "INSERT INTO runtime.outbox (tenant_id, app_instance_id, aggregate_key, intent_type, ordering, payload_json, max_attempts)
             VALUES ($1, $2, 'agg:B', 'evt.b1', 'strict_fifo', '{}'::jsonb, 2)
             RETURNING outbox_seq",
            &[&tenant, &instance],
        )
        .await
        .expect("seed b1")
        .get(0);

    let worker_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_outbox_worker",
        &worker_password(),
        &db,
    );
    let w1 = connect(&worker_dsn).await;

    // Outbox worker must have EXECUTE-only access (direct SELECT fails with 42501)
    let direct_err = w1
        .query("SELECT * FROM runtime.outbox", &[])
        .await
        .expect_err("outbox worker must not SELECT directly from runtime.outbox");
    assert_eq!(direct_err.code().map(|c| c.code()), Some("42501"));

    // Claim batch: must return a1, a_relaxed, b1, and HOLD BACK a2 (strict FIFO head-of-line!)
    let claimed = w1
        .query(
            "SELECT outbox_seq, lease_token FROM runtime.outbox_claim(10, 30000)",
            &[],
        )
        .await
        .expect("claim batch");
    let claimed_seqs: Vec<i64> = claimed.iter().map(|r| r.get(0)).collect();
    assert_eq!(
        claimed_seqs,
        vec![seq_a1, seq_a_relaxed, seq_b1],
        "strict_fifo seq_a2 must be blocked behind seq_a1 while relaxed and agg:B proceed"
    );

    let token_a1: Uuid = claimed[0].get(1);
    let token_relaxed: Uuid = claimed[1].get(1);
    let token_b1: Uuid = claimed[2].get(1);

    // Stale/wrong lease_token must be fenced on ack
    let wrong_ack: bool = w1
        .query_one("SELECT runtime.outbox_ack($1, $2)", &[&seq_b1, &Uuid::now_v7()])
        .await
        .expect("fenced ack")
        .get(0);
    assert!(!wrong_ack, "wrong lease_token must not ack row");

    let good_ack: bool = w1
        .query_one("SELECT runtime.outbox_ack($1, $2)", &[&seq_b1, &token_b1])
        .await
        .expect("valid ack b1")
        .get(0);
    assert!(good_ack);
    let _: bool = w1
        .query_one(
            "SELECT runtime.outbox_ack($1, $2)",
            &[&seq_a_relaxed, &token_relaxed],
        )
        .await
        .expect("valid ack relaxed")
        .get(0);

    // Nack a1 twice -> transitions to dead_letter (max_attempts = 2)
    let st1: String = w1
        .query_one(
            "SELECT runtime.outbox_nack($1, $2, 'transient-1')::text",
            &[&seq_a1, &token_a1],
        )
        .await
        .expect("nack 1")
        .get(0);
    assert_eq!(st1, "pending");

    // Fast-forward available_at so attempt 2 is immediately claimable
    admin
        .execute(
            "UPDATE runtime.outbox SET available_at = clock_timestamp() - interval '1 second' WHERE outbox_seq = $1",
            &[&seq_a1],
        )
        .await
        .expect("rewind available_at");

    let row_a1_2 = w1
        .query_one(
            "SELECT outbox_seq, lease_token FROM runtime.outbox_claim(10, 30000)",
            &[],
        )
        .await
        .expect("reclaim a1");
    assert_eq!(row_a1_2.get::<_, i64>(0), seq_a1);
    let token_a1_2: Uuid = row_a1_2.get(1);

    let st2: String = w1
        .query_one(
            "SELECT runtime.outbox_nack($1, $2, 'fatal-2')::text",
            &[&seq_a1, &token_a1_2],
        )
        .await
        .expect("nack 2 -> dead_letter")
        .get(0);
    assert_eq!(st2, "dead_letter");

    // While a1 is dead_letter, strict_fifo a2 MUST remain paused
    let blocked = w1
        .query("SELECT outbox_seq FROM runtime.outbox_claim(10, 30000)", &[])
        .await
        .expect("claim while paused");
    assert!(
        blocked.is_empty(),
        "strict_fifo seq_a2 must stay paused behind dead_letter seq_a1"
    );

    // Operator skip unblocks seq_a2 (0504 §6.3)
    admin
        .batch_execute("BEGIN; SET LOCAL ROLE pgaaf_migration_owner;")
        .await
        .expect("begin op skip");
    let skipped: bool = admin
        .query_one("SELECT runtime.outbox_operator_skip($1)", &[&seq_a1])
        .await
        .expect("operator skip")
        .get(0);
    assert!(skipped);
    admin.batch_execute("COMMIT;").await.expect("commit skip");

    let unblocked = w1
        .query("SELECT outbox_seq FROM runtime.outbox_claim(10, 30000)", &[])
        .await
        .expect("claim unblocked a2");
    assert_eq!(unblocked.len(), 1);
    assert_eq!(unblocked[0].get::<_, i64>(0), seq_a2);

    drop(w1);
    drop(admin);
    drop_ephemeral_db(&db).await;
}

#[tokio::test]
async fn a4_midnight_cross_partition_command_idempotency_7day_probe() {
    let db = create_ephemeral_db().await;
    let admin = connect(&dsn_for_db(&primary_dsn(), &db)).await;
    let gw = connect(&dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db,
    ))
    .await;

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let orig_id = Uuid::now_v7();
    let idem_key = "midnight-boundary-key";

    let attempt_id = Uuid::now_v7();
    // Seed yesterday's UTC partition directly (simulating a command executed at 23:59:58Z yesterday)
    admin
        .execute(
            "INSERT INTO runtime.command_idempotency (
                 tenant_id, app_instance_id, aggregate_key, idempotency_key,
                 bucket_day, request_sha256, attempt_id, public_id, ledger_seq, detail
             ) VALUES (
                 $1, $2, 'desk.work_item:create', $3,
                 ((clock_timestamp() AT TIME ZONE 'UTC')::date - 1),
                 pg_catalog.sha256(pg_catalog.convert_to('Midnight Item:2', 'UTF8')),
                 $4::uuid, $5::uuid, 1::bigint,
                 pg_catalog.jsonb_build_object(
                     'work_item_id', $5::uuid,
                     'title', 'Midnight Item',
                     'priority', 2
                 )::runtime.no_null_jsonb_object
             )",
            &[&tenant, &instance, &idem_key, &attempt_id, &orig_id],
        )
        .await
        .expect("seed yesterday partition");

    // Replay today across the UTC midnight partition boundary
    gw.batch_execute("BEGIN;").await.expect("begin");
    set_pooled_ctx(&gw, tenant, instance, principal).await;

    let replayed: PgWire<CommandReceiptV1> = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Midnight Item', 2::smallint)",
            &[&idem_key],
        )
        .await
        .expect("cross-midnight replay must succeed")
        .get(0);
    assert!(replayed.0.replayed);
    assert_eq!(replayed.0.public_id, orig_id);

    let rows = gw
        .query("SELECT * FROM desk.list_work_items()", &[])
        .await
        .expect("list work items");
    assert_eq!(rows.len(), 0, "cross-midnight replay must not create duplicate rows");

    gw.batch_execute("SAVEPOINT sp_mid_p0010;").await.expect("sp");
    let err = gw
        .query_one(
            "SELECT desk.create_work_item($1, 'Different Payload', 2::smallint)",
            &[&idem_key],
        )
        .await
        .expect_err("cross-midnight payload mismatch must raise P0010");
    assert_eq!(err.code().map(|c| c.code()), Some("P0010"));
    gw.batch_execute("ROLLBACK TO SAVEPOINT sp_mid_p0010; COMMIT;")
        .await
        .expect("commit");

    drop(gw);
    drop(admin);
    drop_ephemeral_db(&db).await;
}

#[tokio::test]
async fn a6_listen_notify_policy_epoch_invalidation() {
    let db = create_ephemeral_db().await;
    let listen_dsn = dsn_for_db(&primary_dsn(), &db);

    let (listener, mut conn) = tokio_postgres::connect(&listen_dsn, NoTls)
        .await
        .expect("connect listener");

    let (tx, mut rx) = mpsc::unbounded_channel::<(String, String)>();
    tokio::spawn(async move {
        loop {
            match poll_fn(|cx| conn.poll_message(cx)).await {
                Some(Ok(AsyncMessage::Notification(n))) => {
                    let _ = tx.send((n.channel().to_string(), n.payload().to_string()));
                }
                Some(Ok(_)) => {}
                _ => break,
            }
        }
    });

    listener
        .batch_execute("LISTEN pgaaf_policy_epoch;")
        .await
        .expect("listen");

    let writer = connect(&listen_dsn).await;
    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    writer
        .execute(
            "INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants)
             VALUES ($1, $2, $3, 'cn=alice,o=pgaaf', ARRAY['desk_operator']::text[])",
            &[&tenant, &instance, &principal],
        )
        .await
        .expect("insert principal binding");
    writer
        .execute(
            "UPDATE runtime.principal_bindings SET policy_epoch = policy_epoch + 1 WHERE principal_id = $1",
            &[&principal],
        )
        .await
        .expect("bump policy_epoch");

    let (channel, payload) = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for pgaaf_policy_epoch NOTIFY")
        .expect("notification channel closed");
    assert_eq!(channel, "pgaaf_policy_epoch");
    let parsed: serde_json::Value = serde_json::from_str(&payload).expect("json payload");
    assert_eq!(parsed["policy_epoch"], 2);

    drop(listener);
    drop(writer);
    drop_ephemeral_db(&db).await;
}

#[tokio::test]
async fn a6_wait_for_lsn_standby_primary_sqli_and_timeline_fence() {
    assert!(
        PgLsn::parse("0/1234ABCD'; DROP TABLE desk.work_item; --").is_err(),
        "PgLsn must reject SQL injection payloads"
    );
    assert!(PgLsn::parse("not-an-lsn").is_err());

    let db = create_ephemeral_db().await;
    let gw_primary = connect(&dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db,
    ))
    .await;

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    gw_primary.batch_execute("BEGIN;").await.expect("begin");
    set_pooled_ctx(&gw_primary, tenant, instance, principal).await;
    let created: PgWire<CommandReceiptV1> = gw_primary
        .query_one(
            "SELECT desk.create_work_item('causal-1', 'Causal Read Proof', 0::smallint)",
            &[],
        )
        .await
        .expect("create work item")
        .get(0);
    gw_primary.batch_execute("COMMIT;").await.expect("commit");

    let lsn_row = gw_primary
        .query_one(
            "SELECT pg_current_wal_lsn()::text, timeline_id FROM pg_control_checkpoint()",
            &[],
        )
        .await
        .expect("read LSN and timeline_id");
    let lsn_str: String = lsn_row.get(0);
    let server_tli: i32 = lsn_row.get(1);
    let lsn = PgLsn::parse(&lsn_str).expect("parse pg_current_wal_lsn");

    let token = CausalToken {
        timeline_id: server_tli as u32,
        lsn,
    };
    assert_eq!(
        token.route_standby_or_primary(server_tli as u32),
        ReadRoute::StandbyWaitForLsn
    );
    assert_eq!(
        token.route_standby_or_primary((server_tli as u32) + 1),
        ReadRoute::PrimaryFailoverFallback
    );

    let wait_sql = format_wait_for_lsn(lsn, 5000);
    let primary_msgs = gw_primary
        .simple_query(&wait_sql)
        .await
        .expect("WAIT FOR LSN on primary via simple_query");
    let primary_status = primary_msgs
        .iter()
        .find_map(|m| match m {
            SimpleQueryMessage::Row(r) => r.get(0).map(str::to_string),
            _ => None,
        })
        .expect("status row from WAIT FOR LSN on primary");
    assert_eq!(primary_status, "not in recovery");

    let standby_postgres = connect(&standby_dsn()).await;
    let _ = standby_postgres
        .simple_query(&wait_sql)
        .await
        .expect("WAIT FOR LSN on standby postgres db");

    let gw_standby = connect(&dsn_for_role(
        &standby_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db,
    ))
    .await;

    let standby_msgs = gw_standby
        .simple_query(&wait_sql)
        .await
        .expect("WAIT FOR LSN on standby via simple_query");
    let standby_status = standby_msgs
        .iter()
        .find_map(|m| match m {
            SimpleQueryMessage::Row(r) => r.get(0).map(str::to_string),
            _ => None,
        })
        .expect("status row from WAIT FOR LSN on standby");
    assert_eq!(standby_status, "success");

    gw_standby.batch_execute("BEGIN READ ONLY;").await.expect("ro begin");
    set_pooled_ctx(&gw_standby, tenant, instance, principal).await;
    let rows = gw_standby
        .query("SELECT work_item_id, title FROM desk.list_work_items()", &[])
        .await
        .expect("standby read");
    assert_eq!(rows.len(), 1);
    let read_id: Uuid = rows[0].get(0);
    assert_eq!(read_id, created.0.public_id);
    gw_standby.batch_execute("COMMIT;").await.expect("ro commit");

    drop(gw_primary);
    drop(gw_standby);
    drop(standby_postgres);
    drop_ephemeral_db(&db).await;
}

#[tokio::test]
async fn pg19_online_repack_concurrently() {
    let db = create_ephemeral_db().await;
    let gw = connect(&dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db,
    ))
    .await;

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    gw.batch_execute("BEGIN;").await.expect("begin");
    set_pooled_ctx(&gw, tenant, instance, principal).await;
    for i in 0..5 {
        let _: PgWire<CommandReceiptV1> = gw
            .query_one(
                "SELECT desk.create_work_item($1, $2::text::desk.work_title, 2::smallint::desk.work_priority)",
                &[&format!("repack-{i}"), &format!("Repack Item {i}")],
            )
            .await
            .expect("seed repack row")
            .get(0);
    }
    gw.batch_execute("COMMIT;").await.expect("commit");

    let admin = connect(&dsn_for_db(&primary_dsn(), &db)).await;
    admin
        .simple_query("REPACK (CONCURRENTLY) desk.work_item USING INDEX work_item_pkey;")
        .await
        .expect("PG 19 native REPACK (CONCURRENTLY) must succeed");

    let count: i64 = admin
        .query_one("SELECT count(*) FROM desk.work_item", &[])
        .await
        .expect("count after repack")
        .get(0);
    assert_eq!(count, 5, "all rows must survive REPACK (CONCURRENTLY)");

    drop(gw);
    drop(admin);
    drop_ephemeral_db(&db).await;
}


#[tokio::test]
async fn w5_pooled_ddl_epoch_invalidation_across_primary_and_standby() {
    let db = create_ephemeral_db().await;
    let admin_dsn = dsn_for_db(&primary_dsn(), &db);
    let gw_primary_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db,
    );
    let gw_standby_dsn = dsn_for_role(
        &standby_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db,
    );

    let epoch_handle = SchemaTypeEpochHandle::new();
    let coordinator = PolicyEpochCoordinator::start(&admin_dsn, epoch_handle.clone())
        .await
        .expect("start PolicyEpochCoordinator");
    let router = CausalReadRouter::new(
        &gw_primary_dsn,
        Some(&gw_standby_dsn),
        4,
        2,
        5_000,
        epoch_handle.clone(),
    )
    .expect("build CausalReadRouter with primary + standby pools");

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();

    // 1. Warm primary and standby pools so their statement + OID type caches are populated.
    let initial_receipt = execute_with_type_cache_retry(
        router.primary_pool(),
        RetrySafety::ReadOnlyOrIdempotent,
        |e| e,
        |client| {
            let idem = format!("w5-warm-{tenant}");
            Box::pin(async move {
                client
                    .batch_execute("BEGIN;")
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                client
                    .execute(
                        "SELECT set_config('app.tenant_id', $1, true),
                                set_config('app.instance_id', $2, true),
                                set_config('app.principal_id', $3, true),
                                set_config('app.roles', 'desk_operator', true),
                                set_config('app.policy_epoch', '1', true)",
                        &[
                            &tenant.to_string(),
                            &instance.to_string(),
                            &principal.to_string(),
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let row = client
                    .query_one(
                        "SELECT desk.create_work_item($1, 'Warm Pool Item', 1::smallint)",
                        &[&idem],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                client
                    .batch_execute("COMMIT;")
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                Ok::<CommandReceiptV1, TypeCacheCallError<String>>(receipt.0)
            })
        },
    )
    .await
    .expect("warm primary pool write");

    let warm_token = {
        let c = router.primary().await.expect("primary for warm token");
        current_commit_token(&c)
            .await
            .expect("current_commit_token after warm write")
    };

    let (warm_standby_client, warm_route) = router
        .acquire_read_connection(Some(warm_token))
        .await
        .expect("acquire standby for warm read");
    assert_eq!(warm_route, "standby_wait_for_lsn");
    warm_standby_client
        .batch_execute("BEGIN READ ONLY;")
        .await
        .expect("ro begin");
    set_pooled_ctx(&warm_standby_client, tenant, instance, principal).await;
    let warm_rows = warm_standby_client
        .query("SELECT work_item_id, status::text FROM desk.list_work_items()", &[])
        .await
        .expect("warm standby read");
    assert_eq!(warm_rows.len(), 1);
    let warm_id: Uuid = warm_rows[0].get(0);
    assert_eq!(warm_id, initial_receipt.public_id);
    warm_standby_client
        .batch_execute("COMMIT;")
        .await
        .expect("ro commit");
    drop(warm_standby_client);

    // 2. Run live DDL (ADD VALUE 'triaged') + bump runtime.schema_type_epoch + NOTIFY.
    let admin = connect(&admin_dsn).await;
    admin
        .batch_execute("ALTER TYPE desk.work_item_status ADD VALUE IF NOT EXISTS 'triaged';")
        .await
        .expect("ALTER TYPE ADD VALUE triaged");
    admin
        .batch_execute(
            "DO $$
             DECLARE
                 v_epoch bigint;
                 v_tli   integer;
                 v_lsn   pg_lsn;
             BEGIN
                 UPDATE runtime.schema_type_epoch
                 SET epoch = epoch + 1,
                     ddl_timeline_id = (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()),
                     ddl_lsn = pg_catalog.pg_current_wal_lsn()
                 WHERE id = 1
                 RETURNING epoch, ddl_timeline_id, ddl_lsn INTO v_epoch, v_tli, v_lsn;

                 PERFORM pg_catalog.pg_notify(
                     'pgaaf_schema_type_epoch',
                     pg_catalog.jsonb_build_object(
                         'epoch', v_epoch,
                         'ddl_timeline_id', v_tli,
                         'ddl_lsn', v_lsn::text
                     )::text
                 );
             END;
             $$;",
        )
        .await
        .expect("bump schema_type_epoch and notify");

    // 3. Wait for PolicyEpochCoordinator to observe epoch >= 2.
    let observed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snap = epoch_handle.snapshot();
            if snap.epoch >= 2 {
                return snap;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("timed out waiting for schema_type_epoch >= 2");
    assert!(observed.epoch >= 2);

    // 4. Execute pooled write on primary and causal read on standby after epoch bump -> zero 0A000 errors.
    let post_ddl_receipt = execute_with_type_cache_retry(
        router.primary_pool(),
        RetrySafety::ReadOnlyOrIdempotent,
        |e| e,
        |client| {
            let idem = format!("w5-post-ddl-{tenant}");
            Box::pin(async move {
                client
                    .batch_execute("BEGIN;")
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                client
                    .execute(
                        "SELECT set_config('app.tenant_id', $1, true),
                                set_config('app.instance_id', $2, true),
                                set_config('app.principal_id', $3, true),
                                set_config('app.roles', 'desk_operator', true),
                                set_config('app.policy_epoch', '1', true)",
                        &[
                            &tenant.to_string(),
                            &instance.to_string(),
                            &principal.to_string(),
                        ],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let row = client
                    .query_one(
                        "SELECT desk.create_work_item($1, 'Post-DDL Pool Item', 2::smallint)",
                        &[&idem],
                    )
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                let receipt: PgWire<CommandReceiptV1> =
                    row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                client
                    .batch_execute("COMMIT;")
                    .await
                    .map_err(TypeCacheCallError::Pg)?;
                Ok::<CommandReceiptV1, TypeCacheCallError<String>>(receipt.0)
            })
        },
    )
    .await
    .expect("post-DDL pooled write must succeed with zero 0A000");

    let post_token = {
        let c = router.primary().await.expect("primary for post token");
        current_commit_token(&c)
            .await
            .expect("current_commit_token after post-DDL write")
    };
    assert_eq!(post_token.timeline_id, warm_token.timeline_id);

    let (post_standby_client, post_route) = router
        .acquire_read_connection(Some(post_token))
        .await
        .expect("acquire standby for post-DDL causal read");
    assert_eq!(post_route, "standby_wait_for_lsn");
    post_standby_client
        .batch_execute("BEGIN READ ONLY;")
        .await
        .expect("post-DDL ro begin");
    set_pooled_ctx(&post_standby_client, tenant, instance, principal).await;
    let post_rows = post_standby_client
        .query("SELECT work_item_id, status::text FROM desk.list_work_items()", &[])
        .await
        .expect("post-DDL standby read must succeed with zero 0A000");
    assert_eq!(post_rows.len(), 2);
    assert!(
        post_rows
            .iter()
            .any(|r| r.get::<_, Uuid>(0) == post_ddl_receipt.public_id),
        "post-DDL causal read on standby must include newly written work_item"
    );
    post_standby_client
        .batch_execute("COMMIT;")
        .await
        .expect("post-DDL ro commit");

    drop(post_standby_client);
    drop(router);
    drop(coordinator);
    drop(admin);
    drop_ephemeral_db(&db).await;
}
