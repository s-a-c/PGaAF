#![forbid(unsafe_code)]

//! Milestone M10 Wave 8 Live PG 19 Conformance Suite (`S-1095`, `0532` §10.5):
//!
//! 1. **Block 1 (`ADR-068`):** Structured `P0009` `ConflictContext` across `desk`, `atelier`, and
//!    `b3zl`, strict `409` disambiguation via `GatewayHttpClient`, `Web` `409 text/html`
//!    `<dialog open id="conflict-dialog">` with Reload + Reapply submission + `INLINE_JS <= 2,048` B,
//!    and `TUI --smoke` against the live gateway.
//! 2. **Block 2 (`ADR-069`):** Idempotent `20261223_m10_sse_backfill_and_kek_rotation.sql`
//!    migration, eviction-first `(TLI, LSN)` SSE backfill across `/v3/events/all`, `/web/events`,
//!    and `/v3/a2ui/stream` with zero duplicates, cross-tenant `runtime.read_sse_backfill`
//!    isolation, `event: resync` on `tli_mismatch`, `retention_gap` (with older `dead_letter`
//!    present), and `cap_exceeded`, HTTP `400` on invalid `Last-Event-ID`, and immediate
//!    `409 Policy Epoch Stale` / live `event: revoked` on `policy_epoch` bump.
//! 3. **Block 3 (`ADR-070`):** Compiled `pgaaf-bin-cli` `rex emit-lua` (Lua 5.4 AST + deterministic
//!    `live_pane` + golden SHA-256), `rex status --format json`, and `rex watch --smoke --schema desk`
//!    with OSC `7501`/`7577` verification and zero secret leakage (`OSC7577_TOKEN`,
//!    `PGAAF_OAUTH_BEARER`, `PGPASSWORD`).
//! 4. **Block 4 (`ADR-071`):** Online zero-ledger-rewrite KEK rotation (`V1 -> V2`) via
//!    `run_rotate_kek_with_telemetry`, shredded-tenant skipping, `pgaaf_kek_rotations_total`
//!    telemetry increments, idempotent rerun, zero `A3` Fact Ledger mutations, and post-rotation
//!    `V1`-era decode + `V2` writes after retiring `V1` from `KekRing`.

use futures_util::StreamExt;
use pgaaf_bin_dba_ops::inspect::{OutputFormat, SessionTimeouts};
use pgaaf_bin_dba_ops::offboard::run_tenant_command;
use pgaaf_bin_dba_ops::rotate_kek::{TenantRotateKekOptions, run_rotate_kek_with_telemetry};
use pgaaf_bin_gateway::backend::PgGatewayBackend;
use pgaaf_bin_gateway::{GatewayConfig, GatewayServer};
use pgaaf_conformance::harness::{
    MockIdp, MultiAppEnv, connect, dsn_for_db, dsn_for_role, sql_dir, workspace_root,
};
use pgaaf_conformance::{gateway_password, operator_password, primary_dsn, worker_password};
use pgaaf_core_axioms::{AppInstanceId, Sha256Digest, TenantId};
use pgaaf_decision_atelier::generated::{
    FORMA_IR_SHA256 as ATELIER_IR_SHA256, FORMA_SCHEMA_NAME as ATELIER_SCHEMA_NAME,
};
use pgaaf_decision_b3zl::generated::{
    FORMA_IR_SHA256 as B3ZL_IR_SHA256, FORMA_SCHEMA_NAME as B3ZL_SCHEMA_NAME,
};
use pgaaf_decision_ledgerdesk::generated::{
    FORMA_IR_SHA256 as DESK_IR_SHA256, FORMA_SCHEMA_NAME as DESK_SCHEMA_NAME,
};
use pgaaf_foundation::gateway_client::GatewayHttpClient;
use pgaaf_foundation::{
    ConflictContext, DiscoveryEnvelope, IDEMPOTENCY_KEY_HEADER, SseBackfillCursor,
};
use pgaaf_strata::{KekRing, MasterKek, PgWire, TelemetrySink, is_encrypted_envelope};
use pgaaf_surface_rex::emit_lua_sha256;
use pgaaf_surface_tui::{TuiConfig, run_smoke};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_postgres::Client;
use uuid::Uuid;

const INLINE_SCRIPT_MAX_BYTES: usize = 2_048;

#[derive(Debug, Clone)]
struct SseFrameWithId {
    id: Option<String>,
    event: String,
    data: String,
}

fn spawn_sse_reader_with_id(
    resp: reqwest::Response,
) -> (
    mpsc::UnboundedReceiver<SseFrameWithId>,
    tokio::task::JoinHandle<()>,
) {
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = tokio::spawn(async move {
        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        let mut current_id: Option<String> = None;
        let mut current_event = String::new();
        let mut data_lines: Vec<String> = Vec::new();

        while let Some(chunk_res) = stream.next().await {
            let Ok(bytes) = chunk_res else {
                break;
            };
            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(idx) = buf.find('\n') {
                let line = buf[..idx].trim_end_matches('\r').to_string();
                buf.drain(..=idx);
                if line.is_empty() {
                    if current_id.is_some() || !current_event.is_empty() || !data_lines.is_empty() {
                        let _ = tx.send(SseFrameWithId {
                            id: current_id.take(),
                            event: std::mem::take(&mut current_event),
                            data: std::mem::take(&mut data_lines).join("\n"),
                        });
                    }
                    continue;
                }
                if line.starts_with(':') {
                    continue;
                }
                if let Some(id_val) = line.strip_prefix("id:") {
                    current_id = Some(id_val.trim().to_string());
                } else if let Some(ev_val) = line.strip_prefix("event:") {
                    current_event = ev_val.trim().to_string();
                } else if let Some(data_val) = line.strip_prefix("data:") {
                    data_lines.push(data_val.trim_start().to_string());
                }
            }
        }
        if current_id.is_some() || !current_event.is_empty() || !data_lines.is_empty() {
            let _ = tx.send(SseFrameWithId {
                id: current_id,
                event: current_event,
                data: data_lines.join("\n"),
            });
        }
    });
    (rx, handle)
}

async fn seed_tenant_principal(
    admin: &Client,
    tenant_id: Uuid,
    app_instance_id: Uuid,
    principal_id: Uuid,
    roles: &[&str],
) {
    admin
        .execute(
            "INSERT INTO runtime.tenant_entitlements \
                (tenant_id, subscription_tier, max_app_instances, max_entities_per_instance) \
             VALUES ($1, 'pro', 10, 500) \
             ON CONFLICT (tenant_id) DO NOTHING",
            &[&tenant_id],
        )
        .await
        .expect("seed tenant_entitlements");
    admin
        .execute(
            "INSERT INTO runtime.app_instances \
                (tenant_id, app_instance_id, app_slug, instance_name) \
             VALUES ($1, $2, 'ledgerdesk', 'primary') \
             ON CONFLICT (tenant_id, app_instance_id) DO NOTHING",
            &[&tenant_id, &app_instance_id],
        )
        .await
        .expect("seed app_instances");
    let role_vec: Vec<String> = roles.iter().map(|r| (*r).to_string()).collect();
    let dn = format!("cn={principal_id},o=pgaaf-m10");
    admin
        .execute(
            "INSERT INTO runtime.principal_bindings \
                (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) \
             VALUES ($1, $2, $3, $4, $5::text[]::runtime.no_null_ident_array)",
            &[&tenant_id, &app_instance_id, &principal_id, &dn, &role_vec],
        )
        .await
        .expect("seed principal_bindings");
}

async fn set_pooled_ctx(
    client: &Client,
    tenant_id: Uuid,
    app_instance_id: Uuid,
    principal_id: Uuid,
    roles: &[&str],
) {
    let roles_csv = roles.join(",");
    client
        .execute(
            "SELECT set_config('app.tenant_id', $1, true), \
                    set_config('app.instance_id', $2, true), \
                    set_config('app.principal_id', $3, true), \
                    set_config('app.roles', $4, true)",
            &[
                &tenant_id.to_string(),
                &app_instance_id.to_string(),
                &principal_id.to_string(),
                &roles_csv,
            ],
        )
        .await
        .expect("set pooled ctx");
}

