#![forbid(unsafe_code)]

use futures_util::Stream;
use pgaaf_core_axioms::{AppInstanceId, CausalToken, PgLsn, PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::time::Duration;

pub const BROADCAST_LAG_SENTINEL: &str = "__pgaaf_broadcast_lag__";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventNotification {
    pub channel: String,
    pub contract_id: String,
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub payload: Value,
    pub causal_token: Option<CausalToken>,
    #[serde(default)]
    pub outbox_seq: Option<i64>,
}

impl EventNotification {
    /// Creates a broadcast-lag sentinel event forwarded unconditionally to trigger `event: resync`.
    pub fn lag_sentinel(tenant_id: TenantId, app_instance_id: AppInstanceId) -> Self {
        Self {
            channel: BROADCAST_LAG_SENTINEL.to_string(),
            contract_id: BROADCAST_LAG_SENTINEL.to_string(),
            tenant_id,
            app_instance_id,
            payload: Value::Null,
            causal_token: None,
            outbox_seq: None,
        }
    }

    /// Returns `true` iff this notification is an internal broadcast-lag sentinel.
    pub fn is_lag_sentinel(&self) -> bool {
        self.channel == BROADCAST_LAG_SENTINEL || self.contract_id == BROADCAST_LAG_SENTINEL
    }

    /// Formats the canonical `<tli>:<lsn>:<outbox_seq>` SSE `id:` cursor when available.
    pub fn sse_event_id(&self) -> Option<String> {
        let tok = self.causal_token?;
        let seq = self.outbox_seq?;
        Some(format!("{}:{}:{}", tok.timeline_id, tok.lsn, seq))
    }
}

/// Canonical `(tli, lsn, outbox_seq)` cursor carried in SSE `id:` frames and `Last-Event-ID` (`ADR-069`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SseBackfillCursor {
    pub timeline_id: i32,
    pub lsn: PgLsn,
    pub outbox_seq: i64,
}

impl SseBackfillCursor {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let mut parts = trimmed.split(':');
        let tli_raw = parts.next().ok_or_else(|| {
            format!("Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>.")
        })?;
        let lsn_raw = parts.next().ok_or_else(|| {
            format!("Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>.")
        })?;
        let seq_raw = parts.next().ok_or_else(|| {
            format!("Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>.")
        })?;
        if parts.next().is_some() {
            return Err(format!(
                "Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>."
            ));
        }
        let timeline_id: i32 = tli_raw.parse().map_err(|_| {
            format!("Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>.")
        })?;
        if timeline_id < 1 {
            return Err(format!(
                "Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>."
            ));
        }
        let lsn = PgLsn::parse(lsn_raw).map_err(|_| {
            format!("Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>.")
        })?;
        let outbox_seq: i64 = seq_raw.parse().map_err(|_| {
            format!("Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>.")
        })?;
        if outbox_seq < 0 {
            return Err(format!(
                "Invalid Last-Event-ID cursor '{trimmed}'. Expected <tli>:<lsn>:<seq>."
            ));
        }
        Ok(Self {
            timeline_id,
            lsn,
            outbox_seq,
        })
    }
}

impl fmt::Display for SseBackfillCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.timeline_id, self.lsn, self.outbox_seq)
    }
}

impl std::str::FromStr for SseBackfillCursor {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Result of `SurfaceBackend::read_sse_backfill` (`ADR-069`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SseBackfillResult {
    pub resync_required: bool,
    pub resync_reason: Option<String>,
    pub server_tli: i32,
    pub latest_cursor: String,
    pub events: Vec<EventNotification>,
}

/// Output item yielded by [`coalesce_event_stream`] (`0518` q3, `ADR-069`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoalescedEvent {
    Delta(Vec<EventNotification>),
    Resync { reason: String },
    Revoked { policy_epoch: i64 },
}

struct CoalesceStreamState {
    principal_id: PrincipalId,
    initial_policy_epoch: i64,
    events: tokio::sync::broadcast::Receiver<EventNotification>,
    evictions: tokio::sync::broadcast::Receiver<(PrincipalId, i64)>,
    evictions_closed: bool,
    window: Duration,
    terminated: bool,
}

/// Shared coalesced SSE and instant revocation stream (`0518` q3).
///
/// Buffers burst `EventNotification` wakeups for `window` (50ms in production) and yields
/// [`CoalescedEvent::Delta`]. On receiving a `policy_epoch` eviction for `principal_id` with
/// `new_epoch > initial_policy_epoch`, immediately short-circuits any pending coalescing timer,
/// drops buffered deltas, yields [`CoalescedEvent::Revoked`], and terminates the stream.
pub fn coalesce_event_stream(
    principal_id: PrincipalId,
    initial_policy_epoch: i64,
    events: tokio::sync::broadcast::Receiver<EventNotification>,
    evictions: tokio::sync::broadcast::Receiver<(PrincipalId, i64)>,
    window: Duration,
) -> impl Stream<Item = CoalescedEvent> + Send + 'static {
    let state = CoalesceStreamState {
        principal_id,
        initial_policy_epoch,
        events,
        evictions,
        evictions_closed: false,
        window,
        terminated: false,
    };

