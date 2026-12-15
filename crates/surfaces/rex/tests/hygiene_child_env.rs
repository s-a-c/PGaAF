#![forbid(unsafe_code)]

use pgaaf_surface_rex::{
    OSC7577_TOKEN_ENV, PGAAF_OAUTH_BEARER_ENV, PGPASSWORD_ENV, RexSecretHygiene,
};
use std::process::Command;

const PROBE_ENV: &str = "PGAAF_REX_HYGIENE_PROBE";

#[test]
fn capture_and_scrub_and_sanitized_command_isolate_all_three_secrets() {
    if std::env::var_os(PROBE_ENV).is_none() {
        let exe = std::env::current_exe().expect("resolve current test executable");
        let output = Command::new(exe)
            .arg("--exact")
            .arg("capture_and_scrub_and_sanitized_command_isolate_all_three_secrets")
            .arg("--test-threads=1")
            .env(PROBE_ENV, "1")
            .env(OSC7577_TOKEN_ENV, "secret-osc7577-token")
            .env(PGAAF_OAUTH_BEARER_ENV, "secret-oauth-bearer")
            .env(PGPASSWORD_ENV, "secret-pg-password")
            .output()
            .expect("spawn single-threaded hygiene probe process");

        assert!(
            output.status.success(),
            "hygiene probe failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    // 1. Before scrubbing, all three secrets are present in the parent env, yet
    //    `sanitized_command` MUST strip all three from a spawned child process.
    assert_eq!(
        std::env::var(OSC7577_TOKEN_ENV).ok().as_deref(),
        Some("secret-osc7577-token")
    );
    assert_eq!(
        std::env::var(PGAAF_OAUTH_BEARER_ENV).ok().as_deref(),
        Some("secret-oauth-bearer")
    );
    assert_eq!(
        std::env::var(PGPASSWORD_ENV).ok().as_deref(),
        Some("secret-pg-password")
    );

    let sanitized_out = RexSecretHygiene::sanitized_command("sh")
        .arg("-c")
        .arg(r#"printf "%s|%s|%s" "$OSC7577_TOKEN" "$PGAAF_OAUTH_BEARER" "$PGPASSWORD""#)
        .output()
        .expect("spawn sanitized child before scrub");
    assert!(sanitized_out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&sanitized_out.stdout),
        "||",
        "sanitized_command must strip all 3 inherited secrets from child env"
    );

    // 2. `capture_and_scrub` captures OSC7577_TOKEN and PGAAF_OAUTH_BEARER into
    //    Zeroizing<String> and removes all 3 secrets from the process env.
    let hygiene = RexSecretHygiene::capture_and_scrub();
    assert_eq!(hygiene.osc7577_token(), Some("secret-osc7577-token"));
    assert_eq!(hygiene.oauth_bearer(), Some("secret-oauth-bearer"));

    assert!(std::env::var_os(OSC7577_TOKEN_ENV).is_none());
    assert!(std::env::var_os(PGAAF_OAUTH_BEARER_ENV).is_none());
    assert!(std::env::var_os(PGPASSWORD_ENV).is_none());

    // 3. Even a plain child process spawned after scrubbing sees empty values.
    let post_scrub_out = Command::new("sh")
        .arg("-c")
        .arg(r#"printf "%s|%s|%s" "$OSC7577_TOKEN" "$PGAAF_OAUTH_BEARER" "$PGPASSWORD""#)
        .output()
        .expect("spawn child after scrub");
    assert!(post_scrub_out.status.success());
    assert_eq!(String::from_utf8_lossy(&post_scrub_out.stdout), "||");
}
