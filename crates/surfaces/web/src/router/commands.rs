use super::{LIST_WORK_ITEMS_CONTRACT, WebSurfaceState, authenticate_request, problem_response};
use crate::auth::{AuthSource, verify_same_origin};
use crate::views::{
    ConflictDialogProps, WorkItemRow, render_conflict_dialog,
    render_generic_app_page_with_conflict, render_variant_a_page_with_conflict,
};
use axum::extract::{Form, FromRequest, Json, Path, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use pgaaf_foundation::{
    AuthContext, COMMIT_TOKEN_HEADER, CommandRequest, DiscoveredOperation, IdempotencyKey,
    ProblemDetails, QueryRequest, SurfaceBackend, SurfaceError, TypeCatalog,
    format_causal_token_header,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

const PRECONDITION_CONFLICT_TYPE: &str = "urn:pgaaf:error:precondition-conflict";

pub(super) async fn handle_web_command(
    State(state): State<WebSurfaceState>,
    Path(contract_id): Path<String>,
    req: Request,
) -> Response {
    let headers = req.headers().clone();
    let (auth, source) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    // Cookie-authenticated POST requests MUST pass strict Origin/Host validation (`0518` q1).
    if source == AuthSource::SessionCookie
        && let Err(err) = verify_same_origin(&headers)
    {
        return problem_response(&err.problem);
    }

    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("application/json"));

    let accepts_json = is_json
        || headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|a| a.to_ascii_lowercase().contains("application/json"));

    let mut submitted_form: Option<HashMap<String, String>> = None;
    let mut idempotency_key: Option<String> = None;

    let payload = if is_json {
        match Json::<Value>::from_request(req, &state).await {
            Ok(Json(v)) => v,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid JSON command payload: {rej}"),
                    "web-cmd",
                );
                return problem_response(&err.problem);
            }
        }
    } else {
        let mut form = match Form::<HashMap<String, String>>::from_request(req, &state).await {
            Ok(Form(f)) => f,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid form command payload: {rej}"),
                    "web-cmd",
                );
                return problem_response(&err.problem);
            }
        };
        idempotency_key = form
            .remove("idempotency_key")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        submitted_form = Some(form.clone());

        let discovered_env = if matches!(
            contract_id.as_str(),
            "desk.create_work_item" | "desk.assign_work_item"
        ) {
            None
        } else {
            match state.backend.discover(&auth, "web", 3, "all").await {
                Ok(env) => Some(env),
                Err(err) => return problem_response(&err.problem),
            }
        };
        let discovered_op = discovered_env.as_ref().and_then(|env| {
            env.operations
                .iter()
                .find(|op| op.contract_id == contract_id)
        });
        let empty_catalog = TypeCatalog::default();
        let type_catalog = discovered_env
            .as_ref()
            .map(|env| &env.type_catalog)
            .unwrap_or(&empty_catalog);
        match form_to_command_payload(&contract_id, discovered_op, type_catalog, form) {
            Ok(v) => v,
            Err(err) => return problem_response(&err.problem),
        }
    };

    let redirect_target = match contract_id.split_once('.') {
        Some((schema, _)) if schema != "desk" && !schema.is_empty() => {
            format!("/web/apps/{schema}")
        }
        _ => "/web".to_string(),
    };

    let cmd_req = CommandRequest {
        contract_id: contract_id.clone(),
        idempotency_key: IdempotencyKey(
            idempotency_key.unwrap_or_else(|| Uuid::now_v7().to_string()),
        ),
        payload,
    };

    match state.backend.execute_command(&auth, cmd_req).await {
        Ok(cmd_resp) => {
            let mut resp = Redirect::to(&redirect_target).into_response();
            if let Ok(token_hdr) =
                HeaderValue::from_str(&format_causal_token_header(cmd_resp.causal_token))
            {
                resp.headers_mut().insert(
                    header::HeaderName::from_static(COMMIT_TOKEN_HEADER),
                    token_hdr,
                );
            }
            resp
        }
        Err(err)
            if !accepts_json
                && err.problem.status == StatusCode::CONFLICT.as_u16()
                && err.problem.r#type == PRECONDITION_CONFLICT_TYPE =>
        {
            render_conflict_page_response(
                state.backend.as_ref(),
                &auth,
                &contract_id,
                &redirect_target,
                &err.problem,
                submitted_form.as_ref(),
            )
            .await
        }
        Err(err) => problem_response(&err.problem),
    }
}

