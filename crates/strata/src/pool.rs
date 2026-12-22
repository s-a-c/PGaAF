//! Pod-wide bounded connection pool manager, multi-standby ring with active timeline
//! quarantine/reprobe, primary failover cutover, and token-bucket 503 circuit breaker
//! (`ADR-063` / `0530` §4.5 & §10.2).

use crate::telemetry::{PoolRole, PoolWaitOutcome, TelemetrySink};
use deadpool::managed::{self, Metrics, PoolError, RecycleError, RecycleResult};
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, watch};

/// Canonical STE100 error code for pool/breaker exhaustion (`0530` §10.3).
pub const ERR_GATEWAY_POOL_SATURATED_CODE: &str = "ERR_GATEWAY_POOL_SATURATED";

/// Canonical STE100 error detail for pool/breaker exhaustion (`0530` §10.3).
pub const ERR_GATEWAY_POOL_SATURATED_DETAIL: &str =
    "Database connection budget is exhausted. Retry the request after the Retry-After interval.";

/// Canonical STE100 error code for standby timeline fencing (`0530` §10.3).
pub const ERR_STANDBY_TIMELINE_FENCED_CODE: &str = "ERR_STANDBY_TIMELINE_FENCED";

/// Formats the canonical STE100 error detail for standby timeline fencing (`0530` §10.3).
pub fn format_standby_timeline_fenced(standby_tli: u32, client_tli: u32) -> String {
    format!(
        "Standby timeline '{standby_tli}' does not match client token timeline '{client_tli}'. Route the read to primary."
    )
}

/// Typed router/pool error allowing gateway surfaces to map saturation to HTTP `503 Retry-After: 1`
/// without fragile string matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouterError {
    PoolSaturated {
        detail: String,
    },
    StandbyTimelineFenced {
        standby_tli: u32,
        client_tli: u32,
    },
    Backend(String),
}

impl RouterError {
    pub fn pool_saturated() -> Self {
        Self::PoolSaturated {
            detail: ERR_GATEWAY_POOL_SATURATED_DETAIL.to_string(),
        }
    }

    pub fn standby_timeline_fenced(standby_tli: u32, client_tli: u32) -> Self {
        Self::StandbyTimelineFenced {
            standby_tli,
            client_tli,
        }
    }

    pub fn is_pool_saturated(&self) -> bool {
        matches!(self, Self::PoolSaturated { .. })
    }

    pub fn is_pool_saturated_str(msg: &str) -> bool {
        msg.contains(ERR_GATEWAY_POOL_SATURATED_CODE)
            || msg.contains(ERR_GATEWAY_POOL_SATURATED_DETAIL)
    }

    pub fn detail(&self) -> String {
        match self {
            Self::PoolSaturated { detail } => detail.clone(),
            Self::StandbyTimelineFenced {
                standby_tli,
                client_tli,
            } => format_standby_timeline_fenced(*standby_tli, *client_tli),
            Self::Backend(msg) => msg.clone(),
        }
    }
}

