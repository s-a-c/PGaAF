#![forbid(unsafe_code)]

mod codec;
mod optional;
mod regex;
mod router;

pub use codec::{
    A2UI_VERSION, AgentToRendererEnvelope, AgentToRendererMessage, CallAgentFunctionPayload,
    CallBinding, CallRendererFunctionPayload, ComponentNode, ComponentType, CreateSurfacePayload,
    DataModelOp, DeleteSurfacePayload, LEDGERDESK_CATALOG_ID, LEDGERDESK_SURFACE_ID, PathBinding,
    RendererToAgentEnvelope, RendererToAgentMessage, StringOrPath, UpdateComponentsPayload,
    UpdateDataModelPayload, UserActionPayload, ValidatedAction, WorkItemDataModel,
    canonical_json_and_sha256, decode_and_validate_action, parse_uuid_v7_idempotency_key,
    project_components, project_components_for_schema, project_create_surface,
    project_create_surface_for_schema, project_delete_surface, project_delete_surface_for_schema,
    project_records_data_model, project_work_items_data_model, sha256_hex, surface_id_for_schema,
    to_canonical_json,
};
pub use optional::{A2uiOptional, assert_no_raw_null};
pub use regex::{
    PORTABLE_CLIENT_REGEX_MAX_CODE_POINTS, PortableClientRegex, RegexValidationError,
    validate_portable_client_regex,
};
pub use router::{A2uiSurfaceState, build_a2ui_router};

use pgaaf_foundation::SurfaceEnvelope;

