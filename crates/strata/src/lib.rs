#![forbid(unsafe_code)]

pub mod pool;
pub mod telemetry;
pub mod wire;

pub use deadpool_postgres;
pub use deadpool_postgres::tokio_postgres;
pub use pool::{
    BoundedClient, BoundedManager, BoundedPoolCoordinator, BoundedPoolError,
    ERR_GATEWAY_POOL_SATURATED_CODE, ERR_GATEWAY_POOL_SATURATED_DETAIL,
    ERR_STANDBY_TIMELINE_FENCED_CODE, FallbackTokenBucket, MultiStandbyRing, PoolBudgetConfig,
    RouterError, StandbySlot, format_standby_timeline_fenced, parse_dsn_list,
};
#[cfg(feature = "telemetry-otlp")]
pub use telemetry::otlp::{
    ActiveSpan, DEFAULT_OTLP_EXPORT_TIMEOUT, DEFAULT_OTLP_MAX_QUEUE_SIZE, OtlpTraceConfig,
    OtlpTracer,
};
pub use telemetry::{
    AppDb, OUTBOX_LAG_SECONDS_BUCKETS, OutboxState, POOL_WAIT_MS_BUCKETS,
    PROMETHEUS_CONTENT_TYPE, PoolRole, PoolWaitOutcome, TelemetrySink, WaitForLsnOutcome,
};
pub use wire::{PgDomainWire, PgEnumWire, PgWire};

use deadpool::managed::{self, Metrics, RecycleError, RecycleResult};
use deadpool_postgres::{
    ClientWrapper, Manager, ManagerConfig, Pool, PoolConfig, RecyclingMethod,
};
use futures_util::future::poll_fn;
use pgaaf_core_axioms::{CausalToken, PgLsn, ReadRoute};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock as StdRwLock};
use std::time::Duration;
use tokio::sync::{RwLock, broadcast, watch};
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
            "SELECT package_sha256 \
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

    let actual_wire: PgWire<pgaaf_core_axioms::Sha256Digest> = row
        .try_get(0)
        .map_err(|e| SchemaHashError::QueryFailed(e.to_string()))?;
    let actual = actual_wire.0.to_hex();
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

/// Durable post-commit schema type epoch state (`runtime.schema_type_epoch`, `0526` §7.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaTypeEpoch {
    pub epoch: i64,
    pub ddl_timeline_id: i32,
    pub ddl_lsn: PgLsn,
}

impl Default for SchemaTypeEpoch {
    fn default() -> Self {
        Self {
            epoch: 1,
            ddl_timeline_id: 1,
            ddl_lsn: PgLsn::parse("0/0").expect("valid zero LSN"),
        }
    }
}

/// Shared handle coordinating `runtime.schema_type_epoch` across `PolicyEpochCoordinator` and pools.
#[derive(Debug, Clone, Default)]
pub struct SchemaTypeEpochHandle {
    inner: Arc<StdRwLock<SchemaTypeEpoch>>,
}

impl SchemaTypeEpochHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> SchemaTypeEpoch {
        *self.inner.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Monotonically advances the cached schema type epoch when `epoch > current.epoch`.
    pub fn advance(&self, epoch: i64, ddl_timeline_id: i32, ddl_lsn: PgLsn) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if epoch > guard.epoch {
            guard.epoch = epoch;
            guard.ddl_timeline_id = ddl_timeline_id;
            guard.ddl_lsn = ddl_lsn;
        }
    }

    /// Hydrates `(epoch, ddl_timeline_id, ddl_lsn)` from `runtime.schema_type_epoch`.
    pub async fn hydrate_from_client(&self, client: &Client) -> Result<SchemaTypeEpoch, String> {
        let row = client
            .query_opt(
                "SELECT epoch, ddl_timeline_id, ddl_lsn::text \
                 FROM runtime.schema_type_epoch \
                 WHERE id = 1",
                &[],
            )
            .await
            .map_err(|e| format!("failed to query runtime.schema_type_epoch: {e}"))?;

        if let Some(row) = row {
            let epoch: i64 = row.get(0);
            let ddl_timeline_id: i32 = row.get(1);
            let lsn_raw: String = row.get(2);
            let ddl_lsn = PgLsn::parse(&lsn_raw)
                .map_err(|e| format!("invalid ddl_lsn `{lsn_raw}`: {e}"))?;
            self.advance(epoch, ddl_timeline_id, ddl_lsn);
        }
        Ok(self.snapshot())
    }
}