impl fmt::Display for RouterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PoolSaturated { detail } => {
                write!(f, "{ERR_GATEWAY_POOL_SATURATED_CODE}: {detail}")
            }
            Self::StandbyTimelineFenced {
                standby_tli,
                client_tli,
            } => write!(
                f,
                "{ERR_STANDBY_TIMELINE_FENCED_CODE}: {}",
                format_standby_timeline_fenced(*standby_tli, *client_tli)
            ),
            Self::Backend(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for RouterError {}

impl From<RouterError> for String {
    fn from(err: RouterError) -> Self {
        err.to_string()
    }
}

/// Pod-wide pool, sweeper, `WAIT FOR LSN`, and fallback circuit-breaker budgets (`ADR-063`).
#[derive(Debug, Clone, PartialEq)]
pub struct PoolBudgetConfig {
    /// Pod-wide physical connection cap (`PGAAF_POOL_GLOBAL_MAX`, default `32`).
    pub global_max: usize,
    /// Reserved primary connection floor (default `8`, clamped below `global_max` for small budgets).
    pub primary_floor: usize,
    /// Pool acquisition timeout in milliseconds (`PGAAF_POOL_ACQUIRE_TIMEOUT_MS`, default `500`).
    pub acquire_timeout_ms: u64,
    /// Idle connection TTL in seconds (`PGAAF_POOL_IDLE_TTL_SECS`, default `60`).
    pub idle_ttl_secs: u64,
    /// Maximum physical connection lifetime in seconds (`PGAAF_POOL_MAX_LIFETIME_SECS`, default `1800`).
    pub max_lifetime_secs: u64,
    /// Background `Pool::retain` sweeper interval in seconds (default `15`).
    pub sweeper_interval_secs: u64,
    /// Standby `WAIT FOR LSN` timeout in milliseconds (`PGAAF_WAIT_FOR_LSN_TIMEOUT_MS`, default `250`).
    pub wait_for_lsn_timeout_ms: u32,
    /// Primary fallback circuit-breaker burst capacity (`PGAAF_FALLBACK_BURST`, default `8`).
    pub fallback_burst: u32,
    /// Primary fallback circuit-breaker refill rate per second (`PGAAF_FALLBACK_REFILL_PER_SEC`, default `4.0`).
    pub fallback_refill_per_sec: f64,
    /// Quarantined standby reprobe interval in seconds (default `5`).
    pub reprobe_interval_secs: u64,
}

impl Default for PoolBudgetConfig {
    fn default() -> Self {
        Self {
            global_max: 32,
            primary_floor: 8,
            acquire_timeout_ms: 500,
            idle_ttl_secs: 60,
            max_lifetime_secs: 1800,
            sweeper_interval_secs: 15,
            wait_for_lsn_timeout_ms: 250,
            fallback_burst: 8,
            fallback_refill_per_sec: 4.0,
            reprobe_interval_secs: 5,
        }
    }
}

impl PoolBudgetConfig {
    /// Parses `PoolBudgetConfig` overrides from process environment variables.
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Parses `PoolBudgetConfig` overrides from a custom lookup closure (testable seam).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut cfg = Self::default();
        if let Some(v) = parse_opt::<usize>(&get, "PGAAF_POOL_GLOBAL_MAX")? {
            if v == 0 {
                return Err("PGAAF_POOL_GLOBAL_MAX must be >= 1".to_string());
            }
            cfg.global_max = v;
        }
        if let Some(v) = parse_opt::<u64>(&get, "PGAAF_POOL_ACQUIRE_TIMEOUT_MS")? {
            if v == 0 {
                return Err("PGAAF_POOL_ACQUIRE_TIMEOUT_MS must be >= 1".to_string());
            }
            cfg.acquire_timeout_ms = v;
        }
        if let Some(v) = parse_opt::<u64>(&get, "PGAAF_POOL_IDLE_TTL_SECS")? {
            cfg.idle_ttl_secs = v;
        }
        if let Some(v) = parse_opt::<u64>(&get, "PGAAF_POOL_MAX_LIFETIME_SECS")? {
            cfg.max_lifetime_secs = v;
        }
        if let Some(v) = parse_opt::<u32>(&get, "PGAAF_WAIT_FOR_LSN_TIMEOUT_MS")? {
            if v == 0 {
                return Err("PGAAF_WAIT_FOR_LSN_TIMEOUT_MS must be >= 1".to_string());
            }
            cfg.wait_for_lsn_timeout_ms = v;
        }
        if let Some(v) = parse_opt::<u32>(&get, "PGAAF_FALLBACK_BURST")? {
            cfg.fallback_burst = v;
        }
        if let Some(v) = parse_opt::<f64>(&get, "PGAAF_FALLBACK_REFILL_PER_SEC")? {
            if !v.is_finite() || v < 0.0 {
                return Err("PGAAF_FALLBACK_REFILL_PER_SEC must be a finite number >= 0".to_string());
            }
            cfg.fallback_refill_per_sec = v;
        }
        Ok(cfg)
    }

    /// Effective primary reserved floor, guaranteeing `>= 8` when `global_max >= 16` while
    /// leaving room for standby connections in small-budget chaos tests.
    pub fn effective_primary_floor(&self) -> usize {
        if self.global_max <= 1 {
            return self.global_max.max(1);
        }
        if self.primary_floor >= self.global_max {
            (self.global_max / 2).max(1)
        } else {
            self.primary_floor
        }
    }

    /// Per-node pool cap: `min(16, C_global / 2)` (at least `1`).
    pub fn per_node_cap(&self) -> usize {
        16usize.min((self.global_max / 2).max(1)).max(1)
    }

    /// Primary pool cap: allows primary to burst up to `min(16, global_max)` (and at least
    /// `effective_primary_floor`) by evicting idle standby connections when `global_sem` is contended.
    pub fn primary_pool_cap(&self) -> usize {
        16usize
            .min(self.global_max.max(1))
            .max(self.effective_primary_floor())
            .min(self.global_max.max(1))
    }

    /// Aggregate semaphore cap for all standby pools combined, preserving `effective_primary_floor`
    /// permits exclusively for primary traffic.
    pub fn standby_global_cap(&self) -> usize {
        self.global_max.saturating_sub(self.effective_primary_floor())
    }

    /// Per-standby `WAIT FOR LSN` concurrency cap: `50%` of the standby pool cap (at least `1`).
    pub fn standby_waiters_cap(&self) -> usize {
        (self.per_node_cap() / 2).max(1)
    }

    pub fn acquire_timeout(&self) -> Duration {
        Duration::from_millis(self.acquire_timeout_ms.max(1))
    }

    pub fn idle_ttl(&self) -> Duration {
        Duration::from_secs(self.idle_ttl_secs)
    }

    pub fn max_lifetime(&self) -> Duration {
        Duration::from_secs(self.max_lifetime_secs)
    }

    pub fn sweeper_interval(&self) -> Duration {
        Duration::from_secs(self.sweeper_interval_secs.max(1))
    }

    pub fn reprobe_interval(&self) -> Duration {
        Duration::from_secs(self.reprobe_interval_secs.max(1))
    }
}

/// Parses a comma-separated DSN list (`PGAAF_PRIMARY_DSNS` / `PGAAF_STANDBY_DSNS`), falling back
/// to a single DSN (`PGAAF_PRIMARY_DSN` / `PGAAF_STANDBY_DSN`) when the list is absent or empty.
pub fn parse_dsn_list(multi: Option<&str>, single: Option<&str>) -> Vec<String> {
    if let Some(raw) = multi {
        let parsed: Vec<String> = raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }
    single
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| vec![s.to_string()])
        .unwrap_or_default()
}

fn parse_opt<T>(
    get: &impl Fn(&str) -> Option<String>,
    key: &str,
) -> Result<Option<T>, String>
where
    T: std::str::FromStr,
    T::Err: fmt::Display,
{
    let Some(raw) = get(key) else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<T>()
        .map(Some)
        .map_err(|e| format!("invalid {key} '{trimmed}': {e}"))
}

/// Token-bucket circuit breaker gating standby-to-primary read fallbacks (`ADR-063`).
#[derive(Debug)]
pub struct FallbackTokenBucket {
    state: StdMutex<TokenBucketState>,
}

#[derive(Debug)]
struct TokenBucketState {
    capacity: f64,
    refill_per_sec: f64,
    tokens: f64,
    last_refill: Instant,
}

impl FallbackTokenBucket {
    pub fn new(burst: u32, refill_per_sec: f64) -> Self {
        Self::new_at(burst, refill_per_sec, Instant::now())
    }

    pub fn new_at(burst: u32, refill_per_sec: f64, now: Instant) -> Self {
        let capacity = f64::from(burst);
        let rate = if refill_per_sec.is_finite() && refill_per_sec >= 0.0 {
            refill_per_sec
        } else {
            0.0
        };
        Self {
            state: StdMutex::new(TokenBucketState {
                capacity,
                refill_per_sec: rate,
                tokens: capacity,
                last_refill: now,
            }),
        }
    }

    /// Consumes 1 token if available, returning `true` to permit primary fallback or `false`
    /// when the bucket is empty (caller must shed load with HTTP `503 Retry-After: 1`).
    pub fn try_consume(&self) -> bool {
        self.try_consume_at(Instant::now())
    }

