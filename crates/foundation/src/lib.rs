#![forbid(unsafe_code)]

use async_trait::async_trait;
use pgaaf_core_axioms::{AppInstanceId, CausalToken, IdempotencyKey, PgLsn, PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;

pub const COMMIT_TOKEN_HEADER: &str = "x-pg-commit-token";
pub const AFTER_TOKEN_HEADER: &str = "x-pg-after-token";
pub const OBSERVED_TOKEN_HEADER: &str = "x-pg-observed-token";
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";
pub const MCP_SESSION_ID_HEADER: &str = "mcp-session-id";
pub const POLICY_EPOCH_HEADER: &str = "x-pg-policy-epoch";
pub const READ_ROUTE_HEADER: &str = "x-pgaaf-read-route";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceEnvelope {
    pub surface: String,
    pub contract_version: String,
    pub causal_token: Option<CausalToken>,
    pub payload: Value,
}

impl SurfaceEnvelope {
    pub fn targets(&self, surface_id: &str) -> bool {
        self.surface == surface_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemDetails {
    pub r#type: String,
    pub title: String,
    pub status: u16,
    pub instance: String,
    pub cli_exit_code: i32,
    pub mcp_is_error: bool,
    pub retryable: bool,
    pub detail: String,
    pub correlation_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorCatalogEntry {
    pub sqlstate: String,
    pub error_code: String,
    pub http_status: u16,
    pub cli_exit_code: i32,
    pub mcp_is_error: bool,
    pub retryable: bool,
    pub problem_type_uri: String,
    pub title: String,
}

impl ErrorCatalogEntry {
    pub fn to_problem_details(&self, correlation_id: impl Into<String>) -> ProblemDetails {
        let cid = correlation_id.into();
        ProblemDetails {
            r#type: self.problem_type_uri.clone(),
            title: self.title.clone(),
            status: self.http_status,
            instance: cid.clone(),
            cli_exit_code: self.cli_exit_code,
            mcp_is_error: self.mcp_is_error,
            retryable: self.retryable,
            detail: self.error_code.clone(),
            correlation_id: cid,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredOperation {
    pub contract_id: String,
    pub schema: String,
    pub proc: String,
    pub primitive: String,
    pub summary: String,
    pub args: String,
    pub returns: String,
    pub idempotent: bool,
    pub read_only: bool,
    pub is_resource: bool,
    pub resource_key_columns: Vec<String>,
    pub is_task: bool,
    pub mcp_tier: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryEnvelope {
    pub schema_version: String,
    pub surface: String,
    pub policy_epoch: i64,
    pub operations: Vec<DiscoveredOperation>,
    pub error_catalog: Vec<ErrorCatalogEntry>,
}

/// Fail-closed redacted fallback error when a SQLSTATE is absent from `runtime.error_catalog` (`0507` §4.6).
pub fn fallback_redacted_error(correlation_id: impl Into<String>) -> ProblemDetails {
    let cid = correlation_id.into();
    ProblemDetails {
        r#type: "urn:pgaaf:error:internal".to_string(),
        title: "Internal Error".to_string(),
        status: 500,
        instance: cid.clone(),
        cli_exit_code: 70,
        mcp_is_error: true,
        retryable: false,
        detail: "An unmapped database error occurred and has been redacted.".to_string(),
        correlation_id: cid,
    }
}

/// Resolves a PostgreSQL `SQLSTATE` against the discovered error catalog, failing closed to
/// `fallback_redacted_error` whenever the code is absent.
pub fn resolve_sqlstate(
    catalog: &[ErrorCatalogEntry],
    sqlstate: &str,
    correlation_id: impl Into<String>,
) -> ProblemDetails {
    let cid = correlation_id.into();
    catalog
        .iter()
        .find(|entry| entry.sqlstate == sqlstate)
        .map(|entry| entry.to_problem_details(cid.clone()))
        .unwrap_or_else(|| fallback_redacted_error(cid))
}

/// Parses an HTTP/MCP causal token string formatted as `<timeline_id>:<HEX>/<HEX>` (e.g. `1:0/1A2B3C40`).
pub fn parse_causal_token_header(raw: &str) -> Result<CausalToken, String> {
    let trimmed = raw.trim();
    let (tli_raw, lsn_raw) = trimmed
        .split_once(':')
        .ok_or_else(|| "causal token must be formatted as <timeline_id>:<HEX>/<HEX>".to_string())?;
    let timeline_id = tli_raw
        .parse::<u32>()
        .map_err(|_| "causal token timeline_id must be a positive 32-bit unsigned integer".to_string())?;
    if timeline_id == 0 {
        return Err("causal token timeline_id must be >= 1".to_string());
    }
    let lsn = PgLsn::parse(lsn_raw).map_err(|e| format!("invalid causal token LSN: {e}"))?;
    Ok(CausalToken { timeline_id, lsn })
}

/// Formats a `CausalToken` into its wire representation `<timeline_id>:<HEX>/<HEX>`.
pub fn format_causal_token_header(token: CausalToken) -> String {
    format!("{}:{}", token.timeline_id, token.lsn)
}

/// Estimates token count of an MCP JSON payload using `ceil(utf8_bytes / 3.5)` (`0511` §6.3).
pub fn estimate_mcp_tokens(value: &Value) -> usize {
    serde_json::to_string(value)
        .map(|s| (s.len() * 2).div_ceil(7))
        .unwrap_or(0)
}

/// Verified caller identity propagated from the gateway authenticator into every surface call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthContext {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub principal_id: PrincipalId,
    pub roles: Vec<String>,
    pub policy_epoch: i64,
    #[serde(default)]
    pub traceparent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandRequest {
    pub contract_id: String,
    pub idempotency_key: IdempotencyKey,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandResponse {
    pub payload: Value,
    pub causal_token: CausalToken,
    pub replayed: bool,
    pub policy_epoch: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryRequest {
    pub contract_id: String,
    pub params: Value,
    pub causal_token: Option<CausalToken>,
    pub resource_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryResponse {
    pub payload: Value,
    pub causal_token: Option<CausalToken>,
    pub policy_epoch: i64,
    pub read_route: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventNotification {
    pub channel: String,
    pub contract_id: String,
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub payload: Value,
    pub causal_token: Option<CausalToken>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceError {
    pub problem: ProblemDetails,
}

impl SurfaceError {
    pub fn from_problem(problem: ProblemDetails) -> Self {
        Self { problem }
    }

    pub fn unauthorized(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:unauthorized".to_string(),
                title: "Unauthorized".to_string(),
                status: 401,
                instance: cid.clone(),
                cli_exit_code: 77,
                mcp_is_error: true,
                retryable: false,
                detail: detail.into(),
                correlation_id: cid,
            },
        }
    }

    pub fn policy_epoch_stale(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:policy-epoch-stale".to_string(),
                title: "Policy Epoch Stale".to_string(),
                status: 409,
                instance: cid.clone(),
                cli_exit_code: 75,
                mcp_is_error: true,
                retryable: true,
                detail: detail.into(),
                correlation_id: cid,
            },
        }
    }

    pub fn forbidden(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:forbidden".to_string(),
                title: "Forbidden".to_string(),
                status: 403,
                instance: cid.clone(),
                cli_exit_code: 77,
                mcp_is_error: true,
                retryable: false,
                detail: detail.into(),
                correlation_id: cid,
            },
        }
    }

    pub fn bad_request(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:invalid_request".to_string(),
                title: "Bad Request".to_string(),
                status: 400,
                instance: cid.clone(),
                cli_exit_code: 64,
                mcp_is_error: true,
                retryable: false,
                detail: detail.into(),
                correlation_id: cid,
            },
        }
    }

    pub fn not_found(detail: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        let cid = correlation_id.into();
        Self {
            problem: ProblemDetails {
                r#type: "urn:pgaaf:error:not_found".to_string(),
                title: "Not Found".to_string(),
                status: 404,
                instance: cid.clone(),
                cli_exit_code: 66,
                mcp_is_error: true,
                retryable: false,
                detail: detail.into(),
                correlation_id: cid,
            },
        }
    }
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ({}): {}",
            self.problem.title, self.problem.status, self.problem.detail
        )
    }
}

impl std::error::Error for SurfaceError {}

/// Shared async surface backend seam (`0517` q3).
/// Surfaces (`http`, `mcp`, `cli`) depend only on this trait and never on PostgreSQL drivers.
#[async_trait]
pub trait SurfaceBackend: Send + Sync {
    async fn discover(
        &self,
        auth: &AuthContext,
        surface: &str,
        major_version: i32,
        tier: &str,
    ) -> Result<DiscoveryEnvelope, SurfaceError>;

    async fn execute_command(
        &self,
        auth: &AuthContext,
        req: CommandRequest,
    ) -> Result<CommandResponse, SurfaceError>;

    async fn execute_query(
        &self,
        auth: &AuthContext,
        req: QueryRequest,
    ) -> Result<QueryResponse, SurfaceError>;

    async fn subscribe_events(
        &self,
        auth: &AuthContext,
        contract_id: &str,
    ) -> Result<tokio::sync::broadcast::Receiver<EventNotification>, SurfaceError>;

    /// Broadcast channel emitting `(principal_id, new_policy_epoch)` on `pgaaf_policy_epoch` bumps.
    fn subscribe_policy_evictions(&self) -> tokio::sync::broadcast::Receiver<(PrincipalId, i64)> {
        let (_tx, rx) = tokio::sync::broadcast::channel(1);
        rx
    }

    /// RFC 9728 OAuth 2.0 Protected Resource Metadata document.
    fn protected_resource_metadata(&self, resource_url: &str) -> Value {
        json!({
            "resource": resource_url,
            "authorization_servers": [],
            "bearer_methods_supported": ["header"],
            "scopes_supported": ["pgaaf:read", "pgaaf:write"]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn causal_token_header_round_trips_and_rejects_malformed() {
        let token = parse_causal_token_header("1:0/1A2B3C40").expect("valid causal token");
        assert_eq!(token.timeline_id, 1);
        assert_eq!(format_causal_token_header(token), "1:0/1A2B3C40");

        assert!(parse_causal_token_header("0:0/10").is_err());
        assert!(parse_causal_token_header("bad").is_err());
        assert!(parse_causal_token_header("1:0/ZZZZ;DROP").is_err());
    }

    #[test]
    fn estimate_mcp_tokens_uses_ceil_div_3_5() {
        assert_eq!(estimate_mcp_tokens(&json!({})), 1);
        // {"a":"12345678"} is 16 bytes -> ceil(16 / 3.5) = ceil(32 / 7) = 5
        assert_eq!(estimate_mcp_tokens(&json!({"a": "12345678"})), 5);
    }

    #[test]
    fn resolve_sqlstate_fails_closed_for_unknown_codes() {
        let problem = resolve_sqlstate(&[], "XX999", "corr-1");
        assert_eq!(problem.status, 500);
        assert_eq!(problem.cli_exit_code, 70);
        assert_eq!(problem.r#type, "urn:pgaaf:error:internal");
        assert_eq!(problem.correlation_id, "corr-1");
    }
}
