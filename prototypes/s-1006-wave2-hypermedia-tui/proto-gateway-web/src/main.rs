// PROTOTYPE — THROWAWAY (Linear S-1006, Milestone M4).
// Two layout variants (?variant=A Table+Modal, ?variant=B Split-Pane) served via axum + maud
// over coalesced SSE HTML fragments, sharing the exact Wave 1 JSON/SSE contract with proto-tui.
// Zero PostgreSQL drivers (A7), zero JS build toolchain (A8), in-memory LedgerDesk state.

use axum::{
    Json, Router,
    extract::{Form, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{
        IntoResponse, Redirect, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use futures_util::stream::Stream;
use maud::{DOCTYPE, Markup, PreEscaped, html};
use proto_foundation::{
    AssignWorkItemReq, CommandReceipt, CreateWorkItemReq, DeltaWakeup, ProblemDetails,
    SurfaceEnvelope, SurfaceOperation, WorkItem, WorkItemListResponse, WorkStatus,
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    convert::Infallible,
    net::SocketAddr,
    sync::Arc,
    time::Duration,
};
use tokio::sync::{RwLock, broadcast};
use uuid::Uuid;

struct AppState {
    items: Vec<WorkItem>,
    tli: u32,
    lsn_counter: u64,
    policy_epoch: u64,
    event_seq: u64,
    idempotency: HashMap<String, (String, CommandReceipt)>,
    tx: broadcast::Sender<DeltaWakeup>,
}

impl AppState {
    fn new() -> Self {
        let (tx, _) = broadcast::channel(64);
        let items = vec![
            WorkItem {
                id: Uuid::now_v7(),
                title: "Verify WAIT FOR LSN standby failover".into(),
                assignee: "unassigned".into(),
                status: WorkStatus::Open,
                ledger_seq: 1,
            },
            WorkItem {
                id: Uuid::now_v7(),
                title: "Audit A2UI v1.0 null key removal".into(),
                assignee: "alice".into(),
                status: WorkStatus::Assigned,
                ledger_seq: 2,
            },
            WorkItem {
                id: Uuid::now_v7(),
                title: "Test NOT NULL migration_staging sidecar".into(),
                assignee: "unassigned".into(),
                status: WorkStatus::Open,
                ledger_seq: 1,
            },
        ];
        Self {
            items,
            tli: 1,
            lsn_counter: 0x016B_3748,
            policy_epoch: 1,
            event_seq: 0,
            idempotency: HashMap::new(),
            tx,
        }
    }

    fn causal_token(&self) -> String {
        format!("{}:0/{:X}", self.tli, self.lsn_counter)
    }

    fn surface_envelope(&self, surface: &str) -> SurfaceEnvelope {
        SurfaceEnvelope {
            schema_version: "3.1".into(),
            surface: surface.into(),
            policy_epoch: self.policy_epoch,
            operations: vec![
                SurfaceOperation {
                    contract_id: "desk.create_work_item".into(),
                    primitive: "command".into(),
                    summary: "Create a LedgerDesk work item with Idempotency-Key.".into(),
                    method: "POST".into(),
                    path: "/v3/commands/desk.create_work_item".into(),
                    idempotent: true,
                    read_only: false,
                },
                SurfaceOperation {
                    contract_id: "desk.assign_work_item".into(),
                    primitive: "command".into(),
                    summary: "Assign a work item and emit coalesced delta wakeup.".into(),
                    method: "POST".into(),
                    path: "/v3/commands/desk.assign_work_item".into(),
                    idempotent: true,
                    read_only: false,
                },
                SurfaceOperation {
                    contract_id: "desk.list_work_items".into(),
                    primitive: "query".into(),
                    summary: "List LedgerDesk work items with (TLI, LSN) causality.".into(),
                    method: "GET".into(),
                    path: "/v3/queries/desk.list_work_items".into(),
                    idempotent: true,
                    read_only: true,
                },
                SurfaceOperation {
                    contract_id: "desk.work_item_assigned".into(),
                    primitive: "event".into(),
                    summary: "Plane 1 coalesced SSE delta wakeup stream.".into(),
                    method: "GET".into(),
                    path: "/v3/events/desk.work_item_assigned".into(),
                    idempotent: true,
                    read_only: true,
                },
            ],
        }
    }

    fn emit_delta(&mut self, kind: &str, summary: String) {
        self.event_seq += 1;
        let wakeup = DeltaWakeup {
            seq: self.event_seq,
            kind: kind.into(),
            causal_token: self.causal_token(),
            policy_epoch: self.policy_epoch,
            summary,
        };
        let _ = self.tx.send(wakeup);
    }
}

type SharedState = Arc<RwLock<AppState>>;

#[derive(Deserialize)]
struct VariantQuery {
    variant: Option<String>,
    selected: Option<Uuid>,
}

#[derive(Deserialize)]
struct WebCreateForm {
    title: String,
    variant: Option<String>,
}

#[derive(Deserialize)]
struct WebAssignForm {
    work_item_id: Uuid,
    assignee: String,
    variant: Option<String>,
}

#[derive(Deserialize)]
struct WebRevokeForm {
    variant: Option<String>,
}

fn norm_variant(v: Option<&str>) -> &'static str {
    match v {
        Some("B") | Some("b") => "B",
        _ => "A",
    }
}

// ---------- Wave 1 JSON + SSE Wire Contract (shared by CLI, HTTP, TUI, Web) ----------

async fn api_surface(State(state): State<SharedState>) -> Response {
    let st = state.read().await;
    let env = st.surface_envelope("http");
    let epoch = st.policy_epoch.to_string();
    let mut headers = HeaderMap::new();
    headers.insert("X-Pg-Policy-Epoch", HeaderValue::from_str(&epoch).unwrap());
    (headers, Json(env)).into_response()
}

async fn api_list_work_items(State(state): State<SharedState>) -> Response {
    let st = state.read().await;
    let token = st.causal_token();
    let epoch = st.policy_epoch;
    let payload = WorkItemListResponse {
        items: st.items.clone(),
        observed_token: token.clone(),
        policy_epoch: epoch,
    };
    let mut headers = HeaderMap::new();
    headers.insert("X-Pg-Observed-Token", HeaderValue::from_str(&token).unwrap());
    headers.insert(
        "X-Pg-Policy-Epoch",
        HeaderValue::from_str(&epoch.to_string()).unwrap(),
    );
    (headers, Json(payload)).into_response()
}

async fn api_create_work_item(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(req): Json<CreateWorkItemReq>,
) -> Response {
    let idem_key = match headers.get("Idempotency-Key").and_then(|v| v.to_str().ok()) {
        Some(k) if !k.trim().is_empty() => k.to_string(),
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ProblemDetails {
                    r#type: "urn:pgaaf:error:missing_idempotency_key".into(),
                    title: "Missing Idempotency-Key".into(),
                    status: 400,
                    detail: "POST /v3/commands/* requires Idempotency-Key header.".into(),
                    instance: Uuid::now_v7().to_string(),
                }),
            )
                .into_response();
        }
    };

    let title = req.title.trim().to_string();
    if title.len() < 3 || title.len() > 120 {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ProblemDetails {
                r#type: "urn:pgaaf:error:domain_rule_violation".into(),
                title: "Domain Rule Violation (P0001)".into(),
                status: 422,
                detail: "Work item title must be 3 to 120 characters.".into(),
                instance: Uuid::now_v7().to_string(),
            }),
        )
            .into_response();
    }

    let mut st = state.write().await;
    if let Some((orig_title, receipt)) = st.idempotency.get(&idem_key) {
        if orig_title != &title {
            return (
                StatusCode::CONFLICT,
                Json(ProblemDetails {
                    r#type: "urn:pgaaf:error:idempotency_payload_mismatch".into(),
                    title: "Idempotency Payload Mismatch (P0010)".into(),
                    status: 409,
                    detail: "Reused Idempotency-Key with different payload hash.".into(),
                    instance: Uuid::now_v7().to_string(),
                }),
            )
                .into_response();
        }
        let mut replayed = receipt.clone();
        replayed.replayed = true;
        return (StatusCode::OK, Json(replayed)).into_response();
    }

    st.lsn_counter += 0x40;
    let item = WorkItem {
        id: Uuid::now_v7(),
        title: title.clone(),
        assignee: "unassigned".into(),
        status: WorkStatus::Open,
        ledger_seq: 1,
    };
    st.items.insert(0, item.clone());
    let token = st.causal_token();
    let epoch = st.policy_epoch;
    let receipt = CommandReceipt {
        item,
        commit_token: token.clone(),
        policy_epoch: epoch,
        replayed: false,
    };
    st.idempotency.insert(idem_key, (title.clone(), receipt.clone()));
    st.emit_delta("work_item_changed", format!("Created: {title}"));

    let mut resp_headers = HeaderMap::new();
    resp_headers.insert("X-Pg-Commit-Token", HeaderValue::from_str(&token).unwrap());
    resp_headers.insert(
        "X-Pg-Policy-Epoch",
        HeaderValue::from_str(&epoch.to_string()).unwrap(),
    );
    (StatusCode::OK, resp_headers, Json(receipt)).into_response()
}