    /// Deterministic timestamped variant for unit testing without wall-clock sleeps.
    pub fn try_consume_at(&self, now: Instant) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.capacity <= 0.0 {
            return false;
        }
        if now > guard.last_refill {
            let elapsed = now.duration_since(guard.last_refill).as_secs_f64();
            guard.tokens = (guard.tokens + elapsed * guard.refill_per_sec).min(guard.capacity);
            guard.last_refill = now;
        }
        if guard.tokens >= 1.0 {
            guard.tokens -= 1.0;
            true
        } else {
            false
        }
    }

    /// Returns the currently available token count (after refilling to `now`).
    pub fn available_tokens_at(&self, now: Instant) -> f64 {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if now > guard.last_refill {
            let elapsed = now.duration_since(guard.last_refill).as_secs_f64();
            guard.tokens = (guard.tokens + elapsed * guard.refill_per_sec).min(guard.capacity);
            guard.last_refill = now;
        }
        guard.tokens
    }
}

/// Error returned by [`BoundedManager`] when creating or recycling a physical connection.
#[derive(Debug)]
pub enum BoundedPoolError<E> {
    Saturated,
    Inner(E),
}

impl<E: fmt::Display> fmt::Display for BoundedPoolError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Saturated => write!(
                f,
                "{ERR_GATEWAY_POOL_SATURATED_CODE}: {ERR_GATEWAY_POOL_SATURATED_DETAIL}"
            ),
            Self::Inner(e) => write!(f, "{e}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for BoundedPoolError<E> {}

/// Physical connection wrapper holding RAII semaphore permit(s) and lifetime timestamps.
/// Dropping `BoundedClient` automatically releases its pod-wide `OwnedSemaphorePermit`.
#[derive(Debug)]
pub struct BoundedClient<T> {
    inner: T,
    conn_id: u64,
    _global_permit: OwnedSemaphorePermit,
    _standby_permit: Option<OwnedSemaphorePermit>,
    created_at: Instant,
    last_used_at: Instant,
    evicted_on_create: AtomicBool,
}

impl<T> BoundedClient<T> {
    pub fn created_at(&self) -> Instant {
        self.created_at
    }

    pub fn last_used_at(&self) -> Instant {
        self.last_used_at
    }

    /// Returns `true` once if this connection was created after triggering cross-pool LRU eviction.
    pub(crate) fn take_evicted_on_create(&self) -> bool {
        self.evicted_on_create.swap(false, Ordering::AcqRel)
    }
}

impl<T> Deref for BoundedClient<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<T> DerefMut for BoundedClient<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

struct RegisteredPool<M: managed::Manager + Send + Sync + 'static> {
    role: PoolRole,
    pool: Weak<managed::Pool<BoundedManager<M>>>,
}

struct CoordinatorShared<M: managed::Manager + Send + Sync + 'static> {
    budget: PoolBudgetConfig,
    global_sem: Arc<Semaphore>,
    standby_cap_sem: Arc<Semaphore>,
    evict_notify: Arc<Notify>,
    any_evict_demand: Arc<AtomicUsize>,
    standby_evict_demand: Arc<AtomicUsize>,
    registry: Arc<StdMutex<Vec<RegisteredPool<M>>>>,
    telemetry: Arc<TelemetrySink>,
    next_conn_id: AtomicU64,
    shutdown_tx: watch::Sender<bool>,
}

impl<M: managed::Manager + Send + Sync + 'static> Drop for CoordinatorShared<M> {
    fn drop(&mut self) {
        self.shutdown_tx.send_replace(true);
        self.evict_notify.notify_waiters();
    }
}

/// Shared pod-wide pool coordinator owning `global_sem`, `Weak<Pool>` registry, single-flight
/// `Notify` cross-pool LRU evictor, and the `15s` `Pool::retain` TTL sweeper.
pub struct BoundedPoolCoordinator<M: managed::Manager + Send + Sync + 'static> {
    shared: Arc<CoordinatorShared<M>>,
}

impl<M: managed::Manager + Send + Sync + 'static> Clone for BoundedPoolCoordinator<M> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<M: managed::Manager + Send + Sync + 'static> BoundedPoolCoordinator<M> {
    pub fn new(budget: PoolBudgetConfig, telemetry: Arc<TelemetrySink>) -> Self {
        let global_sem = Arc::new(Semaphore::new(budget.global_max.max(1)));
        let standby_cap_sem = Arc::new(Semaphore::new(budget.standby_global_cap()));
        let evict_notify = Arc::new(Notify::new());
        let any_evict_demand = Arc::new(AtomicUsize::new(0));
        let standby_evict_demand = Arc::new(AtomicUsize::new(0));
        let registry = Arc::new(StdMutex::new(Vec::new()));
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        let shared = Arc::new(CoordinatorShared {
            budget: budget.clone(),
            global_sem: Arc::clone(&global_sem),
            standby_cap_sem: Arc::clone(&standby_cap_sem),
            evict_notify: Arc::clone(&evict_notify),
            any_evict_demand: Arc::clone(&any_evict_demand),
            standby_evict_demand: Arc::clone(&standby_evict_demand),
            registry: Arc::clone(&registry),
            telemetry,
            next_conn_id: AtomicU64::new(1),
            shutdown_tx,
        });

        // Spawn background tasks only when inside a Tokio runtime (always true for async callers).
        if tokio::runtime::Handle::try_current().is_ok() {
            Self::spawn_evictor(
                Arc::clone(&registry),
                Arc::clone(&evict_notify),
                Arc::clone(&any_evict_demand),
                Arc::clone(&standby_evict_demand),
                shutdown_rx.clone(),
            );
            Self::spawn_sweeper(
                Arc::clone(&registry),
                budget.idle_ttl(),
                budget.max_lifetime(),
                budget.sweeper_interval(),
                shutdown_rx,
            );
        }

        Self { shared }
    }

    pub fn budget(&self) -> &PoolBudgetConfig {
        &self.shared.budget
    }

    pub fn telemetry(&self) -> &Arc<TelemetrySink> {
        &self.shared.telemetry
    }

    pub fn global_available_permits(&self) -> usize {
        self.shared.global_sem.available_permits()
    }

    pub fn standby_available_permits(&self) -> usize {
        self.shared.standby_cap_sem.available_permits()
    }

