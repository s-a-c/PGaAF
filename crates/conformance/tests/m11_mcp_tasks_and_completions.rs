#![forbid(unsafe_code)]

use futures_util::StreamExt;
use pgaaf_conformance::harness::{MultiAppEnv, spawn_sse_reader, workspace_root};
use pgaaf_foundation::{
    AppInstanceId, AuthContext, CommandRequest, CommandResponse, DiscoveredOperation,
    DiscoveryEnvelope, EventNotification, FormaPreviewRequest, FormaPreviewResult,
    MCP_SESSION_ID_HEADER, OperationArgSpec, PrincipalId, QueryRequest, QueryResponse,
    SurfaceBackend, SurfaceError, TenantId, TypeCatalog, TypeCatalogEntry, estimate_mcp_tokens,
};
use pgaaf_surface_mcp::{
    ATELIER_PREVIEW_CONTRACT_ID, MCP_BUDGET_META_KEY, MCP_CORE_TOKEN_CAP, MCP_PROTOCOL_VERSION,
    McpBudgetSummary, McpServer,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command as AsyncCommand;
use tokio::sync::Notify;
use tokio::sync::broadcast;
use uuid::Uuid;

const PREVIEW_MANIFEST_TOML: &str = r#"[package]
name = "sample_app"
schema = "sample_app"
forma_ir_version = "3.0"
rust_crate = "crates/decisions/sample_app"
"#;

const PREVIEW_MODELS_TOML: &str = r#"[entities.item]
aggregate_head = true
columns = [
   { name = "label", type = "text" },
]

[entities.item.ledger]
table_name = "item_fact"
partition_interval = "yearly"
partitions = [
   { suffix = "2026", from = "2026-01-01 00:00:00+00", to = "2027-01-01 00:00:00+00" },
]

[queries.list_items]
summary = "List sample items."
required_roles = []
surface_visibility = ["cli", "http", "mcp"]
mcp_tier = "core"
resource_key_columns = []
params = []
returns = [
   { name = "item_id", pg_type = "uuid" },
   { name = "label", pg_type = "text" },
]
sql_body = """
SELECT i.public_id, i.label
FROM sample_app.item i
ORDER BY i.created_at DESC
"""
"#;

fn pgaaf_bin_path() -> PathBuf {
    let exe = workspace_root().join("target").join("debug").join("pgaaf");
    if exe.exists() {
        return exe;
    }
    let status = Command::new(env!("CARGO"))
        .args(["build", "--package", "pgaaf-bin-cli", "--bin", "pgaaf"])
        .current_dir(workspace_root())
        .status()
        .expect("build pgaaf binary");
    assert!(status.success(), "cargo build pgaaf must succeed");
    exe
}

fn unique_tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("pgaaf-m11-{label}-{nanos}"));
    fs::create_dir_all(&dir).expect("mkdir tmp");
    dir
}

fn sample_auth(roles: &[&str], policy_epoch: i64) -> AuthContext {
    AuthContext {
        tenant_id: TenantId(Uuid::now_v7()),
        app_instance_id: AppInstanceId(Uuid::now_v7()),
        principal_id: PrincipalId(Uuid::now_v7()),
        roles: roles.iter().map(|s| (*s).to_string()).collect(),
        policy_epoch,
        traceparent: None,
    }
}

fn synthetic_operation(schema: &str, idx: usize, is_resource: bool) -> DiscoveredOperation {
    let proc = format!("op_{idx:02}_manage_records");
    let contract_id = format!("{schema}.{proc}");
    let summary = format!(
        "Manage {schema} domain record batch {idx} with strict precondition checks, audit provenance, and deterministic replay semantics."
    );
    let mut arg_specs = vec![OperationArgSpec {
        name: "title".into(),
        type_ref: "text".into(),
        required: true,
    }];
    for field_idx in 0..5 {
        arg_specs.push(OperationArgSpec {
            name: format!("field_{field_idx}_value"),
            type_ref: if field_idx % 2 == 0 {
                "text".into()
            } else {
                "integer".into()
            },
            required: field_idx == 0,
        });
    }
    DiscoveredOperation {
        contract_id,
        schema: schema.into(),
        proc,
        primitive: if is_resource { "query" } else { "command" }.into(),
        summary,
        args: "title, field_0_value..field_4_value".into(),
        arg_specs,
        returns: "runtime.strict_command_receipt_v1".into(),
        idempotent: true,
        read_only: is_resource,
        is_resource,
        resource_key_columns: if is_resource {
            vec!["id".into()]
        } else {
            Vec::new()
        },
        is_task: false,
        mcp_tier: "core".into(),
    }
}

