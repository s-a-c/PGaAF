use maud::{DOCTYPE, Markup, PreEscaped, html};
use pgaaf_foundation::{
    CausalToken, ConflictContext, DiscoveredOperation, DiscoveryEnvelope, FormaPreviewRequest,
    FormaPreviewResult, format_causal_token_header, json_to_generic_table,
};
use serde_json::Value;

/// Hard CI byte cap for the inline `<script type="module">` block (`0513` §2.2, §5).
pub const INLINE_SCRIPT_MAX_BYTES: usize = 2_048;

/// Minimal inline SSE fragment swapper + conditional invokers polyfill + Atelier preview intercept.
pub const INLINE_JS: &str = r#"if(!('commandForElement' in HTMLButtonElement.prototype)){import('https://esm.run/invokers-polyfill');}
const schema=encodeURIComponent(document.body.dataset.schema||'desk');
const es=new EventSource('/web/events?schema='+schema);
const swap=(id,e)=>{const el=document.getElementById(id);if(el)el.innerHTML=e.data;};
es.addEventListener('board',e=>swap('board-region',e));
es.addEventListener('app',e=>swap('app-region',e));
es.addEventListener('state',e=>swap('state-strip',e));
es.addEventListener('resync',e=>{const u=new URL(location.href);try{const c=JSON.parse(e.data).latest_cursor;if(c){const p=c.split(':');if(p.length===3)u.searchParams.set('after_token',p[0]+':'+p[1]);}}catch{}const n=u.toString();if(n!==location.href)location.replace(n);else location.reload();});
es.addEventListener('revoked',e=>{const b=document.getElementById('revoked-banner');if(b){b.innerHTML=e.data;b.hidden=false;}es.close();});
const f=document.getElementById('atelier-preview-form'),r=document.getElementById('atelier-preview-result');
if(f&&r){let s=0;f.addEventListener('input',()=>{s++;r.textContent='';});f.addEventListener('submit',e=>{e.preventDefault();const n=++s;fetch(f.action,{method:'POST',body:new URLSearchParams(new FormData(f)),headers:{'X-Requested-With':'fetch'}}).then(x=>x.text().then(t=>{if(n!==s)return;if(x.ok)r.innerHTML=t;else r.textContent=t;})).catch(()=>{if(n===s)f.submit();});});}"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItemRow {
    pub work_item_id: String,
    pub title: String,
    pub status: String,
    pub assignee: String,
    pub priority: i64,
    pub ledger_seq: i64,
}

impl WorkItemRow {
    pub fn from_json_list(payload: &Value) -> Vec<Self> {
        let Some(items) = payload.as_array() else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|v| {
                let obj = v.as_object()?;
                let work_item_id = obj
                    .get("work_item_id")
                    .or_else(|| obj.get("id"))
                    .and_then(Value::as_str)?
                    .to_string();
                let title = obj
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let status = obj
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("open")
                    .to_string();
                let assignee = obj
                    .get("assignee")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("unassigned")
                    .to_string();
                let priority = obj.get("priority").and_then(Value::as_i64).unwrap_or(2);
                let ledger_seq = obj.get("ledger_seq").and_then(Value::as_i64).unwrap_or(1);
                Some(Self {
                    work_item_id,
                    title,
                    status,
                    assignee,
                    priority,
                    ledger_seq,
                })
            })
            .collect()
    }
}

pub fn render_state_strip(
    envelope: &DiscoveryEnvelope,
    row_count: usize,
    causal_token: Option<CausalToken>,
    last_event: &str,
) -> Markup {
    let token_str = causal_token
        .map(format_causal_token_header)
        .unwrap_or_else(|| "none".to_string());
    let js_bytes = INLINE_JS.len();

    html! {
        div class="state-strip" {
            span class="pill ok" { "PGaAF v3 · Variant A" }
            span class="pill" { "schema: " (envelope.schema_version) }
            span class="pill accent" { "Causal Token: " (token_str) }
            span class="pill" { "policy_epoch: " (envelope.policy_epoch) }
            span class="pill" { "items: " (row_count) }
            span class="pill muted" { "inline JS: " (js_bytes) " B · 0 bundler" }
            span class="last-event" { (last_event) }
        }
    }
}

