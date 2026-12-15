use std::ffi::OsStr;
use std::fmt;
use std::process::Command;
use zeroize::Zeroizing;

pub const OSC7577_TOKEN_ENV: &str = "OSC7577_TOKEN";
pub const PGAAF_OAUTH_BEARER_ENV: &str = "PGAAF_OAUTH_BEARER";
pub const PGPASSWORD_ENV: &str = "PGPASSWORD";

pub const SCRUBBED_ENV_VARS: [&str; 3] = [
    OSC7577_TOKEN_ENV,
    PGAAF_OAUTH_BEARER_ENV,
    PGPASSWORD_ENV,
];

/// Startup token capture and environment hygiene boundary (`0322` §4.1, `0519` q3).
///
/// Captures `OSC7577_TOKEN` and `PGAAF_OAUTH_BEARER` once into zeroize-on-drop
/// buffers, immediately removes `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and
/// `PGPASSWORD` from the process environment, and builds sanitized child
/// [`Command`] instances with `.env_remove(...)` for all three variables.
pub struct RexSecretHygiene {
    osc7577_token: Option<Zeroizing<String>>,
    oauth_bearer: Option<Zeroizing<String>>,
}

impl RexSecretHygiene {
    /// Captures `OSC7577_TOKEN` and `PGAAF_OAUTH_BEARER` once into `Zeroizing<String>`
    /// buffers, then removes `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and `PGPASSWORD`
    /// from the current process environment.
    ///
    /// # Safety Contract (Single-Threaded Startup)
    ///
    /// Callers MUST invoke `capture_and_scrub()` synchronously at process startup
    /// before starting Tokio or spawning any background threads (`0519` §4.3 q3).
    pub fn capture_and_scrub() -> Self {
        let osc7577_token = read_non_empty_env(OSC7577_TOKEN_ENV);
        let oauth_bearer = read_non_empty_env(PGAAF_OAUTH_BEARER_ENV);
        scrub_process_env();
        Self {
            osc7577_token,
            oauth_bearer,
        }
    }

    /// Constructs a `RexSecretHygiene` from explicit in-memory values without
    /// touching process environment variables (useful for unit tests and injection).
    pub fn from_parts(osc7577_token: Option<String>, oauth_bearer: Option<String>) -> Self {
        Self {
            osc7577_token: osc7577_token.filter(|s| !s.is_empty()).map(Zeroizing::new),
            oauth_bearer: oauth_bearer.filter(|s| !s.is_empty()).map(Zeroizing::new),
        }
    }

    pub fn osc7577_token(&self) -> Option<&str> {
        self.osc7577_token.as_deref().map(String::as_str)
    }

    pub fn oauth_bearer(&self) -> Option<&str> {
        self.oauth_bearer.as_deref().map(String::as_str)
    }

    /// Returns a [`Command`] pre-configured to remove `OSC7577_TOKEN`,
    /// `PGAAF_OAUTH_BEARER`, and `PGPASSWORD` from the child environment.
    pub fn sanitized_command(program: impl AsRef<OsStr>) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_remove(OSC7577_TOKEN_ENV)
            .env_remove(PGAAF_OAUTH_BEARER_ENV)
            .env_remove(PGPASSWORD_ENV);
        cmd
    }
}

impl fmt::Debug for RexSecretHygiene {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RexSecretHygiene")
            .field(
                "osc7577_token",
                &self.osc7577_token.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "oauth_bearer",
                &self.oauth_bearer.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

fn read_non_empty_env(key: &str) -> Option<Zeroizing<String>> {
    std::env::var(key)
        .ok()
        .filter(|value| !value.is_empty())
        .map(Zeroizing::new)
}

#[allow(unsafe_code)]
fn scrub_process_env() {
    // SAFETY: Per 0519 §4.3 (q3), `RexSecretHygiene::capture_and_scrub()` is invoked
    // synchronously at process startup before Tokio or any other threads are spawned.
    // Removing `OSC7577_TOKEN`, `PGAAF_OAUTH_BEARER`, and `PGPASSWORD` while the
    // process is single-threaded cannot race with concurrent environment access.
    unsafe {
        std::env::remove_var(OSC7577_TOKEN_ENV);
        std::env::remove_var(PGAAF_OAUTH_BEARER_ENV);
        std::env::remove_var(PGPASSWORD_ENV);
    }
}
