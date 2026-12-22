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
}