async fn api_assign_work_item(
    State(state): State<SharedState>,
    Json(req): Json<AssignWorkItemReq>,
) -> Response {
    let mut st = state.write().await;
    let Some(pos) = st.items.iter().position(|i| i.id == req.work_item_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(ProblemDetails {
                r#type: "urn:pgaaf:error:resource_not_found".into(),
                title: "Resource Not Found (P0002)".into(),
                status: 404,
                detail: "Work item not found.".into(),
                instance: Uuid::now_v7().to_string(),
            }),
        )
            .into_response();
    };
    st.lsn_counter += 0x40;
    let assignee = req.assignee.trim().to_string();
    let (item, title) = {
        let it = &mut st.items[pos];
        it.assignee = if assignee.is_empty() {
            "operator".into()
        } else {
            assignee
        };
        it.status = WorkStatus::Assigned;
        it.ledger_seq += 1;
        (it.clone(), it.title.clone())
    };
    let token = st.causal_token();
    let epoch = st.policy_epoch;
    st.emit_delta(
        "work_item_changed",
        format!("Assigned '{}' -> {}", title, item.assignee),
    );
    let receipt = CommandReceipt {
        item,
        commit_token: token.clone(),
        policy_epoch: epoch,
        replayed: false,
    };
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert("X-Pg-Commit-Token", HeaderValue::from_str(&token).unwrap());
    resp_headers.insert(
        "X-Pg-Policy-Epoch",
        HeaderValue::from_str(&epoch.to_string()).unwrap(),
    );
    (StatusCode::OK, resp_headers, Json(receipt)).into_response()
}

