use super::*;
use pgaaf_foundation::{AppInstanceId, DiscoveredOperation, TenantId, estimate_mcp_tokens};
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
                arg_specs: vec![],
                returns: "runtime.strict_command_receipt_v1".into(),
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
                arg_specs: vec![],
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
                arg_specs: vec![],
                returns: "runtime.strict_command_receipt_v1".into(),
                idempotent: true,
                read_only: false,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: true,
                mcp_tier: "extended".into(),
            });
        }
        Ok(DiscoveryEnvelope {
            schema_version: "3.3".into(),
            surface: surface.into(),
            policy_epoch: 1,
            operations: ops,
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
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
