#![forbid(unsafe_code)]

use pgaaf_foundation::{ProblemDetails, SurfaceEnvelope};

pub fn surface_id() -> &'static str {
    "cli"
}

pub fn exit_code_for_error(err: &ProblemDetails) -> i32 {
    err.cli_exit_code
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.surface == surface_id()
}
