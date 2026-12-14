#![forbid(unsafe_code)]

use pgaaf_core_axioms::CausalToken;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
        ProblemDetails {
            r#type: self.problem_type_uri.clone(),
            title: self.title.clone(),
            status: self.http_status,
            cli_exit_code: self.cli_exit_code,
            mcp_is_error: self.mcp_is_error,
            retryable: self.retryable,
            detail: self.error_code.clone(),
            correlation_id: correlation_id.into(),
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
    ProblemDetails {
        r#type: "urn:pgaaf:error:internal".to_string(),
        title: "Internal Error".to_string(),
        status: 500,
        cli_exit_code: 70,
        mcp_is_error: true,
        retryable: false,
        detail: "An unmapped database error occurred and has been redacted.".to_string(),
        correlation_id: correlation_id.into(),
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
