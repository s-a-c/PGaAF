#![forbid(unsafe_code)]

pub use deadpool_postgres;
pub use deadpool_postgres::tokio_postgres;

use deadpool_postgres::{Manager, ManagerConfig, Object, Pool, PoolConfig, RecyclingMethod};
use futures_util::future::poll_fn;
use pgaaf_core_axioms::{CausalToken, PgLsn, ReadRoute};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::{RwLock, Semaphore, broadcast};
use tokio_postgres::{AsyncMessage, Client, Config as PgConfig, NoTls, SimpleQueryMessage};
use uuid::Uuid;

/// Returns a `deadpool-postgres` recycling policy that always resets session state (`RESET ALL`).
pub fn clean_recycling_method() -> RecyclingMethod {
    RecyclingMethod::Clean
}

/// Returns a `deadpool-postgres` manager configuration pinned to `RecyclingMethod::Clean`.
pub fn clean_manager_config() -> ManagerConfig {
    ManagerConfig {
        recycling_method: clean_recycling_method(),
    }
}

/// Returns a `deadpool-postgres` pool sizing configuration with the requested `max_size`.
pub fn clean_pool_config(max_size: usize) -> PoolConfig {
    PoolConfig::new(max_size)
}

/// Formats a PG 19 top-level `WAIT FOR LSN` statement from a validated `PgLsn`.
/// Uses `NO_THROW` so callers inspect the returned status row rather than catching a timeout error.
pub fn format_wait_for_lsn(lsn: PgLsn, timeout_ms: u32) -> String {
    format!(
        "WAIT FOR LSN '{}' WITH (TIMEOUT '{}ms', NO_THROW)",
        lsn.as_pg_literal(),
        timeout_ms
    )
}

/// Formats a W3C `traceparent` into a PG `application_name` capped at 61 bytes (`NAMEDATALEN - 3`).
pub fn format_application_name(traceparent: &str) -> String {
    let prefix = "pgaaf:";
    let max_total = 61usize;
    let available = max_total.saturating_sub(prefix.len());
    let sanitized: String = traceparent
        .bytes()
        .filter(|b| b.is_ascii_graphic() && *b != b'\'' && *b != b'\\')
        .take(available)
        .map(char::from)
        .collect();
    format!("{prefix}{sanitized}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaHashError {
    QueryFailed(String),
    MissingMigration {
        schema: String,
    },
    HashMismatch {
        schema: String,
        expected: String,
        actual: String,
    },
}

impl fmt::Display for SchemaHashError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::QueryFailed(msg) => write!(f, "schema hash query failed: {msg}"),
            Self::MissingMigration { schema } => {
                write!(
                    f,
                    "no applied FormaPackage recorded in runtime.schema_migrations for schema `{schema}`"
                )
            }
            Self::HashMismatch {
                schema,
                expected,
                actual,
            } => write!(
                f,
                "FORMA_IR_SHA256 mismatch for schema `{schema}`: binary expects {expected}, database has {actual}"
            ),
        }
    }
}

impl std::error::Error for SchemaHashError {}

/// Enforces `sslmode=verify-full` on all non-loopback PostgreSQL DSNs (`0502` §4.2).
pub fn check_dsn_tls(dsn: &str) -> Result<(), String> {
    let is_loopback = dsn.contains("@127.0.0.1:")
        || dsn.contains("@localhost:")
        || dsn.contains("@[::1]:");
    if !is_loopback && !dsn.contains("sslmode=verify-full") {
        return Err(
            "non-loopback PostgreSQL DSN must enforce sslmode=verify-full (A2 / 0502 §4.2)"
                .to_string(),
        );
    }
    Ok(())
}

/// Connects to PostgreSQL 19 through `crates/strata`, enforcing `sslmode=verify-full` on all
/// non-loopback hosts while permitting `NoTls` on local loopback (`127.0.0.1` / `localhost`) harnesses (`0502` §4.2).
pub async fn connect_checked(dsn: &str) -> Result<Client, String> {
    check_dsn_tls(dsn)?;
    let (client, connection) = tokio_postgres::connect(dsn, NoTls)
        .await
        .map_err(|e| format!("connect failed: {e}"))?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    Ok(client)
}

/// Builds a `deadpool-postgres` pool pinned to `RecyclingMethod::Clean`.
pub fn build_pool(dsn: &str, max_size: usize) -> Result<Pool, String> {
    check_dsn_tls(dsn)?;
    let pg_cfg = PgConfig::from_str(dsn).map_err(|e| format!("invalid PostgreSQL DSN: {e}"))?;
    let mgr = Manager::from_config(pg_cfg, NoTls, clean_manager_config());
    Pool::builder(mgr)
        .max_size(max_size)
        .build()
        .map_err(|e| format!("failed to build PostgreSQL pool: {e}"))
}

