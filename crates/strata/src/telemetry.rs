//! Pure-Rust observability seam (`ADR-059` / `0530` §4.1 & §10.2).
//!
//! `TelemetrySink` keeps all metric labels strictly closed-enum or fixed at startup via
//! a bounded allowlist so high-cardinality identifiers (`tenant_id`, `principal_id`,
//! `lsn`, `trace_id`) cannot enter the Prometheus `0.0.4` registry.

use crate::quota::{QuotaDimension, QuotaLayer};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};

/// Canonical Prometheus `0.0.4` text exposition `Content-Type` header value.
pub const PROMETHEUS_CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Bounded outcome label for `pgaaf_wait_for_lsn_outcome_total`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum WaitForLsnOutcome {
    Success = 0,
    Timeout = 1,
    NotInRecovery = 2,
    TliMismatch = 3,
    Fallback503 = 4,
    SlotExhausted = 5,
}

impl WaitForLsnOutcome {
    pub const ALL: [Self; 6] = [
        Self::Success,
        Self::Timeout,
        Self::NotInRecovery,
        Self::TliMismatch,
        Self::Fallback503,
        Self::SlotExhausted,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Timeout => "timeout",
            Self::NotInRecovery => "not_in_recovery",
            Self::TliMismatch => "tli_mismatch",
            Self::Fallback503 => "fallback_503",
            Self::SlotExhausted => "slot_exhausted",
        }
    }
}

/// Bounded node role label for `pgaaf_wait_for_lsn_outcome_total` and `pgaaf_pool_wait_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum PoolRole {
    Primary = 0,
    Standby = 1,
}

impl PoolRole {
    pub const ALL: [Self; 2] = [Self::Primary, Self::Standby];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Standby => "standby",
        }
    }
}

/// Bounded outcome label for `pgaaf_pool_wait_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum PoolWaitOutcome {
    Acquired = 0,
    Timeout = 1,
    EvictedRetry = 2,
}

impl PoolWaitOutcome {
    pub const ALL: [Self; 3] = [Self::Acquired, Self::Timeout, Self::EvictedRetry];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Acquired => "acquired",
            Self::Timeout => "timeout",
            Self::EvictedRetry => "evicted_retry",
        }
    }
}

/// Maximum number of distinct `app_db` labels that may be registered in a [`TelemetrySink`].
pub const MAX_ALLOWED_APP_DBS: usize = 16;