fn six_schema_envelope() -> DiscoveryEnvelope {
    let schemas = ["desk", "alpha", "beta", "gamma", "delta", "epsilon"];
    let mut operations = Vec::new();
    for schema in schemas {
        for idx in 0..6 {
            operations.push(synthetic_operation(schema, idx, idx == 0));
        }
    }
    DiscoveryEnvelope {
        schema_version: "3.3".into(),
        surface: "mcp".into(),
        policy_epoch: 1,
        operations,
        type_catalog: TypeCatalog::new(),
        error_catalog: Vec::new(),
    }
}

fn completions_fixture_envelope() -> DiscoveryEnvelope {
    let mut catalog = TypeCatalog::new();
    catalog.insert(
        "desk.work_status",
        TypeCatalogEntry {
            kind: "enum".into(),
            base: None,
            enum_labels: Some(vec!["open".into(), "closed".into()]),
            facets: Map::new(),
        },
    );
    DiscoveryEnvelope {
        schema_version: "3.3".into(),
        surface: "cli".into(),
        policy_epoch: 1,
        operations: vec![DiscoveredOperation {
            contract_id: "desk.create_work_item".into(),
            schema: "desk".into(),
            proc: "create_work_item".into(),
            primitive: "command".into(),
            summary: "Create a work item".into(),
            args: "title, item_status".into(),
            arg_specs: vec![
                OperationArgSpec {
                    name: "idempotency_key".into(),
                    type_ref: "text".into(),
                    required: true,
                },
                OperationArgSpec {
                    name: "title".into(),
                    type_ref: "text".into(),
                    required: true,
                },
                OperationArgSpec {
                    name: "item_status".into(),
                    type_ref: "desk.work_status".into(),
                    required: false,
                },
            ],
            returns: "runtime.strict_command_receipt_v1".into(),
            idempotent: true,
            read_only: false,
            is_resource: false,
            resource_key_columns: Vec::new(),
            is_task: false,
            mcp_tier: "core".into(),
        }],
        type_catalog: catalog,
        error_catalog: Vec::new(),
    }
}

struct StubMcpBackend {
    envelope: DiscoveryEnvelope,
    preview_gate: Option<Arc<Notify>>,
}

impl SurfaceBackend for StubMcpBackend {
    fn discover<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        _auth: &'life1 AuthContext,
        _surface: &'life2 str,
        _major_version: i32,
        _tier: &'life3 str,
    ) -> Pin<Box<dyn Future<Output = Result<DiscoveryEnvelope, SurfaceError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        let env = self.envelope.clone();
        Box::pin(async move { Ok(env) })
    }

    fn execute_command<'life0, 'life1, 'async_trait>(
        &'life0 self,
        _auth: &'life1 AuthContext,
        _req: CommandRequest,
    ) -> Pin<Box<dyn Future<Output = Result<CommandResponse, SurfaceError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { Err(SurfaceError::not_found("unused", "stub")) })
    }

    fn execute_query<'life0, 'life1, 'async_trait>(
        &'life0 self,
        _auth: &'life1 AuthContext,
        _req: QueryRequest,
    ) -> Pin<Box<dyn Future<Output = Result<QueryResponse, SurfaceError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { Err(SurfaceError::not_found("unused", "stub")) })
    }

    fn subscribe_events<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        _auth: &'life1 AuthContext,
        _contract_id: &'life2 str,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<broadcast::Receiver<EventNotification>, SurfaceError>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        let (_tx, rx) = broadcast::channel(1);
        Box::pin(async move { Ok(rx) })
    }

    fn preview_forma_revision<'life0, 'life1, 'async_trait>(
        &'life0 self,
        _auth: &'life1 AuthContext,
        _req: FormaPreviewRequest,
    ) -> Pin<Box<dyn Future<Output = Result<FormaPreviewResult, SurfaceError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        let gate = self.preview_gate.clone();
        Box::pin(async move {
            if let Some(notify) = gate {
                notify.notified().await;
            }
            Ok(FormaPreviewResult {
                valid: true,
                forma_ir_sha256: Some("0".repeat(64)),
                compiled_sql_units: 2,
                diagnostics: Vec::new(),
            })
        })
    }
}