fn dba_ops_binary_path() -> PathBuf {
    if let Ok(path) = std::env::var("CARGO_BIN_EXE_dba-ops") {
        let p = PathBuf::from(path);
        if p.exists() {
            return p;
        }
    }
    let root = workspace_root();
    let status = Command::new("cargo")
        .args(["build", "-p", "pgaaf-bin-dba-ops", "--bin", "dba-ops"])
        .current_dir(&root)
        .status()
        .expect("build dba-ops");
    assert!(
        status.success(),
        "cargo build -p pgaaf-bin-dba-ops --bin dba-ops must succeed"
    );
    root.join("target").join("debug").join("dba-ops")
}

fn cli_binary_path() -> PathBuf {
    if let Ok(path) = std::env::var("CARGO_BIN_EXE_pgaaf-bin-cli") {
        let p = PathBuf::from(path);
        if p.exists() {
            return p;
        }
    }
    let root = workspace_root();
    let status = Command::new("cargo")
        .args(["build", "-p", "pgaaf-bin-cli"])
        .current_dir(&root)
        .status()
        .expect("build pgaaf-bin-cli");
    assert!(status.success(), "cargo build -p pgaaf-bin-cli must succeed");
    root.join("target").join("debug").join("pgaaf-bin-cli")
}

fn extract_inline_module_script(html: &str) -> Option<String> {
    let start_tag = "<script type=\"module\">";
    let start = html.find(start_tag)? + start_tag.len();
    let rest = &html[start..];
    let end = rest.find("</script>")?;
    Some(rest[..end].to_string())
}

fn extract_reapply_hidden_inputs(html: &str) -> Vec<(String, String)> {
    let form_marker = "class=\"conflict-reapply-form\"";
    let form_pos = html
        .find(form_marker)
        .expect("conflict-reapply-form must exist in 409 HTML");
    let form_tail = &html[form_pos..];
    let form_end = form_tail
        .find("</form>")
        .expect("closing </form> must exist");
    let form_body = &form_tail[..form_end];

    let mut inputs = Vec::new();
    let mut cursor = form_body;
    while let Some(idx) = cursor.find("<input ") {
        cursor = &cursor[idx + 7..];
        let Some(tag_end) = cursor.find('>') else {
            break;
        };
        let tag = &cursor[..tag_end];
        cursor = &cursor[tag_end + 1..];
        let name = extract_html_attr(tag, "name");
        let value = extract_html_attr(tag, "value");
        if let (Some(k), Some(v)) = (name, value) {
            inputs.push((k, v));
        }
    }
    inputs
}

