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

#[tokio::test]
async fn variant_a_html_and_inline_script_cap_hold() {
    let (app, _backend, _auth) = build_test_app();
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let html = String::from_utf8(bytes.to_vec()).unwrap();

    // Required Variant A native HTML primitives and Catppuccin light/dark tokens
    assert!(html.contains("<dialog"), "missing native <dialog>");
    assert!(
        html.contains(r#"commandfor="create-modal""#),
        "missing commandfor=\"create-modal\""
    );
    assert!(
        html.contains(r#"command="show-modal""#),
        "missing command=\"show-modal\""
    );
    assert!(html.contains("popover"), "missing native popover inspector");
    assert!(
        html.contains(":user-invalid"),
        "missing :user-invalid validation CSS"
    );
    assert!(
        html.contains("color-scheme: light dark"),
        "missing color-scheme: light dark"
    );
    assert!(
        html.contains(r#"<meta name="color-scheme" content="light dark">"#),
        "missing color-scheme meta tag"
    );
    assert!(
        !html.contains(r#"role="dialog""#),
        "must NOT include redundant role=\"dialog\""
    );
    assert!(
        !html.contains("aria-modal"),
        "must NOT include redundant aria-modal"
    );

    // Extract inline <script type="module">...</script> and assert <= 2,048 UTF-8 bytes
    let open = r#"<script type="module">"#;
    let start = html.find(open).expect("inline <script type=\"module\">") + open.len();
    let end = html[start..].find("</script>").expect("closing </script>") + start;
    let script_body = &html[start..end];
    assert!(
        script_body.len() <= INLINE_SCRIPT_MAX_BYTES,
        "inline script is {} bytes, exceeds {} byte cap",
        script_body.len(),
        INLINE_SCRIPT_MAX_BYTES
    );
    assert!(
        html.contains(r#"<body data-schema="desk">"#),
        "missing data-schema=\"desk\" on Variant A body"
    );
    assert!(script_body.contains("EventSource('/web/events?schema='"));
    assert!(script_body.contains("commandForElement"));
}

#[tokio::test]
async fn cookie_post_enforces_strict_origin_host_csrf_check() {
    let (app, backend, _auth) = build_test_app();
    let cookie = format!("{SESSION_COOKIE_NAME}={VALID_TOKEN}");

    // 1. Missing Origin -> 403 Forbidden
    let resp_missing = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/commands/desk.create_work_item")
                .header(header::COOKIE, &cookie)
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=CSRF+Attempt&priority=2"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_missing.status(), StatusCode::FORBIDDEN);

    // 2. Mismatched Origin -> 403 Forbidden
    let resp_mismatch = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/commands/desk.create_work_item")
                .header(header::COOKIE, &cookie)
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=CSRF+Attempt&priority=2"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_mismatch.status(), StatusCode::FORBIDDEN);

    // 3. Matching Origin -> 303 See Other -> /web and command executed
    let resp_ok = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/commands/desk.create_work_item")
                .header(header::COOKIE, &cookie)
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::ORIGIN, "http://127.0.0.1:8080")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Ship+Wave+2&priority=1"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_ok.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp_ok.headers().get(header::LOCATION).unwrap(), "/web");

    let cmds = backend.commands.lock().unwrap();
    assert_eq!(cmds.len(), 1);
    assert_eq!(cmds[0].contract_id, "desk.create_work_item");
    assert_eq!(cmds[0].payload["title"], "Ship Wave 2");
    assert_eq!(cmds[0].payload["priority"], 1);
}

#[tokio::test]
async fn session_bootstrap_sets_httponly_samesite_lax_cookie() {
    let (app, _backend, _auth) = build_test_app();

    // Form bootstrap -> 303 See Other + Set-Cookie
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/session")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("token={VALID_TOKEN}")))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers().get(header::LOCATION).unwrap(), "/web");
    let set_cookie = resp
        .headers()
        .get(header::SET_COOKIE)
        .expect("Set-Cookie header")
        .to_str()
        .unwrap();
    assert!(set_cookie.contains(&format!("{SESSION_COOKIE_NAME}={VALID_TOKEN}")));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(set_cookie.contains("Path=/web"));

    // Invalid token -> 401 Unauthorized
    let bad = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/session")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"token":"bad-token"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn web_events_emits_coalesced_board_and_revoked_then_closes() {
    let (app, backend, auth) = build_test_app();
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web/events")
                .header(
                    header::COOKIE,
                    format!("{SESSION_COOKIE_NAME}={VALID_TOKEN}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let mut body_stream = resp.into_body().into_data_stream();

    // Fire two rapid burst events within the 50ms coalescing window
    let notif = EventNotification {
        channel: "pgaaf_work_item_created".to_string(),
        contract_id: "desk.event_work_item_created".to_string(),
        tenant_id: auth.tenant_id,
        app_instance_id: auth.app_instance_id,
        payload: json!({ "title": "Burst item" }),
        causal_token: Some(CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/016B3790").unwrap(),
        }),
        outbox_seq: None,
    };
    let _ = backend.event_tx.send(notif.clone());
    let _ = backend.event_tx.send(notif);

    // Read SSE chunks until we observe both `event: board` and `event: state`
    let mut collected = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(Ok(chunk)) = StreamExt::next(&mut body_stream).await {
            let chunk: Bytes = chunk;
            collected.push_str(&String::from_utf8_lossy(&chunk));
            if collected.contains("event: board") && collected.contains("event: state") {
                break;
            }
        }
    })
    .await
    .expect("timed out waiting for coalesced board + state events");

    assert!(collected.contains("event: board"));
    assert!(collected.contains("event: state"));
    assert!(collected.contains("Verify standby failover"));

    // Now bump policy_epoch -> must emit `event: revoked` and close the stream immediately
    let _ = backend.eviction_tx.send((auth.principal_id, 2));

    let mut revoked_buf = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(chunk) = StreamExt::next(&mut body_stream).await {
            match chunk {
                Ok(bytes) => {
                    let bytes: Bytes = bytes;
                    revoked_buf.push_str(&String::from_utf8_lossy(&bytes));
                }
                Err(_) => break,
            }
        }
    })
    .await
    .expect("timed out waiting for revoked event and stream close");

    assert!(
        revoked_buf.contains("event: revoked"),
        "expected event: revoked, got: {revoked_buf}"
    );
    assert!(revoked_buf.contains("policy_epoch advanced to"));
}

#[tokio::test]
async fn web_events_ignores_cross_tenant_notifications() {
    let (app, backend, auth) = build_test_app();
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web/events")
                .header(
                    header::COOKIE,
                    format!("{SESSION_COOKIE_NAME}={VALID_TOKEN}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let mut body_stream = resp.into_body().into_data_stream();

    // Send a notification belonging to a DIFFERENT tenant/instance
    let other_tenant_notif = EventNotification {
        channel: "pgaaf_work_item_created".to_string(),
        contract_id: "desk.secret_other_tenant_contract".to_string(),
        tenant_id: TenantId(Uuid::now_v7()),
        app_instance_id: AppInstanceId(Uuid::now_v7()),
        payload: json!({ "title": "Other tenant secret" }),
        causal_token: None,
        outbox_seq: None,
    };
    let _ = backend.event_tx.send(other_tenant_notif);

    // Must NOT emit anything within >2x coalescing window
    let unexpected =
        tokio::time::timeout(Duration::from_millis(150), StreamExt::next(&mut body_stream))
            .await;
    assert!(
        unexpected.is_err(),
        "cross-tenant notification must not wake /web/events"
    );

    // Now send a same-tenant notification and confirm it IS delivered without leaking the other
    let same_tenant_notif = EventNotification {
        channel: "pgaaf_work_item_created".to_string(),
        contract_id: "desk.event_work_item_created".to_string(),
        tenant_id: auth.tenant_id,
        app_instance_id: auth.app_instance_id,
        payload: json!({ "title": "Own tenant item" }),
        causal_token: None,
        outbox_seq: None,
    };
    let _ = backend.event_tx.send(same_tenant_notif);

    let mut collected = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(Ok(chunk)) = StreamExt::next(&mut body_stream).await {
            let chunk: Bytes = chunk;
            collected.push_str(&String::from_utf8_lossy(&chunk));
            if collected.contains("event: board") && collected.contains("event: state") {
                break;
            }
        }
    })
    .await
    .expect("expected own-tenant event delivery");

    assert!(
        !collected.contains("desk.secret_other_tenant_contract"),
        "cross-tenant contract_id leaked into SSE state strip"
    );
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

#[tokio::test]
async fn generic_multi_schema_app_renders_table_dialogs_switcher_and_coerces_command_form() {
    let auth = test_auth();
    let backend = Arc::new(MultiSchemaBackend::new());
    let verifier = Arc::new(FakeVerifier { auth });
    let app = build_web_router(WebSurfaceState {
        backend: backend.clone(),
        verifier,
    });

    // 1. GET /web/apps/catalog renders dynamic columns, command <dialog>, and schema switcher
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/web/apps/catalog")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let html = String::from_utf8(bytes.to_vec()).unwrap();

    assert!(html.contains("catalog.list_items"));
    assert!(html.contains("<th>sku</th>"));
    assert!(html.contains("<th>stock</th>"));
    assert!(html.contains("<td>12345</td>"));
    assert!(html.contains("<td>42</td>"));
    assert!(html.contains(r#"action="/web/commands/catalog.create_item""#));
    assert!(html.contains(r#"<dialog id="cmd-modal-0""#));
    assert!(html.contains(r#"commandfor="cmd-modal-0""#));
    assert!(html.contains(r#"class="schema-nav""#));
    assert!(html.contains(r#"href="/web""#));
    assert!(html.contains(r#"href="/web/apps/catalog""#));
    assert!(!html.contains(r#"role="dialog""#));
    assert!(!html.contains("aria-modal"));

    // 2. Unknown schema returns 404
    let resp_404 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/web/apps/unknown")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);

    // 3. POST /web/commands/catalog.create_item coerces int/bool, keeps numeric text/UUID as strings, redirects to /web/apps/catalog
    let owner_id = "01950000-0000-7000-8000-000000000099";
    let resp_cmd = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/commands/catalog.create_item")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "sku=98765&stock=15&active=true&owner_id={owner_id}"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_cmd.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        resp_cmd.headers().get(header::LOCATION).unwrap(),
        "/web/apps/catalog"
    );

    let cmds = backend.commands.lock().unwrap();
    assert_eq!(cmds.len(), 1);
    assert_eq!(cmds[0].contract_id, "catalog.create_item");
    assert_eq!(cmds[0].payload["sku"], json!("98765"));
    assert_eq!(cmds[0].payload["stock"], json!(15));
    assert_eq!(cmds[0].payload["active"], json!(true));
    assert_eq!(cmds[0].payload["owner_id"], json!(owner_id));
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

#[tokio::test]
async fn web_events_schema_param_streams_app_fragment_ignores_other_schemas_and_rejects_unknown()
{
    let auth = test_auth();
    let backend = Arc::new(MultiSchemaBackend::new());
    let verifier = Arc::new(FakeVerifier { auth: auth.clone() });
    let app = build_web_router(WebSurfaceState {
        backend: backend.clone(),
        verifier,
    });

    // Unknown schema -> 404 Not Found
    let resp_unknown = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/web/events?schema=unknown")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_unknown.status(), StatusCode::NOT_FOUND);

    // Valid non-desk schema -> 200 OK SSE
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web/events?schema=catalog")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let mut body_stream = resp.into_body().into_data_stream();

    // Publish unrelated desk notification -> must NOT emit event: state or event: board
    let desk_notif = EventNotification {
        channel: "pgaaf_work_item_created".to_string(),
        contract_id: "desk.event_work_item_created".to_string(),
        tenant_id: auth.tenant_id,
        app_instance_id: auth.app_instance_id,
        payload: json!({ "title": "Unrelated desk item" }),
        causal_token: None,
        outbox_seq: None,
    };
    let _ = backend.event_tx.send(desk_notif);

    let unexpected =
        tokio::time::timeout(Duration::from_millis(150), StreamExt::next(&mut body_stream))
            .await;
    assert!(
        unexpected.is_err(),
        "unrelated schema notification must not emit any SSE frame before catalog notification"
    );

    // Publish catalog notification -> must emit event: app + event: state and NEVER event: board
    let catalog_notif = EventNotification {
        channel: "pgaaf_catalog_item_created".to_string(),
        contract_id: "catalog.event_item_created".to_string(),
        tenant_id: auth.tenant_id,
        app_instance_id: auth.app_instance_id,
        payload: json!({ "sku": "12345" }),
        causal_token: Some(CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/016B3900").unwrap(),
        }),
        outbox_seq: None,
    };
    let _ = backend.event_tx.send(catalog_notif);

    let mut collected = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(Ok(chunk)) = StreamExt::next(&mut body_stream).await {
            let chunk: Bytes = chunk;
            collected.push_str(&String::from_utf8_lossy(&chunk));
            if collected.contains("event: app") && collected.contains("event: state") {
                break;
            }
        }
    })
    .await
    .expect("timed out waiting for catalog app + state events");

    assert!(collected.contains("event: app"));
    assert!(collected.contains("catalog.list_items"));
    assert!(collected.contains("event: state"));
    assert!(
        !collected.contains("event: board"),
        "catalog stream must never emit event: board"
    );
}

#[tokio::test]
async fn web_app_uncompiled_schema_renders_inline_error_banner() {
    let auth = test_auth();
    let backend = Arc::new(MultiSchemaBackend::new());
    backend.push_query_error(Some(SurfaceError::not_found(
        "No compiled DomainModule for schema 'catalog'",
        "uncompiled-schema",
    )));
    backend.push_query_error(Some(SurfaceError::forbidden(
        "Role lacks catalog_viewer",
        "forbidden-schema",
    )));
    let verifier = Arc::new(FakeVerifier { auth });
    let app = build_web_router(WebSurfaceState { backend, verifier });

    // 404 from execute_query -> 200 OK HTML with inline error banner
    let resp_uncompiled = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/web/apps/catalog")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_uncompiled.status(), StatusCode::OK);
    let ct = resp_uncompiled
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(ct.contains("text/html"), "expected HTML, got {ct}");
    let body = String::from_utf8(
        to_bytes(resp_uncompiled.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(body.contains("No compiled DomainModule for schema &#39;catalog&#39;") || body.contains("No compiled DomainModule for schema 'catalog'"));

    // 403 from execute_query -> still returns problem_response
    let resp_forbidden = app
        .oneshot(
            Request::builder()
                .uri("/web/apps/catalog")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_forbidden.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        resp_forbidden.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
}

#[tokio::test]
async fn generic_app_renders_textarea_for_toml_args_and_sets_body_data_schema() {
    let auth = test_auth();
    let backend = Arc::new(PreviewBackend::with_result(Ok(FormaPreviewResult {
        valid: true,
        forma_ir_sha256: Some("abc123".to_string()),
        compiled_sql_units: 3,
        diagnostics: vec![],
    })));
    let verifier = Arc::new(FakeVerifier { auth });
    let app = build_web_router(WebSurfaceState { backend, verifier });

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web/apps/atelier")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = String::from_utf8(
        to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();

    assert!(
        html.contains(r#"<body data-schema="atelier">"#),
        "missing data-schema=\"atelier\" on body"
    );
    assert!(
        html.contains(r#"<textarea"#) && html.contains(r#"name="manifest_toml""#),
        "missing <textarea> for manifest_toml"
    );
    assert!(
        html.contains(r#"name="models_toml""#),
        "missing <textarea> for models_toml"
    );
    // Verify both command dialog args render as <textarea>
    let dialog_start = html
        .find(r#"action="/web/commands/atelier.register_revision""#)
        .expect("register_revision form");
    let dialog_end = html[dialog_start..].find("</dialog>").expect("closing dialog") + dialog_start;
    let dialog_html = &html[dialog_start..dialog_end];
    assert!(
        dialog_html.contains("<textarea")
            && dialog_html.contains(r#"name="manifest_toml""#)
            && dialog_html.contains(r#"name="models_toml""#),
        "register_revision dialog must render <textarea> for *_toml args"
    );

    // Verify #atelier-preview-form renders OUTSIDE #app-region
    let app_region_start = html.find(r#"id="app-region""#).expect("app-region");
    let app_region_end = html[app_region_start..]
        .find("</main>")
        .expect("closing </main>")
        + app_region_start;
    let preview_form_pos = html
        .find(r#"id="atelier-preview-form""#)
        .expect("atelier-preview-form");
    assert!(
        preview_form_pos < app_region_start || preview_form_pos > app_region_end,
        "#atelier-preview-form must render outside #app-region"
    );

    assert!(
        INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES,
        "INLINE_JS is {} bytes, exceeds {} cap",
        INLINE_JS.len(),
        INLINE_SCRIPT_MAX_BYTES
    );
}

#[tokio::test]
async fn atelier_preview_endpoint_returns_diagnostics_enforces_csrf_and_preserves_zero_js_fallback()
{
    let auth = test_auth();
    let cookie = format!("{SESSION_COOKIE_NAME}={VALID_TOKEN}");

    // 1. Valid fetch POST -> 200 OK HTML fragment with sha256 and unit count
    let valid_backend = Arc::new(PreviewBackend::with_result(Ok(FormaPreviewResult {
        valid: true,
        forma_ir_sha256: Some("deadbeef01234567".to_string()),
        compiled_sql_units: 3,
        diagnostics: vec![],
    })));
    let valid_app = build_web_router(WebSurfaceState {
        backend: valid_backend,
        verifier: Arc::new(FakeVerifier { auth: auth.clone() }),
    });

    let resp_fetch = valid_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/apps/atelier/preview")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .header("x-requested-with", "fetch")
                .body(Body::from(
                    "manifest_toml=schema+%3D+%22inv%22&models_toml=%5Bentities%5D&expected_sha256=",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_fetch.status(), StatusCode::OK);
    let frag = String::from_utf8(
        to_bytes(resp_fetch.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(frag.contains("deadbeef01234567"));
    assert!(frag.contains('3'));
    assert!(!frag.contains("<!DOCTYPE html>"));

    // 2. Cookie-authenticated POST without Origin -> 403 Forbidden
    let resp_no_origin = valid_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/apps/atelier/preview")
                .header(header::COOKIE, &cookie)
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("manifest_toml=a&models_toml=b"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_no_origin.status(), StatusCode::FORBIDDEN);

    // 3. Cookie-authenticated POST with mismatched Origin -> 403 Forbidden
    let resp_bad_origin = valid_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/apps/atelier/preview")
                .header(header::COOKIE, &cookie)
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("manifest_toml=a&models_toml=b"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_bad_origin.status(), StatusCode::FORBIDDEN);

    // 4. Body of 256 KiB + 1 byte -> 413 Payload Too Large
    let oversized = vec![b'a'; 256 * 1024 + 1];
    let resp_too_large = valid_app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/apps/atelier/preview")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(oversized))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_too_large.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // 5. Zero-JS form POST with invalid 3VL preview -> 200 OK full page with diagnostic and preserved TOML
    let invalid_backend = Arc::new(PreviewBackend::with_result(Ok(FormaPreviewResult {
        valid: false,
        forma_ir_sha256: None,
        compiled_sql_units: 0,
        diagnostics: vec!["3VL violation: OUTER JOIN is forbidden".to_string()],
    })));
    let invalid_app = build_web_router(WebSurfaceState {
        backend: invalid_backend,
        verifier: Arc::new(FakeVerifier { auth: auth.clone() }),
    });

    let resp_zero_js = invalid_app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/apps/atelier/preview")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "manifest_toml=my_manifest_draft&models_toml=my_models_draft&expected_sha256=",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_zero_js.status(), StatusCode::OK);
    let page = String::from_utf8(
        to_bytes(resp_zero_js.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(page.contains("<!DOCTYPE html>"));
    assert!(page.contains("3VL violation: OUTER JOIN is forbidden"));
    assert!(page.contains("my_manifest_draft"));
    assert!(page.contains("my_models_draft"));

    // 6. Backend returning SurfaceError::forbidden -> 403 Forbidden application/problem+json
    let forbidden_backend = Arc::new(PreviewBackend::with_result(Err(
        SurfaceError::forbidden("Principal lacks atelier_viewer", "atelier-rbac"),
    )));
    let forbidden_app = build_web_router(WebSurfaceState {
        backend: forbidden_backend,
        verifier: Arc::new(FakeVerifier { auth }),
    });

    let resp_forbidden = forbidden_app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/apps/atelier/preview")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .header("x-requested-with", "fetch")
                .body(Body::from("manifest_toml=a&models_toml=b"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_forbidden.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        resp_forbidden.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
}

#[tokio::test]
async fn web_events_terminates_with_revoked_on_401_and_409() {
    for (status_label, err, expected_text) in [
        (
            "401",
            SurfaceError::unauthorized("Expired token", "sse-401"),
            "Session unauthorized or forbidden:",
        ),
        (
            "409",
            SurfaceError::policy_epoch_stale("Stale epoch", "sse-409"),
            "policy_epoch advanced to",
        ),
    ] {
        let auth = test_auth();
        let backend = Arc::new(MultiSchemaBackend::new());
        backend.push_query_error(Some(err));
        let verifier = Arc::new(FakeVerifier { auth: auth.clone() });
        let app = build_web_router(WebSurfaceState {
            backend: backend.clone(),
            verifier,
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/web/events?schema=catalog")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let mut body_stream = resp.into_body().into_data_stream();

        let _ = backend.event_tx.send(EventNotification {
            channel: "pgaaf_catalog_item_created".to_string(),
            contract_id: "catalog.event_item_created".to_string(),
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            payload: json!({}),
            causal_token: None,
            outbox_seq: None,
        });

        let mut buf = String::new();
        tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(chunk) = StreamExt::next(&mut body_stream).await {
                match chunk {
                    Ok(bytes) => {
                        let bytes: Bytes = bytes;
                        buf.push_str(&String::from_utf8_lossy(&bytes));
                    }
                    Err(_) => break,
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {status_label} stream termination"));

        assert!(
            buf.contains("event: revoked"),
            "{status_label}: expected event: revoked, got: {buf}"
        );
        assert!(
            buf.contains(expected_text),
            "{status_label}: expected '{expected_text}', got: {buf}"
        );
    }

    // Other status (e.g. 404) skips the tick and keeps the stream open
    let auth = test_auth();
    let backend = Arc::new(MultiSchemaBackend::new());
    backend.push_query_error(Some(SurfaceError::not_found(
        "Transient 404",
        "sse-404",
    )));
    let verifier = Arc::new(FakeVerifier { auth: auth.clone() });
    let app = build_web_router(WebSurfaceState {
        backend: backend.clone(),
        verifier,
    });

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web/events?schema=catalog")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let mut body_stream = resp.into_body().into_data_stream();

    let notif = EventNotification {
        channel: "pgaaf_catalog_item_created".to_string(),
        contract_id: "catalog.event_item_created".to_string(),
        tenant_id: auth.tenant_id,
        app_instance_id: auth.app_instance_id,
        payload: json!({}),
        causal_token: None,
        outbox_seq: None,
    };
    let _ = backend.event_tx.send(notif.clone());

    // First tick hits 404 and skips without closing
    let skipped =
        tokio::time::timeout(Duration::from_millis(150), StreamExt::next(&mut body_stream))
            .await;
    assert!(skipped.is_err(), "404 tick should skip and keep stream open");

    // Second tick succeeds and emits event: app
    let _ = backend.event_tx.send(notif);
    let mut buf = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(Ok(chunk)) = StreamExt::next(&mut body_stream).await {
            let chunk: Bytes = chunk;
            buf.push_str(&String::from_utf8_lossy(&chunk));
            if buf.contains("event: app") {
                break;
            }
        }
    })
    .await
    .expect("stream should remain open and emit event: app on next tick");
    assert!(buf.contains("event: app"));
    assert!(!buf.contains("event: revoked"));
}

#[tokio::test]
async fn web_surface_emits_503_with_retry_after_1_when_backend_is_saturated() {
    struct SaturatedBackend;

    #[async_trait]
    impl SurfaceBackend for SaturatedBackend {
        async fn discover(
            &self,
            _auth: &AuthContext,
            _surface: &str,
            _major_version: i32,
            _tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            Err(SurfaceError::service_unavailable(
                "Database connection budget is exhausted. Retry the request after the Retry-After interval.",
                "web-503",
            ))
        }

        async fn execute_command(
            &self,
            _auth: &AuthContext,
            _req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            Err(SurfaceError::service_unavailable("saturated", "web-503"))
        }

        async fn execute_query(
            &self,
            _auth: &AuthContext,
            _req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            Err(SurfaceError::service_unavailable("saturated", "web-503"))
        }

        async fn subscribe_events(
            &self,
            _auth: &AuthContext,
            _contract_id: &str,
        ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
            Err(SurfaceError::service_unavailable("saturated", "web-503"))
        }

        fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
            let (_tx, rx) = broadcast::channel(1);
            rx
        }
    }

    let auth = test_auth();
    let app = build_web_router(WebSurfaceState {
        backend: Arc::new(SaturatedBackend),
        verifier: Arc::new(FakeVerifier { auth }),
    });

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(resp.headers().get(header::RETRY_AFTER).unwrap(), "1");
    assert_eq!(
        resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
}

#[tokio::test]
async fn web_surface_emits_429_with_computed_retry_after_header() {
    struct RateLimitedBackend;

    #[async_trait]
    impl SurfaceBackend for RateLimitedBackend {
        async fn discover(
            &self,
            _auth: &AuthContext,
            _surface: &str,
            _major_version: i32,
            _tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            let problem = pgaaf_foundation::ProblemDetails {
                r#type: "urn:pgaaf:error:quota-exceeded".to_string(),
                title: "Quota Exceeded".to_string(),
                status: 429,
                instance: "web-429".to_string(),
                cli_exit_code: 75,
                mcp_is_error: true,
                retryable: true,
                detail: "Write rate limit exceeded".to_string(),
                correlation_id: "web-429".to_string(),
                quota_dimension: Some("write_rate".to_string()),
                limit: Some(2),
                current: Some(2),
                retry_after_secs: Some(7),
                conflict: None,
            };
            Err(SurfaceError::from_problem(problem))
        }

        async fn execute_command(
            &self,
            _auth: &AuthContext,
            _req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            Err(SurfaceError::service_unavailable("unused", "web-429"))
        }

        async fn execute_query(
            &self,
            _auth: &AuthContext,
            _req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            Err(SurfaceError::service_unavailable("unused", "web-429"))
        }

        async fn subscribe_events(
            &self,
            _auth: &AuthContext,
            _contract_id: &str,
        ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
            Err(SurfaceError::service_unavailable("unused", "web-429"))
        }

        fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
            let (_tx, rx) = broadcast::channel(1);
            rx
        }
    }

    let auth = test_auth();
    let app = build_web_router(WebSurfaceState {
        backend: Arc::new(RateLimitedBackend),
        verifier: Arc::new(FakeVerifier { auth }),
    });

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.headers().get(header::RETRY_AFTER).unwrap(), "7");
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

#[tokio::test]
async fn web_command_p0009_renders_conflict_dialog_with_reapply_and_reload_only_fallback() {
    let auth = test_auth();
    let backend = Arc::new(ConflictAndBackfillBackend::new());
    let app = build_web_router(WebSurfaceState {
        backend: backend.clone(),
        verifier: Arc::new(FakeVerifier { auth }),
    });

    // 1. With server_head + expected_ledger_seq -> 409 text/html with <dialog open id="conflict-dialog"> and Reapply form
    let orig_idem = Uuid::now_v7().to_string();
    *backend.command_error.lock().unwrap() = Some(make_p0009_error(Some(json!({
        "work_item_id": "01950000-0000-7000-8000-000000000001",
        "status": "assigned",
        "assignee": "alice",
        "ledger_seq": 3
    }))));

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/commands/desk.assign_work_item")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "work_item_id=01950000-0000-7000-8000-000000000001&assignee=bob&expected_ledger_seq=2&idempotency_key={orig_idem}"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let ct = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(ct.contains("text/html"), "expected text/html, got {ct}");

    // Verify submitted idempotency_key was used on CommandRequest and stripped from payload
    {
        let cmds = backend.commands.lock().unwrap();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].idempotency_key.0, orig_idem);
        assert!(cmds[0].payload.get("idempotency_key").is_none());
    }

    let html = String::from_utf8(
        to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains(r#"<dialog open id="conflict-dialog""#));
    assert!(html.contains("alice"));
    assert!(html.contains(r#"href="/web""#));
    assert!(html.contains(r#"action="/web/commands/desk.assign_work_item""#));
    assert!(html.contains(r#"name="expected_ledger_seq" value="3""#));
    assert!(html.contains(r#"name="assignee" value="bob""#));
    assert!(html.contains(r#"name="idempotency_key" value=""#));
    assert!(
        !html.contains(&orig_idem),
        "reapply form must mint a fresh idempotency_key"
    );

    // 2. With server_head: None -> 409 text/html Reload-only dialog (no Reapply form)
    *backend.command_error.lock().unwrap() = Some(make_p0009_error(None));
    let resp_reload_only = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/commands/desk.assign_work_item")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "work_item_id=01950000-0000-7000-8000-000000000001&assignee=bob&expected_ledger_seq=2",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_reload_only.status(), StatusCode::CONFLICT);
    let html_ro = String::from_utf8(
        to_bytes(resp_reload_only.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html_ro.contains(r#"<dialog open id="conflict-dialog""#));
    assert!(html_ro.contains(r#"href="/web""#));
    assert!(!html_ro.contains("conflict-reapply-form"));

    // 3. With Accept: application/json -> 409 application/problem+json
    *backend.command_error.lock().unwrap() = Some(make_p0009_error(None));
    let resp_json = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/web/commands/desk.assign_work_item")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(header::ACCEPT, "application/json")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "work_item_id=01950000-0000-7000-8000-000000000001&assignee=bob&expected_ledger_seq=2",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_json.status(), StatusCode::CONFLICT);
    assert_eq!(
        resp_json.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
}

#[tokio::test]
async fn web_events_backfill_dedup_resync_invalid_cursor_and_evict_watch_wildcard_lag() {
    let auth = test_auth();
    let backend = Arc::new(ConflictAndBackfillBackend::new());
    let app = build_web_router(WebSurfaceState {
        backend: backend.clone(),
        verifier: Arc::new(FakeVerifier { auth: auth.clone() }),
    });

    // 0. INLINE_JS budget and causally fenced resync reload listener
    assert!(INLINE_JS.len() <= INLINE_SCRIPT_MAX_BYTES);
    assert!(INLINE_JS.contains("es.addEventListener('resync',"));
    assert!(INLINE_JS.contains("latest_cursor"));
    assert!(INLINE_JS.contains("after_token"));

    // 1. Invalid Last-Event-ID -> 400 ProblemDetails
    let resp_bad = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/web/events")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "not-a-cursor")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);

    // 2. Stale policy_epoch -> 409
    *backend.verify_epoch_result.lock().unwrap() =
        Err(SurfaceError::policy_epoch_stale("epoch stale", "web-sse"));
    let resp_409 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/web/events")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_409.status(), StatusCode::CONFLICT);
    *backend.verify_epoch_result.lock().unwrap() = Ok(());

    // 3. Valid Last-Event-ID backfill -> coalesced board+state with id: + dedup of seq=7
    let bf_ev = EventNotification {
        channel: "pgaaf_desk".to_string(),
        contract_id: "desk.event_work_item_assigned".to_string(),
        tenant_id: auth.tenant_id,
        app_instance_id: auth.app_instance_id,
        payload: json!({ "seq": 7 }),
        causal_token: Some(CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/50").unwrap(),
        }),
        outbox_seq: Some(7),
    };
    *backend.backfill_result.lock().unwrap() = Some(Ok(pgaaf_foundation::SseBackfillResult {
        resync_required: false,
        resync_reason: None,
        server_tli: 1,
        latest_cursor: "1:0/50:7".to_string(),
        events: vec![bf_ev.clone()],
    }));

    let resp_bf = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/web/events")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "1:0/10:5")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_bf.status(), StatusCode::OK);
    let mut bf_stream = resp_bf.into_body().into_data_stream();

    let mut bf_buf = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(Ok(chunk)) = StreamExt::next(&mut bf_stream).await {
            let chunk: Bytes = chunk;
            bf_buf.push_str(&String::from_utf8_lossy(&chunk));
            if bf_buf.contains("event: board") && bf_buf.contains("event: state") {
                break;
            }
        }
    })
    .await
    .expect("backfill board + state");
    assert!(bf_buf.contains("id: 1:0/50:7"), "got: {bf_buf}");

    // Duplicate seq=7 over live broadcast must be skipped
    let _ = backend.event_tx.send(bf_ev);
    let dup = tokio::time::timeout(Duration::from_millis(120), StreamExt::next(&mut bf_stream))
        .await;
    assert!(dup.is_err(), "duplicate outbox_seq 7 must be skipped");

    // Wildcard eviction sentinel (PrincipalId(Uuid::nil())) must revoke and close
    let _ = backend.eviction_tx.send((PrincipalId(Uuid::nil()), i64::MAX));
    let mut rev_buf = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(chunk) = StreamExt::next(&mut bf_stream).await {
            match chunk {
                Ok(bytes) => {
                    let bytes: Bytes = bytes;
                    rev_buf.push_str(&String::from_utf8_lossy(&bytes));
                }
                Err(_) => break,
            }
        }
    })
    .await
    .expect("wildcard eviction must revoke and close stream");
    assert!(rev_buf.contains("event: revoked"), "got: {rev_buf}");

    // 4. Resync on backfill resync_required
    *backend.backfill_result.lock().unwrap() = Some(Ok(pgaaf_foundation::SseBackfillResult {
        resync_required: true,
        resync_reason: Some("retention_gap".to_string()),
        server_tli: 1,
        latest_cursor: "1:0/60:8".to_string(),
        events: vec![],
    }));
    let resp_resync = app
        .oneshot(
            Request::builder()
                .uri("/web/events")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "1:0/10:1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_resync.status(), StatusCode::OK);
    let mut rs_stream = resp_resync.into_body().into_data_stream();
    let rs_chunk = tokio::time::timeout(Duration::from_secs(2), StreamExt::next(&mut rs_stream))
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let rs_text = String::from_utf8_lossy(&rs_chunk);
    assert!(rs_text.contains("event: resync"), "got: {rs_text}");
    assert!(rs_text.contains("retention_gap"), "got: {rs_text}");
}

#[tokio::test]
async fn web_events_does_not_treat_p0009_conflict_as_revocation() {
    let auth = test_auth();
    let backend = Arc::new(MultiSchemaBackend::new());
    backend.push_query_error(Some(make_p0009_error(None)));
    let app = build_web_router(WebSurfaceState {
        backend: backend.clone(),
        verifier: Arc::new(FakeVerifier { auth: auth.clone() }),
    });

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/web/events?schema=catalog")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let mut body_stream = resp.into_body().into_data_stream();

    let notif = EventNotification {
        channel: "pgaaf_catalog_item_created".to_string(),
        contract_id: "catalog.event_item_created".to_string(),
        tenant_id: auth.tenant_id,
        app_instance_id: auth.app_instance_id,
        payload: json!({}),
        causal_token: None,
        outbox_seq: None,
    };
    let _ = backend.event_tx.send(notif.clone());

    // P0009 409 must NOT emit event: revoked or close the stream
    let skipped =
        tokio::time::timeout(Duration::from_millis(150), StreamExt::next(&mut body_stream)).await;
    assert!(skipped.is_err(), "P0009 409 must not revoke /web/events");

    // Subsequent tick succeeds and emits event: app
    let _ = backend.event_tx.send(notif);
    let mut buf = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(Ok(chunk)) = StreamExt::next(&mut body_stream).await {
            let chunk: Bytes = chunk;
            buf.push_str(&String::from_utf8_lossy(&chunk));
            if buf.contains("event: app") {
                break;
            }
        }
    })
    .await
    .expect("stream must stay open after P0009");
    assert!(buf.contains("event: app"));
    assert!(!buf.contains("event: revoked"));
}

#[tokio::test]
async fn web_index_and_app_pages_carry_after_token_query_param_into_query_fence() {
    let auth = test_auth();
    let backend = Arc::new(MultiSchemaBackend::new());
    let app = build_web_router(WebSurfaceState {
        backend: backend.clone(),
        verifier: Arc::new(FakeVerifier { auth }),
    });

    let expected = Some(CausalToken {
        timeline_id: 2,
        lsn: PgLsn::parse("0/90").unwrap(),
    });

    let resp_index = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/web?after_token=2:0/90")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_index.status(), StatusCode::OK);

    let resp_app = app
        .oneshot(
            Request::builder()
                .uri("/web/apps/catalog?after_token=2:0/90")
                .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_app.status(), StatusCode::OK);

    let tokens = backend.recorded_query_tokens.lock().unwrap().clone();
    assert_eq!(tokens, vec![expected, expected]);
}