/// Pooled PostgreSQL client wrapper tracking the last observed `runtime.schema_type_epoch`.
#[derive(Debug)]
pub struct EpochAwareClient {
    inner: ClientWrapper,
    local_epoch: i64,
}

impl EpochAwareClient {
    /// Clears both `tokio_postgres`'s OID/type cache and `deadpool_postgres`'s statement cache.
    pub fn clear_caches(&self) {
        self.inner.clear_type_cache();
        self.inner.statement_cache.clear();
    }

    pub fn local_epoch(&self) -> i64 {
        self.local_epoch
    }
}

impl Deref for EpochAwareClient {
    type Target = ClientWrapper;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for EpochAwareClient {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

/// Custom `deadpool::managed::Manager` wrapping `deadpool_postgres::Manager` with lazy
/// per-connection type/statement cache invalidation and standby WAL-lag gating (`0526` §7.5).
#[derive(Debug)]
pub struct EpochAwareManager {
    inner: Manager,
    epoch_handle: SchemaTypeEpochHandle,
    is_standby: bool,
}

impl EpochAwareManager {
    pub fn new(inner: Manager, epoch_handle: SchemaTypeEpochHandle, is_standby: bool) -> Self {
        Self {
            inner,
            epoch_handle,
            is_standby,
        }
    }

    async fn standby_can_clear_and_advance(
        client: &Client,
        target: SchemaTypeEpoch,
    ) -> Result<(bool, bool), tokio_postgres::Error> {
        let row = client
            .query_one(
                "SELECT pg_catalog.pg_is_in_recovery(), \
                        (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()), \
                        pg_catalog.pg_last_wal_replay_lsn()::text",
                &[],
            )
            .await?;
        let in_recovery: bool = row.get(0);
        let current_tli: i32 = row.get(1);
        let replay_raw: Option<String> = row.get(2);

        if !in_recovery {
            return Ok((true, true));
        }
        if current_tli != target.ddl_timeline_id {
            // Timeline mismatch: force clear caches, do not poison on stale timeline.
            return Ok((true, true));
        }
        let caught_up = replay_raw
            .as_deref()
            .and_then(|s| PgLsn::parse(s).ok())
            .is_some_and(|lsn| lsn >= target.ddl_lsn);
        Ok((caught_up, caught_up))
    }
}

impl managed::Manager for EpochAwareManager {
    type Type = EpochAwareClient;
    type Error = tokio_postgres::Error;

    async fn create(&self) -> Result<EpochAwareClient, tokio_postgres::Error> {
        let inner = self.inner.create().await?;
        let target = self.epoch_handle.snapshot();
        let local_epoch = if !self.is_standby {
            target.epoch
        } else {
            match Self::standby_can_clear_and_advance(&inner, target).await {
                Ok((_, true)) => target.epoch,
                _ => 0,
            }
        };
        Ok(EpochAwareClient { inner, local_epoch })
    }

    async fn recycle(
        &self,
        obj: &mut EpochAwareClient,
        metrics: &Metrics,
    ) -> RecycleResult<tokio_postgres::Error> {
        self.inner.recycle(&mut obj.inner, metrics).await?;
        let target = self.epoch_handle.snapshot();
        if obj.local_epoch < target.epoch {
            if !self.is_standby {
                obj.clear_caches();
                obj.local_epoch = target.epoch;
            } else {
                match Self::standby_can_clear_and_advance(&obj.inner, target).await {
                    Ok((should_clear, should_advance)) => {
                        if should_clear {
                            obj.clear_caches();
                        }
                        if should_advance {
                            obj.local_epoch = target.epoch;
                        }
                    }
                    Err(e) => return Err(RecycleError::Backend(e)),
                }
            }
        }
        Ok(())
    }

    fn detach(&self, obj: &mut EpochAwareClient) {
        self.inner.detach(&mut obj.inner);
    }
}

pub type StrataPool = managed::Pool<BoundedManager<EpochAwareManager>>;
pub type StrataObject = managed::Object<BoundedManager<EpochAwareManager>>;

fn build_epoch_manager(
    dsn: &str,
    epoch_handle: SchemaTypeEpochHandle,
    is_standby: bool,
) -> Result<EpochAwareManager, String> {
    check_dsn_tls(dsn)?;
    let inner_mgr = if dsn_requires_tls(dsn) {
        let tls = build_rustls_connector(dsn)?;
        let normalized = normalize_pg_dsn_for_rustls(dsn);
        let pg_cfg =
            PgConfig::from_str(&normalized).map_err(|e| format!("invalid PostgreSQL DSN: {e}"))?;
        Manager::from_config(pg_cfg, tls, clean_manager_config())
    } else {
        let pg_cfg = PgConfig::from_str(dsn).map_err(|e| format!("invalid PostgreSQL DSN: {e}"))?;
        Manager::from_config(pg_cfg, NoTls, clean_manager_config())
    };
    Ok(EpochAwareManager::new(inner_mgr, epoch_handle, is_standby))
}

/// Builds a bounded, epoch-aware `deadpool` pool pinned to `RecyclingMethod::Clean` with pure-Rust TLS/mTLS.
pub fn build_epoch_pool(
    dsn: &str,
    max_size: usize,
    epoch_handle: SchemaTypeEpochHandle,
    is_standby: bool,
) -> Result<StrataPool, String> {
    let mgr = build_epoch_manager(dsn, epoch_handle, is_standby)?;
    let budget = PoolBudgetConfig {
        global_max: max_size.max(1),
        primary_floor: if is_standby { 0 } else { max_size.max(1) },
        ..PoolBudgetConfig::default()
    };
    let coord = BoundedPoolCoordinator::new(budget, Arc::new(TelemetrySink::new()));
    let role = if is_standby {
        PoolRole::Standby
    } else {
        PoolRole::Primary
    };
    let arc_pool = coord.build_pool(mgr, role, max_size.max(1))?;
    Ok(Arc::try_unwrap(arc_pool).unwrap_or_else(|a| (*a).clone()))
}

/// Retry policy for `execute_with_type_cache_retry` (`0526` §7.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetrySafety {
    /// Retry only on pre-execution cached-plan invalidation (`SQLSTATE 0A000`).
    PreExecutionOnly,
    /// Retry on both `SQLSTATE 0A000` and client-side OID/enum/composite decode mismatches.
    ReadOnlyOrIdempotent,
}

/// Error wrapper separating raw PostgreSQL driver/decode errors from domain/surface errors.
#[derive(Debug)]
pub enum TypeCacheCallError<E> {
    Pg(tokio_postgres::Error),
    Other(E),
}

/// Returns `true` when `err` indicates a stale type/plan cache error eligible for a single retry.
pub fn is_retryable_type_cache_error(err: &tokio_postgres::Error, safety: RetrySafety) -> bool {
    if let Some(db_err) = err.as_db_error() {
        return db_err.code().code() == "0A000"
            && db_err
                .message()
                .contains("cached plan must not change result type");
    }
    if safety == RetrySafety::ReadOnlyOrIdempotent {
        let msg = err.to_string();
        return msg.contains("error deserializing column")
            || msg.contains("cannot convert between the Rust type")
            || msg.contains("UnknownEnumLabel")
            || msg.contains("CommandReceiptV1")
            || msg.contains("wrong type");
    }
    false
}

/// Executes `op` against a pooled connection from `pool`, clearing type/statement caches and
/// issuing `DEALLOCATE ALL` before retrying once on stale `0A000` cached-plan errors (or
/// client-side OID/enum/composite decode mismatches under [`RetrySafety::ReadOnlyOrIdempotent`]).
pub async fn execute_with_type_cache_retry<T, E, F>(
    pool: &StrataPool,
    safety: RetrySafety,
    map_pool_err: impl Fn(String) -> E,
    mut op: F,
) -> Result<T, TypeCacheCallError<E>>
where
    F: for<'a> FnMut(
        &'a mut StrataObject,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<T, TypeCacheCallError<E>>> + Send + 'a>>,
{
    let mut client = pool
        .get()
        .await
        .map_err(|e| TypeCacheCallError::Other(map_pool_err(format!("pool error: {e}"))))?;
    execute_with_type_cache_retry_on(&mut client, safety, &mut op).await
}

/// Executes `op` against an already-acquired pooled connection (`client`), clearing type/statement
/// caches and issuing `DEALLOCATE ALL` before retrying once on stale type-cache errors (`0526` §7.5).
pub async fn execute_with_type_cache_retry_on<T, E, F>(
    client: &mut StrataObject,
    safety: RetrySafety,
    mut op: F,
) -> Result<T, TypeCacheCallError<E>>
where
    F: for<'a> FnMut(
        &'a mut StrataObject,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<T, TypeCacheCallError<E>>> + Send + 'a>>,
{
    match op(client).await {
        Ok(val) => Ok(val),
        Err(TypeCacheCallError::Pg(pg_err)) if is_retryable_type_cache_error(&pg_err, safety) => {
            client.clear_caches();
            let _ = client.simple_query("DEALLOCATE ALL").await;
            op(client).await
        }
        Err(other) => Err(other),
    }
}

struct PrimarySlot {
    dsn: String,
    pool: Arc<StrataPool>,
}

struct ReprobeShutdownGuard {
    shutdown_tx: watch::Sender<bool>,
}

impl Drop for ReprobeShutdownGuard {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

/// Causal read router with pod-wide [`BoundedManager`] budgeting, ordered primary failover
/// candidates (`PGAAF_PRIMARY_DSNS`), multi-standby pool ring (`PGAAF_STANDBY_DSNS`) with active
/// timeline quarantine/reprobe, token-bucket `503` fallback circuit breaker (`ADR-063`), and
/// durable `SchemaTypeEpochHandle` cache invalidation (`0526` §7.5).
#[derive(Clone)]
pub struct CausalReadRouter {
    coordinator: BoundedPoolCoordinator<EpochAwareManager>,
    primary_slots: Arc<Vec<PrimarySlot>>,
    active_primary_idx: Arc<AtomicUsize>,
    standby_ring: Arc<MultiStandbyRing<EpochAwareManager>>,
    fallback_breaker: Arc<FallbackTokenBucket>,
    epoch_handle: SchemaTypeEpochHandle,
    telemetry_sink: Arc<TelemetrySink>,
    _reprobe_guard: Arc<ReprobeShutdownGuard>,
}

impl CausalReadRouter {
    /// Backwards-compatible constructor for a single primary and optional single standby.
    pub fn new(
        primary_dsn: &str,
        standby_dsn: Option<&str>,
        pool_size: usize,
        max_standby_waiters: usize,
        standby_timeout_ms: u32,
        epoch_handle: SchemaTypeEpochHandle,
    ) -> Result<Self, String> {
        let global_max = if standby_dsn.is_some() {
            (pool_size * 2).max(2)
        } else {
            pool_size.max(1)
        };
        let budget = PoolBudgetConfig {
            global_max,
            primary_floor: pool_size.min(global_max).max(1),
            wait_for_lsn_timeout_ms: standby_timeout_ms.max(1),
            ..PoolBudgetConfig::default()
        };
        let primary_dsns = vec![primary_dsn.to_string()];
        let standby_dsns = standby_dsn.map(|s| vec![s.to_string()]).unwrap_or_default();
        Self::with_config_and_waiters(
            &primary_dsns,
            &standby_dsns,
            budget,
            Some(max_standby_waiters),
            epoch_handle,
            Arc::new(TelemetrySink::new()),
        )
    }

