use crate::{
    SchemaTypeEpochHandle, TelemetrySink, build_rustls_connector, check_dsn_tls, dsn_requires_tls,
    normalize_pg_dsn_for_rustls,
};
use futures_util::future::poll_fn;
use pgaaf_core_axioms::PgLsn;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{RwLock, broadcast};
use tokio_postgres::{AsyncMessage, Client, NoTls};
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
        check_dsn_tls(listen_dsn)?;

        let epochs = Arc::new(RwLock::new(HashMap::new()));
        let (eviction_tx, _) = broadcast::channel(256);
        let (domain_tx, _) = broadcast::channel(256);
        let (outbox_tx, _) = broadcast::channel(64);

        let dsn_owned = listen_dsn.to_string();
        let epochs_bg = epochs.clone();
        let schema_epoch_bg = schema_type_epoch.clone();
        let eviction_bg = eviction_tx.clone();
        let domain_bg = domain_tx.clone();
        let outbox_bg = outbox_tx.clone();
        let telemetry_bg = telemetry_sink.clone();
        let poll_interval = queue_poll_interval.max(Duration::from_millis(50));

        // Establish the initial listener connection synchronously so startup fails fast on bad DSN.
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
        tokio::spawn(async move {
            let mut ready_tx = Some(ready_tx);
            let mut backoff_secs: u64 = 1;

            loop {
                let conn_result = Self::connect_and_listen(
                    &dsn_owned,
                    &epochs_bg,
                    &schema_epoch_bg,
                    &eviction_bg,
                    &domain_bg,
                    &outbox_bg,
                    &telemetry_bg,
                    poll_interval,
                    &mut ready_tx,
                )
                .await;

                match conn_result {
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
                if Arc::strong_count(&epochs_bg) <= 1
                    && eviction_bg.receiver_count() == 0
                    && domain_bg.receiver_count() == 0
                    && outbox_bg.receiver_count() == 0
                {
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

    async fn poll_notify_queue_usage(client: &Client, telemetry: &TelemetrySink) {
        if let Ok(row) = client
            .query_one(
                "SELECT pg_catalog.pg_notification_queue_usage()::float8",
                &[],
            )
            .await
        {
            let ratio: f64 = row.get(0);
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
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_listen_loop(
        client: Client,
        mut msg_rx: tokio::sync::mpsc::UnboundedReceiver<(String, String)>,
        driver: tokio::task::JoinHandle<()>,
        epochs: &Arc<RwLock<HashMap<Uuid, i64>>>,
        schema_type_epoch: &SchemaTypeEpochHandle,
        eviction_tx: &broadcast::Sender<(Uuid, i64)>,
        domain_tx: &broadcast::Sender<DomainNotifyMessage>,
        outbox_tx: &broadcast::Sender<String>,
        telemetry: &TelemetrySink,
        poll_interval: Duration,
        ready_tx: &mut Option<tokio::sync::oneshot::Sender<Result<(), String>>>,
    ) -> Result<(), String> {
        client
            .batch_execute(LISTEN_SETUP_SQL)
            .await
            .map_err(|e| format!("LISTEN setup failed: {e}"))?;
        let _ = schema_type_epoch.hydrate_from_client(&client).await;
        Self::poll_notify_queue_usage(&client, telemetry).await;
        if let Some(tx) = ready_tx.take() {
            let _ = tx.send(Ok(()));
        }

        let mut ticker = tokio::time::interval(poll_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;

        loop {
            tokio::select! {
                msg = msg_rx.recv() => {
                    let Some((ch, payload)) = msg else {
                        break;
                    };
                    Self::dispatch_notification(
                        &ch,
                        &payload,
                        epochs,
                        schema_type_epoch,
                        eviction_tx,
                        domain_tx,
                        outbox_tx,
                    )
                    .await;
                }
                _ = ticker.tick() => {
                    if Arc::strong_count(epochs) <= 1
                        && eviction_tx.receiver_count() == 0
                        && domain_tx.receiver_count() == 0
                        && outbox_tx.receiver_count() == 0
                    {
                        break;
                    }
                    Self::poll_notify_queue_usage(&client, telemetry).await;
                }
            }
        }
        drop(client);
        let _ = driver.await;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn connect_and_listen(
        listen_dsn: &str,
        epochs: &Arc<RwLock<HashMap<Uuid, i64>>>,
        schema_type_epoch: &SchemaTypeEpochHandle,
        eviction_tx: &broadcast::Sender<(Uuid, i64)>,
        domain_tx: &broadcast::Sender<DomainNotifyMessage>,
        outbox_tx: &broadcast::Sender<String>,
        telemetry: &TelemetrySink,
        poll_interval: Duration,
        ready_tx: &mut Option<tokio::sync::oneshot::Sender<Result<(), String>>>,
    ) -> Result<(), String> {
        if dsn_requires_tls(listen_dsn) {
            let tls = build_rustls_connector(listen_dsn)?;
            let normalized = normalize_pg_dsn_for_rustls(listen_dsn);
            let (client, mut conn) = tokio_postgres::connect(&normalized, tls)
                .await
                .map_err(|e| format!("TLS listener connect failed: {e}"))?;
            let (msg_tx, msg_rx) = tokio::sync::mpsc::unbounded_channel::<(String, String)>();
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
            Self::run_listen_loop(
                client,
                msg_rx,
                driver,
                epochs,
                schema_type_epoch,
                eviction_tx,
                domain_tx,
                outbox_tx,
                telemetry,
                poll_interval,
                ready_tx,
            )
            .await
        } else {
            let (client, mut conn) = tokio_postgres::connect(listen_dsn, NoTls)
                .await
                .map_err(|e| format!("listener connect failed: {e}"))?;
            let (msg_tx, msg_rx) = tokio::sync::mpsc::unbounded_channel::<(String, String)>();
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
            Self::run_listen_loop(
                client,
                msg_rx,
                driver,
                epochs,
                schema_type_epoch,
                eviction_tx,
                domain_tx,
                outbox_tx,
                telemetry,
                poll_interval,
                ready_tx,
            )
            .await
        }
    }

    async fn dispatch_notification(
        channel: &str,
        raw: &str,
        epochs: &Arc<RwLock<HashMap<Uuid, i64>>>,
        schema_type_epoch: &SchemaTypeEpochHandle,
        eviction_tx: &broadcast::Sender<(Uuid, i64)>,
        domain_tx: &broadcast::Sender<DomainNotifyMessage>,
        outbox_tx: &broadcast::Sender<String>,
    ) {
        if channel == "pgaaf_policy_epoch" {
            if let Ok(val) = serde_json::from_str::<Value>(raw)
                && let (Some(pid_str), Some(epoch)) = (
                    val.get("principal_id").and_then(Value::as_str),
                    val.get("policy_epoch").and_then(Value::as_i64),
                )
                && let Ok(pid) = Uuid::parse_str(pid_str)
            {
                epochs.write().await.insert(pid, epoch);
                let _ = eviction_tx.send((pid, epoch));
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
                schema_type_epoch.advance(epoch, ddl_tli as i32, ddl_lsn);
            }
        } else if channel == "pgaaf_outbox_ready" {
            let _ = outbox_tx.send(raw.to_string());
        } else {
            let payload = serde_json::from_str::<Value>(raw)
                .unwrap_or_else(|_| Value::String(raw.to_string()));
            let _ = domain_tx.send(DomainNotifyMessage {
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

/// Outbox FIFO dispatcher running under the `pgaaf_outbox_worker` least-privilege role (`0517` q4).
pub struct OutboxFifoWorker;

#[derive(Debug, Clone)]
pub struct DispatchedIntent {
    pub outbox_seq: i64,
    pub aggregate_key: String,
    pub intent_type: String,
    pub payload_json: Value,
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

        let mut dispatched = Vec::with_capacity(rows.len());
        for row in rows {
            let outbox_seq: i64 = row.get(0);
            let lease_token: Uuid = row.get(1);
            let aggregate_key: String = row.get(2);
            let intent_type: String = row.get(3);
            let payload_json: Value = row.get(4);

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
                });
            }
        }
        Ok(dispatched)
    }
}
