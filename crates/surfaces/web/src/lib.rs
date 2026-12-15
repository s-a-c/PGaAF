#![forbid(unsafe_code)]

mod auth;
mod router;
mod views;

pub use auth::{SESSION_COOKIE_NAME, verify_same_origin};
pub use router::{WebSurfaceState, build_web_router};
pub use views::{INLINE_JS, INLINE_SCRIPT_MAX_BYTES, WorkItemRow};

use pgaaf_foundation::SurfaceEnvelope;

pub fn surface_id() -> &'static str {
    "web"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use axum::Router;
    use axum::body::{Body, Bytes, to_bytes};
    use axum::http::{Method, Request, StatusCode, header};
    use futures_util::StreamExt;
    use pgaaf_foundation::{AppInstanceId, CausalToken, PgLsn, PrincipalId, TenantId};
    use pgaaf_foundation::{
        AuthContext, BearerTokenVerifier, CommandRequest, CommandResponse, DiscoveredOperation,
        DiscoveryEnvelope, EventNotification, QueryRequest, QueryResponse, SurfaceBackend,
        SurfaceError,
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
                    returns: "jsonb".to_string(),
                    idempotent: true,
                    read_only: false,
                    is_resource: false,
                    resource_key_columns: vec![],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                }],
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
        assert!(script_body.contains("EventSource('/web/events')"));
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
            }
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
                        returns: "jsonb".to_string(),
                        idempotent: true,
                        read_only: false,
                        is_resource: false,
                        resource_key_columns: vec![],
                        is_task: false,
                        mcp_tier: "core".to_string(),
                    },
                ],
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
}
