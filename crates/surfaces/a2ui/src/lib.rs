#![forbid(unsafe_code)]

use pgaaf_foundation::SurfaceEnvelope;

pub fn surface_id() -> &'static str {
    "a2ui"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.surface == surface_id()
}
