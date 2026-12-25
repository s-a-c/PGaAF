#![forbid(unsafe_code)]

use crate::sse::EventNotification;
use pgaaf_core_axioms::PrincipalId;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

pub const MAX_SSE_BACKFILL_EVENTS: u32 = 256;
pub const COALESCE_WINDOW: Duration = Duration::from_millis(50);

/// Classified outcome of a policy-epoch eviction broadcast receive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvictionAction {
    Revoked(i64),
    Ignore,
    Closed,
}

/// Pure eviction-epoch classifier shared by coalesced and router SSE streams (`ADR-0534`).
///
/// Uses `saturating_add(1)` for wildcard (`Uuid::nil()`) and `Lagged` fail-closed revocations so
/// `auth_epoch == i64::MAX` never panics in debug builds or wraps in release builds.
pub fn match_eviction_epoch(
    principal_id: PrincipalId,
    auth_epoch: i64,
    recv: Result<(PrincipalId, i64), RecvError>,
) -> EvictionAction {
    match recv {
        Ok((pid, _)) if pid.0.is_nil() => EvictionAction::Revoked(auth_epoch.saturating_add(1)),
        Ok((pid, epoch)) if pid == principal_id && epoch > auth_epoch => {
            EvictionAction::Revoked(epoch)
        }
        Ok(_) => EvictionAction::Ignore,
        Err(RecvError::Lagged(_)) => EvictionAction::Revoked(auth_epoch.saturating_add(1)),
        Err(RecvError::Closed) => EvictionAction::Closed,
    }
}

/// Non-blocking drain returning the first matching revocation epoch, or `None` if empty or closed.
pub fn poll_pending_eviction(
    rx: &mut Receiver<(PrincipalId, i64)>,
    principal_id: PrincipalId,
    auth_epoch: i64,
) -> Option<i64> {
    loop {
        let mapped = match rx.try_recv() {
            Ok(item) => Ok(item),
            Err(TryRecvError::Lagged(n)) => Err(RecvError::Lagged(n)),
            Err(TryRecvError::Closed) => Err(RecvError::Closed),
            Err(TryRecvError::Empty) => return None,
        };
        match match_eviction_epoch(principal_id, auth_epoch, mapped) {
            EvictionAction::Revoked(epoch) => return Some(epoch),
            EvictionAction::Ignore => continue,
            EvictionAction::Closed => return None,
        }
    }
}

/// Awaits the next matching revocation epoch. Parks forever when the broadcast sender closes.
pub async fn next_matching_eviction(
    rx: &mut Receiver<(PrincipalId, i64)>,
    principal_id: PrincipalId,
    auth_epoch: i64,
) -> i64 {
    loop {
        match match_eviction_epoch(principal_id, auth_epoch, rx.recv().await) {
            EvictionAction::Revoked(epoch) => return epoch,
            EvictionAction::Ignore => continue,
            EvictionAction::Closed => std::future::pending::<()>().await,
        }
    }
}

/// Returns the canonical `<tli>:<lsn>:<outbox_seq>` SSE `id:` for the causally highest event in
/// `events`, ordered by `(timeline_id, lsn, outbox_seq)`.
pub fn batch_max_event_id(events: &[EventNotification]) -> Option<String> {
    events
        .iter()
        .filter_map(|ev| {
            let tok = ev.causal_token?;
            let seq = ev.outbox_seq?;
            Some(((tok.timeline_id, tok.lsn, seq), ev))
        })
        .max_by_key(|(key, _)| *key)
        .and_then(|(_, ev)| ev.sse_event_id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_core_axioms::{AppInstanceId, CausalToken, PgLsn, TenantId, Uuid};
    use serde_json::Value;

    fn sample_event(tli: u32, lsn: &str, seq: i64) -> EventNotification {
        EventNotification {
            channel: "desk".to_string(),
            contract_id: "desk.event_work_item_created".to_string(),
            tenant_id: TenantId(Uuid::from_u128(1)),
            app_instance_id: AppInstanceId(Uuid::from_u128(2)),
            payload: Value::Null,
            causal_token: Some(CausalToken {
                timeline_id: tli,
                lsn: PgLsn::parse(lsn).expect("valid lsn"),
            }),
            outbox_seq: Some(seq),
        }
    }

    #[test]
    fn match_eviction_epoch_saturates_at_i64_max() {
        let principal = PrincipalId(Uuid::from_u128(10));
        let wildcard = PrincipalId(Uuid::nil());

        assert_eq!(
            match_eviction_epoch(principal, i64::MAX, Ok((wildcard, 1))),
            EvictionAction::Revoked(i64::MAX)
        );
        assert_eq!(
            match_eviction_epoch(principal, i64::MAX, Err(RecvError::Lagged(4))),
            EvictionAction::Revoked(i64::MAX)
        );
        assert_eq!(
            match_eviction_epoch(principal, 5, Ok((principal, 5))),
            EvictionAction::Ignore
        );
        assert_eq!(
            match_eviction_epoch(principal, 5, Ok((principal, 9))),
            EvictionAction::Revoked(9)
        );
        assert_eq!(
            match_eviction_epoch(principal, 5, Err(RecvError::Closed)),
            EvictionAction::Closed
        );
    }

    #[tokio::test]
    async fn eviction_helpers_saturate_at_i64_max_for_wildcard_and_lagged() {
        let principal = PrincipalId(Uuid::from_u128(10));
        let other = PrincipalId(Uuid::from_u128(11));

        let (tx, mut rx) = tokio::sync::broadcast::channel(4);
        let _ = tx.send((PrincipalId(Uuid::nil()), i64::MAX));
        assert_eq!(
            poll_pending_eviction(&mut rx, principal, i64::MAX),
            Some(i64::MAX)
        );

        let (tx_lag, mut rx_lag) = tokio::sync::broadcast::channel(1);
        let _ = tx_lag.send((other, 1));
        let _ = tx_lag.send((other, 2));
        assert_eq!(
            poll_pending_eviction(&mut rx_lag, principal, i64::MAX),
            Some(i64::MAX)
        );

        let (tx2, mut rx2) = tokio::sync::broadcast::channel(4);
        let _ = tx2.send((PrincipalId(Uuid::nil()), 1));
        assert_eq!(
            next_matching_eviction(&mut rx2, principal, i64::MAX).await,
            i64::MAX
        );

        let (tx_lag2, mut rx_lag2) = tokio::sync::broadcast::channel(1);
        let _ = tx_lag2.send((other, 1));
        let _ = tx_lag2.send((other, 2));
        assert_eq!(
            next_matching_eviction(&mut rx_lag2, principal, i64::MAX).await,
            i64::MAX
        );
    }

    #[test]
    fn batch_max_event_id_orders_by_timeline_lsn_then_seq() {
        assert_eq!(batch_max_event_id(&[]), None);

        let missing = EventNotification {
            causal_token: None,
            ..sample_event(1, "0/10", 99)
        };
        assert_eq!(batch_max_event_id(std::slice::from_ref(&missing)), None);

        let events = vec![
            sample_event(1, "0/900", 500),
            sample_event(2, "0/100", 1),
            sample_event(2, "0/100", 2),
            sample_event(2, "0/90", 99),
            missing,
        ];
        assert_eq!(
            batch_max_event_id(&events),
            Some("2:0/100:2".to_string())
        );
    }
}
