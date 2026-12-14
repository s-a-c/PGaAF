use axum::http::{HeaderMap, HeaderValue, header};
use pgaaf_foundation::SurfaceError;

pub const SESSION_COOKIE_NAME: &str = "pgaaf_session";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthSource {
    BearerHeader,
    SessionCookie,
}

/// Extracts a JWT token from `Authorization: Bearer <token>` (preferred) or the `pgaaf_session`
/// cookie. Returns the raw token and which transport carried it so cookie-authenticated POST
/// handlers can enforce strict `Origin`/`Host` CSRF checks (`0518` q1).
pub fn extract_token(headers: &HeaderMap) -> Option<(String, AuthSource)> {
    if let Some(bearer) = extract_bearer_header(headers) {
        return Some((bearer, AuthSource::BearerHeader));
    }
    extract_session_cookie(headers).map(|tok| (tok, AuthSource::SessionCookie))
}

pub fn extract_bearer_header(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let token = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))?
        .trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

pub fn extract_session_cookie(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        for part in raw.split(';') {
            let trimmed = part.trim();
            if let Some((name, val)) = trimmed.split_once('=')
                && name.trim() == SESSION_COOKIE_NAME
            {
                let token = val.trim();
                if !token.is_empty() {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}

/// Builds the `Set-Cookie` header value for the `HttpOnly; SameSite=Lax; Path=/web` session cookie.
pub fn build_session_cookie_header(token: &str) -> Result<HeaderValue, Box<SurfaceError>> {
    if token.is_empty()
        || token.contains(';')
        || token.contains('\r')
        || token.contains('\n')
        || token.chars().any(char::is_whitespace)
    {
        return Err(Box::new(SurfaceError::bad_request(
            "Session token contains invalid cookie characters",
            "web-session",
        )));
    }
    let cookie = format!("{SESSION_COOKIE_NAME}={token}; HttpOnly; SameSite=Lax; Path=/web");
    HeaderValue::from_str(&cookie).map_err(|_| {
        Box::new(SurfaceError::bad_request(
            "Invalid session cookie value",
            "web-session",
        ))
    })
}

/// Enforces strict `Origin`/`Host` matching for cookie-authenticated `POST /web/*` requests
/// (`0518` q1). Fails closed with `403 Forbidden` whenever `Origin` or `Host` is missing,
/// malformed, or mismatched.
pub fn verify_same_origin(headers: &HeaderMap) -> Result<(), Box<SurfaceError>> {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .ok_or_else(|| {
            Box::new(SurfaceError::forbidden(
                "Missing Host header on cookie-authenticated POST request",
                "web-csrf",
            ))
        })?;

    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .ok_or_else(|| {
            Box::new(SurfaceError::forbidden(
                "Missing Origin header on cookie-authenticated POST request",
                "web-csrf",
            ))
        })?;

    let origin_authority = parse_origin_authority(origin).ok_or_else(|| {
        Box::new(SurfaceError::forbidden(
            "Malformed Origin header on cookie-authenticated POST request",
            "web-csrf",
        ))
    })?;

    if !origin_authority.eq_ignore_ascii_case(host) {
        return Err(Box::new(SurfaceError::forbidden(
            format!("Origin authority '{origin_authority}' does not match Host '{host}'"),
            "web-csrf",
        )));
    }

    Ok(())
}

fn parse_origin_authority(origin: &str) -> Option<&str> {
    let rest = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))?;
    if rest.is_empty()
        || rest.contains('/')
        || rest.contains('?')
        || rest.contains('#')
        || rest.contains('@')
        || rest.chars().any(char::is_whitespace)
    {
        return None;
    }
    Some(rest)
}
