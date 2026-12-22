//! Durable `runtime.schema_type_epoch` tracking, epoch-aware `deadpool` manager, and
//! stale type/plan cache retry helpers (`0526` §7.5).

use crate::pool::{BoundedManager, BoundedPoolCoordinator, PoolBudgetConfig};
use crate::telemetry::{PoolRole, TelemetrySink};
use crate::tls::{build_rustls_connector, check_dsn_tls, dsn_requires_tls, normalize_pg_dsn_for_rustls};
use crate::clean_manager_config;
use deadpool::managed::{self, Metrics, RecycleError, RecycleResult};
use deadpool_postgres::{ClientWrapper, Manager};
use pgaaf_core_axioms::PgLsn;
use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::str::FromStr;
use std::sync::{Arc, RwLock as StdRwLock};
use tokio_postgres::{Client, Config as PgConfig, NoTls};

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

pub type StrataPool = Arc<managed::Pool<BoundedManager<EpochAwareManager>>>;
pub type StrataObject = managed::Object<BoundedManager<EpochAwareManager>>;

pub(crate) fn build_epoch_manager(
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

pub(crate) fn build_epoch_pool_with_coordinator(
    dsn: &str,
    max_size: usize,
    epoch_handle: SchemaTypeEpochHandle,
    is_standby: bool,
) -> Result<(StrataPool, BoundedPoolCoordinator<EpochAwareManager>), String> {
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
    let pool = coord.build_pool(mgr, role, max_size.max(1))?;
    Ok((pool, coord))
}

/// Builds a bounded, epoch-aware `deadpool` pool pinned to `RecyclingMethod::Clean` with pure-Rust TLS/mTLS.
pub fn build_epoch_pool(
    dsn: &str,
    max_size: usize,
    epoch_handle: SchemaTypeEpochHandle,
    is_standby: bool,
) -> Result<StrataPool, String> {
    build_epoch_pool_with_coordinator(dsn, max_size, epoch_handle, is_standby)
        .map(|(pool, _)| pool)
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
