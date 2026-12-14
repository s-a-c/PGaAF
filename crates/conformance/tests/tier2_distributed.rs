#![forbid(unsafe_code)]

use futures_util::future::poll_fn;
use pgaaf_conformance::{
    gateway_password, operator_password, primary_dsn, standby_dsn, worker_password,
};
use pgaaf_core_axioms::{CausalToken, PgLsn, ReadRoute};
use pgaaf_strata::format_wait_for_lsn;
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

async fn create_ephemeral_db() -> String {
    let suffix = &Uuid::now_v7().simple().to_string()[..12];
    let db_name = format!("pgaaf_t2_{suffix}");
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
async fn a4_outbox_skip_locked_concurrent_lease_ack_and_dlq() {
    let db = create_ephemeral_db().await;
    let gw = connect(&dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db,
    ))
    .await;

    let tenant = Uuid::now_v7();
    gw.batch_execute("BEGIN;").await.expect("begin");
    gw.execute(
        "SELECT set_config('app.tenant_id', $1, true), set_config('app.principal_id', 'alice', true)",
        &[&tenant.to_string()],
    )
    .await
    .expect("ctx");
    let _: serde_json::Value = gw
        .query_one(
            "SELECT desk.create_work_item('outbox-1', 'Item 1', 1::smallint)",
            &[],
        )
        .await
        .expect("item 1")
        .get(0);
    let _: serde_json::Value = gw
        .query_one(
            "SELECT desk.create_work_item('outbox-2', 'Item 2', 2::smallint)",
            &[],
        )
        .await
        .expect("item 2")
        .get(0);
    gw.batch_execute("COMMIT;").await.expect("commit");

    let worker_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_outbox_worker",
        &worker_password(),
        &db,
    );
    let w1 = connect(&worker_dsn).await;
    let w2 = connect(&worker_dsn).await;

    // Outbox worker must have EXECUTE-only access (direct SELECT fails with 42501)
    let direct_err = w1
        .query("SELECT * FROM runtime.outbox", &[])
        .await
        .expect_err("outbox worker must not SELECT directly from runtime.outbox");
    assert_eq!(direct_err.code().map(|c| c.code()), Some("42501"));

    // Concurrent FOR UPDATE SKIP LOCKED lease claims return disjoint outbox_ids
    w1.batch_execute("BEGIN;").await.expect("w1 begin");
    let row1 = w1
        .query_one("SELECT outbox_id FROM runtime.outbox_claim('worker-1', 1, 30)", &[])
        .await
        .expect("w1 claim");
    let id1: Uuid = row1.get(0);

    let row2 = w2
        .query_one("SELECT outbox_id FROM runtime.outbox_claim('worker-2', 1, 30)", &[])
        .await
        .expect("w2 claim via SKIP LOCKED");
    let id2: Uuid = row2.get(0);
    assert_ne!(id1, id2, "SKIP LOCKED must lease distinct outbox rows concurrently");

    w1.batch_execute("COMMIT;").await.expect("w1 commit");

    // Ack id1
    let acked: bool = w1
        .query_one("SELECT runtime.outbox_ack($1, 'worker-1')", &[&id1])
        .await
        .expect("ack")
        .get(0);
    assert!(acked, "worker-1 ack must succeed");

    // Nack id2 until DLQ (max_attempts = 3: already at attempt 1)
    let s1: String = w2
        .query_one(
            "SELECT runtime.outbox_nack($1, 'worker-2', 'err-1')",
            &[&id2],
        )
        .await
        .expect("nack 1")
        .get(0);
    assert_eq!(s1, "pending");

    let _: Uuid = w2
        .query_one("SELECT outbox_id FROM runtime.outbox_claim('worker-2', 1, 30)", &[])
        .await
        .expect("re-claim 2")
        .get(0);
    let s2: String = w2
        .query_one(
            "SELECT runtime.outbox_nack($1, 'worker-2', 'err-2')",
            &[&id2],
        )
        .await
        .expect("nack 2")
        .get(0);
    assert_eq!(s2, "pending");

    let _: Uuid = w2
        .query_one("SELECT outbox_id FROM runtime.outbox_claim('worker-2', 1, 30)", &[])
        .await
        .expect("re-claim 3")
        .get(0);
    let s3: String = w2
        .query_one(
            "SELECT runtime.outbox_nack($1, 'worker-2', 'err-3')",
            &[&id2],
        )
        .await
        .expect("nack 3 -> dlq")
        .get(0);
    assert_eq!(s3, "dlq", "3rd failed attempt must transition row to dlq");

    drop(gw);
    drop(w1);
    drop(w2);
    drop_ephemeral_db(&db).await;
}

