use super::*;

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
