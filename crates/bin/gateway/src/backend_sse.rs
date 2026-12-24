use super::PgGatewayBackend;
use crate::registry::roles_allow;
use pgaaf_core_axioms::{CausalToken, PgLsn, Uuid};
use pgaaf_foundation::{
    AuthContext, EventNotification, SseBackfillCursor, SseBackfillResult, SurfaceError,
};
use pgaaf_strata::tokio_postgres;
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;
use tokio::sync::broadcast;

fn canonical_event_contract_id(contract_id: &str) -> &str {
    match contract_id {
        "pgaaf_work_item_assigned" => "desk.event_work_item_assigned",
        "pgaaf_work_item_created" => "desk.event_work_item_created",
        other => other,
    }
}

#[allow(clippy::result_large_err)]
impl PgGatewayBackend {
    /// Resolves the authorized event contract IDs for an SSE subscription or backfill request
    /// inside an active read-only transaction with pooled RLS context already set.
    async fn resolve_allowed_event_contracts(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        contract_id: &str,
        cid: &str,
    ) -> Result<Vec<String>, SurfaceError> {
        if contract_id == "all" {
            let rows = tx
                .query(
                    "SELECT contract_id, required_roles::text[] \
                     FROM runtime.contract_metadata \
                     WHERE primitive_kind = 'event'",
                    &[],
                )
                .await
                .map_err(|e| self.map_pg_err(&e, cid))?;
            let allowed: Vec<String> = rows
                .into_iter()
                .filter_map(|row| {
                    let cid_val: String = row.get(0);
                    let required_roles: Vec<String> = row.get(1);
                    if roles_allow(&required_roles, &auth.roles) {
                        Some(cid_val)
                    } else {
                        None
                    }
                })
                .collect();
            if allowed.is_empty() {
                return Err(SurfaceError::forbidden(
                    "Caller lacks read role for event stream",
                    cid,
                ));
            }
            Ok(allowed)
        } else {
            let canonical_id = canonical_event_contract_id(contract_id);
            Self::verify_contract_roles(tx, auth, canonical_id, "event", cid)
                .await
                .map_err(|e| self.unwrap_call_err(e, cid))?;
            Ok(vec![canonical_id.to_string()])
        }
    }