async fn api_revoke_role(State(state): State<SharedState>) -> Response {
    let mut st = state.write().await;
    st.policy_epoch += 1;
    let epoch = st.policy_epoch;
    st.emit_delta(
        "policy_epoch_revoked",
        format!("Role revoked: policy_epoch -> {epoch}"),
    );
    (
        StatusCode::OK,
        Json(serde_json::json!({ "policy_epoch": epoch })),
    )
        .into_response()
}

/// Coalesced JSON SSE stream for TUI / Wave 1 clients; closes immediately on policy_epoch bump.
async fn api_events_sse(
    State(state): State<SharedState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (mut rx, subscribed_epoch) = {
        let st = state.read().await;
        (st.tx.subscribe(), st.policy_epoch)
    };

    let stream = async_stream::stream! {
        while let Ok(mut delta) = rx.recv().await {
            // Coalesce burst wakeups within a 50ms window (0316 §4).
            let deadline = tokio::time::Instant::now() + Duration::from_millis(50);
            loop {
                match tokio::time::timeout_at(deadline, rx.recv()).await {
                    Ok(Ok(newer)) => {
                        delta = newer;
                        if delta.policy_epoch > subscribed_epoch {
                            break;
                        }
                    }
                    _ => break,
                }
            }

            let json = serde_json::to_string(&delta).unwrap_or_default();
            let ev_name = if delta.policy_epoch > subscribed_epoch {
                "revoked"
            } else {
                "delta"
            };
            yield Ok(Event::default().id(delta.seq.to_string()).event(ev_name).data(json));

            // Immediately terminate stream on policy_epoch increment (0507 §4.2, 0319 §3.2).
            if delta.policy_epoch > subscribed_epoch {
                break;
            }
        }
    };

    Sse::new(stream).keep_alive(KeepAlive::default())
}

