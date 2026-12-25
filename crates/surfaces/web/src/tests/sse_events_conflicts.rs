use super::*;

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
