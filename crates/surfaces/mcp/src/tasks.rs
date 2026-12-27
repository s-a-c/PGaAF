#![forbid(unsafe_code)]

use crate::types::{
    CAUSAL_TOKEN_META_KEY, McpDispatchResult, McpTaskRecord, McpTaskStatus,
    extract_progress_token, iso_utc_now, jsonrpc_error, jsonrpc_ok, parse_forma_preview_request,
    progress_notification, task_status_notification, tool_error_result,
};
use crate::{
    DEFAULT_TASK_POLL_INTERVAL_MS, DEFAULT_TASK_TTL_MS, MAX_TASK_TTL_MS, McpServer,
};
use pgaaf_foundation::{
    AuthContext, CommandRequest, DiscoveryEnvelope, FormaPreviewRequest, FormaPreviewResult,
    PrincipalId, SurfaceBackend, SurfaceError, format_causal_token_header,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{RwLock, broadcast, watch};
use uuid::Uuid;

pub const ATELIER_PREVIEW_CONTRACT_ID: &str = "atelier.preview_revision";

const STAGE_QUEUED: &str = "queued";
const STAGE_VALIDATING_IR: &str = "validating_ir";
const STAGE_COMPILING_SQL: &str = "compiling_sql";
const STAGE_COMMITTING: &str = "committing";
const STAGE_COMPLETED: &str = "completed";
const STAGE_FAILED: &str = "failed";
const STAGE_CANCELLED: &str = "cancelled";

/// Built-in task-capable MCP tool schema for in-memory Forma TOML preview (`ADR-092`).
pub fn builtin_atelier_preview_tool() -> Value {
    json!({
        "name": ATELIER_PREVIEW_CONTRACT_ID,
        "description": "Validate and lint a Forma TOML revision in memory without committing.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "manifest_toml": { "type": "string" },
                "models_toml": { "type": "string" },
                "expected_sha256": { "type": "string" }
            },
            "required": ["manifest_toml", "models_toml"]
        },
        "annotations": {
            "readOnlyHint": true,
            "idempotentHint": true
        },
        "execution": {
            "taskSupport": "optional"
        }
    })
}

/// Returns `true` when the caller's discovery envelope authorizes any `atelier` operation.
pub fn is_atelier_authorized(envelope: &DiscoveryEnvelope) -> bool {
    envelope.operations.iter().any(|op| op.schema == "atelier")
}

/// Returns `true` for Atelier contracts that emit staged build notifications (`ADR-092`).
pub fn is_atelier_staged_contract(contract_id: &str) -> bool {
    matches!(
        contract_id,
        "atelier.register_revision" | ATELIER_PREVIEW_CONTRACT_ID
    )
}

#[derive(Clone)]
struct TaskEventContext {
    tasks: Arc<RwLock<HashMap<String, McpTaskRecord>>>,
    sessions: Arc<RwLock<HashMap<String, crate::McpSession>>>,
    tx: broadcast::Sender<crate::ScopedTaskNotification>,
    task_id: String,
    session_id: Option<String>,
    progress_token: Option<Value>,
}

impl TaskEventContext {
    async fn emit_stage(&self, stage: &'static str, message: &str, progress: u64, total: u64) -> bool {
        let mut guard = self.tasks.write().await;
        let Some(rec) = guard.get_mut(&self.task_id) else {
            return false;
        };
        if rec.status.is_terminal() {
            return false;
        }
        rec.stage = Some(stage);
        rec.status_message = Some(message.to_string());
        rec.last_updated_at = iso_utc_now();
        rec.expires_at = Instant::now() + Duration::from_millis(rec.ttl_ms);
        let wire = rec.to_wire_json();
        let scoped_status = rec.scoped_notification(task_status_notification(&wire));
        let scoped_progress = self.progress_token.as_ref().map(|tok| {
            rec.scoped_notification(progress_notification(tok, progress, total, message))
        });
        drop(guard);
        let _ = self.tx.send(scoped_status);
        if let Some(prog) = scoped_progress {
            let _ = self.tx.send(prog);
        }
        true
    }

    async fn finish_ok(&self, stage: Option<&'static str>, message: String, result: Value, progress: Option<(u64, u64)>) {
        self.finish_terminal(McpTaskStatus::Completed, stage, message, result, progress)
            .await;
    }

