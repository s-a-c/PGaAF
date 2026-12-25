mod commands;
mod pages;
mod sse;

use crate::auth::{AuthSource, build_session_cookie_header, extract_token};
use axum::Router;
use axum::extract::{DefaultBodyLimit, Form, FromRequest, Json, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use commands::handle_web_command;
use pages::{handle_atelier_preview, handle_web_app, handle_web_index};
use pgaaf_foundation::{
    AuthContext, BearerTokenVerifier, ProblemDetails, SurfaceBackend, SurfaceError,
};
use serde::Deserialize;
use sse::handle_web_events;
use std::sync::Arc;

pub(super) const LIST_WORK_ITEMS_CONTRACT: &str = "desk.list_work_items";
const ATELIER_PREVIEW_MAX_BODY_BYTES: usize = 256 * 1024;

/// Deep-module state for `crates/surfaces/web` (`0541` q4).
#[derive(Clone)]
pub struct WebSurfaceState {
    pub backend: Arc<dyn SurfaceBackend>,
    pub verifier: Arc<dyn BearerTokenVerifier>,
}

/// Builds the Wave 2 Server-Driven Hypermedia Axum router mounted under `/web/*`.
pub fn build_web_router(state: WebSurfaceState) -> Router {
    Router::new()
        .route("/web", get(handle_web_index))
        .route("/web/", get(handle_web_index))
        .route("/web/apps/{schema}", get(handle_web_app))
        .route(
            "/web/apps/atelier/preview",
            post(handle_atelier_preview).layer(DefaultBodyLimit::max(ATELIER_PREVIEW_MAX_BODY_BYTES)),
        )
        .route("/web/session", post(handle_session_bootstrap))
        .route("/web/commands/{contract_id}", post(handle_web_command))
        .route("/web/events", get(handle_web_events))
        .with_state(state)
}

#[derive(Debug, Deserialize)]
struct SessionBootstrapPayload {
    token: String,
}

pub(super) fn problem_response(problem: &ProblemDetails) -> Response {
    let status = StatusCode::from_u16(problem.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = serde_json::to_string(problem).unwrap_or_else(|_| {
        r#"{"type":"urn:pgaaf:error:internal","title":"Internal Error","status":500}"#.to_string()
    });
    let mut resp = (
        status,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        )],
        body,
    )
        .into_response();
    if let Some(secs) = problem.effective_retry_after_secs()
        && let Ok(val) = HeaderValue::from_str(&secs.to_string())
    {
        resp.headers_mut().insert(header::RETRY_AFTER, val);
    }
    resp
}

pub(super) async fn authenticate_request(
    state: &WebSurfaceState,
    headers: &HeaderMap,
) -> Result<(AuthContext, AuthSource), Box<SurfaceError>> {
    let Some((token, source)) = extract_token(headers) else {
        return Err(Box::new(SurfaceError::unauthorized(
            "Missing pgaaf_session cookie or Authorization Bearer token",
            "web-auth",
        )));
    };
    let auth = state
        .verifier
        .verify_bearer_token(&token)
        .await
        .map_err(Box::new)?;
    Ok((auth, source))
}

async fn handle_session_bootstrap(
    State(state): State<WebSurfaceState>,
    req: Request,
) -> Response {
    let is_json = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("application/json"));

    let payload = if is_json {
        match Json::<SessionBootstrapPayload>::from_request(req, &state).await {
            Ok(Json(p)) => p,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid JSON session payload: {rej}"),
                    "web-session",
                );
                return problem_response(&err.problem);
            }
        }
    } else {
        match Form::<SessionBootstrapPayload>::from_request(req, &state).await {
            Ok(Form(p)) => p,
            Err(rej) => {
                let err = SurfaceError::bad_request(
                    format!("Invalid form session payload: {rej}"),
                    "web-session",
                );
                return problem_response(&err.problem);
            }
        }
    };

    let token = payload.token.trim().to_string();
    if token.is_empty() {
        let err = SurfaceError::bad_request("Session token must not be empty", "web-session");
        return problem_response(&err.problem);
    }

    if let Err(err) = state.verifier.verify_bearer_token(&token).await {
        return problem_response(&err.problem);
    }

    let cookie_val = match build_session_cookie_header(&token) {
        Ok(val) => val,
        Err(err) => return problem_response(&err.problem),
    };

    let mut resp = if is_json {
        StatusCode::NO_CONTENT.into_response()
    } else {
        Redirect::to("/web").into_response()
    };
    resp.headers_mut().insert(header::SET_COOKIE, cookie_val);
    resp
}