fn command_takes_expected_ledger_seq(
    contract_id: &str,
    discovered_op: Option<&DiscoveredOperation>,
) -> bool {
    if contract_id == "desk.assign_work_item" {
        return true;
    }
    if contract_id == "desk.create_work_item" {
        return false;
    }
    discovered_op.is_some_and(|op| {
        op.arg_specs
            .iter()
            .any(|spec| spec.name == "expected_ledger_seq")
            || op.args.contains("expected_ledger_seq")
    })
}

async fn render_conflict_page_response(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    contract_id: &str,
    reload_href: &str,
    problem: &ProblemDetails,
    submitted_form: Option<&HashMap<String, String>>,
) -> Response {
    let envelope = match backend.discover(auth, "web", 3, "all").await {
        Ok(env) => env,
        Err(_) => return problem_response(problem),
    };

    let schema = contract_id
        .split_once('.')
        .map(|(s, _)| s)
        .filter(|s| !s.is_empty())
        .unwrap_or("desk");

    let discovered_op = envelope
        .operations
        .iter()
        .find(|op| op.contract_id == contract_id);

    let conflict = problem.conflict.as_ref();
    let can_reapply = conflict.and_then(|c| c.server_head.as_ref()).is_some()
        && command_takes_expected_ledger_seq(contract_id, discovered_op);

    let mut reapply_fields: Vec<(String, String)> = Vec::new();
    if can_reapply
        && let Some(c) = conflict
    {
        if let Some(form) = submitted_form {
            let mut entries: Vec<(&String, &String)> = form
                .iter()
                .filter(|(k, _)| {
                    k.as_str() != "idempotency_key" && k.as_str() != "expected_ledger_seq"
                })
                .collect();
            entries.sort_by_key(|(a, _)| *a);
            for (k, v) in entries {
                reapply_fields.push((k.clone(), v.clone()));
            }
        }
        reapply_fields.push((
            "expected_ledger_seq".to_string(),
            c.actual_ledger_seq.to_string(),
        ));
    }

    let fresh_idempotency_key = Uuid::now_v7().to_string();
    let dialog = render_conflict_dialog(&ConflictDialogProps {
        contract_id,
        reload_href,
        detail: &problem.detail,
        conflict,
        can_reapply,
        reapply_fields: &reapply_fields,
        fresh_idempotency_key: &fresh_idempotency_key,
    });

    if schema == "desk" {
        let query_res = match backend
            .execute_query(
                auth,
                QueryRequest {
                    contract_id: LIST_WORK_ITEMS_CONTRACT.to_string(),
                    params: json!({}),
                    causal_token: None,
                    resource_key: None,
                },
            )
            .await
        {
            Ok(res) => res,
            Err(_) => return problem_response(problem),
        };
        let items = WorkItemRow::from_json_list(&query_res.payload);
        return (
            StatusCode::CONFLICT,
            render_variant_a_page_with_conflict(
                &envelope,
                &items,
                query_res.causal_token,
                Some(dialog),
            ),
        )
            .into_response();
    }

    let list_op = envelope.default_list_query(schema);
    let (list_contract_id, payload, causal_token, query_error) = if let Some(op) = list_op {
        match backend
            .execute_query(
                auth,
                QueryRequest {
                    contract_id: op.contract_id.clone(),
                    params: json!({}),
                    causal_token: None,
                    resource_key: None,
                },
            )
            .await
        {
            Ok(res) => (
                Some(op.contract_id.as_str()),
                res.payload,
                res.causal_token,
                None,
            ),
            Err(err) if err.problem.status == StatusCode::NOT_FOUND.as_u16() => (
                Some(op.contract_id.as_str()),
                json!([]),
                None,
                Some(err.problem.detail),
            ),
            Err(_) => return problem_response(problem),
        }
    } else {
        (None, json!([]), None, None)
    };

    (
        StatusCode::CONFLICT,
        render_generic_app_page_with_conflict(
            &envelope,
            schema,
            list_contract_id,
            &payload,
            causal_token,
            query_error.as_deref(),
            None,
            Some(dialog),
        ),
    )
        .into_response()
}