// ---------- Wave 2 Server-Driven Hypermedia (axum + maud + native HTML + coalesced SSE) ----------

async fn web_index(State(state): State<SharedState>, Query(q): Query<VariantQuery>) -> Markup {
    let variant = norm_variant(q.variant.as_deref());
    let st = state.read().await;
    render_page(&st, variant, q.selected)
}

async fn web_create(State(state): State<SharedState>, Form(form): Form<WebCreateForm>) -> Redirect {
    let variant = norm_variant(form.variant.as_deref());
    let title = form.title.trim().to_string();
    if title.len() >= 3 && title.len() <= 120 {
        let mut st = state.write().await;
        st.lsn_counter += 0x40;
        let item = WorkItem {
            id: Uuid::now_v7(),
            title: title.clone(),
            assignee: "unassigned".into(),
            status: WorkStatus::Open,
            ledger_seq: 1,
        };
        st.items.insert(0, item);
        st.emit_delta("work_item_changed", format!("Web created: {title}"));
    }
    Redirect::to(&format!("/?variant={variant}"))
}

async fn web_assign(State(state): State<SharedState>, Form(form): Form<WebAssignForm>) -> Redirect {
    let variant = norm_variant(form.variant.as_deref());
    let mut st = state.write().await;
    if let Some(pos) = st.items.iter().position(|i| i.id == form.work_item_id) {
        st.lsn_counter += 0x40;
        let assignee = if form.assignee.trim().is_empty() {
            "operator".into()
        } else {
            form.assignee.trim().to_string()
        };
        let title = {
            let it = &mut st.items[pos];
            it.assignee = assignee.clone();
            it.status = WorkStatus::Assigned;
            it.ledger_seq += 1;
            it.title.clone()
        };
        st.emit_delta("work_item_changed", format!("Web assigned '{title}' -> {assignee}"));
    }
    Redirect::to(&format!("/?variant={variant}"))
}

async fn web_revoke(State(state): State<SharedState>, Form(form): Form<WebRevokeForm>) -> Redirect {
    let variant = norm_variant(form.variant.as_deref());
    let mut st = state.write().await;
    st.policy_epoch += 1;
    let epoch = st.policy_epoch;
    st.emit_delta("policy_epoch_revoked", format!("Web revoked role: policy_epoch -> {epoch}"));
    Redirect::to(&format!("/?variant={variant}"))
}

