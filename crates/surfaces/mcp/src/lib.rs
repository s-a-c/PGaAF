#![forbid(unsafe_code)]

mod types;

pub use types::{
    CAUSAL_TOKEN_META_KEY, McpDispatchResult, McpSession, McpTaskStatus, ScopedTaskNotification,
};
use types::{
    McpTaskRecord, extract_causal_token, iso_utc_now, jsonrpc_error, jsonrpc_ok,
    operation_to_mcp_tool, task_status_notification, tool_error_result,
};

use pgaaf_foundation::{CausalToken, IdempotencyKey, PrincipalId};
use pgaaf_foundation::{
    AuthContext, CommandRequest, ProblemDetails, QueryRequest, SurfaceBackend,
    SurfaceEnvelope, SurfaceError, estimate_mcp_tokens, format_causal_token_header,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{RwLock, broadcast, watch};
use uuid::Uuid;

pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";
pub const MCP_CORE_TOKEN_CAP: usize = 4_000;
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
            .map(|op| operation_to_mcp_tool(op, &envelope.type_catalog))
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
                .map(|op| operation_to_mcp_tool(op, &envelope.type_catalog))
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


#[cfg(test)]
mod tests;
