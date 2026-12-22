use crate::tls::normalize_pg_dsn_for_rustls;
use crate::{
    OutboxState, SchemaTypeEpochHandle, TelemetrySink, build_rustls_connector, check_dsn_tls,
    dsn_requires_tls,
};
use futures_util::future::poll_fn;
use pgaaf_core_axioms::PgLsn;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{RwLock, broadcast, mpsc, oneshot};
use tokio_postgres::{AsyncMessage, Client, Connection, NoTls};
use uuid::Uuid;

/// Domain `LISTEN/NOTIFY` message delivered by `PolicyEpochCoordinator`.
#[derive(Debug, Clone)]
pub struct DomainNotifyMessage {
    pub channel: String,
    pub payload: Value,
}

/// Coordinates `LISTEN pgaaf_policy_epoch`, `pgaaf_schema_type_epoch`, domain event wakeups,
/// and outbox notifications with bounded exponential-backoff reconnect (`1s..30s`, `0526` §7.5).
#[derive(Clone)]
pub struct PolicyEpochCoordinator {
    epochs: Arc<RwLock<HashMap<Uuid, i64>>>,
    schema_type_epoch: SchemaTypeEpochHandle,
    eviction_tx: broadcast::Sender<(Uuid, i64)>,
    domain_tx: broadcast::Sender<DomainNotifyMessage>,
    outbox_tx: broadcast::Sender<String>,
}

const LISTEN_SETUP_SQL: &str = "SET SESSION idle_in_transaction_session_timeout = '5s'; \
     LISTEN pgaaf_policy_epoch; \
     LISTEN pgaaf_schema_type_epoch; \
     LISTEN pgaaf_work_item_created; \
     LISTEN pgaaf_work_item_assigned; \
     LISTEN pgaaf_domain_event; \
     LISTEN pgaaf_outbox_ready;";

/// Default interval for `PolicyEpochCoordinator` `pg_notification_queue_usage()` polling (`ADR-063`).
pub const DEFAULT_NOTIFY_QUEUE_POLL_INTERVAL: Duration = Duration::from_secs(10);

struct ListenContext {
    primary_dsns: Vec<String>,
    active_idx: usize,
    epochs: Arc<RwLock<HashMap<Uuid, i64>>>,
    schema_type_epoch: SchemaTypeEpochHandle,
    eviction_tx: broadcast::Sender<(Uuid, i64)>,
    domain_tx: broadcast::Sender<DomainNotifyMessage>,
    outbox_tx: broadcast::Sender<String>,
    telemetry: Arc<TelemetrySink>,
    poll_interval: Duration,
}

impl ListenContext {
    fn is_abandoned(&self) -> bool {
        Arc::strong_count(&self.epochs) <= 1
            && self.eviction_tx.receiver_count() == 0
            && self.domain_tx.receiver_count() == 0
            && self.outbox_tx.receiver_count() == 0
    }

    fn candidate_indices(&self) -> Vec<usize> {
        candidate_probe_order(self.primary_dsns.len(), self.active_idx)
    }
}

fn candidate_probe_order(len: usize, active_idx: usize) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let start = active_idx % len;
    (0..len).map(|offset| (start + offset) % len).collect()
}

fn spawn_notify_driver<S, T>(
    mut conn: Connection<S, T>,
) -> (
    mpsc::UnboundedReceiver<(String, String)>,
    tokio::task::JoinHandle<()>,
)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (msg_tx, msg_rx) = mpsc::unbounded_channel::<(String, String)>();
    let driver = tokio::spawn(async move {
        loop {
            match poll_fn(|cx| conn.poll_message(cx)).await {
                Some(Ok(AsyncMessage::Notification(n))) => {
                    if msg_tx
                        .send((n.channel().to_string(), n.payload().to_string()))
                        .is_err()
                    {
                        break;
                    }
                }
                Some(Ok(_)) => {}
                _ => break,
            }
        }
    });
    (msg_rx, driver)
}

impl PolicyEpochCoordinator {
    pub async fn start(
        listen_dsn: &str,
        schema_type_epoch: SchemaTypeEpochHandle,
    ) -> Result<Self, String> {
        Self::start_with_telemetry(
            listen_dsn,
            schema_type_epoch,
            Arc::new(TelemetrySink::new()),
            DEFAULT_NOTIFY_QUEUE_POLL_INTERVAL,
        )
        .await
    }