fn atelier_stub_envelope() -> DiscoveryEnvelope {
    DiscoveryEnvelope {
        schema_version: "3.3".into(),
        surface: "mcp".into(),
        policy_epoch: 1,
        operations: vec![DiscoveredOperation {
            contract_id: "atelier.list_projects".into(),
            schema: "atelier".into(),
            proc: "list_projects".into(),
            primitive: "query".into(),
            summary: "List Atelier projects".into(),
            args: String::new(),
            arg_specs: Vec::new(),
            returns: "jsonb".into(),
            idempotent: true,
            read_only: true,
            is_resource: false,
            resource_key_columns: Vec::new(),
            is_task: false,
            mcp_tier: "core".into(),
        }],
        type_catalog: TypeCatalog::new(),
        error_catalog: Vec::new(),
    }
}

#[tokio::test]
async fn m11_multi_app_mcp_budget_packs_fairly_without_500() {
    let envelope = six_schema_envelope();
    let total_raw_tokens = estimate_mcp_tokens(&json!({ "operations": &envelope.operations }));
    assert!(
        total_raw_tokens > MCP_CORE_TOKEN_CAP,
        "fixture must exceed {MCP_CORE_TOKEN_CAP} tokens, got {total_raw_tokens}"
    );

    let server = McpServer::new(Arc::new(StubMcpBackend {
        envelope,
        preview_gate: None,
    }));
    let auth = sample_auth(&["desk_operator"], 1);

    let res = server
        .handle_jsonrpc(
            &auth,
            None,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        )
        .await;
    assert_eq!(res.http_status, 200, "tools/list must never return 500");
    assert!(
        res.response.get("error").is_none(),
        "unexpected JSON-RPC error: {}",
        res.response
    );

    let result = &res.response["result"];
    let actual_tokens = estimate_mcp_tokens(result);
    assert!(
        actual_tokens <= MCP_CORE_TOKEN_CAP,
        "packed tools/list ({actual_tokens}) exceeded cap {MCP_CORE_TOKEN_CAP}"
    );

    let budget: McpBudgetSummary = serde_json::from_value(
        result["_meta"][MCP_BUDGET_META_KEY].clone(),
    )
    .expect("parse _meta[pgaaf.mcpBudget]");
    assert_eq!(budget.cap, MCP_CORE_TOKEN_CAP);
    assert_eq!(budget.used_tokens, actual_tokens);
    assert_eq!(
        budget.total_core_candidates,
        budget.included_count + budget.overflow_count
    );
    assert!(budget.overflow_count > 0, "expected overflow tools");
    assert!(
        !budget.overflow_schemas.is_empty(),
        "expected overflowSchemas to be populated"
    );

    let tools = result["tools"].as_array().expect("tools array");
    let op_names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t["name"].as_str())
        .filter(|n| *n != "pgaaf_discover_tools" && *n != "pgaaf_invoke_tool")
        .collect();
    assert_eq!(op_names.len(), budget.included_count);
    assert!(
        op_names.first().is_some_and(|n| n.starts_with("desk.")),
        "desk must be packed first, got {op_names:?}"
    );

    let represented_schemas: BTreeSet<&str> = op_names
        .iter()
        .filter_map(|n| n.split_once('.').map(|(s, _)| s))
        .collect();
    for expected in ["desk", "alpha", "beta", "gamma", "delta", "epsilon"] {
        assert!(
            represented_schemas.contains(expected),
            "round-robin must represent schema {expected}, got {represented_schemas:?}"
        );
    }

    let overflow_schema = &budget.overflow_schemas[0];
    let disc = server
        .handle_jsonrpc(
            &auth,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "pgaaf_discover_tools",
                    "arguments": {
                        "schema": overflow_schema,
                        "limit": 3
                    }
                }
            }),
        )
        .await;
    assert_eq!(disc.http_status, 200);
    assert_eq!(disc.response["result"]["isError"], false);
    let payload = &disc.response["result"]["structuredContent"];
    let discovered_tools = payload["tools"].as_array().expect("discovered tools");
    assert!(!discovered_tools.is_empty());
    assert!(discovered_tools.len() <= 3);
    assert!(
        discovered_tools
            .iter()
            .all(|t| t["name"].as_str().unwrap().starts_with(&format!("{overflow_schema}.")))
    );

    let overflow_query = server
        .handle_jsonrpc(
            &auth,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "pgaaf_discover_tools",
                    "arguments": {
                        "schema": overflow_schema,
                        "query": "op_05",
                        "limit": 5
                    }
                }
            }),
        )
        .await;
    assert_eq!(overflow_query.http_status, 200);
    let found = overflow_query.response["result"]["structuredContent"]["tools"]
        .as_array()
        .expect("filtered overflow tools");
    assert!(
        found
            .iter()
            .any(|t| t["name"] == format!("{overflow_schema}.op_05_manage_records")),
        "pgaaf_discover_tools must find overflow op_05 in {overflow_schema}"
    );
}