    async fn finish_failed(&self, stage: Option<&'static str>, message: String, result: Value, progress: Option<(u64, u64)>) {
        self.finish_terminal(McpTaskStatus::Failed, stage, message, result, progress)
            .await;
    }

    async fn finish_terminal(
        &self,
        status: McpTaskStatus,
        stage: Option<&'static str>,
        message: String,
        result: Value,
        progress: Option<(u64, u64)>,
    ) {
        let mut guard = self.tasks.write().await;
        let Some(rec) = guard.get_mut(&self.task_id) else {
            return;
        };
        if rec.status.is_terminal() {
            return;
        }
        rec.last_updated_at = iso_utc_now();
        rec.expires_at = Instant::now() + Duration::from_millis(rec.ttl_ms);
        rec.abort_handle = None;
        rec.status = status;
        if stage.is_some() {
            rec.stage = stage;
        }
        rec.status_message = Some(message.clone());
        rec.result = Some(result);
        let updated_wire = rec.to_wire_json();
        let scoped_status = rec.scoped_notification(task_status_notification(&updated_wire));
        let scoped_progress = match (self.progress_token.as_ref(), progress) {
            (Some(tok), Some((cur, total))) => {
                Some(rec.scoped_notification(progress_notification(tok, cur, total, &message)))
            }
            _ => None,
        };
        rec.status_tx.send_replace(status);
        drop(guard);
        let _ = self.tx.send(scoped_status);
        if let Some(prog) = scoped_progress {
            let _ = self.tx.send(prog);
        }
    }

    async fn is_cancelled(&self) -> bool {
        let guard = self.tasks.read().await;
        match guard.get(&self.task_id) {
            Some(rec) => rec.status.is_terminal(),
            None => true,
        }
    }

    async fn record_causal_token(&self, token: pgaaf_foundation::CausalToken) {
        if let Some(sid) = self.session_id.as_deref()
            && let Some(sess) = self.sessions.write().await.get_mut(sid)
        {
            sess.causal_token = Some(token);
        }
    }
}

fn build_task_record(
    auth: &AuthContext,
    task_id: String,
    contract_id: String,
    task_spec: &Value,
    stage: Option<&'static str>,
    status_message: String,
) -> McpTaskRecord {
    let now = iso_utc_now();
    let ttl_ms = task_spec
        .get("ttl")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_TASK_TTL_MS)
        .clamp(1_000, MAX_TASK_TTL_MS);
    let (status_tx, _) = watch::channel(McpTaskStatus::Working);
    McpTaskRecord {
        task_id,
        contract_id,
        tenant_id: auth.tenant_id,
        app_instance_id: auth.app_instance_id,
        principal_id: auth.principal_id,
        policy_epoch: auth.policy_epoch,
        status: McpTaskStatus::Working,
        stage,
        status_message: Some(status_message),
        created_at: now.clone(),
        last_updated_at: now,
        ttl_ms,
        poll_interval_ms: DEFAULT_TASK_POLL_INTERVAL_MS,
        expires_at: Instant::now() + Duration::from_millis(ttl_ms),
        result: None,
        status_tx,
        abort_handle: None,
    }
}

fn format_preview_failure_message(preview: &FormaPreviewResult) -> String {
    if preview.diagnostics.is_empty() {
        "Forma IR validation failed".to_string()
    } else {
        preview.diagnostics.join("; ")
    }
}

fn preview_tool_result(preview: &FormaPreviewResult) -> Value {
    let body = serde_json::to_value(preview).unwrap_or_else(|_| json!({ "valid": preview.valid }));
    json!({
        "content": [{ "type": "text", "text": body.to_string() }],
        "structuredContent": body,
        "isError": !preview.valid
    })
}

fn error_tool_result(err: &SurfaceError) -> Value {
    json!({
        "content": [{ "type": "text", "text": err.problem.detail }],
        "structuredContent": err.problem,
        "isError": err.problem.mcp_is_error
    })
}

async fn execute_plain_command_task(
    backend: Arc<dyn SurfaceBackend>,
    auth: AuthContext,
    req: CommandRequest,
    ctx: TaskEventContext,
) {
    let contract_id = req.contract_id.clone();
    match backend.execute_command(&auth, req).await {
        Ok(res) => {
            ctx.record_causal_token(res.causal_token).await;
            let token_str = format_causal_token_header(res.causal_token);
            let result = json!({
                "content": [{ "type": "text", "text": res.payload.to_string() }],
                "structuredContent": res.payload,
                "isError": false,
                "_meta": { CAUSAL_TOKEN_META_KEY: token_str, "pgaaf.policyEpoch": res.policy_epoch }
            });
            ctx.finish_ok(None, format!("Completed {contract_id}"), result, None).await;
        }
        Err(err) => {
            ctx.finish_failed(None, err.problem.detail.clone(), error_tool_result(&err), None)
                .await;
        }
    }
}

