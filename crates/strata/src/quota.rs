#![forbid(unsafe_code)]

use pgaaf_core_axioms::TenantId;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Bounded-cardinality quota dimension label for `pgaaf_quota_rejections_total` (`ADR-066`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum QuotaDimension {
    Instances = 0,
    Entities = 1,
    StorageBytes = 2,
    WriteRate = 3,
}

impl QuotaDimension {
    pub const ALL: [Self; 4] = [
        Self::Instances,
        Self::Entities,
        Self::StorageBytes,
        Self::WriteRate,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Instances => "instances",
            Self::Entities => "entities",
            Self::StorageBytes => "storage_bytes",
            Self::WriteRate => "write_rate",
        }
    }

    pub fn from_label(raw: &str) -> Option<Self> {
        match raw.trim() {
            "instances" => Some(Self::Instances),
            "entities" => Some(Self::Entities),
            "storage_bytes" => Some(Self::StorageBytes),
            "write_rate" => Some(Self::WriteRate),
            _ => None,
        }
    }
}

/// Bounded-cardinality enforcement layer label for `pgaaf_quota_rejections_total` (`ADR-066`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum QuotaLayer {
    Pg19 = 0,
    Gateway = 1,
}

impl QuotaLayer {
    pub const ALL: [Self; 2] = [Self::Pg19, Self::Gateway];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pg19 => "pg19",
            Self::Gateway => "gateway",
        }
    }
}

/// Structured quota rejection metadata mapped into RFC 9457 `ProblemDetails` (`P0013`, HTTP `429`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaExceeded {
    pub dimension: QuotaDimension,
    pub layer: QuotaLayer,
    pub limit: u64,
    pub current: u64,
    pub retry_after_secs: u64,
}

#[derive(Debug, Clone)]
struct BucketState {
    tokens: f64,
    capacity: f64,
    last_refill: Instant,
}

/// Per-tenant in-memory write-rate token bucket enforced at the gateway layer (`ADR-066`).
///
/// Keeps high-frequency write-rate throttling off PostgreSQL 19 so burst floods never exhaust
/// database connections or amplify WAL.
#[derive(Debug, Default)]
pub struct TenantWriteRateLimiter {
    buckets: Mutex<HashMap<TenantId, BucketState>>,
}

impl TenantWriteRateLimiter {
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Consumes one write token for `tenant_id` under `max_writes_per_minute`, returning
    /// `Err(QuotaExceeded)` with a bounded `retry_after_secs` when the bucket is empty.
    pub fn check_and_consume(
        &self,
        tenant_id: TenantId,
        max_writes_per_minute: u32,
    ) -> Result<(), QuotaExceeded> {
        self.check_and_consume_at(tenant_id, max_writes_per_minute, Instant::now())
    }

    /// Deterministic clock-injected variant of [`Self::check_and_consume`] for unit tests.
    pub fn check_and_consume_at(
        &self,
        tenant_id: TenantId,
        max_writes_per_minute: u32,
        now: Instant,
    ) -> Result<(), QuotaExceeded> {
        let cap = (max_writes_per_minute.max(1)) as f64;
        let refill_per_sec = cap / 60.0;

        let mut guard = self
            .buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        // Prune stale buckets opportunistically to keep memory bounded under high tenant churn.
        if guard.len() > 4096 {
            let stale_cutoff = Duration::from_secs(300);
            guard.retain(|_, b| now.saturating_duration_since(b.last_refill) < stale_cutoff);
        }

        let state = guard.entry(tenant_id).or_insert_with(|| BucketState {
            tokens: cap,
            capacity: cap,
            last_refill: now,
        });

        let elapsed = now
            .saturating_duration_since(state.last_refill)
            .as_secs_f64();
        if (state.capacity - cap).abs() > f64::EPSILON {
            // Entitlement changed: clamp existing tokens to new capacity.
            state.capacity = cap;
            state.tokens = state.tokens.min(cap);
        }
        state.tokens = (state.tokens + elapsed * refill_per_sec).min(cap);
        state.last_refill = now;

        if state.tokens >= 1.0 {
            state.tokens -= 1.0;
            Ok(())
        } else {
            let deficit = (1.0 - state.tokens).max(0.0);
            let retry_after_secs = (deficit / refill_per_sec).ceil().max(1.0) as u64;
            Err(QuotaExceeded {
                dimension: QuotaDimension::WriteRate,
                layer: QuotaLayer::Gateway,
                limit: max_writes_per_minute.max(1) as u64,
                current: max_writes_per_minute.max(1) as u64,
                retry_after_secs,
            })
        }
    }

    /// Removes cached bucket state for `tenant_id` (e.g. on tenant offboarding or limit change).
    pub fn evict_tenant(&self, tenant_id: TenantId) {
        let mut guard = self
            .buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.remove(&tenant_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_core_axioms::Uuid;

    #[test]
    fn token_bucket_enforces_burst_and_refills_over_time() {
        let limiter = TenantWriteRateLimiter::new();
        let t1 = TenantId(Uuid::now_v7());
        let t2 = TenantId(Uuid::now_v7());
        let t0 = Instant::now();

        assert!(limiter.check_and_consume_at(t1, 2, t0).is_ok());
        assert!(limiter.check_and_consume_at(t1, 2, t0).is_ok());

        let err = limiter
            .check_and_consume_at(t1, 2, t0)
            .expect_err("third write at t0 must exceed burst=2");
        assert_eq!(err.dimension, QuotaDimension::WriteRate);
        assert_eq!(err.layer, QuotaLayer::Gateway);
        assert_eq!(err.limit, 2);
        assert!(err.retry_after_secs >= 1);

        // Separate tenant is unaffected
        assert!(limiter.check_and_consume_at(t2, 2, t0).is_ok());

        // After 30 seconds at 2/min (= 1 token per 30s), one write succeeds again
        assert!(
            limiter
                .check_and_consume_at(t1, 2, t0 + Duration::from_secs(30))
                .is_ok()
        );
    }
}