#[tokio::test]
async fn a6_listen_notify_policy_epoch_invalidation() {
    let db = create_ephemeral_db().await;
    let listen_dsn = dsn_for_db(&primary_dsn(), &db);

    let (listener, mut conn) = tokio_postgres::connect(&listen_dsn, NoTls)
        .await
        .expect("connect listener");

    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    tokio::spawn(async move {
        loop {
            match poll_fn(|cx| conn.poll_message(cx)).await {
                Some(Ok(AsyncMessage::Notification(n))) => {
                    let _ = tx.send(n.channel().to_string());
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
    writer
        .execute(
            "INSERT INTO runtime.principal_bindings (tenant_id, principal_id, db_role, role_name)
             VALUES ($1, 'alice', 'pgaaf_gateway_role', 'editor')",
            &[&tenant],
        )
        .await
        .expect("insert principal binding");

    let channel = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for pgaaf_policy_epoch NOTIFY")
        .expect("notification channel closed");
    assert_eq!(channel, "pgaaf_policy_epoch");

    drop(listener);
    drop(writer);
    drop_ephemeral_db(&db).await;
}

#[tokio::test]
async fn a6_wait_for_lsn_standby_primary_sqli_and_timeline_fence() {
    // 1. SQLi negative control on PgLsn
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
    gw_primary.batch_execute("BEGIN;").await.expect("begin");
    gw_primary
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), set_config('app.principal_id', 'alice', true)",
            &[&tenant.to_string()],
        )
        .await
        .expect("ctx");
    let created: serde_json::Value = gw_primary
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

    // 2. Failover timeline fence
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
        ReadRoute::PrimaryFailoverFallback,
        "mismatched timeline_id must fence reads back to primary"
    );

    // 3. Top-level WAIT FOR LSN on primary returns 'not in recovery'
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
    assert_eq!(
        primary_status, "not in recovery",
        "primary must report 'not in recovery'"
    );

    // 4. Connect to streaming standby (wait briefly for CREATE DATABASE replay on postgres db first)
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
    assert_eq!(
        standby_status, "success",
        "standby WAIT FOR LSN must return 'success'"
    );

    // Read-your-writes on standby immediately after WAIT FOR LSN
    gw_standby.batch_execute("BEGIN READ ONLY;").await.expect("ro begin");
    gw_standby
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), set_config('app.principal_id', 'alice', true)",
            &[&tenant.to_string()],
        )
        .await
        .expect("standby ctx");
    let rows = gw_standby
        .query("SELECT work_item_id, title FROM desk.list_work_items()", &[])
        .await
        .expect("standby read");
    assert_eq!(rows.len(), 1);
    let read_id: Uuid = rows[0].get(0);
    assert_eq!(read_id.to_string(), created["work_item_id"].as_str().unwrap());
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
    gw.batch_execute("BEGIN;").await.expect("begin");
    gw.execute(
        "SELECT set_config('app.tenant_id', $1, true), set_config('app.principal_id', 'alice', true)",
        &[&tenant.to_string()],
    )
    .await
    .expect("ctx");
    for i in 0..5 {
        let _: serde_json::Value = gw
            .query_one(
                "SELECT desk.create_work_item($1, $2, 2::smallint)",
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