async fn verify_http_sse_preview_streaming(base: &str, jwt: &str) {
    let http = reqwest::Client::new();
    let sse_resp = http
        .get(format!("{base}/v3/mcp"))
        .bearer_auth(jwt)
        .header("accept", "text/event-stream")
        .send()
        .await
        .expect("GET /v3/mcp SSE");
    assert_eq!(sse_resp.status().as_u16(), 200);
    let (mut sse_rx, sse_handle) = spawn_sse_reader(sse_resp);
    tokio::time::sleep(Duration::from_millis(150)).await;

    let init_resp = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(jwt)
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .expect("POST /v3/mcp initialize");
    assert_eq!(init_resp.status().as_u16(), 200);
    let sid = init_resp
        .headers()
        .get(MCP_SESSION_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .expect("mcp-session-id")
        .to_string();

    let call_resp = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(jwt)
        .header(MCP_SESSION_ID_HEADER, &sid)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": ATELIER_PREVIEW_CONTRACT_ID,
                "arguments": {
                    "manifest_toml": PREVIEW_MANIFEST_TOML,
                    "models_toml": PREVIEW_MODELS_TOML
                },
                "task": { "ttl": 60000 },
                "_meta": { "progressToken": "prog-1" }
            }
        }))
        .send()
        .await
        .expect("POST atelier.preview_revision task");
    assert_eq!(call_resp.status().as_u16(), 200);
    let call_body: Value = call_resp.json().await.expect("task create JSON");
    let task_id = call_body["result"]["task"]["taskId"]
        .as_str()
        .expect("taskId")
        .to_string();

    let mut stages = Vec::new();
    let mut progress_vals = Vec::new();
    let mut saw_completed = false;
    let deadline = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(frame) = sse_rx.recv().await {
            if frame.event != "message" {
                continue;
            }
            let Ok(msg) = serde_json::from_str::<Value>(&frame.data) else {
                continue;
            };
            match msg.get("method").and_then(Value::as_str) {
                Some("notifications/tasks/status") => {
                    if msg["params"]["taskId"].as_str() == Some(task_id.as_str()) {
                        if let Some(st) = msg["params"]["_meta"]["pgaaf.stage"].as_str() {
                            stages.push(st.to_string());
                        }
                        if msg["params"]["status"].as_str() == Some("completed") {
                            saw_completed = true;
                            if progress_vals.contains(&3) {
                                break;
                            }
                        }
                    }
                }
                Some("notifications/progress")
                    if msg["params"]["progressToken"].as_str() == Some("prog-1") =>
                {
                    if let Some(p) = msg["params"]["progress"].as_u64() {
                        progress_vals.push(p);
                    }
                    if saw_completed && msg["params"]["progress"].as_u64() == Some(3) {
                        break;
                    }
                }
                _ => {}
            }
        }
    })
    .await;
    sse_handle.abort();
    assert!(deadline.is_ok(), "timed out waiting for SSE task frames; stages={stages:?}");
    assert!(saw_completed, "expected completed status notification");
    for required_stage in ["validating_ir", "compiling_sql", "completed"] {
        assert!(
            stages.iter().any(|s| s == required_stage),
            "missing stage {required_stage} in {stages:?}"
        );
    }
    let idx_val = stages.iter().position(|s| s == "validating_ir").unwrap();
    let idx_comp = stages.iter().position(|s| s == "compiling_sql").unwrap();
    let idx_done = stages.iter().position(|s| s == "completed").unwrap();
    assert!(idx_val < idx_comp && idx_comp < idx_done, "bad stage order: {stages:?}");
    assert!(
        progress_vals.contains(&3),
        "expected progressToken prog-1 to reach 3, got {progress_vals:?}"
    );

    let res_resp = http
        .post(format!("{base}/v3/mcp"))
        .bearer_auth(jwt)
        .header(MCP_SESSION_ID_HEADER, &sid)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tasks/result",
            "params": { "taskId": task_id }
        }))
        .send()
        .await
        .expect("POST tasks/result");
    assert_eq!(res_resp.status().as_u16(), 200);
    let res_body: Value = res_resp.json().await.expect("tasks/result JSON");
    assert_eq!(res_body["result"]["structuredContent"]["valid"], true);
}

