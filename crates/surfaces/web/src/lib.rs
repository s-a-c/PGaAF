#![forbid(unsafe_code)]

use pgaaf_foundation::SurfaceEnvelope;

pub fn surface_id() -> &'static str {
    "web"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}
