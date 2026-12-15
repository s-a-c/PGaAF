#![forbid(unsafe_code)]

use pgaaf_foundation::{AppInstanceId, CausalToken, IdempotencyKey, PrincipalId, TenantId};
use pgaaf_foundation::{
    AuthContext, CommandRequest, DiscoveredOperation, ProblemDetails, QueryRequest, SurfaceBackend,
    SurfaceEnvelope, SurfaceError, estimate_mcp_tokens, format_causal_token_header,
    parse_causal_token_header,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{RwLock, broadcast, watch};
use uuid::Uuid;

pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";
pub const MCP_CORE_TOKEN_CAP: usize = 4_000;
pub const CAUSAL_TOKEN_META_KEY: &str = "pgaaf.causalToken";
const DEFAULT_TASK_TTL_MS: u64 = 60_000;
const MAX_TASK_TTL_MS: u64 = 3_600_000;
const DEFAULT_TASK_POLL_INTERVAL_MS: u64 = 250;

pub fn surface_id() -> &'static str {
    "mcp"
}

pub fn is_mcp_error(err: &ProblemDetails) -> bool {
    err.mcp_is_error
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}

#[derive(Debug, Clone)]
pub struct McpSession {
    pub id: String,
    pub principal_id: PrincipalId,
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub policy_epoch: i64,
    pub causal_token: Option<CausalToken>,
}

#[derive(Debug, Clone)]
pub struct McpDispatchResult {
    pub response: Value,
    pub session_id: Option<String>,
    pub http_status: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpTaskStatus {
    Working,
    Completed,
    Failed,
    Cancelled,
}

impl McpTaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Working)
    }
}

/// Caller-scoped `notifications/tasks/status` event for safe per-principal SSE delivery.
#[derive(Debug, Clone)]
pub struct ScopedTaskNotification {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub principal_id: PrincipalId,
    pub policy_epoch: i64,
    pub payload: Value,
}

impl ScopedTaskNotification {
    pub fn matches_auth(&self, auth: &AuthContext) -> bool {
        self.tenant_id == auth.tenant_id
            && self.app_instance_id == auth.app_instance_id
            && self.principal_id == auth.principal_id
            && self.policy_epoch == auth.policy_epoch
    }
}

#[derive(Debug)]
struct McpTaskRecord {
    task_id: String,
    contract_id: String,
    tenant_id: TenantId,
    app_instance_id: AppInstanceId,
    principal_id: PrincipalId,
    policy_epoch: i64,
    status: McpTaskStatus,
    status_message: Option<String>,
    created_at: String,
    last_updated_at: String,
    ttl_ms: u64,
    poll_interval_ms: u64,
    expires_at: Instant,
    result: Option<Value>,
    status_tx: watch::Sender<McpTaskStatus>,
    abort_handle: Option<tokio::task::AbortHandle>,
}

impl McpTaskRecord {
    fn owned_by(&self, auth: &AuthContext) -> bool {
        self.tenant_id == auth.tenant_id
            && self.app_instance_id == auth.app_instance_id
            && self.principal_id == auth.principal_id
            && self.policy_epoch >= auth.policy_epoch
    }

    fn is_expired(&self, now: Instant) -> bool {
        self.status.is_terminal() && now >= self.expires_at
    }

    fn scoped_notification(&self, payload: Value) -> ScopedTaskNotification {
        ScopedTaskNotification {
            tenant_id: self.tenant_id,
            app_instance_id: self.app_instance_id,
            principal_id: self.principal_id,
            policy_epoch: self.policy_epoch,
            payload,
        }
    }

    fn to_wire_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("taskId".into(), Value::String(self.task_id.clone()));
        obj.insert("status".into(), Value::String(self.status.as_str().into()));
        if let Some(msg) = &self.status_message {
            obj.insert("statusMessage".into(), Value::String(msg.clone()));
        }
        obj.insert("createdAt".into(), Value::String(self.created_at.clone()));
        obj.insert(
            "lastUpdatedAt".into(),
            Value::String(self.last_updated_at.clone()),
        );
        obj.insert("ttl".into(), json!(self.ttl_ms));
        obj.insert("pollInterval".into(), json!(self.poll_interval_ms));
        obj.insert(
            "_meta".into(),
            json!({
                "pgaaf.contractId": self.contract_id,
                "pgaaf.policyEpoch": self.policy_epoch
            }),
        );
        Value::Object(obj)
    }
}

/// Lean pure-Rust MCP 2026-07-28 JSON-RPC 2.0 surface over `SurfaceBackend` (`0517` q1, `0521` q3).
pub struct McpServer {
    backend: Arc<dyn SurfaceBackend>,
    sessions: Arc<RwLock<HashMap<String, McpSession>>>,
    tasks: Arc<RwLock<HashMap<String, McpTaskRecord>>>,
    task_notifications: broadcast::Sender<ScopedTaskNotification>,
    policy_evictions: broadcast::Sender<(PrincipalId, i64)>,
}

impl McpServer {
    pub fn new(backend: Arc<dyn SurfaceBackend>) -> Self {
        let (tx, _) = broadcast::channel(128);
        let (evict_tx, _) = broadcast::channel(64);
        Self {
            backend,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            tasks: Arc::new(RwLock::new(HashMap::new())),
            task_notifications: tx,
            policy_evictions: evict_tx,
        }
    }

    /// Subscribes to caller-scoped `notifications/tasks/status` JSON-RPC 2.0 notifications.
    pub fn subscribe_task_notifications(&self) -> broadcast::Receiver<ScopedTaskNotification> {
        self.task_notifications.subscribe()
    }