/// Coalesced SSE stream pushing maud-rendered HTML fragments to the browser.
async fn web_events_sse(
    State(state): State<SharedState>,
    Query(q): Query<VariantQuery>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let variant = norm_variant(q.variant.as_deref());
    let (mut rx, subscribed_epoch) = {
        let st = state.read().await;
        (st.tx.subscribe(), st.policy_epoch)
    };
    let state_clone = state.clone();

    let stream = async_stream::stream! {
        while let Ok(mut delta) = rx.recv().await {
            let deadline = tokio::time::Instant::now() + Duration::from_millis(50);
            loop {
                match tokio::time::timeout_at(deadline, rx.recv()).await {
                    Ok(Ok(newer)) => {
                        delta = newer;
                        if delta.policy_epoch > subscribed_epoch {
                            break;
                        }
                    }
                    _ => break,
                }
            }

            if delta.policy_epoch > subscribed_epoch {
                let msg = format!(
                    "SSE stream closed: policy_epoch bumped to {}. Reload or re-auth to re-discover.",
                    delta.policy_epoch
                );
                yield Ok(Event::default().id(delta.seq.to_string()).event("revoked").data(msg));
                break;
            }

            let (board_html, strip_html) = {
                let st = state_clone.read().await;
                (
                    render_board(&st, variant, q.selected).into_string(),
                    render_state_strip(&st, variant, &delta.summary).into_string(),
                )
            };

            yield Ok(Event::default().id(delta.seq.to_string()).event("board").data(board_html));
            yield Ok(Event::default().id(delta.seq.to_string()).event("state").data(strip_html));
        }
    };

    Sse::new(stream).keep_alive(KeepAlive::default())
}

// ---------- Maud Templates (Zero JS Build Toolchain + Modern Web Guidance) ----------

fn render_state_strip(st: &AppState, variant: &str, last_event: &str) -> Markup {
    html! {
        div class="state-strip" {
            span class="pill ok" { "PROTOTYPE S-1006 · Variant " (variant) }
            span class="pill" { "schema: 3.1" }
            span class="pill accent" { "Causal Token: " (st.causal_token()) }
            span class="pill" { "policy_epoch: " (st.policy_epoch) }
            span class="pill" { "items: " (st.items.len()) }
            span class="pill muted" { "inline JS: ~0.9 KB · 0 bundler" }
            span class="last-event" { (last_event) }
        }
    }
}