    /// Full ADR-063 constructor supporting ordered primary failover candidates, multi-standby
    /// ring, pod-wide [`PoolBudgetConfig`], and shared [`TelemetrySink`].
    pub fn with_config(
        primary_dsns: &[String],
        standby_dsns: &[String],
        budget: PoolBudgetConfig,
        epoch_handle: SchemaTypeEpochHandle,
        telemetry_sink: Arc<TelemetrySink>,
    ) -> Result<Self, String> {
        Self::with_config_and_waiters(
            primary_dsns,
            standby_dsns,
            budget,
            None,
            epoch_handle,
            telemetry_sink,
        )
    }

    fn with_config_and_waiters(
        primary_dsns: &[String],
        standby_dsns: &[String],
        budget: PoolBudgetConfig,
        explicit_waiters: Option<usize>,
        epoch_handle: SchemaTypeEpochHandle,
        telemetry_sink: Arc<TelemetrySink>,
    ) -> Result<Self, String> {
        if primary_dsns.is_empty() {
            return Err("CausalReadRouter requires at least one primary DSN".to_string());
        }

        let coordinator =
            BoundedPoolCoordinator::new(budget.clone(), Arc::clone(&telemetry_sink));
        let primary_cap = budget.primary_pool_cap();
        let standby_cap = budget.per_node_cap();
        let waiters_cap = match explicit_waiters {
            Some(w) => w.min((standby_cap / 2).max(1)).max(1),
            None => budget.standby_waiters_cap(),
        };

        let mut primary_slots = Vec::with_capacity(primary_dsns.len());
        for dsn in primary_dsns {
            let mgr = build_epoch_manager(dsn, epoch_handle.clone(), false)?;
            let pool = coordinator.build_pool(mgr, PoolRole::Primary, primary_cap)?;
            primary_slots.push(PrimarySlot {
                dsn: dsn.clone(),
                pool,
            });
        }

        let mut standby_slots = Vec::with_capacity(standby_dsns.len());
        for dsn in standby_dsns {
            let mgr = build_epoch_manager(dsn, epoch_handle.clone(), true)?;
            let pool = coordinator.build_pool(mgr, PoolRole::Standby, standby_cap)?;
            standby_slots.push(Arc::new(StandbySlot::new(dsn.clone(), pool, waiters_cap)));
        }

        let primary_slots = Arc::new(primary_slots);
        let active_primary_idx = Arc::new(AtomicUsize::new(0));
        let standby_ring = Arc::new(MultiStandbyRing::new(standby_slots));
        let fallback_breaker = Arc::new(FallbackTokenBucket::new(
            budget.fallback_burst,
            budget.fallback_refill_per_sec,
        ));

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        if !standby_ring.is_empty() && tokio::runtime::Handle::try_current().is_ok() {
            Self::spawn_quarantine_reprober(
                Arc::clone(&primary_slots),
                Arc::clone(&active_primary_idx),
                Arc::clone(&standby_ring),
                budget.reprobe_interval(),
                shutdown_rx,
            );
        }

        Ok(Self {
            coordinator,
            primary_slots,
            active_primary_idx,
            standby_ring,
            fallback_breaker,
            epoch_handle,
            telemetry_sink,
            _reprobe_guard: Arc::new(ReprobeShutdownGuard { shutdown_tx }),
        })
    }