    /// Subscribes to `(principal_id, min_epoch)` eviction events so active SSE streams close immediately.
    pub fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
        self.policy_evictions.subscribe()
    }

    async fn prune_expired_tasks(&self) {
        let now = Instant::now();
        let mut guard = self.tasks.write().await;
        guard.retain(|_, rec| !rec.is_expired(now));
    }

    /// Evicts every active MCP session and cancels/removes tasks for `principal_id` whose `policy_epoch < min_epoch`.
    pub async fn evict_principal_below_epoch(
        &self,
        principal_id: PrincipalId,
        min_epoch: i64,
    ) -> usize {
        let evicted_sessions = {
            let mut guard = self.sessions.write().await;
            let before = guard.len();
            guard.retain(|_, s| !(s.principal_id == principal_id && s.policy_epoch < min_epoch));
            before.saturating_sub(guard.len())
        };
        let mut tasks = self.tasks.write().await;
        tasks.retain(|_, task| {
            let should_evict =
                task.principal_id == principal_id && task.policy_epoch < min_epoch;
            if should_evict {
                if let Some(handle) = task.abort_handle.take() {
                    handle.abort();
                }
                task.status = McpTaskStatus::Cancelled;
                task.status_tx.send_replace(McpTaskStatus::Cancelled);
            }
            !should_evict
        });
        let _ = self.policy_evictions.send((principal_id, min_epoch));
        evicted_sessions
    }

    pub async fn active_session_count(&self) -> usize {
        self.sessions.read().await.len()
    }

    /// Explicitly closes an active MCP session (`DELETE /v3/mcp`).
    pub async fn close_session(&self, session_id: &str) -> bool {
        self.sessions.write().await.remove(session_id).is_some()
    }

    async fn session_causal_token(&self, session_id: Option<&str>) -> Option<CausalToken> {
        let sid = session_id?;
        self.sessions.read().await.get(sid).and_then(|s| s.causal_token)
    }

    async fn update_session_causal_token(&self, session_id: Option<&str>, token: CausalToken) {
        if let Some(sid) = session_id
            && let Some(sess) = self.sessions.write().await.get_mut(sid)
        {
            sess.causal_token = Some(token);
        }
    }

    pub async fn handle_jsonrpc(
        &self,
        auth: &AuthContext,
        session_id: Option<&str>,
        request: Value,
    ) -> McpDispatchResult {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let Some(method) = request.get("method").and_then(Value::as_str) else {
            return McpDispatchResult {
                response: jsonrpc_error(id, -32600, "Invalid Request: missing method"),
                session_id: None,
                http_status: 400,
            };
        };
        let params = request.get("params").cloned().unwrap_or_else(|| json!({}));

        if method == "initialize" {
            let new_session_id = Uuid::now_v7().to_string();
            let session = McpSession {
                id: new_session_id.clone(),
                principal_id: auth.principal_id,
                tenant_id: auth.tenant_id,
                app_instance_id: auth.app_instance_id,
                policy_epoch: auth.policy_epoch,
                causal_token: None,
            };
            self.sessions
                .write()
                .await
                .insert(new_session_id.clone(), session);
            return McpDispatchResult {
                response: jsonrpc_ok(
                    id,
                    json!({
                        "protocolVersion": MCP_PROTOCOL_VERSION,
                        "capabilities": {
                            "tools": { "listChanged": true },
                            "resources": { "listChanged": true },
                            "tasks": {
                                "list": {},
                                "cancel": {},
                                "requests": {
                                    "tools": { "call": {} }
                                }
                            }
                        },
                        "serverInfo": {
                            "name": "pgaaf-mcp",
                            "version": "3.0"
                        }
                    }),
                ),
                session_id: Some(new_session_id),
                http_status: 200,
            };
        }

        if let Some(sid) = session_id {
            let guard = self.sessions.read().await;
            match guard.get(sid) {
                Some(sess)
                    if sess.principal_id == auth.principal_id
                        && sess.tenant_id == auth.tenant_id
                        && sess.app_instance_id == auth.app_instance_id
                        && sess.policy_epoch >= auth.policy_epoch => {}
                _ => {
                    return McpDispatchResult {
                        response: jsonrpc_error(
                            id,
                            -32001,
                            "MCP session evicted or expired due to policy_epoch update",
                        ),
                        session_id: None,
                        http_status: 401,
                    };
                }
            }
        }

        match method {
            "ping" => McpDispatchResult {
                response: jsonrpc_ok(id, json!({})),
                session_id: session_id.map(str::to_string),
                http_status: 200,
            },
            "tools/list" => self.handle_tools_list(auth, id, session_id).await,
            "tools/call" => self.handle_tools_call(auth, id, session_id, params).await,
            "resources/list" => self.handle_resources_list(auth, id, session_id).await,
            "resources/read" => self.handle_resources_read(auth, id, session_id, params).await,
            "tasks/get" => self.handle_tasks_get(auth, id, session_id, params).await,
            "tasks/list" => self.handle_tasks_list(auth, id, session_id).await,
            "tasks/result" => self.handle_tasks_result(auth, id, session_id, params).await,
            "tasks/cancel" => self.handle_tasks_cancel(auth, id, session_id, params).await,
            _ => McpDispatchResult {
                response: jsonrpc_error(id, -32601, format!("Method not found: {method}")),
                session_id: session_id.map(str::to_string),
                http_status: 404,
            },
        }
    }

    async fn handle_tools_list(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
    ) -> McpDispatchResult {
        let envelope = match self.backend.discover(auth, "mcp", 3, "core").await {
            Ok(env) => env,
            Err(err) => {
                return McpDispatchResult {
                    response: jsonrpc_error(id, -32000, err.problem.detail),
                    session_id: session_id.map(str::to_string),
                    http_status: err.problem.status,
                };
            }
        };

        let mut tools: Vec<Value> = envelope
            .operations
            .iter()
            .filter(|op| op.primitive == "command" || op.primitive == "query")
            .map(operation_to_mcp_tool)
            .collect();

        tools.push(json!({
            "name": "pgaaf_discover_tools",
            "description": "Search authorized extended-tier PGaAF contracts by keyword.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" }
                }
            },
            "annotations": { "readOnlyHint": true, "idempotentHint": true }
        }));

        tools.push(json!({
            "name": "pgaaf_invoke_tool",
            "description": "Invoke an authorized extended-tier PGaAF contract by contract_id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contract_id": { "type": "string" },
                    "arguments": { "type": "object" },
                    "idempotency_key": { "type": "string" }
                },
                "required": ["contract_id"]
            },
            "annotations": { "readOnlyHint": false, "idempotentHint": false }
        }));

        let result = json!({ "tools": tools });
        let tokens = estimate_mcp_tokens(&result);
        if tokens > MCP_CORE_TOKEN_CAP {
            return McpDispatchResult {
                response: jsonrpc_error(
                    id,
                    -32603,
                    format!(
                        "MCP core tools/list payload ({tokens} tokens) exceeded {MCP_CORE_TOKEN_CAP} token budget"
                    ),
                ),
                session_id: session_id.map(str::to_string),
                http_status: 500,
            };
        }

        McpDispatchResult {
            response: jsonrpc_ok(id, result),
            session_id: session_id.map(str::to_string),
            http_status: 200,
        }
    }

    async fn handle_tools_call(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        params: Value,
    ) -> McpDispatchResult {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return McpDispatchResult {
                response: jsonrpc_error(id, -32602, "tools/call requires params.name"),
                session_id: session_id.map(str::to_string),
                http_status: 400,
            };
        };
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let causal_token = match extract_causal_token(&params, &args) {
            Ok(tok) => tok,
            Err(msg) => {
                return McpDispatchResult {
                    response: jsonrpc_error(id, -32602, msg),
                    session_id: session_id.map(str::to_string),
                    http_status: 400,
                };
            }
        };

        if name == "pgaaf_discover_tools" {
            let filter = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let envelope = match self.backend.discover(auth, "mcp", 3, "all").await {
                Ok(env) => env,
                Err(err) => return tool_error_result(id, session_id, &err),
            };
            let matches: Vec<Value> = envelope
                .operations
                .iter()
                .filter(|op| {
                    filter.is_empty()
                        || op.contract_id.to_ascii_lowercase().contains(&filter)
                        || op.summary.to_ascii_lowercase().contains(&filter)
                })
                .map(operation_to_mcp_tool)
                .collect();
            let structured = json!({ "tools": matches });
            return McpDispatchResult {
                response: jsonrpc_ok(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": structured.to_string() }],
                        "structuredContent": structured,
                        "isError": false
                    }),
                ),
                session_id: session_id.map(str::to_string),
                http_status: 200,
            };
        }

        let (contract_id, inner_args, explicit_idem) = if name == "pgaaf_invoke_tool" {
            let Some(cid) = args.get("contract_id").and_then(Value::as_str) else {
                return McpDispatchResult {
                    response: jsonrpc_error(
                        id,
                        -32602,
                        "pgaaf_invoke_tool requires arguments.contract_id",
                    ),
                    session_id: session_id.map(str::to_string),
                    http_status: 400,
                };
            };
            let sub_args = args
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let idem = args
                .get("idempotency_key")
                .and_then(Value::as_str)
                .map(str::to_string);
            (cid.to_string(), sub_args, idem)
        } else {
            let idem = args
                .get("idempotency_key")
                .and_then(Value::as_str)
                .map(str::to_string);
            (name.to_string(), args, idem)
        };

        let envelope = match self.backend.discover(auth, "mcp", 3, "all").await {
            Ok(env) => env,
            Err(err) => return tool_error_result(id, session_id, &err),
        };
        let Some(op) = envelope
            .operations
            .iter()
            .find(|op| op.contract_id == contract_id)
        else {
            let err = SurfaceError::forbidden(
                format!("Contract '{contract_id}' is not authorized for caller"),
                "mcp-call",
            );
            return tool_error_result(id, session_id, &err);
        };

        if op.primitive == "command" {
            let mut payload = inner_args;
            if let Some(obj) = payload.as_object_mut() {
                obj.remove("idempotency_key");
                obj.remove("_meta");
            }
            let idem_key = explicit_idem.unwrap_or_else(|| Uuid::now_v7().to_string());
            let req = CommandRequest {
                contract_id: contract_id.clone(),
                idempotency_key: IdempotencyKey(idem_key),
                payload,
            };

            if let Some(task_spec) = params.get("task") {
                if !op.is_task {
                    return McpDispatchResult {
                        response: jsonrpc_error(
                            id,
                            -32602,
                            format!(
                                "Operation '{contract_id}' does not support MCP Tasks (is_task = false)"
                            ),
                        ),
                        session_id: session_id.map(str::to_string),
                        http_status: 400,
                    };
                }
                return self
                    .spawn_mcp_task(auth, id, session_id, req, task_spec)
                    .await;
            }

            match self.backend.execute_command(auth, req).await {
                Ok(res) => {
                    self.update_session_causal_token(session_id, res.causal_token)
                        .await;
                    let token_str = format_causal_token_header(res.causal_token);
                    McpDispatchResult {
                        response: jsonrpc_ok(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": res.payload.to_string() }],
                                "structuredContent": res.payload,
                                "isError": false,
                                "_meta": {
                                    CAUSAL_TOKEN_META_KEY: token_str,
                                    "pgaaf.policyEpoch": res.policy_epoch
                                }
                            }),
                        ),
                        session_id: session_id.map(str::to_string),
                        http_status: 200,
                    }
                }
                Err(err) => tool_error_result(id, session_id, &err),
            }
        } else {
            if params.get("task").is_some() {
                return McpDispatchResult {
                    response: jsonrpc_error(
                        id,
                        -32602,
                        format!(
                            "Operation '{contract_id}' does not support MCP Tasks (is_task = false)"
                        ),
                    ),
                    session_id: session_id.map(str::to_string),
                    http_status: 400,
                };
            }
            let effective_token = match causal_token {
                Some(tok) => Some(tok),
                None => self.session_causal_token(session_id).await,
            };
            let req = QueryRequest {
                contract_id,
                params: inner_args,
                causal_token: effective_token,
                resource_key: None,
            };
            match self.backend.execute_query(auth, req).await {
                Ok(res) => {
                    let mut meta = Map::new();
                    meta.insert("pgaaf.readRoute".into(), Value::String(res.read_route));
                    meta.insert("pgaaf.policyEpoch".into(), json!(res.policy_epoch));
                    if let Some(tok) = res.causal_token {
                        meta.insert(
                            CAUSAL_TOKEN_META_KEY.into(),
                            Value::String(format_causal_token_header(tok)),
                        );
                    }
                    McpDispatchResult {
                        response: jsonrpc_ok(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": res.payload.to_string() }],
                                "structuredContent": res.payload,
                                "isError": false,
                                "_meta": Value::Object(meta)
                            }),
                        ),
                        session_id: session_id.map(str::to_string),
                        http_status: 200,
                    }
                }
                Err(err) => tool_error_result(id, session_id, &err),
            }
        }
    }

    async fn handle_resources_list(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
    ) -> McpDispatchResult {
        let envelope = match self.backend.discover(auth, "mcp", 3, "all").await {
            Ok(env) => env,
            Err(err) => {
                return McpDispatchResult {
                    response: jsonrpc_error(id, -32000, err.problem.detail),
                    session_id: session_id.map(str::to_string),
                    http_status: err.problem.status,
                };
            }
        };

        let resources: Vec<Value> = envelope
            .operations
            .iter()
            .filter(|op| op.is_resource)
            .map(|op| {
                let uri = if op.resource_key_columns.is_empty() {
                    format!("pgaaf://{}/{}", op.schema, op.proc)
                } else {
                    format!("pgaaf://{}/{}/{{key}}", op.schema, op.proc)
                };
                json!({
                    "uri": uri,
                    "name": op.contract_id,
                    "description": op.summary,
                    "mimeType": "application/json"
                })
            })
            .collect();

        McpDispatchResult {
            response: jsonrpc_ok(id, json!({ "resources": resources })),
            session_id: session_id.map(str::to_string),
            http_status: 200,
        }
    }

    async fn handle_resources_read(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        params: Value,
    ) -> McpDispatchResult {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return McpDispatchResult {
                response: jsonrpc_error(id, -32602, "resources/read requires params.uri"),
                session_id: session_id.map(str::to_string),
                http_status: 400,
            };
        };
        let Some(rest) = uri.strip_prefix("pgaaf://") else {
            return McpDispatchResult {
                response: jsonrpc_error(id, -32602, "resource URI must start with pgaaf://"),
                session_id: session_id.map(str::to_string),
                http_status: 400,
            };
        };
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() < 2 || parts.len() > 3 {
            return McpDispatchResult {
                response: jsonrpc_error(
                    id,
                    -32602,
                    "resource URI must be pgaaf://<schema>/<proc>[/<key>]",
                ),
                session_id: session_id.map(str::to_string),
                http_status: 400,
            };
        }
        let contract_id = format!("{}.{}", parts[0], parts[1]);
        let resource_key = parts.get(2).map(|s| (*s).to_string());
        let causal_token = match extract_causal_token(&params, &Value::Null) {
            Ok(tok) => tok,
            Err(msg) => {
                return McpDispatchResult {
                    response: jsonrpc_error(id, -32602, msg),
                    session_id: session_id.map(str::to_string),
                    http_status: 400,
                };
            }
        };

        let effective_token = match causal_token {
            Some(tok) => Some(tok),
            None => self.session_causal_token(session_id).await,
        };
        let req = QueryRequest {
            contract_id,
            params: json!({}),
            causal_token: effective_token,
            resource_key,
        };
        match self.backend.execute_query(auth, req).await {
            Ok(res) => {
                let mut meta = Map::new();
                meta.insert("pgaaf.readRoute".into(), Value::String(res.read_route));
                meta.insert("pgaaf.policyEpoch".into(), json!(res.policy_epoch));
                if let Some(tok) = res.causal_token {
                    meta.insert(
                        CAUSAL_TOKEN_META_KEY.into(),
                        Value::String(format_causal_token_header(tok)),
                    );
                }
                McpDispatchResult {
                    response: jsonrpc_ok(
                        id,
                        json!({
                            "contents": [{
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": res.payload.to_string()
                            }],
                            "_meta": Value::Object(meta)
                        }),
                    ),
                    session_id: session_id.map(str::to_string),
                    http_status: 200,
                }
            }
            Err(err) => McpDispatchResult {
                response: jsonrpc_error(id, -32000, err.problem.detail),
                session_id: session_id.map(str::to_string),
                http_status: err.problem.status,
            },
        }
    }

    async fn spawn_mcp_task(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        req: CommandRequest,
        task_spec: &Value,
    ) -> McpDispatchResult {
        self.prune_expired_tasks().await;
        let task_id = Uuid::now_v7().to_string();
        let now = iso_utc_now();
        let ttl_ms = task_spec
            .get("ttl")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_TASK_TTL_MS)
            .clamp(1_000, MAX_TASK_TTL_MS);
        let (status_tx, _) = watch::channel(McpTaskStatus::Working);
        let contract_id = req.contract_id.clone();

        let record = McpTaskRecord {
            task_id: task_id.clone(),
            contract_id: contract_id.clone(),
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            principal_id: auth.principal_id,
            policy_epoch: auth.policy_epoch,
            status: McpTaskStatus::Working,
            status_message: Some(format!("Executing {contract_id}")),
            created_at: now.clone(),
            last_updated_at: now,
            ttl_ms,
            poll_interval_ms: DEFAULT_TASK_POLL_INTERVAL_MS,
            expires_at: Instant::now() + Duration::from_millis(ttl_ms),
            result: None,
            status_tx,
            abort_handle: None,
        };
        let wire = record.to_wire_json();
        let init_notif = record.scoped_notification(task_status_notification(&wire));

        {
            self.tasks.write().await.insert(task_id.clone(), record);
        }
        let _ = self.task_notifications.send(init_notif);

        let backend = Arc::clone(&self.backend);
        let sessions = Arc::clone(&self.sessions);
        let tasks = Arc::clone(&self.tasks);
        let tx = self.task_notifications.clone();
        let auth_owned = auth.clone();
        let sid_owned = session_id.map(str::to_string);
        let task_id_bg = task_id.clone();

        let join = tokio::spawn(async move {
            let outcome = backend.execute_command(&auth_owned, req).await;
            let mut guard = tasks.write().await;
            let Some(rec) = guard.get_mut(&task_id_bg) else {
                return;
            };
            if rec.status.is_terminal() {
                return;
            }
            rec.last_updated_at = iso_utc_now();
            rec.expires_at = Instant::now() + Duration::from_millis(rec.ttl_ms);
            rec.abort_handle = None;
            match outcome {
                Ok(res) => {
                    if let Some(sid) = sid_owned.as_deref()
                        && let Some(sess) = sessions.write().await.get_mut(sid)
                    {
                        sess.causal_token = Some(res.causal_token);
                    }
                    let token_str = format_causal_token_header(res.causal_token);
                    rec.status = McpTaskStatus::Completed;
                    rec.status_message = Some(format!("Completed {}", rec.contract_id));
                    rec.result = Some(json!({
                        "content": [{ "type": "text", "text": res.payload.to_string() }],
                        "structuredContent": res.payload,
                        "isError": false,
                        "_meta": {
                            CAUSAL_TOKEN_META_KEY: token_str,
                            "pgaaf.policyEpoch": res.policy_epoch
                        }
                    }));
                }
                Err(err) => {
                    rec.status = McpTaskStatus::Failed;
                    rec.status_message = Some(err.problem.detail.clone());
                    rec.result = Some(json!({
                        "content": [{ "type": "text", "text": err.problem.detail }],
                        "structuredContent": err.problem,
                        "isError": err.problem.mcp_is_error
                    }));
                }
            }
            let updated_wire = rec.to_wire_json();
            let scoped = rec.scoped_notification(task_status_notification(&updated_wire));
            rec.status_tx.send_replace(rec.status);
            drop(guard);
            let _ = tx.send(scoped);
        });

        {
            let mut guard = self.tasks.write().await;
            if let Some(rec) = guard.get_mut(&task_id)
                && !rec.status.is_terminal()
            {
                rec.abort_handle = Some(join.abort_handle());
            }
        }

        McpDispatchResult {
            response: jsonrpc_ok(id, json!({ "task": wire })),
            session_id: session_id.map(str::to_string),
            http_status: 200,
        }
    }

    async fn handle_tasks_get(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        params: Value,
    ) -> McpDispatchResult {
        self.prune_expired_tasks().await;
        let Some(task_id) = params.get("taskId").and_then(Value::as_str) else {
            return McpDispatchResult {
                response: jsonrpc_error(id, -32602, "tasks/get requires params.taskId"),
                session_id: session_id.map(str::to_string),
                http_status: 400,
            };
        };
        let guard = self.tasks.read().await;
        match guard.get(task_id).filter(|rec| rec.owned_by(auth)) {
            Some(rec) => McpDispatchResult {
                response: jsonrpc_ok(id, rec.to_wire_json()),
                session_id: session_id.map(str::to_string),
                http_status: 200,
            },
            None => McpDispatchResult {
                response: jsonrpc_error(id, -32602, format!("Task not found: {task_id}")),
                session_id: session_id.map(str::to_string),
                http_status: 404,
            },
        }
    }

    async fn handle_tasks_list(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
    ) -> McpDispatchResult {
        self.prune_expired_tasks().await;
        let guard = self.tasks.read().await;
        let mut owned: Vec<&McpTaskRecord> =
            guard.values().filter(|rec| rec.owned_by(auth)).collect();
        owned.sort_by(|a, b| a.task_id.cmp(&b.task_id));
        let tasks: Vec<Value> = owned.into_iter().map(McpTaskRecord::to_wire_json).collect();
        McpDispatchResult {
            response: jsonrpc_ok(id, json!({ "tasks": tasks })),
            session_id: session_id.map(str::to_string),
            http_status: 200,
        }
    }

    async fn handle_tasks_result(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        params: Value,
    ) -> McpDispatchResult {
        self.prune_expired_tasks().await;
        let Some(task_id) = params.get("taskId").and_then(Value::as_str) else {
            return McpDispatchResult {
                response: jsonrpc_error(id, -32602, "tasks/result requires params.taskId"),
                session_id: session_id.map(str::to_string),
                http_status: 400,
            };
        };

        // Subscribe to watch::Receiver while holding the read lock so zero wakeups can be lost.
        // Also short-circuit immediately if the task is already terminal.
        let mut status_rx = {
            let guard = self.tasks.read().await;
            let Some(rec) = guard.get(task_id).filter(|r| r.owned_by(auth)) else {
                return McpDispatchResult {
                    response: jsonrpc_error(id, -32602, format!("Task not found: {task_id}")),
                    session_id: session_id.map(str::to_string),
                    http_status: 404,
                };
            };
            if rec.status.is_terminal() {
                return match rec.status {
                    McpTaskStatus::Cancelled => McpDispatchResult {
                        response: jsonrpc_error(
                            id,
                            -32000,
                            format!("Task {task_id} was cancelled"),
                        ),
                        session_id: session_id.map(str::to_string),
                        http_status: 409,
                    },
                    McpTaskStatus::Completed | McpTaskStatus::Failed => McpDispatchResult {
                        response: jsonrpc_ok(id, rec.result.clone().unwrap_or_else(|| json!({}))),
                        session_id: session_id.map(str::to_string),
                        http_status: 200,
                    },
                    McpTaskStatus::Working => unreachable!(),
                };
            }
            rec.status_tx.subscribe()
        };

        while !status_rx.borrow().is_terminal() {
            if status_rx.changed().await.is_err() {
                break;
            }
        }

        let guard = self.tasks.read().await;
        match guard.get(task_id).filter(|rec| rec.owned_by(auth)) {
            Some(rec) => match rec.status {
                McpTaskStatus::Cancelled => McpDispatchResult {
                    response: jsonrpc_error(id, -32000, format!("Task {task_id} was cancelled")),
                    session_id: session_id.map(str::to_string),
                    http_status: 409,
                },
                McpTaskStatus::Completed | McpTaskStatus::Failed => {
                    let body = rec.result.clone().unwrap_or_else(|| json!({}));
                    McpDispatchResult {
                        response: jsonrpc_ok(id, body),
                        session_id: session_id.map(str::to_string),
                        http_status: 200,
                    }
                }
                McpTaskStatus::Working => McpDispatchResult {
                    response: jsonrpc_error(id, -32000, format!("Task {task_id} did not complete")),
                    session_id: session_id.map(str::to_string),
                    http_status: 500,
                },
            },
            None => McpDispatchResult {
                response: jsonrpc_error(id, -32602, format!("Task not found: {task_id}")),
                session_id: session_id.map(str::to_string),
                http_status: 404,
            },
        }
    }

    async fn handle_tasks_cancel(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        params: Value,
    ) -> McpDispatchResult {
        self.prune_expired_tasks().await;
        let Some(task_id) = params.get("taskId").and_then(Value::as_str) else {
            return McpDispatchResult {
                response: jsonrpc_error(id, -32602, "tasks/cancel requires params.taskId"),
                session_id: session_id.map(str::to_string),
                http_status: 400,
            };
        };
        let (updated, scoped) = {
            let mut guard = self.tasks.write().await;
            let Some(rec) = guard.get_mut(task_id).filter(|r| r.owned_by(auth)) else {
                return McpDispatchResult {
                    response: jsonrpc_error(id, -32602, format!("Task not found: {task_id}")),
                    session_id: session_id.map(str::to_string),
                    http_status: 404,
                };
            };
            if rec.status.is_terminal() {
                return McpDispatchResult {
                    response: jsonrpc_error(
                        id,
                        -32602,
                        format!(
                            "Cannot cancel task {task_id} in terminal status '{}'",
                            rec.status.as_str()
                        ),
                    ),
                    session_id: session_id.map(str::to_string),
                    http_status: 409,
                };
            }
            if let Some(handle) = rec.abort_handle.take() {
                handle.abort();
            }
            rec.status = McpTaskStatus::Cancelled;
            rec.status_message = Some("Cancelled by caller".to_string());
            rec.last_updated_at = iso_utc_now();
            rec.expires_at = Instant::now() + Duration::from_millis(rec.ttl_ms);
            rec.status_tx.send_replace(McpTaskStatus::Cancelled);
            let wire = rec.to_wire_json();
            let scoped = rec.scoped_notification(task_status_notification(&wire));
            (wire, scoped)
        };
        let _ = self.task_notifications.send(scoped);
        McpDispatchResult {
            response: jsonrpc_ok(id, updated),
            session_id: session_id.map(str::to_string),
            http_status: 200,
        }
    }
}