    /// Builds a [`BoundedManager`]-backed pool, registers a `Weak<Pool>` handle in the shared
    /// coordinator registry, and returns the `Arc<Pool>`.
    pub fn build_pool(
        &self,
        inner: M,
        role: PoolRole,
        max_size: usize,
    ) -> Result<Arc<managed::Pool<BoundedManager<M>>>, String> {
        let mgr = BoundedManager {
            inner,
            role,
            shared: Arc::clone(&self.shared),
        };
        let pool = managed::Pool::builder(mgr)
            .max_size(max_size.max(1))
            .build()
            .map_err(|e| format!("failed to build bounded pool: {e}"))?;
        let pool = Arc::new(pool);

        // Lock-ordering invariant: registry lock is held ONLY to push a Weak handle and prune
        // dead handles — never across any `.await` or `Pool::retain`.
        {
            let mut guard = self
                .shared
                .registry
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard.retain(|entry| entry.pool.strong_count() > 0);
            guard.push(RegisteredPool {
                role,
                pool: Arc::downgrade(&pool),
            });
        }
        Ok(pool)
    }

    /// Acquires a pooled connection from `pool` bounded by `acquire_timeout`, recording
    /// `pgaaf_pool_wait_ms` into `TelemetrySink`.
    pub async fn get_checked(
        &self,
        pool: &managed::Pool<BoundedManager<M>>,
        role: PoolRole,
    ) -> Result<managed::Object<BoundedManager<M>>, RouterError>
    where
        M::Error: fmt::Display,
    {
        let started = Instant::now();
        let timeout = self.shared.budget.acquire_timeout();
        match tokio::time::timeout(timeout, pool.get()).await {
            Ok(Ok(obj)) => {
                let outcome = if obj.take_evicted_on_create() {
                    PoolWaitOutcome::EvictedRetry
                } else {
                    PoolWaitOutcome::Acquired
                };
                self.shared.telemetry.record_pool_wait_ms(
                    role,
                    outcome,
                    started.elapsed().as_secs_f64() * 1000.0,
                );
                Ok(obj)
            }
            Ok(Err(PoolError::Backend(BoundedPoolError::Saturated)))
            | Ok(Err(PoolError::Timeout(_)))
            | Err(_) => {
                self.shared.telemetry.record_pool_wait_ms(
                    role,
                    PoolWaitOutcome::Timeout,
                    started.elapsed().as_secs_f64() * 1000.0,
                );
                Err(RouterError::pool_saturated())
            }
            Ok(Err(other)) => Err(RouterError::Backend(format!("pool error: {other}"))),
        }
    }

    /// Triggers one synchronous LRU idle eviction pass across all registered pools.
    /// Returns `true` if an idle connection was evicted.
    pub fn evict_one_lru_idle(&self) -> bool {
        evict_one_lru_idle_from_registry(&self.shared.registry, None)
    }

    /// Runs one TTL/lifetime sweep pass across all registered pools.
    pub fn sweep_expired_now(&self) {
        sweep_registry_once(
            &self.shared.registry,
            self.shared.budget.idle_ttl(),
            self.shared.budget.max_lifetime(),
        );
    }

    fn spawn_evictor(
        registry: Arc<StdMutex<Vec<RegisteredPool<M>>>>,
        evict_notify: Arc<Notify>,
        any_evict_demand: Arc<AtomicUsize>,
        standby_evict_demand: Arc<AtomicUsize>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    _ = evict_notify.notified() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                        let _ = drain_eviction_demand(
                            &registry,
                            &any_evict_demand,
                            &standby_evict_demand,
                        );
                    }
                }
            }
        });
    }

    fn spawn_sweeper(
        registry: Arc<StdMutex<Vec<RegisteredPool<M>>>>,
        idle_ttl: Duration,
        max_lifetime: Duration,
        interval: Duration,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            // Skip immediate first tick at t=0.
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
                        sweep_registry_once(&registry, idle_ttl, max_lifetime);
                    }
                }
            }
        });
    }
}

/// Snapshots live `Arc<Pool>` handles from `registry` without holding the lock during `retain`.
fn snapshot_live_pools<M: managed::Manager + Send + Sync + 'static>(
    registry: &StdMutex<Vec<RegisteredPool<M>>>,
) -> Vec<(PoolRole, Arc<managed::Pool<BoundedManager<M>>>)> {
    let mut guard = registry.lock().unwrap_or_else(|e| e.into_inner());
    guard.retain(|entry| entry.pool.strong_count() > 0);
    guard
        .iter()
        .filter_map(|entry| entry.pool.upgrade().map(|p| (entry.role, p)))
        .collect()
}

/// Evicts the single longest-idle connection across registered pools (ordered by deadpool's
/// `metrics.last_used()` idle duration, preferring standby pools on ties) without ever holding
/// the registry lock during `Pool::retain`. When `role_filter` is `Some(role)`, only pools
/// matching that role are considered.
fn evict_one_lru_idle_from_registry<M: managed::Manager + Send + Sync + 'static>(
    registry: &StdMutex<Vec<RegisteredPool<M>>>,
    role_filter: Option<PoolRole>,
) -> bool {
    let pools = snapshot_live_pools(registry);
    let mut best: Option<(usize, u8, Duration, u64)> = None;

    for (idx, (role, pool)) in pools.iter().enumerate() {
        if let Some(required) = role_filter
            && *role != required
        {
            continue;
        }
        let role_rank: u8 = match role {
            PoolRole::Standby => 0,
            PoolRole::Primary => 1,
        };
        pool.retain(|client, metrics| {
            let idle = metrics.last_used();
            let candidate = (idx, role_rank, idle, client.conn_id);
            let replace = match best {
                None => true,
                Some((_, best_rank, best_idle, best_id)) => {
                    idle > best_idle
                        || (idle == best_idle && role_rank < best_rank)
                        || (idle == best_idle && role_rank == best_rank && client.conn_id < best_id)
                }
            };
            if replace {
                best = Some(candidate);
            }
            true
        });
    }

    let Some((victim_idx, _, _, victim_conn_id)) = best else {
        return false;
    };

    let mut evicted = false;
    pools[victim_idx].1.retain(|client, _| {
        if client.conn_id == victim_conn_id {
            evicted = true;
            false
        } else {
            true
        }
    });
    evicted
}

