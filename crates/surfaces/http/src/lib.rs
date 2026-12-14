#![forbid(unsafe_code)]

use pgaaf_foundation::{ProblemDetails, SurfaceEnvelope};

pub fn surface_id() -> &'static str {
    "http"
}

pub fn http_status_for_error(err: &ProblemDetails) -> u16 {
    err.status
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.surface == surface_id()
}
