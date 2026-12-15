#![forbid(unsafe_code)]

pub use deadpool_postgres;
pub use deadpool_postgres::tokio_postgres;

use deadpool_postgres::{Manager, ManagerConfig, Object, Pool, PoolConfig, RecyclingMethod};
use futures_util::future::poll_fn;
use pgaaf_core_axioms::{CausalToken, PgLsn, ReadRoute};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::{RwLock, Semaphore, broadcast};
use tokio_postgres::{AsyncMessage, Client, Config as PgConfig, NoTls, SimpleQueryMessage};
use tokio_postgres_rustls::MakeRustlsConnect;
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

fn is_loopback_dsn(dsn: &str) -> bool {
    dsn.contains("@127.0.0.1:") || dsn.contains("@localhost:") || dsn.contains("@[::1]:")
}

/// Returns `true` when the DSN requires TLS (any non-loopback host or explicit `sslmode=verify-full`/`require`).
pub fn dsn_requires_tls(dsn: &str) -> bool {
    !is_loopback_dsn(dsn)
        || dsn.contains("sslmode=verify-full")
        || dsn.contains("sslmode=require")
        || dsn.contains("sslmode=verify-ca")
}

fn dsn_query_param<'a>(dsn: &'a str, key: &str) -> Option<&'a str> {
    let query = dsn.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
            && !v.is_empty()
        {
            return Some(v);
        }
    }
    None
}

fn normalize_pg_dsn_for_rustls(dsn: &str) -> String {
    let Some((base, query)) = dsn.split_once('?') else {
        return dsn.to_string();
    };
    let params: Vec<String> = query
        .split('&')
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            match k {
                "sslrootcert" | "sslcert" | "sslkey" => None,
                "sslmode" if v == "verify-full" || v == "verify-ca" => {
                    Some("sslmode=require".to_string())
                }
                _ => Some(pair.to_string()),
            }
        })
        .collect();
    if params.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", params.join("&"))
    }
}