fn extract_html_attr(tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

// =============================================================================
// Block 1: ADR-068 Conflict UX across desk, atelier, b3zl, Web, and TUI
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn adr068_conflict_ux_across_desk_atelier_b3zl_web_and_tui() {
    let env = MultiAppEnv::start("pgaaf_m10_w8_c", [0x81; 32], "m10-w8-conflict-kid").await;
    let base = env.gw.public_base_url.clone();
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("build reqwest client");

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    let roles = ["desk_operator", "atelier_author", "b3zl_operator"];
    seed_tenant_principal(&env.admin, tenant, instance, principal, &roles).await;
    let jwt = env.idp.mint_jwt(tenant, instance, principal, &roles, 1);

    // --- 1a. desk.assign_work_item live P0009 commit race ---
    let desk_create = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({ "title": "Wave8 Conflict Work Item", "priority": 2 }))
        .send()
        .await
        .expect("desk.create_work_item");
    assert_eq!(desk_create.status().as_u16(), 202);
    let desk_receipt: Value = desk_create.json().await.expect("desk receipt json");
    let work_item_id = desk_receipt["public_id"]
        .as_str()
        .expect("desk work_item public_id")
        .to_string();

    let desk_advance = http
        .post(format!("{base}/v3/commands/desk.assign_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "work_item_id": work_item_id,
            "assignee": "alice",
            "expected_ledger_seq": 1
        }))
        .send()
        .await
        .expect("advance desk work item");
    assert_eq!(desk_advance.status().as_u16(), 202);

    let desk_conflict_resp = http
        .post(format!("{base}/v3/commands/desk.assign_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "work_item_id": work_item_id,
            "assignee": "bob",
            "expected_ledger_seq": 1
        }))
        .send()
        .await
        .expect("stale desk.assign_work_item");
    assert_eq!(desk_conflict_resp.status().as_u16(), 409);
    let desk_problem: Value = desk_conflict_resp.json().await.expect("desk 409 problem");
    assert_eq!(
        desk_problem["type"],
        "urn:pgaaf:error:precondition-conflict"
    );
    assert_eq!(desk_problem["retryable"], true);
    let desk_ctx: ConflictContext =
        serde_json::from_value(desk_problem["conflict"].clone()).expect("desk ConflictContext");
    assert_eq!(desk_ctx.entity_key, format!("desk.work_item:{work_item_id}"));
    assert_eq!(desk_ctx.expected_ledger_seq, 1);
    assert_eq!(desk_ctx.actual_ledger_seq, 2);
    let desk_head = desk_ctx
        .server_head
        .as_ref()
        .expect("desk server_head must be populated");
    assert_eq!(desk_head["ledger_seq"], 2);
    assert_eq!(desk_head["assignee"], "alice");

    // --- 1b. Strict 409 disambiguation via GatewayHttpClient ---
    let gw_client = GatewayHttpClient::new("cli", &base, Some(jwt.clone()));
    let client_err = gw_client
        .execute_command_raw(
            "desk.assign_work_item",
            &json!({
                "work_item_id": work_item_id,
                "assignee": "charlie",
                "expected_ledger_seq": 1
            }),
        )
        .await
        .expect_err("stale expected_ledger_seq must fail with 409");
    assert!(
        client_err.is_precondition_conflict(),
        "expected is_precondition_conflict() == true, got {client_err:?}"
    );
    assert!(
        !client_err.is_policy_epoch_stale(),
        "P0009 must never be misclassified as policy_epoch_stale"
    );
    let err_conflict = client_err
        .conflict
        .as_ref()
        .expect("HttpError.conflict must be populated");
    assert_eq!(err_conflict.actual_ledger_seq, 2);
    assert!(err_conflict.server_head.is_some());

    // --- 1c. atelier.update_project_status live P0009 commit race ---
    let atelier_create = http
        .post(format!("{base}/v3/commands/atelier.create_project"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "slug": "wave8_conflict_proj",
            "title": "Wave8 Conflict Project",
            "target_schema": "wave8_proj_schema"
        }))
        .send()
        .await
        .expect("atelier.create_project");
    assert_eq!(atelier_create.status().as_u16(), 202);
    let atelier_receipt: Value = atelier_create.json().await.expect("atelier receipt");
    let project_id = atelier_receipt["public_id"]
        .as_str()
        .expect("atelier project public_id")
        .to_string();

    let atelier_advance = http
        .post(format!("{base}/v3/commands/atelier.update_project_status"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "model_project_id": project_id,
            "status": "verified",
            "expected_ledger_seq": 1
        }))
        .send()
        .await
        .expect("advance atelier project");
    assert!(
        matches!(atelier_advance.status().as_u16(), 200..=202),
        "expected 2xx from atelier.update_project_status, got {}",
        atelier_advance.status()
    );

    let atelier_conflict_resp = http
        .post(format!("{base}/v3/commands/atelier.update_project_status"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "model_project_id": project_id,
            "status": "published",
            "expected_ledger_seq": 1
        }))
        .send()
        .await
        .expect("stale atelier.update_project_status");
    assert_eq!(atelier_conflict_resp.status().as_u16(), 409);
    let atelier_problem: Value = atelier_conflict_resp.json().await.expect("atelier 409");
    assert_eq!(
        atelier_problem["type"],
        "urn:pgaaf:error:precondition-conflict"
    );
    assert_eq!(atelier_problem["retryable"], true);
    let atelier_ctx: ConflictContext =
        serde_json::from_value(atelier_problem["conflict"].clone())
            .expect("atelier ConflictContext");
    assert_eq!(
        atelier_ctx.entity_key,
        format!("atelier.model_project:{project_id}")
    );
    assert_eq!(atelier_ctx.expected_ledger_seq, 1);
    assert_eq!(atelier_ctx.actual_ledger_seq, 2);
    let atelier_head = atelier_ctx
        .server_head
        .as_ref()
        .expect("atelier server_head must be populated");
    assert_eq!(atelier_head["status"], "verified");
    assert_eq!(atelier_head["ledger_seq"], 2);

    // --- 1d. b3zl.transition_bead live P0009 commit race ---
    let b3zl_create = http
        .post(format!("{base}/v3/commands/b3zl.create_bead"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "label": "Wave8 Conflict Bead",
            "owner": "init_owner"
        }))
        .send()
        .await
        .expect("b3zl.create_bead");
    assert!(
        matches!(b3zl_create.status().as_u16(), 200..=202),
        "expected 2xx from b3zl.create_bead, got {}",
        b3zl_create.status()
    );
    let b3zl_receipt: Value = b3zl_create.json().await.expect("b3zl receipt");
    let bead_id = b3zl_receipt["public_id"]
        .as_str()
        .expect("b3zl bead public_id")
        .to_string();

    let b3zl_advance = http
        .post(format!("{base}/v3/commands/b3zl.transition_bead"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "bead_id": bead_id,
            "state": "active",
            "owner": "alice",
            "expected_ledger_seq": 1
        }))
        .send()
        .await
        .expect("advance b3zl bead");
    assert!(
        matches!(b3zl_advance.status().as_u16(), 200..=202),
        "expected 2xx from b3zl.transition_bead, got {}",
        b3zl_advance.status()
    );

    let b3zl_conflict_resp = http
        .post(format!("{base}/v3/commands/b3zl.transition_bead"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({
            "bead_id": bead_id,
            "state": "done",
            "owner": "bob",
            "expected_ledger_seq": 1
        }))
        .send()
        .await
        .expect("stale b3zl.transition_bead");
    assert_eq!(b3zl_conflict_resp.status().as_u16(), 409);
    let b3zl_problem: Value = b3zl_conflict_resp.json().await.expect("b3zl 409");
    assert_eq!(
        b3zl_problem["type"],
        "urn:pgaaf:error:precondition-conflict"
    );
    assert_eq!(b3zl_problem["retryable"], true);
    let b3zl_ctx: ConflictContext =
        serde_json::from_value(b3zl_problem["conflict"].clone()).expect("b3zl ConflictContext");
    assert_eq!(b3zl_ctx.entity_key, format!("b3zl.bead:{bead_id}"));
    assert_eq!(b3zl_ctx.expected_ledger_seq, 1);
    assert_eq!(b3zl_ctx.actual_ledger_seq, 2);
    let b3zl_head = b3zl_ctx
        .server_head
        .as_ref()
        .expect("b3zl server_head must be populated");
    assert_eq!(b3zl_head["state"], "active");
    assert_eq!(b3zl_head["ledger_seq"], 2);

    // --- 1e. Web browser form POST -> 409 text/html <dialog open id="conflict-dialog"> + Reapply + INLINE_JS budget ---
    let web_index = http
        .get(format!("{base}/web"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("GET /web");
    assert_eq!(web_index.status().as_u16(), 200);
    let web_html = web_index.text().await.expect("web index html");
    let inline_js =
        extract_inline_module_script(&web_html).expect("<script type=\"module\"> must exist");
    assert!(
        inline_js.len() <= INLINE_SCRIPT_MAX_BYTES,
        "INLINE_JS is {} bytes, exceeds {} cap",
        inline_js.len(),
        INLINE_SCRIPT_MAX_BYTES
    );
    assert!(
        inline_js.contains("es.addEventListener('resync',")
            && inline_js.contains("after_token"),
        "INLINE_JS must register causally fenced resync reload listener"
    );

    let form_conflict_resp = http
        .post(format!("{base}/web/commands/desk.assign_work_item"))
        .bearer_auth(&jwt)
        .header("accept", "text/html")
        .form(&[
            ("work_item_id", work_item_id.as_str()),
            ("assignee", "carol"),
            ("expected_ledger_seq", "1"),
        ])
        .send()
        .await
        .expect("POST /web/commands/desk.assign_work_item form");
    assert_eq!(form_conflict_resp.status().as_u16(), 409);
    let ct = form_conflict_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(
        ct.starts_with("text/html"),
        "expected text/html conflict page, got Content-Type: {ct}"
    );
    let conflict_html = form_conflict_resp.text().await.expect("409 conflict html");
    assert!(
        conflict_html.contains("<dialog open id=\"conflict-dialog\""),
        "409 HTML must contain <dialog open id=\"conflict-dialog\">"
    );
    assert!(
        conflict_html.contains("href=\"/web\""),
        "conflict dialog must contain Reload link"
    );
    assert!(
        conflict_html.contains("action=\"/web/commands/desk.assign_work_item\""),
        "conflict dialog must contain Reapply form targeting desk.assign_work_item"
    );

    let reapply_inputs = extract_reapply_hidden_inputs(&conflict_html);
    let reapply_seq = reapply_inputs
        .iter()
        .find(|(k, _)| k == "expected_ledger_seq")
        .map(|(_, v)| v.as_str());
    assert_eq!(
        reapply_seq,
        Some("2"),
        "Reapply form must carry updated expected_ledger_seq=2, got {reapply_inputs:?}"
    );
    let reapply_idem = reapply_inputs
        .iter()
        .find(|(k, _)| k == "idempotency_key")
        .map(|(_, v)| v.as_str())
        .expect("Reapply form must carry fresh hidden idempotency_key");
    assert!(
        Uuid::parse_str(reapply_idem).is_ok(),
        "Reapply hidden idempotency_key must be a valid UUID, got {reapply_idem}"
    );

    let reapply_resp = http
        .post(format!("{base}/web/commands/desk.assign_work_item"))
        .bearer_auth(&jwt)
        .header("accept", "text/html")
        .form(&reapply_inputs)
        .send()
        .await
        .expect("submit Reapply form");
    assert!(
        matches!(reapply_resp.status().as_u16(), 200 | 303),
        "Reapply form submission must succeed with 303 or 200, got {}",
        reapply_resp.status()
    );

    // --- 1f. TUI --smoke against live gateway ---
    let mut tui_cfg = TuiConfig::new(base.clone(), Some(jwt.clone()));
    tui_cfg.smoke_title = Some("Wave8 TUI Smoke Verification".to_string());
    let smoke_report = run_smoke(tui_cfg)
        .await
        .expect("TUI --smoke must succeed against live gateway");
    assert_eq!(smoke_report.marker, "PGAAF_TUI_SMOKE_OK");

    env.teardown().await;
}

// =============================================================================
// Block 2: ADR-069 Eviction-First (TLI, LSN) SSE Backfill
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn adr069_eviction_first_tli_lsn_sse_backfill_and_resync() {
    let env = MultiAppEnv::start("pgaaf_m10_w8_s", [0x82; 32], "m10-w8-sse-kid").await;
    let base = env.gw.public_base_url.clone();
    let http = reqwest::Client::new();

    // 2a. Verify standalone M10 migration applies idempotently twice on live PG 19
    let mig_sql = std::fs::read_to_string(
        sql_dir()
            .join("migrations")
            .join("20261223_m10_sse_backfill_and_kek_rotation.sql"),
    )
    .expect("read 20261223_m10_sse_backfill_and_kek_rotation.sql");
    let (tx_sql, concurrent_sql) = mig_sql
        .split_once("-- CONCURRENT_INDEXES")
        .expect("M10 migration must separate concurrent statements with -- CONCURRENT_INDEXES");
    for pass in ["first", "second"] {
        env.admin
            .batch_execute(tx_sql)
            .await
            .unwrap_or_else(|e| panic!("{pass} idempotent M10 migration tx block failed: {e}"));
        for stmt in concurrent_sql.split(';') {
            let trimmed = stmt.trim();
            if trimmed.is_empty() {
                continue;
            }
            env.admin
                .execute(trimmed, &[])
                .await
                .unwrap_or_else(|e| {
                    panic!("{pass} idempotent M10 concurrent statement failed ({trimmed}): {e}")
                });
        }
    }

    let tenant_a = Uuid::now_v7();
    let inst_a = Uuid::now_v7();
    let prin_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let inst_b = Uuid::now_v7();
    let prin_b = Uuid::now_v7();
    seed_tenant_principal(&env.admin, tenant_a, inst_a, prin_a, &["desk_operator"]).await;
    seed_tenant_principal(&env.admin, tenant_b, inst_b, prin_b, &["desk_operator"]).await;

    // 2a-bis. Verify trg_outbox_commit_order enforces commit-ordered outbox_seq for concurrent TXs
    let trig_exists: bool = env
        .admin
        .query_one(
            "SELECT EXISTS ( \
                SELECT 1 FROM pg_catalog.pg_trigger t \
                JOIN pg_catalog.pg_class c ON c.oid = t.tgrelid \
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
                WHERE n.nspname = 'runtime' AND c.relname = 'outbox' \
                  AND t.tgname = 'trg_outbox_commit_order' AND NOT t.tgisinternal \
             )",
            &[],
        )
        .await
        .expect("check trg_outbox_commit_order")
        .get(0);
    assert!(
        trig_exists,
        "trg_outbox_commit_order must be installed on runtime.outbox"
    );
    {
        let tenant_order = Uuid::now_v7();
        let inst_order = Uuid::now_v7();
        let mut c1 = connect(&dsn_for_db(&primary_dsn(), &env.db_name)).await;
        let mut c2 = connect(&dsn_for_db(&primary_dsn(), &env.db_name)).await;
        let tx1 = c1.transaction().await.expect("begin tx1");
        let seq1: i64 = tx1
            .query_one(
                "INSERT INTO runtime.outbox \
                    (tenant_id, app_instance_id, aggregate_key, intent_type, ordering, \
                     payload_json, commit_tli, commit_lsn, contract_id, channel) \
                 VALUES ($1, $2, 'desk.work_item:order-1', 'work_item.created', \
                     'strict_fifo'::runtime.outbox_ordering, \
                     '{\"order\":1}'::jsonb::runtime.no_null_jsonb_object, \
                     1, '0/1'::pg_lsn, 'desk.event_work_item_created', 'pgaaf_work_item_created') \
                 RETURNING outbox_seq",
                &[&tenant_order, &inst_order],
            )
            .await
            .expect("tx1 outbox insert")
            .get(0);

        let tx2_handle = tokio::spawn(async move {
            let tx2 = c2.transaction().await.expect("begin tx2");
            let seq2: i64 = tx2
                .query_one(
                    "INSERT INTO runtime.outbox \
                        (tenant_id, app_instance_id, aggregate_key, intent_type, ordering, \
                         payload_json, commit_tli, commit_lsn, contract_id, channel) \
                     VALUES ($1, $2, 'desk.work_item:order-2', 'work_item.created', \
                         'strict_fifo'::runtime.outbox_ordering, \
                         '{\"order\":2}'::jsonb::runtime.no_null_jsonb_object, \
                         1, '0/1'::pg_lsn, 'desk.event_work_item_created', 'pgaaf_work_item_created') \
                     RETURNING outbox_seq",
                    &[&tenant_order, &inst_order],
                )
                .await
                .expect("tx2 outbox insert")
                .get(0);
            tx2.commit().await.expect("commit tx2");
            seq2
        });

        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(
            !tx2_handle.is_finished(),
            "tx2 must block on per-tenant outbox_seq lock until tx1 commits"
        );
        tx1.commit().await.expect("commit tx1");
        let seq2 = tokio::time::timeout(Duration::from_secs(5), tx2_handle)
            .await
            .expect("tx2 completes after tx1 commit")
            .expect("tx2 join");
        assert!(
            seq2 > seq1,
            "commit-ordered trigger must assign seq2 ({seq2}) > seq1 ({seq1})"
        );
    }

    let jwt_a = env
        .idp
        .mint_jwt(tenant_a, inst_a, prin_a, &["desk_operator"], 1);

    // 2b. Invalid Last-Event-ID -> HTTP 400 with "Invalid Last-Event-ID cursor"
    let bad_cursor_resp = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&jwt_a)
        .header("last-event-id", "not-a-valid-cursor")
        .send()
        .await
        .expect("GET /v3/events/all invalid cursor");
    assert_eq!(bad_cursor_resp.status().as_u16(), 400);
    let bad_cursor_body = bad_cursor_resp.text().await.expect("400 body");
    assert!(
        bad_cursor_body.contains("Invalid Last-Event-ID cursor"),
        "expected 'Invalid Last-Event-ID cursor', got {bad_cursor_body}"
    );

    // 2c. Connect /v3/events/all, issue write #1 to capture valid <tli>:<lsn>:<seq> cursor
    let sse_resp1 = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("connect /v3/events/all #1");
    assert_eq!(sse_resp1.status().as_u16(), 200);
    let (mut rx1, handle1) = spawn_sse_reader_with_id(sse_resp1);

    let create_item = |title: &str| {
        let http = http.clone();
        let base = base.clone();
        let jwt = jwt_a.clone();
        let title = title.to_string();
        async move {
            let r = http
                .post(format!("{base}/v3/commands/desk.create_work_item"))
                .bearer_auth(&jwt)
                .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
                .json(&json!({ "title": title, "priority": 1 }))
                .send()
                .await
                .expect("desk.create_work_item");
            assert_eq!(r.status().as_u16(), 202);
        }
    };

    create_item("SSE Anchor Write 1").await;

    let anchor_frame = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(f) = rx1.recv().await {
            if f.data.contains("SSE Anchor Write 1") {
                return Some(f);
            }
        }
        None
    })
    .await
    .expect("timeout waiting for anchor SSE frame")
    .expect("anchor SSE frame must arrive");

    let anchor_cursor_str = anchor_frame
        .id
        .clone()
        .expect("SSE delta frame must carry id: <tli>:<lsn>:<seq>");
    let anchor_cursor =
        SseBackfillCursor::parse(&anchor_cursor_str).expect("valid anchor SseBackfillCursor");
    assert!(anchor_cursor.outbox_seq > 0);

    // Disconnect stream #1
    handle1.abort();
    drop(rx1);

    // Issue 2 missed writes while disconnected
    create_item("SSE Missed Write 2").await;
    create_item("SSE Missed Write 3").await;

    // Reconnect /v3/events/all with Last-Event-ID -> exact replay + live delta with zero duplicates
    let sse_resp2 = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&jwt_a)
        .header("last-event-id", &anchor_cursor_str)
        .send()
        .await
        .expect("reconnect /v3/events/all with Last-Event-ID");
    assert_eq!(sse_resp2.status().as_u16(), 200);
    let (mut rx2, handle2) = spawn_sse_reader_with_id(sse_resp2);

    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut saw_missed_2 = false;
    let mut saw_missed_3 = false;
    let mut latest_cursor_after_missed = anchor_cursor_str.clone();

    tokio::time::timeout(Duration::from_secs(5), async {
        while !(saw_missed_2 && saw_missed_3) {
            let f = rx2.recv().await.expect("reconnected SSE frame");
            assert_ne!(f.event, "resync", "valid backfill must not emit resync");
            let eid = f.id.clone().expect("replayed frame must carry id:");
            assert!(
                seen_ids.insert(eid.clone()),
                "duplicate event id {eid} on /v3/events/all backfill"
            );
            latest_cursor_after_missed = eid;
            if f.data.contains("SSE Missed Write 2") {
                assert!(
                    f.data.contains("\"ledger_seq\":1"),
                    "replayed work_item_created payload must include ledger_seq=1: {}",
                    f.data
                );
                saw_missed_2 = true;
            }
            if f.data.contains("SSE Missed Write 3") {
                assert!(
                    f.data.contains("\"ledger_seq\":1"),
                    "replayed work_item_created payload must include ledger_seq=1: {}",
                    f.data
                );
                saw_missed_3 = true;
            }
        }
    })
    .await
    .expect("timeout receiving 2 missed events on /v3/events/all");

    // Issue live write #4 right after reconnect and confirm zero duplicates
    create_item("SSE Live Write 4").await;
    let mut cursor_before_web = latest_cursor_after_missed.clone();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let f = rx2.recv().await.expect("live frame after backfill");
            let eid = f.id.clone().expect("live frame must carry id:");
            assert!(
                seen_ids.insert(eid.clone()),
                "duplicate event id {eid} on live delta after backfill"
            );
            cursor_before_web = eid;
            if f.data.contains("SSE Live Write 4") {
                break;
            }
        }
    })
    .await
    .expect("timeout receiving live write #4 after backfill");
    handle2.abort();
    drop(rx2);

    // 2d. /web/events reconnect with Last-Event-ID
    create_item("Web Missed Write 5").await;
    let web_sse_resp = http
        .get(format!("{base}/web/events?schema=desk"))
        .bearer_auth(&jwt_a)
        .header("last-event-id", &cursor_before_web)
        .send()
        .await
        .expect("reconnect /web/events with Last-Event-ID");
    assert_eq!(web_sse_resp.status().as_u16(), 200);
    let (mut web_rx, web_handle) = spawn_sse_reader_with_id(web_sse_resp);

    let mut cursor_before_a2ui = cursor_before_web.clone();
    let mut saw_web_board = false;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !saw_web_board {
            let f = web_rx.recv().await.expect("/web/events frame");
            assert_ne!(f.event, "resync", "valid /web/events backfill must not resync");
            if let Some(eid) = f.id.clone() {
                cursor_before_a2ui = eid;
            }
            if f.event == "board" && f.data.contains("Web Missed Write 5") {
                assert!(
                    f.id.is_some(),
                    "/web/events backfilled board frame must carry id:"
                );
                saw_web_board = true;
            }
        }
    })
    .await
    .expect("timeout receiving /web/events backfill");
    web_handle.abort();
    drop(web_rx);

    // 2e. /v3/a2ui/stream reconnect with Last-Event-ID
    create_item("A2UI Missed Write 6").await;
    let a2ui_sse_resp = http
        .get(format!("{base}/v3/a2ui/stream"))
        .bearer_auth(&jwt_a)
        .header("last-event-id", &cursor_before_a2ui)
        .send()
        .await
        .expect("reconnect /v3/a2ui/stream with Last-Event-ID");
    assert_eq!(a2ui_sse_resp.status().as_u16(), 200);
    let (mut a2ui_rx, a2ui_handle) = spawn_sse_reader_with_id(a2ui_sse_resp);

    let a2ui_frame = tokio::time::timeout(Duration::from_secs(5), a2ui_rx.recv())
        .await
        .expect("timeout receiving /v3/a2ui/stream backfill frame")
        .expect("/v3/a2ui/stream backfill frame");
    assert_eq!(a2ui_frame.event, "a2ui");
    assert!(
        a2ui_frame.id.is_some(),
        "/v3/a2ui/stream backfilled updateDataModel must carry id:"
    );
    let a2ui_json: Value = serde_json::from_str(&a2ui_frame.data).expect("valid a2ui JSON");
    assert!(
        a2ui_json["agent_to_renderer"]["updateDataModel"].is_object(),
        "valid backfill on /v3/a2ui/stream must skip createSurface/updateComponents and emit updateDataModel directly, got {a2ui_json}"
    );
    assert!(
        a2ui_frame.data.contains("A2UI Missed Write 6"),
        "a2ui backfill frame must contain missed write #6"
    );
    a2ui_handle.abort();
    drop(a2ui_rx);

    // 2f. Cross-tenant isolation on runtime.read_sse_backfill (Tenant B sees 0 of Tenant A's events)
    let gw_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &env.db_name,
    );
    let gw_sql = connect(&gw_dsn).await;
    gw_sql.batch_execute("BEGIN;").await.expect("begin tenant B backfill");
    set_pooled_ctx(&gw_sql, tenant_b, inst_b, prin_b, &["desk_operator"]).await;
    let allowed: Vec<String> = vec!["desk.event_work_item_created".to_string()];
    let tenant_b_rows = gw_sql
        .query(
            "SELECT resync_required, outbox_seq FROM runtime.read_sse_backfill($1, $2, $3, $4)",
            &[&0_i64, &anchor_cursor.timeline_id, &allowed, &256_i32],
        )
        .await
        .expect("runtime.read_sse_backfill for tenant B");
    assert!(
        tenant_b_rows.is_empty(),
        "Tenant B must receive 0 outbox rows from Tenant A, got {}",
        tenant_b_rows.len()
    );
    gw_sql.batch_execute("ROLLBACK;").await.expect("rollback tenant B");

    // 2g. cap_exceeded via runtime.read_sse_backfill(..., p_max_events => 2)
    gw_sql.batch_execute("BEGIN;").await.expect("begin cap_exceeded");
    set_pooled_ctx(&gw_sql, tenant_a, inst_a, prin_a, &["desk_operator"]).await;
    let cap_rows = gw_sql
        .query(
            "SELECT resync_required, resync_reason FROM runtime.read_sse_backfill($1, $2, $3, $4)",
            &[&0_i64, &anchor_cursor.timeline_id, &allowed, &2_i32],
        )
        .await
        .expect("runtime.read_sse_backfill cap_exceeded");
    assert_eq!(cap_rows.len(), 1);
    let cap_resync: bool = cap_rows[0].get(0);
    let cap_reason: Option<String> = cap_rows[0].get(1);
    assert!(cap_resync, "p_max_events => 2 with 6 events must require resync");
    assert_eq!(cap_reason.as_deref(), Some("cap_exceeded"));
    gw_sql.batch_execute("ROLLBACK;").await.expect("rollback cap_exceeded");

    // 2h. event: resync on stale TLI (tli_mismatch)
    let stale_tli_resp = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&jwt_a)
        .header("last-event-id", "999:0/1:1")
        .send()
        .await
        .expect("GET /v3/events/all stale TLI");
    assert_eq!(stale_tli_resp.status().as_u16(), 200);
    let (mut tli_rx, tli_handle) = spawn_sse_reader_with_id(stale_tli_resp);
    let tli_frame = tokio::time::timeout(Duration::from_secs(5), tli_rx.recv())
        .await
        .expect("timeout waiting for tli_mismatch resync")
        .expect("tli_mismatch frame");
    assert_eq!(tli_frame.event, "resync");
    let tli_payload: Value = serde_json::from_str(&tli_frame.data).expect("resync JSON");
    assert_eq!(tli_payload["reason"], "tli_mismatch");
    tli_handle.abort();
    drop(tli_rx);

    // 2i. event: resync on simulated retention_gap (aged delivered anchor while older dead_letter exists)
    env.admin
        .execute(
            "INSERT INTO runtime.outbox \
                (tenant_id, app_instance_id, aggregate_key, intent_type, ordering, \
                 payload_json, status, created_at, commit_tli, commit_lsn, contract_id, channel) \
             VALUES ($1, $2, 'desk.work_item:dead-letter', 'work_item.created', 'strict_fifo'::runtime.outbox_ordering, \
                 '{\"dead\":true}'::jsonb::runtime.no_null_jsonb_object, 'dead_letter', pg_catalog.clock_timestamp() - interval '48 hours', \
                 $3, '0/1'::pg_lsn, 'desk.event_work_item_created', 'pgaaf_work_item_created')",
            &[&tenant_a, &inst_a, &anchor_cursor.timeline_id],
        )
        .await
        .expect("insert old dead_letter row");
    env.admin
        .execute(
            "UPDATE runtime.outbox \
                SET status = 'delivered', \
                    created_at = pg_catalog.clock_timestamp() - interval '48 hours' \
              WHERE tenant_id = $1 AND app_instance_id = $2 AND outbox_seq = $3",
            &[&tenant_a, &inst_a, &anchor_cursor.outbox_seq],
        )
        .await
        .expect("age anchor delivered row past 24h");

    let ret_resp = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&jwt_a)
        .header("last-event-id", &anchor_cursor_str)
        .send()
        .await
        .expect("GET /v3/events/all retention_gap");
    assert_eq!(ret_resp.status().as_u16(), 200);
    let (mut ret_rx, ret_handle) = spawn_sse_reader_with_id(ret_resp);
    let ret_frame = tokio::time::timeout(Duration::from_secs(5), ret_rx.recv())
        .await
        .expect("timeout waiting for retention_gap resync")
        .expect("retention_gap frame");
    assert_eq!(ret_frame.event, "resync");
    let ret_payload: Value = serde_json::from_str(&ret_frame.data).expect("retention_gap JSON");
    assert_eq!(ret_payload["reason"], "retention_gap");
    let restart_cursor = ret_payload["latest_cursor"]
        .as_str()
        .expect("retention_gap resync must return latest_cursor")
        .to_string();
    ret_handle.abort();
    drop(ret_rx);

    // Reconnecting with the returned restart cursor must resume live delivery without looping
    let ret_resume_resp = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&jwt_a)
        .header("last-event-id", &restart_cursor)
        .send()
        .await
        .expect("GET /v3/events/all with retention_gap restart cursor");
    assert_eq!(ret_resume_resp.status().as_u16(), 200);
    let (mut ret_resume_rx, ret_resume_handle) = spawn_sse_reader_with_id(ret_resume_resp);
    create_item("SSE After Retention Resync").await;
    let resume_frame = tokio::time::timeout(Duration::from_secs(5), ret_resume_rx.recv())
        .await
        .expect("timeout waiting for live event after retention_gap restart cursor")
        .expect("live frame after retention_gap restart cursor");
    assert_ne!(
        resume_frame.event, "resync",
        "restart cursor from retention_gap must not loop into another resync"
    );
    ret_resume_handle.abort();
    drop(ret_resume_rx);

    // 2j. Live event: revoked on policy_epoch bump + immediate 409 Policy Epoch Stale before backfill
    let live_rev_resp = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&jwt_a)
        .send()
        .await
        .expect("connect live /v3/events/all for revocation");
    assert_eq!(live_rev_resp.status().as_u16(), 200);
    let (mut rev_rx, rev_handle) = spawn_sse_reader_with_id(live_rev_resp);

    env.admin
        .execute(
            "UPDATE runtime.principal_bindings SET policy_epoch = policy_epoch + 1 WHERE principal_id = $1",
            &[&prin_a],
        )
        .await
        .expect("bump policy_epoch");

    let revoked_frames = tokio::time::timeout(Duration::from_secs(5), async {
        let mut frames = Vec::new();
        while let Some(f) = rev_rx.recv().await {
            frames.push(f);
        }
        frames
    })
    .await
    .expect("live /v3/events/all must emit event: revoked and close on policy_epoch bump");
    assert!(
        revoked_frames.iter().any(|f| f.event == "revoked"),
        "expected event: revoked on live policy_epoch bump, got {revoked_frames:?}"
    );
    let _ = rev_handle.await;

    let stale_epoch_resp = http
        .get(format!("{base}/v3/events/all"))
        .bearer_auth(&jwt_a)
        .header("last-event-id", &cursor_before_a2ui)
        .send()
        .await
        .expect("reconnect /v3/events/all with stale policy_epoch");
    assert_eq!(stale_epoch_resp.status().as_u16(), 409);
    let stale_epoch_problem: Value = stale_epoch_resp.json().await.expect("409 policy epoch json");
    assert_eq!(
        stale_epoch_problem["type"],
        "urn:pgaaf:error:policy-epoch-stale"
    );

    env.teardown().await;
}

