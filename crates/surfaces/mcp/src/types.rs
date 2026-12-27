use pgaaf_foundation::{
    AppInstanceId, AuthContext, CausalToken, DiscoveredOperation, FormaPreviewRequest,
    PrincipalId, SurfaceError, TenantId, TypeCatalog, parse_causal_token_header,
};
use serde_json::{Map, Value, json};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;

pub const CAUSAL_TOKEN_META_KEY: &str = "pgaaf.causalToken";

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
pub(crate) struct McpTaskRecord {
    pub(crate) task_id: String,
    pub(crate) contract_id: String,
    pub(crate) tenant_id: TenantId,
    pub(crate) app_instance_id: AppInstanceId,
    pub(crate) principal_id: PrincipalId,
    pub(crate) policy_epoch: i64,
    pub(crate) status: McpTaskStatus,
    pub(crate) stage: Option<&'static str>,
    pub(crate) status_message: Option<String>,
    pub(crate) created_at: String,
    pub(crate) last_updated_at: String,
    pub(crate) ttl_ms: u64,
    pub(crate) poll_interval_ms: u64,
    pub(crate) expires_at: Instant,
    pub(crate) result: Option<Value>,
    pub(crate) status_tx: watch::Sender<McpTaskStatus>,
    pub(crate) abort_handle: Option<tokio::task::AbortHandle>,
}

impl McpTaskRecord {
    pub(crate) fn owned_by(&self, auth: &AuthContext) -> bool {
        self.tenant_id == auth.tenant_id
            && self.app_instance_id == auth.app_instance_id
            && self.principal_id == auth.principal_id
            && self.policy_epoch >= auth.policy_epoch
    }

    pub(crate) fn is_expired(&self, now: Instant) -> bool {
        self.status.is_terminal() && now >= self.expires_at
    }

    pub(crate) fn scoped_notification(&self, payload: Value) -> ScopedTaskNotification {
        ScopedTaskNotification {
            tenant_id: self.tenant_id,
            app_instance_id: self.app_instance_id,
            principal_id: self.principal_id,
            policy_epoch: self.policy_epoch,
            payload,
        }
    }

    pub(crate) fn to_wire_json(&self) -> Value {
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
        let mut meta = Map::new();
        meta.insert(
            "pgaaf.contractId".into(),
            Value::String(self.contract_id.clone()),
        );
        meta.insert("pgaaf.policyEpoch".into(), json!(self.policy_epoch));
        if let Some(stage) = self.stage {
            meta.insert("pgaaf.stage".into(), Value::String(stage.into()));
        }
        obj.insert("_meta".into(), Value::Object(meta));
        Value::Object(obj)
    }
}

pub(crate) fn task_status_notification(task: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/tasks/status",
        "params": task
    })
}

pub(crate) fn progress_notification(
    token: &Value,
    progress: u64,
    total: u64,
    message: &str,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/progress",
        "params": {
            "progressToken": token,
            "progress": progress,
            "total": total,
            "message": message
        }
    })
}

pub(crate) fn extract_progress_token(params: &Value) -> Option<Value> {
    params
        .get("_meta")
        .and_then(|m| m.get("progressToken"))
        .filter(|v| !v.is_null())
        .cloned()
}

pub(crate) fn parse_forma_preview_request(args: &Value) -> Result<FormaPreviewRequest, String> {
    let manifest_toml = args
        .get("manifest_toml")
        .and_then(Value::as_str)
        .ok_or_else(|| "atelier.preview_revision requires string arguments.manifest_toml".to_string())?
        .to_string();
    let models_toml = args
        .get("models_toml")
        .and_then(Value::as_str)
        .ok_or_else(|| "atelier.preview_revision requires string arguments.models_toml".to_string())?
        .to_string();
    let expected_sha256 = args
        .get("expected_sha256")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok(FormaPreviewRequest {
        manifest_toml,
        models_toml,
        expected_sha256,
    })
}

/// Formats the current UTC wall clock as an RFC 3339 / ISO 8601 timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
pub(crate) fn iso_utc_now() -> String {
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

pub(crate) fn operation_to_mcp_tool(op: &DiscoveredOperation, catalog: &TypeCatalog) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for spec in &op.arg_specs {
        let schema = if let Some(elem) = spec.type_ref.trim().strip_suffix("[]") {
            if catalog.contains(elem) {
                json!({ "type": "array", "items": { "$ref": format!("#/$defs/{elem}") } })
            } else {
                catalog.to_json_schema(&spec.type_ref)
            }
        } else if catalog.contains(&spec.type_ref) {
            json!({ "$ref": format!("#/$defs/{}", spec.type_ref.trim()) })
        } else {
            catalog.to_json_schema(&spec.type_ref)
        };
        properties.insert(spec.name.clone(), schema);
        if spec.name != "idempotency_key" && spec.required {
            required.push(Value::String(spec.name.clone()));
        }
    }

    let mut input_schema = Map::new();
    input_schema.insert("type".into(), json!("object"));
    input_schema.insert("properties".into(), Value::Object(properties));
    input_schema.insert("required".into(), Value::Array(required));
    let defs = catalog.defs_for_operations(std::slice::from_ref(op));
    if !defs.is_empty() {
        input_schema.insert("$defs".into(), Value::Object(defs));
    }

    let mut tool = json!({
        "name": op.contract_id,
        "description": op.summary,
        "inputSchema": Value::Object(input_schema),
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

pub(crate) fn extract_causal_token(params: &Value, args: &Value) -> Result<Option<CausalToken>, String> {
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

pub(crate) fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

pub(crate) fn jsonrpc_error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

pub(crate) fn tool_error_result(id: Value, session_id: Option<&str>, err: &SurfaceError) -> McpDispatchResult {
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
        http_status: if err.problem.status == 503 { 503 } else { 200 },
    }
}

