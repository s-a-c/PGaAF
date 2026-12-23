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
    CausalReadRouter, EnvelopeAad, MasterKek, OtlpTracer, PolicyEpochCoordinator, QuotaDimension,
    QuotaLayer, RetrySafety, RouterError, TelemetrySink, TenantDek, TenantWriteRateLimiter,
    TypeCacheCallError, current_commit_token, current_observed_token,
    execute_with_type_cache_retry_on, format_application_name, unwrap_pii_fields_in_payload,
    wrap_pii_fields_in_payload,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

const DEFAULT_MAX_WRITES_PER_MINUTE: u32 = 600;
const RATE_LIMIT_CACHE_TTL: Duration = Duration::from_secs(2);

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
    write_rate_limiter: Arc<TenantWriteRateLimiter>,
    rate_limit_cache: Arc<Mutex<HashMap<TenantId, (u32, Instant)>>>,
    master_kek: Option<Arc<MasterKek>>,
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
        let telemetry_sink = Arc::new(TelemetrySink::with_allowed_app_dbs(
            registry.modules().iter().map(|m| m.schema_name()),
        ));
        Self::new_with_telemetry(
            router,
            coordinator,
            issuer_url,
            registry,
            telemetry_sink,
            OtlpTracer::noop(),
        )
        .await
    }

    pub fn telemetry_sink(&self) -> &Arc<TelemetrySink> {
        &self.telemetry_sink
    }

    pub async fn load_error_catalog(
        client: &tokio_postgres::Client,
    ) -> Result<Vec<ErrorCatalogEntry>, String> {
        let rows = client
            .query(
                "SELECT sqlstate, error_code, http_status, cli_exit_code, mcp_is_error, \
                        retryable, problem_type_uri, title \
                 FROM runtime.error_catalog",
                &[],
            )
            .await
            .map_err(|e| format!("failed to load runtime.error_catalog: {e}"))?;

        Ok(rows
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
            .collect())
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
        let catalog = Self::load_error_catalog(&client).await?;
        Ok(Self::new_with_telemetry_and_catalog(
            router,
            coordinator,
            issuer_url,
            registry,
            telemetry_sink,
            otlp_tracer,
            catalog,
        ))
    }

    pub fn new_with_telemetry_and_catalog(
        router: CausalReadRouter,
        coordinator: PolicyEpochCoordinator,
        issuer_url: impl Into<String>,
        registry: Arc<DomainRegistry>,
        telemetry_sink: Arc<TelemetrySink>,
        otlp_tracer: OtlpTracer,
        catalog: Vec<ErrorCatalogEntry>,
    ) -> Self {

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
        let rate_limit_cache: Arc<Mutex<HashMap<TenantId, (u32, Instant)>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let rate_limit_cache_bg = Arc::clone(&rate_limit_cache);
        tokio::spawn(async move {
            loop {
                match raw_evict_rx.recv().await {
                    Ok((pid, epoch)) => {
                        // Clear cached write-rate limits on policy epoch eviction so freshly
                        // offboarded tenants fail immediately with P0016 (410) instead of 429.
                        if let Ok(mut guard) = rate_limit_cache_bg.lock() {
                            guard.clear();
                        }
                        let _ = eviction_tx_bg.send((PrincipalId(pid), epoch));
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        Self {
            router,
            registry,
            error_catalog: Arc::new(catalog),
            issuer_url: issuer_url.into(),
            event_tx,
            eviction_tx,
            telemetry_sink,
            otlp_tracer,
            write_rate_limiter: Arc::new(TenantWriteRateLimiter::new()),
            rate_limit_cache,
            master_kek: None,
        }
    }

    pub fn with_master_kek(mut self, kek: Option<Arc<MasterKek>>) -> Self {
        self.master_kek = kek;
        self
    }

    fn map_pg_err(&self, err: &tokio_postgres::Error, correlation_id: &str) -> SurfaceError {
        let sqlstate = err.code().map(|c| c.code()).unwrap_or("XX000");
        let mut problem = resolve_sqlstate(&self.error_catalog, sqlstate, correlation_id);
        if sqlstate == "P0013" {
            let mut parsed_dim = None;
            if let Some(detail_raw) = err.as_db_error().and_then(|d| d.detail())
                && let Ok(parsed) = serde_json::from_str::<Value>(detail_raw)
            {
                if let Some(label) = parsed.get("quota_dimension").and_then(Value::as_str) {
                    problem.quota_dimension = Some(label.to_string());
                    parsed_dim = QuotaDimension::from_label(label);
                }
                if let Some(limit) = parsed.get("limit").and_then(Value::as_u64) {
                    problem.limit = Some(limit);
                }
                if let Some(current) = parsed.get("current").and_then(Value::as_u64) {
                    problem.current = Some(current);
                }
            }
            problem.retry_after_secs = Some(1);
            if let Some(dim) = parsed_dim {
                self.telemetry_sink
                    .record_quota_rejection(dim, QuotaLayer::Pg19);
            }
        }
        SurfaceError::from_problem(problem)
    }

    #[allow(clippy::result_large_err)]
    async fn resolve_tenant_write_rate_limit(
        &self,
        auth: &AuthContext,
        cid: &str,
    ) -> Result<u32, SurfaceError> {
        let now = Instant::now();
        {
            let guard = self
                .rate_limit_cache
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if let Some(&(limit, fetched_at)) = guard.get(&auth.tenant_id)
                && now.saturating_duration_since(fetched_at) < RATE_LIMIT_CACHE_TTL
            {
                return Ok(limit);
            }
        }

        let mut client = self
            .router
            .primary_checked()
            .await
            .map_err(|e| self.map_router_err(e, cid))?;
        let tx = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(|e| self.map_pg_err(&e, cid))?;
        Self::set_pooled_ctx(&tx, auth, None, cid)
            .await
            .map_err(|e| self.map_pg_err(&e, cid))?;

        let row = tx
            .query_opt(
                "SELECT max_writes_per_minute, lifecycle_state \
                 FROM runtime.tenant_entitlements \
                 WHERE tenant_id = runtime.current_tenant_id()",
                &[],
            )
            .await
            .map_err(|e| self.map_pg_err(&e, cid))?;
        tx.commit().await.map_err(|e| self.map_pg_err(&e, cid))?;

        let limit = match row {
            Some(r) => {
                let state: String = r.get(1);
                if state == "offboarded" {
                    return Err(SurfaceError::from_problem(resolve_sqlstate(
                        &self.error_catalog,
                        "P0016",
                        cid,
                    )));
                }
                let raw: i32 = r.get(0);
                u32::try_from(raw.max(1)).unwrap_or(DEFAULT_MAX_WRITES_PER_MINUTE)
            }
            None => DEFAULT_MAX_WRITES_PER_MINUTE,
        };

        let mut guard = self
            .rate_limit_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let inserted_at = Instant::now();
        if guard.len() > 4096 {
            guard.retain(|_, (_, ts)| {
                inserted_at.saturating_duration_since(*ts) < RATE_LIMIT_CACHE_TTL
            });
        }
        guard.insert(auth.tenant_id, (limit, inserted_at));
        Ok(limit)
    }

    #[allow(clippy::result_large_err)]
    async fn check_tenant_not_offboarded(
        tx: &tokio_postgres::Transaction<'_>,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<(), TypeCacheCallError<SurfaceError>> {
        let ent = tx
            .query_opt(
                "SELECT lifecycle_state \
                 FROM runtime.tenant_entitlements \
                 WHERE tenant_id = runtime.current_tenant_id()",
                &[],
            )
            .await
            .map_err(TypeCacheCallError::Pg)?;
        if ent.is_some_and(|r| r.get::<_, String>(0) == "offboarded") {
            return Err(TypeCacheCallError::Other(SurfaceError::from_problem(
                resolve_sqlstate(error_catalog, "P0016", cid),
            )));
        }
        let inst = tx
            .query_opt(
                "SELECT status::text \
                 FROM runtime.app_instances \
                 WHERE tenant_id = runtime.current_tenant_id() \
                   AND app_instance_id = runtime.current_app_instance_id()",
                &[],
            )
            .await
            .map_err(TypeCacheCallError::Pg)?;
        if inst.is_some_and(|r| r.get::<_, String>(0) == "offboarded") {
            return Err(TypeCacheCallError::Other(SurfaceError::from_problem(
                resolve_sqlstate(error_catalog, "P0016", cid),
            )));
        }
        Ok(())
    }

    #[allow(clippy::result_large_err)]
    async fn load_or_create_tenant_dek(
        tx: &tokio_postgres::Transaction<'_>,
        kek: &MasterKek,
        auth: &AuthContext,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<TenantDek, TypeCacheCallError<SurfaceError>> {
        let candidate = TenantDek::generate();
        let wrapped = candidate
            .wrap(kek, auth.tenant_id)
            .map_err(|_| {
                TypeCacheCallError::Other(SurfaceError::from_problem(resolve_sqlstate(
                    error_catalog,
                    "XX000",
                    cid,
                )))
            })?;
        let digest = candidate.digest_sha256_hex();
        let row = tx
            .query_one(
                "SELECT kid, wrapped_dek \
                 FROM runtime.ensure_tenant_key($1, $2, $3, $4)",
                &[&candidate.kid(), &kek.version(), &wrapped, &digest],
            )
            .await
            .map_err(TypeCacheCallError::Pg)?;
        let kid: Uuid = row.get(0);
        let stored_wrapped: Vec<u8> = row.get(1);
        TenantDek::unwrap(&stored_wrapped, kek, auth.tenant_id, kid).map_err(|_| {
            TypeCacheCallError::Other(SurfaceError::from_problem(resolve_sqlstate(
                error_catalog,
                "XX000",
                cid,
            )))
        })
    }

    #[allow(clippy::result_large_err)]
    async fn maybe_set_encrypted_fact_payload(
        tx: &tokio_postgres::Transaction<'_>,
        kek: Option<&MasterKek>,
        auth: &AuthContext,
        req: &CommandRequest,
        error_catalog: &[ErrorCatalogEntry],
        cid: &str,
    ) -> Result<(), TypeCacheCallError<SurfaceError>> {
        let Some(kek) = kek else {
            return Ok(());
        };
        let (fact_table, raw_fact, pii_keys): (&str, Value, &[&str]) = match req.contract_id.as_str()
        {
            "desk.create_work_item" => {
                let title = req
                    .payload
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim();
                let priority = req
                    .payload
                    .get("priority")
                    .and_then(Value::as_i64)
                    .unwrap_or(2);
                (
                    "desk.work_item_fact",
                    json!({
                        "title": title,
                        "priority": priority,
                        "actor": auth.principal_id.0,
                    }),
                    &["title"],
                )
            }
            "desk.assign_work_item" => {
                let assignee = req
                    .payload
                    .get("assignee")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim();
                (
                    "desk.work_item_fact",
                    json!({
                        "assignee": assignee,
                        "actor": auth.principal_id.0,
                    }),
                    &["assignee"],
                )
            }
            "atelier.create_project" => {
                let slug = req
                    .payload
                    .get("slug")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let title = req
                    .payload
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let target_schema = req
                    .payload
                    .get("target_schema")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                (
                    "atelier.model_project_fact",
                    json!({
                        "actor": auth.principal_id.0,
                        "slug": slug,
                        "title": title,
                        "target_schema": target_schema,
                    }),
                    &["slug", "title"],
                )
            }
            "b3zl.create_bead" => {
                let label = req
                    .payload
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let owner = req
                    .payload
                    .get("owner")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                (
                    "b3zl.bead_fact",
                    json!({
                        "actor": auth.principal_id.0,
                        "label": label,
                        "owner": owner,
                    }),
                    &["label", "owner"],
                )
            }
            "b3zl.transition_bead" => {
                let state = req
                    .payload
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let owner = req
                    .payload
                    .get("owner")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                (
                    "b3zl.bead_fact",
                    json!({
                        "actor": auth.principal_id.0,
                        "state": state,
                        "owner": owner,
                    }),
                    &["owner"],
                )
            }
            _ => return Ok(()),
        };

        let dek = Self::load_or_create_tenant_dek(tx, kek, auth, error_catalog, cid).await?;
        let aad = EnvelopeAad {
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            fact_table,
            kid: dek.kid(),
        };
        let encrypted =
            wrap_pii_fields_in_payload(&dek, &aad, &raw_fact, pii_keys).map_err(|_| {
                TypeCacheCallError::Other(SurfaceError::from_problem(resolve_sqlstate(
                    error_catalog,
                    "XX000",
                    cid,
                )))
            })?;
        let encoded = serde_json::to_string(&encrypted).map_err(|_| {
            TypeCacheCallError::Other(SurfaceError::from_problem(resolve_sqlstate(
                error_catalog,
                "XX000",
                cid,
            )))
        })?;
        tx.execute(
            "SELECT pg_catalog.set_config('app.fact_payload_override', $1, true)",
            &[&encoded],
        )
        .await
        .map_err(TypeCacheCallError::Pg)?;
        Ok(())
    }

    /// Audit-read helper decoding an `A3` Fact Ledger payload using `runtime.tenant_keys`:
    /// active DEKs decrypt back to plaintext; shredded DEKs emit `RedactedPii` tombstones (`ADR-067`).
    pub async fn decode_fact_payload_for_tenant(
        client: &tokio_postgres::Client,
        kek: &MasterKek,
        tenant_id: TenantId,
        app_instance_id: AppInstanceId,
        fact_table: &str,
        raw_payload: &Value,
    ) -> Result<Value, String> {
        let embedded_kid = raw_payload
            .as_object()
            .and_then(|obj| {
                obj.values().find_map(|v| {
                    v.as_object()
                        .filter(|e| e.get("_enc").and_then(Value::as_str) == Some("v1"))
                        .and_then(|e| e.get("kid").and_then(Value::as_str))
                        .and_then(|s| Uuid::parse_str(s).ok())
                })
            });

        let key_row = match embedded_kid {
            Some(kid) => client
                .query_opt(
                    "SELECT kid, wrapped_dek, key_state \
                     FROM runtime.tenant_keys \
                     WHERE tenant_id = $1 AND kid = $2",
                    &[&tenant_id.0, &kid],
                )
                .await
                .map_err(|e| format!("query runtime.tenant_keys by kid failed: {e}"))?,
            None => client
                .query_opt(
                    "SELECT kid, wrapped_dek, key_state \
                     FROM runtime.tenant_keys \
                     WHERE tenant_id = $1 \
                     ORDER BY (key_state = 'active') DESC, updated_at DESC \
                     LIMIT 1",
                    &[&tenant_id.0],
                )
                .await
                .map_err(|e| format!("query runtime.tenant_keys failed: {e}"))?,
        };

        let active_dek = match key_row {
            Some(row) => {
                let kid: Uuid = row.get(0);
                let wrapped: Vec<u8> = row.get(1);
                let state: String = row.get(2);
                if matches!(state.as_str(), "active" | "rotating") && !wrapped.is_empty() {
                    Some(
                        TenantDek::unwrap(&wrapped, kek, tenant_id, kid)
                            .map_err(|e| format!("unwrap tenant DEK failed: {e}"))?,
                    )
                } else {
                    None
                }
            }
            None => None,
        };

        let aad = EnvelopeAad {
            tenant_id,
            app_instance_id,
            fact_table,
            kid: active_dek
                .as_ref()
                .map(TenantDek::kid)
                .or(embedded_kid)
                .unwrap_or_else(Uuid::nil),
        };
        unwrap_pii_fields_in_payload(active_dek.as_ref(), &aad, raw_payload)
            .map_err(|e| format!("decode fact payload failed: {e}"))
    }

    fn map_router_err(&self, err: RouterError, correlation_id: &str) -> SurfaceError {
        match err {
            RouterError::PoolSaturated { detail } => {
                SurfaceError::service_unavailable(detail, correlation_id)
            }
            RouterError::StandbyTimelineFenced { .. } => {
                SurfaceError::service_unavailable(err.detail(), correlation_id)
            }
            RouterError::Backend(_) => {
                SurfaceError::from_problem(resolve_sqlstate(&self.error_catalog, "XX000", correlation_id))
            }
        }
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
        let error_catalog = Arc::clone(&self.error_catalog);
        let raw = self
            .router
            .execute_on_primary_with_retry(
                RetrySafety::ReadOnlyOrIdempotent,
                |err| self.map_router_err(err, &cid),
                |client| {
                    let cid = cid.clone();
                    let auth_owned = auth_owned.clone();
                    let surface_owned = surface_owned.clone();
                    let tier_owned = tier_owned.clone();
                    let error_catalog = Arc::clone(&error_catalog);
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
                        Self::check_tenant_not_offboarded(&tx, &error_catalog, &cid).await?;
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

        // Gateway-layer per-tenant write-rate token bucket (ADR-066)
        let max_writes_per_min = self.resolve_tenant_write_rate_limit(auth, &cid).await?;
        if let Err(exceeded) = self
            .write_rate_limiter
            .check_and_consume(auth.tenant_id, max_writes_per_min)
        {
            span.set_status_error("tenant write_rate quota exceeded");
            self.telemetry_sink
                .record_quota_rejection(QuotaDimension::WriteRate, QuotaLayer::Gateway);
            let mut problem = resolve_sqlstate(&self.error_catalog, "P0013", &cid);
            problem.detail = format!(
                "Tenant write_rate quota exceeded ({} / {} writes per minute).",
                exceeded.current, exceeded.limit
            );
            problem.quota_dimension = Some(exceeded.dimension.as_str().to_string());
            problem.limit = Some(exceeded.limit);
            problem.current = Some(exceeded.current);
            problem.retry_after_secs = Some(exceeded.retry_after_secs);
            return Err(SurfaceError::from_problem(problem));
        }

        let decision_ctx = Self::build_decision_ctx(auth, &req.idempotency_key, &req.payload);
        let auth_owned = auth.clone();
        let error_catalog = Arc::clone(&self.error_catalog);
        let master_kek = self.master_kek.clone();

        let result = self
            .router
            .execute_on_primary_with_retry(
                RetrySafety::ReadOnlyOrIdempotent,
                |err| self.map_router_err(err, &cid),
                |client| {
                    let cid = cid.clone();
                    let module = module.clone();
                    let auth_owned = auth_owned.clone();
                    let req = req.clone();
                    let decision_ctx = decision_ctx.clone();
                    let error_catalog = Arc::clone(&error_catalog);
                    let active_traceparent = active_traceparent.clone();
                    let master_kek = master_kek.clone();
                    Box::pin(async move {
                        let tx = client
                            .transaction()
                            .await
                            .map_err(TypeCacheCallError::Pg)?;
                        Self::set_pooled_ctx(&tx, &auth_owned, active_traceparent.as_deref(), &cid)
                            .await
                            .map_err(TypeCacheCallError::Pg)?;

                        Self::check_tenant_not_offboarded(&tx, &error_catalog, &cid).await?;

                        Self::verify_contract_roles(&tx, &auth_owned, &req.contract_id, "command", &cid)
                            .await?;

                        Self::maybe_set_encrypted_fact_payload(
                            &tx,
                            master_kek.as_deref(),
                            &auth_owned,
                            &req,
                            &error_catalog,
                            &cid,
                        )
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

        let (receipt, causal_token) = match result {
            Ok(ok) => ok,
            Err(err) => {
                span.set_status_error("command execution failed");
                return Err(self.unwrap_call_err(err, &cid));
            }
        };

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

        let (mut client, read_route) = match self
            .router
            .acquire_read_connection_checked(req.causal_token)
            .await
        {
            Ok(pair) => pair,
            Err(err) => {
                span.set_status_error("read connection acquisition failed");
                return Err(self.map_router_err(err, &cid));
            }
        };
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

                    Self::check_tenant_not_offboarded(&tx, &error_catalog, &cid).await?;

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