    /// Returns a per-subscriber broadcast receiver that forwards only events matching
    /// `(tenant_id, app_instance_id)` and the caller's authorized `allowed_contracts`.
    pub(super) fn spawn_scoped_event_receiver(
        &self,
        auth: &AuthContext,
        allowed_contracts: HashSet<String>,
    ) -> broadcast::Receiver<EventNotification> {
        let (scoped_tx, scoped_rx) = broadcast::channel(512);
        let mut raw_rx = self.event_tx.subscribe();
        let mut evict_rx = self.eviction_tx.subscribe();
        let tenant_id = auth.tenant_id;
        let instance_id = auth.app_instance_id;
        let principal_id = auth.principal_id;
        let auth_epoch = auth.policy_epoch;

        tokio::spawn(async move {
            let mut liveness = tokio::time::interval(Duration::from_secs(30));
            liveness.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    msg = raw_rx.recv() => {
                        match msg {
                            Ok(ev) => {
                                if ev.is_lag_sentinel() {
                                    if scoped_tx.send(ev).is_err() {
                                        break;
                                    }
                                } else if ev.tenant_id == tenant_id
                                    && ev.app_instance_id == instance_id
                                    && allowed_contracts.contains(&ev.contract_id)
                                    && scoped_tx.send(ev).is_err()
                                {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                if scoped_tx
                                    .send(EventNotification::lag_sentinel(tenant_id, instance_id))
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    evict = evict_rx.recv() => {
                        match evict {
                            Ok((pid, epoch)) => {
                                if pid.0.is_nil() || (pid == principal_id && epoch > auth_epoch) {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => break,
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    _ = liveness.tick() => {
                        if scoped_tx.receiver_count() == 0 {
                            break;
                        }
                    }
                }
            }
        });

        scoped_rx
    }

    pub(super) async fn subscribe_events_impl(
        &self,
        auth: &AuthContext,
        contract_id: &str,
    ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
        let cid = Uuid::now_v7().to_string();
        let canonical_id = canonical_event_contract_id(contract_id);
        if contract_id != "all" && self.registry.find_event(canonical_id).is_none() {
            return Err(SurfaceError::not_found(
                format!("Unknown event contract '{contract_id}'"),
                &cid,
            ));
        }

        let mut client = self
            .router
            .primary_checked()
            .await
            .map_err(|e| self.map_router_err(e, &cid))?;
        let tx = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::set_pooled_ctx(&tx, auth, None, &cid)
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::check_tenant_not_offboarded(&tx, &self.error_catalog, &cid)
            .await
            .map_err(|e| self.unwrap_call_err(e, &cid))?;
        let allowed_vec = self
            .resolve_allowed_event_contracts(&tx, auth, contract_id, &cid)
            .await?;
        tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;

        let allowed_contracts: HashSet<String> = allowed_vec.into_iter().collect();
        Ok(self.spawn_scoped_event_receiver(auth, allowed_contracts))
    }

    pub(super) async fn verify_policy_epoch_impl(
        &self,
        auth: &AuthContext,
    ) -> Result<(), SurfaceError> {
        let cid = Uuid::now_v7().to_string();
        let mut client = self
            .router
            .primary_checked()
            .await
            .map_err(|e| self.map_router_err(e, &cid))?;
        let tx = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::set_pooled_ctx(&tx, auth, None, &cid)
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::check_tenant_not_offboarded(&tx, &self.error_catalog, &cid)
            .await
            .map_err(|e| self.unwrap_call_err(e, &cid))?;
        Self::check_policy_epoch_in_tx(&tx, auth, &cid)
            .await
            .map_err(|e| self.unwrap_call_err(e, &cid))?;
        tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;
        Ok(())
    }

    pub(super) async fn read_sse_backfill_impl(
        &self,
        auth: &AuthContext,
        contract_id: &str,
        cursor: &SseBackfillCursor,
        max_events: u32,
    ) -> Result<SseBackfillResult, SurfaceError> {
        let cid = Uuid::now_v7().to_string();
        let canonical_id = canonical_event_contract_id(contract_id);
        if contract_id != "all" && self.registry.find_event(canonical_id).is_none() {
            return Err(SurfaceError::not_found(
                format!("Unknown event contract '{contract_id}'"),
                &cid,
            ));
        }

        let mut client = self
            .router
            .primary_checked()
            .await
            .map_err(|e| self.map_router_err(e, &cid))?;
        let tx = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::set_pooled_ctx(&tx, auth, None, &cid)
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::check_tenant_not_offboarded(&tx, &self.error_catalog, &cid)
            .await
            .map_err(|e| self.unwrap_call_err(e, &cid))?;
        Self::check_policy_epoch_in_tx(&tx, auth, &cid)
            .await
            .map_err(|e| self.unwrap_call_err(e, &cid))?;

        let allowed_contracts = self
            .resolve_allowed_event_contracts(&tx, auth, contract_id, &cid)
            .await?;

        let clamped_max = i32::try_from(max_events.clamp(1, 256)).unwrap_or(256);
        let rows = tx
            .query(
                "SELECT resync_required, resync_reason, server_tli, latest_cursor, \
                        outbox_seq, contract_id, channel, commit_tli, commit_lsn::text, payload_json \
                 FROM runtime.read_sse_backfill($1, $2, $3, $4)",
                &[
                    &cursor.outbox_seq,
                    &cursor.timeline_id,
                    &allowed_contracts,
                    &clamped_max,
                ],
            )
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;

        let Some(first) = rows.first() else {
            return Ok(SseBackfillResult {
                resync_required: false,
                resync_reason: None,
                server_tli: cursor.timeline_id,
                latest_cursor: cursor.to_string(),
                events: Vec::new(),
            });
        };

        let resync_required: bool = first.try_get(0).map_err(|e| self.map_pg_err(&e, &cid))?;
        let resync_reason: Option<String> =
            first.try_get(1).map_err(|e| self.map_pg_err(&e, &cid))?;
        let server_tli: i32 = first.try_get(2).map_err(|e| self.map_pg_err(&e, &cid))?;
        let latest_cursor: String = first.try_get(3).map_err(|e| self.map_pg_err(&e, &cid))?;

        if resync_required {
            return Ok(SseBackfillResult {
                resync_required: true,
                resync_reason,
                server_tli,
                latest_cursor,
                events: Vec::new(),
            });
        }

        let mut events = Vec::with_capacity(rows.len());
        for row in rows {
            let outbox_seq: Option<i64> = row.try_get(4).map_err(|e| self.map_pg_err(&e, &cid))?;
            let ev_contract_id: String = row
                .try_get::<_, Option<String>>(5)
                .map_err(|e| self.map_pg_err(&e, &cid))?
                .unwrap_or_default();
            let channel: String = row
                .try_get::<_, Option<String>>(6)
                .map_err(|e| self.map_pg_err(&e, &cid))?
                .unwrap_or_default();
            let commit_tli: Option<i32> = row.try_get(7).map_err(|e| self.map_pg_err(&e, &cid))?;
            let commit_lsn_raw: Option<String> =
                row.try_get(8).map_err(|e| self.map_pg_err(&e, &cid))?;
            let payload: Value = row
                .try_get::<_, Option<Value>>(9)
                .map_err(|e| self.map_pg_err(&e, &cid))?
                .unwrap_or(Value::Null);
            let causal_token = match (
                commit_tli.and_then(|v| u32::try_from(v).ok()),
                commit_lsn_raw.as_deref().and_then(|s| PgLsn::parse(s).ok()),
            ) {
                (Some(timeline_id), Some(lsn)) => Some(CausalToken { timeline_id, lsn }),
                _ => None,
            };
            events.push(EventNotification {
                channel,
                contract_id: ev_contract_id,
                tenant_id: auth.tenant_id,
                app_instance_id: auth.app_instance_id,
                payload,
                causal_token,
                outbox_seq,
            });
        }

        Ok(SseBackfillResult {
            resync_required: false,
            resync_reason: None,
            server_tli,
            latest_cursor,
            events,
        })
    }
}