    /// Starts `PolicyEpochCoordinator` with a shared [`TelemetrySink`] and configurable
    /// `pg_notification_queue_usage()` polling interval (default `10s`, `ADR-063`).
    pub async fn start_with_telemetry(
        listen_dsn: &str,
        schema_type_epoch: SchemaTypeEpochHandle,
        telemetry_sink: Arc<TelemetrySink>,
        queue_poll_interval: Duration,
    ) -> Result<Self, String> {
        Self::start_with_candidates(
            &[listen_dsn.to_string()],
            schema_type_epoch,
            telemetry_sink,
            queue_poll_interval,
        )
        .await
    }

    /// Starts `PolicyEpochCoordinator` over ordered primary candidate DSNs (`PGAAF_PRIMARY_DSNS`).
    /// On disconnect or primary demotion, reconnect probes candidates for `pg_is_in_recovery() = false`
    /// and re-establishes `LISTEN` + `pg_notification_queue_usage()` polling on the promoted primary.
    pub async fn start_with_candidates(
        primary_dsns: &[String],
        schema_type_epoch: SchemaTypeEpochHandle,
        telemetry_sink: Arc<TelemetrySink>,
        queue_poll_interval: Duration,
    ) -> Result<Self, String> {
        if primary_dsns.is_empty() {
            return Err("PolicyEpochCoordinator requires at least one primary DSN".to_string());
        }
        for dsn in primary_dsns {
            check_dsn_tls(dsn)?;
        }

        let epochs = Arc::new(RwLock::new(HashMap::new()));
        let (eviction_tx, _) = broadcast::channel(256);
        let (domain_tx, _) = broadcast::channel(256);
        let (outbox_tx, _) = broadcast::channel(64);

        let mut ctx = ListenContext {
            primary_dsns: primary_dsns.to_vec(),
            active_idx: 0,
            epochs: epochs.clone(),
            schema_type_epoch: schema_type_epoch.clone(),
            eviction_tx: eviction_tx.clone(),
            domain_tx: domain_tx.clone(),
            outbox_tx: outbox_tx.clone(),
            telemetry: telemetry_sink,
            poll_interval: queue_poll_interval.max(Duration::from_millis(50)),
        };

        // Establish the initial listener connection synchronously so startup fails fast on bad DSN.
        let (ready_tx, ready_rx) = oneshot::channel::<Result<(), String>>();
        tokio::spawn(async move {
            let mut ready_tx = Some(ready_tx);
            let mut backoff_secs: u64 = 1;

            loop {
                match Self::connect_and_listen(&mut ctx, &mut ready_tx).await {
                    Ok(()) => {
                        // Connection ran cleanly then closed; reset backoff before reconnecting.
                        backoff_secs = 1;
                    }
                    Err(err) => {
                        if let Some(tx) = ready_tx.take() {
                            let _ = tx.send(Err(err));
                            return;
                        }
                    }
                }

                // Stop reconnecting if all coordinator clones and subscribers have been dropped.
                if ctx.is_abandoned() {
                    return;
                }

                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                backoff_secs = (backoff_secs * 2).min(30);
            }
        });

        ready_rx
            .await
            .map_err(|_| "listener task terminated before ready".to_string())??;

        Ok(Self {
            epochs,
            schema_type_epoch,
            eviction_tx,
            domain_tx,
            outbox_tx,
        })
    }

    async fn poll_notify_queue_usage(
        client: &Client,
        telemetry: &TelemetrySink,
    ) -> Option<bool> {
        let row = client
            .query_one(
                "SELECT pg_catalog.pg_notification_queue_usage()::float8, \
                        pg_catalog.pg_is_in_recovery()",
                &[],
            )
            .await
            .ok()?;
        let ratio: f64 = row.get(0);
        let in_recovery: bool = row.get(1);
        telemetry.set_notify_queue_usage_ratio(ratio);
        if ratio >= 0.50 {
            eprintln!(
                "CRITICAL: PostgreSQL NOTIFY queue usage ratio is {ratio:.4} (>= 0.50); telemetry-only alert"
            );
        } else if ratio >= 0.25 {
            eprintln!(
                "WARN: PostgreSQL NOTIFY queue usage ratio is {ratio:.4} (>= 0.25); telemetry-only alert"
            );
        }
        Some(in_recovery)
    }