async fn execute_register_revision_staged(
    backend: Arc<dyn SurfaceBackend>,
    auth: AuthContext,
    req: CommandRequest,
    ctx: TaskEventContext,
) {
    const TOTAL: u64 = 4;
    if !ctx
        .emit_stage(STAGE_VALIDATING_IR, "Validating Forma IR", 1, TOTAL)
        .await
    {
        return;
    }
    tokio::task::yield_now().await;
    if ctx.is_cancelled().await {
        return;
    }

    if let Ok(preview_req) = parse_forma_preview_request(&req.payload) {
        match backend.preview_forma_revision(&auth, preview_req).await {
            Ok(preview) if !preview.valid => {
                let msg = format_preview_failure_message(&preview);
                ctx.finish_failed(
                    Some(STAGE_FAILED),
                    msg,
                    preview_tool_result(&preview),
                    Some((TOTAL, TOTAL)),
                )
                .await;
                return;
            }
            Ok(_) => {}
            Err(err) if err.problem.status == 404 => {}
            Err(err) => {
                ctx.finish_failed(
                    Some(STAGE_FAILED),
                    err.problem.detail.clone(),
                    error_tool_result(&err),
                    Some((TOTAL, TOTAL)),
                )
                .await;
                return;
            }
        }
        if ctx.is_cancelled().await {
            return;
        }
    }

    if !ctx
        .emit_stage(STAGE_COMPILING_SQL, "Compiling SQL units", 2, TOTAL)
        .await
    {
        return;
    }
    tokio::task::yield_now().await;
    if ctx.is_cancelled().await {
        return;
    }

    if !ctx
        .emit_stage(STAGE_COMMITTING, "Committing revision", 3, TOTAL)
        .await
    {
        return;
    }
    let contract_id = req.contract_id.clone();
    match backend.execute_command(&auth, req).await {
        Ok(res) => {
            ctx.record_causal_token(res.causal_token).await;
            let token_str = format_causal_token_header(res.causal_token);
            let result = json!({
                "content": [{ "type": "text", "text": res.payload.to_string() }],
                "structuredContent": res.payload,
                "isError": false,
                "_meta": {
                    CAUSAL_TOKEN_META_KEY: token_str,
                    "pgaaf.policyEpoch": res.policy_epoch
                }
            });
            ctx.finish_ok(
                Some(STAGE_COMPLETED),
                format!("Completed {contract_id}"),
                result,
                Some((TOTAL, TOTAL)),
            )
            .await;
        }
        Err(err) => {
            ctx.finish_failed(
                Some(STAGE_FAILED),
                err.problem.detail.clone(),
                error_tool_result(&err),
                Some((TOTAL, TOTAL)),
            )
            .await;
        }
    }
}

async fn execute_preview_revision_staged(
    backend: Arc<dyn SurfaceBackend>,
    auth: AuthContext,
    req: FormaPreviewRequest,
    ctx: TaskEventContext,
) {
    const TOTAL: u64 = 3;
    if !ctx
        .emit_stage(STAGE_VALIDATING_IR, "Validating Forma IR", 1, TOTAL)
        .await
    {
        return;
    }
    tokio::task::yield_now().await;
    if ctx.is_cancelled().await {
        return;
    }

    let preview = match backend.preview_forma_revision(&auth, req).await {
        Ok(res) => res,
        Err(err) => {
            ctx.finish_failed(
                Some(STAGE_FAILED),
                err.problem.detail.clone(),
                error_tool_result(&err),
                Some((TOTAL, TOTAL)),
            )
            .await;
            return;
        }
    };
    if ctx.is_cancelled().await {
        return;
    }

    let compile_msg = format!("Compiled {} SQL unit(s)", preview.compiled_sql_units);
    if !ctx
        .emit_stage(STAGE_COMPILING_SQL, &compile_msg, 2, TOTAL)
        .await
    {
        return;
    }
    tokio::task::yield_now().await;
    if ctx.is_cancelled().await {
        return;
    }

    if preview.valid {
        ctx.finish_ok(
            Some(STAGE_COMPLETED),
            format!("Completed {ATELIER_PREVIEW_CONTRACT_ID}"),
            preview_tool_result(&preview),
            Some((TOTAL, TOTAL)),
        )
        .await;
    } else {
        let msg = format_preview_failure_message(&preview);
        ctx.finish_failed(
            Some(STAGE_FAILED),
            msg,
            preview_tool_result(&preview),
            Some((TOTAL, TOTAL)),
        )
        .await;
    }
}