// =============================================================================
// Block 3: ADR-070 Rex Live Panes (emit-lua, status, watch --smoke)
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn adr070_rex_live_panes_emit_lua_status_and_watch_smoke() {
    let env = MultiAppEnv::start("pgaaf_m10_w8_r", [0x83; 32], "m10-w8-rex-kid").await;
    let base = env.gw.public_base_url.clone();
    let http = reqwest::Client::new();

    let tenant = Uuid::now_v7();
    let instance = Uuid::now_v7();
    let principal = Uuid::now_v7();
    seed_tenant_principal(&env.admin, tenant, instance, principal, &["desk_operator"]).await;
    let jwt = env
        .idp
        .mint_jwt(tenant, instance, principal, &["desk_operator"], 1);

    let cli_bin = cli_binary_path();
    let state_dir = std::env::temp_dir().join(format!("pgaaf-m10-rex-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&state_dir).expect("create rex state_dir");
    let state_dir_str = state_dir.to_str().expect("utf8 state_dir").to_string();

    // 3a. pgaaf rex emit-lua -> Lua 5.4 AST + deterministic live_pane + golden SHA-256
    let disc_resp = http
        .get(format!("{base}/v3/surface?surface=rex&tier=all"))
        .bearer_auth(&jwt)
        .send()
        .await
        .expect("GET /v3/surface?surface=rex&tier=all");
    assert_eq!(disc_resp.status().as_u16(), 200);
    let envelope: DiscoveryEnvelope = disc_resp.json().await.expect("rex DiscoveryEnvelope");
    let (_, expected_sha256) = emit_lua_sha256(&envelope).expect("golden emit_lua_sha256");

    let emit_out = Command::new(&cli_bin)
        .args(["--gateway", &base, "--state-dir", &state_dir_str, "rex", "emit-lua"])
        .env("PGAAF_OAUTH_BEARER", &jwt)
        .output()
        .expect("run pgaaf rex emit-lua");
    assert!(
        emit_out.status.success(),
        "pgaaf rex emit-lua failed: {}",
        String::from_utf8_lossy(&emit_out.stderr)
    );
    let lua_src = String::from_utf8(emit_out.stdout).expect("utf8 init.lua");
    let parser = luaparse_rs::Parser::<luaparse_rs::Lua54>::new(&lua_src)
        .expect("luaparse-rs must tokenize emitted init.lua");
    let _ast = parser
        .parse()
        .expect("emitted init.lua must parse as valid Lua 5.4 AST");
    assert!(
        lua_src.contains("live_pane = {")
            && lua_src.contains("program_status_changed = \"pgaaf_live_pane_status\"")
            && lua_src.contains("status_argv = { \"pgaaf\", \"rex\", \"status\", \"--format\", \"json\" }")
            && lua_src.contains("watch_argv = { \"pgaaf\", \"rex\", \"watch\", \"--contract\", \"all\" }"),
        "emitted init.lua must contain deterministic live_pane table"
    );
    assert_eq!(
        sha256_hex(lua_src.as_bytes()),
        expected_sha256,
        "emitted init.lua SHA-256 must match golden emit_lua_sha256"
    );

    // 3b. pgaaf rex status --format json
    let status_out = Command::new(&cli_bin)
        .args([
            "--gateway",
            &base,
            "--state-dir",
            &state_dir_str,
            "--format",
            "json",
            "rex",
            "status",
            "--schema",
            "desk",
        ])
        .env("PGAAF_OAUTH_BEARER", &jwt)
        .output()
        .expect("run pgaaf rex status");
    assert!(
        status_out.status.success(),
        "pgaaf rex status failed: {}",
        String::from_utf8_lossy(&status_out.stderr)
    );
    let status_json: Value =
        serde_json::from_slice(&status_out.stdout).expect("parse rex status JSON");
    assert_eq!(status_json["command"], "rex status");
    assert_eq!(status_json["ok"], true);
    assert_eq!(status_json["schema"], "desk");
    assert_eq!(status_json["state"], "idle");
    assert_eq!(status_json["policy_epoch"], 1);

    // 3c. pgaaf rex watch --smoke --schema desk with live desk write + zero secret leakage
    let osc_secret = "m10-wave8-osc7577-secret-sentinel-9911";
    let pg_secret = "m10-wave8-pgpassword-secret-sentinel-8822";

    let child = tokio::process::Command::new(&cli_bin)
        .args([
            "--gateway",
            &base,
            "--state-dir",
            &state_dir_str,
            "rex",
            "watch",
            "--smoke",
            "--schema",
            "desk",
        ])
        .env("OSC7577_TOKEN", osc_secret)
        .env("PGAAF_OAUTH_BEARER", &jwt)
        .env("PGPASSWORD", pg_secret)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn pgaaf rex watch --smoke");

    // Allow watch subprocess to subscribe to /v3/events/all, then trigger live desk write
    tokio::time::sleep(Duration::from_millis(400)).await;
    let trigger = http
        .post(format!("{base}/v3/commands/desk.create_work_item"))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({ "title": "Wave8 Rex Watch Live Trigger", "priority": 1 }))
        .send()
        .await
        .expect("trigger live desk write for rex watch --smoke");
    assert_eq!(trigger.status().as_u16(), 202);

    let watch_out = tokio::time::timeout(Duration::from_secs(10), child.wait_with_output())
        .await
        .expect("timeout waiting for pgaaf rex watch --smoke")
        .expect("wait_with_output for rex watch --smoke");
    let stdout_str = String::from_utf8_lossy(&watch_out.stdout);
    let stderr_str = String::from_utf8_lossy(&watch_out.stderr);
    assert!(
        watch_out.status.success(),
        "pgaaf rex watch --smoke failed (status={}): stdout={stdout_str} stderr={stderr_str}",
        watch_out.status
    );

    let smoke_json: Value =
        serde_json::from_str(&stdout_str).expect("parse PGAAF_REX_SMOKE_OK JSON");
    assert_eq!(smoke_json["marker"], "PGAAF_REX_SMOKE_OK");
    assert_eq!(smoke_json["schema"], "desk");
    assert!(
        smoke_json["osc7501_frames"].as_u64().unwrap_or(0) >= 1,
        "expected osc7501_frames >= 1, got {smoke_json}"
    );
    assert_eq!(smoke_json["osc7577_verified"], true);
    assert_eq!(smoke_json["secrets_scrubbed"], true);
    let last_eid = smoke_json["last_event_id"]
        .as_str()
        .expect("smoke marker must report last_event_id");
    assert!(
        SseBackfillCursor::parse(last_eid).is_ok(),
        "smoke last_event_id must be valid SseBackfillCursor, got {last_eid}"
    );

    // Zero raw secret leakage in stdout or stderr
    for (label, secret) in [
        ("OSC7577_TOKEN", osc_secret),
        ("PGAAF_OAUTH_BEARER", jwt.as_str()),
        ("PGPASSWORD", pg_secret),
    ] {
        assert!(
            !stdout_str.contains(secret) && !stderr_str.contains(secret),
            "raw {label} secret leaked in rex watch --smoke output!"
        );
    }

    let _ = std::fs::remove_dir_all(&state_dir);
    env.teardown().await;
}

// =============================================================================
// Block 4: ADR-071 Online Zero-Ledger-Rewrite KEK Rotation
// =============================================================================

async fn create_ephemeral_m10_db(prefix: &str) -> (String, Client) {
    let simple = Uuid::now_v7().simple().to_string();
    let suffix = &simple[simple.len() - 12..];
    let db_name = format!("{prefix}_{suffix}");

    let admin_root = connect(&primary_dsn()).await;
    admin_root
        .batch_execute(&format!("CREATE DATABASE {db_name};"))
        .await
        .expect("create ephemeral kek rotation db");

    let dir = sql_dir();
    let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("01");
    let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("02");
    let s3 = std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("03");
    let s4 = std::fs::read_to_string(dir.join("04_atelier_app.sql")).expect("04");
    let s5 = std::fs::read_to_string(dir.join("05_b3zl_app.sql")).expect("05");

    let admin = connect(&dsn_for_db(&primary_dsn(), &db_name)).await;
    admin
        .execute(
            "SELECT set_config('pgaaf.gateway_password', $1, false), \
                    set_config('pgaaf.worker_password', $2, false), \
                    set_config('pgaaf.operator_password', $3, false)",
            &[&gateway_password(), &worker_password(), &operator_password()],
        )
        .await
        .expect("set role passwords");
    admin.batch_execute(&s1).await.expect("apply 01");
    admin.batch_execute(&s2).await.expect("apply 02");
    admin.batch_execute(&s3).await.expect("apply 03");
    admin.batch_execute(&s4).await.expect("apply 04");
    admin.batch_execute(&s5).await.expect("apply 05");

    let desk_sha = PgWire(Sha256Digest::from_hex(DESK_IR_SHA256).expect("desk sha"));
    let atelier_sha = PgWire(Sha256Digest::from_hex(ATELIER_IR_SHA256).expect("atelier sha"));
    let b3zl_sha = PgWire(Sha256Digest::from_hex(B3ZL_IR_SHA256).expect("b3zl sha"));
    admin
        .execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
             VALUES ($1, $2, '3.2'), ($3, $4, '3.2'), ($5, $6, '3.2')",
            &[
                &desk_sha,
                &DESK_SCHEMA_NAME,
                &atelier_sha,
                &ATELIER_SCHEMA_NAME,
                &b3zl_sha,
                &B3ZL_SCHEMA_NAME,
            ],
        )
        .await
        .expect("seed runtime.schema_migrations");

    (db_name, admin)
}

