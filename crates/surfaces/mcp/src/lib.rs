#![forbid(unsafe_code)]

use pgaaf_foundation::{ProblemDetails, SurfaceEnvelope};

pub fn surface_id() -> &'static str {
    "mcp"
}

pub fn is_mcp_error(err: &ProblemDetails) -> bool {
    err.mcp_is_error
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.surface == surface_id()
}