    fn spawn_quarantine_reprober(
        primary_slots: Arc<Vec<PrimarySlot>>,
        active_primary_idx: Arc<AtomicUsize>,
        standby_ring: Arc<MultiStandbyRing<EpochAwareManager>>,
        interval: Duration,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            ticker.tick().await;
            loop {
                tokio::select! {
                    biased;
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                        if standby_ring.quarantined_count() == 0 {
                            continue;
                        }
                        let primary_tli = Self::probe_primary_timeline(
                            &primary_slots,
                            active_primary_idx.load(Ordering::Acquire),
                        )
                        .await;
                        for slot in standby_ring.slots() {
                            if !slot.is_quarantined() {
                                continue;
                            }
                            if let Ok(client) = connect_checked(&slot.dsn).await
                                && let Ok(row) = client
                                    .query_one(
                                        "SELECT pg_catalog.pg_is_in_recovery(), \
                                                (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint())",
                                        &[],
                                    )
                                    .await
                            {
                                let in_recovery: bool = row.get(0);
                                let standby_tli = row.get::<_, i32>(1) as u32;
                                let tli_ok = primary_tli.is_none_or(|ptli| standby_tli >= ptli);
                                if in_recovery && tli_ok {
                                    slot.mark_healthy(standby_tli);
                                }
                            }
                        }
                    }
                }
            }
        });
    }

    async fn probe_primary_timeline(
        primary_slots: &[PrimarySlot],
        active_idx: usize,
    ) -> Option<u32> {
        let slot = primary_slots.get(active_idx)?;
        let client = connect_checked(&slot.dsn).await.ok()?;
        let row = client
            .query_one(
                "SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()",
                &[],
            )
            .await
            .ok()?;
        Some(row.get::<_, i32>(0) as u32)
    }

    pub fn coordinator(&self) -> &BoundedPoolCoordinator<EpochAwareManager> {
        &self.coordinator
    }

    pub fn budget(&self) -> &PoolBudgetConfig {
        self.coordinator.budget()
    }

    pub fn telemetry_sink(&self) -> &Arc<TelemetrySink> {
        &self.telemetry_sink
    }

    pub fn standby_ring(&self) -> &MultiStandbyRing<EpochAwareManager> {
        &self.standby_ring
    }

    pub fn active_primary_index(&self) -> usize {
        self.active_primary_idx.load(Ordering::Acquire)
    }

    pub fn active_primary_dsn(&self) -> &str {
        let idx = self.active_primary_index();
        &self.primary_slots[idx].dsn
    }

    pub fn primary_pool(&self) -> &StrataPool {
        let idx = self.active_primary_index();
        &self.primary_slots[idx].pool
    }

    pub fn standby_pool(&self) -> Option<&StrataPool> {
        self.standby_ring
            .slots()
            .first()
            .map(|slot| slot.pool.as_ref())
    }

    pub fn epoch_handle(&self) -> &SchemaTypeEpochHandle {
        &self.epoch_handle
    }

    /// Acquires a primary connection with pod-wide budgeting and ordered failover cutover
    /// (`SELECT pg_is_in_recovery() = false`) when the active primary fails.
    pub async fn primary_checked(&self) -> Result<StrataObject, RouterError> {
        let active_idx = self.active_primary_index();
        match self
            .coordinator
            .get_checked(&self.primary_slots[active_idx].pool, PoolRole::Primary)
            .await
        {
            Ok(conn) => Ok(conn),
            Err(err) if err.is_pool_saturated() => Err(err),
            Err(first_err) => {
                if self.primary_slots.len() <= 1 {
                    return Err(first_err);
                }
                // Probe ordered primary failover candidates for `pg_is_in_recovery() = false`.
                for (idx, slot) in self.primary_slots.iter().enumerate() {
                    if idx == active_idx {
                        continue;
                    }
                    let Ok(candidate) = self
                        .coordinator
                        .get_checked(&slot.pool, PoolRole::Primary)
                        .await
                    else {
                        continue;
                    };
                    let in_recovery = candidate
                        .query_one("SELECT pg_catalog.pg_is_in_recovery()", &[])
                        .await
                        .map(|r| r.get::<_, bool>(0));
                    if matches!(in_recovery, Ok(false)) {
                        self.active_primary_idx.store(idx, Ordering::Release);
                        return Ok(candidate);
                    }
                }
                Err(first_err)
            }
        }
    }

    pub async fn primary(&self) -> Result<StrataObject, String> {
        self.primary_checked().await.map_err(Into::into)
    }

    /// Executes `op` against the active primary (with failover cutover + bounded semaphore +
    /// single retry on stale type/plan cache errors).
    pub async fn execute_on_primary_with_retry<T, E, F>(
        &self,
        safety: RetrySafety,
        map_router_err: impl Fn(RouterError) -> E,
        mut op: F,
    ) -> Result<T, TypeCacheCallError<E>>
    where
        F: for<'a> FnMut(
            &'a mut StrataObject,
        )
            -> std::pin::Pin<Box<dyn Future<Output = Result<T, TypeCacheCallError<E>>> + Send + 'a>>,
    {
        let mut client = self
            .primary_checked()
            .await
            .map_err(|e| TypeCacheCallError::Other(map_router_err(e)))?;
        execute_with_type_cache_retry_on(&mut client, safety, &mut op).await
    }

    async fn primary_with_timeline_fence(
        &self,
        token: CausalToken,
        standby_tli: u32,
        route_label: &str,
    ) -> Result<(StrataObject, String), RouterError> {
        let primary = self.primary_checked().await?;
        if let Ok(row) = primary
            .query_one(
                "SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()",
                &[],
            )
            .await
        {
            let primary_tli = row.get::<_, i32>(0) as u32;
            if token.timeline_id > primary_tli {
                return Err(RouterError::standby_timeline_fenced(
                    standby_tli,
                    token.timeline_id,
                ));
            }
        }
        Ok((primary, route_label.to_string()))
    }

    fn consume_fallback_or_503(&self) -> Result<(), RouterError> {
        if self.fallback_breaker.try_consume() {
            Ok(())
        } else {
            self.telemetry_sink
                .record_wait_for_lsn(WaitForLsnOutcome::Fallback503, PoolRole::Standby);
            Err(RouterError::pool_saturated())
        }
    }

    /// Acquires a pooled connection for a read query, honoring optional `(TLI, LSN)` causality,
    /// multi-standby ring quarantine, primary cutover, and token-bucket `503` shedding.
    pub async fn acquire_read_connection_checked(
        &self,
        after: Option<CausalToken>,
    ) -> Result<(StrataObject, String), RouterError> {
        if self.standby_ring.is_empty() {
            let conn = self.primary_checked().await?;
            if after.is_some() {
                self.telemetry_sink
                    .record_wait_for_lsn(WaitForLsnOutcome::Success, PoolRole::Primary);
            }
            return Ok((conn, "primary_only".to_string()));
        }

        let Some((slot_idx, slot)) = self.standby_ring.next_healthy() else {
            let conn = self.primary_checked().await?;
            if let Some(token) = after
                && let Ok(row) = conn
                    .query_one(
                        "SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()",
                        &[],
                    )
                    .await
            {
                let primary_tli = row.get::<_, i32>(0) as u32;
                if token.timeline_id > primary_tli {
                    return Err(RouterError::standby_timeline_fenced(
                        primary_tli,
                        token.timeline_id,
                    ));
                }
            }
            return Ok((conn, "primary_all_standbys_quarantined".to_string()));
        };

        let Some(token) = after else {
            return match self
                .coordinator
                .get_checked(&slot.pool, PoolRole::Standby)
                .await
            {
                Ok(conn) => Ok((conn, "standby_default".to_string())),
                Err(err) if err.is_pool_saturated() => {
                    self.consume_fallback_or_503()?;
                    Ok((
                        self.primary_checked().await?,
                        "primary_breaker_fallback".to_string(),
                    ))
                }
                Err(_) => {
                    self.standby_ring.quarantine_slot(slot_idx);
                    Ok((
                        self.primary_checked().await?,
                        "primary_standby_unavailable".to_string(),
                    ))
                }
            };
        };

        let permit = match slot.wait_sem.clone().try_acquire_owned() {
            Ok(p) => p,
            Err(_) => {
                self.telemetry_sink
                    .record_wait_for_lsn(WaitForLsnOutcome::SlotExhausted, PoolRole::Standby);
                self.consume_fallback_or_503()?;
                return Ok((
                    self.primary_checked().await?,
                    "primary_breaker_fallback".to_string(),
                ));
            }
        };

        let standby = match self
            .coordinator
            .get_checked(&slot.pool, PoolRole::Standby)
            .await
        {
            Ok(c) => c,
            Err(err) if err.is_pool_saturated() => {
                drop(permit);
                self.consume_fallback_or_503()?;
                return Ok((
                    self.primary_checked().await?,
                    "primary_breaker_fallback".to_string(),
                ));
            }
            Err(_) => {
                drop(permit);
                self.standby_ring.quarantine_slot(slot_idx);
                return Ok((
                    self.primary_checked().await?,
                    "primary_standby_unavailable".to_string(),
                ));
            }
        };

        let state_row = standby
            .query_one(
                "SELECT pg_catalog.pg_is_in_recovery(), \
                        (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint())",
                &[],
            )
            .await;
        let (in_recovery, standby_tli) = match state_row {
            Ok(r) => (r.get::<_, bool>(0), r.get::<_, i32>(1) as u32),
            Err(_) => {
                drop(standby);
                drop(permit);
                self.standby_ring.quarantine_slot(slot_idx);
                return Ok((
                    self.primary_checked().await?,
                    "primary_failover_fallback".to_string(),
                ));
            }
        };

        if !in_recovery {
            drop(standby);
            drop(permit);
            self.standby_ring.quarantine_slot(slot_idx);
            self.telemetry_sink
                .record_wait_for_lsn(WaitForLsnOutcome::NotInRecovery, PoolRole::Standby);
            return self
                .primary_with_timeline_fence(
                    token,
                    standby_tli,
                    "primary_not_in_recovery_fallback",
                )
                .await;
        }

        match token.route_standby_or_primary(standby_tli) {
            ReadRoute::PrimaryFailoverFallback => {
                drop(standby);
                drop(permit);
                self.standby_ring.quarantine_slot(slot_idx);
                self.telemetry_sink
                    .record_wait_for_lsn(WaitForLsnOutcome::TliMismatch, PoolRole::Standby);
                self.primary_with_timeline_fence(token, standby_tli, "primary_failover_fallback")
                    .await
            }
            ReadRoute::StandbyWaitForLsn => {
                let wait_sql = format_wait_for_lsn(
                    token.lsn,
                    self.coordinator.budget().wait_for_lsn_timeout_ms,
                );
                let wait_res = standby.simple_query(&wait_sql).await;
                drop(permit);
                match wait_res {
                    Ok(msgs) => {
                        let mut saw_success = false;
                        let mut saw_not_in_recovery = false;
                        for m in msgs {
                            if let SimpleQueryMessage::Row(row) = m
                                && let Some(status) = row.get(0)
                            {
                                if status.eq_ignore_ascii_case("success") {
                                    saw_success = true;
                                } else if status.to_ascii_lowercase().contains("not in recovery") {
                                    saw_not_in_recovery = true;
                                }
                            }
                        }
                        if saw_success {
                            self.telemetry_sink
                                .record_wait_for_lsn(WaitForLsnOutcome::Success, PoolRole::Standby);
                            Ok((standby, "standby_wait_for_lsn".to_string()))
                        } else if saw_not_in_recovery {
                            drop(standby);
                            self.standby_ring.quarantine_slot(slot_idx);
                            self.telemetry_sink.record_wait_for_lsn(
                                WaitForLsnOutcome::NotInRecovery,
                                PoolRole::Standby,
                            );
                            self.primary_with_timeline_fence(
                                token,
                                standby_tli,
                                "primary_not_in_recovery_fallback",
                            )
                            .await
                        } else {
                            drop(standby);
                            self.telemetry_sink
                                .record_wait_for_lsn(WaitForLsnOutcome::Timeout, PoolRole::Standby);
                            self.consume_fallback_or_503()?;
                            Ok((
                                self.primary_checked().await?,
                                "primary_timeout_fallback".to_string(),
                            ))
                        }
                    }
                    Err(pg_err) => {
                        let lower = pg_err.to_string().to_ascii_lowercase();
                        drop(standby);
                        if lower.contains("not in recovery")
                            || lower.contains("recovery is not in progress")
                        {
                            self.standby_ring.quarantine_slot(slot_idx);
                            self.telemetry_sink.record_wait_for_lsn(
                                WaitForLsnOutcome::NotInRecovery,
                                PoolRole::Standby,
                            );
                            self.primary_with_timeline_fence(
                                token,
                                standby_tli,
                                "primary_not_in_recovery_fallback",
                            )
                            .await
                        } else {
                            self.telemetry_sink
                                .record_wait_for_lsn(WaitForLsnOutcome::Timeout, PoolRole::Standby);
                            self.consume_fallback_or_503()?;
                            Ok((
                                self.primary_checked().await?,
                                "primary_timeout_fallback".to_string(),
                            ))
                        }
                    }
                }
            }
        }
    }

    /// Backwards-compatible read-connection acquisition returning `String` errors.
    pub async fn acquire_read_connection(
        &self,
        after: Option<CausalToken>,
    ) -> Result<(StrataObject, String), String> {
        self.acquire_read_connection_checked(after)
            .await
            .map_err(Into::into)
    }
}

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
