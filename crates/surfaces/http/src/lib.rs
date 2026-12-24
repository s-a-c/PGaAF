#![forbid(unsafe_code)]

pub mod openapi;
pub mod router;

pub use openapi::{op_args_to_json_schema, project_openapi_3_1};
pub use router::{HttpSurfaceState, RequestAuthenticator, build_http_router, problem_response};

use pgaaf_foundation::{ProblemDetails, SurfaceEnvelope};

pub fn surface_id() -> &'static str {
    "http"
}

pub fn http_status_for_error(err: &ProblemDetails) -> u16 {
    err.status
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{HeaderMap, Request, StatusCode, header};
    use pgaaf_foundation::{AppInstanceId, CausalToken, PgLsn, PrincipalId, TenantId, Uuid};
    use pgaaf_foundation::{
        AuthContext, COMMIT_TOKEN_HEADER, CommandRequest, CommandResponse, DiscoveredOperation,
        DiscoveryEnvelope, EventNotification, IDEMPOTENCY_KEY_HEADER, QueryRequest, QueryResponse,
        SurfaceBackend, SurfaceError,
    };
    use serde_json::{Value, json};
    use std::sync::Arc;
    use tokio::sync::broadcast;
    use tower::ServiceExt;

    struct MockAuth;

    #[async_trait]
    impl RequestAuthenticator for MockAuth {
        async fn authenticate(&self, headers: &HeaderMap) -> Result<AuthContext, SurfaceError> {
            let auth = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            if auth != "Bearer test-token" {
                return Err(SurfaceError::unauthorized("Missing or invalid bearer", "c-auth"));
            }
            Ok(AuthContext {
                tenant_id: TenantId(Uuid::from_u128(1)),
                app_instance_id: AppInstanceId(Uuid::from_u128(2)),
                principal_id: PrincipalId(Uuid::from_u128(3)),
                roles: vec!["desk_operator".into()],
                policy_epoch: 7,
                traceparent: None,
            })
        }
    }

    struct MockBackend;

    #[async_trait]
    impl SurfaceBackend for MockBackend {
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
                policy_epoch: 7,
                operations: vec![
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
                        summary: "Get a work item".into(),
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
                ],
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
                payload: json!({
                    "contract_id": req.contract_id,
                    "idempotency_key": req.idempotency_key.0,
                    "replayed": false
                }),
                causal_token: CausalToken {
                    timeline_id: 1,
                    lsn: PgLsn::parse("0/1A2B3C40").unwrap(),
                },
                replayed: false,
                policy_epoch: 7,
            })
        }

        async fn execute_query(
            &self,
            _auth: &AuthContext,
            req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            Ok(QueryResponse {
                payload: json!({
                    "contract_id": req.contract_id,
                    "resource_key": req.resource_key,
                }),
                causal_token: req.causal_token,
                policy_epoch: 7,
                read_route: "standby_wait_for_lsn".into(),
            })
        }

        async fn subscribe_events(
            &self,
            _auth: &AuthContext,
            _contract_id: &str,
        ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
            let (_tx, rx) = broadcast::channel(8);
            Ok(rx)
        }
    }

    fn test_router() -> axum::Router {
        build_http_router(HttpSurfaceState {
            backend: Arc::new(MockBackend),
            authenticator: Arc::new(MockAuth),
            public_base_url: "http://127.0.0.1:8080".into(),
        })
    }

    #[tokio::test]
    async fn unauthenticated_returns_rfc9457_with_www_authenticate_metadata() {
        let app = test_router();
        let resp = app
            .oneshot(Request::builder().uri("/openapi.json").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/problem+json"
        );
        let www = resp
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(www.contains("/.well-known/oauth-protected-resource"));
    }

    #[tokio::test]
    async fn openapi_projection_and_command_causal_token_work() {
        let app = test_router();
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/openapi.json")
                    .header(header::AUTHORIZATION, "Bearer test-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(doc["openapi"], "3.1.0");
        assert!(doc["paths"]["/v3/commands/desk.create_work_item"]["post"].is_object());
        assert!(doc["paths"]["/v3/resources/desk.get_work_item/{key}"]["get"].is_object());

        let cmd_resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v3/commands/desk.create_work_item")
                    .header(header::AUTHORIZATION, "Bearer test-token")
                    .header(IDEMPOTENCY_KEY_HEADER, "idem-1")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"title":"Ship M3","priority":1}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cmd_resp.status(), StatusCode::ACCEPTED);
        assert_eq!(
            cmd_resp.headers().get(COMMIT_TOKEN_HEADER).unwrap(),
            "1:0/1A2B3C40"
        );
    }

    #[test]
    fn service_unavailable_problem_response_emits_503_and_retry_after_1() {
        let err = SurfaceError::service_unavailable(
            "Database connection budget is exhausted. Retry the request after the Retry-After interval.",
            "cid-503",
        );
        assert_eq!(err.problem.status, 503);
        assert_eq!(err.problem.r#type, "urn:pgaaf:error:service_unavailable");
        assert_eq!(err.problem.title, "Service Unavailable");
        assert!(err.problem.retryable);
        assert_eq!(err.problem.cli_exit_code, 75);

        let resp = problem_response(&err.problem, "http://127.0.0.1:8080");
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/problem+json"
        );
        assert_eq!(resp.headers().get(header::RETRY_AFTER).unwrap(), "1");
    }

    struct BackfillHttpBackend {
        event_tx: broadcast::Sender<EventNotification>,
        eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
        backfill_result: std::sync::Mutex<Option<Result<pgaaf_foundation::SseBackfillResult, SurfaceError>>>,
        verify_epoch_result: std::sync::Mutex<Result<(), SurfaceError>>,
    }

    impl BackfillHttpBackend {
        fn new() -> Self {
            let (event_tx, _) = broadcast::channel(32);
            let (eviction_tx, _) = broadcast::channel(16);
            Self {
                event_tx,
                eviction_tx,
                backfill_result: std::sync::Mutex::new(None),
                verify_epoch_result: std::sync::Mutex::new(Ok(())),
            }
        }
    }

    #[async_trait]
    impl SurfaceBackend for BackfillHttpBackend {
        async fn discover(
            &self,
            auth: &AuthContext,
            surface: &str,
            major: i32,
            tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            MockBackend.discover(auth, surface, major, tier).await
        }

        async fn execute_command(
            &self,
            auth: &AuthContext,
            req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            MockBackend.execute_command(auth, req).await
        }

        async fn execute_query(
            &self,
            auth: &AuthContext,
            req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            MockBackend.execute_query(auth, req).await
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

    #[tokio::test]
    async fn http_events_rejects_invalid_last_event_id_and_stale_epoch() {
        let backend = Arc::new(BackfillHttpBackend::new());
        let app = build_http_router(HttpSurfaceState {
            backend: backend.clone(),
            authenticator: Arc::new(MockAuth),
            public_base_url: "http://127.0.0.1:8080".into(),
        });

        // 1. Malformed Last-Event-ID -> 400 ProblemDetails
        let resp_bad = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v3/events/all")
                    .header(header::AUTHORIZATION, "Bearer test-token")
                    .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "bad-cursor")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);
        let bytes = axum::body::to_bytes(resp_bad.into_body(), 64 * 1024)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body["detail"],
            "Invalid Last-Event-ID cursor 'bad-cursor'. Expected <tli>:<lsn>:<seq>."
        );

        // 2. Stale policy_epoch without cursor -> 409 Policy Epoch Stale
        *backend.verify_epoch_result.lock().unwrap() =
            Err(SurfaceError::policy_epoch_stale("epoch stale", "http-sse"));
        let resp_409 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v3/events/all")
                    .header(header::AUTHORIZATION, "Bearer test-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_409.status(), StatusCode::CONFLICT);

        // 3. Stale policy_epoch with cursor -> 409 Policy Epoch Stale from read_sse_backfill
        *backend.backfill_result.lock().unwrap() =
            Some(Err(SurfaceError::policy_epoch_stale("epoch stale", "http-sse")));
        let resp_409_bf = app
            .oneshot(
                Request::builder()
                    .uri("/v3/events/all")
                    .header(header::AUTHORIZATION, "Bearer test-token")
                    .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "1:0/10:5")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_409_bf.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn http_events_backfills_deduplicates_and_emits_resync() {
        use futures_util::StreamExt;
        use std::time::Duration;

        let backend = Arc::new(BackfillHttpBackend::new());
        let tenant_id = TenantId(Uuid::from_u128(1));
        let instance_id = AppInstanceId(Uuid::from_u128(2));

        let bf_event = EventNotification {
            channel: "pgaaf_desk".to_string(),
            contract_id: "desk.event_work_item_created".to_string(),
            tenant_id,
            app_instance_id: instance_id,
            payload: json!({ "seq": 10 }),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/20").unwrap(),
            }),
            outbox_seq: Some(10),
        };
        *backend.backfill_result.lock().unwrap() = Some(Ok(pgaaf_foundation::SseBackfillResult {
            resync_required: false,
            resync_reason: None,
            server_tli: 1,
            latest_cursor: "1:0/20:10".to_string(),
            events: vec![bf_event.clone()],
        }));

        let app = build_http_router(HttpSurfaceState {
            backend: backend.clone(),
            authenticator: Arc::new(MockAuth),
            public_base_url: "http://127.0.0.1:8080".into(),
        });

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v3/events/all")
                    .header(header::AUTHORIZATION, "Bearer test-token")
                    .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "1:0/10:5")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let mut body_stream = resp.into_body().into_data_stream();

        // First frame must be backfilled delta with id: 1:0/20:10
        let first_chunk = tokio::time::timeout(Duration::from_secs(2), body_stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let first_text = String::from_utf8_lossy(&first_chunk);
        assert!(first_text.contains("event: delta"), "got: {first_text}");
        assert!(first_text.contains("id: 1:0/20:10"), "got: {first_text}");

        // Send duplicate seq=10 -> must be skipped by HashSet dedup
        let _ = backend.event_tx.send(bf_event);
        let skipped =
            tokio::time::timeout(Duration::from_millis(120), body_stream.next()).await;
        assert!(skipped.is_err(), "duplicate outbox_seq 10 must be skipped");

        // Send new seq=11 -> must be emitted with id: 1:0/30:11
        let _ = backend.event_tx.send(EventNotification {
            channel: "pgaaf_desk".to_string(),
            contract_id: "desk.event_work_item_created".to_string(),
            tenant_id,
            app_instance_id: instance_id,
            payload: json!({ "seq": 11 }),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/30").unwrap(),
            }),
            outbox_seq: Some(11),
        });
        let next_chunk = tokio::time::timeout(Duration::from_secs(2), body_stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let next_text = String::from_utf8_lossy(&next_chunk);
        assert!(next_text.contains("event: delta"), "got: {next_text}");
        assert!(next_text.contains("id: 1:0/30:11"), "got: {next_text}");

        // Resync case
        *backend.backfill_result.lock().unwrap() = Some(Ok(pgaaf_foundation::SseBackfillResult {
            resync_required: true,
            resync_reason: Some("tli_mismatch".to_string()),
            server_tli: 2,
            latest_cursor: "2:0/40:12".to_string(),
            events: vec![],
        }));
        let resp_resync = app
            .oneshot(
                Request::builder()
                    .uri("/v3/events/all")
                    .header(header::AUTHORIZATION, "Bearer test-token")
                    .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "1:0/20:10")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_resync.status(), StatusCode::OK);
        let mut resync_stream = resp_resync.into_body().into_data_stream();
        let resync_chunk = tokio::time::timeout(Duration::from_secs(2), resync_stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let resync_text = String::from_utf8_lossy(&resync_chunk);
        assert!(resync_text.contains("event: resync"), "got: {resync_text}");
        assert!(resync_text.contains("tli_mismatch"), "got: {resync_text}");
        assert!(resync_text.contains("2:0/40:12"), "got: {resync_text}");
    }
}
