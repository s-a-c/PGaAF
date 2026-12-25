use super::{LIST_WORK_ITEMS_CONTRACT, WebSurfaceState, authenticate_request, problem_response};
use crate::auth::{AuthSource, verify_same_origin};
use crate::views::{
    WorkItemRow, render_atelier_preview_fragment, render_generic_app_page, render_login_page,
    render_variant_a_page,
};
use axum::extract::rejection::{BytesRejection, FailedToBufferBody, FormRejection};
use axum::extract::{Form, FromRequest, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use pgaaf_foundation::{
    AFTER_TOKEN_HEADER, AuthContext, CausalToken, FormaPreviewRequest, FormaPreviewResult,
    QueryRequest, SurfaceBackend, SurfaceError, advance_causal_token, parse_causal_token_header,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Default, Deserialize)]
pub(super) struct WebPageQuery {
    after_token: Option<String>,
}

fn resolve_web_after_token(headers: &HeaderMap, query: &WebPageQuery) -> Option<CausalToken> {
    let hdr_tok = headers
        .get(AFTER_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| parse_causal_token_header(s).ok());
    let qry_tok = query
        .after_token
        .as_deref()
        .and_then(|s| parse_causal_token_header(s).ok());
    advance_causal_token(hdr_tok, qry_tok)
}

pub(super) async fn handle_web_index(
    State(state): State<WebSurfaceState>,
    Query(query): Query<WebPageQuery>,
    headers: HeaderMap,
) -> Response {
    let (auth, _) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) if err.problem.status == StatusCode::UNAUTHORIZED.as_u16() => {
            return (StatusCode::UNAUTHORIZED, render_login_page(&err.problem.detail))
                .into_response();
        }
        Err(err) => return problem_response(&err.problem),
    };

    let envelope = match state.backend.discover(&auth, "web", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };

    let causal_token = resolve_web_after_token(&headers, &query);

    let query_res = match state
        .backend
        .execute_query(
            &auth,
            QueryRequest {
                contract_id: LIST_WORK_ITEMS_CONTRACT.to_string(),
                params: json!({}),
                causal_token,
                resource_key: None,
            },
        )
        .await
    {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    let items = WorkItemRow::from_json_list(&query_res.payload);
    (
        StatusCode::OK,
        render_variant_a_page(&envelope, &items, query_res.causal_token),
    )
        .into_response()
}

async fn render_app_page(
    backend: &dyn SurfaceBackend,
    auth: &AuthContext,
    schema: &str,
    after_token: Option<CausalToken>,
    preview: Option<(&FormaPreviewRequest, &FormaPreviewResult)>,
) -> Response {
    let envelope = match backend.discover(auth, "web", 3, "all").await {
        Ok(env) => env,
        Err(err) => return problem_response(&err.problem),
    };

    if !envelope.discovered_schemas().iter().any(|s| s == schema) {
        let err = SurfaceError::not_found(
            format!("No discovered operations for schema '{schema}'"),
            "web-app",
        );
        return problem_response(&err.problem);
    }

    let list_op = envelope.default_list_query(schema);
    let (list_contract_id, payload, causal_token, query_error) = if let Some(op) = list_op {
        match backend
            .execute_query(
                auth,
                QueryRequest {
                    contract_id: op.contract_id.clone(),
                    params: json!({}),
                    causal_token: after_token,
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
            Err(err) => return problem_response(&err.problem),
        }
    } else {
        (None, json!([]), None, None)
    };

    (
        StatusCode::OK,
        render_generic_app_page(
            &envelope,
            schema,
            list_contract_id,
            &payload,
            causal_token,
            query_error.as_deref(),
            preview,
        ),
    )
        .into_response()
}

pub(super) async fn handle_web_app(
    State(state): State<WebSurfaceState>,
    Path(schema): Path<String>,
    Query(query): Query<WebPageQuery>,
    headers: HeaderMap,
) -> Response {
    let (auth, _) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) if err.problem.status == StatusCode::UNAUTHORIZED.as_u16() => {
            return (StatusCode::UNAUTHORIZED, render_login_page(&err.problem.detail))
                .into_response();
        }
        Err(err) => return problem_response(&err.problem),
    };

    let after_token = resolve_web_after_token(&headers, &query);
    render_app_page(state.backend.as_ref(), &auth, &schema, after_token, None).await
}

pub(super) async fn handle_atelier_preview(
    State(state): State<WebSurfaceState>,
    req: Request,
) -> Response {
    let headers = req.headers().clone();
    let (auth, source) = match authenticate_request(&state, &headers).await {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    if source == AuthSource::SessionCookie
        && let Err(err) = verify_same_origin(&headers)
    {
        return problem_response(&err.problem);
    }

    let preview_req = match Form::<FormaPreviewRequest>::from_request(req, &state).await {
        Ok(Form(payload)) => payload,
        Err(rej) => {
            if matches!(
                rej,
                FormRejection::BytesRejection(BytesRejection::FailedToBufferBody(
                    FailedToBufferBody::LengthLimitError(_)
                ))
            ) {
                return rej.into_response();
            }
            let err = SurfaceError::bad_request(
                format!("Invalid preview form payload: {rej}"),
                "web-atelier-preview",
            );
            return problem_response(&err.problem);
        }
    };

    let result = match state
        .backend
        .preview_forma_revision(&auth, preview_req.clone())
        .await
    {
        Ok(res) => res,
        Err(err) => return problem_response(&err.problem),
    };

    let is_fetch = headers
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("fetch"));

    if is_fetch {
        (StatusCode::OK, render_atelier_preview_fragment(&result)).into_response()
    } else {
        render_app_page(
            state.backend.as_ref(),
            &auth,
            "atelier",
            None,
            Some((&preview_req, &result)),
        )
        .await
    }
}
