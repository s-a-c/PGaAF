#![forbid(unsafe_code)]

use pgaaf_foundation::SurfaceEnvelope;

pub fn surface_id() -> &'static str {
    "desktop-slint"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}