/// Gateway startup hash handshake (`0508` §4.2): fails closed if `runtime.schema_migrations`
/// does not match the compiled `FORMA_IR_SHA256` embedded in the Rust decision crate.
pub async fn verify_schema_hash(
    client: &Client,
    schema_name: &str,
    expected_sha256: &str,
) -> Result<(), SchemaHashError> {
    let row = client
        .query_opt(
            "SELECT pg_catalog.btrim(package_sha256) \
             FROM runtime.schema_migrations \
             WHERE schema_name = $1 \
             ORDER BY migration_seq DESC \
             LIMIT 1",
            &[&schema_name],
        )
        .await
        .map_err(|e| SchemaHashError::QueryFailed(e.to_string()))?;

    let Some(row) = row else {
        return Err(SchemaHashError::MissingMigration {
            schema: schema_name.to_string(),
        });
    };

    let actual: String = row.get(0);
    if actual != expected_sha256 {
        return Err(SchemaHashError::HashMismatch {
            schema: schema_name.to_string(),
            expected: expected_sha256.to_string(),
            actual,
        });
    }

    Ok(())
}

/// Reads the current primary `(timeline_id, pg_current_wal_lsn)` commit token.
pub async fn current_commit_token(client: &Client) -> Result<CausalToken, String> {
    let row = client
        .query_one(
            "SELECT pg_current_wal_lsn()::text, timeline_id FROM pg_control_checkpoint()",
            &[],
        )
        .await
        .map_err(|e| format!("failed to query primary commit token: {e}"))?;
    let lsn_str: String = row.get(0);
    let tli: i32 = row.get(1);
    let lsn = PgLsn::parse(&lsn_str).map_err(|e| format!("invalid primary LSN: {e}"))?;
    Ok(CausalToken {
        timeline_id: tli as u32,
        lsn,
    })
}

/// Reads the observed `(timeline_id, replay_or_current_lsn)` token on either primary or standby.
pub async fn current_observed_token(client: &Client) -> Result<CausalToken, String> {
    let row = client
        .query_one(
            "SELECT CASE WHEN pg_is_in_recovery() THEN pg_last_wal_replay_lsn()::text \
                         ELSE pg_current_wal_lsn()::text END, \
                    timeline_id \
             FROM pg_control_checkpoint()",
            &[],
        )
        .await
        .map_err(|e| format!("failed to query observed token: {e}"))?;
    let lsn_str: Option<String> = row.get(0);
    let tli: i32 = row.get(1);
    let lsn_raw = lsn_str.unwrap_or_else(|| "0/0".to_string());
    let lsn = PgLsn::parse(&lsn_raw).map_err(|e| format!("invalid observed LSN: {e}"))?;
    Ok(CausalToken {
        timeline_id: tli as u32,
        lsn,
    })
}

/// Causal read router with semaphore-bounded standby `WAIT FOR LSN` and timeline fencing (`0319`).
#[derive(Clone)]
pub struct CausalReadRouter {
    primary_pool: Pool,
    standby_pool: Option<Pool>,
    standby_wait_sem: Arc<Semaphore>,
    standby_timeout_ms: u32,
}

impl CausalReadRouter {
    pub fn new(
        primary_dsn: &str,
        standby_dsn: Option<&str>,
        pool_size: usize,
        max_standby_waiters: usize,
        standby_timeout_ms: u32,
    ) -> Result<Self, String> {
        let primary_pool = build_pool(primary_dsn, pool_size)?;
        let standby_pool = match standby_dsn {
            Some(dsn) => Some(build_pool(dsn, pool_size)?),
            None => None,
        };
        let capped_waiters = max_standby_waiters.min((pool_size / 2).max(1)).max(1);
        Ok(Self {
            primary_pool,
            standby_pool,
            standby_wait_sem: Arc::new(Semaphore::new(capped_waiters)),
            standby_timeout_ms,
        })
    }

    pub async fn primary(&self) -> Result<Object, String> {
        self.primary_pool
            .get()
            .await
            .map_err(|e| format!("primary pool error: {e}"))
    }

