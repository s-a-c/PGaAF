use super::*;
use async_trait::async_trait;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use futures_util::StreamExt;
use pgaaf_foundation::{AppInstanceId, CausalToken, PgLsn, PrincipalId, TenantId};
use pgaaf_foundation::{
    AuthContext, BearerTokenVerifier, CommandRequest, CommandResponse, DiscoveredOperation,
    DiscoveryEnvelope, EventNotification, FormaPreviewRequest, FormaPreviewResult,
    QueryRequest, QueryResponse, SurfaceBackend, SurfaceError,
};
use serde_json::json;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;
use tower::ServiceExt;
use uuid::Uuid;

const VALID_TOKEN: &str = "eyJhbGciOiJFZERTQSJ9.valid-test-jwt.sig";

struct FakeVerifier {
    auth: AuthContext,
}

impl BearerTokenVerifier for FakeVerifier {
    fn verify_bearer_token<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AuthContext, SurfaceError>> + Send + 'a>> {
        let ok = token == VALID_TOKEN;
        let auth = self.auth.clone();
        Box::pin(async move {
            if ok {
                Ok(auth)
            } else {
                Err(SurfaceError::unauthorized("Invalid test token", "test-auth"))
            }
        })
    }
}

struct FakeBackend {
    items: Mutex<Vec<serde_json::Value>>,
    commands: Mutex<Vec<CommandRequest>>,
    event_tx: broadcast::Sender<EventNotification>,
    eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
}

impl FakeBackend {
    fn new() -> Self {
        let (event_tx, _) = broadcast::channel(32);
        let (eviction_tx, _) = broadcast::channel(16);
        let item_id = Uuid::now_v7().to_string();
        Self {
            items: Mutex::new(vec![json!({
                "work_item_id": item_id,
                "title": "Verify standby failover",
                "status": "open",
                "assignee": "unassigned",
                "priority": 2,
                "ledger_seq": 1
            })]),
            commands: Mutex::new(Vec::new()),
            event_tx,
            eviction_tx,
        }
    }
}

#[async_trait]
impl SurfaceBackend for FakeBackend {
    async fn discover(
        &self,
        auth: &AuthContext,
        surface: &str,
        _major_version: i32,
        _tier: &str,
    ) -> Result<DiscoveryEnvelope, SurfaceError> {
        Ok(DiscoveryEnvelope {
            schema_version: "3.1".to_string(),
            surface: surface.to_string(),
            policy_epoch: auth.policy_epoch,
            operations: vec![DiscoveredOperation {
                contract_id: "desk.create_work_item".to_string(),
                schema: "desk".to_string(),
                proc: "create_work_item".to_string(),
                primitive: "command".to_string(),
                summary: "Create a work item".to_string(),
                args: "(title text, priority smallint)".to_string(),
                arg_specs: vec![],
                returns: "jsonb".to_string(),
                idempotent: true,
                read_only: false,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: false,
                mcp_tier: "core".to_string(),
            }],
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
            error_catalog: vec![],
        })
    }

    async fn execute_command(
        &self,
        auth: &AuthContext,
        req: CommandRequest,
    ) -> Result<CommandResponse, SurfaceError> {
        self.commands.lock().unwrap().push(req.clone());
        if req.contract_id == "desk.create_work_item" {
            let title = req.payload["title"].as_str().unwrap_or("Untitled");
            let priority = req.payload["priority"].as_i64().unwrap_or(2);
            self.items.lock().unwrap().push(json!({
                "work_item_id": Uuid::now_v7().to_string(),
                "title": title,
                "status": "open",
                "assignee": "unassigned",
                "priority": priority,
                "ledger_seq": 1
            }));
        }
        Ok(CommandResponse {
            payload: json!({ "status": "ok" }),
            causal_token: CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3748").unwrap(),
            },
            replayed: false,
            policy_epoch: auth.policy_epoch,
        })
    }

    async fn execute_query(
        &self,
        auth: &AuthContext,
        _req: QueryRequest,
    ) -> Result<QueryResponse, SurfaceError> {
        let items = self.items.lock().unwrap().clone();
        Ok(QueryResponse {
            payload: serde_json::Value::Array(items),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3748").unwrap(),
            }),
            policy_epoch: auth.policy_epoch,
            read_route: "primary".to_string(),
        })
    }

    async fn subscribe_events(
        &self,
        _auth: &AuthContext,
        _contract_id: &str,
    ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
        Ok(self.event_tx.subscribe())
    }

    fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
        self.eviction_tx.subscribe()
    }
}