fn render_board(st: &AppState, variant: &str, selected: Option<Uuid>) -> Markup {
    if variant == "B" {
        let active = selected
            .and_then(|id| st.items.iter().find(|i| i.id == id))
            .or_else(|| st.items.first());
        return html! {
            div class="split-layout" {
                section class="rail" aria-label="Work Items" {
                    h2 { "LedgerDesk Rail (Split-Pane)" }
                    ul class="rail-list" {
                        @for item in &st.items {
                            li class=(if active.map(|a| a.id == item.id).unwrap_or(false) { "rail-item active" } else { "rail-item" }) {
                                a href=(format!("/?variant=B&selected={}", item.id)) {
                                    strong { (item.title) }
                                    span class="meta" { (item.status.label()) " · seq " (item.ledger_seq) " · " (item.assignee) }
                                }
                            }
                        }
                    }
                    form method="post" action="/web/commands/create" class="inline-form" {
                        input type="hidden" name="variant" value="B";
                        label for="inline-title" { "Quick Create (desk.create_work_item)" }
                        input id="inline-title" name="title" type="text" required minlength="3" maxlength="120"
                              placeholder="New work item title..." aria-invalid="false";
                        div class="error-msg" { "Error: Enter 3 to 120 characters." }
                        button type="submit" class="btn primary" { "Create Item" }
                    }
                }
                section class="detail" aria-label="Selected Work Item" {
                    @if let Some(item) = active {
                        h2 { (item.title) }
                        dl class="kv" {
                            dt { "ID" } dd { code { (item.id) } }
                            dt { "Status" } dd { span class="badge" { (item.status.label()) } }
                            dt { "Assignee" } dd { (item.assignee) }
                            dt { "ledger_seq" } dd { code { (item.ledger_seq) } }
                        }
                        form method="post" action="/web/commands/assign" class="assign-row" {
                            input type="hidden" name="variant" value="B";
                            input type="hidden" name="work_item_id" value=(item.id);
                            label for="split-assignee" { "Assign operator" }
                            input id="split-assignee" name="assignee" type="text" required minlength="2"
                                  value="bob" aria-invalid="false";
                            button type="submit" class="btn primary" { "Assign (desk.assign_work_item)" }
                        }
                    } @else {
                        p { "No work items yet." }
                    }
                }
            }
        };
    }

    // Variant A: Operational Table + Native <dialog> Modal
    html! {
        section class="table-panel" aria-label="LedgerDesk Work Items" {
            div class="panel-head" {
                h2 { "LedgerDesk Work Items (Table + Native Dialog)" }
                button type="button" class="btn primary" commandfor="create-modal" command="show-modal" {
                    "+ New Work Item"
                }
            }
            table {
                thead {
                    tr {
                        th { "Title" }
                        th { "Status" }
                        th { "Assignee" }
                        th { "ledger_seq" }
                        th { "Action" }
                    }
                }
                tbody {
                    @for item in &st.items {
                        tr {
                            td { strong { (item.title) } }
                            td { span class="badge" { (item.status.label()) } }
                            td { (item.assignee) }
                            td { code { (item.ledger_seq) } }
                            td {
                                form method="post" action="/web/commands/assign" class="inline-assign" {
                                    input type="hidden" name="variant" value="A";
                                    input type="hidden" name="work_item_id" value=(item.id);
                                    input type="hidden" name="assignee" value="operator";
                                    button type="submit" class="btn small" { "Assign -> operator" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn render_page(st: &AppState, variant: &str, selected: Option<Uuid>) -> Markup {
    let other_variant = if variant == "A" { "B" } else { "A" };
    let variant_label = if variant == "A" {
        "A (Table + Modal)"
    } else {
        "B (Split-Pane Inspector)"
    };
    let surface_json =
        serde_json::to_string_pretty(&st.surface_envelope("web")).unwrap_or_default();

    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                title { "PGaAF Wave 2 Prototype (S-1006) — Variant " (variant) }
                style { (PreEscaped(CSS)) }
            }
            body {
                header class="topbar" {
                    div class="brand" {
                        h1 { "PGaAF v3 · Wave 2 Hypermedia Prototype" }
                        p class="sub" { "axum + maud + native <dialog>/<popover>/<form> + coalesced SSE · zero JS bundler · zero PG drivers" }
                    }
                    div class="actions" {
                        button type="button" class="btn" commandfor="surface-popover" command="toggle-popover" {
                            "Surface & Causal Inspector"
                        }
                        form method="post" action="/web/ops/revoke" {
                            input type="hidden" name="variant" value=(variant);
                            button type="submit" class="btn danger" { "Simulate Policy Revoke" }
                        }
                    }
                }

                div id="revoked-banner" class="revoked-banner" hidden {}

                div id="state-strip" {
                    (render_state_strip(st, variant, "Connected — mutate from Web or TUI to watch coalesced SSE sync"))
                }

                main id="board-region" {
                    (render_board(st, variant, selected))
                }

                // Native [popover] wire-contract inspector (Modern Web Guidance)
                div id="surface-popover" popover {
                    h2 { "discover_surface('web', 3, 'all')" }
                    p { "Same live wire contract consumed by proto-tui over HTTP/SSE:" }
                    pre { (surface_json) }
                    button type="button" class="btn small" commandfor="surface-popover" command="hide-popover" { "Close" }
                }

                // Native <dialog> modal controlled declaratively via commandfor/command="show-modal"
                dialog id="create-modal" aria-labelledby="create-modal-title" {
                    h1 id="create-modal-title" { "Create Work Item (desk.create_work_item)" }
                    form method="post" action="/web/commands/create" class="modal-form" {
                        input type="hidden" name="variant" value=(variant);
                        label for="modal-title-input" { "Title (NOT NULL, 3-120 chars)" }
                        input id="modal-title-input" name="title" type="text" required autofocus
                              minlength="3" maxlength="120" placeholder="e.g. Ship Wave 2 hypermedia" aria-invalid="false";
                        div class="error-msg" { "Error: Title must be 3 to 120 characters." }
                        div class="modal-actions" {
                            button type="button" class="btn" commandfor="create-modal" command="close" { "Cancel" }
                            button type="submit" class="btn primary" { "Commit Command" }
                        }
                    }
                }

                // Floating prototype variant switcher (prototype/UI.md)
                nav class="proto-switcher" aria-label="Prototype Variant Switcher" {
                    a class="sw-arrow" href=(format!("/?variant={other_variant}")) { "←" }
                    span class="sw-label" { "Variant " (variant_label) }
                    a class="sw-arrow" href=(format!("/?variant={other_variant}")) { "→" }
                }

                // Minimal inline SSE fragment swapper (~20 lines, zero build toolchain) + Invoker fallback guard.
                script type="module" { (PreEscaped(format!(r#"
if (!('commandForElement' in HTMLButtonElement.prototype)) {{
  import('https://esm.run/invokers-polyfill');
}}
const es = new EventSource('/web/events?variant={variant}');
es.addEventListener('board', (e) => {{ document.getElementById('board-region').innerHTML = e.data; }});
es.addEventListener('state', (e) => {{ document.getElementById('state-strip').innerHTML = e.data; }});
es.addEventListener('revoked', (e) => {{
  const b = document.getElementById('revoked-banner');
  b.textContent = e.data; b.hidden = false; es.close();
}});
document.addEventListener('keydown', (e) => {{
  if (e.target.matches('input, textarea, [contenteditable]')) return;
  if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') location.href = '/?variant={other_variant}';
}});
"#))) }
            }
        }
    }
}

const CSS: &str = r#"
:root {
  --bg: #eff1f5; --surface: #e6e9ef; --card: #ffffff; --text: #4c4f69; --muted: #6c6f85;
  --accent: #1e66f5; --accent-fg: #ffffff; --danger: #d20f39; --ok: #40a02b; --border: #bcc0cc;
  @media (prefers-color-scheme: dark) {
    --bg: #1e1e2e; --surface: #181825; --card: #313244; --text: #cdd6f4; --muted: #a6adc8;
    --accent: #89b4fa; --accent-fg: #1e1e2e; --danger: #f38ba8; --ok: #a6e3a1; --border: #45475a;
  }
  color-scheme: light dark;
}
* { box-sizing: border-box; }
body { margin: 0; font: 15px/1.5 system-ui, sans-serif; background: var(--bg); color: var(--text); padding: 1.25rem 1.5rem 5rem; }
.topbar { display: flex; justify-content: space-between; align-items: center; gap: 1rem; flex-wrap: wrap; border-bottom: 1px solid var(--border); padding-bottom: .75rem; }
.topbar h1 { margin: 0; font-size: 1.25rem; }
.sub { margin: .2rem 0 0; color: var(--muted); font-size: .85rem; }
.actions { display: flex; gap: .5rem; align-items: center; }
.state-strip { display: flex; gap: .5rem; flex-wrap: wrap; align-items: center; margin: .9rem 0 1.2rem; padding: .6rem .8rem; background: var(--surface); border: 1px solid var(--border); border-radius: 8px; font-size: .85rem; }
.pill { padding: .15rem .55rem; border-radius: 999px; background: var(--card); border: 1px solid var(--border); font-family: ui-monospace, monospace; }
.pill.accent { border-color: var(--accent); color: var(--accent); }
.pill.ok { border-color: var(--ok); color: var(--ok); }
.pill.muted { color: var(--muted); }
.last-event { margin-left: auto; color: var(--muted); }
.revoked-banner { margin: .75rem 0; padding: .75rem 1rem; border-radius: 8px; border: 2px solid var(--danger); background: var(--surface); color: var(--danger); font-weight: 600; }
.panel-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: .75rem; }
table { width: 100%; border-collapse: collapse; background: var(--surface); border: 1px solid var(--border); border-radius: 8px; overflow: hidden; }
th, td { text-align: left; padding: .65rem .8rem; border-bottom: 1px solid var(--border); }
th { color: var(--muted); font-size: .8rem; text-transform: uppercase; }
.badge { padding: .15rem .5rem; border-radius: 6px; background: var(--card); border: 1px solid var(--border); font-family: ui-monospace, monospace; font-size: .8rem; }
.btn { padding: .45rem .85rem; border-radius: 6px; border: 1px solid var(--border); background: var(--card); color: var(--text); cursor: pointer; font: inherit; }
.btn.primary { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); font-weight: 600; }
.btn.danger { border-color: var(--danger); color: var(--danger); }
.btn.small { padding: .25rem .6rem; font-size: .85rem; }
.split-layout { display: grid; grid-template-columns: 340px 1fr; gap: 1rem; }
.rail, .detail { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 1rem; }
.rail-list { list-style: none; padding: 0; margin: 0 0 1rem; display: flex; flex-direction: column; gap: .45rem; }
.rail-item a { display: flex; flex-direction: column; padding: .55rem .7rem; border-radius: 6px; border: 1px solid var(--border); background: var(--card); color: inherit; text-decoration: none; }
.rail-item.active a { border-color: var(--accent); box-shadow: inset 3px 0 0 var(--accent); }
.meta { font-size: .8rem; color: var(--muted); font-family: ui-monospace, monospace; }
.kv { display: grid; grid-template-columns: 110px 1fr; gap: .4rem .8rem; }
.kv dt { color: var(--muted); }
.inline-form, .modal-form, .assign-row { display: flex; flex-direction: column; gap: .5rem; margin-top: .75rem; }
input[type="text"] { padding: .5rem .65rem; border-radius: 6px; border: 1px solid var(--border); background: var(--card); color: var(--text); font: inherit; }
input:user-invalid { border-color: var(--danger); }
.error-msg { display: none; color: var(--danger); font-size: .85rem; }
input:user-invalid + .error-msg { display: block; }
dialog:modal { overscroll-behavior: contain; background: var(--surface); color: var(--text); border: 1px solid var(--accent); border-radius: 10px; padding: 1.25rem; width: min(460px, 92vw); }
dialog::backdrop { overflow: hidden; overscroll-behavior: contain; background: rgba(17, 17, 27, 0.72); }
.modal-actions { display: flex; justify-content: flex-end; gap: .5rem; margin-top: .5rem; }
[popover] { background: var(--surface); color: var(--text); border: 1px solid var(--accent); border-radius: 10px; padding: 1rem; max-width: min(640px, 92vw); max-height: 75vh; overflow: auto; }
[popover] pre { background: var(--card); padding: .75rem; border-radius: 6px; overflow: auto; font-size: .8rem; }
.proto-switcher { position: fixed; bottom: 1rem; left: 50%; transform: translateX(-50%); display: flex; align-items: center; gap: .75rem; padding: .45rem .9rem; border-radius: 999px; background: var(--card); border: 2px solid var(--accent); box-shadow: 0 8px 24px rgba(0,0,0,.35); font-size: .85rem; }
.sw-arrow { text-decoration: none; color: var(--accent); font-weight: 700; padding: .1rem .35rem; }
"#;

#[tokio::main]
async fn main() {
    let state: SharedState = Arc::new(RwLock::new(AppState::new()));
    let app = Router::new()
        .route("/", get(web_index))
        .route("/web/commands/create", post(web_create))
        .route("/web/commands/assign", post(web_assign))
        .route("/web/ops/revoke", post(web_revoke))
        .route("/web/events", get(web_events_sse))
        .route("/v3/surface", get(api_surface))
        .route("/v3/queries/desk.list_work_items", get(api_list_work_items))
        .route("/v3/commands/desk.create_work_item", post(api_create_work_item))
        .route("/v3/commands/desk.assign_work_item", post(api_assign_work_item))
        .route("/v3/ops/revoke-role", post(api_revoke_role))
        .route("/v3/events/desk.work_item_assigned", get(api_events_sse))
        .with_state(state);

    let addr: SocketAddr = std::env::var("PROTO_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8787".into())
        .parse()
        .expect("valid PROTO_ADDR");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind proto-gateway-web");
    println!("PROTOTYPE proto-gateway-web listening on http://{addr}/");
    axum::serve(listener, app).await.expect("serve");
}
