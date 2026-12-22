use crate::registry::{DomainRegistry, preview_atelier_revision_forma, roles_allow};
use async_trait::async_trait;
use pgaaf_core_axioms::{
    AppInstanceId, DecisionContext, IdempotencyKey, PrincipalId, TenantId, Uuid,
    validate_jsonb_payload,
};
use pgaaf_foundation::{
    AuthContext, CommandRequest, CommandResponse, DiscoveryEnvelope, ErrorCatalogEntry,
    EventNotification, FormaPreviewRequest, FormaPreviewResult, QueryRequest, QueryResponse,
    SurfaceBackend, SurfaceError, resolve_sqlstate,
};
use pgaaf_strata::tokio_postgres;
use pgaaf_strata::{
    AppDb, CausalReadRouter, OtlpTracer, OutboxState, PolicyEpochCoordinator, PoolRole,
    PoolWaitOutcome, RetrySafety, TelemetrySink, TypeCacheCallError, WaitForLsnOutcome,
    current_commit_token, current_observed_token, execute_with_type_cache_retry,
    execute_with_type_cache_retry_on, format_application_name,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

/// Live PostgreSQL 19 `SurfaceBackend` implementation backed by `crates/strata`
/// and a pluggable `DomainRegistry` (`0522` q3).
pub struct PgGatewayBackend {
    router: CausalReadRouter,
    registry: Arc<DomainRegistry>,
    error_catalog: Arc<Vec<ErrorCatalogEntry>>,
    issuer_url: String,
    event_tx: broadcast::Sender<EventNotification>,
    eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
    telemetry_sink: Arc<TelemetrySink>,
    otlp_tracer: OtlpTracer,
}

impl PgGatewayBackend {
    pub async fn new(
        router: CausalReadRouter,
        coordinator: PolicyEpochCoordinator,
        issuer_url: impl Into<String>,
    ) -> Result<Self, String> {
        Self::new_with_registry(
            router,
            coordinator,
            issuer_url,
            Arc::new(DomainRegistry::default_registry()),
        )
        .await
    }

    pub async fn new_with_registry(
        router: CausalReadRouter,
        coordinator: PolicyEpochCoordinator,
        issuer_url: impl Into<String>,
        registry: Arc<DomainRegistry>,
    ) -> Result<Self, String> {
        Self::new_with_telemetry(
            router,
            coordinator,
            issuer_url,
            registry,
            Arc::new(TelemetrySink::new()),
            OtlpTracer::noop(),
        )
        .await
    }

    pub async fn new_with_telemetry(
        router: CausalReadRouter,
        coordinator: PolicyEpochCoordinator,
        issuer_url: impl Into<String>,
        registry: Arc<DomainRegistry>,
        telemetry_sink: Arc<TelemetrySink>,
        otlp_tracer: OtlpTracer,
    ) -> Result<Self, String> {
        let client = router.primary().await?;
        let rows = client
            .query(
                "SELECT sqlstate, error_code, http_status, cli_exit_code, mcp_is_error, \
                        retryable, problem_type_uri, title \
                 FROM runtime.error_catalog",
                &[],
            )
            .await
            .map_err(|e| format!("failed to load runtime.error_catalog: {e}"))?;

        let catalog: Vec<ErrorCatalogEntry> = rows
            .into_iter()
            .map(|r| ErrorCatalogEntry {
                sqlstate: r.get(0),
                error_code: r.get(1),
                http_status: r.get::<_, i16>(2) as u16,
                cli_exit_code: r.get::<_, i16>(3) as i32,
                mcp_is_error: r.get(4),
                retryable: r.get(5),
                problem_type_uri: r.get(6),
                title: r.get(7),
            })
            .collect();

        let (event_tx, _) = broadcast::channel(256);
        let (eviction_tx, _) = broadcast::channel(256);

        let mut domain_rx = coordinator.subscribe_domain_events();
        let event_tx_bg = event_tx.clone();
        tokio::spawn(async move {
            loop {
                match domain_rx.recv().await {
                    Ok(msg) => {
                        let tenant_id = msg
                            .payload
                            .get("tenant_id")
                            .and_then(Value::as_str)
                            .and_then(|s| Uuid::parse_str(s).ok())
                            .map(TenantId);
                        let instance_id = msg
                            .payload
                            .get("app_instance_id")
                            .and_then(Value::as_str)
                            .and_then(|s| Uuid::parse_str(s).ok())
                            .map(AppInstanceId);
                        if let (Some(tenant_id), Some(app_instance_id)) = (tenant_id, instance_id) {
                            let contract_id = match msg.channel.as_str() {
                                "pgaaf_work_item_assigned" => {
                                    "desk.event_work_item_assigned".to_string()
                                }
                                "pgaaf_work_item_created" => {
                                    "desk.event_work_item_created".to_string()
                                }
                                _ => msg
                                    .payload
                                    .get("contract_id")
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                                    .unwrap_or_else(|| msg.channel.clone()),
                            };
                            let _ = event_tx_bg.send(EventNotification {
                                channel: msg.channel,
                                contract_id,
                                tenant_id,
                                app_instance_id,
                                payload: msg.payload,
                                causal_token: None,
                            });
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        let mut raw_evict_rx = coordinator.subscribe_policy_evictions();
        let eviction_tx_bg = eviction_tx.clone();
        tokio::spawn(async move {
            loop {
                match raw_evict_rx.recv().await {
                    Ok((pid, epoch)) => {
                        let _ = eviction_tx_bg.send((PrincipalId(pid), epoch));
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        Ok(Self {
            router,
            registry,
            error_catalog: Arc::new(catalog),
            issuer_url: issuer_url.into(),
            event_tx,
            eviction_tx,
            telemetry_sink,
            otlp_tracer,
        })
    }

    fn map_pg_err(&self, err: &tokio_postgres::Error, correlation_id: &str) -> SurfaceError {
        let sqlstate = err.code().map(|c| c.code()).unwrap_or("XX000");
        SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, sqlstate, correlation_id))
    }

    async fn set_pooled_ctx(
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        traceparent_override: Option<&str>,
        correlation_id: &str,
    ) -> Result<(), tokio_postgres::Error> {
        let roles_csv = auth.roles.join(",");
        let app_name = format_application_name(
            traceparent_override
                .or(auth.traceparent.as_deref())
                .unwrap_or(correlation_id),
        );
        tx.execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', $4, true), \
                    set_config('application_name', $5, true)",
            &[
                &auth.tenant_id.0.to_string(),
                &auth.app_instance_id.0.to_string(),
                &auth.principal_id.0.to_string(),
                &roles_csv,
                &app_name,
            ],
        )
        .await?;
        Ok(())
    }

    /// Dynamic RBAC check against `runtime.contract_metadata.required_roles` (`0522` q3).
    /// Because `runtime.contract_metadata` enforces `FORCE ROW LEVEL SECURITY` via
    /// `required_roles && runtime.caller_roles()`, a missing row for a known `DomainRegistry`
    /// contract fails closed with `403 Forbidden`.
    #[allow(clippy::result_large_err)]
    async fn verify_contract_roles(
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        contract_id: &str,
        primitive_kind: &str,
        cid: &str,
    ) -> Result<(), TypeCacheCallError<SurfaceError>> {
        let row = tx
            .query_opt(
                "SELECT required_roles::text[] \
                 FROM runtime.contract_metadata \
                 WHERE contract_id = $1 \
                   AND primitive_kind = $2::text::runtime.primitive_kind",
                &[&contract_id, &primitive_kind],
            )
            .await
            .map_err(TypeCacheCallError::Pg)?;

        let Some(row) = row else {
            return Err(TypeCacheCallError::Other(SurfaceError::forbidden(
                format!(
                    "Caller lacks required role for {primitive_kind} contract '{contract_id}'"
                ),
                cid,
            )));
        };

        let required_roles: Vec<String> = row.try_get(0).map_err(TypeCacheCallError::Pg)?;
        if !roles_allow(&required_roles, &auth.roles) {
            return Err(TypeCacheCallError::Other(SurfaceError::forbidden(
                format!(
                    "Caller lacks required role for {primitive_kind} contract '{contract_id}'"
                ),
                cid,
            )));
        }

        Ok(())
    }

    fn unwrap_call_err(&self, err: TypeCacheCallError<SurfaceError>, cid: &str) -> SurfaceError {
        match err {
            TypeCacheCallError::Pg(e) => self.map_pg_err(&e, cid),
            TypeCacheCallError::Other(s) => s,
        }
    }

    fn build_decision_ctx(
        auth: &AuthContext,
        idem: &IdempotencyKey,
        payload: &Value,
    ) -> DecisionContext {
        let mut hasher = Sha256::new();
        hasher.update(payload.to_string().as_bytes());
        let digest: [u8; 32] = hasher.finalize().into();
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        DecisionContext {
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            principal_id: auth.principal_id,
            idempotency_key: idem.clone(),
            request_sha256: digest,
            logical_clock_ms: now_ms,
            policy_epoch: auth.policy_epoch,
        }
    }

    /// Returns a per-subscriber broadcast receiver that forwards only events matching
    /// `(tenant_id, app_instance_id)` and the caller's authorized `allowed_contracts`.
    fn spawn_scoped_event_receiver(
        &self,
        auth: &AuthContext,
        allowed_contracts: HashSet<String>,
    ) -> broadcast::Receiver<EventNotification> {
        let (scoped_tx, scoped_rx) = broadcast::channel(128);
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
                                if ev.tenant_id == tenant_id
                                    && ev.app_instance_id == instance_id
                                    && allowed_contracts.contains(&ev.contract_id)
                                    && scoped_tx.send(ev).is_err()
                                {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                if scoped_tx.receiver_count() == 0 {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    evict = evict_rx.recv() => {
                        match evict {
                            Ok((pid, epoch)) => {
                                if pid == principal_id && epoch > auth_epoch {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                if scoped_tx.receiver_count() == 0 {
                                    break;
                                }
                            }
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
}

#[async_trait]
impl SurfaceBackend for PgGatewayBackend {
    async fn discover(
        &self,
        auth: &AuthContext,
        surface: &str,
        major_version: i32,
        tier: &str,
    ) -> Result<DiscoveryEnvelope, SurfaceError> {
        let cid = Uuid::now_v7().to_string();
        let auth_owned = auth.clone();
        let surface_owned = surface.to_string();
        let tier_owned = tier.to_string();
        let raw = execute_with_type_cache_retry(
            self.router.primary_pool(),
            RetrySafety::ReadOnlyOrIdempotent,
            |_| SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid)),
            |client| {
                let cid = cid.clone();
                let auth_owned = auth_owned.clone();
                let surface_owned = surface_owned.clone();
                let tier_owned = tier_owned.clone();
                Box::pin(async move {
                    let tx = client
                        .build_transaction()
                        .read_only(true)
                        .start()
                        .await
                        .map_err(TypeCacheCallError::Pg)?;
                    Self::set_pooled_ctx(&tx, &auth_owned, None, &cid)
                        .await
                        .map_err(TypeCacheCallError::Pg)?;
                    let row = tx
                        .query_one(
                            "SELECT runtime.discover_surface($1, $2, $3)",
                            &[&surface_owned, &major_version, &tier_owned],
                        )
                        .await
                        .map_err(TypeCacheCallError::Pg)?;
                    let val: Value = row.try_get(0).map_err(TypeCacheCallError::Pg)?;
                    tx.commit().await.map_err(TypeCacheCallError::Pg)?;
                    Ok(val)
                })
            },
        )
        .await
        .map_err(|e| self.unwrap_call_err(e, &cid))?;

        serde_json::from_value(raw).map_err(|_| {
            SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid))
        })
    }

    async fn execute_command(
        &self,
        auth: &AuthContext,
        req: CommandRequest,
    ) -> Result<CommandResponse, SurfaceError> {
        let cid = Uuid::now_v7().to_string();
        let mut span = self.otlp_tracer.start_span(
            "gateway.command",
            auth.traceparent.as_deref(),
            &[
                ("pgaaf.contract", req.contract_id.clone()),
                ("pgaaf.operation", "command".to_string()),
            ],
        );
        let active_traceparent = span.traceparent().map(str::to_string);

        let Some(module) = self.registry.find_command(&req.contract_id).cloned() else {
            span.set_status_error("unknown command contract");
            return Err(SurfaceError::not_found(
                format!("Unknown command contract '{}'", req.contract_id),
                &cid,
            ));
        };

        if let Err(err) = validate_jsonb_payload(&req.payload) {
            span.set_status_error("invalid jsonb payload");
            let mut problem = resolve_sqlstate(&self.error_catalog, "P0013", &cid);
            problem.detail = err.to_string();
            return Err(SurfaceError::from_problem(problem));
        }

        let decision_ctx = Self::build_decision_ctx(auth, &req.idempotency_key, &req.payload);
        let auth_owned = auth.clone();
        let error_catalog = Arc::clone(&self.error_catalog);
        let started = Instant::now();

        let result = execute_with_type_cache_retry(
            self.router.primary_pool(),
            RetrySafety::ReadOnlyOrIdempotent,
            |_| SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid)),
            |client| {
                let cid = cid.clone();
                let module = module.clone();
                let auth_owned = auth_owned.clone();
                let req = req.clone();
                let decision_ctx = decision_ctx.clone();
                let error_catalog = Arc::clone(&error_catalog);
                let active_traceparent = active_traceparent.clone();
                Box::pin(async move {
                    let tx = client
                        .transaction()
                        .await
                        .map_err(TypeCacheCallError::Pg)?;
                    Self::set_pooled_ctx(&tx, &auth_owned, active_traceparent.as_deref(), &cid)
                        .await
                        .map_err(TypeCacheCallError::Pg)?;

                    Self::verify_contract_roles(&tx, &auth_owned, &req.contract_id, "command", &cid)
                        .await?;

                    let receipt = module
                        .execute_command(&tx, &auth_owned, &req, &decision_ctx, &error_catalog, &cid)
                        .await?;

                    tx.commit().await.map_err(TypeCacheCallError::Pg)?;

                    let causal_token = current_commit_token(client).await.map_err(|_| {
                        TypeCacheCallError::Other(SurfaceError::from_problem(resolve_sqlstate(
                            &error_catalog,
                            "XX000",
                            &cid,
                        )))
                    })?;
                    Ok((receipt, causal_token))
                })
            },
        )
        .await;

        let elapsed = started.elapsed();
        let (receipt, causal_token) = match result {
            Ok(ok) => {
                self.telemetry_sink.record_pool_wait_ms(
                    PoolRole::Primary,
                    PoolWaitOutcome::Acquired,
                    elapsed.as_secs_f64() * 1000.0,
                );
                ok
            }
            Err(err) => {
                span.set_status_error("command execution failed");
                return Err(self.unwrap_call_err(err, &cid));
            }
        };

        let replayed = receipt
            .get("replayed")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if !replayed && let Some(app_db) = AppDb::from_schema(&req.contract_id) {
            self.telemetry_sink.record_outbox_lag_seconds(
                app_db,
                OutboxState::Pending,
                elapsed.as_secs_f64(),
            );
        }

        Ok(CommandResponse {
            payload: receipt,
            causal_token,
            replayed,
            policy_epoch: auth.policy_epoch,
        })
    }

    async fn execute_query(
        &self,
        auth: &AuthContext,
        req: QueryRequest,
    ) -> Result<QueryResponse, SurfaceError> {
        let cid = Uuid::now_v7().to_string();
        let mut span = self.otlp_tracer.start_span(
            "gateway.query",
            auth.traceparent.as_deref(),
            &[
                ("pgaaf.contract", req.contract_id.clone()),
                ("pgaaf.operation", "query".to_string()),
            ],
        );
        let active_traceparent = span.traceparent().map(str::to_string);

        let Some(module) = self.registry.find_query(&req.contract_id).cloned() else {
            span.set_status_error("unknown query contract");
            return Err(SurfaceError::not_found(
                format!("Unknown query contract '{}'", req.contract_id),
                &cid,
            ));
        };

        let acquire_started = Instant::now();
        let (mut client, read_route) = match self
            .router
            .acquire_read_connection(req.causal_token)
            .await
        {
            Ok(pair) => pair,
            Err(_) => {
                self.telemetry_sink.record_pool_wait_ms(
                    PoolRole::Standby,
                    PoolWaitOutcome::Timeout,
                    acquire_started.elapsed().as_secs_f64() * 1000.0,
                );
                span.set_status_error("read connection acquisition failed");
                return Err(SurfaceError::from_problem(resolve_sqlstate(
                    &self.error_catalog,
                    "XX000",
                    &cid,
                )));
            }
        };
        let pool_role = if read_route.starts_with("standby") {
            PoolRole::Standby
        } else {
            PoolRole::Primary
        };
        self.telemetry_sink.record_pool_wait_ms(
            pool_role,
            PoolWaitOutcome::Acquired,
            acquire_started.elapsed().as_secs_f64() * 1000.0,
        );
        if req.causal_token.is_some() {
            let outcome = match read_route.as_str() {
                "standby_wait_for_lsn" => Some((WaitForLsnOutcome::Success, PoolRole::Standby)),
                "primary_timeout_fallback" => Some((WaitForLsnOutcome::Timeout, PoolRole::Standby)),
                "primary_failover_fallback" => {
                    Some((WaitForLsnOutcome::TliMismatch, PoolRole::Standby))
                }
                "primary_breaker_fallback" => {
                    Some((WaitForLsnOutcome::SlotExhausted, PoolRole::Standby))
                }
                "primary_only" => Some((WaitForLsnOutcome::Success, PoolRole::Primary)),
                _ => None,
            };
            if let Some((lsn_outcome, lsn_role)) = outcome {
                self.telemetry_sink.record_wait_for_lsn(lsn_outcome, lsn_role);
            }
        }
        span.set_attribute("pgaaf.read_route", read_route.clone());

        let auth_owned = auth.clone();
        let error_catalog = Arc::clone(&self.error_catalog);
        let payload = execute_with_type_cache_retry_on(
            &mut client,
            RetrySafety::ReadOnlyOrIdempotent,
            |client| {
                let cid = cid.clone();
                let module = module.clone();
                let auth_owned = auth_owned.clone();
                let req = req.clone();
                let error_catalog = Arc::clone(&error_catalog);
                let active_traceparent = active_traceparent.clone();
                Box::pin(async move {
                    let tx = client
                        .build_transaction()
                        .read_only(true)
                        .start()
                        .await
                        .map_err(TypeCacheCallError::Pg)?;
                    Self::set_pooled_ctx(&tx, &auth_owned, active_traceparent.as_deref(), &cid)
                        .await
                        .map_err(TypeCacheCallError::Pg)?;

                    Self::verify_contract_roles(&tx, &auth_owned, &req.contract_id, "query", &cid)
                        .await?;

                    let payload = module
                        .execute_query(&tx, &auth_owned, &req, &error_catalog, &cid)
                        .await?;

                    tx.commit().await.map_err(TypeCacheCallError::Pg)?;
                    Ok(payload)
                })
            },
        )
        .await
        .map_err(|e| {
            span.set_status_error("query execution failed");
            self.unwrap_call_err(e, &cid)
        })?;

        let observed = current_observed_token(&client).await.ok();

        Ok(QueryResponse {
            payload,
            causal_token: observed,
            policy_epoch: auth.policy_epoch,
            read_route,
        })
    }

    async fn subscribe_events(
        &self,
        auth: &AuthContext,
        contract_id: &str,
    ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
        let cid = Uuid::now_v7().to_string();
        if contract_id == "all" {
            let mut client = self.router.primary().await.map_err(|_| {
                SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid))
            })?;
            let tx = client
                .build_transaction()
                .read_only(true)
                .start()
                .await
                .map_err(|e| self.map_pg_err(&e, &cid))?;
            Self::set_pooled_ctx(&tx, auth, None, &cid)
                .await
                .map_err(|e| self.map_pg_err(&e, &cid))?;
            let rows = tx
                .query(
                    "SELECT contract_id, required_roles::text[] \
                     FROM runtime.contract_metadata \
                     WHERE primitive_kind = 'event'",
                    &[],
                )
                .await
                .map_err(|e| self.map_pg_err(&e, &cid))?;
            tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;

            let allowed_contracts: HashSet<String> = rows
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

            if allowed_contracts.is_empty() {
                return Err(SurfaceError::forbidden(
                    "Caller lacks read role for event stream",
                    &cid,
                ));
            }
            return Ok(self.spawn_scoped_event_receiver(auth, allowed_contracts));
        }

        let canonical_id = match contract_id {
            "pgaaf_work_item_assigned" => "desk.event_work_item_assigned",
            "pgaaf_work_item_created" => "desk.event_work_item_created",
            other => other,
        };

        if self.registry.find_event(canonical_id).is_none() {
            return Err(SurfaceError::not_found(
                format!("Unknown event contract '{contract_id}'"),
                &cid,
            ));
        }

        let mut client = self.router.primary().await.map_err(|_| {
            SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid))
        })?;
        let tx = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::set_pooled_ctx(&tx, auth, None, &cid)
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::verify_contract_roles(&tx, auth, canonical_id, "event", &cid)
            .await
            .map_err(|e| self.unwrap_call_err(e, &cid))?;
        tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;

        let allowed_contracts = HashSet::from([canonical_id.to_string()]);
        Ok(self.spawn_scoped_event_receiver(auth, allowed_contracts))
    }

    fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
        self.eviction_tx.subscribe()
    }

    fn protected_resource_metadata(&self, resource_url: &str) -> Value {
        json!({
            "resource": resource_url,
            "authorization_servers": [self.issuer_url],
            "bearer_methods_supported": ["header"],
            "scopes_supported": self.registry.all_scopes()
        })
    }

    async fn preview_forma_revision(
        &self,
        auth: &AuthContext,
        req: FormaPreviewRequest,
    ) -> Result<FormaPreviewResult, SurfaceError> {
        let cid = Uuid::now_v7().to_string();
        let mut client = self.router.primary().await.map_err(|_| {
            SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid))
        })?;
        let tx = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::set_pooled_ctx(&tx, auth, None, &cid)
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;

        Self::verify_contract_roles(&tx, auth, "atelier.list_projects", "query", &cid)
            .await
            .map_err(|e| self.unwrap_call_err(e, &cid))?;

        tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;
        drop(client);

        tokio::task::spawn_blocking(move || {
            preview_atelier_revision_forma(
                &req.manifest_toml,
                &req.models_toml,
                &req.expected_sha256,
            )
        })
        .await
        .map_err(|_| {
            SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid))
        })
    }
}