    /// Acquires a pooled connection for a read query, honoring optional `(TLI, LSN)` causality.
    pub async fn acquire_read_connection(
        &self,
        after: Option<CausalToken>,
    ) -> Result<(Object, String), String> {
        let Some(standby_pool) = &self.standby_pool else {
            return Ok((self.primary().await?, "primary_only".to_string()));
        };

        let Some(token) = after else {
            let conn = standby_pool
                .get()
                .await
                .map_err(|e| format!("standby pool error: {e}"))?;
            return Ok((conn, "standby_default".to_string()));
        };

        let permit = match self.standby_wait_sem.clone().try_acquire_owned() {
            Ok(p) => p,
            Err(_) => {
                return Ok((
                    self.primary().await?,
                    "primary_breaker_fallback".to_string(),
                ));
            }
        };

        let standby = match standby_pool.get().await {
            Ok(c) => c,
            Err(_) => {
                drop(permit);
                return Ok((
                    self.primary().await?,
                    "primary_standby_unavailable".to_string(),
                ));
            }
        };

        let tli_row = standby
            .query_one("SELECT timeline_id FROM pg_control_checkpoint()", &[])
            .await;
        let standby_tli = match tli_row {
            Ok(r) => r.get::<_, i32>(0) as u32,
            Err(_) => {
                drop(standby);
                drop(permit);
                return Ok((
                    self.primary().await?,
                    "primary_failover_fallback".to_string(),
                ));
            }
        };

        match token.route_standby_or_primary(standby_tli) {
            ReadRoute::PrimaryFailoverFallback => {
                drop(standby);
                drop(permit);
                Ok((
                    self.primary().await?,
                    "primary_failover_fallback".to_string(),
                ))
            }
            ReadRoute::StandbyWaitForLsn => {
                let wait_sql = format_wait_for_lsn(token.lsn, self.standby_timeout_ms);
                let wait_res = standby.simple_query(&wait_sql).await;
                drop(permit);
                let reached = match wait_res {
                    Ok(msgs) => msgs.into_iter().any(|m| match m {
                        SimpleQueryMessage::Row(row) => {
                            row.get(0).is_some_and(|s| s.eq_ignore_ascii_case("success"))
                        }
                        _ => false,
                    }),
                    Err(_) => false,
                };
                if reached {
                    Ok((standby, "standby_wait_for_lsn".to_string()))
                } else {
                    drop(standby);
                    Ok((
                        self.primary().await?,
                        "primary_timeout_fallback".to_string(),
                    ))
                }
            }
        }
    }
}

/// Domain `LISTEN/NOTIFY` message delivered by `PolicyEpochCoordinator`.
#[derive(Debug, Clone)]
pub struct DomainNotifyMessage {
    pub channel: String,
    pub payload: Value,
}

/// Coordinates `LISTEN pgaaf_policy_epoch`, domain event wakeups, and outbox notifications.
#[derive(Clone)]
pub struct PolicyEpochCoordinator {
    epochs: Arc<RwLock<HashMap<Uuid, i64>>>,
    eviction_tx: broadcast::Sender<(Uuid, i64)>,
    domain_tx: broadcast::Sender<DomainNotifyMessage>,
    outbox_tx: broadcast::Sender<String>,
}

impl PolicyEpochCoordinator {
    pub async fn start(listen_dsn: &str) -> Result<Self, String> {
        check_dsn_tls(listen_dsn)?;
        let (client, mut conn) = tokio_postgres::connect(listen_dsn, NoTls)
            .await
            .map_err(|e| format!("listener connect failed: {e}"))?;

        let epochs = Arc::new(RwLock::new(HashMap::new()));
        let (eviction_tx, _) = broadcast::channel(256);
        let (domain_tx, _) = broadcast::channel(256);
        let (outbox_tx, _) = broadcast::channel(64);

        let epochs_bg = epochs.clone();
        let eviction_bg = eviction_tx.clone();
        let domain_bg = domain_tx.clone();
        let outbox_bg = outbox_tx.clone();

        tokio::spawn(async move {
            loop {
                match poll_fn(|cx| conn.poll_message(cx)).await {
                    Some(Ok(AsyncMessage::Notification(n))) => {
                        let channel = n.channel().to_string();
                        let raw = n.payload();
                        if channel == "pgaaf_policy_epoch" {
                            if let Ok(val) = serde_json::from_str::<Value>(raw)
                                && let (Some(pid_str), Some(epoch)) = (
                                    val.get("principal_id").and_then(Value::as_str),
                                    val.get("policy_epoch").and_then(Value::as_i64),
                                )
                                && let Ok(pid) = Uuid::parse_str(pid_str)
                            {
                                epochs_bg.write().await.insert(pid, epoch);
                                let _ = eviction_bg.send((pid, epoch));
                            }
                        } else if channel == "pgaaf_outbox_ready" {
                            let _ = outbox_bg.send(raw.to_string());
                        } else {
                            let payload = serde_json::from_str::<Value>(raw)
                                .unwrap_or_else(|_| Value::String(raw.to_string()));
                            let _ = domain_bg.send(DomainNotifyMessage { channel, payload });
                        }
                    }
                    Some(Ok(_)) => {}
                    _ => break,
                }
            }
        });

        client
            .batch_execute(
                "SET SESSION idle_in_transaction_session_timeout = '5s'; \
                 LISTEN pgaaf_policy_epoch; \
                 LISTEN pgaaf_work_item_created; \
                 LISTEN pgaaf_work_item_assigned; \
                 LISTEN pgaaf_outbox_ready;",
            )
            .await
            .map_err(|e| format!("LISTEN setup failed: {e}"))?;

        // Keep the listener client alive in a detached task that drops only when all senders close.
        tokio::spawn(async move {
            let _keep_alive = client;
            std::future::pending::<()>().await;
        });

        Ok(Self {
            epochs,
            eviction_tx,
            domain_tx,
            outbox_tx,
        })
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