async fn verify_stdio_proxy_streaming(base: &str, jwt: &str) {
    let bin = pgaaf_bin_path();
    let mut child = AsyncCommand::new(bin)
        .args(["--gateway", base, "mcp", "serve", "--stdio"])
        .env("PGAAF_OAUTH_BEARER", jwt)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pgaaf mcp serve --stdio");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut lines = BufReader::new(stdout).lines();

    let init_line = json!({ "jsonrpc": "2.0", "id": 10, "method": "initialize" });
    stdin
        .write_all(format!("{init_line}\n").as_bytes())
        .await
        .expect("write init");
    stdin.flush().await.expect("flush init");

    // Allow background SSE subscriber to attach before sending task call.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let list_line = json!({ "jsonrpc": "2.0", "id": 11, "method": "tools/list" });
    let call_line = json!({
        "jsonrpc": "2.0",
        "id": 12,
        "method": "tools/call",
        "params": {
            "name": ATELIER_PREVIEW_CONTRACT_ID,
            "arguments": {
                "manifest_toml": PREVIEW_MANIFEST_TOML,
                "models_toml": PREVIEW_MODELS_TOML
            },
            "task": { "ttl": 60000 },
            "_meta": { "progressToken": "stdio-prog-1" }
        }
    });
    stdin
        .write_all(format!("{list_line}\n{call_line}\n").as_bytes())
        .await
        .expect("write tools/list and tools/call");
    stdin.flush().await.expect("flush batch");

    let mut saw_init = false;
    let mut saw_list = false;
    let mut saw_task_create = false;
    let mut saw_streamed_done = false;
    let mut saw_progress = false;

    let collect = tokio::time::timeout(Duration::from_secs(10), async {
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            match msg.get("id").and_then(Value::as_i64) {
                Some(10) => {
                    assert_eq!(msg["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
                    saw_init = true;
                }
                Some(11) => {
                    let result = &msg["result"];
                    assert!(estimate_mcp_tokens(result) <= MCP_CORE_TOKEN_CAP);
                    assert!(result["_meta"][MCP_BUDGET_META_KEY].is_object());
                    saw_list = true;
                }
                Some(12) => {
                    assert!(msg["result"]["task"]["taskId"].is_string());
                    saw_task_create = true;
                }
                _ => match msg.get("method").and_then(Value::as_str) {
                    Some("notifications/tasks/status") => {
                        if msg["params"]["status"].as_str() == Some("completed") {
                            saw_streamed_done = true;
                        }
                    }
                    Some("notifications/progress")
                        if msg["params"]["progressToken"].as_str() == Some("stdio-prog-1") =>
                    {
                        saw_progress = true;
                    }
                    _ => {}
                },
            }
            if saw_init && saw_list && saw_task_create && saw_streamed_done && saw_progress {
                break;
            }
        }
    })
    .await;

    drop(stdin);
    let status = tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .expect("stdio child exit timeout")
        .expect("wait stdio child");
    assert!(
        collect.is_ok(),
        "stdio proxy missed frames: init={saw_init} list={saw_list} create={saw_task_create} done={saw_streamed_done} progress={saw_progress}"
    );
    assert!(status.success(), "pgaaf mcp serve --stdio exited with {status}");
}

async fn verify_deterministic_task_cancel() {
    let gate = Arc::new(Notify::new());
    let server = McpServer::new(Arc::new(StubMcpBackend {
        envelope: atelier_stub_envelope(),
        preview_gate: Some(gate),
    }));
    let mut rx = server.subscribe_task_notifications();
    let auth = sample_auth(&["atelier_author"], 1);

    let created = server
        .handle_jsonrpc(
            &auth,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": ATELIER_PREVIEW_CONTRACT_ID,
                    "arguments": {
                        "manifest_toml": PREVIEW_MANIFEST_TOML,
                        "models_toml": PREVIEW_MODELS_TOML
                    },
                    "task": { "ttl": 60000 }
                }
            }),
        )
        .await;
    assert_eq!(created.http_status, 200);
    let task_id = created.response["result"]["task"]["taskId"]
        .as_str()
        .expect("taskId")
        .to_string();

    let cancelled = server
        .handle_jsonrpc(
            &auth,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tasks/cancel",
                "params": { "taskId": task_id }
            }),
        )
        .await;
    assert_eq!(cancelled.http_status, 200);
    assert_eq!(cancelled.response["result"]["status"], "cancelled");
    assert_eq!(
        cancelled.response["result"]["_meta"]["pgaaf.stage"],
        "cancelled"
    );

    let saw_cancel_notif = tokio::time::timeout(Duration::from_secs(2), async {
        while let Ok(notif) = rx.recv().await {
            if notif.payload["method"] == "notifications/tasks/status"
                && notif.payload["params"]["status"] == "cancelled"
            {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(saw_cancel_notif, "expected cancelled task notification");
}

async fn verify_policy_epoch_stale_and_revoked_sse(
    env: &MultiAppEnv,
    tenant: Uuid,
    instance: Uuid,
    principal: Uuid,
    jwt: &str,
) {
    let http = reqwest::Client::new();
    let base = &env.gw.public_base_url;

    env.admin
        .execute(
            "INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) \
             VALUES ($1, $2, $3, $4, ARRAY['atelier_author','desk_operator']::text[])",
            &[&tenant, &instance, &principal, &format!("cn={principal},o=pgaaf")],
        )
        .await
        .expect("seed principal_bindings");

    let sse_resp = http
        .get(format!("{base}/v3/mcp"))
        .bearer_auth(jwt)
        .header("accept", "text/event-stream")
        .send()
        .await
        .expect("open GET /v3/mcp SSE for eviction");
    assert_eq!(sse_resp.status().as_u16(), 200);
    let mut stream = sse_resp.bytes_stream();

    env.admin
        .execute(
            "UPDATE runtime.principal_bindings SET policy_epoch = policy_epoch + 1 WHERE principal_id = $1",
            &[&principal],
        )
        .await
        .expect("bump policy_epoch");

    let mut received = String::new();
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => received.push_str(&String::from_utf8_lossy(&bytes)),
                Err(_) => break,
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "SSE stream must close immediately on revocation");
    assert!(
        received.contains("event: revoked") && received.contains("\"revoked\":true"),
        "expected event: revoked payload, got: {received:?}"
    );

    let stale = http
        .get(format!("{base}/v3/mcp"))
        .bearer_auth(jwt)
        .header("accept", "text/event-stream")
        .send()
        .await
        .expect("stale GET /v3/mcp");
    assert_eq!(stale.status().as_u16(), 409, "stale policy_epoch must return 409");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn m11_live_atelier_task_streaming_sse_stdio_cancel_and_eviction() {
    let env = MultiAppEnv::start("pgaaf_m11", [0x61; 32], "pgaaf-m11-ed25519-1").await;
    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let jwt = env.idp.mint_jwt(
        tenant,
        instance,
        principal,
        &["atelier_author", "desk_operator", "b3zl_operator"],
        1,
    );

    verify_http_sse_preview_streaming(&env.gw.public_base_url, &jwt).await;
    verify_stdio_proxy_streaming(&env.gw.public_base_url, &jwt).await;
    verify_deterministic_task_cancel().await;
    verify_policy_epoch_stale_and_revoked_sse(&env, tenant, instance, principal, &jwt).await;

    env.teardown().await;
}

fn run_pgaaf(args: &[&str], envs: &[(&str, &str)], dir: &Path) -> std::process::Output {
    let mut cmd = Command::new(pgaaf_bin_path());
    cmd.args(args).current_dir(dir);
    cmd.env_remove("COMPLETE");
    cmd.env_remove("PGAAF_OAUTH_BEARER");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("execute pgaaf")
}

#[test]
fn m11_cli_completions_static_dynamic_and_env_all_five_shells() {
    let tmp = unique_tmp_dir("completions");
    let fixture = tmp.join("surface.json");
    let env = completions_fixture_envelope();
    fs::write(&fixture, serde_json::to_string_pretty(&env).expect("serialize fixture"))
        .expect("write surface.json");
    let fixture_str = fixture.to_str().expect("utf8 path");
    let tmp_str = tmp.to_str().expect("utf8 tmp");

    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let static_out = run_pgaaf(
            &["completions", shell, "--surface-json", fixture_str],
            &[("PGAAF_STATE_DIR", tmp_str)],
            &tmp,
        );
        assert!(
            static_out.status.success(),
            "static completions failed for {shell}: {}",
            String::from_utf8_lossy(&static_out.stderr)
        );
        let static_script = String::from_utf8_lossy(&static_out.stdout);
        assert!(static_script.contains("pgaaf"), "missing binary name for {shell}");
        assert!(static_script.contains("desk"), "missing schema desk for {shell}");
        assert!(
            static_script.contains("create_work_item")
                || static_script.contains("create-work-item"),
            "missing proc completion for {shell}"
        );

        let dyn_out = run_pgaaf(
            &["completions", shell, "--dynamic"],
            &[("PGAAF_STATE_DIR", tmp_str)],
            &tmp,
        );
        assert!(
            dyn_out.status.success(),
            "dynamic completions failed for {shell}: {}",
            String::from_utf8_lossy(&dyn_out.stderr)
        );
        let dyn_script = String::from_utf8_lossy(&dyn_out.stdout);
        assert!(dyn_script.contains("pgaaf"), "missing binary name in dynamic {shell}");
        assert!(dyn_script.contains("COMPLETE"), "missing COMPLETE hook for {shell}");
    }

    let dyn_proc = run_pgaaf(
        &["--", "pgaaf", "desk", ""],
        &[
            ("COMPLETE", "bash"),
            ("_CLAP_COMPLETE_INDEX", "2"),
            ("PGAAF_STATE_DIR", tmp_str),
            ("PGAAF_GATEWAY_URL", "http://127.0.0.1:1"),
        ],
        &tmp,
    );
    assert!(
        dyn_proc.status.success(),
        "COMPLETE=bash failed: {}",
        String::from_utf8_lossy(&dyn_proc.stderr)
    );
    let dyn_proc_stdout = String::from_utf8_lossy(&dyn_proc.stdout);
    assert!(
        dyn_proc_stdout.contains("create-work-item")
            || dyn_proc_stdout.contains("create_work_item"),
        "expected dynamic proc completion offline, got: {dyn_proc_stdout:?}"
    );

    let dyn_enum = run_pgaaf(
        &["--", "pgaaf", "desk", "create_work_item", "--item-status", ""],
        &[
            ("COMPLETE", "bash"),
            ("_CLAP_COMPLETE_INDEX", "4"),
            ("PGAAF_STATE_DIR", tmp_str),
            ("PGAAF_GATEWAY_URL", "http://127.0.0.1:1"),
        ],
        &tmp,
    );
    assert!(dyn_enum.status.success(), "COMPLETE=bash enum failed");
    let dyn_enum_stdout = String::from_utf8_lossy(&dyn_enum.stdout);
    assert!(
        dyn_enum_stdout.contains("open") && dyn_enum_stdout.contains("closed"),
        "expected enum PossibleValuesParser completions, got: {dyn_enum_stdout:?}"
    );

    let missing_path = tmp.join("missing.json");
    let missing_out = run_pgaaf(
        &["completions", "bash", "--surface-json", missing_path.to_str().unwrap()],
        &[("PGAAF_STATE_DIR", tmp_str)],
        &tmp,
    );
    assert_eq!(missing_out.status.code(), Some(66));

    let bad_path = tmp.join("bad.json");
    fs::write(&bad_path, "{ invalid json").expect("write bad json");
    let bad_out = run_pgaaf(
        &["completions", "zsh", "--surface-json", bad_path.to_str().unwrap()],
        &[("PGAAF_STATE_DIR", tmp_str)],
        &tmp,
    );
    assert_eq!(bad_out.status.code(), Some(65));

    let _ = fs::remove_dir_all(&tmp);
}
