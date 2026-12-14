use async_trait::async_trait;
use pgaaf_core_axioms::{
    DecisionContext, IdempotencyKey, PrincipalId, PureDecide, TenantId, AppInstanceId, Uuid,
};
use pgaaf_decision_ledgerdesk::generated::{
    AssignWorkItemCommand, CreateWorkItemCommand, ReserveSlotCommand, WorkItemSlice,
};
use pgaaf_decision_ledgerdesk::{
    AssignWorkItem, CreateWorkItem, CreateWorkItemSlice, LedgerDeskError, ReserveSlot,
    ReserveSlotSlice,
};
use pgaaf_foundation::{
    AuthContext, CommandRequest, CommandResponse, DiscoveryEnvelope, ErrorCatalogEntry,
    EventNotification, QueryRequest, QueryResponse, SurfaceBackend, SurfaceError,
    resolve_sqlstate,
};
use pgaaf_strata::tokio_postgres;
use pgaaf_strata::{
    CausalReadRouter, PolicyEpochCoordinator, current_commit_token, current_observed_token,
    format_application_name,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

/// Live PostgreSQL 19 `SurfaceBackend` implementation backed by `crates/strata`.
pub struct PgGatewayBackend {
    router: CausalReadRouter,
    error_catalog: Arc<Vec<ErrorCatalogEntry>>,
    issuer_url: String,
    event_tx: broadcast::Sender<EventNotification>,
    eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
}

impl PgGatewayBackend {
    pub async fn new(
        router: CausalReadRouter,
        coordinator: PolicyEpochCoordinator,
        issuer_url: impl Into<String>,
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
            error_catalog: Arc::new(catalog),
            issuer_url: issuer_url.into(),
            event_tx,
            eviction_tx,
        })
    }

    fn map_pg_err(&self, err: &tokio_postgres::Error, correlation_id: &str) -> SurfaceError {
        let sqlstate = err.code().map(|c| c.code()).unwrap_or("XX000");
        SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, sqlstate, correlation_id))
    }

    fn map_decide_err(&self, err: LedgerDeskError, correlation_id: &str) -> SurfaceError {
        let sqlstate = match err {
            LedgerDeskError::PreconditionMismatch { .. } => "P0009",
            _ => "P0001",
        };
        SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, sqlstate, correlation_id))
    }

    async fn set_pooled_ctx(
        tx: &tokio_postgres::Transaction<'_>,
        auth: &AuthContext,
        correlation_id: &str,
    ) -> Result<(), tokio_postgres::Error> {
        let roles_csv = auth.roles.join(",");
        let app_name = format_application_name(auth.traceparent.as_deref().unwrap_or(correlation_id));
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

    fn build_decision_ctx(auth: &AuthContext, idem: &IdempotencyKey, payload: &Value) -> DecisionContext {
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
        let mut client = self
            .router
            .primary()
            .await
            .map_err(|_| SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid)))?;
        let tx = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::set_pooled_ctx(&tx, auth, &cid)
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;

        let raw: Value = tx
            .query_one(
                "SELECT runtime.discover_surface($1, $2, $3)",
                &[&surface, &major_version, &tier],
            )
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?
            .get(0);
        tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;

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
        if !auth.roles.iter().any(|r| r == "desk_operator") {
            return Err(SurfaceError::forbidden(
                "Caller lacks desk_operator role for mutating command",
                &cid,
            ));
        }

        let decision_ctx = Self::build_decision_ctx(auth, &req.idempotency_key, &req.payload);

        let mut client = self
            .router
            .primary()
            .await
            .map_err(|_| SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid)))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::set_pooled_ctx(&tx, auth, &cid)
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;

        let receipt: Value = match req.contract_id.as_str() {
            "desk.create_work_item" => {
                let cmd: CreateWorkItemCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), &cid))?;
                let slice = CreateWorkItemSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                CreateWorkItem::decide(&slice, cmd.clone(), &decision_ctx)
                    .map_err(|e| self.map_decide_err(e, &cid))?;
                tx.query_one(
                    "SELECT desk.create_work_item($1, $2, $3)",
                    &[&req.idempotency_key.0, &cmd.title, &cmd.priority],
                )
                .await
                .map_err(|e| self.map_pg_err(&e, &cid))?
                .get(0)
            }
            "desk.assign_work_item" => {
                let cmd: AssignWorkItemCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), &cid))?;
                let slice = WorkItemSlice {
                    tenant_id: auth.tenant_id,
                    app_instance_id: auth.app_instance_id,
                    internal_id: 0,
                    public_id: cmd.work_item_id,
                    title: String::new(),
                    status: "open".into(),
                    assignee: String::new(),
                    priority: 0,
                    ledger_seq: cmd.expected_ledger_seq,
                    created_by: auth.principal_id,
                };
                AssignWorkItem::decide(&slice, cmd.clone(), &decision_ctx)
                    .map_err(|e| self.map_decide_err(e, &cid))?;
                tx.query_one(
                    "SELECT desk.assign_work_item($1, $2, $3, $4)",
                    &[
                        &req.idempotency_key.0,
                        &cmd.work_item_id,
                        &cmd.assignee,
                        &cmd.expected_ledger_seq,
                    ],
                )
                .await
                .map_err(|e| self.map_pg_err(&e, &cid))?
                .get(0)
            }
            "desk.reserve_slot" => {
                let cmd: ReserveSlotCommand = serde_json::from_value(req.payload.clone())
                    .map_err(|e| SurfaceError::bad_request(format!("Invalid payload: {e}"), &cid))?;
                let slice = ReserveSlotSlice {
                    proposed_public_id: Uuid::now_v7(),
                    proofs: vec![],
                };
                ReserveSlot::decide(&slice, cmd.clone(), &decision_ctx)
                    .map_err(|e| self.map_decide_err(e, &cid))?;
                tx.query_one(
                    "SELECT desk.reserve_slot($1, $2, $3::text::tstzrange, $4)",
                    &[
                        &req.idempotency_key.0,
                        &cmd.resource_id,
                        &cmd.valid_during,
                        &cmd.holder,
                    ],
                )
                .await
                .map_err(|e| self.map_pg_err(&e, &cid))?
                .get(0)
            }
            other => {
                return Err(SurfaceError::not_found(
                    format!("Unknown command contract '{other}'"),
                    &cid,
                ));
            }
        };

        tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;

        let causal_token = current_commit_token(&client).await.map_err(|_| {
            SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid))
        })?;
        let replayed = receipt
            .get("replayed")
            .and_then(Value::as_bool)
            .unwrap_or(false);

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
        if !auth
            .roles
            .iter()
            .any(|r| r == "desk_viewer" || r == "desk_operator")
        {
            return Err(SurfaceError::forbidden(
                "Caller lacks read role for query contract",
                &cid,
            ));
        }

        let (mut client, read_route) = self
            .router
            .acquire_read_connection(req.causal_token)
            .await
            .map_err(|_| {
                SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", &cid))
            })?;

        let tx = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;
        Self::set_pooled_ctx(&tx, auth, &cid)
            .await
            .map_err(|e| self.map_pg_err(&e, &cid))?;

        let payload = match req.contract_id.as_str() {
            "desk.list_work_items" => {
                let rows = tx
                    .query(
                        "SELECT work_item_id, title, status, assignee, priority, ledger_seq \
                         FROM desk.list_work_items()",
                        &[],
                    )
                    .await
                    .map_err(|e| self.map_pg_err(&e, &cid))?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        json!({
                            "work_item_id": r.get::<_, Uuid>(0),
                            "title": r.get::<_, String>(1),
                            "status": r.get::<_, String>(2),
                            "assignee": r.get::<_, String>(3),
                            "priority": r.get::<_, i16>(4),
                            "ledger_seq": r.get::<_, i64>(5),
                        })
                    })
                    .collect();
                Value::Array(items)
            }
            "desk.get_work_item" => {
                let id_str = req
                    .resource_key
                    .as_deref()
                    .or_else(|| req.params.get("work_item_id").and_then(Value::as_str))
                    .or_else(|| req.params.get("public_id").and_then(Value::as_str))
                    .ok_or_else(|| {
                        SurfaceError::bad_request("Missing work_item_id parameter", &cid)
                    })?;
                let id = Uuid::parse_str(id_str)
                    .map_err(|_| SurfaceError::bad_request("Invalid work_item_id UUID", &cid))?;
                let row = tx
                    .query_opt(
                        "SELECT work_item_id, title, status, assignee, priority, ledger_seq \
                         FROM desk.get_work_item($1)",
                        &[&id],
                    )
                    .await
                    .map_err(|e| self.map_pg_err(&e, &cid))?;
                let Some(r) = row else {
                    return Err(SurfaceError::not_found(
                        format!("Work item {id} not found"),
                        &cid,
                    ));
                };
                json!({
                    "work_item_id": r.get::<_, Uuid>(0),
                    "title": r.get::<_, String>(1),
                    "status": r.get::<_, String>(2),
                    "assignee": r.get::<_, String>(3),
                    "priority": r.get::<_, i16>(4),
                    "ledger_seq": r.get::<_, i64>(5),
                })
            }
            other => {
                return Err(SurfaceError::not_found(
                    format!("Unknown query contract '{other}'"),
                    &cid,
                ));
            }
        };

        tx.commit().await.map_err(|e| self.map_pg_err(&e, &cid))?;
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
        if !auth
            .roles
            .iter()
            .any(|r| r == "desk_viewer" || r == "desk_operator")
        {
            return Err(SurfaceError::forbidden(
                "Caller lacks read role for event stream",
                &cid,
            ));
        }
        match contract_id {
            "desk.event_work_item_assigned"
            | "desk.event_work_item_created"
            | "pgaaf_work_item_assigned"
            | "pgaaf_work_item_created"
            | "all" => Ok(self.event_tx.subscribe()),
            other => Err(SurfaceError::not_found(
                format!("Unknown event contract '{other}'"),
                &cid,
            )),
        }
    }

    fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
        self.eviction_tx.subscribe()
    }

    fn protected_resource_metadata(&self, resource_url: &str) -> Value {
        json!({
            "resource": resource_url,
            "authorization_servers": [self.issuer_url],
            "bearer_methods_supported": ["header"],
            "scopes_supported": ["desk_viewer", "desk_operator"]
        })
    }
}
