#![forbid(unsafe_code)]

mod auth;
mod router;
mod views;

pub use auth::{SESSION_COOKIE_NAME, verify_same_origin};
pub use router::{WebSurfaceState, build_web_router};
pub use views::{INLINE_JS, INLINE_SCRIPT_MAX_BYTES, WorkItemRow};

use pgaaf_foundation::SurfaceEnvelope;

pub fn surface_id() -> &'static str {
    "web"
}

pub fn accepts_envelope(env: &SurfaceEnvelope) -> bool {
    env.targets(surface_id())
}

#[cfg(test)]
mod tests;