async fn drop_ephemeral_m10_db(db_name: &str) {
    let admin_root = connect(&primary_dsn()).await;
    let _ = admin_root
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
             WHERE datname = '{db_name}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = admin_root
        .batch_execute(&format!("DROP DATABASE IF EXISTS {db_name};"))
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn adr071_online_zero_ledger_rewrite_kek_rotation() {
    let (db_name, admin) = create_ephemeral_m10_db("pgaaf_m10_w8_k").await;
    let db_admin_dsn = dsn_for_db(&primary_dsn(), &db_name);
    let gw_primary_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_gateway_role",
        &gateway_password(),
        &db_name,
    );
    let op_dsn = dsn_for_role(
        &primary_dsn(),
        "pgaaf_direct_operator",
        &operator_password(),
        &db_name,
    );

    let kek_v1 = MasterKek::from_hex(
        1,
        "1111111111111111111111111111111111111111111111111111111111111111",
    )
    .expect("valid V1 KEK");
    let kek_v2 = MasterKek::from_hex(
        2,
        "2222222222222222222222222222222222222222222222222222222222222222",
    )
    .expect("valid V2 KEK");
    let v1_v2_ring =
        KekRing::from_keys(vec![kek_v1, kek_v2.clone()], Some(1)).expect("valid V1+V2 KekRing");

    let idp = MockIdp::start_with_seed([0x84; 32], "m10-w8-kek-kid").await;
    let make_gw_cfg = || GatewayConfig {
        bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
        primary_dsn: gw_primary_dsn.clone(),
        primary_dsns: Vec::new(),
        standby_dsn: None,
        standby_dsns: Vec::new(),
        jwks_url: idp.jwks_url.clone(),
        oauth_issuer: idp.issuer.clone(),
        oauth_audience: "pgaaf-gateway".to_string(),
        pool_size: 8,
        max_standby_waiters: 4,
        standby_timeout_ms: 3_000,
        pool_budget: None,
        metrics_bind: None,
        telemetry_sink: None,
        otlp_endpoint: None,
    };
    let required_schemas = vec![
        DESK_SCHEMA_NAME.to_string(),
        ATELIER_SCHEMA_NAME.to_string(),
        B3ZL_SCHEMA_NAME.to_string(),
    ];

    let gw_v1 = GatewayServer::start_with_required_schemas_and_kek_ring(
        make_gw_cfg(),
        required_schemas.clone(),
        Some(Arc::new(v1_v2_ring.clone())),
    )
    .await
    .expect("start gateway with V1-active KekRing");

    let http = reqwest::Client::new();
    let tenant_a = Uuid::now_v7();
    let inst_a = Uuid::now_v7();
    let prin_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let inst_b = Uuid::now_v7();
    let prin_b = Uuid::now_v7();

    seed_tenant_principal(&admin, tenant_a, inst_a, prin_a, &["desk_operator"]).await;
    seed_tenant_principal(&admin, tenant_b, inst_b, prin_b, &["desk_operator"]).await;

    let jwt_a = idp.mint_jwt(tenant_a, inst_a, prin_a, &["desk_operator"], 1);
    let jwt_b = idp.mint_jwt(tenant_b, inst_b, prin_b, &["desk_operator"], 1);

    // Provision Tenant A and Tenant B under V1 by writing encrypted desk facts
    for (title, jwt) in [
        ("Tenant A V1 Secret Title", &jwt_a),
        ("Tenant B V1 Shred Target", &jwt_b),
    ] {
        let resp = http
            .post(format!("{}/v3/commands/desk.create_work_item", gw_v1.public_base_url))
            .bearer_auth(jwt)
            .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
            .json(&json!({ "title": title, "priority": 1 }))
            .send()
            .await
            .expect("desk.create_work_item under V1");
        assert_eq!(resp.status().as_u16(), 202);
    }

    let v1_era_fact_raw: Value = admin
        .query_one(
            "SELECT payload::jsonb FROM desk.work_item_fact WHERE tenant_id = $1 LIMIT 1",
            &[&tenant_a],
        )
        .await
        .expect("read tenant A V1 fact")
        .get(0);
    assert!(
        is_encrypted_envelope(&v1_era_fact_raw["title"]),
        "Tenant A V1 fact title must be encrypted envelope"
    );

    // Offboard / shred Tenant B (key_state = 'shredded')
    let offboard_args = vec![
        "offboard".to_string(),
        "--dsn".to_string(),
        db_admin_dsn,
        "--tenant-id".to_string(),
        tenant_b.to_string(),
        "--confirm-shred".to_string(),
    ];
    let off_out = run_tenant_command(&offboard_args)
        .await
        .expect("shred Tenant B");
    assert_eq!(off_out.exit_code, 0);

    // Snapshot desk.work_item_fact rows + payload digests before rotation
    async fn snapshot_facts(client: &Client) -> Vec<(Uuid, String)> {
        let rows = client
            .query(
                "SELECT fact_id, payload::text FROM desk.work_item_fact ORDER BY fact_id",
                &[],
            )
            .await
            .expect("snapshot desk.work_item_fact");
        rows.into_iter()
            .map(|r| {
                let id: Uuid = r.get(0);
                let payload_text: String = r.get(1);
                (id, sha256_hex(payload_text.as_bytes()))
            })
            .collect()
    }
    let before_facts = snapshot_facts(&admin).await;
    assert_eq!(before_facts.len(), 2);

    // Invoke compiled dba-ops CLI binary (`0532` §10.5 item 4):
    // `dba-ops tenant rotate-kek --dsn <operator_dsn> --from-version 1 --to-version 2 --dry-run --format json`
    let dba_ops_bin = dba_ops_binary_path();
    let ring_env = "1:1111111111111111111111111111111111111111111111111111111111111111,\
                    2:2222222222222222222222222222222222222222222222222222222222222222";
    let cli_out = Command::new(&dba_ops_bin)
        .args([
            "tenant",
            "rotate-kek",
            "--dsn",
            &op_dsn,
            "--from-version",
            "1",
            "--to-version",
            "2",
            "--dry-run",
            "--format",
            "json",
        ])
        .env("PGAAF_TENANT_KEK_RING", ring_env)
        .output()
        .expect("execute dba-ops tenant rotate-kek --dry-run");
    assert!(
        cli_out.status.success(),
        "dba-ops tenant rotate-kek --dry-run must exit 0; stderr={}",
        String::from_utf8_lossy(&cli_out.stderr)
    );
    let cli_json: Value = serde_json::from_slice(&cli_out.stdout).expect("parse dba-ops JSON");
    assert_eq!(cli_json["command"], "tenant rotate-kek");
    assert_eq!(cli_json["ok"], true);
    assert_eq!(cli_json["dry_run"], true);

    // Rotate V1 -> V2 via run_rotate_kek_with_telemetry over pgaaf_direct_operator DSN
    let telemetry = TelemetrySink::new();
    let rotate_opts = TenantRotateKekOptions {
        dsn: op_dsn,
        from_version: 1,
        to_version: 2,
        tenant_id: None,
        batch_size: 100,
        dry_run: false,
        timeouts: SessionTimeouts::default(),
        format: OutputFormat::Json,
        kek_ring: Some(v1_v2_ring),
    };
    let report1 = run_rotate_kek_with_telemetry(&rotate_opts, Some(&telemetry))
        .await
        .expect("V1 -> V2 KEK rotation must succeed");
    assert!(report1.ok);
    assert!(report1.rotated >= 1, "expected rotated >= 1, got {report1:?}");
    assert!(
        report1.skipped_shredded >= 1,
        "expected skipped_shredded >= 1, got {report1:?}"
    );
    assert_eq!(report1.failed, 0);

    let prom = telemetry.render_prometheus();
    assert!(
        prom.contains("pgaaf_kek_rotations_total{outcome=\"rotated\"} 1"),
        "expected pgaaf_kek_rotations_total{{outcome=\"rotated\"}} 1 in:\n{prom}"
    );
    assert!(
        prom.contains("pgaaf_kek_rotations_total{outcome=\"skipped_shredded\"} 1"),
        "expected pgaaf_kek_rotations_total{{outcome=\"skipped_shredded\"}} 1 in:\n{prom}"
    );

    // Idempotent second rotation run
    let report2 = run_rotate_kek_with_telemetry(&rotate_opts, Some(&telemetry))
        .await
        .expect("idempotent V1 -> V2 rerun must succeed");
    assert!(report2.ok);
    assert_eq!(report2.rotated, 0);
    assert!(
        report2.already_current >= 1,
        "expected already_current >= 1 on rerun, got {report2:?}"
    );
    assert!(report2.skipped_shredded >= 1);
    assert_eq!(report2.failed, 0);

    // Assert ZERO A3 Fact Ledger mutations
    let after_facts = snapshot_facts(&admin).await;
    assert_eq!(
        before_facts, after_facts,
        "online KEK rotation must not mutate any A3 Fact Ledger rows"
    );

    // Retire V1: start a V2-only gateway and verify V1-era decode + new V2 write
    gw_v1.shutdown();
    let v2_only_ring = KekRing::from_single(kek_v2);
    let gw_v2 = GatewayServer::start_with_required_schemas_and_kek_ring(
        make_gw_cfg(),
        required_schemas,
        Some(Arc::new(v2_only_ring.clone())),
    )
    .await
    .expect("start gateway with V2-only KekRing");

    let decoded_v1_fact = PgGatewayBackend::decode_fact_payload_for_tenant(
        &admin,
        &v2_only_ring,
        TenantId(tenant_a),
        AppInstanceId(inst_a),
        "desk.work_item_fact",
        &v1_era_fact_raw,
    )
    .await
    .expect("V2-only KekRing must still decrypt Tenant A V1-era fact");
    assert_eq!(decoded_v1_fact["title"], "Tenant A V1 Secret Title");

    let v2_write_resp = http
        .post(format!("{}/v3/commands/desk.create_work_item", gw_v2.public_base_url))
        .bearer_auth(&jwt_a)
        .header(IDEMPOTENCY_KEY_HEADER, Uuid::now_v7().to_string())
        .json(&json!({ "title": "Tenant A V2 Fresh Title", "priority": 2 }))
        .send()
        .await
        .expect("new write under V2-only gateway");
    assert_eq!(v2_write_resp.status().as_u16(), 202);

    let v2_fact_raw: Value = admin
        .query_one(
            "SELECT payload::jsonb FROM desk.work_item_fact \
              WHERE tenant_id = $1 ORDER BY fact_id DESC LIMIT 1",
            &[&tenant_a],
        )
        .await
        .expect("read new V2 fact")
        .get(0);
    assert!(is_encrypted_envelope(&v2_fact_raw["title"]));
    let decoded_v2_fact = PgGatewayBackend::decode_fact_payload_for_tenant(
        &admin,
        &v2_only_ring,
        TenantId(tenant_a),
        AppInstanceId(inst_a),
        "desk.work_item_fact",
        &v2_fact_raw,
    )
    .await
    .expect("V2-only KekRing must decrypt new V2 fact");
    assert_eq!(decoded_v2_fact["title"], "Tenant A V2 Fresh Title");

    gw_v2.shutdown();
    idp.shutdown();
    drop(admin);
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop_ephemeral_m10_db(&db_name).await;
}
