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
    pub detail: String,
    pub correlation_id: String,
}

/// Fail-closed redacted fallback error when a SQLSTATE is absent from `runtime.error_catalog`.
pub fn fallback_redacted_error(correlation_id: impl Into<String>) -> ProblemDetails {
    ProblemDetails {
        r#type: "https://pgaaf.local/errors/internal-redacted".to_string(),
        title: "Internal kernel error".to_string(),
        status: 500,
        cli_exit_code: 70,
        mcp_is_error: true,
        detail: "An unmapped database error occurred and has been redacted.".to_string(),
        correlation_id: correlation_id.into(),
    }
}