fn test_auth() -> AuthContext {
    AuthContext {
        tenant_id: TenantId(Uuid::now_v7()),
        app_instance_id: AppInstanceId(Uuid::now_v7()),
        principal_id: PrincipalId(Uuid::now_v7()),
        roles: vec!["desk_operator".to_string()],
        policy_epoch: 1,
        traceparent: None,
    }
}

fn build_test_app() -> (Router, Arc<FakeBackend>, AuthContext) {
    let auth = test_auth();
    let backend = Arc::new(FakeBackend::new());
    let verifier = Arc::new(FakeVerifier { auth: auth.clone() });
    let router = build_web_router(WebSurfaceState {
        backend: backend.clone(),
        verifier,
    });
    (router, backend, auth)
}

struct MultiSchemaBackend {
    catalog_items: Mutex<Vec<serde_json::Value>>,
    commands: Mutex<Vec<CommandRequest>>,
    event_tx: broadcast::Sender<EventNotification>,
    eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
    query_errors: Mutex<std::collections::VecDeque<Option<SurfaceError>>>,
    recorded_query_tokens: Mutex<Vec<Option<CausalToken>>>,
}

impl MultiSchemaBackend {
    fn new() -> Self {
        let (event_tx, _) = broadcast::channel(16);
        let (eviction_tx, _) = broadcast::channel(16);
        Self {
            catalog_items: Mutex::new(vec![json!({
                "item_id": "01950000-0000-7000-8000-000000000010",
                "sku": "12345",
                "stock": 42,
                "active": true
            })]),
            commands: Mutex::new(Vec::new()),
            event_tx,
            eviction_tx,
            query_errors: Mutex::new(std::collections::VecDeque::new()),
            recorded_query_tokens: Mutex::new(Vec::new()),
        }
    }

    fn push_query_error(&self, err: Option<SurfaceError>) {
        self.query_errors.lock().unwrap().push_back(err);
    }
}