    async fn open_listener_connection(
        dsn: &str,
    ) -> Result<
        (
            Client,
            mpsc::UnboundedReceiver<(String, String)>,
            tokio::task::JoinHandle<()>,
        ),
        String,
    > {
        if dsn_requires_tls(dsn) {
            let tls = build_rustls_connector(dsn)?;
            let normalized = normalize_pg_dsn_for_rustls(dsn);
            let (client, conn) = tokio_postgres::connect(&normalized, tls)
                .await
                .map_err(|e| format!("TLS listener connect failed: {e}"))?;
            let (msg_rx, driver) = spawn_notify_driver(conn);
            Ok((client, msg_rx, driver))
        } else {
            let (client, conn) = tokio_postgres::connect(dsn, NoTls)
                .await
                .map_err(|e| format!("listener connect failed: {e}"))?;
            let (msg_rx, driver) = spawn_notify_driver(conn);
            Ok((client, msg_rx, driver))
        }
    }

    async fn run_listen_loop(
        client: Client,
        mut msg_rx: mpsc::UnboundedReceiver<(String, String)>,
        driver: tokio::task::JoinHandle<()>,
        ctx: &ListenContext,
        ready_tx: &mut Option<oneshot::Sender<Result<(), String>>>,
    ) -> Result<(), String> {
        const NOTIFY_POLL_TIMEOUT: Duration = Duration::from_secs(2);

        let _ = tokio::time::timeout(
            NOTIFY_POLL_TIMEOUT,
            ctx.schema_type_epoch.hydrate_from_client(&client),
        )
        .await;
        let _ = tokio::time::timeout(
            NOTIFY_POLL_TIMEOUT,
            Self::poll_notify_queue_usage(&client, &ctx.telemetry),
        )
        .await;
        if let Some(tx) = ready_tx.take() {
            let _ = tx.send(Ok(()));
        }

        let mut ticker = tokio::time::interval(ctx.poll_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;

        loop {
            tokio::select! {
                msg = msg_rx.recv() => {
                    let Some((ch, payload)) = msg else {
                        break;
                    };
                    Self::dispatch_notification(&ch, &payload, ctx).await;
                }
                _ = ticker.tick() => {
                    if ctx.is_abandoned() {
                        break;
                    }
                    match tokio::time::timeout(
                        NOTIFY_POLL_TIMEOUT,
                        Self::poll_notify_queue_usage(&client, &ctx.telemetry),
                    )
                    .await
                    {
                        Ok(Some(in_recovery)) => {
                            if ctx.primary_dsns.len() > 1 && in_recovery {
                                // Active primary demoted to standby; break to probe promoted primary.
                                break;
                            }
                        }
                        Ok(None) | Err(_) => {
                            // Telemetry poll failed or stalled; reconnect so LISTEN revocation
                            // dispatch is never suspended indefinitely.
                            break;
                        }
                    }
                }
            }
        }
        drop(client);
        let _ = driver.await;
        Ok(())
    }

    async fn connect_and_listen(
        ctx: &mut ListenContext,
        ready_tx: &mut Option<oneshot::Sender<Result<(), String>>>,
    ) -> Result<(), String> {
        const LISTENER_PROBE_TIMEOUT: Duration = Duration::from_secs(2);
        let multi_candidate = ctx.primary_dsns.len() > 1;
        let order = ctx.candidate_indices();
        let dsns = ctx.primary_dsns.clone();

        let (idx, (client, msg_rx, driver)) =
            select_listener_candidate(&order, |idx| {
                let dsn = dsns[idx].clone();
                async move {
                    let open_res = if multi_candidate {
                        match tokio::time::timeout(
                            LISTENER_PROBE_TIMEOUT,
                            Self::open_listener_connection(&dsn),
                        )
                        .await
                        {
                            Ok(res) => res,
                            Err(_) => Err(format!(
                                "primary candidate index {idx} connect timed out after {}ms",
                                LISTENER_PROBE_TIMEOUT.as_millis()
                            )),
                        }
                    } else {
                        Self::open_listener_connection(&dsn).await
                    };

                    let (client, msg_rx, driver) = open_res?;

                    if multi_candidate {
                        let in_recovery = tokio::time::timeout(
                            LISTENER_PROBE_TIMEOUT,
                            client.query_one("SELECT pg_catalog.pg_is_in_recovery()", &[]),
                        )
                        .await;
                        if !matches!(in_recovery, Ok(Ok(ref row)) if !row.get::<_, bool>(0)) {
                            driver.abort();
                            drop(client);
                            return Err(format!(
                                "primary candidate index {idx} is in recovery, unreachable, or timed out"
                            ));
                        }
                    }

                    match tokio::time::timeout(
                        LISTENER_PROBE_TIMEOUT,
                        client.batch_execute(LISTEN_SETUP_SQL),
                    )
                    .await
                    {
                        Ok(Ok(())) => Ok((client, msg_rx, driver)),
                        Ok(Err(e)) => {
                            driver.abort();
                            drop(client);
                            Err(format!(
                                "primary candidate index {idx} LISTEN setup failed: {e}"
                            ))
                        }
                        Err(_) => {
                            driver.abort();
                            drop(client);
                            Err(format!(
                                "primary candidate index {idx} LISTEN setup timed out after {}ms",
                                LISTENER_PROBE_TIMEOUT.as_millis()
                            ))
                        }
                    }
                }
            })
            .await?;

        ctx.active_idx = idx;
        Self::run_listen_loop(client, msg_rx, driver, ctx, ready_tx).await
    }

    async fn dispatch_notification(channel: &str, raw: &str, ctx: &ListenContext) {
        if channel == "pgaaf_policy_epoch" {
            if let Ok(val) = serde_json::from_str::<Value>(raw)
                && let (Some(pid_str), Some(epoch)) = (
                    val.get("principal_id").and_then(Value::as_str),
                    val.get("policy_epoch").and_then(Value::as_i64),
                )
                && let Ok(pid) = Uuid::parse_str(pid_str)
            {
                ctx.epochs.write().await.insert(pid, epoch);
                let _ = ctx.eviction_tx.send((pid, epoch));
            }
        } else if channel == "pgaaf_schema_type_epoch" {
            if let Ok(val) = serde_json::from_str::<Value>(raw)
                && let (Some(epoch), Some(ddl_tli), Some(lsn_str)) = (
                    val.get("epoch").and_then(Value::as_i64),
                    val.get("ddl_timeline_id").and_then(Value::as_i64),
                    val.get("ddl_lsn").and_then(Value::as_str),
                )
                && let Ok(ddl_lsn) = PgLsn::parse(lsn_str)
            {
                ctx.schema_type_epoch.advance(epoch, ddl_tli as i32, ddl_lsn);
            }
        } else if channel == "pgaaf_outbox_ready" {
            let _ = ctx.outbox_tx.send(raw.to_string());
        } else {
            let payload = serde_json::from_str::<Value>(raw)
                .unwrap_or_else(|_| Value::String(raw.to_string()));
            let _ = ctx.domain_tx.send(DomainNotifyMessage {
                channel: channel.to_string(),
                payload,
            });
        }
    }

    pub fn schema_type_epoch(&self) -> &SchemaTypeEpochHandle {
        &self.schema_type_epoch
    }

    pub async fn latest_epoch(&self, principal_id: Uuid) -> Option<i64> {
        self.epochs.read().await.get(&principal_id).copied()
    }

    pub fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(Uuid, i64)> {
        self.eviction_tx.subscribe()
    }

    pub fn subscribe_domain_events(&self) -> broadcast::Receiver<DomainNotifyMessage> {
        self.domain_tx.subscribe()
    }

    pub fn subscribe_outbox_ready(&self) -> broadcast::Receiver<String> {
        self.outbox_tx.subscribe()
    }
}

async fn select_listener_candidate<T, F, Fut>(
    order: &[usize],
    mut try_candidate: F,
) -> Result<(usize, T), String>
where
    F: FnMut(usize) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut last_err: Option<String> = None;
    for &idx in order {
        match try_candidate(idx).await {
            Ok(val) => return Ok((idx, val)),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| "no writable primary candidate available".to_string()))
}