/// Drains accumulated eviction demand counters in a single wakeup pass, preferring standby
/// demand first and stopping early once no idle connection can be evicted.
fn drain_eviction_demand<M: managed::Manager + Send + Sync + 'static>(
    registry: &StdMutex<Vec<RegisteredPool<M>>>,
    any_evict_demand: &AtomicUsize,
    standby_evict_demand: &AtomicUsize,
) -> usize {
    let mut evicted_total = 0usize;
    let mut standby_remaining = standby_evict_demand.swap(0, Ordering::AcqRel);
    let mut any_remaining = any_evict_demand.swap(0, Ordering::AcqRel);

    while standby_remaining > 0 {
        standby_remaining -= 1;
        if evict_one_lru_idle_from_registry(registry, Some(PoolRole::Standby)) {
            evicted_total += 1;
        } else {
            break;
        }
    }

    while any_remaining > 0 {
        any_remaining -= 1;
        if evict_one_lru_idle_from_registry(registry, None) {
            evicted_total += 1;
        } else {
            break;
        }
    }

    evicted_total
}

/// Evicts idle connections exceeding `idle_ttl` or `max_lifetime` across all live pools.
fn sweep_registry_once<M: managed::Manager + Send + Sync + 'static>(
    registry: &StdMutex<Vec<RegisteredPool<M>>>,
    idle_ttl: Duration,
    max_lifetime: Duration,
) {
    let pools = snapshot_live_pools(registry);
    let now = Instant::now();
    for (_, pool) in pools {
        pool.retain(|client, metrics| {
            let age = now.saturating_duration_since(client.created_at);
            let idle = metrics.last_used();
            age < max_lifetime && idle < idle_ttl
        });
    }
}

/// `deadpool::managed::Manager` wrapper enforcing pod-wide semaphore budgeting, single-flight
/// cross-pool LRU idle eviction, and per-connection `idle_ttl`/`max_lifetime` recycling (`ADR-063`).
pub struct BoundedManager<M: managed::Manager + Send + Sync + 'static> {
    inner: M,
    role: PoolRole,
    shared: Arc<CoordinatorShared<M>>,
}

impl<M: managed::Manager + Send + Sync + 'static> fmt::Debug for BoundedManager<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundedManager")
            .field("role", &self.role)
            .finish()
    }
}

impl<M> managed::Manager for BoundedManager<M>
where
    M: managed::Manager + Send + Sync + 'static,
    M::Type: Send + 'static,
    M::Error: Send + 'static,
{
    type Type = BoundedClient<M::Type>;
    type Error = BoundedPoolError<M::Error>;

    async fn create(&self) -> Result<Self::Type, Self::Error> {
        let timeout = self.shared.budget.acquire_timeout();
        let deadline = tokio::time::Instant::now() + timeout;
        let mut evicted_retry = false;

        // 1. Standbys must acquire a standby-cap permit first so primary always keeps its floor.
        let standby_permit = if self.role == PoolRole::Standby {
            match Arc::clone(&self.shared.standby_cap_sem).try_acquire_owned() {
                Ok(p) => Some(p),
                Err(_) => {
                    evicted_retry = true;
                    self.shared
                        .standby_evict_demand
                        .fetch_add(1, Ordering::AcqRel);
                    self.shared.evict_notify.notify_one();
                    match tokio::time::timeout_at(
                        deadline,
                        Arc::clone(&self.shared.standby_cap_sem).acquire_owned(),
                    )
                    .await
                    {
                        Ok(Ok(p)) => Some(p),
                        _ => return Err(BoundedPoolError::Saturated),
                    }
                }
            }
        } else {
            None
        };

        // 2. Acquire pod-wide global permit (triggering single-flight cross-pool LRU eviction on contention).
        let global_permit = match Arc::clone(&self.shared.global_sem).try_acquire_owned() {
            Ok(p) => p,
            Err(_) => {
                evicted_retry = true;
                self.shared
                    .any_evict_demand
                    .fetch_add(1, Ordering::AcqRel);
                self.shared.evict_notify.notify_one();
                match tokio::time::timeout_at(
                    deadline,
                    Arc::clone(&self.shared.global_sem).acquire_owned(),
                )
                .await
                {
                    Ok(Ok(p)) => p,
                    _ => return Err(BoundedPoolError::Saturated),
                }
            }
        };

        let inner = self.inner.create().await.map_err(BoundedPoolError::Inner)?;
        let now = Instant::now();
        let conn_id = self.shared.next_conn_id.fetch_add(1, Ordering::Relaxed);
        Ok(BoundedClient {
            inner,
            conn_id,
            _global_permit: global_permit,
            _standby_permit: standby_permit,
            created_at: now,
            last_used_at: now,
            evicted_on_create: AtomicBool::new(evicted_retry),
        })
    }

    async fn recycle(
        &self,
        obj: &mut Self::Type,
        metrics: &Metrics,
    ) -> RecycleResult<Self::Error> {
        let now = Instant::now();
        let age = now.saturating_duration_since(obj.created_at);
        let idle = metrics.last_used();
        if age >= self.shared.budget.max_lifetime() || idle >= self.shared.budget.idle_ttl() {
            return Err(RecycleError::message(
                "connection exceeded idle_ttl or max_lifetime",
            ));
        }

        self.inner
            .recycle(&mut obj.inner, metrics)
            .await
            .map_err(|err| match err {
                RecycleError::Message(msg) => RecycleError::Message(msg),
                RecycleError::Backend(e) => RecycleError::Backend(BoundedPoolError::Inner(e)),
            })?;
        obj.last_used_at = Instant::now();
        Ok(())
    }

    fn detach(&self, obj: &mut Self::Type) {
        self.inner.detach(&mut obj.inner);
    }
}

/// Slot state for a single standby node inside [`MultiStandbyRing`].
pub struct StandbySlot<M: managed::Manager + Send + Sync + 'static> {
    pub dsn: String,
    pub pool: Arc<managed::Pool<BoundedManager<M>>>,
    pub wait_sem: Arc<Semaphore>,
    quarantined: AtomicBool,
    last_known_tli: AtomicU32,
}

