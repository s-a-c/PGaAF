#![forbid(unsafe_code)]

use pgaaf_core_axioms::{AppInstanceId, CausalToken, IdempotencyKey, PrincipalId, TenantId};
use pgaaf_foundation::{
    AuthContext, CommandRequest, DiscoveredOperation, ProblemDetails, QueryRequest, SurfaceBackend,
    SurfaceEnvelope, SurfaceError, estimate_mcp_tokens, format_causal_token_header,
    parse_causal_token_header,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use uuid::Uuid;

pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";
pub const MCP_CORE_TOKEN_CAP: usize = 4_000;
pub const CAUSAL_TOKEN_META_KEY: &str = "pgaaf.causalToken";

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

/// Lean pure-Rust MCP 2026-07-28 JSON-RPC 2.0 surface over `SurfaceBackend` (`0517` q1).
pub struct McpServer {
    backend: Arc<dyn SurfaceBackend>,
    sessions: RwLock<HashMap<String, McpSession>>,
}

impl McpServer {
    pub fn new(backend: Arc<dyn SurfaceBackend>) -> Self {
        Self {
            backend,
            sessions: RwLock::new(HashMap::new()),
        }
    }

    /// Evicts every active MCP session for `principal_id` whose `policy_epoch < min_epoch`.
    pub async fn evict_principal_below_epoch(
        &self,
        principal_id: PrincipalId,
        min_epoch: i64,
    ) -> usize {
        let mut guard = self.sessions.write().await;
        let before = guard.len();
        guard.retain(|_, s| !(s.principal_id == principal_id && s.policy_epoch < min_epoch));
        before.saturating_sub(guard.len())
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
                            "resources": { "listChanged": true }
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
                contract_id,
                idempotency_key: IdempotencyKey(idem_key),
                payload,
            };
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
    use pgaaf_core_axioms::{PgLsn, Uuid as AxiomUuid};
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
}