/// Builds a pure-Rust `MakeRustlsConnect` configured for `sslmode=verify-full` and optional mTLS
/// client certificates (`sslrootcert`/`PGSSLROOTCERT`, `sslcert`/`PGSSLCERT`, `sslkey`/`PGSSLKEY`).
#[allow(deprecated)]
pub fn build_rustls_connector(dsn: &str) -> Result<MakeRustlsConnect, String> {
    let mut roots = RootCertStore::empty();
    let root_cert_path = dsn_query_param(dsn, "sslrootcert")
        .map(str::to_string)
        .or_else(|| std::env::var("PGSSLROOTCERT").ok().filter(|s| !s.is_empty()));

    if let Some(path) = root_cert_path {
        let iter = CertificateDer::pem_file_iter(&path)
            .map_err(|e| format!("failed to read sslrootcert `{path}`: {e}"))?;
        let mut added = 0usize;
        for cert in iter {
            let cert = cert.map_err(|e| format!("invalid PEM cert in `{path}`: {e}"))?;
            roots
                .add(cert)
                .map_err(|e| format!("failed to add root cert from `{path}`: {e}"))?;
            added += 1;
        }
        if added == 0 {
            return Err(format!("sslrootcert `{path}` contained zero certificates"));
        }
    } else {
        let native = rustls_native_certs::load_native_certs();
        for cert in native.certs {
            let _ = roots.add(cert);
        }
        if roots.is_empty() {
            return Err(
                "no root CA certificates found; supply sslrootcert=<path> or PGSSLROOTCERT"
                    .to_string(),
            );
        }
    }

    let builder = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| format!("failed to configure rustls protocol versions: {e}"))?
    .with_root_certificates(roots);

    let client_cert_path = dsn_query_param(dsn, "sslcert")
        .map(str::to_string)
        .or_else(|| std::env::var("PGSSLCERT").ok().filter(|s| !s.is_empty()));
    let client_key_path = dsn_query_param(dsn, "sslkey")
        .map(str::to_string)
        .or_else(|| std::env::var("PGSSLKEY").ok().filter(|s| !s.is_empty()));

    let config = match (client_cert_path, client_key_path) {
        (Some(cert_path), Some(key_path)) => {
            let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(&cert_path)
                .map_err(|e| format!("failed to read sslcert `{cert_path}`: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("invalid PEM client cert `{cert_path}`: {e}"))?;
            let key = PrivateKeyDer::from_pem_file(&key_path)
                .map_err(|e| format!("failed to read sslkey `{key_path}`: {e}"))?;
            builder
                .with_client_auth_cert(certs, key)
                .map_err(|e| format!("failed to configure mTLS client auth: {e}"))?
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(
                "mTLS requires both sslcert/PGSSLCERT and sslkey/PGSSLKEY to be set".to_string(),
            );
        }
        (None, None) => builder.with_no_client_auth(),
    };

    Ok(MakeRustlsConnect::new(config))
}

/// Enforces `sslmode=verify-full` on all non-loopback PostgreSQL DSNs (`0502` §4.2).
pub fn check_dsn_tls(dsn: &str) -> Result<(), String> {
    if !is_loopback_dsn(dsn) && !dsn.contains("sslmode=verify-full") {
        return Err(
            "non-loopback PostgreSQL DSN must enforce sslmode=verify-full (A2 / 0502 §4.2)"
                .to_string(),
        );
    }
    Ok(())
}

/// Connects to PostgreSQL 19 through `crates/strata`, using pure-Rust `rustls` (`sslmode=verify-full`
/// and optional mTLS) on non-loopback or TLS-enabled DSNs while permitting `NoTls` only on local
/// loopback (`127.0.0.1` / `localhost`) harnesses (`0502` §4.2, `0520` §4.1).
pub async fn connect_checked(dsn: &str) -> Result<Client, String> {
    check_dsn_tls(dsn)?;
    if dsn_requires_tls(dsn) {
        let tls = build_rustls_connector(dsn)?;
        let normalized = normalize_pg_dsn_for_rustls(dsn);
        let (client, connection) = tokio_postgres::connect(&normalized, tls)
            .await
            .map_err(|e| format!("TLS connect failed: {e}"))?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok(client)
    } else {
        let (client, connection) = tokio_postgres::connect(dsn, NoTls)
            .await
            .map_err(|e| format!("connect failed: {e}"))?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok(client)
    }
}

/// Builds a `deadpool-postgres` pool pinned to `RecyclingMethod::Clean` with pure-Rust TLS/mTLS
/// on non-loopback or TLS-enabled DSNs (`0520` §4.1).
pub fn build_pool(dsn: &str, max_size: usize) -> Result<Pool, String> {
    check_dsn_tls(dsn)?;
    if dsn_requires_tls(dsn) {
        let tls = build_rustls_connector(dsn)?;
        let normalized = normalize_pg_dsn_for_rustls(dsn);
        let pg_cfg =
            PgConfig::from_str(&normalized).map_err(|e| format!("invalid PostgreSQL DSN: {e}"))?;
        let mgr = Manager::from_config(pg_cfg, tls, clean_manager_config());
        Pool::builder(mgr)
            .max_size(max_size)
            .build()
            .map_err(|e| format!("failed to build TLS PostgreSQL pool: {e}"))
    } else {
        let pg_cfg = PgConfig::from_str(dsn).map_err(|e| format!("invalid PostgreSQL DSN: {e}"))?;
        let mgr = Manager::from_config(pg_cfg, NoTls, clean_manager_config());
        Pool::builder(mgr)
            .max_size(max_size)
            .build()
            .map_err(|e| format!("failed to build PostgreSQL pool: {e}"))
    }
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

        let epochs = Arc::new(RwLock::new(HashMap::new()));
        let (eviction_tx, _) = broadcast::channel(256);
        let (domain_tx, _) = broadcast::channel(256);
        let (outbox_tx, _) = broadcast::channel(64);

        let epochs_bg = epochs.clone();
        let eviction_bg = eviction_tx.clone();
        let domain_bg = domain_tx.clone();
        let outbox_bg = outbox_tx.clone();

        let client = if dsn_requires_tls(listen_dsn) {
            let tls = build_rustls_connector(listen_dsn)?;
            let normalized = normalize_pg_dsn_for_rustls(listen_dsn);
            let (client, mut conn) = tokio_postgres::connect(&normalized, tls)
                .await
                .map_err(|e| format!("TLS listener connect failed: {e}"))?;
            tokio::spawn(async move {
                loop {
                    match poll_fn(|cx| conn.poll_message(cx)).await {
                        Some(Ok(AsyncMessage::Notification(n))) => {
                            Self::dispatch_notification(
                                n.channel(),
                                n.payload(),
                                &epochs_bg,
                                &eviction_bg,
                                &domain_bg,
                                &outbox_bg,
                            )
                            .await;
                        }
                        Some(Ok(_)) => {}
                        _ => break,
                    }
                }
            });
            client
        } else {
            let (client, mut conn) = tokio_postgres::connect(listen_dsn, NoTls)
                .await
                .map_err(|e| format!("listener connect failed: {e}"))?;
            tokio::spawn(async move {
                loop {
                    match poll_fn(|cx| conn.poll_message(cx)).await {
                        Some(Ok(AsyncMessage::Notification(n))) => {
                            Self::dispatch_notification(
                                n.channel(),
                                n.payload(),
                                &epochs_bg,
                                &eviction_bg,
                                &domain_bg,
                                &outbox_bg,
                            )
                            .await;
                        }
                        Some(Ok(_)) => {}
                        _ => break,
                    }
                }
            });
            client
        };

        client
            .batch_execute(
                "SET SESSION idle_in_transaction_session_timeout = '5s'; \
                 LISTEN pgaaf_policy_epoch; \
                 LISTEN pgaaf_work_item_created; \
                 LISTEN pgaaf_work_item_assigned; \
                 LISTEN pgaaf_domain_event; \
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

    async fn dispatch_notification(
        channel: &str,
        raw: &str,
        epochs: &Arc<RwLock<HashMap<Uuid, i64>>>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_loopback_dsn_requires_verify_full_and_builds_rustls_connector() {
        assert!(
            check_dsn_tls("postgres://u:p@db.internal:5432/app").is_err(),
            "non-loopback DSN without sslmode=verify-full must fail closed"
        );
        assert!(
            check_dsn_tls("postgres://u:p@db.internal:5432/app?sslmode=verify-full").is_ok()
        );
        assert!(dsn_requires_tls(
            "postgres://u:p@db.internal:5432/app?sslmode=verify-full"
        ));
        assert!(!dsn_requires_tls("postgres://u:p@127.0.0.1:55432/postgres"));
        assert!(dsn_requires_tls(
            "postgres://u:p@127.0.0.1:55432/postgres?sslmode=verify-full"
        ));

        // Building a pool against a non-loopback verify-full DSN uses rustls without connecting.
        assert!(
            build_pool(
                "postgres://u:p@db.internal:5432/app?sslmode=verify-full",
                4
            )
            .is_ok()
        );
        // Missing sslrootcert path fails closed cleanly.
        assert!(
            build_rustls_connector(
                "postgres://u:p@db.internal:5432/app?sslmode=verify-full&sslrootcert=/nonexistent/ca.pem"
            )
            .is_err()
        );
        // Incomplete mTLS pair fails closed cleanly.
        assert!(
            build_rustls_connector(
                "postgres://u:p@db.internal:5432/app?sslmode=verify-full&sslcert=/tmp/client.pem"
            )
            .is_err()
        );
    }
}
