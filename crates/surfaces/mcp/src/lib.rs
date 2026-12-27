#![forbid(unsafe_code)]

pub mod budget;
mod tasks;
mod types;

pub use budget::{
    DEFAULT_DISCOVER_LIMIT, MAX_DISCOVER_LIMIT, MCP_BUDGET_META_KEY, McpBudgetSummary,
    PackedCoreTools, build_tools_list_result, builtin_discover_tools_schema,
    builtin_invoke_tool_schema, filter_discover_tools, pack_core_tools,
};
pub use tasks::{
    ATELIER_PREVIEW_CONTRACT_ID, builtin_atelier_preview_tool, is_atelier_authorized,
    is_atelier_staged_contract,
};
pub use types::{
    CAUSAL_TOKEN_META_KEY, McpDispatchResult, McpSession, McpTaskStatus, ScopedTaskNotification,
};
use types::{
    McpTaskRecord, extract_causal_token, extract_progress_token, jsonrpc_error, jsonrpc_ok,
    tool_error_result,
};

use pgaaf_foundation::{CausalToken, IdempotencyKey, PrincipalId};
use pgaaf_foundation::{
    AuthContext, CommandRequest, ProblemDetails, QueryRequest, SurfaceBackend,
    SurfaceEnvelope, SurfaceError, format_causal_token_header,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast};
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

        let mut reserved_tools = vec![builtin_discover_tools_schema(), builtin_invoke_tool_schema()];
        if is_atelier_authorized(&envelope) {
            reserved_tools.push(builtin_atelier_preview_tool());
        }

        let packed = pack_core_tools(&envelope, reserved_tools, MCP_CORE_TOKEN_CAP);
        let result = build_tools_list_result(&packed);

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
            let filter = args.get("query").and_then(Value::as_str).unwrap_or("");
            let schema_filter = args.get("schema").and_then(Value::as_str);
            let limit = args.get("limit").and_then(|v| {
                if let Some(n) = v.as_u64() {
                    Some(usize::try_from(n).unwrap_or(usize::MAX))
                } else {
                    v.as_i64().map(|_| 1usize)
                }
            });
            let envelope = match self.backend.discover(auth, "mcp", 3, "all").await {
                Ok(env) => env,
                Err(err) => return tool_error_result(id, session_id, &err),
            };
            let structured = filter_discover_tools(&envelope, filter, schema_filter, limit);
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
        if contract_id == ATELIER_PREVIEW_CONTRACT_ID && is_atelier_authorized(&envelope) {
            return self
                .handle_atelier_preview_call(auth, id, session_id, &inner_args, &params)
                .await;
        }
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
                    .spawn_mcp_task(
                        auth,
                        id,
                        session_id,
                        req,
                        task_spec,
                        extract_progress_token(&params),
                    )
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
}


#[cfg(test)]
mod tests;