/// Outbox FIFO dispatcher running under the `pgaaf_outbox_worker` least-privilege role (`0517` q4).
pub struct OutboxFifoWorker;

#[derive(Debug, Clone)]
pub struct DispatchedIntent {
    pub outbox_seq: i64,
    pub aggregate_key: String,
    pub intent_type: String,
    pub payload_json: Value,
    /// Enqueue-to-dispatch age in seconds (`clock_timestamp() - created_at`) when readable.
    pub enqueue_lag_secs: Option<f64>,
}

fn parse_outbox_state(status: &str) -> Option<OutboxState> {
    match status {
        "pending" => Some(OutboxState::Pending),
        "in_flight" => Some(OutboxState::InFlight),
        "dead_letter" => Some(OutboxState::Dlq),
        _ => None,
    }
}

fn is_undefined_function_sqlstate(code: Option<&str>) -> bool {
    code == Some("42883")
}

fn is_undefined_function_error(err: &tokio_postgres::Error) -> bool {
    is_undefined_function_sqlstate(err.as_db_error().map(|db| db.code().code()))
}

impl OutboxFifoWorker {
    /// Claims up to `batch_size` strict-FIFO/relaxed outbox rows and acks each with its lease token.
    pub async fn run_once(
        worker_client: &Client,
        batch_size: i32,
        lease_ms: i32,
    ) -> Result<Vec<DispatchedIntent>, String> {
        let rows = worker_client
            .query(
                "SELECT outbox_seq, lease_token, aggregate_key, intent_type, payload_json \
                 FROM runtime.outbox_claim($1, $2)",
                &[&batch_size, &lease_ms],
            )
            .await
            .map_err(|e| format!("outbox_claim failed: {e}"))?;

        let lag_by_seq = if rows.is_empty() {
            HashMap::new()
        } else {
            let claimed_seqs: Vec<i64> = rows.iter().map(|r| r.get::<_, i64>(0)).collect();
            let seq_slice: &[i64] = &claimed_seqs;
            match worker_client
                .query(
                    "SELECT seq, lag_seconds FROM runtime.outbox_claimed_ages($1)",
                    &[&seq_slice],
                )
                .await
            {
                Ok(lag_rows) => lag_rows
                    .into_iter()
                    .map(|r| (r.get::<_, i64>(0), r.get::<_, f64>(1)))
                    .collect::<HashMap<i64, f64>>(),
                Err(err) if is_undefined_function_error(&err) => HashMap::new(),
                Err(err) => {
                    eprintln!("outbox_claimed_ages failed during run_once: {err}");
                    HashMap::new()
                }
            }
        };

        let mut dispatched = Vec::with_capacity(rows.len());
        for row in rows {
            let outbox_seq: i64 = row.get(0);
            let lease_token: Uuid = row.get(1);
            let aggregate_key: String = row.get(2);
            let intent_type: String = row.get(3);
            let payload_json: Value = row.get(4);
            let enqueue_lag_secs = lag_by_seq.get(&outbox_seq).copied();

            let acked: bool = worker_client
                .query_one(
                    "SELECT runtime.outbox_ack($1, $2)",
                    &[&outbox_seq, &lease_token],
                )
                .await
                .map_err(|e| format!("outbox_ack failed for seq {outbox_seq}: {e}"))?
                .get(0);

            if acked {
                dispatched.push(DispatchedIntent {
                    outbox_seq,
                    aggregate_key,
                    intent_type,
                    payload_json,
                    enqueue_lag_secs,
                });
            }
        }
        Ok(dispatched)
    }