    futures_util::stream::unfold(state, |mut state| async move {
        if state.terminated {
            return None;
        }

        // Phase 1: wait for the first domain notification or a policy eviction.
        let mut batch = loop {
            tokio::select! {
                biased;
                ev = state.evictions.recv(), if !state.evictions_closed => {
                    match ev {
                        Ok((ev_principal, new_epoch))
                            if ev_principal.0.is_nil()
                                || (ev_principal == state.principal_id
                                    && new_epoch > state.initial_policy_epoch) =>
                        {
                            let effective_epoch = if ev_principal.0.is_nil() {
                                state.initial_policy_epoch.saturating_add(1)
                            } else {
                                new_epoch
                            };
                            state.terminated = true;
                            return Some((CoalescedEvent::Revoked { policy_epoch: effective_epoch }, state));
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            state.terminated = true;
                            return Some((
                                CoalescedEvent::Revoked {
                                    policy_epoch: state.initial_policy_epoch.saturating_add(1),
                                },
                                state,
                            ));
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            state.evictions_closed = true;
                        }
                    }
                }
                msg = state.events.recv() => {
                    match msg {
                        Ok(notification) if notification.is_lag_sentinel() => {
                            return Some((
                                CoalescedEvent::Resync {
                                    reason: "broadcast_lag".to_string(),
                                },
                                state,
                            ));
                        }
                        Ok(notification) => break vec![notification],
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            return Some((
                                CoalescedEvent::Resync {
                                    reason: "broadcast_lag".to_string(),
                                },
                                state,
                            ));
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            return None;
                        }
                    }
                }
            }
        };

        // Phase 2: buffer burst wakeups for `window`, short-circuiting immediately on revocation.
        let deadline = tokio::time::Instant::now() + state.window;
        let sleep = tokio::time::sleep_until(deadline);
        tokio::pin!(sleep);

        loop {
            tokio::select! {
                biased;
                ev = state.evictions.recv(), if !state.evictions_closed => {
                    match ev {
                        Ok((ev_principal, new_epoch))
                            if ev_principal.0.is_nil()
                                || (ev_principal == state.principal_id
                                    && new_epoch > state.initial_policy_epoch) =>
                        {
                            let effective_epoch = if ev_principal.0.is_nil() {
                                state.initial_policy_epoch.saturating_add(1)
                            } else {
                                new_epoch
                            };
                            state.terminated = true;
                            return Some((CoalescedEvent::Revoked { policy_epoch: effective_epoch }, state));
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            state.terminated = true;
                            return Some((
                                CoalescedEvent::Revoked {
                                    policy_epoch: state.initial_policy_epoch.saturating_add(1),
                                },
                                state,
                            ));
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            state.evictions_closed = true;
                        }
                    }
                }
                () = &mut sleep => {
                    return Some((CoalescedEvent::Delta(batch), state));
                }
                msg = state.events.recv() => {
                    match msg {
                        Ok(notification) if notification.is_lag_sentinel() => {
                            return Some((
                                CoalescedEvent::Resync {
                                    reason: "broadcast_lag".to_string(),
                                },
                                state,
                            ));
                        }
                        Ok(notification) => batch.push(notification),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            return Some((
                                CoalescedEvent::Resync {
                                    reason: "broadcast_lag".to_string(),
                                },
                                state,
                            ));
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            state.terminated = true;
                            return Some((CoalescedEvent::Delta(batch), state));
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;
    use pgaaf_core_axioms::Uuid;
    use serde_json::json;

    fn sample_notification(seq: u64) -> EventNotification {
        EventNotification {
            channel: "pgaaf_work_item_created".to_string(),
            contract_id: "desk.create_work_item".to_string(),
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            payload: json!({ "seq": seq }),
            causal_token: None,
            outbox_seq: Some(seq as i64),
        }
    }

    #[tokio::test]
    async fn coalesce_event_stream_batches_burst_within_50ms_window() {
        let (ev_tx, ev_rx) = tokio::sync::broadcast::channel(16);
        let (_rev_tx, rev_rx) = tokio::sync::broadcast::channel(16);
        let principal = PrincipalId(Uuid::from_u128(10));

        let stream = coalesce_event_stream(principal, 1, ev_rx, rev_rx, Duration::from_millis(50));
        tokio::pin!(stream);

        let start = tokio::time::Instant::now();
        ev_tx.send(sample_notification(1)).unwrap();
        ev_tx.send(sample_notification(2)).unwrap();
        ev_tx.send(sample_notification(3)).unwrap();

        let item = stream.next().await.expect("coalesced delta");
        let elapsed = start.elapsed();

        match item {
            CoalescedEvent::Delta(batch) => {
                assert_eq!(batch.len(), 3);
                assert_eq!(batch[0].payload["seq"], 1);
                assert_eq!(batch[1].payload["seq"], 2);
                assert_eq!(batch[2].payload["seq"], 3);
            }
            other => panic!("expected CoalescedEvent::Delta, got {other:?}"),
        }
        assert!(
            elapsed >= Duration::from_millis(40),
            "expected ~50ms coalescing window, elapsed={elapsed:?}"
        );
    }

    #[tokio::test]
    async fn coalesce_event_stream_short_circuits_pending_window_on_revocation() {
        let (ev_tx, ev_rx) = tokio::sync::broadcast::channel(16);
        let (rev_tx, rev_rx) = tokio::sync::broadcast::channel(16);
        let principal = PrincipalId(Uuid::from_u128(10));
        let other_principal = PrincipalId(Uuid::from_u128(11));

        // Long 5s window proves revocation short-circuits the pending timer immediately.
        let stream = coalesce_event_stream(principal, 2, ev_rx, rev_rx, Duration::from_secs(5));
        tokio::pin!(stream);

        let start = tokio::time::Instant::now();
        ev_tx.send(sample_notification(1)).unwrap();
        // Unrelated principal and stale epoch must be ignored.
        rev_tx.send((other_principal, 99)).unwrap();
        rev_tx.send((principal, 2)).unwrap();
        // Spawn revocation shortly after the first event enters the coalescing window.
        let rev_tx_clone = rev_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(15)).await;
            let _ = rev_tx_clone.send((principal, 3));
        });

        let first = stream.next().await.expect("revoked event");
        let elapsed = start.elapsed();
        assert_eq!(first, CoalescedEvent::Revoked { policy_epoch: 3 });
        assert!(
            elapsed < Duration::from_millis(500),
            "revocation must short-circuit 5s window immediately, elapsed={elapsed:?}"
        );
        // Stream must terminate right after Revoked.
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn coalesce_event_stream_ignores_non_increasing_epoch_and_other_principals() {
        let (ev_tx, ev_rx) = tokio::sync::broadcast::channel(8);
        let (evict_tx, evict_rx) = tokio::sync::broadcast::channel(8);
        let principal = PrincipalId(Uuid::from_u128(10));
        let other_principal = PrincipalId(Uuid::from_u128(11));

        let mut stream = Box::pin(coalesce_event_stream(
            principal,
            5,
            ev_rx,
            evict_rx,
            Duration::from_millis(20),
        ));

        // Same or lower epoch for this principal, and higher epoch for a different principal,
        // must NOT evict the stream.
        let _ = evict_tx.send((principal, 5));
        let _ = evict_tx.send((principal, 4));
        let _ = evict_tx.send((other_principal, 99));
        let _ = ev_tx.send(EventNotification {
            channel: "desk".to_string(),
            contract_id: "desk.event_work_item_created".to_string(),
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            payload: json!({ "ok": true }),
            causal_token: None,
            outbox_seq: Some(1),
        });

        let first = stream.next().await.expect("delta should arrive");
        assert!(matches!(first, CoalescedEvent::Delta(ref batch) if batch.len() == 1));

        // Strictly higher epoch for this principal immediately revokes and closes the stream.
        let _ = evict_tx.send((principal, 6));
        assert_eq!(
            stream.next().await,
            Some(CoalescedEvent::Revoked { policy_epoch: 6 })
        );
        assert!(stream.next().await.is_none());
    }
}