fn coerce_form_value(
    key: &str,
    raw: &str,
    type_ref: &str,
    type_catalog: &TypeCatalog,
) -> Result<Value, Box<SurfaceError>> {
    type_catalog.coerce_arg(type_ref, raw).map_err(|err| {
        Box::new(SurfaceError::bad_request(
            format!("invalid value for '{key}': {}", err.problem.detail),
            "web-cmd",
        ))
    })
}

fn form_to_command_payload(
    contract_id: &str,
    discovered_op: Option<&DiscoveredOperation>,
    type_catalog: &TypeCatalog,
    form: HashMap<String, String>,
) -> Result<Value, Box<SurfaceError>> {
    match contract_id {
        "desk.create_work_item" => {
            let title = form
                .get("title")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    Box::new(SurfaceError::bad_request(
                        "Missing required form field 'title'",
                        "web-cmd",
                    ))
                })?;
            let priority = match form
                .get("priority")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                Some(raw) => raw.parse::<i16>().map_err(|_| {
                    Box::new(SurfaceError::bad_request(
                        "Invalid integer for 'priority'",
                        "web-cmd",
                    ))
                })?,
                None => 2,
            };
            Ok(json!({
                "title": title,
                "priority": priority,
            }))
        }
        "desk.assign_work_item" => {
            let work_item_id = form
                .get("work_item_id")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    Box::new(SurfaceError::bad_request(
                        "Missing required form field 'work_item_id'",
                        "web-cmd",
                    ))
                })?;
            let assignee = form
                .get("assignee")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    Box::new(SurfaceError::bad_request(
                        "Missing required form field 'assignee'",
                        "web-cmd",
                    ))
                })?;
            let expected_ledger_seq = match form
                .get("expected_ledger_seq")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                Some(raw) => raw.parse::<i64>().map_err(|_| {
                    Box::new(SurfaceError::bad_request(
                        "Invalid integer for 'expected_ledger_seq'",
                        "web-cmd",
                    ))
                })?,
                None => 1,
            };
            Ok(json!({
                "work_item_id": work_item_id,
                "assignee": assignee,
                "expected_ledger_seq": expected_ledger_seq,
            }))
        }
        _ => {
            let arg_types: HashMap<&str, &str> = discovered_op
                .map(|op| {
                    op.arg_specs
                        .iter()
                        .map(|spec| (spec.name.as_str(), spec.type_ref.as_str()))
                        .collect()
                })
                .unwrap_or_default();

            let mut map = Map::new();
            for (k, v) in form {
                let type_ref = arg_types.get(k.as_str()).copied().unwrap_or("text");
                let coerced = coerce_form_value(&k, &v, type_ref, type_catalog)?;
                map.insert(k, coerced);
            }
            Ok(Value::Object(map))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_foundation::OperationArgSpec;

    #[test]
    fn desk_unassign_form_coerces_expected_ledger_seq_as_integer() {
        let op = DiscoveredOperation {
            contract_id: "desk.unassign_work_item".to_string(),
            schema: "desk".to_string(),
            proc: "unassign_work_item".to_string(),
            primitive: "command".to_string(),
            summary: "Unassign work item".to_string(),
            args: "(p_idempotency_key text, p_work_item_id uuid, p_expected_ledger_seq bigint)"
                .to_string(),
            arg_specs: vec![
                OperationArgSpec {
                    name: "work_item_id".to_string(),
                    type_ref: "uuid".to_string(),
                    required: true,
                },
                OperationArgSpec {
                    name: "expected_ledger_seq".to_string(),
                    type_ref: "bigint".to_string(),
                    required: true,
                },
            ],
            returns: "runtime.strict_command_receipt_v1".to_string(),
            idempotent: true,
            read_only: false,
            is_resource: false,
            resource_key_columns: vec![],
            is_task: true,
            mcp_tier: "core".to_string(),
        };
        let mut form = HashMap::new();
        let id = Uuid::now_v7().to_string();
        form.insert("work_item_id".to_string(), id.clone());
        form.insert("expected_ledger_seq".to_string(), "2".to_string());

        let payload = form_to_command_payload(
            "desk.unassign_work_item",
            Some(&op),
            &TypeCatalog::default(),
            form,
        )
        .expect("unassign form payload must coerce cleanly");
        assert_eq!(payload["work_item_id"], json!(id));
        assert_eq!(payload["expected_ledger_seq"], json!(2));
    }
}
