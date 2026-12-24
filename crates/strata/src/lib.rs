#![forbid(unsafe_code)]

pub mod crypto;
pub mod epoch;
pub mod outbox;
pub mod pool;
pub mod quota;
pub mod telemetry;
pub mod tls;
pub mod wire;

pub use crypto::{
    CryptoError, DecodedField, ERR_KEK_RING_INVALID, EnvelopeAad, KekProvider, KekRing, MasterKek,
    PGAAF_TENANT_KEK_ACTIVE_VERSION_ENV, PGAAF_TENANT_KEK_HEX_ENV, PGAAF_TENANT_KEK_RING_ENV,
    TenantDek, decode_payload_fields, decrypt_field, encrypt_field, is_encrypted_envelope,
    unwrap_pii_fields_in_payload, wrap_pii_fields_in_payload,
};
pub use deadpool_postgres;
pub use deadpool_postgres::tokio_postgres;
pub use epoch::{
    EpochAwareClient, EpochAwareManager, RetrySafety, SchemaTypeEpoch, SchemaTypeEpochHandle,
    StrataObject, StrataPool, TypeCacheCallError, build_epoch_pool,
    execute_with_type_cache_retry, execute_with_type_cache_retry_on,
    is_retryable_type_cache_error,
};
pub use outbox::*;
pub use pool::{
    BoundedClient, BoundedManager, BoundedPoolCoordinator, BoundedPoolError,
    ERR_GATEWAY_POOL_SATURATED_CODE, ERR_GATEWAY_POOL_SATURATED_DETAIL,
    ERR_STANDBY_TIMELINE_FENCED_CODE, FallbackTokenBucket, MultiStandbyRing, PoolBudgetConfig,
    RouterError, StandbySlot, format_standby_timeline_fenced, parse_dsn_list,
};
pub use quota::{QuotaDimension, QuotaExceeded, QuotaLayer, TenantWriteRateLimiter};
#[cfg(feature = "telemetry-otlp")]
pub use telemetry::otlp::{
    ActiveSpan, DEFAULT_OTLP_EXPORT_TIMEOUT, DEFAULT_OTLP_MAX_QUEUE_SIZE, OtlpTraceConfig,
    OtlpTracer,
};
pub use telemetry::{
    MAX_ALLOWED_APP_DBS, OUTBOX_LAG_SECONDS_BUCKETS, OutboxState, POOL_WAIT_MS_BUCKETS,
    PROMETHEUS_CONTENT_TYPE, PoolRole, PoolWaitOutcome, TelemetrySink, WaitForLsnOutcome,
};
pub use tls::{
    build_pool, build_rustls_connector, check_dsn_tls, connect_checked, dsn_param,
    dsn_requires_tls, is_loopback_dsn,
};
pub use wire::{PgDomainWire, PgEnumWire, PgWire};

use deadpool::managed;
use deadpool_postgres::{ManagerConfig, PoolConfig, RecyclingMethod};
use epoch::build_epoch_manager;
use pgaaf_core_axioms::{CausalToken, PgLsn, ReadRoute};
use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::watch;
use tokio_postgres::{Client, SimpleQueryMessage};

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

/// Returns `true` when `err` is PostgreSQL SQLSTATE `25006` (`read_only_sql_transaction`),
/// indicating the active primary was demoted to a read-only standby in flight.
pub fn is_read_only_sql_error(err: &tokio_postgres::Error) -> bool {
    is_read_only_sqlstate(err.as_db_error().map(|db| db.code().code()))
}

fn is_read_only_sqlstate(code: Option<&str>) -> bool {
    code == Some("25006")
}

fn should_failover_on_read_only_sqlstate(code: Option<&str>, primary_slot_count: usize) -> bool {
    primary_slot_count > 1 && is_read_only_sqlstate(code)
}

fn should_failover_on_read_only_error(
    err: &tokio_postgres::Error,
    primary_slot_count: usize,
) -> bool {
    should_failover_on_read_only_sqlstate(
        err.as_db_error().map(|db| db.code().code()),
        primary_slot_count,
    )
}

struct PrimarySlot {
    dsn: String,
    pool: StrataPool,
}

struct ReprobeShutdownGuard {
    shutdown_tx: watch::Sender<bool>,
}