fn task_status_notification(task: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/tasks/status",
        "params": task
    })
}

/// Formats the current UTC wall clock as an RFC 3339 / ISO 8601 timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
fn iso_utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    // Howard Hinnant civil-from-days algorithm (Gregorian UTC).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn operation_to_mcp_tool(op: &DiscoveredOperation) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for raw_arg in op.args.split(',') {
        let trimmed = raw_arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let raw_name = parts.next().unwrap_or_default().trim();
        let raw_type = parts.next().unwrap_or("text").trim().to_ascii_lowercase();
        if raw_name.is_empty() {
            continue;
        }
        let field_name = raw_name.strip_prefix("p_").unwrap_or(raw_name).to_string();
        let ty = match raw_type.as_str() {
            "smallint" | "integer" | "bigint" | "int2" | "int4" | "int8" => "integer",
            "boolean" | "bool" => "boolean",
            _ => "string",
        };
        properties.insert(field_name.clone(), json!({ "type": ty }));
        if raw_name != "p_idempotency_key" {
            required.push(Value::String(field_name));
        }
    }

    let mut tool = json!({
        "name": op.contract_id,
        "description": op.summary,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required
        },
        "annotations": {
            "readOnlyHint": op.read_only,
            "idempotentHint": op.idempotent
        }
    });
    if op.is_task {
        tool["execution"] = json!({ "taskSupport": "optional" });
    }
    tool
}