fn is_valid_app_db_label(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Bounded state label for `pgaaf_outbox_lag_seconds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum OutboxState {
    Pending = 0,
    InFlight = 1,
    Dlq = 2,
}

impl OutboxState {
    pub const ALL: [Self; 3] = [Self::Pending, Self::InFlight, Self::Dlq];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InFlight => "in_flight",
            Self::Dlq => "dlq",
        }
    }
}

/// Upper-bound bucket definitions for `pgaaf_pool_wait_ms`.
pub const POOL_WAIT_MS_BUCKETS: [(&str, f64); 12] = [
    ("0.5", 0.5),
    ("1", 1.0),
    ("2.5", 2.5),
    ("5", 5.0),
    ("10", 10.0),
    ("25", 25.0),
    ("50", 50.0),
    ("100", 100.0),
    ("250", 250.0),
    ("500", 500.0),
    ("1000", 1000.0),
    ("5000", 5000.0),
];

/// Upper-bound bucket definitions for `pgaaf_outbox_lag_seconds`.
pub const OUTBOX_LAG_SECONDS_BUCKETS: [(&str, f64); 9] = [
    ("0.01", 0.01),
    ("0.05", 0.05),
    ("0.1", 0.1),
    ("0.5", 0.5),
    ("1", 1.0),
    ("5", 5.0),
    ("15", 15.0),
    ("60", 60.0),
    ("300", 300.0),
];

#[derive(Debug)]
struct AtomicHistogram<const N: usize> {
    /// Non-cumulative per-bucket counts (accumulated on render so observations stay O(1) atomic).
    buckets: [AtomicU64; N],
    overflow: AtomicU64,
    sum_bits: AtomicU64,
}

impl<const N: usize> AtomicHistogram<N> {
    fn new() -> Self {
        Self {
            buckets: std::array::from_fn(|_| AtomicU64::new(0)),
            overflow: AtomicU64::new(0),
            sum_bits: AtomicU64::new(0.0_f64.to_bits()),
        }
    }

    fn observe(&self, bounds: &[(&str, f64); N], raw_value: f64) {
        let value = if raw_value.is_finite() && raw_value >= 0.0 {
            raw_value
        } else {
            0.0
        };

        let mut placed = false;
        for (idx, (_, bound)) in bounds.iter().enumerate() {
            if value <= *bound {
                self.buckets[idx].fetch_add(1, Ordering::Relaxed);
                placed = true;
                break;
            }
        }
        if !placed {
            self.overflow.fetch_add(1, Ordering::Relaxed);
        }

        let _ = self
            .sum_bits
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |bits| {
                let current = f64::from_bits(bits);
                Some((current + value).to_bits())
            });
    }

    fn render(&self, out: &mut String, metric: &str, labels: &str, bounds: &[(&str, f64); N]) {
        let mut cumulative: u64 = 0;
        for (idx, (le_label, _)) in bounds.iter().enumerate() {
            cumulative += self.buckets[idx].load(Ordering::Relaxed);
            let _ = writeln!(out, "{metric}_bucket{{{labels},le=\"{le_label}\"}} {cumulative}");
        }
        cumulative += self.overflow.load(Ordering::Relaxed);
        let _ = writeln!(out, "{metric}_bucket{{{labels},le=\"+Inf\"}} {cumulative}");
        let sum = f64::from_bits(self.sum_bits.load(Ordering::Relaxed));
        let _ = writeln!(out, "{metric}_sum{{{labels}}} {}", format_prom_float(sum));
        let _ = writeln!(out, "{metric}_count{{{labels}}} {cumulative}");
    }
}

fn format_prom_float(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }
    // Trim unnecessary trailing zeroes while keeping clean decimal representation.
    let s = format!("{value:.6}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Closed outcome labels for `pgaaf_kek_rotations_total` (`ADR-071`).
pub const KEK_ROTATION_OUTCOMES: [&str; 4] = [
    "rotated",
    "already_current",
    "skipped_shredded",
    "failed",
];

/// Lock-free, bounded-cardinality Prometheus `0.0.4` telemetry registry (`ADR-059`).
#[derive(Debug)]
pub struct TelemetrySink {
    wait_for_lsn: [[AtomicU64; PoolRole::ALL.len()]; WaitForLsnOutcome::ALL.len()],
    pool_wait_ms: [[AtomicHistogram<12>; PoolWaitOutcome::ALL.len()]; PoolRole::ALL.len()],
    notify_queue_usage_ratio_bits: AtomicU64,
    allowed_app_dbs: Vec<String>,
    outbox_lag_seconds: Vec<[AtomicHistogram<9>; OutboxState::ALL.len()]>,
    otel_spans_dropped: AtomicU64,
    quota_rejections: [[AtomicU64; QuotaLayer::ALL.len()]; QuotaDimension::ALL.len()],
    kek_rotations: [AtomicU64; KEK_ROTATION_OUTCOMES.len()],
}

impl Default for TelemetrySink {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetrySink {
    /// Creates a zero-initialized, lock-free `TelemetrySink` with the default `["desk"]`
    /// `app_db` allowlist.
    pub fn new() -> Self {
        Self::with_allowed_app_dbs(["desk"])
    }

    /// Creates a zero-initialized, lock-free `TelemetrySink` with a fixed startup allowlist
    /// of `app_db` labels for `pgaaf_outbox_lag_seconds`.
    ///
    /// Each label is validated (non-empty, `<= 32` bytes, ASCII lowercase `[a-z0-9_]`),
    /// deduplicated in insertion order, and capped at [`MAX_ALLOWED_APP_DBS`]. After
    /// construction, the set of series is immutable and strictly bounded.
    pub fn with_allowed_app_dbs<I, S>(app_dbs: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut allowed_app_dbs = Vec::new();
        for raw in app_dbs {
            if allowed_app_dbs.len() >= MAX_ALLOWED_APP_DBS {
                break;
            }
            let name = raw.into();
            if is_valid_app_db_label(&name) && !allowed_app_dbs.contains(&name) {
                allowed_app_dbs.push(name);
            }
        }
        let outbox_lag_seconds = (0..allowed_app_dbs.len())
            .map(|_| std::array::from_fn(|_| AtomicHistogram::new()))
            .collect();

        Self {
            wait_for_lsn: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU64::new(0))),
            pool_wait_ms: std::array::from_fn(|_| std::array::from_fn(|_| AtomicHistogram::new())),
            notify_queue_usage_ratio_bits: AtomicU64::new(0.0_f64.to_bits()),
            allowed_app_dbs,
            outbox_lag_seconds,
            otel_spans_dropped: AtomicU64::new(0),
            quota_rejections: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU64::new(0))),
            kek_rotations: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }

    /// Returns the fixed startup allowlist of registered `app_db` labels.
    pub fn allowed_app_dbs(&self) -> &[String] {
        &self.allowed_app_dbs
    }

    /// Returns `true` if `app_db` (or its prefix before `.`) is in the fixed allowlist.
    pub fn is_allowed_app_db(&self, app_db: &str) -> bool {
        let prefix = app_db.split('.').next().unwrap_or(app_db);
        self.allowed_app_dbs.iter().any(|allowed| allowed == prefix)
    }

    /// Increments `pgaaf_wait_for_lsn_outcome_total{outcome,role}` by 1.
    pub fn record_wait_for_lsn(&self, outcome: WaitForLsnOutcome, role: PoolRole) {
        self.wait_for_lsn[outcome as usize][role as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// Observes a pool acquisition wait duration in milliseconds in `pgaaf_pool_wait_ms`.
    pub fn record_pool_wait_ms(
        &self,
        pool_role: PoolRole,
        outcome: PoolWaitOutcome,
        duration_ms: f64,
    ) {
        self.pool_wait_ms[pool_role as usize][outcome as usize]
            .observe(&POOL_WAIT_MS_BUCKETS, duration_ms);
    }

    /// Updates `pgaaf_notify_queue_usage_ratio{cluster="primary"}` (clamped to `[0.0, 1.0]`).
    pub fn set_notify_queue_usage_ratio(&self, ratio: f64) {
        let clamped = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.notify_queue_usage_ratio_bits
            .store(clamped.to_bits(), Ordering::Relaxed);
    }

    /// Observes an outbox lag sample in seconds in `pgaaf_outbox_lag_seconds`.
    ///
    /// Extracts the prefix before `.` (or the exact name if no `.` is present), looks up
    /// its index in the fixed startup allowlist, and silently drops any unregistered value.
    pub fn record_outbox_lag(&self, app_db: &str, state: OutboxState, lag_seconds: f64) {
        let prefix = app_db.split('.').next().unwrap_or(app_db);
        if let Some(idx) = self
            .allowed_app_dbs
            .iter()
            .position(|allowed| allowed == prefix)
        {
            self.outbox_lag_seconds[idx][state as usize]
                .observe(&OUTBOX_LAG_SECONDS_BUCKETS, lag_seconds);
        }
    }

    /// Increments `pgaaf_otel_spans_dropped_total` when fail-open OTLP queuing drops spans.
    pub fn inc_otel_spans_dropped(&self, count: u64) {
        self.otel_spans_dropped.fetch_add(count, Ordering::Relaxed);
    }

    /// Returns the current value of `pgaaf_otel_spans_dropped_total`.
    pub fn otel_spans_dropped(&self) -> u64 {
        self.otel_spans_dropped.load(Ordering::Relaxed)
    }

    /// Increments `pgaaf_quota_rejections_total{dimension,layer}` by 1 (`ADR-066`).
    pub fn record_quota_rejection(&self, dimension: QuotaDimension, layer: QuotaLayer) {
        self.quota_rejections[dimension as usize][layer as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// Returns the current value of `pgaaf_quota_rejections_total{dimension,layer}`.
    pub fn quota_rejections(&self, dimension: QuotaDimension, layer: QuotaLayer) -> u64 {
        self.quota_rejections[dimension as usize][layer as usize].load(Ordering::Relaxed)
    }

    /// Increments `pgaaf_kek_rotations_total{outcome}` by 1 for closed outcomes (`ADR-071`).
    /// Unregistered outcome strings are silently ignored to preserve bounded cardinality.
    pub fn record_kek_rotation(&self, outcome: &str) {
        if let Some(idx) = KEK_ROTATION_OUTCOMES.iter().position(|&v| v == outcome) {
            self.kek_rotations[idx].fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Returns the current value of `pgaaf_kek_rotations_total{outcome}`.
    pub fn kek_rotations(&self, outcome: &str) -> u64 {
        KEK_ROTATION_OUTCOMES
            .iter()
            .position(|&v| v == outcome)
            .map_or(0, |idx| self.kek_rotations[idx].load(Ordering::Relaxed))
    }

    /// Renders all registered metrics in Prometheus text exposition format `0.0.4`.
    pub fn render_prometheus(&self) -> String {
        let mut out = String::with_capacity(4096);

        let _ = writeln!(
            out,
            "# HELP pgaaf_wait_for_lsn_outcome_total Causal WAIT FOR LSN routing outcomes."
        );
        let _ = writeln!(out, "# TYPE pgaaf_wait_for_lsn_outcome_total counter");
        for outcome in WaitForLsnOutcome::ALL {
            for role in PoolRole::ALL {
                let val = self.wait_for_lsn[outcome as usize][role as usize]
                    .load(Ordering::Relaxed);
                let _ = writeln!(
                    out,
                    "pgaaf_wait_for_lsn_outcome_total{{outcome=\"{}\",role=\"{}\"}} {val}",
                    outcome.as_str(),
                    role.as_str()
                );
            }
        }

        let _ = writeln!(
            out,
            "# HELP pgaaf_pool_wait_ms Connection pool wait latency in milliseconds."
        );
        let _ = writeln!(out, "# TYPE pgaaf_pool_wait_ms histogram");
        for pool_role in PoolRole::ALL {
            for outcome in PoolWaitOutcome::ALL {
                let labels = format!(
                    "pool_role=\"{}\",outcome=\"{}\"",
                    pool_role.as_str(),
                    outcome.as_str()
                );
                self.pool_wait_ms[pool_role as usize][outcome as usize].render(
                    &mut out,
                    "pgaaf_pool_wait_ms",
                    &labels,
                    &POOL_WAIT_MS_BUCKETS,
                );
            }
        }

        let _ = writeln!(
            out,
            "# HELP pgaaf_notify_queue_usage_ratio PostgreSQL LISTEN/NOTIFY queue usage ratio."
        );
        let _ = writeln!(out, "# TYPE pgaaf_notify_queue_usage_ratio gauge");
        let ratio = f64::from_bits(self.notify_queue_usage_ratio_bits.load(Ordering::Relaxed));
        let _ = writeln!(
            out,
            "pgaaf_notify_queue_usage_ratio{{cluster=\"primary\"}} {}",
            format_prom_float(ratio)
        );

        let _ = writeln!(
            out,
            "# HELP pgaaf_outbox_lag_seconds Outbox dispatch lag in seconds."
        );
        let _ = writeln!(out, "# TYPE pgaaf_outbox_lag_seconds histogram");
        for (idx, app_db) in self.allowed_app_dbs.iter().enumerate() {
            for state in OutboxState::ALL {
                let labels = format!("app_db=\"{app_db}\",state=\"{}\"", state.as_str());
                self.outbox_lag_seconds[idx][state as usize].render(
                    &mut out,
                    "pgaaf_outbox_lag_seconds",
                    &labels,
                    &OUTBOX_LAG_SECONDS_BUCKETS,
                );
            }
        }

        let _ = writeln!(
            out,
            "# HELP pgaaf_otel_spans_dropped_total Number of OTLP spans dropped fail-open on queue saturation."
        );
        let _ = writeln!(out, "# TYPE pgaaf_otel_spans_dropped_total counter");
        let dropped = self.otel_spans_dropped.load(Ordering::Relaxed);
        let _ = writeln!(out, "pgaaf_otel_spans_dropped_total {dropped}");

        let _ = writeln!(
            out,
            "# HELP pgaaf_quota_rejections_total Multi-tenant quota rejections by dimension and enforcement layer."
        );
        let _ = writeln!(out, "# TYPE pgaaf_quota_rejections_total counter");
        for dim in QuotaDimension::ALL {
            for layer in QuotaLayer::ALL {
                let val = self.quota_rejections[dim as usize][layer as usize]
                    .load(Ordering::Relaxed);
                let _ = writeln!(
                    out,
                    "pgaaf_quota_rejections_total{{dimension=\"{}\",layer=\"{}\"}} {val}",
                    dim.as_str(),
                    layer.as_str()
                );
            }
        }

        let _ = writeln!(
            out,
            "# HELP pgaaf_kek_rotations_total Online tenant KEK rotation outcomes."
        );
        let _ = writeln!(out, "# TYPE pgaaf_kek_rotations_total counter");
        for (idx, outcome) in KEK_ROTATION_OUTCOMES.iter().enumerate() {
            let val = self.kek_rotations[idx].load(Ordering::Relaxed);
            let _ = writeln!(
                out,
                "pgaaf_kek_rotations_total{{outcome=\"{outcome}\"}} {val}"
            );
        }

        out
    }
}

#[cfg(feature = "telemetry-otlp")]
pub mod otlp {
    use super::TelemetrySink;
    use opentelemetry::propagation::{Extractor, TextMapPropagator};
    use opentelemetry::trace::{Span as _, SpanContext, SpanKind, Status, Tracer as _};
    use opentelemetry::{Context, KeyValue};
    use opentelemetry_otlp::{Protocol, SpanExporter as OtlpSpanExporter, WithExportConfig};
    use opentelemetry_sdk::Resource;
    use opentelemetry_sdk::error::OTelSdkResult;
    use opentelemetry_sdk::propagation::TraceContextPropagator;
    use opentelemetry_sdk::trace::{
        SdkTracer, SdkTracerProvider, Span as SdkSpan, SpanData, SpanExporter, SpanProcessor,
    };
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::sync::{mpsc, oneshot};

    /// Default bounded queue capacity for `BatchSpanProcessor` (`0530` §7 & §10.2).
    pub const DEFAULT_OTLP_MAX_QUEUE_SIZE: usize = 2048;
    /// Default batch export timeout (`0530` §7 & §10.2).
    pub const DEFAULT_OTLP_EXPORT_TIMEOUT: Duration = Duration::from_secs(5);
    /// Default max spans per OTLP/HTTP JSON export batch.
    pub const DEFAULT_OTLP_MAX_EXPORT_BATCH_SIZE: usize = 512;
    /// Default periodic flush interval.
    pub const DEFAULT_OTLP_SCHEDULE_DELAY: Duration = Duration::from_millis(250);

    /// Configuration for pure-Rust OTLP/HTTP JSON trace export over `reqwest-rustls`.
    #[derive(Debug, Clone)]
    pub struct OtlpTraceConfig {
        pub endpoint: String,
        pub exact_traces_endpoint: bool,
        pub service_name: String,
        pub max_queue_size: usize,
        pub max_export_batch_size: usize,
        pub export_timeout: Duration,
        pub scheduled_delay: Duration,
    }

    impl OtlpTraceConfig {
        pub fn new(endpoint: impl Into<String>, service_name: impl Into<String>) -> Self {
            Self {
                endpoint: endpoint.into(),
                exact_traces_endpoint: false,
                service_name: service_name.into(),
                max_queue_size: DEFAULT_OTLP_MAX_QUEUE_SIZE,
                max_export_batch_size: DEFAULT_OTLP_MAX_EXPORT_BATCH_SIZE,
                export_timeout: DEFAULT_OTLP_EXPORT_TIMEOUT,
                scheduled_delay: DEFAULT_OTLP_SCHEDULE_DELAY,
            }
        }

        pub fn with_exact_traces_endpoint(mut self, exact: bool) -> Self {
            self.exact_traces_endpoint = exact;
            self
        }
    }

    enum ControlMsg {
        Flush(oneshot::Sender<()>),
        Shutdown(oneshot::Sender<()>),
    }

    /// Tokio-native fail-open batch span processor.
    ///
    /// Never blocks callers: when the bounded queue (`max_queue_size`) is saturated,
    /// spans are dropped immediately and `pgaaf_otel_spans_dropped_total` is incremented.
    #[derive(Debug)]
    struct FailOpenBatchSpanProcessor {
        span_tx: mpsc::Sender<SpanData>,
        control_tx: mpsc::Sender<ControlMsg>,
        sink: Arc<TelemetrySink>,
    }

    impl FailOpenBatchSpanProcessor {
        fn spawn<E>(
            mut exporter: E,
            cfg: &OtlpTraceConfig,
            sink: Arc<TelemetrySink>,
        ) -> (Self, mpsc::Sender<ControlMsg>)
        where
            E: SpanExporter + 'static,
        {
            let queue_cap = cfg.max_queue_size.max(1);
            let max_batch = cfg.max_export_batch_size.max(1).min(queue_cap);
            let export_timeout = cfg.export_timeout;
            let scheduled_delay = cfg.scheduled_delay;

            let (span_tx, mut span_rx) = mpsc::channel::<SpanData>(queue_cap);
            let (control_tx, mut control_rx) = mpsc::channel::<ControlMsg>(16);
            let sink_bg = Arc::clone(&sink);

            tokio::spawn(async move {
                let mut batch: Vec<SpanData> = Vec::with_capacity(max_batch);
                let mut ticker = tokio::time::interval(scheduled_delay);
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

                loop {
                    tokio::select! {
                        biased;
                        ctrl = control_rx.recv() => {
                            match ctrl {
                                Some(ControlMsg::Flush(ack)) => {
                                    drain_and_flush_all(
                                        &exporter,
                                        &mut span_rx,
                                        &mut batch,
                                        max_batch,
                                        export_timeout,
                                        &sink_bg,
                                    )
                                    .await;
                                    let _ = ack.send(());
                                }
                                Some(ControlMsg::Shutdown(ack)) => {
                                    span_rx.close();
                                    drain_and_flush_all(
                                        &exporter,
                                        &mut span_rx,
                                        &mut batch,
                                        max_batch,
                                        export_timeout,
                                        &sink_bg,
                                    )
                                    .await;
                                    let _ = exporter.shutdown();
                                    let _ = ack.send(());
                                    break;
                                }
                                None => break,
                            }
                        }
                        maybe_span = span_rx.recv() => {
                            match maybe_span {
                                Some(span) => {
                                    batch.push(span);
                                    while batch.len() < max_batch {
                                        match span_rx.try_recv() {
                                            Ok(next) => batch.push(next),
                                            Err(_) => break,
                                        }
                                    }
                                    if batch.len() >= max_batch {
                                        flush_batch(&exporter, &mut batch, export_timeout, &sink_bg).await;
                                    }
                                }
                                None => {
                                    flush_batch(&exporter, &mut batch, export_timeout, &sink_bg).await;
                                    let _ = exporter.shutdown();
                                    break;
                                }
                            }
                        }
                        _ = ticker.tick() => {
                            if !batch.is_empty() {
                                flush_batch(&exporter, &mut batch, export_timeout, &sink_bg).await;
                            }
                        }
                    }
                }
            });

            let processor = Self {
                span_tx,
                control_tx: control_tx.clone(),
                sink,
            };
            (processor, control_tx)
        }
    }

    async fn drain_and_flush_all<E: SpanExporter>(
        exporter: &E,
        span_rx: &mut mpsc::Receiver<SpanData>,
        batch: &mut Vec<SpanData>,
        max_batch: usize,
        export_timeout: Duration,
        sink: &TelemetrySink,
    ) {
        loop {
            while batch.len() < max_batch {
                match span_rx.try_recv() {
                    Ok(span) => batch.push(span),
                    Err(_) => break,
                }
            }
            if batch.is_empty() {
                break;
            }
            flush_batch(exporter, batch, export_timeout, sink).await;
        }
    }

    async fn flush_batch<E: SpanExporter>(
        exporter: &E,
        batch: &mut Vec<SpanData>,
        export_timeout: Duration,
        sink: &TelemetrySink,
    ) {
        if batch.is_empty() {
            return;
        }
        let to_export = std::mem::take(batch);
        let count = to_export.len() as u64;
        match tokio::time::timeout(export_timeout, exporter.export(to_export)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) | Err(_) => {
                sink.inc_otel_spans_dropped(count);
            }
        }
    }

    impl SpanProcessor for FailOpenBatchSpanProcessor {
        fn on_start(&self, _span: &mut SdkSpan, _cx: &Context) {}

        fn on_end(&self, span: SpanData) {
            if self.span_tx.try_send(span).is_err() {
                self.sink.inc_otel_spans_dropped(1);
            }
        }

        fn force_flush(&self) -> OTelSdkResult {
            let (tx, _rx) = oneshot::channel();
            let _ = self.control_tx.try_send(ControlMsg::Flush(tx));
            Ok(())
        }

        fn shutdown_with_timeout(&self, _timeout: Duration) -> OTelSdkResult {
            let (tx, _rx) = oneshot::channel();
            let _ = self.control_tx.try_send(ControlMsg::Shutdown(tx));
            Ok(())
        }
    }

    /// Active span handle that automatically ends on drop and exposes its W3C `traceparent`.
    pub struct ActiveSpan {
        span: Option<SdkSpan>,
        traceparent: Option<String>,
    }

    impl ActiveSpan {
        /// Returns the W3C `traceparent` (`00-<32hex>-<16hex>-<2hex>`) for SQL `application_name`
        /// correlation via `format_application_name`.
        pub fn traceparent(&self) -> Option<&str> {
            self.traceparent.as_deref()
        }

        /// Records a bounded string attribute on the active span (no-op when disabled).
        pub fn set_attribute(&mut self, key: &'static str, value: impl Into<String>) {
            if let Some(span) = self.span.as_mut() {
                span.set_attribute(KeyValue::new(key, value.into()));
            }
        }

        /// Marks the active span as errored (no-op when disabled).
        pub fn set_status_error(&mut self, description: impl Into<String>) {
            if let Some(span) = self.span.as_mut() {
                span.set_status(Status::error(description.into()));
            }
        }
    }

    impl Drop for ActiveSpan {
        fn drop(&mut self) {
            if let Some(mut span) = self.span.take() {
                span.end();
            }
        }
    }

    struct HeaderMapExtractor<'a>(&'a HashMap<&'static str, &'a str>);

    impl Extractor for HeaderMapExtractor<'_> {
        fn get(&self, key: &str) -> Option<&str> {
            self.0.get(key).copied()
        }

        fn keys(&self) -> Vec<&str> {
            self.0.keys().copied().collect()
        }
    }

    fn format_w3c_traceparent(sc: &SpanContext) -> String {
        format!(
            "00-{}-{}-{:02x}",
            sc.trace_id(),
            sc.span_id(),
            sc.trace_flags().to_u8()
        )
    }

    fn normalize_base_traces_endpoint(raw: &str) -> String {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.ends_with("/v1/traces") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/v1/traces")
        }
    }

    /// Resolves the final OTLP/HTTP traces URL from signal-specific and base env vars.
    /// Signal-specific `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` is preserved verbatim without
    /// appending `/v1/traces`; base `OTEL_EXPORTER_OTLP_ENDPOINT` gets `/v1/traces`.
    pub(crate) fn resolve_otlp_traces_endpoint(
        traces_endpoint: Option<&str>,
        base_endpoint: Option<&str>,
    ) -> Option<(String, bool)> {
        if let Some(ep) = traces_endpoint.map(str::trim).filter(|s| !s.is_empty()) {
            return Some((ep.to_string(), true));
        }
        base_endpoint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|ep| (normalize_base_traces_endpoint(ep), false))
    }

    #[derive(Clone)]
    struct EnabledOtlp {
        provider: SdkTracerProvider,
        tracer: SdkTracer,
        control_tx: mpsc::Sender<ControlMsg>,
    }

    /// Deep OTLP/HTTP JSON tracer seam (`ADR-059`).
    ///
    /// Cloning is cheap (Arc-backed). When disabled (no `OTEL_EXPORTER_OTLP_ENDPOINT`),
    /// every method is an allocation-free no-op.
    #[derive(Clone, Default)]
    pub struct OtlpTracer {
        inner: Option<EnabledOtlp>,
    }

    impl OtlpTracer {
        /// Returns a disabled no-op tracer.
        pub fn noop() -> Self {
            Self { inner: None }
        }

        /// Builds an `OtlpTracer` from an optional endpoint (`None` or empty => no-op).
        pub fn from_endpoint(
            endpoint: Option<&str>,
            service_name: impl Into<String>,
            sink: Arc<TelemetrySink>,
        ) -> Result<Self, String> {
            match endpoint.map(str::trim).filter(|s| !s.is_empty()) {
                Some(ep) => Self::new(OtlpTraceConfig::new(ep, service_name), sink),
                None => Ok(Self::noop()),
            }
        }

        /// Builds an `OtlpTracer` from `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` or
        /// `OTEL_EXPORTER_OTLP_ENDPOINT` (no-op when unset).
        ///
        /// Preserves `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` verbatim; appends `/v1/traces` only
        /// for base `OTEL_EXPORTER_OTLP_ENDPOINT`.
        pub fn from_env(
            service_name: impl Into<String>,
            sink: Arc<TelemetrySink>,
        ) -> Result<Self, String> {
            let traces_ep = std::env::var("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT").ok();
            let base_ep = std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT").ok();
            match resolve_otlp_traces_endpoint(traces_ep.as_deref(), base_ep.as_deref()) {
                Some((ep, exact)) => Self::new(
                    OtlpTraceConfig::new(ep, service_name).with_exact_traces_endpoint(exact),
                    sink,
                ),
                None => Ok(Self::noop()),
            }
        }

        /// Builds an enabled `OtlpTracer` exporting OTLP/HTTP JSON over `reqwest-rustls`.
        pub fn new(cfg: OtlpTraceConfig, sink: Arc<TelemetrySink>) -> Result<Self, String> {
            let endpoint = if cfg.exact_traces_endpoint {
                cfg.endpoint.trim().to_string()
            } else {
                normalize_base_traces_endpoint(&cfg.endpoint)
            };
            let exporter = OtlpSpanExporter::builder()
                .with_http()
                .with_protocol(Protocol::HttpJson)
                .with_endpoint(endpoint)
                .with_timeout(cfg.export_timeout)
                .build()
                .map_err(|e| format!("failed to build OTLP/HTTP JSON span exporter: {e}"))?;
            Ok(Self::with_exporter(exporter, cfg, sink))
        }

        /// Builds an enabled `OtlpTracer` with a custom `SpanExporter` (used for deterministic
        /// unit tests of fail-open queue saturation).
        pub fn with_exporter<E>(
            exporter: E,
            cfg: OtlpTraceConfig,
            sink: Arc<TelemetrySink>,
        ) -> Self
        where
            E: SpanExporter + 'static,
        {
            let resource = Resource::builder()
                .with_service_name(cfg.service_name.clone())
                .build();
            let (processor, control_tx) = FailOpenBatchSpanProcessor::spawn(exporter, &cfg, sink);
            let provider = SdkTracerProvider::builder()
                .with_resource(resource)
                .with_span_processor(processor)
                .build();
            let tracer = opentelemetry::trace::TracerProvider::tracer(&provider, "pgaaf-strata");
            Self {
                inner: Some(EnabledOtlp {
                    provider,
                    tracer,
                    control_tx,
                }),
            }
        }

        /// Returns `true` when OTLP export is active.
        pub fn is_enabled(&self) -> bool {
            self.inner.is_some()
        }

        /// Starts a W3C-correlated span.
        ///
        /// If `incoming_traceparent` is a valid W3C `traceparent`, the new span inherits its
        /// `trace_id` and parent `span_id`. The returned `ActiveSpan::traceparent()` always
        /// exposes the active span's W3C `traceparent` (or `incoming_traceparent` when disabled).
        pub fn start_span(
            &self,
            name: &'static str,
            incoming_traceparent: Option<&str>,
            attributes: &[(&'static str, String)],
        ) -> ActiveSpan {
            let Some(enabled) = &self.inner else {
                return ActiveSpan {
                    span: None,
                    traceparent: incoming_traceparent.map(str::to_string),
                };
            };

            let parent_cx = if let Some(tp) = incoming_traceparent {
                let mut map = HashMap::new();
                map.insert("traceparent", tp);
                TraceContextPropagator::new().extract(&HeaderMapExtractor(&map))
            } else {
                Context::new()
            };

            let mut builder = enabled
                .tracer
                .span_builder(name)
                .with_kind(SpanKind::Server);
            if !attributes.is_empty() {
                builder = builder.with_attributes(
                    attributes
                        .iter()
                        .map(|(k, v)| KeyValue::new(*k, v.clone()))
                        .collect::<Vec<_>>(),
                );
            }
            let span = builder.start_with_context(&enabled.tracer, &parent_cx);
            let traceparent = format_w3c_traceparent(span.span_context());
            ActiveSpan {
                span: Some(span),
                traceparent: Some(traceparent),
            }
        }

        /// Asynchronously flushes all queued spans (bounded by a single shared `timeout` deadline).
        pub async fn flush(&self, timeout: Duration) {
            let Some(enabled) = &self.inner else {
                return;
            };
            let deadline = tokio::time::Instant::now() + timeout;
            let (tx, rx) = oneshot::channel();
            if matches!(
                tokio::time::timeout_at(deadline, enabled.control_tx.send(ControlMsg::Flush(tx)))
                    .await,
                Ok(Ok(()))
            ) {
                let _ = tokio::time::timeout_at(deadline, rx).await;
            }
        }

        /// Initiates graceful non-blocking shutdown of the OTLP processor and provider.
        pub fn shutdown(&self) {
            if let Some(enabled) = &self.inner {
                let (tx, _rx) = oneshot::channel();
                let _ = enabled.control_tx.try_send(ControlMsg::Shutdown(tx));
                let _ = enabled.provider.shutdown();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_prometheus_004_with_closed_enum_labels_and_exact_buckets() {
        let sink = TelemetrySink::with_allowed_app_dbs(["desk", "alpha", "beta"]);
        sink.record_wait_for_lsn(WaitForLsnOutcome::Success, PoolRole::Standby);
        sink.record_wait_for_lsn(WaitForLsnOutcome::TliMismatch, PoolRole::Standby);
        sink.record_wait_for_lsn(WaitForLsnOutcome::Fallback503, PoolRole::Primary);

        sink.record_pool_wait_ms(PoolRole::Primary, PoolWaitOutcome::Acquired, 0.5);
        sink.record_pool_wait_ms(PoolRole::Primary, PoolWaitOutcome::Acquired, 12.0);
        sink.record_pool_wait_ms(PoolRole::Standby, PoolWaitOutcome::Timeout, 6000.0);

        sink.set_notify_queue_usage_ratio(0.375);

        sink.record_outbox_lag("desk", OutboxState::Pending, 0.05);
        sink.record_outbox_lag("alpha.publish", OutboxState::InFlight, 2.5);
        sink.record_outbox_lag("beta.create_entry", OutboxState::Dlq, 400.0);
        sink.record_outbox_lag("tenant_12345.leak", OutboxState::Pending, 1.0);

        sink.inc_otel_spans_dropped(3);

        let rendered = sink.render_prometheus();

        // Counters & TYPE headers
        assert!(rendered.contains("# TYPE pgaaf_wait_for_lsn_outcome_total counter\n"));
        assert!(rendered.contains("pgaaf_wait_for_lsn_outcome_total{outcome=\"success\",role=\"standby\"} 1\n"));
        assert!(rendered.contains("pgaaf_wait_for_lsn_outcome_total{outcome=\"tli_mismatch\",role=\"standby\"} 1\n"));
        assert!(rendered.contains("pgaaf_wait_for_lsn_outcome_total{outcome=\"fallback_503\",role=\"primary\"} 1\n"));
        assert!(rendered.contains("pgaaf_wait_for_lsn_outcome_total{outcome=\"slot_exhausted\",role=\"standby\"} 0\n"));

        // Pool wait histogram cumulative buckets
        assert!(rendered.contains("# TYPE pgaaf_pool_wait_ms histogram\n"));
        assert!(rendered.contains("pgaaf_pool_wait_ms_bucket{pool_role=\"primary\",outcome=\"acquired\",le=\"0.5\"} 1\n"));
        assert!(rendered.contains("pgaaf_pool_wait_ms_bucket{pool_role=\"primary\",outcome=\"acquired\",le=\"10\"} 1\n"));
        assert!(rendered.contains("pgaaf_pool_wait_ms_bucket{pool_role=\"primary\",outcome=\"acquired\",le=\"25\"} 2\n"));
        assert!(rendered.contains("pgaaf_pool_wait_ms_bucket{pool_role=\"primary\",outcome=\"acquired\",le=\"+Inf\"} 2\n"));
        assert!(rendered.contains("pgaaf_pool_wait_ms_sum{pool_role=\"primary\",outcome=\"acquired\"} 12.5\n"));
        assert!(rendered.contains("pgaaf_pool_wait_ms_count{pool_role=\"primary\",outcome=\"acquired\"} 2\n"));
        // Overflow sample above 5000ms lands only in +Inf
        assert!(rendered.contains("pgaaf_pool_wait_ms_bucket{pool_role=\"standby\",outcome=\"timeout\",le=\"5000\"} 0\n"));
        assert!(rendered.contains("pgaaf_pool_wait_ms_bucket{pool_role=\"standby\",outcome=\"timeout\",le=\"+Inf\"} 1\n"));

        // Notify queue gauge
        assert!(rendered.contains("# TYPE pgaaf_notify_queue_usage_ratio gauge\n"));
        assert!(rendered.contains("pgaaf_notify_queue_usage_ratio{cluster=\"primary\"} 0.375\n"));

        // Outbox lag histogram
        assert!(rendered.contains("# TYPE pgaaf_outbox_lag_seconds histogram\n"));
        assert!(rendered.contains("pgaaf_outbox_lag_seconds_bucket{app_db=\"desk\",state=\"pending\",le=\"0.01\"} 0\n"));
        assert!(rendered.contains("pgaaf_outbox_lag_seconds_bucket{app_db=\"desk\",state=\"pending\",le=\"0.05\"} 1\n"));
        assert!(rendered.contains("pgaaf_outbox_lag_seconds_bucket{app_db=\"alpha\",state=\"in_flight\",le=\"5\"} 1\n"));
        assert!(rendered.contains("pgaaf_outbox_lag_seconds_bucket{app_db=\"beta\",state=\"dlq\",le=\"300\"} 0\n"));
        assert!(rendered.contains("pgaaf_outbox_lag_seconds_bucket{app_db=\"beta\",state=\"dlq\",le=\"+Inf\"} 1\n"));
        assert!(!rendered.contains("tenant_12345"));

        // OTel drop counter
        assert!(rendered.contains("# TYPE pgaaf_otel_spans_dropped_total counter\n"));
        assert!(rendered.contains("pgaaf_otel_spans_dropped_total 3\n"));
    }

    #[test]
    fn kek_rotation_counter_enforces_closed_outcomes_and_renders_prometheus() {
        let sink = TelemetrySink::new();
        sink.record_kek_rotation("rotated");
        sink.record_kek_rotation("rotated");
        sink.record_kek_rotation("already_current");
        sink.record_kek_rotation("skipped_shredded");
        sink.record_kek_rotation("failed");
        sink.record_kek_rotation("tenant_12345_unbounded");

        assert_eq!(sink.kek_rotations("rotated"), 2);
        assert_eq!(sink.kek_rotations("already_current"), 1);
        assert_eq!(sink.kek_rotations("skipped_shredded"), 1);
        assert_eq!(sink.kek_rotations("failed"), 1);
        assert_eq!(sink.kek_rotations("tenant_12345_unbounded"), 0);

        let rendered = sink.render_prometheus();
        assert!(rendered.contains("# TYPE pgaaf_kek_rotations_total counter\n"));
        assert!(rendered.contains("pgaaf_kek_rotations_total{outcome=\"rotated\"} 2\n"));
        assert!(rendered.contains("pgaaf_kek_rotations_total{outcome=\"already_current\"} 1\n"));
        assert!(rendered.contains("pgaaf_kek_rotations_total{outcome=\"skipped_shredded\"} 1\n"));
        assert!(rendered.contains("pgaaf_kek_rotations_total{outcome=\"failed\"} 1\n"));
        assert!(!rendered.contains("tenant_12345_unbounded"));
    }

    #[test]
    fn app_db_allowlist_validates_dedupes_caps_and_clamps_invalid_floats() {
        let default_sink = TelemetrySink::new();
        assert_eq!(default_sink.allowed_app_dbs(), &["desk".to_string()]);
        assert!(default_sink.is_allowed_app_db("desk"));
        assert!(default_sink.is_allowed_app_db("desk.create_work_item"));
        assert!(!default_sink.is_allowed_app_db("alpha.publish"));
        assert!(!default_sink.is_allowed_app_db("tenant_12345"));

        let oversized = "a".repeat(33);
        let validated = TelemetrySink::with_allowed_app_dbs([
            "",
            "UPPER",
            "bad-dash",
            "bad.dot",
            oversized.as_str(),
            "desk",
            "alpha",
            "desk",
            "beta_1",
        ]);
        assert_eq!(
            validated.allowed_app_dbs(),
            &["desk".to_string(), "alpha".to_string(), "beta_1".to_string()]
        );

        let many: Vec<String> = (0..32).map(|i| format!("app_{i}")).collect();
        let capped = TelemetrySink::with_allowed_app_dbs(many);
        assert_eq!(capped.allowed_app_dbs().len(), MAX_ALLOWED_APP_DBS);
        assert_eq!(capped.allowed_app_dbs().first().map(String::as_str), Some("app_0"));
        assert_eq!(capped.allowed_app_dbs().last().map(String::as_str), Some("app_15"));

        default_sink.set_notify_queue_usage_ratio(f64::NAN);
        assert!(default_sink.render_prometheus().contains("pgaaf_notify_queue_usage_ratio{cluster=\"primary\"} 0\n"));
        default_sink.set_notify_queue_usage_ratio(1.7);
        assert!(default_sink.render_prometheus().contains("pgaaf_notify_queue_usage_ratio{cluster=\"primary\"} 1\n"));
        default_sink.record_pool_wait_ms(PoolRole::Primary, PoolWaitOutcome::EvictedRetry, -5.0);
        assert!(default_sink.render_prometheus().contains("pgaaf_pool_wait_ms_sum{pool_role=\"primary\",outcome=\"evicted_retry\"} 0\n"));
    }

    #[cfg(feature = "telemetry-otlp")]
    mod otlp_tests {
        use super::*;
        use crate::format_application_name;
        use crate::telemetry::otlp::{OtlpTraceConfig, OtlpTracer};
        use opentelemetry_sdk::error::OTelSdkResult;
        use opentelemetry_sdk::trace::{SpanData, SpanExporter};
        use std::sync::{Arc, Mutex};
        use std::time::Duration;
        use tokio::sync::Notify;

        #[derive(Debug, Clone)]
        struct BlockingMockExporter {
            gate: Arc<Notify>,
            exported: Arc<Mutex<Vec<SpanData>>>,
        }

        impl SpanExporter for BlockingMockExporter {
            fn export(
                &self,
                batch: Vec<SpanData>,
            ) -> impl std::future::Future<Output = OTelSdkResult> + Send {
                let gate = Arc::clone(&self.gate);
                let exported = Arc::clone(&self.exported);
                async move {
                    gate.notified().await;
                    exported.lock().expect("lock exported").extend(batch);
                    Ok(())
                }
            }
        }

        #[tokio::test]
        async fn otlp_unset_endpoint_is_noop_and_preserves_incoming_traceparent() {
            let sink = Arc::new(TelemetrySink::new());
            let tracer = OtlpTracer::from_endpoint(None, "pgaaf-test", Arc::clone(&sink))
                .expect("noop tracer");
            assert!(!tracer.is_enabled());

            let incoming = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
            let span = tracer.start_span("gateway.query", Some(incoming), &[]);
            assert_eq!(span.traceparent(), Some(incoming));
            drop(span);
            assert_eq!(sink.otel_spans_dropped(), 0);
        }

        #[tokio::test]
        async fn otlp_drop_on_full_fails_open_and_increments_dropped_counter() {
            let sink = Arc::new(TelemetrySink::new());
            let gate = Arc::new(Notify::new());
            let exported = Arc::new(Mutex::new(Vec::new()));
            let exporter = BlockingMockExporter {
                gate: Arc::clone(&gate),
                exported: Arc::clone(&exported),
            };

            let mut cfg = OtlpTraceConfig::new("http://127.0.0.1:4318", "pgaaf-test");
            cfg.max_queue_size = 2;
            cfg.max_export_batch_size = 1;
            cfg.scheduled_delay = Duration::from_secs(60);
            cfg.export_timeout = Duration::from_secs(5);

            let tracer = OtlpTracer::with_exporter(exporter, cfg, Arc::clone(&sink));
            assert!(tracer.is_enabled());

            // Emit 12 spans rapidly while the exporter is blocked on the first batch.
            for idx in 0..12 {
                let mut span = tracer.start_span(
                    "gateway.command",
                    Some("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
                    &[("pgaaf.contract", format!("desk.cmd_{idx}"))],
                );
                let tp = span.traceparent().expect("active traceparent").to_string();
                assert!(
                    tp.starts_with("00-4bf92f3577b34da6a3ce929d0e0e4736-"),
                    "child span must preserve incoming trace_id, got {tp}"
                );
                assert_eq!(tp.len(), 55, "W3C traceparent must be 55 ASCII bytes");
                assert_eq!(format_application_name(&tp).len(), 61);
                span.set_attribute("pgaaf.op", "command");
                drop(span);
                // Yield once after the first span so the worker picks it up and blocks inside export().
                if idx == 0 {
                    tokio::task::yield_now().await;
                }
            }

            let dropped = sink.otel_spans_dropped();
            assert!(
                dropped >= 8,
                "expected fail-open queue saturation drops >= 8, got {dropped}"
            );
            assert!(
                sink.render_prometheus()
                    .contains(&format!("pgaaf_otel_spans_dropped_total {dropped}\n"))
            );

            // Unblock exporter and shut down cleanly.
            gate.notify_waiters();
            tracer.shutdown();
        }

        #[test]
        fn otlp_signal_endpoint_preserved_verbatim_and_base_endpoint_appends_v1_traces() {
            use crate::telemetry::otlp::resolve_otlp_traces_endpoint;

            assert_eq!(
                resolve_otlp_traces_endpoint(
                    Some("http://127.0.0.1:4318/ingest/traces"),
                    Some("http://127.0.0.1:4318")
                ),
                Some(("http://127.0.0.1:4318/ingest/traces".to_string(), true))
            );
            assert_eq!(
                resolve_otlp_traces_endpoint(None, Some("http://127.0.0.1:4318")),
                Some(("http://127.0.0.1:4318/v1/traces".to_string(), false))
            );
            assert_eq!(
                resolve_otlp_traces_endpoint(Some("  "), Some("http://127.0.0.1:4318/")),
                Some(("http://127.0.0.1:4318/v1/traces".to_string(), false))
            );
            assert_eq!(resolve_otlp_traces_endpoint(None, None), None);
        }

        #[tokio::test]
        async fn otlp_flush_respects_shared_deadline_when_exporter_blocks() {
            let sink = Arc::new(TelemetrySink::new());
            let gate = Arc::new(Notify::new());
            let exported = Arc::new(Mutex::new(Vec::new()));
            let exporter = BlockingMockExporter {
                gate: Arc::clone(&gate),
                exported,
            };

            let mut cfg = OtlpTraceConfig::new("http://127.0.0.1:4318", "pgaaf-test");
            cfg.max_queue_size = 4;
            cfg.max_export_batch_size = 1;
            cfg.scheduled_delay = Duration::from_secs(60);
            cfg.export_timeout = Duration::from_secs(5);

            let tracer = OtlpTracer::with_exporter(exporter, cfg, sink);
            let span = tracer.start_span("gateway.query", None, &[]);
            drop(span);
            tokio::task::yield_now().await;

            let started = tokio::time::Instant::now();
            tracer.flush(Duration::from_millis(80)).await;
            let elapsed = started.elapsed();
            assert!(
                elapsed < Duration::from_millis(400),
                "flush exceeded bounded deadline: {elapsed:?}"
            );

            gate.notify_waiters();
            tracer.shutdown();
        }
    }
}
