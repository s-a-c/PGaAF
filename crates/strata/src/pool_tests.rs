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
    // and reports leftover demand cleanly when demand exceeds available idle connections.
    let any_demand = AtomicUsize::new(5);
    let standby_demand = AtomicUsize::new(0);
    let (evicted, standby_rem, any_rem) =
        drain_eviction_demand(&coord.shared.registry, &any_demand, &standby_demand);
    assert_eq!(evicted, 4);
    assert_eq!(standby_rem, 0);
    assert_eq!(any_rem, 1);
    assert_eq!(any_demand.load(Ordering::Acquire), 0);
    assert_eq!(primary.status().size, 0);
}

#[test]
fn pool_budget_preserves_explicit_zero_primary_floor_for_single_conn_standby() {
    let cfg = PoolBudgetConfig {
        global_max: 1,
        primary_floor: 0,
        ..PoolBudgetConfig::default()
    };
    assert_eq!(cfg.effective_primary_floor(), 0);
    assert_eq!(cfg.standby_global_cap(), 1);
}

#[tokio::test]
async fn evictor_retries_when_connections_become_idle_shortly_after_contention() {
    let budget = PoolBudgetConfig {
        global_max: 2,
        primary_floor: 1,
        acquire_timeout_ms: 500,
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
    let standby = coord
        .build_pool(FakeManager::default(), PoolRole::Standby, 1)
        .unwrap();

    // Both connections are actively checked out (nothing idle yet).
    let p1 = coord.get_checked(&primary, PoolRole::Primary).await.unwrap();
    let s1 = coord.get_checked(&standby, PoolRole::Standby).await.unwrap();
    assert_eq!(coord.global_available_permits(), 0);

    // Release s1 back into standby's idle queue after 40ms (after initial evict pass sees 0 idle).
    let releaser = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(40)).await;
        drop(s1);
    });

    let p2 = coord
        .get_checked(&primary, PoolRole::Primary)
        .await
        .expect("evictor retry should reclaim standby connection returned at 40ms");
    releaser.await.expect("releaser join");

    assert_eq!(standby.status().size, 0);
    assert_eq!(primary.status().size, 2);
    drop(p1);
    drop(p2);
}