pub fn render_board(items: &[WorkItemRow]) -> Markup {
    html! {
        section class="table-panel" aria-label="LedgerDesk Work Items" {
            div class="panel-head" {
                h2 { "LedgerDesk Work Items" }
                button type="button" class="btn primary" commandfor="create-modal" command="show-modal" {
                    "+ New Work Item"
                }
            }
            @if items.is_empty() {
                p class="empty-state" { "No work items yet. Create one using the modal above." }
            } @else {
                table {
                    thead {
                        tr {
                            th { "Title" }
                            th { "Status" }
                            th { "Assignee" }
                            th { "Priority" }
                            th { "ledger_seq" }
                            th { "Action" }
                        }
                    }
                    tbody {
                        @for item in items {
                            tr {
                                td { strong { (item.title) } }
                                td { span class="badge" { (item.status) } }
                                td { (item.assignee) }
                                td { code { (item.priority) } }
                                td { code { (item.ledger_seq) } }
                                td {
                                    form method="post" action="/web/commands/desk.assign_work_item" class="inline-assign" {
                                        input type="hidden" name="work_item_id" value=(item.work_item_id);
                                        input type="hidden" name="expected_ledger_seq" value=(item.ledger_seq);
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
}

pub fn render_revoked_fragment(policy_epoch: i64) -> Markup {
    html! {
        strong { "Session revoked: " }
        "policy_epoch advanced to " code { (policy_epoch) }
        ". Reload or re-authenticate to re-discover the surface."
    }
}

pub fn render_session_lost_fragment(reason: &str) -> Markup {
    html! {
        "Session unauthorized or forbidden: " (reason) ". Reload or re-authenticate."
    }
}

pub fn render_atelier_preview_fragment(res: &FormaPreviewResult) -> Markup {
    let sha = res.forma_ir_sha256.as_deref().unwrap_or("-");
    html! {
        div class="preview-summary" {
            @if res.valid {
                span class="badge ok" { "valid" }
            } @else {
                span class="badge danger" { "invalid" }
            }
            " forma_ir_sha256: " code { (sha) }
            " · compiled_sql_units: " code { (res.compiled_sql_units) }
        }
        @if res.valid {
            p class="sub" {
                "Register this revision: copy forma_ir_sha256 into the atelier.register_revision dialog."
            }
        }
        @if !res.diagnostics.is_empty() {
            ul class="preview-diagnostics" {
                @for diag in &res.diagnostics {
                    li { (diag) }
                }
            }
        }
    }
}

/// Pure server-side `<dialog open id="conflict-dialog">` rendered on HTTP `409` `P0009` (`ADR-068`).
pub struct ConflictDialogProps<'a> {
    pub contract_id: &'a str,
    pub reload_href: &'a str,
    pub detail: &'a str,
    pub conflict: Option<&'a ConflictContext>,
    pub can_reapply: bool,
    pub reapply_fields: &'a [(String, String)],
    pub fresh_idempotency_key: &'a str,
}

fn sorted_head_entries(head: &Value) -> Option<Vec<(String, String)>> {
    let obj = head.as_object()?;
    let mut entries: Vec<(String, String)> = obj
        .iter()
        .map(|(k, v)| {
            let formatted = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            (k.clone(), formatted)
        })
        .collect();
    entries.sort_by(|(a, _), (b, _)| a.cmp(b));
    Some(entries)
}

pub fn render_conflict_dialog(props: &ConflictDialogProps<'_>) -> Markup {
    let action_url = format!("/web/commands/{}", props.contract_id);
    let head_entries = props
        .conflict
        .and_then(|c| c.server_head.as_ref())
        .and_then(sorted_head_entries);
    html! {
        dialog open id="conflict-dialog" aria-labelledby="conflict-dialog-title" {
            h2 id="conflict-dialog-title" { "Precondition Conflict" }
            p class="sub" { (props.detail) }
            @if let Some(conflict) = props.conflict {
                dl class="kv" {
                    dt { "entity_key" } dd { code { (conflict.entity_key) } }
                    dt { "expected_ledger_seq" } dd { code { (conflict.expected_ledger_seq) } }
                    dt { "actual_ledger_seq" } dd { code { (conflict.actual_ledger_seq) } }
                }
                @if props.can_reapply {
                    @if let Some(head) = conflict.server_head.as_ref() {
                        h3 { "Current Server Head" }
                        @if let Some(ref entries) = head_entries {
                            dl class="kv" {
                                @for (key, val) in entries {
                                    dt { (key) }
                                    dd { code { (val) } }
                                }
                            }
                        } @else {
                            pre { (head.to_string()) }
                        }
                    }
                    div class="modal-actions" {
                        a class="btn" href=(props.reload_href) { "Reload" }
                        form method="post" action=(action_url) class="conflict-reapply-form" {
                            @for (k, v) in props.reapply_fields {
                                input type="hidden" name=(k) value=(v);
                            }
                            input type="hidden" name="idempotency_key" value=(props.fresh_idempotency_key);
                            button type="submit" class="btn primary" { "Reapply" }
                        }
                    }
                } @else {
                    div class="error-banner" role="alert" {
                        strong { "Reload required: " }
                        "Server head snapshot is unavailable or this command cannot be safely reapplied."
                    }
                    div class="modal-actions" {
                        a class="btn primary" href=(props.reload_href) { "Reload" }
                    }
                }
            } @else {
                div class="error-banner" role="alert" {
                    strong { "Reload required: " }
                    "Reload the page to fetch the latest server state."
                }
                div class="modal-actions" {
                    a class="btn primary" href=(props.reload_href) { "Reload" }
                }
            }
        }
    }
}

pub fn render_variant_a_page(
    envelope: &DiscoveryEnvelope,
    items: &[WorkItemRow],
    causal_token: Option<CausalToken>,
) -> Markup {
    render_variant_a_page_with_conflict(envelope, items, causal_token, None)
}

pub fn render_variant_a_page_with_conflict(
    envelope: &DiscoveryEnvelope,
    items: &[WorkItemRow],
    causal_token: Option<CausalToken>,
    conflict_dialog: Option<Markup>,
) -> Markup {
    let token_str = causal_token
        .map(format_causal_token_header)
        .unwrap_or_else(|| "none".to_string());
    let surface_json = serde_json::to_string_pretty(envelope).unwrap_or_default();

    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                title { "PGaAF v3 · LedgerDesk (Wave 2 Hypermedia)" }
                style { (PreEscaped(CSS)) }
            }
            body data-schema="desk" {
                header class="topbar" {
                    div class="brand" {
                        h1 { "PGaAF v3 · LedgerDesk" }
                        p class="sub" { "axum + maud + native <dialog>/<popover>/<form> + 50ms coalesced SSE · zero JS bundler · zero PG drivers" }
                    }
                    div class="actions" {
                        button type="button" class="btn" commandfor="surface-popover" command="toggle-popover" {
                            "Surface & Causal Inspector"
                        }
                    }
                }

                div id="revoked-banner" class="revoked-banner" hidden {}

                (render_schema_switcher(envelope, "desk"))

                div id="state-strip" {
                    (render_state_strip(envelope, items.len(), causal_token, "Connected — live 50ms coalesced SSE"))
                }

                main id="board-region" {
                    (render_board(items))
                }

                div id="surface-popover" popover {
                    h2 { "discover_surface('web', 3, 'all')" }
                    dl class="kv" {
                        dt { "schema_version" } dd { code { (envelope.schema_version) } }
                        dt { "policy_epoch" } dd { code { (envelope.policy_epoch) } }
                        dt { "Causal Token" } dd { code { (token_str) } }
                        dt { "operations" } dd { code { (envelope.operations.len()) } }
                    }
                    pre { (surface_json) }
                    button type="button" class="btn small" commandfor="surface-popover" command="hide-popover" { "Close" }
                }

                dialog id="create-modal" aria-labelledby="create-modal-title" {
                    h2 id="create-modal-title" { "Create Work Item (desk.create_work_item)" }
                    form method="post" action="/web/commands/desk.create_work_item" class="modal-form" {
                        label for="modal-title-input" { "Title (3–120 characters)" }
                        input id="modal-title-input" name="title" type="text" required autofocus
                              minlength="3" maxlength="120" placeholder="e.g. Verify standby failover";
                        div class="error-msg" { "Error: Title must be 3 to 120 characters." }

                        label for="modal-priority-input" { "Priority (1–5)" }
                        input id="modal-priority-input" name="priority" type="number" required
                              min="1" max="5" value="2";
                        div class="error-msg" { "Error: Priority must be between 1 and 5." }

                        div class="modal-actions" {
                            button type="button" class="btn" commandfor="create-modal" command="close" { "Cancel" }
                            button type="submit" class="btn primary" { "Commit Command" }
                        }
                    }
                }

                @if let Some(dialog) = conflict_dialog {
                    (dialog)
                }

                script type="module" { (PreEscaped(INLINE_JS)) }
            }
        }
    }
}

/// Renders a schema-switcher navigation bar when more than one schema is discovered.
pub fn render_schema_switcher(envelope: &DiscoveryEnvelope, active_schema: &str) -> Markup {
    let schemas = envelope.discovered_schemas();
    if schemas.len() <= 1 {
        return html! {};
    }

    html! {
        nav class="schema-nav" aria-label="Application Schemas" {
            span class="pill muted" { "Apps:" }
            @for schema in &schemas {
                @let href = if schema == "desk" {
                    "/web".to_string()
                } else {
                    format!("/web/apps/{schema}")
                };
                @let cls = if schema == active_schema {
                    "btn small primary"
                } else {
                    "btn small"
                };
                a class=(cls) href=(href) { (schema) }
            }
        }
    }
}

fn sorted_schema_commands<'a>(
    envelope: &'a DiscoveryEnvelope,
    schema: &str,
) -> Vec<&'a DiscoveredOperation> {
    let mut commands: Vec<&DiscoveredOperation> = envelope
        .operations
        .iter()
        .filter(|op| op.schema == schema && op.primitive == "command")
        .collect();
    commands.sort_by(|a, b| a.contract_id.cmp(&b.contract_id));
    commands
}

fn render_app_region_inner(
    envelope: &DiscoveryEnvelope,
    schema: &str,
    list_contract_id: Option<&str>,
    payload: &Value,
    query_error: Option<&str>,
) -> Markup {
    let (columns, rows) = json_to_generic_table(payload);
    let commands = sorted_schema_commands(envelope, schema);

    html! {
        section class="table-panel" aria-label=(format!("{schema} Records")) {
            div class="panel-head" {
                h2 {
                    (schema)
                    @if let Some(cid) = list_contract_id {
                        " · " code { (cid) }
                    }
                }
                div class="actions" {
                    @for (idx, op) in commands.iter().enumerate() {
                        @let modal_id = format!("cmd-modal-{idx}");
                        button type="button" class="btn primary" commandfor=(modal_id) command="show-modal" {
                            "+ " (op.proc)
                        }
                    }
                }
            }
            @if let Some(err_msg) = query_error {
                div class="error-banner" role="alert" {
                    strong { "Query unavailable: " }
                    (err_msg)
                }
            } @else if rows.is_empty() {
                p class="empty-state" { "No records yet. Use one of the discovered commands above." }
            } @else {
                table {
                    thead {
                        tr {
                            @for col in &columns {
                                th { (col) }
                            }
                        }
                    }
                    tbody {
                        @for row in &rows {
                            tr {
                                @for cell in row {
                                    td { (cell) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Renders only the inner `<section class="table-panel">` swapped into `#app-region` by `event: app`.
pub fn render_app_region(
    envelope: &DiscoveryEnvelope,
    schema: &str,
    list_contract_id: &str,
    payload: &Value,
) -> Markup {
    render_app_region_inner(envelope, schema, Some(list_contract_id), payload, None)
}

/// Renders a generic Variant A page for any discovered application schema (`/web/apps/{schema}`).
pub fn render_generic_app_page(
    envelope: &DiscoveryEnvelope,
    schema: &str,
    list_contract_id: Option<&str>,
    payload: &Value,
    causal_token: Option<CausalToken>,
    query_error: Option<&str>,
    preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>,
) -> Markup {
    render_generic_app_page_with_conflict(
        envelope,
        schema,
        list_contract_id,
        payload,
        causal_token,
        query_error,
        preview,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_generic_app_page_with_conflict(
    envelope: &DiscoveryEnvelope,
    schema: &str,
    list_contract_id: Option<&str>,
    payload: &Value,
    causal_token: Option<CausalToken>,
    query_error: Option<&str>,
    preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>,
    conflict_dialog: Option<Markup>,
) -> Markup {
    let token_str = causal_token
        .map(format_causal_token_header)
        .unwrap_or_else(|| "none".to_string());
    let surface_json = serde_json::to_string_pretty(envelope).unwrap_or_default();
    let (_, rows) = json_to_generic_table(payload);
    let commands = sorted_schema_commands(envelope, schema);
    let show_atelier_preview = schema == "atelier"
        && envelope
            .operations
            .iter()
            .any(|op| op.contract_id == "atelier.list_projects");

    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                title { "PGaAF v3 · " (schema) " (Wave 4 Hypermedia)" }
                style { (PreEscaped(CSS)) }
            }
            body data-schema=(schema) {
                header class="topbar" {
                    div class="brand" {
                        h1 { "PGaAF v3 · " (schema) }
                        p class="sub" { "Generic schema-driven Variant A hypermedia · zero JS bundler · zero PG drivers" }
                    }
                    div class="actions" {
                        button type="button" class="btn" commandfor="surface-popover" command="toggle-popover" {
                            "Surface & Causal Inspector"
                        }
                    }
                }

                div id="revoked-banner" class="revoked-banner" hidden {}

                (render_schema_switcher(envelope, schema))

                div id="state-strip" {
                    (render_state_strip(envelope, rows.len(), causal_token, "Connected — live 50ms coalesced SSE"))
                }

                main id="app-region" {
                    (render_app_region_inner(envelope, schema, list_contract_id, payload, query_error))
                }

                @if show_atelier_preview {
                    section class="preview-panel" aria-label="Atelier TOML Preview" {
                        h2 { "Atelier TOML Preview & 3VL Lint" }
                        form id="atelier-preview-form" method="post" action="/web/apps/atelier/preview" class="modal-form" {
                            label for="preview-manifest-toml" { "manifest_toml" }
                            textarea id="preview-manifest-toml" name="manifest_toml" rows="8" required {
                                (preview.map(|(req, _)| req.manifest_toml.as_str()).unwrap_or(""))
                            }

                            label for="preview-models-toml" { "models_toml" }
                            textarea id="preview-models-toml" name="models_toml" rows="8" required {
                                (preview.map(|(req, _)| req.models_toml.as_str()).unwrap_or(""))
                            }

                            label for="preview-expected-sha256" { "expected_sha256 (optional)" }
                            input id="preview-expected-sha256" name="expected_sha256" type="text"
                                  value=(preview.map(|(req, _)| req.expected_sha256.as_str()).unwrap_or(""));

                            div class="modal-actions" {
                                button type="submit" class="btn primary" { "Preview & 3VL Lint" }
                            }
                        }
                        div id="atelier-preview-result" class="preview-result" {
                            @if let Some((_, res)) = preview {
                                (render_atelier_preview_fragment(res))
                            }
                        }
                    }
                }

                div id="surface-popover" popover {
                    h2 { "discover_surface('web', 3, 'all')" }
                    dl class="kv" {
                        dt { "app_schema" } dd { code { (schema) } }
                        dt { "schema_version" } dd { code { (envelope.schema_version) } }
                        dt { "policy_epoch" } dd { code { (envelope.policy_epoch) } }
                        dt { "Causal Token" } dd { code { (token_str) } }
                        dt { "operations" } dd { code { (envelope.operations.len()) } }
                    }
                    pre { (surface_json) }
                    button type="button" class="btn small" commandfor="surface-popover" command="hide-popover" { "Close" }
                }

                @for (idx, op) in commands.iter().enumerate() {
                    @let modal_id = format!("cmd-modal-{idx}");
                    @let title_id = format!("cmd-modal-title-{idx}");
                    @let action_url = format!("/web/commands/{}", op.contract_id);
                    @let arg_specs: Vec<_> = op.arg_specs.iter().filter(|a| a.name != "idempotency_key").collect();
                    dialog id=(modal_id) aria-labelledby=(title_id) {
                        h2 id=(title_id) { (op.summary) " (" (op.contract_id) ")" }
                        form method="post" action=(action_url) class="modal-form" {
                            @for arg in &arg_specs {
                                @let input_id = format!("cmd-{idx}-{}", arg.name);
                                @let arg_schema = envelope.type_catalog.to_json_schema(&arg.type_ref);
                                @let json_ty = arg_schema.get("type").and_then(Value::as_str).unwrap_or("string");
                                @let enum_opts = envelope.type_catalog.enum_labels(&arg.type_ref);
                                @let prefill = if op.contract_id == "atelier.register_revision" {
                                    preview.and_then(|(req, _)| match arg.name.as_str() {
                                        "manifest_toml" => Some(req.manifest_toml.as_str()),
                                        "models_toml" => Some(req.models_toml.as_str()),
                                        _ => None,
                                    })
                                } else {
                                    None
                                };
                                label for=(input_id) { (arg.name) " (" (arg.type_ref) ")" }
                                @if arg.name.ends_with("_toml") {
                                    textarea id=(input_id) name=(arg.name) rows="8" required {
                                        (prefill.unwrap_or(""))
                                    }
                                } @else if let Some(labels) = enum_opts {
                                    select id=(input_id) name=(arg.name) {
                                        @for lbl in labels {
                                            option value=(lbl) { (lbl) }
                                        }
                                    }
                                } @else if json_ty == "boolean" {
                                    select id=(input_id) name=(arg.name) {
                                        option value="false" { "false" }
                                        option value="true" { "true" }
                                    }
                                } @else if json_ty == "integer" || json_ty == "number" {
                                    input id=(input_id) name=(arg.name) type="number" required;
                                    div class="error-msg" { "Error: Enter a valid number for " (arg.name) "." }
                                } @else {
                                    input id=(input_id) name=(arg.name) type="text" required;
                                    div class="error-msg" { "Error: Enter a value for " (arg.name) "." }
                                }
                            }
                            div class="modal-actions" {
                                button type="button" class="btn" commandfor=(modal_id) command="close" { "Cancel" }
                                button type="submit" class="btn primary" { "Commit Command" }
                            }
                        }
                    }
                }

                @if let Some(dialog) = conflict_dialog {
                    (dialog)
                }

                script type="module" { (PreEscaped(INLINE_JS)) }
            }
        }
    }
}

pub fn render_login_page(detail: &str) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                title { "PGaAF v3 · Authenticate Web Session" }
                style { (PreEscaped(CSS)) }
            }
            body {
                main class="auth-panel" {
                    h1 { "PGaAF v3 · Web Session Bootstrap" }
                    p class="sub" { (detail) }
                    form method="post" action="/web/session" class="modal-form" {
                        label for="session-token-input" { "OAuth 2.1 Bearer JWT" }
                        input id="session-token-input" name="token" type="password" required minlength="10"
                              placeholder="Paste signed Ed25519 JWT...";
                        div class="error-msg" { "Error: Enter a valid bearer JWT." }
                        div class="modal-actions" {
                            button type="submit" class="btn primary" { "Start Session" }
                        }
                    }
                }
            }
        }
    }
}

const CSS: &str = r#"
:root {
  color-scheme: light dark;
  /* Catppuccin Latte (Light) */
  --bg: #eff1f5; --surface: #e6e9ef; --card: #ffffff; --text: #4c4f69; --muted: #5c5f77;
  --accent: #1e66f5; --accent-fg: #ffffff; --danger: #d20f39; --ok: #40a02b; --border: #bcc0cc;
}
@media (prefers-color-scheme: dark) {
  :root {
    /* Catppuccin Mocha (Dark) */
    --bg: #1e1e2e; --surface: #181825; --card: #313244; --text: #cdd6f4; --muted: #a6adc8;
    --accent: #89b4fa; --accent-fg: #1e1e2e; --danger: #f38ba8; --ok: #a6e3a1; --border: #45475a;
  }
}
* { box-sizing: border-box; }
body { margin: 0; font: 15px/1.5 system-ui, sans-serif; background: var(--bg); color: var(--text); padding: 1.25rem 1.5rem 3rem; }
.topbar { display: flex; justify-content: space-between; align-items: center; gap: 1rem; flex-wrap: wrap; border-bottom: 1px solid var(--border); padding-bottom: .75rem; }
.topbar h1 { margin: 0; font-size: 1.25rem; }
.sub { margin: .2rem 0 0; color: var(--muted); font-size: .85rem; }
.actions { display: flex; gap: .5rem; align-items: center; flex-wrap: wrap; }
.schema-nav { display: flex; gap: .5rem; flex-wrap: wrap; align-items: center; margin: .75rem 0 0; }
.schema-nav a { text-decoration: none; }
.state-strip { display: flex; gap: .5rem; flex-wrap: wrap; align-items: center; margin: .9rem 0 1.2rem; padding: .6rem .8rem; background: var(--surface); border: 1px solid var(--border); border-radius: 8px; font-size: .85rem; }
.pill { padding: .15rem .55rem; border-radius: 999px; background: var(--card); border: 1px solid var(--border); font-family: ui-monospace, monospace; }
.pill.accent { border-color: var(--accent); color: var(--accent); }
.pill.ok { border-color: var(--ok); color: var(--ok); }
.pill.muted { color: var(--muted); }
.last-event { margin-left: auto; color: var(--muted); }
.revoked-banner { margin: .75rem 0; padding: .75rem 1rem; border-radius: 8px; border: 2px solid var(--danger); background: var(--surface); color: var(--danger); font-weight: 600; }
.panel-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: .75rem; }
.empty-state { padding: 1.25rem; background: var(--surface); border: 1px solid var(--border); border-radius: 8px; color: var(--muted); }
table { width: 100%; border-collapse: collapse; background: var(--surface); border: 1px solid var(--border); border-radius: 8px; overflow: hidden; }
th, td { text-align: left; padding: .65rem .8rem; border-bottom: 1px solid var(--border); }
th { color: var(--muted); font-size: .8rem; text-transform: uppercase; }
.badge { padding: .15rem .5rem; border-radius: 6px; background: var(--card); border: 1px solid var(--border); font-family: ui-monospace, monospace; font-size: .8rem; }
.btn { padding: .45rem .85rem; border-radius: 6px; border: 1px solid var(--border); background: var(--card); color: var(--text); cursor: pointer; font: inherit; }
.btn.primary { background: var(--accent); color: var(--accent-fg); border-color: var(--accent); font-weight: 600; }
.btn.small { padding: .25rem .6rem; font-size: .85rem; }
.kv { display: grid; grid-template-columns: 140px 1fr; gap: .35rem .8rem; margin: .5rem 0 1rem; }
.kv dt { color: var(--muted); }
.modal-form { display: flex; flex-direction: column; gap: .5rem; margin-top: .75rem; }
.auth-panel { max-width: 480px; margin: 3rem auto; padding: 1.5rem; background: var(--surface); border: 1px solid var(--border); border-radius: 10px; }
input[type="text"], input[type="number"], input[type="password"], select, textarea { padding: .5rem .65rem; border-radius: 6px; border: 1px solid var(--border); background: var(--card); color: var(--text); font: inherit; }
textarea { font-family: ui-monospace, monospace; font-size: .85rem; }
.error-banner { margin: .75rem 0; padding: .75rem 1rem; border-radius: 8px; border: 1px solid var(--danger); background: var(--surface); color: var(--danger); }
.preview-panel { margin-top: 1.5rem; padding: 1rem 1.25rem; background: var(--surface); border: 1px solid var(--border); border-radius: 8px; }
.preview-result { margin-top: .75rem; }
.badge.ok { border-color: var(--ok); color: var(--ok); }
.badge.danger { border-color: var(--danger); color: var(--danger); }
input:user-invalid { border-color: var(--danger); }
.error-msg { display: none; color: var(--danger); font-size: .85rem; }
input:user-invalid + .error-msg { display: block; }
dialog:modal { overscroll-behavior: contain; background: var(--surface); color: var(--text); border: 1px solid var(--accent); border-radius: 10px; padding: 1.25rem; width: min(460px, 92vw); }
dialog::backdrop { overflow: hidden; overscroll-behavior: contain; background: rgba(17, 17, 27, 0.72); }
.modal-actions { display: flex; justify-content: flex-end; gap: .5rem; margin-top: .5rem; }
[popover] { background: var(--surface); color: var(--text); border: 1px solid var(--accent); border-radius: 10px; padding: 1rem; max-width: min(640px, 92vw); max-height: 75vh; overflow: auto; }
[popover] pre { background: var(--card); padding: .75rem; border-radius: 6px; overflow: auto; font-size: .8rem; }
"#;