pub fn surface_id() -> &'static str {
    "a2ui"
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
        AuthContext, BearerTokenVerifier, COMMIT_TOKEN_HEADER, CommandRequest, CommandResponse,
        DiscoveredOperation, DiscoveryEnvelope, EventNotification, IDEMPOTENCY_KEY_HEADER,
        QueryRequest, QueryResponse, SurfaceBackend, SurfaceError,
    };
    use serde_json::{Value, json};
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::sync::broadcast;
    use tower::ServiceExt;
    use uuid::Uuid;

    const VALID_TOKEN: &str = "eyJhbGciOiJFZERTQSJ9.a2ui-valid-jwt.sig";

    const COMMON_TYPES_SCHEMA: &str = include_str!("../schemas/v1_0/common_types.json");
    const CATALOG_SCHEMA: &str = include_str!("../schemas/v1_0/catalog.json");
    const AGENT_TO_RENDERER_SCHEMA: &str = include_str!("../schemas/v1_0/agent_to_renderer.json");
    const RENDERER_TO_AGENT_SCHEMA: &str = include_str!("../schemas/v1_0/renderer_to_agent.json");

    fn build_validator(root_schema_str: &str) -> jsonschema::Validator {
        let common: Value = serde_json::from_str(COMMON_TYPES_SCHEMA).expect("common_types.json");
        let catalog: Value = serde_json::from_str(CATALOG_SCHEMA).expect("catalog.json");
        let root: Value = serde_json::from_str(root_schema_str).expect("root schema json");

        jsonschema::draft202012::options()
            .with_resource(
                "https://a2ui.org/schemas/v1_0/common_types.json",
                jsonschema::Resource::from_contents(common).expect("common_types resource"),
            )
            .with_resource(
                "https://a2ui.org/schemas/v1_0/catalog.json",
                jsonschema::Resource::from_contents(catalog).expect("catalog resource"),
            )
            .build(&root)
            .expect("compile Draft 2020-12 validator")
    }

    fn agent_to_renderer_validator() -> jsonschema::Validator {
        build_validator(AGENT_TO_RENDERER_SCHEMA)
    }

    fn renderer_to_agent_validator() -> jsonschema::Validator {
        build_validator(RENDERER_TO_AGENT_SCHEMA)
    }

    fn sample_discovery(policy_epoch: i64) -> DiscoveryEnvelope {
        DiscoveryEnvelope {
            schema_version: "3.2".to_string(),
            surface: "a2ui".to_string(),
            policy_epoch,
            operations: vec![
                DiscoveredOperation {
                    contract_id: "desk.assign_work_item".to_string(),
                    schema: "desk".to_string(),
                    proc: "assign_work_item".to_string(),
                    primitive: "command".to_string(),
                    summary: "Assign work item".to_string(),
                    args: "(work_item_id uuid, assignee text, expected_ledger_seq bigint)"
                        .to_string(),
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
                    contract_id: "desk.create_work_item".to_string(),
                    schema: "desk".to_string(),
                    proc: "create_work_item".to_string(),
                    primitive: "command".to_string(),
                    summary: "Create work item".to_string(),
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
                    is_resource: true,
                    resource_key_columns: vec!["work_item_id".to_string()],
                    is_task: false,
                    mcp_tier: "core".to_string(),
                },
            ],
            type_catalog: pgaaf_foundation::TypeCatalog::default(),
            error_catalog: vec![],
        }
    }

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
                    Err(SurfaceError::unauthorized(
                        "Invalid test bearer token",
                        "test-auth",
                    ))
                }
            })
        }
    }

    struct FakeBackend {
        items: Mutex<Vec<Value>>,
        commands: Mutex<Vec<CommandRequest>>,
        event_tx: broadcast::Sender<EventNotification>,
        eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
    }

    impl FakeBackend {
        fn new() -> Self {
            let (event_tx, _) = broadcast::channel(32);
            let (eviction_tx, _) = broadcast::channel(16);
            Self {
                items: Mutex::new(vec![json!({
                    "work_item_id": "01950000-0000-7000-8000-000000000001",
                    "title": "Audit A2UI wire schema",
                    "status": "open",
                    "assignee": "unassigned",
                    "priority": 1,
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
            _surface: &str,
            _major_version: i32,
            _tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            Ok(sample_discovery(auth.policy_epoch))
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
                    "work_item_id": "01950000-0000-7000-8000-000000000002",
                    "title": title,
                    "status": "open",
                    "assignee": "alice",
                    "note": "Created via A2UI",
                    "priority": priority,
                    "ledger_seq": 2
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
                payload: Value::Array(items),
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
        let router = build_a2ui_router(A2uiSurfaceState {
            backend: backend.clone(),
            verifier,
        });
        (router, backend, auth)
    }

    #[test]
    fn optional_wrapper_emits_zero_raw_null_and_delete_key_emits_explicit_null() {
        let none_val = serde_json::to_value(A2uiOptional::<String>::none()).unwrap();
        assert_eq!(none_val, json!({ "is_some": false }));
        assert!(!none_val.to_string().contains("null"));

        let some_val = serde_json::to_value(A2uiOptional::some("note".to_string())).unwrap();
        assert_eq!(some_val, json!({ "is_some": true, "value": "note" }));

        let rt_none: A2uiOptional<String> = serde_json::from_value(none_val).unwrap();
        assert_eq!(rt_none, A2uiOptional::none());
        let rt_some: A2uiOptional<String> = serde_json::from_value(some_val).unwrap();
        assert_eq!(rt_some, A2uiOptional::some("note".to_string()));

        // DataModelOp::Set MUST reject raw null anywhere in the payload
        let err = AgentToRendererEnvelope::update_data_model(
            LEDGERDESK_SURFACE_ID,
            DataModelOp::Set {
                path: "/workItem".to_string(),
                value: json!({ "optionalNote": null }),
            },
        )
        .expect_err("DataModelOp::Set must reject raw null");
        assert_eq!(err.problem.status, 400);

        // DataModelOp::DeleteKey is the ONLY path that emits `"value": null`
        let eviction = AgentToRendererEnvelope::update_data_model(
            LEDGERDESK_SURFACE_ID,
            DataModelOp::DeleteKey {
                path: "/workItem/optionalNote".to_string(),
            },
        )
        .expect("DeleteKey succeeds");
        let eviction_val = serde_json::to_value(&eviction).unwrap();
        assert_eq!(
            eviction_val["agent_to_renderer"]["updateDataModel"]["value"],
            Value::Null
        );

        let validator = agent_to_renderer_validator();
        validator
            .validate(&eviction_val)
            .expect("DeleteKey frame must validate against agent_to_renderer.json");
    }

    #[test]
    fn portable_client_regex_enforces_re2_safety_and_256_code_point_cap() {
        assert!(PortableClientRegex::parse(r"^[A-Za-z0-9 _.-]{1,120}$").is_ok());
        assert!(PortableClientRegex::parse(&"a".repeat(256)).is_ok());
        assert_eq!(
            PortableClientRegex::parse(&"a".repeat(257)),
            Err(RegexValidationError::TooLong { len: 257, max: 256 })
        );
        assert_eq!(
            PortableClientRegex::parse(""),
            Err(RegexValidationError::Empty)
        );
        assert_eq!(
            PortableClientRegex::parse("foo\0bar"),
            Err(RegexValidationError::ContainsNul)
        );
        assert_eq!(
            PortableClientRegex::parse(r"(foo)\1"),
            Err(RegexValidationError::UnsupportedBackreference)
        );
        assert_eq!(
            PortableClientRegex::parse(r"(?=foo)bar"),
            Err(RegexValidationError::UnsupportedLookaround)
        );
        assert_eq!(
            PortableClientRegex::parse(r"(?<=foo)bar"),
            Err(RegexValidationError::UnsupportedLookaround)
        );
        assert_eq!(
            PortableClientRegex::parse(r"(?>foo)"),
            Err(RegexValidationError::UnsupportedAtomicGroup)
        );
        assert_eq!(
            PortableClientRegex::parse(r"a++"),
            Err(RegexValidationError::UnsupportedPossessiveQuantifier)
        );
        assert_eq!(
            PortableClientRegex::parse(r"(unclosed"),
            Err(RegexValidationError::UnbalancedDelimiters)
        );
    }

    #[test]
    fn all_ledgerdesk_frames_validate_against_draft_2020_12_schemas_and_match_golden_sha256() {
        let a2r = agent_to_renderer_validator();
        let r2a = renderer_to_agent_validator();

        let discovery = sample_discovery(1);
        let create = project_create_surface(&discovery);
        let components = project_components(&discovery);
        let items = json!([
            {
                "work_item_id": "01950000-0000-7000-8000-000000000001",
                "title": "Audit A2UI wire schema",
                "status": "open",
                "assignee": "unassigned",
                "priority": 1,
                "ledger_seq": 1
            }
        ]);
        let token = CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/016B3748").unwrap(),
        };
        let data_model = project_work_items_data_model(&items, Some(token), 1).unwrap();
        let delete = project_delete_surface("policy_epoch advanced to 2");
        let call_fn = AgentToRendererEnvelope::call_renderer_function(CallRendererFunctionPayload {
            surface_id: LEDGERDESK_SURFACE_ID.to_string(),
            function: "focusComponent".to_string(),
            args: Some(
                serde_json::from_value(json!({ "componentId": "titleInput" })).unwrap(),
            ),
            call_id: Some("call-1".to_string()),
        });

        for frame in [&create, &components, &data_model, &delete, &call_fn] {
            let val = serde_json::to_value(frame).unwrap();
            a2r.validate(&val)
                .unwrap_or_else(|e| panic!("agent_to_renderer schema failed: {e}\nframe={val}"));
        }

        // Verify zero raw null in data_model canonical JSON
        let (data_json, data_sha) = canonical_json_and_sha256(&data_model).unwrap();
        assert!(
            !data_json.contains("null"),
            "updateDataModel for optional fields must contain zero raw null: {data_json}"
        );
        assert!(data_json.contains(r#""optionalNote":{"is_some":false}"#));
        assert!(data_json.contains(r#""assignee":{"is_some":false}"#));

        // Golden-byte determinism + exact SHA-256 assertions
        let (create_json, create_sha) = canonical_json_and_sha256(&create).unwrap();
        let (components_json, components_sha) = canonical_json_and_sha256(&components).unwrap();
        let (delete_json, delete_sha) = canonical_json_and_sha256(&delete).unwrap();

        // Re-running canonical serialization must produce byte-identical output and SHA-256
        assert_eq!(canonical_json_and_sha256(&create).unwrap(), (create_json.clone(), create_sha.clone()));
        assert_eq!(canonical_json_and_sha256(&components).unwrap(), (components_json.clone(), components_sha.clone()));
        assert_eq!(canonical_json_and_sha256(&data_model).unwrap(), (data_json.clone(), data_sha.clone()));
        assert_eq!(canonical_json_and_sha256(&delete).unwrap(), (delete_json.clone(), delete_sha.clone()));

        // Exact golden canonical bytes & sha256 snapshots for createSurface and deleteSurface
        let expected_create = r#"{"agent_to_renderer":{"createSurface":{"catalogId":"https://a2ui.org/schemas/v1_0/catalog.json","policyEpoch":1,"schemaVersion":"3.2","sendDataModel":true,"surfaceId":"ledgerdesk-work-item","title":"LedgerDesk Work Items"}},"version":"1.0"}"#;
        assert_eq!(create_json, expected_create);
        assert_eq!(create_sha, sha256_hex(expected_create.as_bytes()));

        let expected_delete = r#"{"agent_to_renderer":{"deleteSurface":{"reason":"policy_epoch advanced to 2","surfaceId":"ledgerdesk-work-item"}},"version":"1.0"}"#;
        assert_eq!(delete_json, expected_delete);
        assert_eq!(delete_sha, sha256_hex(expected_delete.as_bytes()));

        // Verify renderer_to_agent frame against renderer_to_agent.json
        let action_env = RendererToAgentEnvelope {
            version: A2UI_VERSION.to_string(),
            renderer_to_agent: RendererToAgentMessage::UserAction(UserActionPayload {
                surface_id: LEDGERDESK_SURFACE_ID.to_string(),
                call: "desk.assign_work_item".to_string(),
                args: Some(json!({
                    "work_item_id": "01950000-0000-7000-8000-000000000001",
                    "assignee": "alice",
                    "expected_ledger_seq": 1
                })),
                source_component_id: Some("action_desk_assign_work_item".to_string()),
                idempotency_key: Some("01950000-0000-7000-8000-000000000099".to_string()),
                causal_token: Some("1:0/16B3748".to_string()),
            }),
        };
        let action_val = serde_json::to_value(&action_env).unwrap();
        r2a.validate(&action_val)
            .unwrap_or_else(|e| panic!("renderer_to_agent schema failed: {e}"));

        let validated = decode_and_validate_action(&action_env, &discovery, None, None)
            .expect("valid renderer_to_agent action");
        assert_eq!(validated.contract_id, "desk.assign_work_item");
        assert_eq!(
            validated.causal_token,
            Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3748").unwrap(),
            })
        );
    }

    #[tokio::test]
    async fn action_endpoint_rejects_uncataloged_contract_and_missing_idempotency_key() {
        let (app, backend, _auth) = build_test_app();
        let valid_v7 = Uuid::now_v7().to_string();

        // 1. Uncataloged contract_id -> 404 Not Found
        let uncataloged_body = json!({
            "version": "1.0",
            "renderer_to_agent": {
                "userAction": {
                    "surfaceId": LEDGERDESK_SURFACE_ID,
                    "call": "desk.drop_everything",
                    "args": {}
                }
            }
        });
        let resp_404 = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v3/a2ui/action")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .header(IDEMPOTENCY_KEY_HEADER, &valid_v7)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(uncataloged_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);

        // 2. Missing Idempotency-Key -> 400 Bad Request
        let valid_body = json!({
            "version": "1.0",
            "renderer_to_agent": {
                "userAction": {
                    "surfaceId": LEDGERDESK_SURFACE_ID,
                    "call": "desk.create_work_item",
                    "args": { "title": "Ship A2UI v1.0", "priority": 1 }
                }
            }
        });
        let resp_missing_idem = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v3/a2ui/action")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(valid_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_missing_idem.status(), StatusCode::BAD_REQUEST);

        // 3. Non-v7 UUID Idempotency-Key -> 400 Bad Request
        let resp_bad_idem = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v3/a2ui/action")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .header(
                        IDEMPOTENCY_KEY_HEADER,
                        "550e8400-e29b-41d4-a716-446655440000",
                    )
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(valid_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_bad_idem.status(), StatusCode::BAD_REQUEST);

        // 4. Valid request -> 200 OK + X-Pg-Commit-Token + schema-valid updateDataModel frame
        let resp_ok = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v3/a2ui/action")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .header(IDEMPOTENCY_KEY_HEADER, &valid_v7)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(valid_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_ok.status(), StatusCode::OK);
        assert_eq!(
            resp_ok.headers().get(COMMIT_TOKEN_HEADER).unwrap(),
            "1:0/16B3748"
        );

        let bytes = to_bytes(resp_ok.into_body(), 1024 * 1024).await.unwrap();
        let frame_json: Value = serde_json::from_slice(&bytes).unwrap();
        agent_to_renderer_validator()
            .validate(&frame_json)
            .expect("POST /v3/a2ui/action response must validate against agent_to_renderer.json");
        assert!(frame_json["agent_to_renderer"]["updateDataModel"].is_object());
        assert_eq!(backend.commands.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn stream_emits_initial_frames_coalesces_deltas_and_revokes_on_epoch_bump() {
        let (app, backend, auth) = build_test_app();
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let mut body_stream = resp.into_body().into_data_stream();

        // Collect initial 3 A2UI v1.0 frames: createSurface, updateComponents, updateDataModel
        let mut initial_buf = String::new();
        tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(Ok(chunk)) = StreamExt::next(&mut body_stream).await {
                let chunk: Bytes = chunk;
                initial_buf.push_str(&String::from_utf8_lossy(&chunk));
                if initial_buf.contains("createSurface")
                    && initial_buf.contains("updateComponents")
                    && initial_buf.contains("updateDataModel")
                {
                    break;
                }
            }
        })
        .await
        .expect("timed out waiting for initial A2UI v1.0 frames");

        let validator = agent_to_renderer_validator();
        let initial_frames: Vec<Value> = initial_buf
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|raw| serde_json::from_str::<Value>(raw.trim()).expect("valid JSON frame"))
            .collect();
        assert_eq!(initial_frames.len(), 3);
        for frame in &initial_frames {
            validator
                .validate(frame)
                .unwrap_or_else(|e| panic!("initial stream frame invalid: {e}\n{frame}"));
        }

        // Send a cross-tenant notification -> MUST be ignored
        let other_tenant = EventNotification {
            channel: "pgaaf_work_item_created".to_string(),
            contract_id: "desk.secret_other_tenant".to_string(),
            tenant_id: TenantId(Uuid::now_v7()),
            app_instance_id: AppInstanceId(Uuid::now_v7()),
            payload: json!({ "title": "Other tenant secret" }),
            causal_token: None,
            outbox_seq: None,
        };
        let _ = backend.event_tx.send(other_tenant);
        let unexpected =
            tokio::time::timeout(Duration::from_millis(150), StreamExt::next(&mut body_stream))
                .await;
        assert!(
            unexpected.is_err(),
            "cross-tenant notification must not wake /v3/a2ui/stream"
        );

        // Send two rapid same-tenant burst notifications -> coalesced into updateDataModel
        let own_notif = EventNotification {
            channel: "pgaaf_work_item_created".to_string(),
            contract_id: "desk.create_work_item".to_string(),
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            payload: json!({ "title": "Own tenant burst" }),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/016B3790").unwrap(),
            }),
            outbox_seq: None,
        };
        let _ = backend.event_tx.send(own_notif.clone());
        let _ = backend.event_tx.send(own_notif);

        let mut delta_buf = String::new();
        tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(Ok(chunk)) = StreamExt::next(&mut body_stream).await {
                let chunk: Bytes = chunk;
                delta_buf.push_str(&String::from_utf8_lossy(&chunk));
                if delta_buf.contains("updateDataModel") {
                    break;
                }
            }
        })
        .await
        .expect("timed out waiting for coalesced updateDataModel");
        assert!(!delta_buf.contains("desk.secret_other_tenant"));

        // Bump policy_epoch -> MUST emit deleteSurface + event: revoked and close stream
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
        .expect("timed out waiting for deleteSurface + event: revoked + stream close");

        assert!(
            revoked_buf.contains("deleteSurface"),
            "expected deleteSurface on revocation, got: {revoked_buf}"
        );
        assert!(
            revoked_buf.contains("event: revoked"),
            "expected event: revoked on policy_epoch bump, got: {revoked_buf}"
        );
    }

    #[test]
    fn schema_parameterized_frames_validate_against_draft_2020_12_and_sanitize_nulls() {
        let a2r = agent_to_renderer_validator();

        assert_eq!(surface_id_for_schema("desk"), LEDGERDESK_SURFACE_ID);
        assert_eq!(surface_id_for_schema("catalog"), "pgaaf-app-catalog");

        let mut discovery = sample_discovery(3);
        discovery.operations.push(DiscoveredOperation {
            contract_id: "catalog.create_item".to_string(),
            schema: "catalog".to_string(),
            proc: "create_item".to_string(),
            primitive: "command".to_string(),
            summary: "Create catalog item".to_string(),
            args: "(p_sku text, p_stock integer)".to_string(),
            arg_specs: vec![],
            returns: "jsonb".to_string(),
            idempotent: true,
            read_only: false,
            is_resource: false,
            resource_key_columns: vec![],
            is_task: false,
            mcp_tier: "core".to_string(),
        });
        discovery.operations.push(DiscoveredOperation {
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
        });

        // "desk" schema delegates byte-identically to LedgerDesk golden projections
        // and does not leak non-desk commands (like catalog.create_item) onto ledgerdesk-work-item.
        let desk_components_json =
            to_canonical_json(&project_components_for_schema(&discovery, "desk")).unwrap();
        assert_eq!(
            to_canonical_json(&project_create_surface_for_schema(&discovery, "desk")).unwrap(),
            to_canonical_json(&project_create_surface(&discovery)).unwrap()
        );
        assert_eq!(
            desk_components_json,
            to_canonical_json(&project_components(&discovery)).unwrap()
        );
        assert!(
            !desk_components_json.contains("catalog.create_item"),
            "project_components must filter commands to desk schema only: {desk_components_json}"
        );

        let create = project_create_surface_for_schema(&discovery, "catalog");
        let components = project_components_for_schema(&discovery, "catalog");
        let records = json!([
            {
                "sku": "CAT-001",
                "stock": 12,
                "optional_note": null
            }
        ]);
        let token = CausalToken {
            timeline_id: 1,
            lsn: PgLsn::parse("0/016B3800").unwrap(),
        };
        let data_model =
            project_records_data_model(&surface_id_for_schema("catalog"), &records, Some(token), 3)
                .expect("project_records_data_model succeeds");
        let delete = project_delete_surface_for_schema("catalog", "policy_epoch advanced to 4");

        for frame in [&create, &components, &data_model, &delete] {
            let val = serde_json::to_value(frame).unwrap();
            a2r.validate(&val)
                .unwrap_or_else(|e| panic!("catalog frame failed Draft 2020-12: {e}\n{val}"));
        }

        let data_json = to_canonical_json(&data_model).unwrap();
        assert!(
            !data_json.contains("null"),
            "project_records_data_model must emit zero raw null: {data_json}"
        );
        assert!(data_json.contains(r#""optional_note":{"is_some":false}"#));
        assert!(data_json.contains(r#""surfaceId":"pgaaf-app-catalog""#));
    }

    struct MultiSchemaA2uiBackend {
        event_tx: broadcast::Sender<EventNotification>,
        eviction_tx: broadcast::Sender<(PrincipalId, i64)>,
    }

    impl MultiSchemaA2uiBackend {
        fn new() -> Self {
            let (event_tx, _) = broadcast::channel(16);
            let (eviction_tx, _) = broadcast::channel(16);
            Self {
                event_tx,
                eviction_tx,
            }
        }
    }

    #[async_trait]
    impl SurfaceBackend for MultiSchemaA2uiBackend {
        async fn discover(
            &self,
            auth: &AuthContext,
            _surface: &str,
            _major_version: i32,
            _tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            let mut env = sample_discovery(auth.policy_epoch);
            env.operations.push(DiscoveredOperation {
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
            });
            env.operations.push(DiscoveredOperation {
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
            });
            env.operations.push(DiscoveredOperation {
                contract_id: "catalog.create_item".to_string(),
                schema: "catalog".to_string(),
                proc: "create_item".to_string(),
                primitive: "command".to_string(),
                summary: "Create catalog item".to_string(),
                args: "(p_sku text)".to_string(),
                arg_specs: vec![],
                returns: "jsonb".to_string(),
                idempotent: true,
                read_only: false,
                is_resource: false,
                resource_key_columns: vec![],
                is_task: false,
                mcp_tier: "core".to_string(),
            });
            Ok(env)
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
            req: QueryRequest,
        ) -> Result<QueryResponse, SurfaceError> {
            let payload = if req.contract_id == "catalog.list_items" {
                json!([{ "sku": "CAT-777", "stock": 9 }])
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
    async fn stream_with_schema_query_param_emits_valid_catalog_frames() {
        let auth = test_auth();
        let backend = Arc::new(MultiSchemaA2uiBackend::new());
        let verifier = Arc::new(FakeVerifier { auth });
        let app = build_a2ui_router(A2uiSurfaceState { backend, verifier });

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream?schema=catalog")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let mut body_stream = resp.into_body().into_data_stream();
        let mut initial_buf = String::new();
        tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(Ok(chunk)) = StreamExt::next(&mut body_stream).await {
                let chunk: Bytes = chunk;
                initial_buf.push_str(&String::from_utf8_lossy(&chunk));
                if initial_buf.contains("createSurface")
                    && initial_buf.contains("updateComponents")
                    && initial_buf.contains("updateDataModel")
                {
                    break;
                }
            }
        })
        .await
        .expect("timed out waiting for catalog A2UI frames");

        let validator = agent_to_renderer_validator();
        let frames: Vec<Value> = initial_buf
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|raw| serde_json::from_str::<Value>(raw.trim()).expect("valid JSON frame"))
            .collect();
        assert_eq!(frames.len(), 3);
        for frame in &frames {
            validator
                .validate(frame)
                .unwrap_or_else(|e| panic!("catalog stream frame invalid: {e}\n{frame}"));
        }
        assert!(initial_buf.contains("pgaaf-app-catalog"));
        assert!(initial_buf.contains("CAT-777"));
        assert!(initial_buf.contains("catalog.create_item"));
    }

    #[tokio::test]
    async fn a2ui_surface_emits_503_with_retry_after_1_when_backend_is_saturated() {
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
                    "a2ui-503",
                ))
            }

            async fn execute_command(
                &self,
                _auth: &AuthContext,
                _req: CommandRequest,
            ) -> Result<CommandResponse, SurfaceError> {
                Err(SurfaceError::service_unavailable("saturated", "a2ui-503"))
            }

            async fn execute_query(
                &self,
                _auth: &AuthContext,
                _req: QueryRequest,
            ) -> Result<QueryResponse, SurfaceError> {
                Err(SurfaceError::service_unavailable("saturated", "a2ui-503"))
            }

            async fn subscribe_events(
                &self,
                _auth: &AuthContext,
                _contract_id: &str,
            ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
                Err(SurfaceError::service_unavailable("saturated", "a2ui-503"))
            }

            fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
                let (_tx, rx) = broadcast::channel(1);
                rx
            }
        }

        let auth = test_auth();
        let app = build_a2ui_router(A2uiSurfaceState {
            backend: Arc::new(SaturatedBackend),
            verifier: Arc::new(FakeVerifier { auth }),
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream")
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
    async fn a2ui_surface_emits_429_with_computed_retry_after_header() {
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
                    instance: "a2ui-429".to_string(),
                    cli_exit_code: 75,
                    mcp_is_error: true,
                    retryable: true,
                    detail: "Write rate limit exceeded".to_string(),
                    correlation_id: "a2ui-429".to_string(),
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
                Err(SurfaceError::service_unavailable("unused", "a2ui-429"))
            }

            async fn execute_query(
                &self,
                _auth: &AuthContext,
                _req: QueryRequest,
            ) -> Result<QueryResponse, SurfaceError> {
                Err(SurfaceError::service_unavailable("unused", "a2ui-429"))
            }

            async fn subscribe_events(
                &self,
                _auth: &AuthContext,
                _contract_id: &str,
            ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
                let (_tx, rx) = broadcast::channel(1);
                Ok(rx)
            }

            fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
                let (_tx, rx) = broadcast::channel(1);
                rx
            }
        }

        let auth = test_auth();
        let app = build_a2ui_router(A2uiSurfaceState {
            backend: Arc::new(RateLimitedBackend),
            verifier: Arc::new(FakeVerifier { auth }),
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(resp.headers().get(header::RETRY_AFTER).unwrap(), "7");
    }

    struct BackfillA2uiBackend {
        inner: FakeBackend,
        backfill_result: Mutex<Option<Result<pgaaf_foundation::SseBackfillResult, SurfaceError>>>,
        verify_epoch_result: Mutex<Result<(), SurfaceError>>,
        recorded_query_tokens: Mutex<Vec<Option<CausalToken>>>,
    }

    impl BackfillA2uiBackend {
        fn new() -> Self {
            Self {
                inner: FakeBackend::new(),
                backfill_result: Mutex::new(None),
                verify_epoch_result: Mutex::new(Ok(())),
                recorded_query_tokens: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl SurfaceBackend for BackfillA2uiBackend {
        async fn discover(
            &self,
            auth: &AuthContext,
            surface: &str,
            major_version: i32,
            tier: &str,
        ) -> Result<DiscoveryEnvelope, SurfaceError> {
            self.inner.discover(auth, surface, major_version, tier).await
        }

        async fn execute_command(
            &self,
            auth: &AuthContext,
            req: CommandRequest,
        ) -> Result<CommandResponse, SurfaceError> {
            self.inner.execute_command(auth, req).await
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
            self.inner.execute_query(auth, req).await
        }

        async fn subscribe_events(
            &self,
            auth: &AuthContext,
            contract_id: &str,
        ) -> Result<broadcast::Receiver<EventNotification>, SurfaceError> {
            self.inner.subscribe_events(auth, contract_id).await
        }

        fn subscribe_policy_evictions(&self) -> broadcast::Receiver<(PrincipalId, i64)> {
            self.inner.subscribe_policy_evictions()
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
    async fn a2ui_stream_backfill_skips_bootstrap_dedups_and_handles_resync_and_errors() {
        let auth = test_auth();
        let backend = Arc::new(BackfillA2uiBackend::new());
        let app = build_a2ui_router(A2uiSurfaceState {
            backend: backend.clone(),
            verifier: Arc::new(FakeVerifier { auth: auth.clone() }),
        });

        // 1. Invalid Last-Event-ID -> 400
        let resp_bad = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "invalid")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);

        // 2. Stale policy_epoch -> 409
        *backend.verify_epoch_result.lock().unwrap() =
            Err(SurfaceError::policy_epoch_stale("epoch stale", "a2ui-sse"));
        let resp_409 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_409.status(), StatusCode::CONFLICT);
        *backend.verify_epoch_result.lock().unwrap() = Ok(());

        // 3. Valid Last-Event-ID backfill -> skips createSurface/updateComponents, emits 1 updateDataModel with id:, dedups seq=21
        let bf_ev = EventNotification {
            channel: "pgaaf_desk".to_string(),
            contract_id: "desk.event_work_item_created".to_string(),
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            payload: json!({ "seq": 21 }),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/70").unwrap(),
            }),
            outbox_seq: Some(21),
        };
        *backend.backfill_result.lock().unwrap() = Some(Ok(pgaaf_foundation::SseBackfillResult {
            resync_required: false,
            resync_reason: None,
            server_tli: 1,
            latest_cursor: "1:0/70:21".to_string(),
            events: vec![bf_ev.clone()],
        }));

        let resp_bf = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "1:0/60:20")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_bf.status(), StatusCode::OK);
        let mut bf_stream = resp_bf.into_body().into_data_stream();

        let first_chunk = tokio::time::timeout(Duration::from_secs(2), StreamExt::next(&mut bf_stream))
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let first_text = String::from_utf8_lossy(&first_chunk);
        assert!(first_text.contains("updateDataModel"), "got: {first_text}");
        assert!(first_text.contains("id: 1:0/70:21"), "got: {first_text}");
        assert!(!first_text.contains("createSurface"));
        assert!(!first_text.contains("updateComponents"));

        // Duplicate seq=21 over live broadcast must be skipped
        let _ = backend.inner.event_tx.send(bf_ev);
        let dup =
            tokio::time::timeout(Duration::from_millis(120), StreamExt::next(&mut bf_stream)).await;
        assert!(dup.is_err(), "duplicate outbox_seq 21 must be skipped");

        // New live seq=22 must be emitted with id: 1:0/80:22
        let _ = backend.inner.event_tx.send(EventNotification {
            channel: "pgaaf_desk".to_string(),
            contract_id: "desk.event_work_item_created".to_string(),
            tenant_id: auth.tenant_id,
            app_instance_id: auth.app_instance_id,
            payload: json!({ "seq": 22 }),
            causal_token: Some(CausalToken {
                timeline_id: 1,
                lsn: PgLsn::parse("0/80").unwrap(),
            }),
            outbox_seq: Some(22),
        });
        let live_chunk =
            tokio::time::timeout(Duration::from_secs(2), StreamExt::next(&mut bf_stream))
                .await
                .unwrap()
                .unwrap()
                .unwrap();
        let live_text = String::from_utf8_lossy(&live_chunk);
        assert!(live_text.contains("updateDataModel"), "got: {live_text}");
        assert!(live_text.contains("id: 1:0/80:22"), "got: {live_text}");

        // 4. resync_required: true -> emits event: resync followed by 3 bootstrap frames with id: <latest_cursor> on final updateDataModel
        *backend.backfill_result.lock().unwrap() = Some(Ok(pgaaf_foundation::SseBackfillResult {
            resync_required: true,
            resync_reason: Some("cap_exceeded".to_string()),
            server_tli: 2,
            latest_cursor: "2:0/90:300".to_string(),
            events: vec![],
        }));
        let resp_resync = app
            .oneshot(
                Request::builder()
                    .uri("/v3/a2ui/stream")
                    .header(header::AUTHORIZATION, format!("Bearer {VALID_TOKEN}"))
                    .header(pgaaf_foundation::LAST_EVENT_ID_HEADER, "1:0/60:20")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_resync.status(), StatusCode::OK);
        let mut rs_stream = resp_resync.into_body().into_data_stream();

        let mut rs_buf = String::new();
        tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(Ok(chunk)) = StreamExt::next(&mut rs_stream).await {
                let chunk: Bytes = chunk;
                rs_buf.push_str(&String::from_utf8_lossy(&chunk));
                if rs_buf.contains("event: resync")
                    && rs_buf.contains("createSurface")
                    && rs_buf.contains("updateComponents")
                    && rs_buf.contains("updateDataModel")
                {
                    break;
                }
            }
        })
        .await
        .expect("timed out waiting for resync + 3 bootstrap frames");
        assert!(rs_buf.contains("cap_exceeded"), "got: {rs_buf}");
        assert!(rs_buf.contains("id: 2:0/90:300"), "got: {rs_buf}");
        assert_eq!(
            backend
                .recorded_query_tokens
                .lock()
                .unwrap()
                .last()
                .copied()
                .flatten(),
            Some(CausalToken {
                timeline_id: 2,
                lsn: PgLsn::parse("0/90").unwrap(),
            }),
            "resync bootstrap query must be causally fenced by latest_cursor"
        );
    }
}