impl McpServer {
    pub(crate) async fn prune_expired_tasks(&self) {
        let now = Instant::now();
        let mut guard = self.tasks.write().await;
        guard.retain(|_, rec| !rec.is_expired(now));
    }

    /// Evicts active MCP sessions and cancels/removes tasks for `principal_id` whose `policy_epoch < min_epoch`.
    /// Passing wildcard `PrincipalId(Uuid::nil())` evicts all sessions and cancels all active tasks.
    pub async fn evict_principal_below_epoch(
        &self,
        principal_id: PrincipalId,
        min_epoch: i64,
    ) -> usize {
        let is_wildcard = principal_id.0.is_nil();
        let evicted_sessions = {
            let mut guard = self.sessions.write().await;
            let before = guard.len();
            guard.retain(|_, s| {
                !(is_wildcard || (s.principal_id == principal_id && s.policy_epoch < min_epoch))
            });
            before.saturating_sub(guard.len())
        };
        let mut tasks = self.tasks.write().await;
        tasks.retain(|_, task| {
            let should_evict = is_wildcard
                || (task.principal_id == principal_id && task.policy_epoch < min_epoch);
            if should_evict {
                if let Some(handle) = task.abort_handle.take() {
                    handle.abort();
                }
                task.status = McpTaskStatus::Cancelled;
                if task.stage.is_some() {
                    task.stage = Some(STAGE_CANCELLED);
                }
                task.status_tx.send_replace(McpTaskStatus::Cancelled);
            }
            !should_evict
        });
        let _ = self.policy_evictions.send((principal_id, min_epoch));
        evicted_sessions
    }

    /// Handles synchronous or task-augmented `tools/call` for `atelier.preview_revision`.
    pub(crate) async fn handle_atelier_preview_call(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        args: &Value,
        params: &Value,
    ) -> McpDispatchResult {
        let preview_req = match parse_forma_preview_request(args) {
            Ok(req) => req,
            Err(msg) => {
                return McpDispatchResult {
                    response: jsonrpc_error(id, -32602, msg),
                    session_id: session_id.map(str::to_string),
                    http_status: 400,
                };
            }
        };

        if let Some(task_spec) = params.get("task") {
            return self
                .spawn_atelier_preview_task(
                    auth,
                    id,
                    session_id,
                    preview_req,
                    task_spec,
                    extract_progress_token(params),
                )
                .await;
        }

        match self.backend.preview_forma_revision(auth, preview_req).await {
            Ok(preview) => McpDispatchResult {
                response: jsonrpc_ok(id, preview_tool_result(&preview)),
                session_id: session_id.map(str::to_string),
                http_status: 200,
            },
            Err(err) => tool_error_result(id, session_id, &err),
        }
    }

    pub(crate) async fn spawn_mcp_task(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        req: CommandRequest,
        task_spec: &Value,
        progress_token: Option<Value>,
    ) -> McpDispatchResult {
        self.prune_expired_tasks().await;
        let contract_id = req.contract_id.clone();
        let is_staged = is_atelier_staged_contract(&contract_id);
        let init_stage = is_staged.then_some(STAGE_QUEUED);
        let init_msg = if is_staged {
            format!("Queued {contract_id}")
        } else {
            format!("Executing {contract_id}")
        };
        let (task_id, wire, ctx) = self
            .create_and_publish_task(
                auth,
                contract_id.clone(),
                session_id,
                task_spec,
                init_stage,
                init_msg,
                progress_token,
                is_staged.then_some(4),
            )
            .await;

        let backend = Arc::clone(&self.backend);
        let auth_owned = auth.clone();
        let join = if is_staged {
            tokio::spawn(execute_register_revision_staged(backend, auth_owned, req, ctx))
        } else {
            tokio::spawn(execute_plain_command_task(backend, auth_owned, req, ctx))
        };
        self.attach_abort_handle(&task_id, join.abort_handle()).await;
        McpDispatchResult {
            response: jsonrpc_ok(id, json!({ "task": wire })),
            session_id: session_id.map(str::to_string),
            http_status: 200,
        }
    }