#[async_trait]
impl SurfaceBackend for MultiSchemaBackend {
    async fn discover(
        &self,
        auth: &AuthContext,
        surface: &str,
        _major_version: i32,
        _tier: &str,
    ) -> Result<DiscoveryEnvelope, SurfaceError> {
        Ok(DiscoveryEnvelope {
            schema_version: "3.2".to_string(),
            surface: surface.to_string(),
            policy_epoch: auth.policy_epoch,
            operations: vec![
                DiscoveredOperation {
                    contract_id: "desk.list_work_items".to_string(),
                    schema: "desk".to_string(),
                    proc: "list_work_items".to_string(),
                    primitive: "query".to_string(),
                    summary: "List work items".to_string(),
                    args: "()".to_string(),
                    arg_specs: vec![],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: true,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
                DiscoveredOperation {
                    contract_id: "catalog.get_by_filter".to_string(),
                    schema: "catalog".to_string(),
                    proc: "get_by_filter".to_string(),
                    primitive: "query".to_string(),
                    summary: "Filter catalog items by tag".to_string(),
                    args: "(tag text)".to_string(),
                    arg_specs: vec![],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: true,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
                DiscoveredOperation {
                    contract_id: "catalog.get_item".to_string(),
                    schema: "catalog".to_string(),
                    proc: "get_item".to_string(),
                    primitive: "query".to_string(),
                    summary: "Get single catalog item".to_string(),
                    args: "(p_item_id uuid)".to_string(),
                    arg_specs: vec![],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: true,
                    is_resource: true,
                    resource_key_columns: vec!["item_id".to_string()],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
                DiscoveredOperation {
                    contract_id: "catalog.list_items".to_string(),
                    schema: "catalog".to_string(),
                    proc: "list_items".to_string(),
                    primitive: "query".to_string(),
                    summary: "List catalog items".to_string(),
                    args: "()".to_string(),
                    arg_specs: vec![],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: true,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
                DiscoveredOperation {
                    contract_id: "catalog.create_item".to_string(),
                    schema: "catalog".to_string(),
                    proc: "create_item".to_string(),
                    primitive: "command".to_string(),
                    summary: "Create catalog item".to_string(),
                    args: "(p_sku text, p_stock integer, p_active boolean, p_owner_id uuid)"
                        .to_string(),
                    arg_specs: vec![
                        pgaaf_foundation::OperationArgSpec {
                            name: "sku".into(),
                            type_ref: "text".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "stock".into(),
                            type_ref: "integer".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "active".into(),
                            type_ref: "boolean".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "owner_id".into(),
                            type_ref: "uuid".into(),
                            required: true,
                        },
                    ],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
            ],
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
            error_catalog: vec![],
        })
    }

    async fn execute_command(
        &self,
        auth: &AuthContext,
        req: CommandRequest,
    ) -> Result<CommandResponse, SurfaceError> {
        self.commands.lock().unwrap().push(req);
        Ok(CommandResponse {
            payload: json!({ "status": "ok" }),
            causal_token: CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3800").unwrap(),
            },
            replayed: false,
            policy_epoch: auth.policy_epoch,
        })
    }

    async fn execute_query(
        &self,
        auth: &AuthContext,
        req: QueryRequest,
    ) -> Result<QueryResponse, SurfaceError> {
        self.recorded_query_tokens
            .lock()
            .unwrap()
            .push(req.causal_token);
        if let Some(maybe_err) = self.query_errors.lock().unwrap().pop_front()
            && let Some(err) = maybe_err
        {
            return Err(err);
        }
        let payload = if req.contract_id == "catalog.list_items" {
            serde_json::Value::Array(self.catalog_items.lock().unwrap().clone())
        } else {
            json!([])
        };
        Ok(QueryResponse {
            payload,
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3800").unwrap(),
            }),
            policy_epoch: auth.policy_epoch,
            read_route: "primary".to_string(),
        })
    }

    async fn subscribe_events(
        &self,
        _auth: &AuthContext,
        _contract_id: &str,
    ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
        Ok(self.event_tx.subscribe())
    }

    fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
        self.eviction_tx.subscribe()
    }
}

struct PreviewBackend {
    preview_outcome: Mutex<Result<FormaPreviewResult, SurfaceError>>,
    event_tx: broadcast::Sender<EventNotification>,
    eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
}

impl PreviewBackend {
    fn with_result(result: Result<FormaPreviewResult, SurfaceError>) -> Self {
        let (event_tx, _) = broadcast::channel(16);
        let (eviction_tx, _) = broadcast::channel(16);
        Self {
            preview_outcome: Mutex::new(result),
            event_tx,
            eviction_tx,
        }
    }
}

#[async_trait]
impl SurfaceBackend for PreviewBackend {
    async fn discover(
        &self,
        auth: &AuthContext,
        surface: &str,
        _major_version: i32,
        _tier: &str,
    ) -> Result<DiscoveryEnvelope, SurfaceError> {
        Ok(DiscoveryEnvelope {
            schema_version: "3.2".to_string(),
            surface: surface.to_string(),
            policy_epoch: auth.policy_epoch,
            operations: vec![
                DiscoveredOperation {
                    contract_id: "atelier.list_projects".to_string(),
                    schema: "atelier".to_string(),
                    proc: "list_projects".to_string(),
                    primitive: "query".to_string(),
                    summary: "List Atelier projects".to_string(),
                    args: "()".to_string(),
                    arg_specs: vec![],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: true,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
                DiscoveredOperation {
                    contract_id: "atelier.register_revision".to_string(),
                    schema: "atelier".to_string(),
                    proc: "register_revision".to_string(),
                    primitive: "command".to_string(),
                    summary: "Register Atelier revision".to_string(),
                    args: "(p_project_id uuid, p_manifest_toml text, p_models_toml text, p_forma_ir_sha256 text)"
                        .to_string(),
                    arg_specs: vec![
                        pgaaf_foundation::OperationArgSpec {
                            name: "project_id".into(),
                            type_ref: "uuid".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "manifest_toml".into(),
                            type_ref: "text".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "models_toml".into(),
                            type_ref: "text".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "forma_ir_sha256".into(),
                            type_ref: "runtime.sha256_bytes".into(),
                            required: true,
                        },
                    ],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
            ],
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
            error_catalog: vec![],
        })
    }

    async fn execute_command(
        &self,
        auth: &AuthContext,
        _req: CommandRequest,
    ) -> Result<CommandResponse, SurfaceError> {
        Ok(CommandResponse {
            payload: json!({ "status": "ok" }),
            causal_token: CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3800").unwrap(),
            },
            replayed: false,
            policy_epoch: auth.policy_epoch,
        })
    }

    async fn execute_query(
        &self,
        auth: &AuthContext,
        _req: QueryRequest,
    ) -> Result<QueryResponse, SurfaceError> {
        Ok(QueryResponse {
            payload: json!([{
                "project_id": "01950000-0000-7000-8000-000000000020",
                "slug": "inventory",
                "target_schema": "inventory"
            }]),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3800").unwrap(),
            }),
            policy_epoch: auth.policy_epoch,
            read_route: "primary".to_string(),
        })
    }