    /// Samples `runtime.outbox` rows in `pending`, `in_flight`, and `dead_letter` states via
    /// `runtime.outbox_lag_snapshot($1)` and records their real enqueue lag into `telemetry`.
    pub async fn sample_lag_metrics(
        client: &Client,
        telemetry: &TelemetrySink,
        limit: i32,
    ) -> Result<usize, String> {
        let effective_limit = limit.max(1);
        let rows = match client
            .query(
                "SELECT status, app_db, lag_seconds \
                 FROM runtime.outbox_lag_snapshot($1)",
                &[&effective_limit],
            )
            .await
        {
            Ok(rows) => rows,
            Err(err) if is_undefined_function_error(&err) => return Ok(0),
            Err(err) => return Err(format!("sample outbox lag metrics failed: {err}")),
        };

        let mut recorded = 0usize;
        for row in rows {
            let status: String = row.get(0);
            let app_db: String = row.get(1);
            let lag_secs: f64 = row.get(2);
            if let Some(state) = parse_outbox_state(&status) {
                Self::record_lag_sample(telemetry, "", &app_db, state, lag_secs);
                recorded += 1;
            }
        }
        Ok(recorded)
    }

    /// Records a single outbox lag sample (including `OutboxState::Dlq`) into `telemetry`,
    /// preferring a whitelisted `app_db` label from `intent_type` before `aggregate_key`.
    pub fn record_lag_sample(
        telemetry: &TelemetrySink,
        intent_type: &str,
        aggregate_key: &str,
        state: OutboxState,
        lag_secs: f64,
    ) {
        let app_db = if telemetry.is_allowed_app_db(intent_type) {
            intent_type
        } else {
            aggregate_key
        };
        telemetry.record_outbox_lag(app_db, state, lag_secs);
    }