    async fn spawn_atelier_preview_task(
        &self,
        auth: &AuthContext,
        id: Value,
        session_id: Option<&str>,
        req: FormaPreviewRequest,
        task_spec: &Value,
        progress_token: Option<Value>,
    ) -> McpDispatchResult {
        self.prune_expired_tasks().await;
        let (task_id, wire, ctx) = self
            .create_and_publish_task(
                auth,
                ATELIER_PREVIEW_CONTRACT_ID.to_string(),
                session_id,
                task_spec,
                Some(STAGE_QUEUED),
                format!("Queued {ATELIER_PREVIEW_CONTRACT_ID}"),
                progress_token,
                Some(3),
            )
            .await;
        let join = tokio::spawn(execute_preview_revision_staged(
            Arc::clone(&self.backend),
            auth.clone(),
            req,
            ctx,
        ));
        self.attach_abort_handle(&task_id, join.abort_handle()).await;
        McpDispatchResult {
            response: jsonrpc_ok(id, json!({ "task": wire })),
            session_id: session_id.map(str::to_string),
            http_status: 200,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_and_publish_task(
        &self,
        auth: &AuthContext,
        contract_id: String,
        session_id: Option<&str>,
        task_spec: &Value,
        init_stage: Option<&'static str>,
        init_msg: String,
        progress_token: Option<Value>,
        progress_total: Option<u64>,
    ) -> (String, Value, TaskEventContext) {
        let task_id = Uuid::now_v7().to_string();
        let record = build_task_record(
            auth,
            task_id.clone(),
            contract_id,
            task_spec,
            init_stage,
            init_msg.clone(),
        );
        let wire = record.to_wire_json();
        let init_notif = record.scoped_notification(task_status_notification(&wire));
        let init_progress = match (progress_token.as_ref(), progress_total) {
            (Some(tok), Some(total)) => {
                Some(record.scoped_notification(progress_notification(tok, 0, total, &init_msg)))
            }
            _ => None,
        };
        self.tasks.write().await.insert(task_id.clone(), record);
        let _ = self.task_notifications.send(init_notif);
        if let Some(prog) = init_progress {
            let _ = self.task_notifications.send(prog);
        }
        let ctx = TaskEventContext {
            tasks: Arc::clone(&self.tasks),
            sessions: Arc::clone(&self.sessions),
            tx: self.task_notifications.clone(),
            task_id: task_id.clone(),
            session_id: session_id.map(str::to_string),
            progress_token,
        };
        (task_id, wire, ctx)
    }

    async fn attach_abort_handle(&self, task_id: &str, handle: tokio::task::AbortHandle) {
        let mut guard = self.tasks.write().await;
        if let Some(rec) = guard.get_mut(task_id)
            && !rec.status.is_terminal()
        {
            rec.abort_handle = Some(handle);
        }
    }

    pub(crate) async fn handle_tasks_get(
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

    pub(crate) async fn handle_tasks_list(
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

    pub(crate) async fn handle_tasks_result(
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
                return task_terminal_response(id, session_id, task_id, rec);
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
            Some(rec) => task_terminal_response(id, session_id, task_id, rec),
            None => McpDispatchResult {
                response: jsonrpc_error(id, -32602, format!("Task not found: {task_id}")),
                session_id: session_id.map(str::to_string),
                http_status: 404,
            },
        }
    }

    pub(crate) async fn handle_tasks_cancel(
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
            if rec.stage.is_some() {
                rec.stage = Some(STAGE_CANCELLED);
            }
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

fn task_terminal_response(
    id: Value,
    session_id: Option<&str>,
    task_id: &str,
    rec: &McpTaskRecord,
) -> McpDispatchResult {
    match rec.status {
        McpTaskStatus::Cancelled => McpDispatchResult {
            response: jsonrpc_error(id, -32000, format!("Task {task_id} was cancelled")),
            session_id: session_id.map(str::to_string),
            http_status: 409,
        },
        McpTaskStatus::Completed | McpTaskStatus::Failed => McpDispatchResult {
            response: jsonrpc_ok(id, rec.result.clone().unwrap_or_else(|| json!({}))),
            session_id: session_id.map(str::to_string),
            http_status: 200,
        },
        McpTaskStatus::Working => McpDispatchResult {
            response: jsonrpc_error(id, -32000, format!("Task {task_id} did not complete")),
            session_id: session_id.map(str::to_string),
            http_status: 500,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use pgaaf_foundation::{
        AppInstanceId, CausalToken, CommandResponse, DiscoveredOperation, EventNotification,
        PgLsn, QueryRequest, QueryResponse, TenantId, TypeCatalog, Uuid as AxiomUuid,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    struct AtelierTestBackend {
        preview_valid: bool,
        preview_unsupported: bool,
        committed: Arc<AtomicBool>,
    }

    #[async_trait]
    impl SurfaceBackend for AtelierTestBackend {
        async fn discover(
            &self,
            _auth: &AuthContext,
            surface: &str,
            _major: i32,
            _tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            Ok(DiscoveryEnvelope {
                schema_version: "3.3".into(),
                surface: surface.into(),
                policy_epoch: 1,
                operations: vec![DiscoveredOperation {
                    contract_id: "atelier.register_revision".into(),
                    schema: "atelier".into(),
                    proc: "register_revision".into(),
                    primitive: "command".into(),
                    summary: "Register Atelier revision".into(),
                    args: "p_manifest_toml text, p_models_toml text".into(),
                    arg_specs: vec![],
                    returns: "runtime.strict_command_receipt_v1".into(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: true,
                    mcp_tier: "core".into(),
                }],
                type_catalog: TypeCatalog::default(),
                error_catalog: vec![],
            })
        }

        async fn execute_command(
            &self,
            _auth: &AuthContext,
            req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            self.committed.store(true, Ordering::SeqCst);
            Ok(CommandResponse {
                payload: json!({ "contract_id": req.contract_id, "committed": true }),
                causal_token: CausalToken {
                    timeline_id: 1,
                    lsn: PgLsn::parse("0/300").unwrap(),
                },
                replayed: false,
                policy_epoch: 1,
            })
        }

        async fn execute_query(
            &self,
            _auth: &AuthContext,
            _req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            Ok(QueryResponse {
                payload: json!({}),
                causal_token: None,
                policy_epoch: 1,
                read_route: "primary".into(),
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

        async fn preview_forma_revision(
            &self,
            _auth: &AuthContext,
            _req: FormaPreviewRequest,
        ) -> Result<FormaPreviewResult, SurfaceError> {
            if self.preview_unsupported {
                return Err(SurfaceError::not_found("not enabled", "forma-preview"));
            }
            Ok(FormaPreviewResult {
                valid: self.preview_valid,
                forma_ir_sha256: self.preview_valid.then(|| "deadbeef".to_string()),
                compiled_sql_units: if self.preview_valid { 2 } else { 0 },
                diagnostics: if self.preview_valid {
                    vec![]
                } else {
                    vec!["invalid model".into()]
                },
            })
        }
    }

    fn test_auth(id_seed: u128, epoch: i64) -> AuthContext {
        AuthContext {
            tenant_id: TenantId(AxiomUuid::from_u128(1)),
            app_instance_id: AppInstanceId(AxiomUuid::from_u128(2)),
            principal_id: PrincipalId(AxiomUuid::from_u128(id_seed)),
            roles: vec!["atelier_builder".into()],
            policy_epoch: epoch,
            traceparent: None,
        }
    }

    fn collect_stages(rx: &mut broadcast::Receiver<crate::ScopedTaskNotification>) -> Vec<String> {
        let mut stages = Vec::new();
        while let Ok(notif) = rx.try_recv() {
            if notif.payload["method"] == "notifications/tasks/status" {
                stages.push(notif.payload["params"]["_meta"]["pgaaf.stage"].as_str().unwrap().to_string());
            }
        }
        stages
    }

    #[tokio::test]
    async fn atelier_register_revision_emits_stages_and_progress_tokens() {
        let committed = Arc::new(AtomicBool::new(false));
        let server = McpServer::new(Arc::new(AtelierTestBackend {
            preview_valid: true, preview_unsupported: false, committed: Arc::clone(&committed),
        }));
        let mut rx = server.subscribe_task_notifications();
        let a = test_auth(10, 1);
        let created = server
            .handle_jsonrpc(&a, None, json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {
                    "name": "atelier.register_revision",
                    "arguments": { "manifest_toml": "schema = \"sample\"\n", "models_toml": "" },
                    "task": { "ttl": 30000 },
                    "_meta": { "progressToken": "tok-reg-1" }
                }
            }))
            .await;
        assert_eq!(created.http_status, 200);
        let task_id = created.response["result"]["task"]["taskId"].as_str().unwrap().to_string();
        let result = server.handle_tasks_result(&a, json!(2), None, json!({ "taskId": task_id })).await;
        assert_eq!(result.http_status, 200);
        assert_eq!(result.response["result"]["isError"], false);
        assert!(committed.load(Ordering::SeqCst));

        let (mut stages, mut progresses) = (Vec::new(), Vec::new());
        while let Ok(notif) = rx.try_recv() {
            match notif.payload["method"].as_str() {
                Some("notifications/tasks/status") => stages.push(
                    notif.payload["params"]["_meta"]["pgaaf.stage"].as_str().unwrap().to_string(),
                ),
                Some("notifications/progress") => {
                    assert_eq!(notif.payload["params"]["progressToken"], "tok-reg-1");
                    assert_eq!(notif.payload["params"]["total"], 4);
                    progresses.push(notif.payload["params"]["progress"].as_u64().unwrap());
                }
                other => panic!("unexpected notification method: {other:?}"),
            }
        }
        assert_eq!(stages, vec!["queued", "validating_ir", "compiling_sql", "committing", "completed"]);
        assert_eq!(progresses, vec![0, 1, 2, 3, 4]);
    }

    #[tokio::test]
    async fn atelier_register_revision_ignores_404_preview_unsupported() {
        let committed = Arc::new(AtomicBool::new(false));
        let server = McpServer::new(Arc::new(AtelierTestBackend {
            preview_valid: false, preview_unsupported: true, committed: Arc::clone(&committed),
        }));
        let a = test_auth(11, 1);
        let created = server
            .handle_jsonrpc(&a, None, json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {
                    "name": "atelier.register_revision",
                    "arguments": { "manifest_toml": "a", "models_toml": "b" },
                    "task": {}
                }
            }))
            .await;
        let task_id = created.response["result"]["task"]["taskId"].as_str().unwrap().to_string();
        let res = server.handle_tasks_result(&a, json!(2), None, json!({ "taskId": task_id })).await;
        assert_eq!(res.http_status, 200);
        assert_eq!(res.response["result"]["isError"], false);
        assert!(committed.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn atelier_preview_revision_skips_commit_and_reports_invalid_failure() {
        let committed = Arc::new(AtomicBool::new(false));
        let server = McpServer::new(Arc::new(AtelierTestBackend {
            preview_valid: true, preview_unsupported: false, committed: Arc::clone(&committed),
        }));
        let mut rx = server.subscribe_task_notifications();
        let a = test_auth(12, 1);
        let tool = builtin_atelier_preview_tool();
        assert_eq!(tool["name"], ATELIER_PREVIEW_CONTRACT_ID);
        assert_eq!(tool["execution"]["taskSupport"], "optional");

        let created = server
            .handle_atelier_preview_call(
                &a, json!(1), None,
                &json!({ "manifest_toml": "m", "models_toml": "d" }),
                &json!({ "task": {}, "_meta": { "progressToken": "tok-prev" } }),
            )
            .await;
        assert_eq!(created.http_status, 200);
        let task_id = created.response["result"]["task"]["taskId"].as_str().unwrap().to_string();
        let res = server.handle_tasks_result(&a, json!(2), None, json!({ "taskId": task_id })).await;
        assert_eq!(res.http_status, 200);
        assert_eq!(res.response["result"]["isError"], false);
        assert!(!committed.load(Ordering::SeqCst));
        assert_eq!(collect_stages(&mut rx), vec!["queued", "validating_ir", "compiling_sql", "completed"]);

        let invalid_server = McpServer::new(Arc::new(AtelierTestBackend {
            preview_valid: false, preview_unsupported: false, committed: Arc::clone(&committed),
        }));
        let mut irx = invalid_server.subscribe_task_notifications();
        let icreated = invalid_server
            .handle_atelier_preview_call(
                &a, json!(3), None,
                &json!({ "manifest_toml": "m", "models_toml": "bad" }),
                &json!({ "task": {} }),
            )
            .await;
        let itask_id = icreated.response["result"]["task"]["taskId"].as_str().unwrap().to_string();
        let ires = invalid_server.handle_tasks_result(&a, json!(4), None, json!({ "taskId": itask_id })).await;
        assert_eq!(ires.http_status, 200);
        assert_eq!(ires.response["result"]["isError"], true);
        assert!(!committed.load(Ordering::SeqCst));
        assert_eq!(collect_stages(&mut irx), vec!["queued", "validating_ir", "compiling_sql", "failed"]);
    }

    #[tokio::test]
    async fn atelier_register_revision_cancel_before_commit_prevents_execute_command() {
        let committed = Arc::new(AtomicBool::new(false));
        let server = McpServer::new(Arc::new(AtelierTestBackend {
            preview_valid: true, preview_unsupported: false, committed: Arc::clone(&committed),
        }));
        let a = test_auth(13, 1);
        let created = server
            .handle_jsonrpc(&a, None, json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {
                    "name": "atelier.register_revision",
                    "arguments": { "manifest_toml": "m", "models_toml": "d" },
                    "task": {}
                }
            }))
            .await;
        let task_id = created.response["result"]["task"]["taskId"].as_str().unwrap().to_string();
        let cancelled = server.handle_tasks_cancel(&a, json!(2), None, json!({ "taskId": task_id })).await;
        assert_eq!(cancelled.http_status, 200);
        assert_eq!(cancelled.response["result"]["status"], "cancelled");
        assert_eq!(cancelled.response["result"]["_meta"]["pgaaf.stage"], "cancelled");
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        assert!(!committed.load(Ordering::SeqCst), "cancel before commit must prevent execute_command");
    }

    #[tokio::test]
    async fn wildcard_nil_principal_evicts_all_sessions_and_tasks() {
        let server = McpServer::new(Arc::new(AtelierTestBackend {
            preview_valid: true, preview_unsupported: false, committed: Arc::new(AtomicBool::new(false)),
        }));
        let (a1, a2) = (test_auth(21, 5), test_auth(22, i64::MAX));
        let s1 = server.handle_jsonrpc(&a1, None, json!({"jsonrpc":"2.0","id":1,"method":"initialize"})).await.session_id.unwrap();
        let s2 = server.handle_jsonrpc(&a2, None, json!({"jsonrpc":"2.0","id":2,"method":"initialize"})).await.session_id.unwrap();
        for (a, s, id) in [(&a1, &s1, 3), (&a2, &s2, 4)] {
            let _ = server.handle_atelier_preview_call(a, json!(id), Some(s), &json!({"manifest_toml":"m","models_toml":"d"}), &json!({"task":{}})).await;
        }
        assert_eq!(server.active_session_count().await, 2);
        assert_eq!(server.evict_principal_below_epoch(PrincipalId(Uuid::nil()), i64::MAX).await, 2);
        assert_eq!(server.active_session_count().await, 0);
        for (a, id) in [(&a1, 5), (&a2, 6)] {
            assert_eq!(server.handle_tasks_list(a, json!(id), None).await.response["result"]["tasks"].as_array().unwrap().len(), 0);
        }
    }

    #[test]
    fn authorization_and_staged_helpers() {
        assert!(is_atelier_staged_contract("atelier.register_revision"));
        assert!(is_atelier_staged_contract(ATELIER_PREVIEW_CONTRACT_ID));
        assert!(!is_atelier_staged_contract("desk.create_work_item"));

        let empty_env = DiscoveryEnvelope {
            schema_version: "3.3".into(),
            surface: "mcp".into(),
            policy_epoch: 1,
            operations: vec![],
            type_catalog: TypeCatalog::default(),
            error_catalog: vec![],
        };
        assert!(!is_atelier_authorized(&empty_env));

        let mut env = empty_env;
        env.operations.push(DiscoveredOperation {
            contract_id: "atelier.list_projects".into(),
            schema: "atelier".into(),
            proc: "list_projects".into(),
            primitive: "query".into(),
            summary: "List projects".into(),
            args: String::new(),
            arg_specs: vec![],
            returns: "jsonb".into(),
            idempotent: false,
            read_only: true,
            is_resource: false,
            resource_key_columns: vec![],
            is_task: false,
            mcp_tier: "core".into(),
        });
        assert!(is_atelier_authorized(&env));
    }
}