    async fn subscribe_events(
        &self,
        _auth: &AuthContext,
        _contract_id: &str,
    ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
        Ok(self.event_tx.subscribe())
    }

    fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
        self.eviction_tx.subscribe()
    }

    async fn preview_forma_revision(
        &self,
        _auth: &AuthContext,
        _req: FormaPreviewRequest,
    ) -> Result<FormaPreviewResult, SurfaceError> {
        self.preview_outcome.lock().unwrap().clone()
    }
}

struct ConflictAndBackfillBackend {
    items: Mutex<Vec<serde_json::Value>>,
    commands: Mutex<Vec<CommandRequest>>,
    command_error: Mutex<Option<SurfaceError>>,
    backfill_result: Mutex<Option<Result<pgaaf_foundation::SseBackfillResult, SurfaceError>>>,
    verify_epoch_result: Mutex<Result<(), SurfaceError>>,
    event_tx: broadcast::Sender<EventNotification>,
    eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
}

impl ConflictAndBackfillBackend {
    fn new() -> Self {
        let (event_tx, _) = broadcast::channel(32);
        let (eviction_tx, _) = broadcast::channel(4);
        Self {
            items: Mutex::new(vec![json!({
                "work_item_id": "01950000-0000-7000-8000-000000000001",
                "title": "Resolve conflict",
                "status": "assigned",
                "assignee": "alice",
                "priority": 1,
                "ledger_seq": 3
            })]),
            commands: Mutex::new(Vec::new()),
            command_error: Mutex::new(None),
            backfill_result: Mutex::new(None),
            verify_epoch_result: Mutex::new(Ok(())),
            event_tx,
            eviction_tx,
        }
    }
}