impl<M: managed::Manager + Send + Sync + 'static> StandbySlot<M> {
    pub fn new(
        dsn: String,
        pool: Arc<managed::Pool<BoundedManager<M>>>,
        max_waiters: usize,
    ) -> Self {
        Self {
            dsn,
            pool,
            wait_sem: Arc::new(Semaphore::new(max_waiters.max(1))),
            quarantined: AtomicBool::new(false),
            last_known_tli: AtomicU32::new(0),
        }
    }

    pub fn is_quarantined(&self) -> bool {
        self.quarantined.load(Ordering::Acquire)
    }

    pub fn quarantine(&self) {
        self.quarantined.store(true, Ordering::Release);
    }

    pub fn mark_healthy(&self, tli: u32) {
        self.last_known_tli.store(tli, Ordering::Release);
        self.quarantined.store(false, Ordering::Release);
    }

    pub fn last_known_tli(&self) -> u32 {
        self.last_known_tli.load(Ordering::Acquire)
    }
}

/// Multi-standby round-robin ring with active timeline quarantine (`ADR-063`).
pub struct MultiStandbyRing<M: managed::Manager + Send + Sync + 'static> {
    slots: Vec<Arc<StandbySlot<M>>>,
    cursor: AtomicUsize,
}

impl<M: managed::Manager + Send + Sync + 'static> MultiStandbyRing<M> {
    pub fn new(slots: Vec<Arc<StandbySlot<M>>>) -> Self {
        Self {
            slots,
            cursor: AtomicUsize::new(0),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn slots(&self) -> &[Arc<StandbySlot<M>>] {
        &self.slots
    }

    /// Selects the next non-quarantined standby slot in round-robin order.
    pub fn next_healthy(&self) -> Option<(usize, Arc<StandbySlot<M>>)> {
        let len = self.slots.len();
        if len == 0 {
            return None;
        }
        let start = self.cursor.fetch_add(1, Ordering::Relaxed) % len;
        for offset in 0..len {
            let idx = (start + offset) % len;
            let slot = &self.slots[idx];
            if !slot.is_quarantined() {
                return Some((idx, Arc::clone(slot)));
            }
        }
        None
    }

    /// Quarantines slot `idx` immediately (e.g., on `tli_mismatch` or `not in recovery`).
    pub fn quarantine_slot(&self, idx: usize) {
        if let Some(slot) = self.slots.get(idx) {
            slot.quarantine();
        }
    }

    /// Returns the number of currently quarantined standby slots.
    pub fn quarantined_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_quarantined()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::AtomicUsize;

    #[derive(Debug, Default)]
    struct FakeManager {
        created: Arc<AtomicUsize>,
    }

    #[derive(Debug)]
    struct FakeConn(#[allow(dead_code)] usize);

    #[derive(Debug)]
    struct FakeErr;

    impl fmt::Display for FakeErr {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "fake error")
        }
    }

    impl std::error::Error for FakeErr {}

    impl managed::Manager for FakeManager {
        type Type = FakeConn;
        type Error = FakeErr;

        async fn create(&self) -> Result<Self::Type, Self::Error> {
            let id = self.created.fetch_add(1, Ordering::Relaxed);
            Ok(FakeConn(id))
        }

        async fn recycle(
            &self,
            _obj: &mut Self::Type,
            _metrics: &Metrics,
        ) -> RecycleResult<Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn pool_budget_config_parses_defaults_and_env_overrides() {
        let defaults = PoolBudgetConfig::from_lookup(|_| None).expect("default config");
        assert_eq!(defaults.global_max, 32);
        assert_eq!(defaults.effective_primary_floor(), 8);
        assert_eq!(defaults.per_node_cap(), 16);
        assert_eq!(defaults.standby_global_cap(), 24);
        assert_eq!(defaults.standby_waiters_cap(), 8);
        assert_eq!(defaults.acquire_timeout_ms, 500);
        assert_eq!(defaults.idle_ttl_secs, 60);
        assert_eq!(defaults.max_lifetime_secs, 1800);
        assert_eq!(defaults.wait_for_lsn_timeout_ms, 250);
        assert_eq!(defaults.fallback_burst, 8);
        assert!((defaults.fallback_refill_per_sec - 4.0).abs() < f64::EPSILON);

        let overrides = HashMap::from([
            ("PGAAF_POOL_GLOBAL_MAX", "12"),
            ("PGAAF_POOL_ACQUIRE_TIMEOUT_MS", "150"),
            ("PGAAF_POOL_IDLE_TTL_SECS", "5"),
            ("PGAAF_POOL_MAX_LIFETIME_SECS", "60"),
            ("PGAAF_WAIT_FOR_LSN_TIMEOUT_MS", "100"),
            ("PGAAF_FALLBACK_BURST", "3"),
            ("PGAAF_FALLBACK_REFILL_PER_SEC", "1.5"),
        ]);
        let custom = PoolBudgetConfig::from_lookup(|k| overrides.get(k).map(|s| (*s).to_string()))
            .expect("custom config");
        assert_eq!(custom.global_max, 12);
        assert_eq!(custom.per_node_cap(), 6);
        assert_eq!(custom.acquire_timeout_ms, 150);
        assert_eq!(custom.idle_ttl_secs, 5);
        assert_eq!(custom.max_lifetime_secs, 60);
        assert_eq!(custom.wait_for_lsn_timeout_ms, 100);
        assert_eq!(custom.fallback_burst, 3);
        assert!((custom.fallback_refill_per_sec - 1.5).abs() < f64::EPSILON);
    }

    #[test]
    fn parse_dsn_list_prefers_comma_list_and_falls_back_to_single() {
        assert_eq!(
            parse_dsn_list(
                Some("postgres://a/db, postgres://b/db , "),
                Some("postgres://fallback/db")
            ),
            vec!["postgres://a/db", "postgres://b/db"]
        );
        assert_eq!(
            parse_dsn_list(Some("  "), Some("postgres://fallback/db")),
            vec!["postgres://fallback/db"]
        );
        assert!(parse_dsn_list(None, None).is_empty());
    }

    #[test]
    fn fallback_token_bucket_consumes_burst_sheds_when_empty_and_refills() {
        let t0 = Instant::now();
        let bucket = FallbackTokenBucket::new_at(2, 4.0, t0);

        assert!(bucket.try_consume_at(t0));
        assert!(bucket.try_consume_at(t0));
        assert!(!bucket.try_consume_at(t0), "3rd immediate fallback must trip 503");

        // After 250ms at 4 tokens/sec, 1 token has refilled.
        let t1 = t0 + Duration::from_millis(250);
        assert!(bucket.try_consume_at(t1));
        assert!(!bucket.try_consume_at(t1));

        // Zero-burst bucket always fails closed.
        let zero = FallbackTokenBucket::new_at(0, 0.0, t0);
        assert!(!zero.try_consume_at(t0 + Duration::from_secs(10)));
    }

    #[tokio::test]
    async fn bounded_manager_enforces_global_cap_primary_floor_and_cross_pool_lru_eviction() {
        let budget = PoolBudgetConfig {
            global_max: 4,
            primary_floor: 2,
            acquire_timeout_ms: 200,
            idle_ttl_secs: 60,
            max_lifetime_secs: 1800,
            sweeper_interval_secs: 60,
            ..PoolBudgetConfig::default()
        };
        let sink = Arc::new(TelemetrySink::new());
        let coord = BoundedPoolCoordinator::new(budget, Arc::clone(&sink));

        let primary = coord
            .build_pool(FakeManager::default(), PoolRole::Primary, 4)
            .unwrap();
        let standby = coord
            .build_pool(FakeManager::default(), PoolRole::Standby, 4)
            .unwrap();

        // Standby can acquire at most global_max - primary_floor = 2 connections.
        let s1 = coord.get_checked(&standby, PoolRole::Standby).await.unwrap();
        let s2 = coord.get_checked(&standby, PoolRole::Standby).await.unwrap();
        assert_eq!(coord.standby_available_permits(), 0);
        assert_eq!(coord.global_available_permits(), 2);

        // 3rd standby acquisition must time out with PoolSaturated while primary still has its floor!
        let s3_err = coord
            .get_checked(&standby, PoolRole::Standby)
            .await
            .expect_err("standby must respect primary floor");
        assert!(s3_err.is_pool_saturated());

        // Primary can still acquire its 2 reserved permits immediately!
        let p1 = coord.get_checked(&primary, PoolRole::Primary).await.unwrap();
        let p2 = coord.get_checked(&primary, PoolRole::Primary).await.unwrap();
        assert_eq!(coord.global_available_permits(), 0);

        // Return both standby connections so they sit idle in standby_pool (holding 2 global permits).
        drop(s1);
        drop(s2);
        assert_eq!(standby.status().available, 2);

        // Now primary requests a 3rd connection: global_sem is 0, so single-flight LRU evictor
        // must evict an idle standby connection and unblock primary!
        let p3 = coord
            .get_checked(&primary, PoolRole::Primary)
            .await
            .expect("cross-pool LRU eviction should free permit for primary");
        assert_eq!(standby.status().size, 1);

        let prom = sink.render_prometheus();
        assert!(
            prom.contains("pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"evicted_retry\"} 1"),
            "expected evicted_retry metric, got:\n{prom}"
        );
        assert!(
            prom.contains("pgaaf_pool_wait_ms_count{pool_role=\"standby\",outcome=\"timeout\"} 1"),
            "expected standby timeout metric, got:\n{prom}"
        );

        drop(p1);
        drop(p2);
        drop(p3);
    }

    #[tokio::test]
    async fn bounded_manager_sweeper_evicts_expired_idle_connections_and_releases_permits() {
        let budget = PoolBudgetConfig {
            global_max: 4,
            primary_floor: 2,
            acquire_timeout_ms: 200,
            idle_ttl_secs: 1,
            max_lifetime_secs: 60,
            sweeper_interval_secs: 1,
            ..PoolBudgetConfig::default()
        };
        let sink = Arc::new(TelemetrySink::new());
        let coord = BoundedPoolCoordinator::new(budget, sink);
        let pool = coord
            .build_pool(FakeManager::default(), PoolRole::Primary, 2)
            .unwrap();

        let c1 = coord.get_checked(&pool, PoolRole::Primary).await.unwrap();
        let c2 = coord.get_checked(&pool, PoolRole::Primary).await.unwrap();
        assert_eq!(coord.global_available_permits(), 2);
        drop(c1);
        drop(c2);
        // Idle connections still hold permits until swept.
        assert_eq!(coord.global_available_permits(), 2);

        // Wait past idle_ttl_secs + sweeper_interval_secs and verify permits are reclaimed.
        tokio::time::sleep(Duration::from_millis(2200)).await;
        assert_eq!(pool.status().size, 0);
        assert_eq!(coord.global_available_permits(), 4);
    }

    #[tokio::test]
    async fn multi_standby_ring_round_robins_quarantines_and_recovers_slots() {
        let sink = Arc::new(TelemetrySink::new());
        let coord = BoundedPoolCoordinator::new(PoolBudgetConfig::default(), sink);
        let p0 = coord
            .build_pool(FakeManager::default(), PoolRole::Standby, 4)
            .unwrap();
        let p1 = coord
            .build_pool(FakeManager::default(), PoolRole::Standby, 4)
            .unwrap();

        let ring = MultiStandbyRing::new(vec![
            Arc::new(StandbySlot::new("postgres://s0/db".into(), p0, 2)),
            Arc::new(StandbySlot::new("postgres://s1/db".into(), p1, 2)),
        ]);

        let (i0, _) = ring.next_healthy().unwrap();
        let (i1, _) = ring.next_healthy().unwrap();
        assert_ne!(i0, i1);

        // Quarantine slot 0 -> all reads select slot 1.
        ring.quarantine_slot(0);
        assert_eq!(ring.quarantined_count(), 1);
        for _ in 0..4 {
            let (idx, slot) = ring.next_healthy().unwrap();
            assert_eq!(idx, 1);
            assert_eq!(slot.dsn, "postgres://s1/db");
        }

        // Quarantine slot 1 too -> ring returns None (route to primary).
        ring.quarantine_slot(1);
        assert!(ring.next_healthy().is_none());

        // Reprobe recovers slot 0 -> ring selects slot 0 again.
        ring.slots()[0].mark_healthy(2);
        assert_eq!(ring.quarantined_count(), 1);
        let (idx, slot) = ring.next_healthy().unwrap();
        assert_eq!(idx, 0);
        assert_eq!(slot.last_known_tli(), 2);
    }

    #[tokio::test]
    async fn standby_cap_contention_evicts_idle_standby_even_when_older_primary_exists() {
        let budget = PoolBudgetConfig {
            global_max: 4,
            primary_floor: 2,
            acquire_timeout_ms: 300,
            idle_ttl_secs: 60,
            max_lifetime_secs: 1800,
            sweeper_interval_secs: 60,
            ..PoolBudgetConfig::default()
        };
        let sink = Arc::new(TelemetrySink::new());
        let coord = BoundedPoolCoordinator::new(budget, sink);

        let primary = coord
            .build_pool(FakeManager::default(), PoolRole::Primary, 2)
            .unwrap();
        let standby1 = coord
            .build_pool(FakeManager::default(), PoolRole::Standby, 2)
            .unwrap();
        let standby2 = coord
            .build_pool(FakeManager::default(), PoolRole::Standby, 2)
            .unwrap();

        // Create and return an idle primary connection FIRST so it is strictly older idle.
        let p1 = coord.get_checked(&primary, PoolRole::Primary).await.unwrap();
        drop(p1);
        tokio::time::sleep(Duration::from_millis(25)).await;

        // Exhaust standby_cap_sem (2 permits) on standby1, then return s1 so it sits idle.
        let s1 = coord.get_checked(&standby1, PoolRole::Standby).await.unwrap();
        let s2 = coord.get_checked(&standby1, PoolRole::Standby).await.unwrap();
        assert_eq!(coord.standby_available_permits(), 0);
        drop(s1);
        assert_eq!(standby1.status().available, 1);

        // standby2 contends on standby_cap_sem: evictor MUST evict standby1's idle connection
        // (freeing a standby_cap_sem permit) rather than the older idle primary connection!
        let s3 = coord
            .get_checked(&standby2, PoolRole::Standby)
            .await
            .expect("standby-cap contention must evict idle standby");

        assert_eq!(primary.status().size, 1, "older idle primary must not be evicted");
        assert_eq!(standby1.status().size, 1, "idle standby1 connection must be evicted");
        assert_eq!(standby2.status().size, 1);

        drop(s2);
        drop(s3);
    }

    #[tokio::test]
    async fn lru_eviction_orders_by_metrics_last_used_and_enforces_max_lifetime() {
        let budget = PoolBudgetConfig {
            global_max: 2,
            primary_floor: 1,
            acquire_timeout_ms: 200,
            idle_ttl_secs: 60,
            max_lifetime_secs: 1,
            sweeper_interval_secs: 60,
            ..PoolBudgetConfig::default()
        };
        let sink = Arc::new(TelemetrySink::new());
        let coord = BoundedPoolCoordinator::new(budget, sink);
        let mgr = FakeManager::default();
        let created = Arc::clone(&mgr.created);
        let pool = coord.build_pool(mgr, PoolRole::Primary, 2).unwrap();

        let c1 = coord.get_checked(&pool, PoolRole::Primary).await.unwrap();
        let c1_id = c1.0;
        tokio::time::sleep(Duration::from_millis(25)).await;
        let c2 = coord.get_checked(&pool, PoolRole::Primary).await.unwrap();
        let c2_id = c2.0;
        drop(c1);
        drop(c2);

        // c1 has larger metrics.last_used() than c2, so LRU eviction must evict c1 and keep c2.
        assert!(coord.evict_one_lru_idle());
        assert_eq!(pool.status().size, 1);
        let remaining = coord.get_checked(&pool, PoolRole::Primary).await.unwrap();
        assert_eq!(remaining.0, c2_id, "newer connection must survive LRU eviction");
        assert_ne!(remaining.0, c1_id);
        drop(remaining);

        // Once created_at exceeds max_lifetime_secs (1s), recycle must replace the connection.
        tokio::time::sleep(Duration::from_millis(1100)).await;
        let before = created.load(Ordering::Relaxed);
        let refreshed = coord.get_checked(&pool, PoolRole::Primary).await.unwrap();
        assert_eq!(
            created.load(Ordering::Relaxed),
            before + 1,
            "connection exceeding max_lifetime must be replaced on recycle"
        );
        drop(refreshed);
    }

    #[tokio::test]
    async fn coalesced_eviction_demand_reclaims_multiple_idle_connections_for_concurrent_waiters() {
        let budget = PoolBudgetConfig {
            global_max: 4,
            primary_floor: 2,
            acquire_timeout_ms: 400,
            idle_ttl_secs: 60,
            max_lifetime_secs: 1800,
            sweeper_interval_secs: 60,
            ..PoolBudgetConfig::default()
        };
        let sink = Arc::new(TelemetrySink::new());
        let coord = BoundedPoolCoordinator::new(budget, sink);

        let primary = coord
            .build_pool(FakeManager::default(), PoolRole::Primary, 4)
            .unwrap();
        let standby = coord
            .build_pool(FakeManager::default(), PoolRole::Standby, 2)
            .unwrap();

        // Populate 2 idle standby connections and 2 active primary connections (global_sem == 0).
        let s1 = coord.get_checked(&standby, PoolRole::Standby).await.unwrap();
        let s2 = coord.get_checked(&standby, PoolRole::Standby).await.unwrap();
        let p1 = coord.get_checked(&primary, PoolRole::Primary).await.unwrap();
        let p2 = coord.get_checked(&primary, PoolRole::Primary).await.unwrap();
        drop(s1);
        drop(s2);
        assert_eq!(standby.status().available, 2);
        assert_eq!(coord.global_available_permits(), 0);

        // Two concurrent primary waiters contend simultaneously; even when their notifications
        // coalesce into one wakeup, both idle standby connections must be reclaimed.
        let (r3, r4) = tokio::join!(
            coord.get_checked(&primary, PoolRole::Primary),
            coord.get_checked(&primary, PoolRole::Primary),
        );
        let p3 = r3.expect("first concurrent waiter must succeed via demand eviction");
        let p4 = r4.expect("second concurrent waiter must succeed via demand eviction");
        assert_eq!(standby.status().size, 0);
        assert_eq!(primary.status().size, 4);

        drop(p1);
        drop(p2);
        drop(p3);
        drop(p4);

        // Also directly verify a single coalesced drain pass evicts multiple idle connections
        // and stops cleanly without spinning when demand exceeds available idle connections.
        let any_demand = AtomicUsize::new(5);
        let standby_demand = AtomicUsize::new(0);
        let evicted = drain_eviction_demand(&coord.shared.registry, &any_demand, &standby_demand);
        assert_eq!(evicted, 4);
        assert_eq!(any_demand.load(Ordering::Acquire), 0);
        assert_eq!(primary.status().size, 0);
    }
}
