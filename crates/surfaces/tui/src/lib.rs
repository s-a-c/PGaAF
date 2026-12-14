#![forbid(unsafe_code)]

use pgaaf_foundation::SurfaceEnvelope;

pub fn surface_id() -> &'static str {
    "tui"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.surface == surface_id()
}