#[async_trait]
impl SurfaceBackend for ConflictAndBackfillBackend {
    async fn discover(
        &self,
        auth: &AuthContext,
        surface: &str,
        _major_version: i32,
        _tier: &str,
    ) -> Result<DiscoveryEnvelope, SurfaceError> {
        Ok(DiscoveryEnvelope {
            schema_version: "3.3".to_string(),
            surface: surface.to_string(),
            policy_epoch: auth.policy_epoch,
            operations: vec![
                DiscoveredOperation {
                    contract_id: "desk.create_work_item".to_string(),
                    schema: "desk".to_string(),
                    proc: "create_work_item".to_string(),
                    primitive: "command".to_string(),
                    summary: "Create a work item".to_string(),
                    args: "(title text, priority smallint)".to_string(),
                    arg_specs: vec![],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
                DiscoveredOperation {
                    contract_id: "desk.assign_work_item".to_string(),
                    schema: "desk".to_string(),
                    proc: "assign_work_item".to_string(),
                    primitive: "command".to_string(),
                    summary: "Assign a work item".to_string(),
                    args: "(work_item_id uuid, assignee text, expected_ledger_seq bigint)"
                        .to_string(),
                    arg_specs: vec![
                        pgaaf_foundation::OperationArgSpec {
                            name: "work_item_id".into(),
                            type_ref: "uuid".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "assignee".into(),
                            type_ref: "text".into(),
                            required: true,
                        },
                        pgaaf_foundation::OperationArgSpec {
                            name: "expected_ledger_seq".into(),
                            type_ref: "bigint".into(),
                            required: true,
                        },
                    ],
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
            ],
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
            error_catalog: vec![],
        })
    }

    async fn execute_command(
        &self,
        auth: &AuthContext,
        req: CommandRequest,
    ) -> Result<CommandResponse, SurfaceError> {
        self.commands.lock().unwrap().push(req);
        if let Some(err) = self.command_error.lock().unwrap().take() {
            return Err(err);
        }
        Ok(CommandResponse {
            payload: json!({ "status": "ok" }),
            causal_token: CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3748").unwrap(),
            },
            replayed: false,
            policy_epoch: auth.policy_epoch,
        })
    }

    async fn execute_query(
        &self,
        auth: &AuthContext,
        _req: QueryRequest,
    ) -> Result<QueryResponse, SurfaceError> {
        Ok(QueryResponse {
            payload: serde_json::Value::Array(self.items.lock().unwrap().clone()),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3748").unwrap(),
            }),
            policy_epoch: auth.policy_epoch,
            read_route: "primary".to_string(),
        })
    }

    async fn subscribe_events(
        &self,
        _auth: &AuthContext,
        _contract_id: &str,
    ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
        Ok(self.event_tx.subscribe())
    }

    fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
        self.eviction_tx.subscribe()
    }

    async fn read_sse_backfill(
        &self,
        _auth: &AuthContext,
        _contract_id: &str,
        cursor: &pgaaf_foundation::SseBackfillCursor,
        _max_events: u32,
    ) -> Result<pgaaf_foundation::SseBackfillResult, SurfaceError> {
        if let Some(res) = self.backfill_result.lock().unwrap().clone() {
            return res;
        }
        Ok(pgaaf_foundation::SseBackfillResult {
            resync_required: false,
            resync_reason: None,
            server_tli: cursor.timeline_id,
            latest_cursor: cursor.to_string(),
            events: vec![],
        })
    }

    async fn verify_policy_epoch(&self, _auth: &AuthContext) -> Result<(), SurfaceError> {
        self.verify_epoch_result.lock().unwrap().clone()
    }
}

fn make_p0009_error(server_head: Option<serde_json::Value>) -> SurfaceError {
    SurfaceError::from_problem(pgaaf_foundation::ProblemDetails {
        r#type: "urn:pgaaf:error:precondition-conflict".to_string(),
        title: "Precondition Conflict".to_string(),
        status: 409,
        instance: "cid-p0009".to_string(),
        cli_exit_code: 75,
        mcp_is_error: true,
        retryable: true,
        detail: "Precondition conflict: expected ledger_seq 2, found 3".to_string(),
        correlation_id: "cid-p0009".to_string(),
        quota_dimension: None,
        limit: None,
        current: None,
        retry_after_secs: None,
        conflict: Some(pgaaf_foundation::ConflictContext {
            entity_key: "desk.work_item:01950000-0000-7000-8000-000000000001".to_string(),
            expected_ledger_seq: 2,
            actual_ledger_seq: 3,
            server_head,
        }),
    })
}

mod http_pages_commands;
mod sse_events_conflicts;