impl Drop for ReprobeShutdownGuard {
    fn drop(&mut self) {
        self.shutdown_tx.send_replace(true);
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
        Self::with_config_and_max_waiters(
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
        Self::with_config_and_max_waiters(
            primary_dsns,
            standby_dsns,
            budget,
            None,
            epoch_handle,
            telemetry_sink,
        )
    }

    /// Full ADR-063 constructor with an optional explicit `max_standby_waiters` bound, clamped to
    /// the `(standby_cap / 2).max(1)` ADR-063 ceiling.
    pub fn with_config_and_max_waiters(
        primary_dsns: &[String],
        standby_dsns: &[String],
        budget: PoolBudgetConfig,
        max_standby_waiters: Option<usize>,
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
        let waiters_cap = match max_standby_waiters {
            Some(w) if w > 0 => w.min((standby_cap / 2).max(1)).max(1),
            _ => budget.standby_waiters_cap(),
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
        const REPROBE_TIMEOUT: Duration = Duration::from_secs(2);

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
                        let cutover_gen = standby_ring.cutover_generation();
                        let primary_tli = tokio::select! {
                            biased;
                            changed = shutdown_rx.changed() => {
                                if changed.is_err() || *shutdown_rx.borrow() {
                                    break;
                                }
                                None
                            }
                            tli = Self::probe_primary_timeline(
                                &primary_slots,
                                active_primary_idx.load(Ordering::Acquire),
                                REPROBE_TIMEOUT,
                            ) => tli,
                        };
                        if primary_tli.is_none() {
                            // Fail closed: never release a quarantined standby when primary timeline is unknown.
                            continue;
                        }
                        for (slot_idx, slot) in standby_ring.slots().iter().enumerate() {
                            if !slot.is_quarantined() {
                                continue;
                            }
                            let probe_res = tokio::select! {
                                biased;
                                changed = shutdown_rx.changed() => {
                                    if changed.is_err() || *shutdown_rx.borrow() {
                                        return;
                                    }
                                    None
                                }
                                res = Self::probe_standby_state(&slot.dsn, REPROBE_TIMEOUT) => res,
                            };
                            if let Some((in_recovery, standby_tli)) = probe_res
                                && should_release_quarantined_standby(
                                    in_recovery,
                                    standby_tli,
                                    primary_tli,
                                )
                            {
                                let _ = standby_ring.mark_healthy_if_generation(
                                    slot_idx,
                                    standby_tli,
                                    cutover_gen,
                                );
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
        timeout: Duration,
    ) -> Option<u32> {
        let slot = primary_slots.get(active_idx)?;
        tokio::time::timeout(timeout, async {
            let client = connect_checked(&slot.dsn).await.ok()?;
            let row = client
                .query_one(
                    "SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()",
                    &[],
                )
                .await
                .ok()?;
            Some(row.get::<_, i32>(0) as u32)
        })
        .await
        .ok()
        .flatten()
    }

    async fn probe_standby_state(dsn: &str, timeout: Duration) -> Option<(bool, u32)> {
        tokio::time::timeout(timeout, async {
            let client = connect_checked(dsn).await.ok()?;
            let row = client
                .query_one(
                    "SELECT pg_catalog.pg_is_in_recovery(), \
                            (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint())",
                    &[],
                )
                .await
                .ok()?;
            Some((row.get::<_, bool>(0), row.get::<_, i32>(1) as u32))
        })
        .await
        .ok()
        .flatten()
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

    /// Sets the active primary candidate index when `idx` is within bounds.
    ///
    /// When switching away from the current active primary (for example, when
    /// gateway startup discovers a promoted candidate after failover), all
    /// standby slots are quarantined so the background reprober verifies that
    /// each standby follows the selected primary's timeline before serving
    /// tokenless reads.
    pub fn set_active_primary_index(&self, idx: usize) {
        if idx < self.primary_slots.len() {
            let prev = self.active_primary_idx.swap(idx, Ordering::AcqRel);
            if prev != idx {
                self.standby_ring.quarantine_all();
            }
        }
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
        self.standby_ring.slots().first().map(|slot| &slot.pool)
    }

    pub fn epoch_handle(&self) -> &SchemaTypeEpochHandle {
        &self.epoch_handle
    }

    async fn check_is_in_recovery(
        client: &StrataObject,
        deadline: Duration,
    ) -> RecoveryCheckResult {
        match tokio::time::timeout(
            deadline,
            client.query_one("SELECT pg_catalog.pg_is_in_recovery()", &[]),
        )
        .await
        {
            Ok(Ok(row)) => RecoveryCheckResult::Ok(row.get::<_, bool>(0)),
            Ok(Err(pg_err)) => {
                RecoveryCheckResult::QueryFailed(format!("recovery check failed: {pg_err}"))
            }
            Err(_) => RecoveryCheckResult::TimedOut(format!(
                "recovery check timed out after {}ms",
                deadline.as_millis()
            )),
        }
    }

    async fn probe_and_switch_primary(
        &self,
        skip_idx: usize,
        fallback_err: RouterError,
    ) -> Result<(usize, StrataObject), RouterError> {
        let probe_timeout = self.coordinator.budget().acquire_timeout();
        for (idx, slot) in self.primary_slots.iter().enumerate() {
            if idx == skip_idx {
                continue;
            }
            let Ok(candidate) = self
                .coordinator
                .get_checked(&slot.pool, PoolRole::Primary)
                .await
            else {
                continue;
            };
            match Self::check_is_in_recovery(&candidate, probe_timeout).await {
                RecoveryCheckResult::Ok(false) => {
                    self.active_primary_idx.store(idx, Ordering::Release);
                    self.standby_ring.quarantine_all();
                    return Ok((idx, candidate));
                }
                RecoveryCheckResult::TimedOut(_) => {
                    let _ = managed::Object::take(candidate);
                }
                RecoveryCheckResult::Ok(true) | RecoveryCheckResult::QueryFailed(_) => {
                    drop(candidate);
                }
            }
        }
        Err(fallback_err)
    }

    async fn primary_checked_with_index(&self) -> Result<(usize, StrataObject), RouterError> {
        let active_idx = self.active_primary_index();
        let probe_timeout = self.coordinator.budget().acquire_timeout();
        match self
            .coordinator
            .get_checked(&self.primary_slots[active_idx].pool, PoolRole::Primary)
            .await
        {
            Ok(conn) => {
                if self.primary_slots.len() <= 1 {
                    return Ok((active_idx, conn));
                }
                match Self::check_is_in_recovery(&conn, probe_timeout).await {
                    RecoveryCheckResult::Ok(false) => Ok((active_idx, conn)),
                    RecoveryCheckResult::Ok(true) => {
                        drop(conn);
                        let demoted_err = RouterError::Backend(format!(
                            "active primary candidate index {active_idx} is in recovery"
                        ));
                        self.probe_and_switch_primary(active_idx, demoted_err).await
                    }
                    RecoveryCheckResult::TimedOut(reason) => {
                        let _ = managed::Object::take(conn);
                        let probe_err = RouterError::Backend(format!(
                            "active primary candidate index {active_idx} {reason}"
                        ));
                        self.probe_and_switch_primary(active_idx, probe_err).await
                    }
                    RecoveryCheckResult::QueryFailed(reason) => {
                        drop(conn);
                        let probe_err = RouterError::Backend(format!(
                            "active primary candidate index {active_idx} {reason}"
                        ));
                        self.probe_and_switch_primary(active_idx, probe_err).await
                    }
                }
            }
            Err(first_err) => {
                if !should_probe_primary_failover(
                    &first_err,
                    self.primary_slots.len(),
                    self.coordinator.global_available_permits(),
                ) {
                    return Err(first_err);
                }
                self.probe_and_switch_primary(active_idx, first_err).await
            }
        }
    }

    /// Acquires a primary connection with pod-wide budgeting and ordered failover cutover
    /// (`SELECT pg_is_in_recovery() = false`) when the active primary fails, hangs, or is demoted
    /// while global permits remain available.
    pub async fn primary_checked(&self) -> Result<StrataObject, RouterError> {
        self.primary_checked_with_index()
            .await
            .map(|(_, conn)| conn)
    }

    pub async fn primary(&self) -> Result<StrataObject, String> {
        self.primary_checked().await.map_err(Into::into)
    }

    /// Samples the primary's current `(timeline_id, pg_current_wal_lsn())` within `timeout`,
    /// discarding the pooled connection via `managed::Object::take` if the query times out
    /// (`CODING_STANDARDS.md` §1).
    pub async fn sample_primary_causal_token(&self, timeout: Duration) -> Option<CausalToken> {
        let deadline = tokio::time::Instant::now() + timeout;
        let primary = tokio::time::timeout_at(deadline, self.primary_checked())
            .await
            .ok()?
            .ok()?;
        match tokio::time::timeout_at(
            deadline,
            primary.query_one(
                "SELECT (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()), \
                        pg_catalog.pg_current_wal_lsn()::text",
                &[],
            ),
        )
        .await
        {
            Ok(Ok(row)) => {
                let tli_raw: i32 = row.get(0);
                let lsn_raw: String = row.get(1);
                let timeline_id = u32::try_from(tli_raw).ok()?;
                let lsn = PgLsn::parse(&lsn_raw).ok()?;
                Some(CausalToken { timeline_id, lsn })
            }
            Ok(Err(_)) => None,
            Err(_) => {
                let _ = managed::Object::take(primary);
                None
            }
        }
    }

    /// Executes `op` against the active primary (with failover cutover + bounded semaphore +
    /// single retry on stale type/plan cache errors and in-flight primary demotion `25006`).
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
        let (acquired_idx, mut client) = self
            .primary_checked_with_index()
            .await
            .map_err(|e| TypeCacheCallError::Other(map_router_err(e)))?;
        match execute_with_type_cache_retry_on(&mut client, safety, &mut op).await {
            Err(TypeCacheCallError::Pg(pg_err))
                if should_failover_on_read_only_error(&pg_err, self.primary_slots.len()) =>
            {
                drop(client);
                let demoted_err = RouterError::Backend(format!(
                    "primary candidate index {acquired_idx} returned read_only_sql_transaction (25006): {pg_err}"
                ));
                let (_, mut promoted) = self
                    .probe_and_switch_primary(acquired_idx, demoted_err)
                    .await
                    .map_err(|e| TypeCacheCallError::Other(map_router_err(e)))?;
                execute_with_type_cache_retry_on(&mut promoted, safety, &mut op).await
            }
            other => other,
        }
    }

    async fn primary_with_timeline_fence(
        &self,
        token: CausalToken,
        standby_tli: u32,
        route_label: &str,
    ) -> Result<(StrataObject, String), RouterError> {
        self.primary_with_timeline_fence_inner(token, standby_tli, None, route_label)
            .await
    }

    async fn primary_with_timeline_fence_inner(
        &self,
        token: CausalToken,
        standby_tli: u32,
        tli_mismatch_slot: Option<usize>,
        route_label: &str,
    ) -> Result<(StrataObject, String), RouterError> {
        let primary = self.primary_checked().await?;
        let deadline = self.coordinator.budget().acquire_timeout();
        let primary_tli = match tokio::time::timeout(
            deadline,
            primary.query_one(
                "SELECT timeline_id FROM pg_catalog.pg_control_checkpoint()",
                &[],
            ),
        )
        .await
        {
            Ok(Ok(row)) => Some(row.get::<_, i32>(0) as u32),
            Ok(Err(_)) => None,
            Err(_) => {
                let _ = managed::Object::take(primary);
                return Err(RouterError::standby_timeline_fenced(
                    standby_tli,
                    token.timeline_id,
                ));
            }
        };

        if let Some(slot_idx) = tli_mismatch_slot
            && should_quarantine_on_tli_mismatch(standby_tli, primary_tli)
        {
            self.standby_ring.quarantine_slot(slot_idx);
        }

        check_causal_timeline_fence(token.timeline_id, standby_tli, primary_tli)?;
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
            return self.acquire_primary_only_read(after).await;
        }

        let Some((slot_idx, slot)) = self.standby_ring.next_healthy() else {
            return self.acquire_all_quarantined_read(after).await;
        };

        let Some(token) = after else {
            return self.acquire_uncausal_standby_read(slot_idx, &slot).await;
        };

        self.acquire_causal_standby_read(slot_idx, &slot, token)
            .await
    }

    async fn acquire_primary_only_read(
        &self,
        after: Option<CausalToken>,
    ) -> Result<(StrataObject, String), RouterError> {
        if let Some(token) = after {
            let res = self
                .primary_with_timeline_fence(token, 0, "primary_only")
                .await?;
            self.telemetry_sink
                .record_wait_for_lsn(WaitForLsnOutcome::Success, PoolRole::Primary);
            return Ok(res);
        }
        let conn = self.primary_checked().await?;
        Ok((conn, "primary_only".to_string()))
    }

    async fn acquire_all_quarantined_read(
        &self,
        after: Option<CausalToken>,
    ) -> Result<(StrataObject, String), RouterError> {
        if let Some(token) = after {
            return self
                .primary_with_timeline_fence(token, 0, "primary_all_standbys_quarantined")
                .await;
        }
        let conn = self.primary_checked().await?;
        Ok((conn, "primary_all_standbys_quarantined".to_string()))
    }

    async fn acquire_uncausal_standby_read(
        &self,
        slot_idx: usize,
        slot: &StandbySlot<EpochAwareManager>,
    ) -> Result<(StrataObject, String), RouterError> {
        match self.acquire_standby_slot_for_read(slot_idx, slot, None).await? {
            StandbyAcquireOutcome::Standby(conn) => Ok((conn, "standby_default".to_string())),
            StandbyAcquireOutcome::PrimaryFallback(conn, label) => Ok((conn, label)),
        }
    }

    async fn acquire_standby_slot_for_read(
        &self,
        slot_idx: usize,
        slot: &StandbySlot<EpochAwareManager>,
        after: Option<CausalToken>,
    ) -> Result<StandbyAcquireOutcome, RouterError> {
        match self
            .coordinator
            .get_checked(&slot.pool, PoolRole::Standby)
            .await
        {
            Ok(conn) => Ok(StandbyAcquireOutcome::Standby(conn)),
            Err(err) if err.is_pool_saturated() => {
                let (conn, label) = self
                    .fallback_read_to_primary(after, 0, "primary_breaker_fallback")
                    .await?;
                Ok(StandbyAcquireOutcome::PrimaryFallback(conn, label))
            }
            Err(_) => {
                self.standby_ring.quarantine_slot(slot_idx);
                let (conn, label) = match after {
                    Some(token) => {
                        self.primary_with_timeline_fence(token, 0, "primary_standby_unavailable")
                            .await?
                    }
                    None => (
                        self.primary_checked().await?,
                        "primary_standby_unavailable".to_string(),
                    ),
                };
                Ok(StandbyAcquireOutcome::PrimaryFallback(conn, label))
            }
        }
    }

    async fn fallback_read_to_primary(
        &self,
        after: Option<CausalToken>,
        standby_tli: u32,
        route_label: &str,
    ) -> Result<(StrataObject, String), RouterError> {
        self.consume_fallback_or_503()?;
        match after {
            Some(token) => {
                self.primary_with_timeline_fence(token, standby_tli, route_label)
                    .await
            }
            None => Ok((self.primary_checked().await?, route_label.to_string())),
        }
    }

    async fn handle_not_in_recovery(
        &self,
        slot_idx: usize,
        token: CausalToken,
        standby_tli: u32,
    ) -> Result<(StrataObject, String), RouterError> {
        self.standby_ring.quarantine_slot(slot_idx);
        self.telemetry_sink
            .record_wait_for_lsn(WaitForLsnOutcome::NotInRecovery, PoolRole::Standby);
        self.primary_with_timeline_fence(
            token,
            standby_tli,
            "primary_not_in_recovery_fallback",
        )
        .await
    }

    async fn acquire_causal_standby_read(
        &self,
        slot_idx: usize,
        slot: &StandbySlot<EpochAwareManager>,
        token: CausalToken,
    ) -> Result<(StrataObject, String), RouterError> {
        let Ok(permit) = slot.wait_sem.clone().try_acquire_owned() else {
            self.telemetry_sink
                .record_wait_for_lsn(WaitForLsnOutcome::SlotExhausted, PoolRole::Standby);
            return self
                .fallback_read_to_primary(Some(token), 0, "primary_breaker_fallback")
                .await;
        };

        let standby = match self
            .acquire_standby_slot_for_read(slot_idx, slot, Some(token))
            .await
        {
            Ok(StandbyAcquireOutcome::Standby(c)) => c,
            Ok(StandbyAcquireOutcome::PrimaryFallback(conn, label)) => {
                drop(permit);
                return Ok((conn, label));
            }
            Err(err) => {
                drop(permit);
                return Err(err);
            }
        };

        let state_deadline = self.coordinator.budget().acquire_timeout();
        let state_row = match tokio::time::timeout(
            state_deadline,
            standby.query_one(
                "SELECT pg_catalog.pg_is_in_recovery(), \
                        (SELECT timeline_id FROM pg_catalog.pg_control_checkpoint())",
                &[],
            ),
        )
        .await
        {
            Ok(Ok(row)) => row,
            Ok(Err(_)) => {
                drop(standby);
                drop(permit);
                self.standby_ring.quarantine_slot(slot_idx);
                return self
                    .primary_with_timeline_fence(token, 0, "primary_failover_fallback")
                    .await;
            }
            Err(_) => {
                let _ = managed::Object::take(standby);
                drop(permit);
                self.standby_ring.quarantine_slot(slot_idx);
                return self
                    .fallback_read_to_primary(Some(token), 0, "primary_failover_fallback")
                    .await;
            }
        };

        let in_recovery = state_row.get::<_, bool>(0);
        let standby_tli = state_row.get::<_, i32>(1) as u32;
        if !in_recovery {
            drop(standby);
            drop(permit);
            return self
                .handle_not_in_recovery(slot_idx, token, standby_tli)
                .await;
        }

        match token.route_standby_or_primary(standby_tli) {
            ReadRoute::PrimaryFailoverFallback => {
                drop(standby);
                drop(permit);
                self.telemetry_sink
                    .record_wait_for_lsn(WaitForLsnOutcome::TliMismatch, PoolRole::Standby);
                self.primary_with_timeline_fence_inner(
                    token,
                    standby_tli,
                    Some(slot_idx),
                    "primary_failover_fallback",
                )
                .await
            }
            ReadRoute::StandbyWaitForLsn => {
                self.wait_for_lsn_on_standby(slot_idx, standby, permit, token, standby_tli)
                    .await
            }
        }
    }

    async fn wait_for_lsn_on_standby(
        &self,
        slot_idx: usize,
        standby: StrataObject,
        permit: tokio::sync::OwnedSemaphorePermit,
        token: CausalToken,
        standby_tli: u32,
    ) -> Result<(StrataObject, String), RouterError> {
        let wait_timeout_ms = self.coordinator.budget().wait_for_lsn_timeout_ms;
        let wait_sql = format_wait_for_lsn(token.lsn, wait_timeout_ms);
        let client_deadline = Duration::from_millis(u64::from(wait_timeout_ms) + 500);
        let wait_res = tokio::time::timeout(client_deadline, standby.simple_query(&wait_sql)).await;
        drop(permit);

        match wait_res {
            Ok(Ok(msgs)) => match classify_wait_for_lsn_messages(msgs) {
                WaitForLsnDecision::Success => {
                    self.telemetry_sink
                        .record_wait_for_lsn(WaitForLsnOutcome::Success, PoolRole::Standby);
                    Ok((standby, "standby_wait_for_lsn".to_string()))
                }
                WaitForLsnDecision::NotInRecovery => {
                    drop(standby);
                    self.handle_not_in_recovery(slot_idx, token, standby_tli)
                        .await
                }
                WaitForLsnDecision::Timeout => {
                    drop(standby);
                    self.telemetry_sink
                        .record_wait_for_lsn(WaitForLsnOutcome::Timeout, PoolRole::Standby);
                    self.fallback_read_to_primary(
                        Some(token),
                        standby_tli,
                        "primary_timeout_fallback",
                    )
                    .await
                }
            },
            Ok(Err(pg_err)) => {
                drop(standby);
                self.handle_standby_wait_failure(slot_idx, token, standby_tli, &pg_err)
                    .await
            }
            Err(_) => {
                let _ = managed::Object::take(standby);
                self.telemetry_sink
                    .record_wait_for_lsn(WaitForLsnOutcome::Timeout, PoolRole::Standby);
                self.fallback_read_to_primary(
                    Some(token),
                    standby_tli,
                    "primary_timeout_fallback",
                )
                .await
            }
        }
    }

    async fn handle_standby_wait_failure(
        &self,
        slot_idx: usize,
        token: CausalToken,
        standby_tli: u32,
        pg_err: &tokio_postgres::Error,
    ) -> Result<(StrataObject, String), RouterError> {
        let lower = pg_err.to_string().to_ascii_lowercase();
        if lower.contains("not in recovery") || lower.contains("recovery is not in progress") {
            self.handle_not_in_recovery(slot_idx, token, standby_tli)
                .await
        } else {
            self.telemetry_sink
                .record_wait_for_lsn(WaitForLsnOutcome::Timeout, PoolRole::Standby);
            self.fallback_read_to_primary(Some(token), standby_tli, "primary_timeout_fallback")
                .await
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

enum RecoveryCheckResult {
    Ok(bool),
    QueryFailed(String),
    TimedOut(String),
}

fn should_release_quarantined_standby(
    in_recovery: bool,
    standby_tli: u32,
    primary_tli: Option<u32>,
) -> bool {
    in_recovery && primary_tli.is_some_and(|p_tli| standby_tli == p_tli)
}

fn should_quarantine_on_tli_mismatch(standby_tli: u32, primary_tli: Option<u32>) -> bool {
    primary_tli.is_some_and(|p_tli| standby_tli != p_tli)
}

fn check_causal_timeline_fence(
    token_tli: u32,
    standby_tli: u32,
    primary_tli: Option<u32>,
) -> Result<u32, RouterError> {
    let Some(p_tli) = primary_tli else {
        return Err(RouterError::standby_timeline_fenced(standby_tli, token_tli));
    };
    if token_tli > p_tli {
        let reported_tli = if standby_tli == 0 { p_tli } else { standby_tli };
        return Err(RouterError::standby_timeline_fenced(reported_tli, token_tli));
    }
    Ok(p_tli)
}

fn should_probe_primary_failover(
    err: &RouterError,
    primary_slot_count: usize,
    global_available_permits: usize,
) -> bool {
    if primary_slot_count <= 1 {
        return false;
    }
    if err.is_pool_saturated() {
        return global_available_permits > 0;
    }
    true
}

enum StandbyAcquireOutcome {
    Standby(StrataObject),
    PrimaryFallback(StrataObject, String),
}

enum WaitForLsnDecision {
    Success,
    NotInRecovery,
    Timeout,
}

fn classify_wait_for_lsn_messages(msgs: Vec<SimpleQueryMessage>) -> WaitForLsnDecision {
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
        WaitForLsnDecision::Success
    } else if saw_not_in_recovery {
        WaitForLsnDecision::NotInRecovery
    } else {
        WaitForLsnDecision::Timeout
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hung_primary_probes_failover_only_when_global_permits_remain() {
        let sat = RouterError::pool_saturated();
        let backend = RouterError::Backend("connection refused".to_string());

        assert!(!should_probe_primary_failover(&sat, 1, 8));
        assert!(!should_probe_primary_failover(&sat, 2, 0));
        assert!(should_probe_primary_failover(&sat, 2, 1));
        assert!(should_probe_primary_failover(&backend, 2, 0));
        assert!(!should_probe_primary_failover(&backend, 1, 4));
    }

    #[test]
    fn read_only_sqlstate_25006_triggers_failover_only_when_multi_candidate() {
        assert!(is_read_only_sqlstate(Some("25006")));
        assert!(!is_read_only_sqlstate(Some("40001")));
        assert!(!is_read_only_sqlstate(None));

        assert!(!should_failover_on_read_only_sqlstate(Some("25006"), 1));
        assert!(should_failover_on_read_only_sqlstate(Some("25006"), 2));
        assert!(!should_failover_on_read_only_sqlstate(Some("42501"), 2));
        assert!(!should_failover_on_read_only_sqlstate(None, 2));
    }

    #[test]
    fn quarantine_reprober_fails_closed_when_primary_timeline_unknown_or_mismatched() {
        assert!(!should_release_quarantined_standby(true, 2, None));
        assert!(!should_release_quarantined_standby(true, 1, Some(2)));
        assert!(!should_release_quarantined_standby(true, 3, Some(2)));
        assert!(!should_release_quarantined_standby(false, 2, Some(2)));
        assert!(should_release_quarantined_standby(true, 2, Some(2)));
    }

    #[test]
    fn causal_timeline_fence_and_bogus_token_quarantine_guard_fail_closed() {
        // Failed primary timeline query must fail closed.
        assert!(matches!(
            check_causal_timeline_fence(1, 1, None),
            Err(RouterError::StandbyTimelineFenced { .. })
        ));
        // Future client token (999) against primary tli 2 must fail closed.
        assert!(matches!(
            check_causal_timeline_fence(999, 2, Some(2)),
            Err(RouterError::StandbyTimelineFenced {
                standby_tli: 2,
                client_tli: 999
            })
        ));
        // Primary-only fallback reports primary_tli when standby_tli == 0.
        assert!(matches!(
            check_causal_timeline_fence(999, 0, Some(2)),
            Err(RouterError::StandbyTimelineFenced {
                standby_tli: 2,
                client_tli: 999
            })
        ));
        assert_eq!(check_causal_timeline_fence(2, 2, Some(2)), Ok(2));

        // Healthy standby on primary timeline (2 == 2) must NOT be quarantined by bogus future token.
        assert!(!should_quarantine_on_tli_mismatch(2, Some(2)));
        // Unknown primary timeline must NOT quarantine standby.
        assert!(!should_quarantine_on_tli_mismatch(2, None));
        // Genuinely stale standby (1 != 2) MUST be quarantined immediately.
        assert!(should_quarantine_on_tli_mismatch(1, Some(2)));
    }

    #[tokio::test]
    async fn build_epoch_pool_keeps_sweeper_registration_alive_until_dropped() {
        let epoch = SchemaTypeEpochHandle::new();
        let (pool, coord) = epoch::build_epoch_pool_with_coordinator(
            "postgres://u:p@127.0.0.1:5432/app",
            1,
            epoch,
            true,
        )
        .expect("build standalone standby epoch pool");
        assert_eq!(coord.registered_pool_count(), 1);
        assert_eq!(coord.budget().effective_primary_floor(), 0);
        assert_eq!(coord.budget().standby_global_cap(), 1);

        let cloned = Arc::clone(&pool);
        drop(pool);
        assert_eq!(coord.registered_pool_count(), 1);

        drop(cloned);
        assert_eq!(coord.registered_pool_count(), 0);
    }

    #[tokio::test]
    async fn router_honors_explicit_max_standby_waiters_up_to_half_standby_cap() {
        let epoch = SchemaTypeEpochHandle::new();
        let sink = Arc::new(TelemetrySink::new());
        let budget = PoolBudgetConfig {
            global_max: 24,
            primary_floor: 8,
            ..PoolBudgetConfig::default()
        };
        // per_node_cap = 12, ceiling = (12 / 2).max(1) = 6.
        let r_capped_down = CausalReadRouter::with_config_and_max_waiters(
            &["postgres://u:p@127.0.0.1:5432/app".to_string()],
            &["postgres://u:p@127.0.0.1:5433/app".to_string()],
            budget.clone(),
            Some(2),
            epoch.clone(),
            Arc::clone(&sink),
        )
        .expect("router with explicit 2 waiters");
        assert_eq!(
            r_capped_down.standby_ring().slots()[0]
                .wait_sem
                .available_permits(),
            2
        );

        let r_capped_at_half = CausalReadRouter::with_config_and_max_waiters(
            &["postgres://u:p@127.0.0.1:5432/app".to_string()],
            &["postgres://u:p@127.0.0.1:5433/app".to_string()],
            budget,
            Some(100),
            epoch,
            sink,
        )
        .expect("router with explicit 100 waiters clamped to 6");
        assert_eq!(
            r_capped_at_half.standby_ring().slots()[0]
                .wait_sem
                .available_permits(),
            6
        );
    }

    #[tokio::test]
    async fn set_active_primary_index_quarantines_standbys_on_candidate_switch() {
        let epoch = SchemaTypeEpochHandle::new();
        let sink = Arc::new(TelemetrySink::new());
        let router = CausalReadRouter::with_config(
            &[
                "postgres://u:p@127.0.0.1:5432/app".to_string(),
                "postgres://u:p@127.0.0.1:5433/app".to_string(),
            ],
            &[
                "postgres://u:p@127.0.0.1:5434/app".to_string(),
                "postgres://u:p@127.0.0.1:5435/app".to_string(),
            ],
            PoolBudgetConfig::default(),
            epoch,
            sink,
        )
        .expect("router with two primary candidates and two standbys");

        assert_eq!(router.active_primary_index(), 0);
        assert_eq!(router.standby_ring().quarantined_count(), 0);
        let initial_gen = router.standby_ring().cutover_generation();

        // Keeping the default primary (0) must not quarantine healthy standbys.
        router.set_active_primary_index(0);
        assert_eq!(router.standby_ring().quarantined_count(), 0);
        assert_eq!(router.standby_ring().cutover_generation(), initial_gen);

        // Out-of-bounds index must be a no-op.
        router.set_active_primary_index(99);
        assert_eq!(router.active_primary_index(), 0);
        assert_eq!(router.standby_ring().quarantined_count(), 0);

        // Selecting a promoted primary candidate must quarantine all standbys
        // until the reprober verifies they follow the selected primary's timeline.
        router.set_active_primary_index(1);
        assert_eq!(router.active_primary_index(), 1);
        assert_eq!(router.standby_ring().quarantined_count(), 2);
        assert!(router.standby_ring().cutover_generation() > initial_gen);
    }
}