fn extract_causal_token(params: &Value, args: &Value) -> Result<Option<CausalToken>, String> {
    let raw = params
        .get("_meta")
        .and_then(|m| m.get(CAUSAL_TOKEN_META_KEY))
        .and_then(Value::as_str)
        .or_else(|| {
            args.get("_meta")
                .and_then(|m| m.get(CAUSAL_TOKEN_META_KEY))
                .and_then(Value::as_str)
        });
    match raw {
        Some(s) => parse_causal_token_header(s).map(Some),
        None => Ok(None),
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

fn tool_error_result(id: Value, session_id: Option<&str>, err: &SurfaceError) -> McpDispatchResult {
    McpDispatchResult {
        response: jsonrpc_ok(
            id,
            json!({
                "content": [{ "type": "text", "text": err.problem.detail }],
                "structuredContent": err.problem,
                "isError": err.problem.mcp_is_error
            }),
        ),
        session_id: session_id.map(str::to_string),
        http_status: 200,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use pgaaf_foundation::{PgLsn, Uuid as AxiomUuid};
    use pgaaf_foundation::{
        CommandResponse, DiscoveryEnvelope, EventNotification, QueryResponse,
    };
    use tokio::sync::broadcast;

    struct FakeBackend;

    #[async_trait]
    impl SurfaceBackend for FakeBackend {
        async fn discover(
            &self,
            _auth: &AuthContext,
            surface: &str,
            _major: i32,
            tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            let mut ops = vec![
                DiscoveredOperation {
                    contract_id: "desk.create_work_item".into(),
                    schema: "desk".into(),
                    proc: "create_work_item".into(),
                    primitive: "command".into(),
                    summary: "Create a work item".into(),
                    args: "p_idempotency_key text, p_title text, p_priority smallint".into(),
                    returns: "jsonb".into(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: true,
                    mcp_tier: "core".into(),
                },
                DiscoveredOperation {
                    contract_id: "desk.get_work_item".into(),
                    schema: "desk".into(),
                    proc: "get_work_item".into(),
                    primitive: "query".into(),
                    summary: "Get work item".into(),
                    args: "p_public_id uuid".into(),
                    returns: "jsonb".into(),
                    idempotent: false,
                    read_only: true,
                    is_resource: true,
                    resource_key_columns: vec!["public_id".into()],
                    is_task: false,
                    mcp_tier: "core".into(),
                },
            ];
            if tier == "all" {
                ops.push(DiscoveredOperation {
                    contract_id: "desk.reserve_slot".into(),
                    schema: "desk".into(),
                    proc: "reserve_slot".into(),
                    primitive: "command".into(),
                    summary: "Reserve a resource slot".into(),
                    args: "p_idempotency_key text, p_resource_id uuid, p_valid_during text, p_holder text".into(),
                    returns: "jsonb".into(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: true,
                    mcp_tier: "extended".into(),
                });
            }
            Ok(DiscoveryEnvelope {
                schema_version: "3.0".into(),
                surface: surface.into(),
                policy_epoch: 1,
                operations: ops,
                error_catalog: vec![],
            })
        }

        async fn execute_command(
            &self,
            _auth: &AuthContext,
            req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            Ok(CommandResponse {
                payload: json!({ "contract_id": req.contract_id, "ok": true }),
                causal_token: CausalToken {
                    timeline_id: 1,
                    lsn: PgLsn::parse("0/200").unwrap(),
                },
                replayed: false,
                policy_epoch: 1,
            })
        }

        async fn execute_query(
            &self,
            _auth: &AuthContext,
            req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            Ok(QueryResponse {
                payload: json!({ "contract_id": req.contract_id, "key": req.resource_key }),
                causal_token: req.causal_token,
                policy_epoch: 1,
                read_route: "standby_wait_for_lsn".into(),
            })
        }

        async fn subscribe_events(
            &self,
            _auth: &AuthContext,
            _contract_id: &str,
        ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
            let (_tx, rx) = broadcast::channel(4);
            Ok(rx)
        }
    }

    fn auth(epoch: i64) -> AuthContext {
        AuthContext {
            tenant_id: TenantId(AxiomUuid::from_u128(1)),
            app_instance_id: AppInstanceId(AxiomUuid::from_u128(2)),
            principal_id: PrincipalId(AxiomUuid::from_u128(3)),
            roles: vec!["desk_operator".into()],
            policy_epoch: epoch,
            traceparent: None,
        }
    }

    #[tokio::test]
    async fn mcp_lifecycle_token_cap_meta_tools_and_epoch_eviction() {
        let server = McpServer::new(Arc::new(FakeBackend));
        let a = auth(1);

        let init = server
            .handle_jsonrpc(&a, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize"}))
            .await;
        assert_eq!(init.http_status, 200);
        assert_eq!(init.response["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        let sid = init.session_id.expect("session id");

        let list = server
            .handle_jsonrpc(&a, Some(&sid), json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))
            .await;
        assert_eq!(list.http_status, 200);
        assert!(estimate_mcp_tokens(&list.response["result"]) <= MCP_CORE_TOKEN_CAP);
        let tools = list.response["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "pgaaf_discover_tools"));
        assert!(tools.iter().any(|t| t["name"] == "pgaaf_invoke_tool"));
        assert!(!tools.iter().any(|t| t["name"] == "desk.reserve_slot"));

        let discovered = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc":"2.0",
                    "id":3,
                    "method":"tools/call",
                    "params":{"name":"pgaaf_discover_tools","arguments":{"query":"reserve"}}
                }),
            )
            .await;
        let found = discovered.response["result"]["structuredContent"]["tools"]
            .as_array()
            .unwrap();
        assert!(found.iter().any(|t| t["name"] == "desk.reserve_slot"));

        let invoked = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc":"2.0",
                    "id":4,
                    "method":"tools/call",
                    "params":{
                        "name":"pgaaf_invoke_tool",
                        "arguments":{
                            "contract_id":"desk.reserve_slot",
                            "arguments":{"holder":"alice"}
                        }
                    }
                }),
            )
            .await;
        assert_eq!(invoked.response["result"]["isError"], false);
        assert_eq!(
            invoked.response["result"]["_meta"][CAUSAL_TOKEN_META_KEY],
            "1:0/200"
        );

        let read = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc":"2.0",
                    "id":5,
                    "method":"resources/read",
                    "params":{
                        "uri":"pgaaf://desk/get_work_item/abc",
                        "_meta":{"pgaaf.causalToken":"1:0/200"}
                    }
                }),
            )
            .await;
        assert_eq!(read.http_status, 200);
        assert_eq!(read.response["result"]["_meta"]["pgaaf.readRoute"], "standby_wait_for_lsn");

        // Evict sessions below epoch 2
        let evicted = server.evict_principal_below_epoch(a.principal_id, 2).await;
        assert_eq!(evicted, 1);

        let stale = server
            .handle_jsonrpc(&a, Some(&sid), json!({"jsonrpc":"2.0","id":6,"method":"tools/list"}))
            .await;
        assert_eq!(stale.http_status, 401);
    }

    struct SlowCancelBackend {
        gate: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl SurfaceBackend for SlowCancelBackend {
        async fn discover(
            &self,
            auth: &AuthContext,
            surface: &str,
            major: i32,
            tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            FakeBackend.discover(auth, surface, major, tier).await
        }

        async fn execute_command(
            &self,
            auth: &AuthContext,
            req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            self.gate.notified().await;
            FakeBackend.execute_command(auth, req).await
        }

        async fn execute_query(
            &self,
            auth: &AuthContext,
            req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            FakeBackend.execute_query(auth, req).await
        }

        async fn subscribe_events(
            &self,
            auth: &AuthContext,
            contract_id: &str,
        ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
            FakeBackend.subscribe_events(auth, contract_id).await
        }
    }

    #[tokio::test]
    async fn mcp_tasks_lifecycle_notifications_cancel_and_epoch_eviction() {
        let server = McpServer::new(Arc::new(FakeBackend));
        let mut notif_rx = server.subscribe_task_notifications();
        let a = auth(1);

        let init = server
            .handle_jsonrpc(&a, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize"}))
            .await;
        assert!(init.response["result"]["capabilities"]["tasks"]["list"].is_object());
        assert!(init.response["result"]["capabilities"]["tasks"]["cancel"].is_object());
        let sid = init.session_id.expect("session id");

        // Task-augmented tools/call on is_task = true returns working task handle immediately
        let created = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc": "2.0",
                    "id": 10,
                    "method": "tools/call",
                    "params": {
                        "name": "desk.create_work_item",
                        "arguments": { "title": "Async task item", "priority": 1 },
                        "task": { "ttl": 30000 }
                    }
                }),
            )
            .await;
        assert_eq!(created.http_status, 200);
        let task_id = created.response["result"]["task"]["taskId"]
            .as_str()
            .expect("taskId")
            .to_string();
        assert_eq!(created.response["result"]["task"]["status"], "working");

        // Await terminal result via tasks/result
        let res = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc": "2.0",
                    "id": 11,
                    "method": "tasks/result",
                    "params": { "taskId": task_id }
                }),
            )
            .await;
        assert_eq!(res.http_status, 200);
        assert_eq!(res.response["result"]["isError"], false);
        assert_eq!(
            res.response["result"]["_meta"][CAUSAL_TOKEN_META_KEY],
            "1:0/200"
        );

        // tasks/get and tasks/list reflect completed task
        let got = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc": "2.0",
                    "id": 12,
                    "method": "tasks/get",
                    "params": { "taskId": task_id }
                }),
            )
            .await;
        assert_eq!(got.http_status, 200);
        assert_eq!(got.response["result"]["status"], "completed");

        let listed = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({ "jsonrpc": "2.0", "id": 13, "method": "tasks/list" }),
            )
            .await;
        assert_eq!(listed.response["result"]["tasks"].as_array().unwrap().len(), 1);

        // Notifications emitted for working -> completed, scoped strictly to caller epoch, with valid RFC 3339 timestamps
        let n1 = notif_rx.recv().await.expect("working notification");
        let n2 = notif_rx.recv().await.expect("completed notification");
        assert!(n1.matches_auth(&a));
        assert!(
            !n1.matches_auth(&auth(0)),
            "stale-epoch SSE connection must not receive newer-epoch task notifications"
        );
        assert_eq!(n1.payload["method"], "notifications/tasks/status");
        assert_eq!(n1.payload["params"]["status"], "working");
        let created_at = n1.payload["params"]["createdAt"].as_str().unwrap();
        assert!(
            created_at.len() == 20 && created_at.ends_with('Z') && created_at.contains('T'),
            "expected valid RFC 3339 UTC timestamp, got {created_at}"
        );
        assert_eq!(n2.payload["params"]["status"], "completed");

        // Regression test: task completing BEFORE tasks/result is called must return immediately (send_replace)
        let pre_done = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc": "2.0",
                    "id": 19,
                    "method": "tools/call",
                    "params": {
                        "name": "desk.create_work_item",
                        "arguments": { "title": "Already finished", "priority": 1 },
                        "task": {}
                    }
                }),
            )
            .await;
        let pre_done_id = pre_done.response["result"]["task"]["taskId"]
            .as_str()
            .unwrap()
            .to_string();
        // Wait until completion notification arrives BEFORE calling tasks/result
        let _ = notif_rx.recv().await.unwrap();
        let _ = notif_rx.recv().await.unwrap();
        let immediate = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc": "2.0",
                    "id": 191,
                    "method": "tasks/result",
                    "params": { "taskId": pre_done_id }
                }),
            )
            .await;
        assert_eq!(immediate.http_status, 200);
        assert_eq!(immediate.response["result"]["isError"], false);

        // Task-augmented tools/call on is_task = false fails with -32602
        let rejected = server
            .handle_jsonrpc(
                &a,
                Some(&sid),
                json!({
                    "jsonrpc": "2.0",
                    "id": 14,
                    "method": "tools/call",
                    "params": {
                        "name": "desk.get_work_item",
                        "arguments": { "public_id": "abc" },
                        "task": {}
                    }
                }),
            )
            .await;
        assert_eq!(rejected.http_status, 400);
        assert_eq!(rejected.response["error"]["code"], -32602);

        // Other principal cannot see or read this task
        let mut other = auth(1);
        other.principal_id = PrincipalId(AxiomUuid::from_u128(99));
        let denied = server
            .handle_jsonrpc(
                &other,
                None,
                json!({
                    "jsonrpc": "2.0",
                    "id": 15,
                    "method": "tasks/get",
                    "params": { "taskId": task_id }
                }),
            )
            .await;
        assert_eq!(denied.http_status, 404);

        // Policy epoch eviction removes tasks for the principal
        server.evict_principal_below_epoch(a.principal_id, 2).await;
        let after_evict = server
            .handle_jsonrpc(
                &auth(2),
                None,
                json!({
                    "jsonrpc": "2.0",
                    "id": 16,
                    "method": "tasks/get",
                    "params": { "taskId": task_id }
                }),
            )
            .await;
        assert_eq!(after_evict.http_status, 404);

        // Cancellation test with a slow backend
        let slow_server = McpServer::new(Arc::new(SlowCancelBackend {
            gate: Arc::new(tokio::sync::Notify::new()),
        }));
        let mut slow_rx = slow_server.subscribe_task_notifications();
        let slow_created = slow_server
            .handle_jsonrpc(
                &a,
                None,
                json!({
                    "jsonrpc": "2.0",
                    "id": 20,
                    "method": "tools/call",
                    "params": {
                        "name": "desk.create_work_item",
                        "arguments": { "title": "Will cancel", "priority": 2 },
                        "task": {}
                    }
                }),
            )
            .await;
        let slow_id = slow_created.response["result"]["task"]["taskId"]
            .as_str()
            .unwrap()
            .to_string();
        let cancelled = slow_server
            .handle_jsonrpc(
                &a,
                None,
                json!({
                    "jsonrpc": "2.0",
                    "id": 21,
                    "method": "tasks/cancel",
                    "params": { "taskId": slow_id }
                }),
            )
            .await;
        assert_eq!(cancelled.http_status, 200);
        assert_eq!(cancelled.response["result"]["status"], "cancelled");

        let _ = slow_rx.recv().await.unwrap();
        let cancel_notif = slow_rx.recv().await.unwrap();
        assert_eq!(cancel_notif.payload["params"]["status"], "cancelled");

        // Cancelling an already-terminal task fails with -32602
        let cancel_again = slow_server
            .handle_jsonrpc(
                &a,
                None,
                json!({
                    "jsonrpc": "2.0",
                    "id": 22,
                    "method": "tasks/cancel",
                    "params": { "taskId": slow_id }
                }),
            )
            .await;
        assert_eq!(cancel_again.http_status, 409);
        assert_eq!(cancel_again.response["error"]["code"], -32602);
    }
}