    /// Records a dead-letter (`dlq`) outbox lag sample into `telemetry`.
    pub fn record_dlq(
        telemetry: &TelemetrySink,
        intent_type: &str,
        aggregate_key: &str,
        lag_secs: f64,
    ) {
        Self::record_lag_sample(telemetry, intent_type, aggregate_key, OutboxState::Dlq, lag_secs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_probe_order_wraps_from_active_index() {
        assert!(candidate_probe_order(0, 0).is_empty());
        assert_eq!(candidate_probe_order(1, 0), vec![0]);
        assert_eq!(candidate_probe_order(3, 0), vec![0, 1, 2]);
        assert_eq!(candidate_probe_order(3, 1), vec![1, 2, 0]);
        assert_eq!(candidate_probe_order(3, 2), vec![2, 0, 1]);
    }

    #[tokio::test]
    async fn start_with_candidates_rejects_empty_and_non_tls_remote_dsns() {
        let epoch = SchemaTypeEpochHandle::new();
        let sink = Arc::new(TelemetrySink::new());

        assert!(
            PolicyEpochCoordinator::start_with_candidates(
                &[],
                epoch.clone(),
                Arc::clone(&sink),
                DEFAULT_NOTIFY_QUEUE_POLL_INTERVAL,
            )
            .await
            .is_err()
        );

        let err = PolicyEpochCoordinator::start_with_candidates(
            &[
                "postgres://u:p@127.0.0.1:5432/db".to_string(),
                "postgres://u:p@db.prod.internal:5432/db".to_string(),
            ],
            epoch,
            sink,
            DEFAULT_NOTIFY_QUEUE_POLL_INTERVAL,
        )
        .await
        .err()
        .expect("non-loopback candidate without verify-full must fail closed");
        assert!(err.contains("sslmode=verify-full"));
    }

    #[test]
    fn outbox_state_mapping_and_dlq_lag_recording_emit_prometheus_series() {
        assert_eq!(parse_outbox_state("pending"), Some(OutboxState::Pending));
        assert_eq!(parse_outbox_state("in_flight"), Some(OutboxState::InFlight));
        assert_eq!(parse_outbox_state("dead_letter"), Some(OutboxState::Dlq));
        assert_eq!(parse_outbox_state("delivered"), None);

        let sink = TelemetrySink::with_allowed_app_dbs(["desk"]);
        OutboxFifoWorker::record_lag_sample(&sink, "desk", "agg-1", OutboxState::InFlight, 1.25);
        OutboxFifoWorker::record_dlq(&sink, "desk", "agg-2", 12.5);

        let prom = sink.render_prometheus();
        assert!(prom.contains("pgaaf_outbox_lag_seconds_count{app_db=\"desk\",state=\"in_flight\"} 1"));
        assert!(prom.contains("pgaaf_outbox_lag_seconds_count{app_db=\"desk\",state=\"dlq\"} 1"));
    }

    #[test]
    fn undefined_function_sqlstate_detection_matches_only_42883() {
        assert!(is_undefined_function_sqlstate(Some("42883")));
        assert!(!is_undefined_function_sqlstate(Some("42501")));
        assert!(!is_undefined_function_sqlstate(None));
    }

    #[tokio::test]
    async fn listener_candidate_selection_falls_through_on_setup_failure() {
        let order = candidate_probe_order(3, 0);
        let mut attempted = Vec::new();
        let (selected_idx, label) = select_listener_candidate(&order, |idx| {
            attempted.push(idx);
            async move {
                match idx {
                    0 => Err("primary candidate index 0 LISTEN setup failed: read-only".to_string()),
                    1 => Ok("candidate-1-ready"),
                    _ => unreachable!("should stop once candidate 1 completes LISTEN setup"),
                }
            }
        })
        .await
        .expect("should fall through to candidate 1 after candidate 0 setup failure");

        assert_eq!(selected_idx, 1);
        assert_eq!(label, "candidate-1-ready");
        assert_eq!(attempted, vec![0, 1]);

        // When all candidates fail setup, returns the last error.
        let err = select_listener_candidate::<(), _, _>(&order, |idx| async move {
            Err(format!("candidate {idx} LISTEN setup failed"))
        })
        .await
        .expect_err("all failing candidates must return error");
        assert_eq!(err, "candidate 2 LISTEN setup failed");
    }
}
